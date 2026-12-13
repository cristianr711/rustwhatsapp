//! Video de las videollamadas (la librería transporta H.264 ya codificado; aquí va la cámara y la
//! pantalla, todo con procesos `gst-launch-1.0`, igual que el audio de las llamadas).
//!
//! - Cámara → H.264 Constrained Baseline 640x480 @ 15 fps (lo que usa WhatsApp), SPS/PPS repetidos
//!   en cada IDR. La salida va por stdout y se parte en "access units" (un cuadro completo cada uno)
//!   usando los delimitadores AUD que pone x264. Una copia pequeña (vista propia, en espejo) llega por
//!   TCP local en RGBA.
//! - Compartir pantalla → misma salida (mismo canal hacia la librería); solo se relanza GStreamer
//!   con la pantalla como fuente (ximagesrc / d3d11screencapturesrc / avfvideosrc) a 1280x720.
//! - Video del otro → se lee el tamaño del SPS y se decodifica con `avdec_h264` a RGBA de ese tamaño
//!   (si cambia la resolución, el decodificador se reinicia en el siguiente cuadro clave).
//!
//! La interfaz lee los cuadros con [`cuadro_remoto`] y [`cuadro_propio`].

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use std::sync::Mutex;

use whatsapp_rust::voip::VideoFrame;

use crate::estado;

/// Tamaño de la vista propia (RGBA).
const PROPIO_W: usize = 240;
const PROPIO_H: usize = 180;
/// Pantalla compartida: tamaño que se manda (con bandas negras si no es 16:9) y su vista propia.
const PANTALLA_W: usize = 1280;
const PANTALLA_H: usize = 720;
const VISTA_PANTALLA_W: usize = 320;
const VISTA_PANTALLA_H: usize = 180;

/// Un cuadro listo para pintar.
#[derive(Clone)]
pub struct Cuadro {
    pub rgba: std::sync::Arc<Vec<u8>>,
    pub w: usize,
    pub h: usize,
    /// Sube con cada cuadro nuevo (para no volver a subir la textura si no cambió).
    pub n: u64,
    /// Cuándo llegó (si deja de llegar video, se muestra la foto del contacto).
    pub llegada: Instant,
}

static REMOTO: Mutex<Option<Cuadro>> = Mutex::new(None);
static PROPIO: Mutex<Option<Cuadro>> = Mutex::new(None);
/// Hace falta un cuadro clave del otro (el decodificador no puede empezar sin él): `llamadas.rs`
/// lo pide al teléfono con `request_peer_keyframe`.
static PEDIR_CLAVE: AtomicBool = AtomicBool::new(false);

/// ¿Hay que pedir un cuadro clave? (y borra la marca).
pub fn tomar_pedido_clave() -> bool {
    PEDIR_CLAVE.swap(false, Ordering::Relaxed)
}

/// Pide un cuadro clave (p. ej. cuando el otro vuelve a encender la cámara).
pub fn pedir_clave() {
    PEDIR_CLAVE.store(true, Ordering::Relaxed);
}

/// El video del otro se dejó de ver (apagó la cámara): se borra el último cuadro.
pub fn olvidar_remoto() {
    *REMOTO.lock().unwrap() = None;
    estado::redibujar();
}

/// Rotación del video del otro (cuartos de vuelta, 0..3), según los metadatos RTP.
static ORIENTACION: AtomicU8 = AtomicU8::new(0);

/// Proceso de la cámara o de la pantalla (se mata al apagarla o al cambiar de fuente).
static CAMARA: Mutex<Option<Child>> = Mutex::new(None);
/// Canal de H.264 hacia la librería. Es el MISMO aunque se cambie de cámara a pantalla (la librería
/// no se entera del cambio); se crea en [`abrir_fuente`] y se suelta en [`cerrar_camara`].
static SALIDA: Mutex<Option<async_channel::Sender<Vec<u8>>>> = Mutex::new(None);
/// Sube cada vez que se relanza la fuente: los hilos de un proceso viejo dejan de publicar.
static GENERACION: AtomicU64 = AtomicU64::new(0);
/// La fuente actual es la pantalla.
static EN_PANTALLA: AtomicBool = AtomicBool::new(false);
/// Pantalla: canal hacia el hilo que alimenta el decodificador (vive toda la llamada).
static PANTALLA: Mutex<Option<async_channel::Sender<VideoFrame>>> = Mutex::new(None);
/// Proceso decodificador actual.
static DECODIFICADOR: Mutex<Option<Child>> = Mutex::new(None);

