//! Reproductor de video general (visor de chats, estados, GIF…), hecho con GStreamer del sistema.
//!
//! Igual que `fondo_video.rs`: un proceso `gst-launch-1.0` decodifica y escribe cuadros RGBA crudos
//! por su salida estándar; un hilo los lee y deja el último listo; la interfaz lo sube a una única
//! textura con `TextureHandle::set`. Si `con_audio`, el mismo proceso reproduce el sonido
//! (`autoaudiosink`), sincronizado con el video (`sync=true` en las dos ramas).
//!
//! - Antes de lanzar se consulta `gst-discoverer-1.0` (cuadros por segundo, duración, tamaño, si
//!   hay pista de audio y si el video viene girado).
//! - Si el proceso con rama de audio muere sin dar cuadros (video sin audio que el descubridor no
//!   detectó, o sin salida de sonido), se relanza sin ella.
//! - Pausa: con audio se congela el proceso (`kill -STOP` / `kill -CONT`); sin audio basta con dejar
//!   de leer la tubería (el hilo marca el ritmo de los cuadros con un reloj propio que se detiene).
//! - Silencio: al lanzar, `volume volume=0`; en marcha, se silencia la entrada de sonido del proceso
//!   con `pactl` (PulseAudio / PipeWire). Si `pactl` falla, el cambio se aplica al relanzar.
//! - Progreso: cuadros mostrados / cuadros por segundo (no se puede saltar a otra posición: el
//!   `gst-launch-1.0` de línea de órdenes no admite búsquedas).
//! - Un solo reproductor activo a la vez (`thread_local`) para no gastar CPU. Si la interfaz deja
//!   de pedir su textura durante unos segundos (se cerró el visor), un vigilante lo detiene solo.
//!
//! Uso típico, en cada cuadro:
//! ```ignore
//! video::reproducir(&id, &ruta, md.ancho, md.alto, true, false);
//! let tex = video::textura(ctx, &id);
//! let (seg, total) = video::con(&id, |r| r.progreso()).unwrap_or_default();
//! ```

use std::cell::RefCell;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{ColorImage, TextureHandle, TextureOptions};

/// Lado mayor máximo de los cuadros decodificados (sobra para el visor y gasta poca CPU).
const LADO_MAX: f32 = 720.0;
/// Cuadros por segundo si el descubridor no los informa.
const FPS_POR_DEFECTO: f32 = 30.0;
/// Si la interfaz no pide la textura en este tiempo, el reproductor se detiene solo.
const SIN_USO: Duration = Duration::from_secs(3);

// ---------------------------------------------------------------------------
// Información del archivo (gst-discoverer-1.0)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
struct InfoVideo {
    ancho: u32,
    alto: u32,
    fps: f32,
    duracion: f32,
    audio: bool,
    /// El descubridor respondió (si no, no se sabe si hay audio).
    conocido: bool,
}

/// "0:00:46.766000000" → 46.766
fn segundos_gst(s: &str) -> f32 {
    let mut total = 0.0f32;
    for parte in s.trim().split(':') {
        total = total * 60.0 + parte.trim().parse::<f32>().unwrap_or(0.0);
    }
    total
}

