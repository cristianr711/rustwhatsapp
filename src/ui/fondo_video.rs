//! Fondo animado del chat (video MP4/WebM/MKV/MOV o GIF), como los fondos de Hidamari.
//!
//! Se decodifica con GStreamer del sistema (`gst-launch-1.0`) en un proceso aparte que escribe
//! cuadros RGBA crudos por su salida estándar; un hilo los lee y deja el último listo. La interfaz
//! sube ese cuadro a una única textura (`TextureHandle::set`), así la memoria no crece. Cuando el
//! video termina, el hilo vuelve a lanzar el proceso (bucle infinito).
//!
//! Uso: `es_video(ruta)` para saber si una "imagen propia" es animada y `textura(ctx, ruta)` cada
//! cuadro para obtener la textura actual (pide redibujar sola).

use std::cell::RefCell;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use egui::{ColorImage, TextureHandle, TextureOptions};

/// Resolución a la que se decodifica (sobra para el área del chat y gasta poca CPU).
const ANCHO: usize = 960;
const ALTO: usize = 540;
const FPS: u32 = 24;

/// ¿La ruta es un fondo animado (video o GIF)?
pub fn es_video(ruta: &Path) -> bool {
    matches!(
        ruta.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("mp4" | "webm" | "mkv" | "mov" | "m4v" | "avi" | "gif")
    )
}

struct Reproductor {
    ruta: PathBuf,
    ultimo: Arc<Mutex<Option<ColorImage>>>,
    parar: Arc<AtomicBool>,
    hijo: Arc<Mutex<Option<Child>>>,
    textura: Option<TextureHandle>,
}

impl Drop for Reproductor {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::SeqCst);
        if let Ok(mut h) = self.hijo.lock() {
            if let Some(mut c) = h.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}

thread_local! {
    static ACTUAL: RefCell<Option<Reproductor>> = const { RefCell::new(None) };
}

fn lanzar(ruta: &Path) -> std::io::Result<Child> {
    let caps = format!("video/x-raw,format=RGBA,width={ANCHO},height={ALTO},pixel-aspect-ratio=1/1");
    crate::sistema::programa("gst-launch-1.0")
        .arg("-q")
        .arg("filesrc")
        .arg(format!("location={}", ruta.display()))
        .args(["!", "decodebin", "!", "videoscale", "add-borders=false", "!", "videoconvert", "!"])
        .arg(caps)
        .args(["!", "videorate", "!"])
        .arg(format!("video/x-raw,framerate={FPS}/1"))
        .args(["!", "fdsink", "fd=1", "sync=true"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

fn empezar(ruta: &Path) -> Reproductor {
    let ultimo: Arc<Mutex<Option<ColorImage>>> = Arc::new(Mutex::new(None));
    let parar = Arc::new(AtomicBool::new(false));
    let hijo: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
    let (u, pa, hi, r) = (ultimo.clone(), parar.clone(), hijo.clone(), ruta.to_path_buf());
    std::thread::spawn(move || {
        let tam = ANCHO * ALTO * 4;
        let mut buf = vec![0u8; tam];
        let mut fallos = 0;
        while !pa.load(Ordering::SeqCst) {
            let Ok(mut c) = lanzar(&r) else {
                log::warn!("Fondo animado: no se pudo lanzar gst-launch-1.0");
                return;
            };
            let Some(mut salida) = c.stdout.take() else { return };
            if let Ok(mut h) = hi.lock() {
                *h = Some(c);
            }
            let mut cuadros = 0;
            // `sync=true` en fdsink entrega los cuadros a su ritmo real (24 por segundo).
            while !pa.load(Ordering::SeqCst) && salida.read_exact(&mut buf).is_ok() {
                cuadros += 1;
                let img = ColorImage::from_rgba_unmultiplied([ANCHO, ALTO], &buf);
                if let Ok(mut s) = u.lock() {
                    *s = Some(img);
                }
                crate::estado::redibujar();
            }
            if let Ok(mut h) = hi.lock() {
                if let Some(mut c) = h.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
            // Si el archivo no da ni un cuadro varias veces seguidas, nos rendimos.
            if cuadros == 0 {
                fallos += 1;
                if fallos >= 3 {
                    log::warn!("Fondo animado: {} no se pudo decodificar", r.display());
                    return;
                }
                std::thread::sleep(Duration::from_millis(500));
            } else {
                fallos = 0;
            }
        }
    });
    Reproductor { ruta: ruta.to_path_buf(), ultimo, parar, hijo, textura: None }
}

/// Textura con el cuadro actual del fondo animado `ruta` (arranca el reproductor si hace falta).
pub fn textura(ctx: &egui::Context, ruta: &Path) -> Option<TextureHandle> {
    ACTUAL.with(|a| {
        let mut a = a.borrow_mut();
        if a.as_ref().is_none_or(|r| r.ruta != ruta) {
            *a = Some(empezar(ruta));
        }
        let r = a.as_mut()?;
        let nuevo = r.ultimo.lock().ok().and_then(|mut s| s.take());
        if let Some(img) = nuevo {
            match &mut r.textura {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => r.textura = Some(ctx.load_texture("fondo_animado", img, TextureOptions::LINEAR)),
            }
        }
        ctx.request_repaint_after(Duration::from_millis(1000 / FPS as u64));
        r.textura.clone()
    })
}

/// Detiene el fondo animado (al cambiar a otro tipo de fondo).
pub fn detener() {
    ACTUAL.with(|a| *a.borrow_mut() = None);
}

/// Miniatura PNG del primer cuadro (para el modo ambiente). Se guarda en la caché.
pub fn miniatura(ruta: &Path) -> Option<PathBuf> {
    let dir = dirs::cache_dir()?.join("whatsapp-rust-nativo").join("fondos");
    let _ = std::fs::create_dir_all(&dir);
    let nombre = ruta.file_stem()?.to_string_lossy().to_string();
    let destino = dir.join(format!("{nombre}-miniatura.png"));
    if destino.is_file() {
        return Some(destino);
    }
    let ok = crate::sistema::programa("gst-launch-1.0")
        .arg("-q")
        .arg("filesrc")
        .arg(format!("location={}", ruta.display()))
        .args(["!", "decodebin", "!", "videoconvert", "!", "videoscale", "!", "video/x-raw,width=192,height=108", "!"])
        .args(["pngenc", "snapshot=true", "!", "filesink"])
        .arg(format!("location={}", destino.display()))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    (ok && destino.is_file()).then_some(destino)
}