pub fn cuadro_remoto() -> Option<Cuadro> {
    REMOTO.lock().unwrap().clone()
}

pub fn cuadro_propio() -> Option<Cuadro> {
    PROPIO.lock().unwrap().clone()
}

pub fn orientacion() -> u8 {
    ORIENTACION.load(Ordering::Relaxed) & 3
}

pub fn camara_encendida() -> bool {
    CAMARA.lock().unwrap().is_some()
}

fn matar(c: &Mutex<Option<Child>>) {
    if let Some(mut p) = c.lock().unwrap().take() {
        let _ = p.kill();
        let _ = p.wait();
    }
}

/// Elemento de GStreamer que lee la cámara en cada sistema.
fn fuente_camara() -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        // Variable para elegir otra cámara: WHATSAPP_CAMARA=/dev/video2
        let dev = std::env::var("WHATSAPP_CAMARA").unwrap_or_else(|_| "/dev/video0".into());
        if std::path::Path::new(&dev).exists() {
            return vec!["v4l2src".into(), format!("device={dev}")];
        }
        vec!["autovideosrc".into()]
    }
    #[cfg(target_os = "windows")]
    {
        vec!["mfvideosrc".into()]
    }
    #[cfg(target_os = "macos")]
    {
        vec!["avfvideosrc".into()]
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        vec!["autovideosrc".into()]
    }
}

/// Fuentes de pantalla a probar en orden (cada una es la lista de argumentos de gst-launch que va
/// antes del primer `!` de la tubería común).
fn fuentes_pantalla() -> Result<Vec<Vec<String>>, String> {
    #[allow(dead_code)]
    fn a(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }
    #[cfg(target_os = "linux")]
    {
        let hay = |var: &str| std::env::var_os(var).is_some_and(|v| !v.is_empty());
        if hay("DISPLAY") {
            // X11 (o XWayland).
            return Ok(vec![a(&["ximagesrc", "use-damage=false", "show-pointer=true"])]);
        }
        if hay("WAYLAND_DISPLAY") {
            // Wayland puro: sin el portal de captura (xdg-desktop-portal) no se sabe qué nodo de
            // PipeWire es la pantalla; un `pipewiresrc` sin nodo podría tomar la CÁMARA. Por eso solo
            // se intenta si se indica el nodo: WHATSAPP_PIPEWIRE_NODO=<id o nombre del nodo>.
            return match std::env::var("WHATSAPP_PIPEWIRE_NODO") {
                Ok(nodo) if !nodo.trim().is_empty() => {
                    Ok(vec![vec!["pipewiresrc".into(), format!("path={}", nodo.trim()), "always-copy=true".into()]])
                }
                _ => Err("en Wayland sin XWayland no se puede capturar la pantalla todavía (falta el portal de PipeWire)".into()),
            };
        }
        Err("no se encontró una pantalla para capturar (ni DISPLAY ni WAYLAND_DISPLAY)".into())
    }
    #[cfg(target_os = "windows")]
    {
        Ok(vec![
            a(&["d3d11screencapturesrc", "show-cursor=true", "!", "d3d11download"]),
            a(&["gdiscreencapsrc", "cursor=true"]),
        ])
    }
    #[cfg(target_os = "macos")]
    {
        // Necesita el permiso "Grabación de pantalla" en Ajustes del Sistema.
        Ok(vec![a(&["avfvideosrc", "capture-screen=true", "capture-screen-cursor=true"])])
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        Err("compartir pantalla no está disponible en este sistema".into())
    }
}