fn descubrir(ruta: &Path) -> InfoVideo {
    let mut info = InfoVideo::default();
    let Ok(salida) = crate::sistema::programa("gst-discoverer-1.0")
        .args(["-t", "8"])
        .arg(ruta)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        info.fps = FPS_POR_DEFECTO;
        return info;
    };
    let texto = String::from_utf8_lossy(&salida.stdout);
    // Sección actual: 'v' video, 'a' audio, otro carácter = otra cosa.
    let mut seccion = ' ';
    let mut girado = false;
    let mut video_visto = false;
    for linea in texto.lines() {
        let l = linea.trim();
        if l.starts_with("video #") {
            // Solo nos interesa la primera pista de video.
            seccion = if video_visto { ' ' } else { 'v' };
            video_visto = true;
            info.conocido = true;
        } else if l.starts_with("audio #") {
            seccion = 'a';
            info.audio = true;
            info.conocido = true;
        } else if l.starts_with("container #") || l.starts_with("subtitles #") || l.starts_with("unknown #") {
            seccion = ' ';
        }
        if let Some(v) = l.strip_prefix("Duration:") {
            info.duracion = segundos_gst(v);
            info.conocido = true;
        }
        if l.contains("rotate-90") || l.contains("rotate-270") {
            girado = true;
        }
        if seccion == 'v' {
            if let Some(v) = l.strip_prefix("Width:") {
                info.ancho = v.trim().parse().unwrap_or(0);
            } else if let Some(v) = l.strip_prefix("Height:") {
                info.alto = v.trim().parse().unwrap_or(0);
            } else if let Some(v) = l.strip_prefix("Frame rate:") {
                let mut it = v.trim().split('/');
                let n: f32 = it.next().and_then(|x| x.trim().parse().ok()).unwrap_or(0.0);
                let d: f32 = it.next().and_then(|x| x.trim().parse().ok()).unwrap_or(1.0);
                if n > 0.0 && d > 0.0 {
                    info.fps = n / d;
                }
            }
        }
    }
    // `videoflip method=automatic` gira la imagen: el ancho y el alto se intercambian.
    if girado {
        std::mem::swap(&mut info.ancho, &mut info.alto);
    }
    // Algunos contenedores (GIF, webm de tasa variable) dicen 0/1: se usa el valor por defecto.
    if !(1.0..=240.0).contains(&info.fps) {
        info.fps = FPS_POR_DEFECTO;
    }
    info
}

/// Tamaño de decodificación: conserva la proporción, lado mayor ≤ 720 (sin agrandar), pares.
pub fn dimensiones(ancho: u32, alto: u32) -> (usize, usize) {
    let (w, h) = if ancho > 0 && alto > 0 { (ancho as f32, alto as f32) } else { (640.0, 360.0) };
    let k = (LADO_MAX / w.max(h)).min(1.0);
    let par = |x: f32| (((x * k) / 2.0).round() as usize * 2).max(2);
    (par(w), par(h))
}

// ---------------------------------------------------------------------------
// Proceso de GStreamer
// ---------------------------------------------------------------------------

/// `location="…"` con comillas: gst-launch vuelve a unir y analizar los argumentos, así que una
/// ruta con espacios sin comillas se partiría.
fn location(ruta: &Path) -> String {
    let r = ruta.display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
    format!("location=\"{r}\"")
}

/// El sonido del video pasa por la app (rodio) en vez de salir directo de GStreamer: así el
/// silencio y la pausa funcionan igual en Windows y macOS (sin `pactl` ni señales). En Linux se
/// usa la salida directa (probada), salvo con la variable de pruebas WHATSAPP_AUDIO_TCP=1.
fn audio_por_app() -> bool {
    !cfg!(target_os = "linux") || std::env::var_os("WHATSAPP_AUDIO_TCP").is_some()
}

