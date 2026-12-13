//! Grabadora de notas de voz (botón del micrófono de la barra de escribir), igual en Linux,
//! Windows y macOS: todo con GStreamer (`gst-launch-1.0`, lanzado con `sistema::programa`).
//!
//! - Proceso 1 (micrófono): `autoaudiosrc → PCM S16LE 48 kHz mono → stdout`.
//! - Un hilo lee ese PCM en bloques de 50 ms, calcula el nivel (para las ondas en vivo de la UI
//!   y para el `waveform` del mensaje) y, si no está en pausa, lo escribe en el stdin del…
//! - Proceso 2 (codificador): `stdin → rawaudioparse → opusenc → oggmux → archivo .ogg`.
//!
//! Al terminar se mata el micrófono; el hilo ve el fin del flujo y suelta el stdin del
//! codificador, que así recibe fin de flujo (EOS) y cierra bien el .ogg (funciona igual en
//! Windows, donde no hay señales). Luego se espera al codificador con límite de tiempo.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Frecuencia de muestreo del PCM que se graba.
const TASA: u64 = 48_000;
/// Muestras por bloque leído (50 ms).
const BLOQUE: usize = 2_400;
/// Niveles recientes que se guardan para dibujar las ondas en vivo.
const RECIENTES: usize = 120;
/// Valores del `waveform` de WhatsApp.
const BARRAS_ONDA: usize = 64;

/// Nota de voz terminada, lista para enviar.
#[derive(Clone, Debug)]
pub struct Grabacion {
    /// Archivo .ogg (Opus) en la caché.
    pub ruta: PathBuf,
    pub segundos: u32,
    /// 64 valores 0..=100 (campo `waveform` del AudioMessage).
    pub ondas: Vec<u8>,
}

/// Lo que comparten el hilo lector y la interfaz.
#[derive(Default)]
struct Datos {
    /// Muestras escritas en el codificador (= duración real de la nota).
    muestras: u64,
    /// Últimos niveles (0..1), uno por bloque de 50 ms, para la UI.
    recientes: VecDeque<f32>,
    /// Todos los niveles escritos (para el `waveform`).
    todos: Vec<f32>,
    pausado: bool,
    /// Llegó al menos un bloque del micrófono.
    hubo_audio: bool,
    /// El micrófono se cortó solo (sin que lo pidiéramos).
    cortado: bool,
}

struct Grabando {
    mic: Child,
    codificador: Child,
    hilo: Option<JoinHandle<()>>,
    ruta: PathBuf,
    datos: Arc<Mutex<Datos>>,
    inicio: Instant,
}

static GRABACION: Mutex<Option<Grabando>> = Mutex::new(None);
/// Último error (sin micrófono, GStreamer ausente…). La UI lo recoge con [`error`].
static ERROR: Mutex<Option<String>> = Mutex::new(None);

fn poner_error(t: impl Into<String>) {
    *ERROR.lock().unwrap_or_else(|e| e.into_inner()) = Some(t.into());
    crate::estado::redibujar();
}