/// Resto de la tubería (después de la fuente): H.264 por stdout + vista propia RGBA por TCP.
/// Cámara: 640x480 @ 15 fps, en espejo en la vista. Pantalla: 1280x720 @ 15 fps (con bandas negras
/// si la pantalla no es 16:9, así no se deforma), más bitrate para que el texto se lea, sin espejo.
/// Los dos van a 15 fps porque la librería marca el tiempo RTP con un paso fijo de 15 fps.
fn tuberia(pantalla: bool, puerto: u16) -> String {
    if pantalla {
        format!(
            "! videorate ! video/x-raw,framerate=15/1 ! videoconvert ! videoscale add-borders=true \
             ! video/x-raw,width={PANTALLA_W},height={PANTALLA_H},pixel-aspect-ratio=1/1,format=I420 \
             ! tee name=t \
             t. ! queue max-size-buffers=2 leaky=downstream \
                ! x264enc tune=zerolatency speed-preset=ultrafast bitrate=2000 key-int-max=30 threads=2 aud=true \
                ! video/x-h264,profile=constrained-baseline,stream-format=byte-stream,alignment=au \
                ! h264parse config-interval=-1 ! video/x-h264,stream-format=byte-stream,alignment=au ! fdsink fd=1 sync=false \
             t. ! queue max-size-buffers=2 leaky=downstream ! videoscale add-borders=true \
                ! video/x-raw,width={VISTA_PANTALLA_W},height={VISTA_PANTALLA_H},pixel-aspect-ratio=1/1 \
                ! videoconvert ! video/x-raw,format=RGBA \
                ! tcpclientsink host=127.0.0.1 port={puerto} sync=false"
        )
    } else {
        format!(
            "! videoconvert ! videoscale ! videorate ! video/x-raw,width=640,height=480,framerate=15/1,format=I420 \
             ! tee name=t \
             t. ! queue max-size-buffers=2 leaky=downstream \
                ! x264enc tune=zerolatency speed-preset=ultrafast bitrate=700 key-int-max=30 threads=1 aud=true \
                ! video/x-h264,profile=constrained-baseline,stream-format=byte-stream,alignment=au \
                ! h264parse config-interval=-1 ! video/x-h264,stream-format=byte-stream,alignment=au ! fdsink fd=1 sync=false \
             t. ! queue max-size-buffers=2 leaky=downstream ! videoflip method=horizontal-flip ! videoscale \
                ! video/x-raw,width={PROPIO_W},height={PROPIO_H} ! videoconvert ! video/x-raw,format=RGBA \
                ! tcpclientsink host=127.0.0.1 port={puerto} sync=false"
        )
    }
}