/// Recibe el sonido crudo (S16LE 44,1 kHz estéreo) que GStreamer manda por TCP y lo reproduce
/// con rodio, aplicando silencio y pausa al instante.
fn hilo_audio_app(escucha: std::net::TcpListener, c: Arc<Compartido>) {
    use std::io::Read;
    let _ = escucha.set_nonblocking(true);
    let inicio = Instant::now();
    let mut conexion = loop {
        if c.parar.load(Ordering::SeqCst) || inicio.elapsed() > Duration::from_secs(15) {
            return;
        }
        match escucha.accept() {
            Ok((s, _)) => break s,
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let _ = conexion.set_nonblocking(false);
    let Ok(dispositivo) = rodio::DeviceSinkBuilder::open_default_sink() else {
        log::warn!("Video: no se pudo abrir la salida de sonido");
        return;
    };
    let jugador = rodio::Player::connect_new(dispositivo.mixer());
    let mut buf = vec![0u8; 4096 * 4];
    loop {
        if c.parar.load(Ordering::SeqCst) {
            break;
        }
        if c.pausado.load(Ordering::SeqCst) {
            jugador.pause();
            std::thread::sleep(Duration::from_millis(30));
            continue;
        }
        jugador.play();
        jugador.set_volume(if c.silencio.load(Ordering::SeqCst) { 0.0 } else { 1.0 });
        // No acumular más de ~0,4 s: así GStreamer va al ritmo del sonido.
        if jugador.len() > 4 {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let n = match conexion.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n - n % 4,
        };
        let muestras: Vec<f32> = buf[..n].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
        jugador.append(rodio::buffer::SamplesBuffer::new(
            std::num::NonZero::new(2).unwrap(),
            std::num::NonZero::new(44_100).unwrap(),
            muestras,
        ));
    }
    jugador.stop();
}

/// `volumen = None` → sin rama de audio (y el hilo marca el ritmo: `sync=false`).
/// `puerto_audio = Some(p)` → el sonido va por TCP a la app (ver `audio_por_app`).
fn lanzar(ruta: &Path, ancho: usize, alto: usize, volumen: Option<f32>, puerto_audio: Option<u16>) -> std::io::Result<Child> {
    let caps = format!("video/x-raw,format=RGBA,width={ancho},height={alto},pixel-aspect-ratio=1/1");
    let mut c = crate::sistema::programa("gst-launch-1.0");
    c.arg("-q").arg("filesrc").arg(location(ruta)).args(["!", "decodebin", "name=d"]);
    c.args(["d.", "!", "queue", "!", "videoconvert", "!", "videoflip", "method=automatic", "!"]);
    c.args(["videoscale", "!", "videoconvert", "!"]).arg(caps);
    c.args(["!", "fdsink", "fd=1"]).arg(if volumen.is_some() { "sync=true" } else { "sync=false" });
    if let Some(v) = volumen {
        c.args(["d.", "!", "queue", "!", "audioconvert", "!", "audioresample", "!"]);
        match puerto_audio {
            Some(p) => {
                c.arg("audio/x-raw,format=S16LE,rate=44100,channels=2,layout=interleaved");
                c.args(["!", "tcpclientsink", "host=127.0.0.1"]).arg(format!("port={p}")).arg("sync=true");
            }
            None => {
                c.arg("volume").arg(format!("volume={v:.2}"));
                c.args(["!", "autoaudiosink", "sync=true"]);
            }
        }
    }
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
}

/// Envía una señal (`STOP`, `CONT`) al proceso.
fn senal(pid: u32, nombre: &str) {
    // Con el sonido por la app, la pausa la hace el hilo de audio (no hace falta congelar).
    if pid == 0 || audio_por_app() {
        return;
    }
    crate::sistema::pausar_proceso(pid, nombre == "STOP");
}

/// Silencia (o no) la entrada de sonido de PulseAudio/PipeWire creada por el proceso `pid`.
/// Se hace en un hilo (pactl tarda unos milisegundos) y se reintenta por si la entrada aún no existe.
fn silenciar_proceso(pid: u32, mudo: bool) {
    // Con el sonido por la app el volumen se aplica allí; pactl solo existe en Linux.
    if pid == 0 || audio_por_app() {
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..6 {
            let Ok(salida) = Command::new("pactl")
                .args(["list", "sink-inputs"])
                .env("LC_ALL", "C")
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
            else {
                return;
            };
            let texto = String::from_utf8_lossy(&salida.stdout);
            let buscado = format!("application.process.id = \"{pid}\"");
            let mut actual: Option<String> = None;
            let mut encontrado: Option<String> = None;
            for l in texto.lines() {
                let l = l.trim();
                if let Some(n) = l.strip_prefix("Sink Input #") {
                    actual = Some(n.trim().to_string());
                } else if l == buscado {
                    encontrado = actual.clone();
                    break;
                }
            }
            if let Some(n) = encontrado {
                let _ = Command::new("pactl")
                    .args(["set-sink-input-mute", &n, if mudo { "1" } else { "0" }])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                return;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    });
}

fn matar(hijo: &Mutex<Option<Child>>) {
    if let Ok(mut h) = hijo.lock() {
        if let Some(mut c) = h.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

// ---------------------------------------------------------------------------
// Reproductor
// ---------------------------------------------------------------------------

/// Lo que comparten la interfaz, el hilo lector y el vigilante.
#[derive(Default)]
struct Compartido {
    ultimo: Mutex<Option<ColorImage>>,
    info: Mutex<Option<InfoVideo>>,
    hijo: Mutex<Option<Child>>,
    /// pid del proceso actual (0 = ninguno).
    pid: AtomicU32,
    /// Cuadros leídos en la vuelta actual.
    cuadros: AtomicU64,
    /// El proceso actual lleva rama de audio.
    con_sonido: AtomicBool,
    parar: AtomicBool,
    pausado: AtomicBool,
    silencio: AtomicBool,
    terminado: AtomicBool,
    error: AtomicBool,
    /// Milisegundos desde `origen` del último uso desde la interfaz (para el vigilante).
    uso: AtomicU64,
}

pub struct Reproductor {
    /// Clave del reproductor (normalmente el id del mensaje).
    pub id: String,
    pub ruta: PathBuf,
    pub bucle: bool,
    c: Arc<Compartido>,
    origen: Instant,
    textura: Option<TextureHandle>,
}

impl Reproductor {
    /// Arranca la reproducción de `ruta`. `ancho`/`alto`: tamaño conocido del video (0 = averiguarlo).
    /// `con_audio = false` no crea rama de sonido (GIF de WhatsApp). `bucle` vuelve a empezar al acabar.
    pub fn nuevo(id: &str, ruta: &Path, ancho: u32, alto: u32, con_audio: bool, bucle: bool) -> Self {
        Self::nuevo_con(id, ruta, ancho, alto, con_audio, bucle, false)
    }

    fn nuevo_con(id: &str, ruta: &Path, ancho: u32, alto: u32, con_audio: bool, bucle: bool, mudo: bool) -> Self {
        let c = Arc::new(Compartido::default());
        c.silencio.store(mudo, Ordering::SeqCst);
        let origen = Instant::now();

        // Hilo lector.
        let (c2, r) = (c.clone(), ruta.to_path_buf());
        std::thread::spawn(move || hilo_lector(c2, r, ancho, alto, con_audio, bucle));

        // Vigilante: si la interfaz deja de pedir la textura, se detiene todo.
        let c3 = c.clone();
        std::thread::spawn(move || {
            while !c3.parar.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(500));
                let uso = Duration::from_millis(c3.uso.load(Ordering::SeqCst));
                if origen.elapsed().saturating_sub(uso) > SIN_USO {
                    c3.parar.store(true, Ordering::SeqCst);
                    matar(&c3.hijo);
                }
            }
        });

        Reproductor { id: id.to_string(), ruta: ruta.to_path_buf(), bucle, c, origen, textura: None }
    }

    fn marcar_uso(&self) {
        self.c.uso.store(self.origen.elapsed().as_millis() as u64, Ordering::SeqCst);
    }

    fn fps(&self) -> f32 {
        self.c.info.lock().ok().and_then(|i| *i).map(|i| i.fps).unwrap_or(FPS_POR_DEFECTO)
    }

    /// Textura con el cuadro actual (None hasta que llega el primero). Pide redibujar sola.
    pub fn textura(&mut self, ctx: &egui::Context) -> Option<TextureHandle> {
        self.marcar_uso();
        let nuevo = self.c.ultimo.lock().ok().and_then(|mut s| s.take());
        if let Some(img) = nuevo {
            match &mut self.textura {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.textura = Some(ctx.load_texture(format!("video_{}", self.id), img, TextureOptions::LINEAR)),
            }
        }
        let quieto = self.pausado() || self.terminado() || self.error();
        // Pausado se sigue redibujando despacio para que el vigilante no lo detenga.
        let ms = if quieto { 500 } else { (1000.0 / self.fps().max(1.0)) as u64 };
        ctx.request_repaint_after(Duration::from_millis(ms.max(10)));
        self.textura.clone()
    }

    pub fn pausar(&mut self) {
        self.marcar_uso();
        if self.c.pausado.swap(true, Ordering::SeqCst) {
            return;
        }
        if self.c.con_sonido.load(Ordering::SeqCst) {
            senal(self.c.pid.load(Ordering::SeqCst), "STOP");
        }
    }

    pub fn reanudar(&mut self) {
        self.marcar_uso();
        if !self.c.pausado.swap(false, Ordering::SeqCst) {
            return;
        }
        if self.c.con_sonido.load(Ordering::SeqCst) {
            senal(self.c.pid.load(Ordering::SeqCst), "CONT");
        }
    }

    /// Pausa si está sonando y reanuda si está en pausa.
    pub fn alternar_pausa(&mut self) {
        if self.pausado() { self.reanudar() } else { self.pausar() }
    }

    pub fn pausado(&self) -> bool {
        self.c.pausado.load(Ordering::SeqCst)
    }

    /// Silencia o activa el sonido (sin reiniciar el video; ver la nota del módulo).
    pub fn silenciar(&mut self, mudo: bool) {
        if self.c.silencio.swap(mudo, Ordering::SeqCst) == mudo {
            return;
        }
        if self.c.con_sonido.load(Ordering::SeqCst) {
            silenciar_proceso(self.c.pid.load(Ordering::SeqCst), mudo);
        }
    }

    pub fn silenciado(&self) -> bool {
        self.c.silencio.load(Ordering::SeqCst)
    }

    /// (segundos transcurridos, duración en segundos; 0 si aún no se conoce).
    pub fn progreso(&self) -> (f32, f32) {
        let info = self.c.info.lock().ok().and_then(|i| *i).unwrap_or_default();
        let fps = if info.fps > 0.0 { info.fps } else { FPS_POR_DEFECTO };
        let t = self.c.cuadros.load(Ordering::SeqCst) as f32 / fps;
        let total = info.duracion;
        (if total > 0.0 { t.min(total) } else { t }, total)
    }

    /// El video llegó al final (nunca con `bucle`).
    pub fn terminado(&self) -> bool {
        self.c.terminado.load(Ordering::SeqCst)
    }

    /// No se pudo reproducir (sin GStreamer o archivo dañado).
    pub fn error(&self) -> bool {
        self.c.error.load(Ordering::SeqCst)
    }

    /// Ya salió algún cuadro.
    pub fn empezado(&self) -> bool {
        self.textura.is_some()
    }

    /// Detenido por el vigilante o por `detener`.
    fn parado(&self) -> bool {
        self.c.parar.load(Ordering::SeqCst)
    }
}

impl Drop for Reproductor {
    fn drop(&mut self) {
        self.c.parar.store(true, Ordering::SeqCst);
        // SIGKILL funciona también con el proceso congelado (SIGSTOP).
        matar(&self.c.hijo);
    }
}

fn hilo_lector(c: Arc<Compartido>, ruta: PathBuf, ancho: u32, alto: u32, con_audio: bool, bucle: bool) {
    let info = descubrir(&ruta);
    if let Ok(mut i) = c.info.lock() {
        *i = Some(info);
    }
    let (w, h) = if ancho > 0 && alto > 0 { dimensiones(ancho, alto) } else { dimensiones(info.ancho, info.alto) };
    let tam = w * h * 4;
    let mut buf = vec![0u8; tam];
    // Rama de audio si se pidió y el archivo la tiene (o no se sabe).
    let mut usar_audio = con_audio && (info.audio || !info.conocido);
    let paso = Duration::from_secs_f32(1.0 / info.fps.max(1.0));
    let mut fallos = 0;
    while !c.parar.load(Ordering::SeqCst) {
        let volumen = usar_audio.then(|| if c.silencio.load(Ordering::SeqCst) { 0.0 } else { 1.0 });
        // Sonido por la app (Windows/macOS): se abre el puerto antes de lanzar GStreamer.
        let mut puerto = None;
        if usar_audio && audio_por_app() {
            if let Ok(l) = std::net::TcpListener::bind("127.0.0.1:0") {
                puerto = l.local_addr().ok().map(|a| a.port());
                let c2 = c.clone();
                std::thread::spawn(move || hilo_audio_app(l, c2));
            }
        }
        let mut hijo = match lanzar(&ruta, w, h, volumen, puerto) {
            Ok(proceso) => proceso,
            Err(e) => {
                log::warn!("Video: no se pudo lanzar gst-launch-1.0: {e}");
                c.error.store(true, Ordering::SeqCst);
                return;
            }
        };
        let Some(mut salida) = hijo.stdout.take() else {
            let _ = hijo.kill();
            let _ = hijo.wait();
            c.error.store(true, Ordering::SeqCst);
            return;
        };
        c.pid.store(hijo.id(), Ordering::SeqCst);
        c.con_sonido.store(usar_audio, Ordering::SeqCst);
        if let Ok(mut g) = c.hijo.lock() {
            *g = Some(hijo);
        }
        // Si se pausó antes de que existiera el proceso, se congela ya.
        if usar_audio && c.pausado.load(Ordering::SeqCst) {
            senal(c.pid.load(Ordering::SeqCst), "STOP");
        }
        c.cuadros.store(0, Ordering::SeqCst);
        let mut leidos: u64 = 0;
        let mut siguiente = Instant::now();
        loop {
            if c.parar.load(Ordering::SeqCst) {
                break;
            }
            // Sin audio la pausa es no leer (GStreamer se bloquea al llenarse la tubería).
            if (!usar_audio || audio_por_app()) && c.pausado.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(30));
                siguiente = Instant::now();
                continue;
            }
            if salida.read_exact(&mut buf).is_err() {
                break;
            }
            leidos += 1;
            let img = ColorImage::from_rgba_unmultiplied([w, h], &buf);
            if let Ok(mut s) = c.ultimo.lock() {
                *s = Some(img);
            }
            c.cuadros.store(leidos, Ordering::SeqCst);
            crate::estado::redibujar();
            if !usar_audio {
                // Ritmo propio (sync=false): un cuadro cada 1/fps.
                siguiente += paso;
                let ahora = Instant::now();
                if siguiente > ahora {
                    std::thread::sleep(siguiente - ahora);
                } else if ahora - siguiente > Duration::from_millis(500) {
                    siguiente = ahora;
                }
            }
        }
        matar(&c.hijo);
        c.pid.store(0, Ordering::SeqCst);
        if c.parar.load(Ordering::SeqCst) {
            return;
        }
        if leidos == 0 {
            if usar_audio {
                // Quizá el archivo no tiene audio o no hay salida de sonido: sin rama de audio.
                usar_audio = false;
                continue;
            }
            fallos += 1;
            if fallos >= 2 {
                log::warn!("Video: {} no se pudo decodificar", ruta.display());
                c.error.store(true, Ordering::SeqCst);
                return;
            }
            std::thread::sleep(Duration::from_millis(300));
            continue;
        }
        fallos = 0;
        if !bucle {
            c.terminado.store(true, Ordering::SeqCst);
            crate::estado::redibujar();
            return;
        }
    }
}

// ---------------------------------------------------------------------------
// Reproductor activo (uno solo a la vez)
// ---------------------------------------------------------------------------

thread_local! {
    static ACTUAL: RefCell<Option<Reproductor>> = const { RefCell::new(None) };
}

/// Se asegura de que el reproductor activo sea el de `id` (si no, detiene el anterior y arranca
/// este). Llamarlo en cada cuadro es barato. Un reproductor terminado NO se reinicia solo: para
/// volver a empezar, `detener()` y llamar otra vez. `silencio` solo se usa al crearlo.
pub fn reproducir(id: &str, ruta: &Path, ancho: u32, alto: u32, con_audio: bool, bucle: bool, silencio: bool) {
    ACTUAL.with(|a| {
        let mut a = a.borrow_mut();
        let vale = a.as_ref().is_some_and(|r| r.id == id && r.ruta == ruta && !r.parado());
        if !vale {
            // Primero se suelta el anterior (mata su proceso) y luego se crea el nuevo.
            *a = None;
            *a = Some(Reproductor::nuevo_con(id, ruta, ancho, alto, con_audio, bucle, silencio));
        }
    });
}

/// Ejecuta `f` sobre el reproductor activo si es el de `id`.
pub fn con<R>(id: &str, f: impl FnOnce(&mut Reproductor) -> R) -> Option<R> {
    ACTUAL.with(|a| a.borrow_mut().as_mut().filter(|r| r.id == id).map(f))
}

/// Textura actual del reproductor de `id` (None si no es el activo o aún no hay cuadros).
pub fn textura(ctx: &egui::Context, id: &str) -> Option<TextureHandle> {
    con(id, |r| r.textura(ctx)).flatten()
}

/// ¿Es `id` el reproductor activo?
pub fn activo(id: &str) -> bool {
    ACTUAL.with(|a| a.borrow().as_ref().is_some_and(|r| r.id == id))
}

/// Detiene el reproductor activo (al cerrar el visor o cambiar de estado).
pub fn detener() {
    ACTUAL.with(|a| *a.borrow_mut() = None);
}

/// Detiene el reproductor activo solo si es el de `id`.
pub fn detener_si(id: &str) {
    ACTUAL.with(|a| {
        let mut a = a.borrow_mut();
        if a.as_ref().is_some_and(|r| r.id == id) {
            *a = None;
        }
    });
}