/// Devuelve (y borra) el último error de la grabadora, si hubo.
pub fn error() -> Option<String> {
    ERROR.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// ¿Hay una grabación en curso?
pub fn grabando() -> bool {
    GRABACION.lock().map(|g| g.is_some()).unwrap_or(false)
}

/// Nivel 0..1 de un bloque de PCM (RMS en dB, de −50 dB a 0 dB).
fn nivel(muestras: &[i16]) -> f32 {
    if muestras.is_empty() {
        return 0.0;
    }
    let suma: f64 = muestras.iter().map(|&m| (m as f64) * (m as f64)).sum();
    let rms = (suma / muestras.len() as f64).sqrt() / 32768.0;
    if rms <= 0.0 {
        return 0.0;
    }
    let db = 20.0 * rms.log10();
    (((db + 50.0) / 50.0) as f32).clamp(0.0, 1.0)
}

/// Empieza a grabar. Si ya había una grabación, la descarta primero.
pub fn empezar() -> Result<(), String> {
    cancelar();
    let _ = error();
    if !crate::sistema::hay_programa("gst-launch-1.0") {
        return Err("Para grabar notas de voz hace falta GStreamer (gst-launch-1.0). Instálalo e inténtalo de nuevo.".into());
    }
    let nombre = format!("nota-{}.ogg", chrono::Utc::now().timestamp_millis());
    let ruta = crate::estado::dir_cache("grabaciones").join(nombre);
    let ruta_txt = ruta.to_string_lossy().replace('\\', "/");

    // Codificador primero (si falla, no se llega a abrir el micrófono).
    let mut codificador = crate::sistema::programa("gst-launch-1.0")
        .args([
            "-q",
            "fdsrc",
            "fd=0",
            "!",
            "rawaudioparse",
            "use-sink-caps=false",
            "format=pcm",
            "pcm-format=s16le",
            "sample-rate=48000",
            "num-channels=1",
            "!",
            "audioconvert",
            "!",
            "opusenc",
            "bitrate=32000",
            "!",
            "oggmux",
            "!",
            "filesink",
        ])
        .arg(format!("location={ruta_txt}"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("No se pudo iniciar el codificador de audio (gst-launch-1.0): {e}"))?;

    let mut mic = match crate::sistema::programa("gst-launch-1.0")
        .args([
            "-q",
            "autoaudiosrc",
            "!",
            "audioconvert",
            "!",
            "audioresample",
            "!",
            "audio/x-raw,format=S16LE,rate=48000,channels=1,layout=interleaved",
            "!",
            "fdsink",
            "fd=1",
            "sync=false",
        ])
        .stdout(Stdio::piped())
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(m) => m,
        Err(e) => {
            let _ = codificador.kill();
            let _ = codificador.wait();
            let _ = std::fs::remove_file(&ruta);
            return Err(format!("No se pudo abrir el micrófono: {e}"));
        }
    };

    let (Some(mut salida), Some(mut entrada)) = (mic.stdout.take(), codificador.stdin.take()) else {
        let _ = mic.kill();
        let _ = codificador.kill();
        let _ = mic.wait();
        let _ = codificador.wait();
        let _ = std::fs::remove_file(&ruta);
        return Err("No se pudo conectar con el micrófono".into());
    };

    let datos = Arc::new(Mutex::new(Datos::default()));
    let d2 = datos.clone();
    let hilo = std::thread::spawn(move || {
        let mut buf = vec![0u8; BLOQUE * 2];
        // `entrada` (stdin del codificador) vive en este hilo: al salir del bucle se suelta y
        // el codificador recibe fin de flujo.
        while salida.read_exact(&mut buf).is_ok() {
            let muestras: Vec<i16> = buf.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            let n = nivel(&muestras);
            let pausado = {
                let mut d = d2.lock().unwrap_or_else(|e| e.into_inner());
                d.hubo_audio = true;
                d.pausado
            };
            if pausado {
                continue;
            }
            if entrada.write_all(&buf).is_err() {
                break;
            }
            let mut d = d2.lock().unwrap_or_else(|e| e.into_inner());
            d.muestras += muestras.len() as u64;
            d.todos.push(n);
            d.recientes.push_back(n);
            while d.recientes.len() > RECIENTES {
                d.recientes.pop_front();
            }
            drop(d);
            crate::estado::redibujar();
        }
        let _ = entrada.flush();
        drop(entrada);
        // Si el micrófono terminó sin que lo pidiéramos, se avisa (la UI lo comprueba).
        d2.lock().unwrap_or_else(|e| e.into_inner()).cortado = true;
        crate::estado::redibujar();
    });

    *GRABACION.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Grabando { mic, codificador, hilo: Some(hilo), ruta, datos, inicio: Instant::now() });
    Ok(())
}

/// Detiene los procesos y espera a que el .ogg quede cerrado. Devuelve la grabación para que
/// el llamador decida si la conserva.
fn detener(mut g: Grabando) -> Grabando {
    let _ = g.mic.kill();
    let _ = g.mic.wait();
    if let Some(h) = g.hilo.take() {
        let _ = h.join();
    }
    // El codificador ya tiene fin de flujo: se le dan hasta 3 s para cerrar el archivo.
    let limite = Instant::now() + Duration::from_secs(3);
    loop {
        match g.codificador.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < limite => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = g.codificador.kill();
                let _ = g.codificador.wait();
                break;
            }
        }
    }
    g
}

/// Descarta la grabación en curso (borra el archivo).
pub fn cancelar() {
    let g = GRABACION.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(g) = g {
        let g = detener(g);
        let _ = std::fs::remove_file(&g.ruta);
    }
}