/// Lanza `gst-launch-1.0` con `fuente` y conecta su H.264 al canal de salida actual ([`SALIDA`], el
/// mismo que ya tiene la librería) y su vista a [`PROPIO`]. Mata el proceso anterior. Cada proceso
/// nuevo empieza con SPS/PPS + cuadro clave (IDR), así el otro puede decodificar desde el cambio.
/// Con `esperar`, comprueba 1,5 s que no se cierre enseguida (fuente inexistente o sin permiso).
fn lanzar(fuente: &[String], pantalla: bool, esperar: bool) -> Result<(), String> {
    let tx = SALIDA.lock().unwrap().clone().ok_or("el video no está encendido")?;
    matar(&CAMARA);
    // Los hilos del proceso anterior dejan de publicar.
    let generacion = GENERACION.fetch_add(1, Ordering::Relaxed) + 1;
    *PROPIO.lock().unwrap() = None;
    let oyente = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("vista propia: {e}"))?;
    let puerto = oyente.local_addr().map_err(|e| e.to_string())?.port();

    let mut args: Vec<String> = vec!["-q".into()];
    args.extend(fuente.iter().cloned());
    args.extend(tuberia(pantalla, puerto).split_whitespace().map(String::from));
    let que = if pantalla { "la pantalla" } else { "la cámara" };
    let mut hijo = crate::sistema::programa("gst-launch-1.0")
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("no se pudo abrir {que} (gst-launch-1.0): {e}"))?;
    if esperar {
        let limite = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < limite {
            if let Ok(Some(st)) = hijo.try_wait() {
                return Err(format!("{} no arrancó ({st})", fuente.first().map(String::as_str).unwrap_or("?")));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let salida = hijo.stdout.take().ok_or("sin salida de video")?;
    *CAMARA.lock().unwrap() = Some(hijo);
    EN_PANTALLA.store(pantalla, Ordering::Relaxed);

    std::thread::spawn(move || partir_access_units(salida, tx, generacion));
    let (w, h) = if pantalla { (VISTA_PANTALLA_W, VISTA_PANTALLA_H) } else { (PROPIO_W, PROPIO_H) };
    std::thread::spawn(move || leer_vista(oyente, w, h, generacion));
    Ok(())
}

/// Recibe la vista propia (RGBA `w`x`h`) por TCP local hasta que el proceso cambie o se cierre.
fn leer_vista(oyente: TcpListener, w: usize, h: usize, generacion: u64) {
    // Espera la conexión con límite (si gst-launch falla, no deja el hilo colgado para siempre).
    let _ = oyente.set_nonblocking(true);
    let limite = Instant::now() + Duration::from_secs(15);
    let mut con = loop {
        match oyente.accept() {
            Ok((c, _)) => break c,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() > limite || GENERACION.load(Ordering::Relaxed) != generacion {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return,
        }
    };
    let _ = con.set_nonblocking(false);
    let tam = w * h * 4;
    let mut n = 0u64;
    loop {
        let mut buf = vec![0u8; tam];
        if con.read_exact(&mut buf).is_err() || GENERACION.load(Ordering::Relaxed) != generacion {
            break;
        }
        n += 1;
        *PROPIO.lock().unwrap() = Some(Cuadro { rgba: std::sync::Arc::new(buf), w, h, n, llegada: Instant::now() });
        estado::redibujar();
    }
}

/// Prueba las fuentes de pantalla del sistema hasta que una arranque.
fn lanzar_pantalla() -> Result<(), String> {
    let mut ultimo = String::from("sin fuentes");
    for f in fuentes_pantalla()? {
        match lanzar(&f, true, true) {
            Ok(()) => {
                log::info!("compartiendo pantalla con {}", f.first().map(String::as_str).unwrap_or("?"));
                return Ok(());
            }
            Err(e) => {
                log::warn!("compartir pantalla: {e}");
                ultimo = e;
            }
        }
    }
    Err(format!("No se pudo capturar la pantalla: {ultimo}"))
}

/// Enciende la cámara. Devuelve el canal de cuadros H.264 (uno por item) para la librería.
pub fn abrir_camara() -> Result<async_channel::Receiver<Vec<u8>>, String> {
    abrir_fuente(false)
}

/// Enciende el video con la cámara (`pantalla = false`) o con la pantalla. Crea un canal NUEVO para
/// la librería (para `start_video` / `resume_video` / `accept_video` / `.video(..)`). Bloquea hasta
/// 1,5 s por fuente si es la pantalla: llamarla fuera del hilo async.
pub fn abrir_fuente(pantalla: bool) -> Result<async_channel::Receiver<Vec<u8>>, String> {
    matar(&CAMARA);
    let (tx, rx) = async_channel::bounded::<Vec<u8>>(4);
    *SALIDA.lock().unwrap() = Some(tx);
    let res = if pantalla { lanzar_pantalla() } else { lanzar(&fuente_camara(), false, false) };
    if let Err(e) = res {
        *SALIDA.lock().unwrap() = None;
        EN_PANTALLA.store(false, Ordering::Relaxed);
        return Err(e);
    }
    log::info!("{} encendida", if pantalla { "pantalla" } else { "cámara" });
    Ok(rx)
}

/// Cambia la fuente del video que YA se está mandando (cámara ⇄ pantalla) sin tocar la llamada:
/// mismo canal hacia la librería, solo se relanza GStreamer (el proceso nuevo empieza con cuadro
/// clave). Si la pantalla no arranca, vuelve a la cámara y devuelve el error. Bloquea (hasta
/// 1,5 s por fuente de pantalla): llamarla fuera del hilo async.
pub fn cambiar_fuente(pantalla: bool) -> Result<(), String> {
    let vivo = SALIDA.lock().unwrap().as_ref().is_some_and(|t| !t.is_closed());
    if !vivo {
        return Err("el video no está encendido".into());
    }
    if pantalla {
        if let Err(e) = lanzar_pantalla() {
            // Que la llamada no se quede sin video.
            let _ = lanzar(&fuente_camara(), false, false);
            return Err(e);
        }
        Ok(())
    } else {
        lanzar(&fuente_camara(), false, false)?;
        log::info!("de vuelta a la cámara");
        Ok(())
    }
}

/// ¿El video que mando es la pantalla?
pub fn compartiendo_pantalla() -> bool {
    EN_PANTALLA.load(Ordering::Relaxed) && camara_encendida()
}

/// Solo vista de la cámara (para "Cámara" del menú de adjuntar: tomar una foto). 640x480, en espejo.
pub fn abrir_vista() -> Result<(), String> {
    const W: usize = 640;
    const H: usize = 480;
    matar(&CAMARA);
    let oyente = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("vista de cámara: {e}"))?;
    let puerto = oyente.local_addr().map_err(|e| e.to_string())?.port();
    let mut args: Vec<String> = vec!["-q".into()];
    args.extend(fuente_camara());
    let resto = format!(
        "! videoconvert ! videoscale ! videorate ! video/x-raw,width={W},height={H},framerate=20/1 \
         ! videoflip method=horizontal-flip ! videoconvert ! video/x-raw,format=RGBA \
         ! tcpclientsink host=127.0.0.1 port={puerto} sync=false"
    );
    args.extend(resto.split_whitespace().map(String::from));
    let hijo = crate::sistema::programa("gst-launch-1.0")
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("no se pudo abrir la cámara (gst-launch-1.0): {e}"))?;
    *CAMARA.lock().unwrap() = Some(hijo);
    *PROPIO.lock().unwrap() = None;
    std::thread::spawn(move || {
        let Ok((mut con, _)) = oyente.accept() else { return };
        let mut n = 0u64;
        loop {
            let mut buf = vec![0u8; W * H * 4];
            if con.read_exact(&mut buf).is_err() {
                break;
            }
            n += 1;
            *PROPIO.lock().unwrap() = Some(Cuadro { rgba: std::sync::Arc::new(buf), w: W, h: H, n, llegada: Instant::now() });
            estado::redibujar();
        }
    });
    Ok(())
}

/// Guarda el cuadro actual de la vista como JPEG (sin el espejo) y devuelve la ruta.
pub fn guardar_foto() -> Result<std::path::PathBuf, String> {
    let c = cuadro_propio().ok_or("La cámara todavía no muestra imagen")?;
    let img = image::RgbaImage::from_raw(c.w as u32, c.h as u32, (*c.rgba).clone()).ok_or("cuadro inválido")?;
    let img = image::imageops::flip_horizontal(&img);
    let ruta = estado::dir_cache("enviar").join(format!("foto-{}.jpg", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    image::DynamicImage::ImageRgba8(img)
        .to_rgb8()
        .save_with_format(&ruta, image::ImageFormat::Jpeg)
        .map_err(|e| format!("No se pudo guardar la foto: {e}"))?;
    Ok(ruta)
}

pub fn cerrar_camara() {
    GENERACION.fetch_add(1, Ordering::Relaxed);
    matar(&CAMARA);
    // Sin el último emisor el canal se cierra y la librería suelta la fuente.
    *SALIDA.lock().unwrap() = None;
    EN_PANTALLA.store(false, Ordering::Relaxed);
    *PROPIO.lock().unwrap() = None;
    estado::redibujar();
}

/// Lee el flujo Annex-B de x264 y manda un access unit por item (se corta en cada AUD, NAL 9).
/// Se quitan los AUD y SEI; quedan SPS/PPS/IDR/slices. Si la fuente cambió (`generacion` vieja),
/// deja de publicar para no mezclar cuadros de la cámara con los de la pantalla.
fn partir_access_units(mut salida: impl Read, tx: async_channel::Sender<Vec<u8>>, generacion: u64) {
    let mut buf: Vec<u8> = Vec::with_capacity(256 * 1024);
    let mut au: Vec<u8> = Vec::new();
    let mut tmp = vec![0u8; 64 * 1024];
    loop {
        let n = match salida.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        buf.extend_from_slice(&tmp[..n]);
        // Procesa todos los NAL completos (los que tienen otro código de inicio detrás).
        let inicios = codigos_inicio(&buf);
        if inicios.len() < 2 {
            continue;
        }
        for par in inicios.windows(2) {
            let (ini, cab) = par[0];
            let fin = par[1].0;
            let nal = &buf[ini + cab..fin];
            if nal.is_empty() {
                continue;
            }
            match nal[0] & 0x1f {
                9 => {
                    if !au.is_empty() {
                        let listo = std::mem::take(&mut au);
                        if tx.is_closed() || GENERACION.load(Ordering::Relaxed) != generacion {
                            return;
                        }
                        let _ = tx.try_send(listo);
                    }
                }
                6 => {}
                _ => {
                    au.extend_from_slice(&[0, 0, 0, 1]);
                    au.extend_from_slice(nal);
                }
            }
        }
        let ultimo = inicios.last().unwrap().0;
        buf.drain(..ultimo);
    }
    // El último access unit queda a medias al matar el proceso: no se manda.
}

/// Posiciones de los códigos de inicio (00 00 01 o 00 00 00 01): (posición, largo del código).
fn codigos_inicio(b: &[u8]) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    let mut i = 0;
    while i + 3 <= b.len() {
        if b[i] == 0 && b[i + 1] == 0 && b[i + 2] == 1 {
            if i > 0 && b[i - 1] == 0 {
                v.push((i - 1, 4));
            } else {
                v.push((i, 3));
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    v
}

// ---------------------------------------------------------------------------
// Video del otro
// ---------------------------------------------------------------------------

/// Canal para la librería (sumidero de video). Se crea una vez por llamada y se reutiliza
/// (activar/desactivar la cámara no lo cambia).
pub fn pantalla() -> async_channel::Sender<VideoFrame> {
    let mut p = PANTALLA.lock().unwrap();
    if let Some(tx) = p.as_ref() {
        if !tx.is_closed() {
            return tx.clone();
        }
    }
    let (tx, rx) = async_channel::bounded::<VideoFrame>(30);
    std::thread::spawn(move || alimentar_decodificador(rx));
    *p = Some(tx.clone());
    tx
}

/// Recibe access units, arranca el decodificador con el tamaño del SPS y le pasa los datos.
fn alimentar_decodificador(rx: async_channel::Receiver<VideoFrame>) {
    let mut entrada: Option<std::process::ChildStdin> = None;
    let mut tam: Option<(usize, usize)> = None;
    let mut contados = 0u64;
    while let Ok(cuadro) = rx.recv_blocking() {
        contados += 1;
        if contados == 1 || contados % 300 == 0 {
            log::info!(
                "video recibido: {contados} cuadros (clave={}, orientación={}, {} bytes)",
                cuadro.keyframe,
                cuadro.orientation,
                cuadro.data.len()
            );
        }
        ORIENTACION.store(cuadro.orientation & 3, Ordering::Relaxed);
        if let Some(t) = tamano_sps(&cuadro.data) {
            if tam != Some(t) || entrada.is_none() {
                log::info!("video recibido: {}x{}", t.0, t.1);
                entrada = arrancar_decodificador(t.0, t.1);
                tam = Some(t);
            }
        }
        let Some(e) = entrada.as_mut() else {
            // Llega video pero aún no hubo un cuadro clave con SPS: se le pide al teléfono.
            pedir_clave();
            continue;
        };
        if e.write_all(&cuadro.data).is_err() {
            entrada = None;
            tam = None;
            pedir_clave();
        }
    }
    matar(&DECODIFICADOR);
    *REMOTO.lock().unwrap() = None;
}

fn arrancar_decodificador(w: usize, h: usize) -> Option<std::process::ChildStdin> {
    matar(&DECODIFICADOR);
    // Si es muy grande, se reduce a la mitad para no gastar memoria de más.
    let (ow, oh) = if w > 960 { (w / 2 & !1, h / 2 & !1) } else { (w, h) };
    let caps = format!("video/x-raw,format=RGBA,width={ow},height={oh}");
    let mut hijo = crate::sistema::programa("gst-launch-1.0")
        .args([
            "-q", "fdsrc", "fd=0", "!", "h264parse", "!", "avdec_h264", "!", "videoconvert", "!", "videoscale", "!", &caps, "!",
            "fdsink", "fd=1", "sync=false",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| log::warn!("decodificador de video: {e}"))
        .ok()?;
    let entrada = hijo.stdin.take()?;
    let mut salida = hijo.stdout.take()?;
    *DECODIFICADOR.lock().unwrap() = Some(hijo);
    std::thread::spawn(move || {
        let tam = ow * oh * 4;
        let mut n = 0u64;
        loop {
            let mut buf = vec![0u8; tam];
            if salida.read_exact(&mut buf).is_err() {
                break;
            }
            n += 1;
            *REMOTO.lock().unwrap() = Some(Cuadro { rgba: std::sync::Arc::new(buf), w: ow, h: oh, n, llegada: Instant::now() });
            estado::redibujar();
        }
    });
    Some(entrada)
}

/// Apaga todo (al terminar la llamada).
pub fn cerrar_todo() {
    GENERACION.fetch_add(1, Ordering::Relaxed);
    matar(&CAMARA);
    *SALIDA.lock().unwrap() = None;
    EN_PANTALLA.store(false, Ordering::Relaxed);
    *PANTALLA.lock().unwrap() = None;
    matar(&DECODIFICADOR);
    *REMOTO.lock().unwrap() = None;
    *PROPIO.lock().unwrap() = None;
    ORIENTACION.store(0, Ordering::Relaxed);
    estado::redibujar();
}

// ---------------------------------------------------------------------------
// Lectura del tamaño en el SPS (H.264)
// ---------------------------------------------------------------------------

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<u32> {
        let byte = *self.d.get(self.pos / 8)?;
        let b = (byte >> (7 - self.pos % 8)) & 1;
        self.pos += 1;
        Some(b as u32)
    }
    fn bits(&mut self, n: u32) -> Option<u32> {
        let mut v = 0;
        for _ in 0..n {
            v = (v << 1) | self.bit()?;
        }
        Some(v)
    }
    fn ue(&mut self) -> Option<u32> {
        let mut ceros = 0;
        while self.bit()? == 0 {
            ceros += 1;
            if ceros > 31 {
                return None;
            }
        }
        Some((1u32 << ceros) - 1 + self.bits(ceros)?)
    }
    fn se(&mut self) -> Option<i32> {
        let v = self.ue()?;
        Some(if v % 2 == 1 { v.div_ceil(2) as i32 } else { -((v / 2) as i32) })
    }
}

/// Ancho y alto (ya recortados) del primer SPS que haya en el access unit.
fn tamano_sps(au: &[u8]) -> Option<(usize, usize)> {
    let inicios = codigos_inicio(au);
    for (k, &(ini, cab)) in inicios.iter().enumerate() {
        let fin = inicios.get(k + 1).map(|x| x.0).unwrap_or(au.len());
        let nal = au.get(ini + cab..fin)?;
        if nal.first().map(|b| b & 0x1f) == Some(7) {
            // Quita los bytes de prevención (00 00 03).
            let mut rbsp = Vec::with_capacity(nal.len());
            let mut ceros = 0;
            for &b in &nal[1..] {
                if ceros >= 2 && b == 3 {
                    ceros = 0;
                    continue;
                }
                ceros = if b == 0 { ceros + 1 } else { 0 };
                rbsp.push(b);
            }
            return leer_sps(&rbsp);
        }
    }
    None
}

fn leer_sps(d: &[u8]) -> Option<(usize, usize)> {
    let mut r = Bits { d, pos: 0 };
    let perfil = r.bits(8)?;
    r.bits(16)?; // restricciones + nivel
    r.ue()?; // sps id
    let mut chroma = 1;
    if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&perfil) {
        chroma = r.ue()?;
        if chroma == 3 {
            r.bit()?;
        }
        r.ue()?;
        r.ue()?;
        r.bit()?;
        if r.bit()? == 1 {
            let listas = if chroma == 3 { 12 } else { 8 };
            for i in 0..listas {
                if r.bit()? == 1 {
                    let tam = if i < 6 { 16 } else { 64 };
                    let (mut ultimo, mut siguiente) = (8i32, 8i32);
                    for _ in 0..tam {
                        if siguiente != 0 {
                            siguiente = (ultimo + r.se()? + 256) % 256;
                        }
                        if siguiente != 0 {
                            ultimo = siguiente;
                        }
                    }
                }
            }
        }
    }
    r.ue()?; // log2_max_frame_num
    match r.ue()? {
        0 => {
            r.ue()?;
        }
        1 => {
            r.bit()?;
            r.se()?;
            r.se()?;
            for _ in 0..r.ue()? {
                r.se()?;
            }
        }
        _ => {}
    }
    r.ue()?; // max_num_ref_frames
    r.bit()?;
    let w_mbs = r.ue()? + 1;
    let h_map = r.ue()? + 1;
    let frame_mbs_only = r.bit()?;
    if frame_mbs_only == 0 {
        r.bit()?;
    }
    r.bit()?; // direct_8x8
    let mut w = (w_mbs * 16) as i64;
    let mut h = ((2 - frame_mbs_only) * h_map * 16) as i64;
    if r.bit()? == 1 {
        let (izq, der, arr, aba) = (r.ue()? as i64, r.ue()? as i64, r.ue()? as i64, r.ue()? as i64);
        let (cx, cy) = match chroma {
            0 => (1, 2 - frame_mbs_only as i64),
            1 => (2, 2 * (2 - frame_mbs_only as i64)),
            2 => (2, 2 - frame_mbs_only as i64),
            _ => (1, 2 - frame_mbs_only as i64),
        };
        w -= cx * (izq + der);
        h -= cy * (arr + aba);
    }
    if w <= 0 || h <= 0 || w > 4096 || h > 4096 {
        return None;
    }
    Some((w as usize, h as usize))
}

#[cfg(test)]
mod pruebas {
    #[test]
    fn sps_640x480() {
        // SPS real de x264 (cámara del usuario, 640x480 constrained baseline).
        let au = [0u8, 0x00, 0x00, 0x01, 0x67, 0x42, 0xc0, 0x16, 0xda, 0x02, 0x80, 0xf6, 0xc0, 0x5a, 0x80, 0x83, 0x03, 0x20, 0x00, 0x00, 0x03, 0x00, 0x20, 0x00, 0x00, 0x03, 0x03, 0xd1, 0xe2, 0xc5, 0xd4];
        assert_eq!(super::tamano_sps(&au), Some((640, 480)));
    }
}

/// Prueba sin llamar a nadie: mi cámara → H.264 → decodificador → "video del otro".
pub fn prueba_espejo(estado: estado::Compartido) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(4));
        // WHATSAPP_PRUEBA_VIDEO=pantalla: igual, pero mandando la pantalla.
        let con_pantalla = std::env::var("WHATSAPP_PRUEBA_VIDEO").is_ok_and(|v| v == "pantalla");
        let cam = match abrir_fuente(con_pantalla) {
            Ok(c) => c,
            Err(e) => {
                log::warn!("prueba de video: {e}");
                return;
            }
        };
        let pantalla = pantalla();
        {
            let mut e = estado.lock().unwrap();
            let jid = e.datos.yo.clone();
            e.llamada = Some(estado::EstadoLlamada {
                jid,
                video: true,
                camara: !con_pantalla,
                compartiendo: con_pantalla,
                video_remoto: true,
                inicio: Some(std::time::Instant::now()),
                ..Default::default()
            });
        }
        estado::redibujar();
        let mut n = 0u64;
        while let Ok(au) = cam.recv_blocking() {
            n += 1;
            let clave = codigos_inicio(&au).iter().any(|&(i, c)| au.get(i + c).map(|b| b & 0x1f) == Some(5));
            if n == 1 || n % 60 == 0 {
                log::info!("prueba de video: {n} cuadros (clave={clave}, {} bytes)", au.len());
            }
            let cuadro = VideoFrame::builder().data(au).keyframe(clave).orientation(0).timestamp(0).generation(0).build();
            if pantalla.send_blocking(cuadro).is_err() {
                break;
            }
        }
    });
}