/// Pausa (`true`) o reanuda (`false`) la grabación: en pausa el micrófono sigue abierto pero
/// lo que llega no se guarda.
pub fn pausar(pausa: bool) {
    if let Some(g) = GRABACION.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        g.datos.lock().unwrap_or_else(|e| e.into_inner()).pausado = pausa;
    }
}

/// ¿Está en pausa?
pub fn pausado() -> bool {
    GRABACION
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|g| g.datos.lock().map(|d| d.pausado).unwrap_or(false)))
        .unwrap_or(false)
}

/// Termina la grabación. `None` si dura menos de 1 s (se descarta) o si falló (ver [`error`]).
pub fn terminar() -> Option<Grabacion> {
    let g = GRABACION.lock().unwrap_or_else(|e| e.into_inner()).take()?;
    let g = detener(g);
    let (muestras, todos, hubo_audio) = {
        let d = g.datos.lock().unwrap_or_else(|e| e.into_inner());
        (d.muestras, d.todos.clone(), d.hubo_audio)
    };
    let segundos_f = muestras as f64 / TASA as f64;
    let tam = std::fs::metadata(&g.ruta).map(|m| m.len()).unwrap_or(0);
    if !hubo_audio {
        let _ = std::fs::remove_file(&g.ruta);
        poner_error("No se recibió sonido del micrófono. Revisa que haya uno conectado y que la app tenga permiso para usarlo.");
        return None;
    }
    if segundos_f < 1.0 {
        let _ = std::fs::remove_file(&g.ruta);
        return None;
    }
    if tam == 0 {
        let _ = std::fs::remove_file(&g.ruta);
        poner_error("No se pudo guardar la nota de voz (falta el códec Opus de GStreamer: gst-plugins-base / opusenc).");
        return None;
    }
    Some(Grabacion { ruta: g.ruta, segundos: segundos_f.round().max(1.0) as u32, ondas: ondas_de(&todos) })
}

/// Reduce los niveles a 64 barras 0..=100 (normalizadas a la más alta, como WhatsApp).
fn ondas_de(niveles: &[f32]) -> Vec<u8> {
    if niveles.is_empty() {
        return vec![0; BARRAS_ONDA];
    }
    let mut barras = Vec::with_capacity(BARRAS_ONDA);
    for i in 0..BARRAS_ONDA {
        let a = i * niveles.len() / BARRAS_ONDA;
        let b = ((i + 1) * niveles.len() / BARRAS_ONDA).max(a + 1).min(niveles.len());
        let tramo = &niveles[a.min(niveles.len() - 1)..b];
        let media = tramo.iter().sum::<f32>() / tramo.len().max(1) as f32;
        barras.push(media);
    }
    let max = barras.iter().cloned().fold(0.0_f32, f32::max).max(0.05);
    barras.iter().map(|v| ((v / max) * 100.0).round().clamp(0.0, 100.0) as u8).collect()
}

/// Estado para la UI: duración grabada y niveles recientes (0..1, el último es el más nuevo).
/// `None` si no se está grabando. Si el micrófono se cortó solo (desconectado, sin permiso…),
/// cancela la grabación, deja el aviso en [`error`] y devuelve `None`.
pub fn estado() -> Option<(Duration, Vec<f32>)> {
    let mut guarda = GRABACION.lock().unwrap_or_else(|e| e.into_inner());
    let g = guarda.as_ref()?;
    let (muestras, recientes, cortado, hubo_audio) = {
        let d = g.datos.lock().unwrap_or_else(|e| e.into_inner());
        (d.muestras, d.recientes.iter().cloned().collect::<Vec<f32>>(), d.cortado, d.hubo_audio)
    };
    // Sin ningún dato del micrófono a los 4 s: no hay micrófono que funcione.
    let sin_mic = !hubo_audio && g.inicio.elapsed() > Duration::from_secs(4);
    if cortado || sin_mic {
        let tomada = guarda.take();
        drop(guarda);
        if let Some(g) = tomada {
            let g = detener(g);
            let _ = std::fs::remove_file(&g.ruta);
        }
        poner_error(if hubo_audio {
            "Se interrumpió la grabación: el micrófono dejó de enviar sonido."
        } else {
            "No se encontró un micrófono. Conecta uno (o da permiso a la app para usarlo) e inténtalo de nuevo."
        });
        return None;
    }
    Some((Duration::from_millis(muestras * 1000 / TASA), recientes))
}
