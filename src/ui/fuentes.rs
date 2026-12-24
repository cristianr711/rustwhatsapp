//! Fuentes de la interfaz y packs de emojis.
//!
//! - Texto: Noto Sans (Linux), Segoe UI (Windows) o la fuente del sistema (macOS).
//! - Emojis: el pack elegido en Personalización (`Tema::pack_emojis`). Los packs libres se
//!   descargan al elegirlos a `<datos>/emojis/<id>.ttf` (no van en el repositorio). Los emojis del
//!   sistema (Noto en Linux, Segoe UI Emoji en Windows, Apple Color Emoji en macOS) no se descargan.
//! - Cada pack disponible se registra además como familia `emoji-<id>` para dibujar vistas previas.
//!
//! Los emojis de WhatsApp y los de Apple son propiedad de Meta y Apple: no se incluyen ni se
//! descargan. En macOS se pueden usar los de Apple porque ya están en el sistema del usuario.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use egui::FontFamily;

/// Un pack de emojis.
pub struct Pack {
    pub id: &'static str,
    pub nombre: &'static str,
    pub detalle: &'static str,
    /// `None` = viene con el sistema.
    pub url: Option<&'static str>,
    pub megas: f32,
    pub licencia: &'static str,
}

pub const PACKS: &[Pack] = &[
    Pack { id: "sistema", nombre: "Del sistema", detalle: SISTEMA_DETALLE, url: None, megas: 0.0, licencia: "" },
    Pack {
        id: "twemoji",
        nombre: "Twemoji",
        detalle: "Estilo de Twitter / X, plano y colorido",
        url: Some("https://github.com/mozilla/twemoji-colr/releases/download/v0.7.0/Twemoji.Mozilla.ttf"),
        megas: 1.4,
        licencia: "CC-BY 4.0 (Twitter) · Apache 2.0 (Mozilla)",
    },
    Pack {
        id: "openmoji",
        nombre: "OpenMoji",
        detalle: "Dibujados a mano, con contorno",
        url: Some("https://raw.githubusercontent.com/hfg-gmuend/openmoji/17.0.0/font/OpenMoji-color-glyf_colr_0/OpenMoji-color-glyf_colr_0.ttf"),
        megas: 2.6,
        licencia: "CC BY-SA 4.0 (HfG Schwäbisch Gmünd)",
    },
    Pack {
        id: "blobmoji",
        nombre: "Blobmoji",
        detalle: "Los «blobs» clásicos de Android",
        url: Some("https://github.com/C1710/blobmoji/releases/download/v15.0/Blobmoji.ttf"),
        megas: 12.2,
        licencia: "Apache 2.0 (Google, C1710)",
    },
    Pack {
        id: "fluent-plano",
        nombre: "Fluent plano",
        detalle: "Los de Microsoft, versión plana",
        url: Some("https://raw.githubusercontent.com/tetunori/fluent-emoji-webfont/v0.8.5/dist/FluentEmojiFlat.ttf"),
        megas: 25.0,
        licencia: "MIT (Microsoft)",
    },
    Pack {
        id: "fluent-3d",
        nombre: "Fluent 3D",
        detalle: "Los de Microsoft con relieve (pesado)",
        url: Some("https://raw.githubusercontent.com/tetunori/fluent-emoji-webfont/v0.8.5/dist/FluentEmojiColor.ttf"),
        megas: 83.0,
        licencia: "MIT (Microsoft)",
    },
];

#[cfg(target_os = "macos")]
const SISTEMA_DETALLE: &str = "Apple, como WhatsApp en iPhone";
#[cfg(target_os = "windows")]
const SISTEMA_DETALLE: &str = "Segoe UI Emoji de Windows";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const SISTEMA_DETALLE: &str = "Noto Color Emoji de Google";

pub fn pack(id: &str) -> Option<&'static Pack> {
    PACKS.iter().find(|p| p.id == id)
}

fn dir_packs() -> PathBuf {
    let d = crate::estado::dir_base().join("emojis");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn ruta_pack(id: &str) -> PathBuf {
    dir_packs().join(format!("{id}.ttf"))
}

/// Archivo de la fuente de emojis del sistema.
fn emoji_sistema() -> Option<PathBuf> {
    let candidatos: &[&str] = if cfg!(target_os = "windows") {
        &[r"C:\Windows\Fonts\seguiemj.ttf"]
    } else if cfg!(target_os = "macos") {
        &["/System/Library/Fonts/Apple Color Emoji.ttc"]
    } else {
        &[
            "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
            "/usr/share/fonts/noto/NotoColorEmoji.ttf",
            "/usr/share/fonts/google-noto-emoji/NotoColorEmoji.ttf",
            "/usr/share/fonts/noto-color-emoji/NotoColorEmoji.ttf",
        ]
    };
    candidatos.iter().map(PathBuf::from).find(|p| p.is_file())
}

/// Archivo de un pack (del sistema o descargado), si está disponible.
pub fn archivo(id: &str) -> Option<PathBuf> {
    if id == "sistema" {
        return emoji_sistema();
    }
    let r = ruta_pack(id);
    r.is_file().then_some(r)
}

pub fn disponible(id: &str) -> bool {
    archivo(id).is_some()
}

// ---------------------------------------------------------------------------
// Descargas
// ---------------------------------------------------------------------------

/// Progreso de las descargas en curso: id → fracción (0..1), o -1 si falló.
static PROGRESO: Mutex<Option<HashMap<String, f32>>> = Mutex::new(None);
/// Hay que volver a cargar las fuentes (terminó una descarga o cambió el pack).
static RECARGAR: AtomicBool = AtomicBool::new(false);
/// Pack con el que se cargaron las fuentes por última vez.
static CARGADO: Mutex<String> = Mutex::new(String::new());

fn poner_progreso(id: &str, v: Option<f32>) {
    let mut g = PROGRESO.lock().unwrap();
    let m = g.get_or_insert_with(HashMap::new);
    match v {
        Some(x) => {
            m.insert(id.to_string(), x);
        }
        None => {
            m.remove(id);
        }
    }
}

/// `Some(0..1)` mientras se descarga, `Some(-1)` si falló la última vez, `None` si no hay nada.
pub fn progreso(id: &str) -> Option<f32> {
    PROGRESO.lock().unwrap().as_ref().and_then(|m| m.get(id).copied())
}

/// Descarga un pack en segundo plano (si no se está descargando ya).
pub fn descargar(id: &'static str) {
    let Some(p) = pack(id) else { return };
    let Some(url) = p.url else { return };
    if progreso(id).is_some_and(|x| x >= 0.0) {
        return;
    }
    poner_progreso(id, Some(0.0));
    std::thread::spawn(move || {
        let res = (|| -> Result<(), String> {
            let mut r = ureq::get(url).call().map_err(|e| e.to_string())?;
            let total: u64 = r.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(0);
            let mut lector = r.body_mut().with_config().limit(200 * 1024 * 1024).reader();
            let tmp = ruta_pack(id).with_extension("parcial");
            let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 64 * 1024];
            let mut leidos: u64 = 0;
            loop {
                let n = lector.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                leidos += n as u64;
                if total > 0 {
                    poner_progreso(id, Some((leidos as f32 / total as f32).min(0.99)));
                    crate::estado::redibujar();
                }
            }
            drop(f);
            std::fs::rename(&tmp, ruta_pack(id)).map_err(|e| e.to_string())?;
            Ok(())
        })();
        match res {
            Ok(()) => {
                poner_progreso(id, None);
                RECARGAR.store(true, Ordering::SeqCst);
            }
            Err(e) => {
                log::warn!("No se pudo descargar el pack de emojis {id}: {e}");
                poner_progreso(id, Some(-1.0));
            }
        }
        crate::estado::redibujar();
    });
}

/// Borra un pack descargado (libera espacio).
pub fn borrar(id: &str) {
    if id != "sistema" {
        let _ = std::fs::remove_file(ruta_pack(id));
        RECARGAR.store(true, Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------------------
// Carga de fuentes
// ---------------------------------------------------------------------------

fn leer(r: &str) -> Option<Vec<u8>> {
    std::fs::read(r).ok()
}

/// Primer archivo que exista de la lista.
fn primero(rutas: &[&str]) -> Option<Vec<u8>> {
    rutas.iter().find_map(|r| leer(r))
}

/// Carga las fuentes de texto del sistema y el pack de emojis elegido.
pub fn cargar(ctx: &egui::Context) {
    let elegido = super::tema::con(|t| t.pack_emojis.clone());
    let elegido = if disponible(&elegido) { elegido } else { "sistema".to_string() };
    *CARGADO.lock().unwrap() = super::tema::con(|t| t.pack_emojis.clone());

    let mut f = egui::FontDefinitions::default();
    let mut normal = Vec::new();
    let mut gruesa = Vec::new();
    let texto = primero(&[
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        "/Library/Fonts/Arial Unicode.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
    ]);
    if let Some(b) = texto {
        f.font_data.insert("noto".into(), Arc::new(egui::FontData::from_owned(b)));
        normal.push("noto".to_string());
    }
    let negrita = primero(&[
        "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/noto/NotoSans-Bold.ttf",
        r"C:\Windows\Fonts\segoeuib.ttf",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    ]);
    if let Some(b) = negrita {
        f.font_data.insert("noto-b".into(), Arc::new(egui::FontData::from_owned(b)));
        gruesa.push("noto-b".to_string());
    }
    if let Some(b) = primero(&["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", r"C:\Windows\Fonts\seguisym.ttf"]) {
        f.font_data.insert("dejavu".into(), Arc::new(egui::FontData::from_owned(b)));
    }
    // Packs disponibles: cada uno como familia propia (vistas previas) y el elegido en el texto.
    for p in PACKS {
        if let Some(r) = archivo(p.id) {
            if let Ok(b) = std::fs::read(&r) {
                let nombre = format!("emoji-{}", p.id);
                f.font_data.insert(nombre.clone(), Arc::new(egui::FontData::from_owned(b)));
                f.families.insert(FontFamily::Name(nombre.clone().into()), vec![nombre]);
            }
        }
    }
    let emoji = format!("emoji-{elegido}");
    let prop = f.families.entry(FontFamily::Proportional).or_default();
    // Orden: texto, emojis a color del pack, emojis del sistema de respaldo, DejaVu (símbolos), egui.
    let mut lista: Vec<String> = normal.clone();
    for extra in [emoji.as_str(), "emoji-sistema", "dejavu"] {
        if f.font_data.contains_key(extra) {
            lista.push(extra.to_string());
        }
    }
    lista.extend(prop.iter().cloned());
    lista.dedup();
    *prop = lista.clone();
    let mut neg = gruesa;
    neg.extend(lista);
    neg.dedup();
    f.families.insert(FontFamily::Name("negrita".into()), neg);
    ctx.set_fonts(f);
}

/// Cada cuadro: recarga las fuentes si terminó una descarga o se cambió de pack.
pub fn atender(ctx: &egui::Context) {
    let actual = super::tema::con(|t| t.pack_emojis.clone());
    let cambio = *CARGADO.lock().unwrap() != actual;
    if RECARGAR.swap(false, Ordering::SeqCst) || cambio {
        cargar(ctx);
    }
}

/// Familia para dibujar la vista previa de un pack (si está disponible).
pub fn familia(id: &str) -> Option<FontFamily> {
    disponible(id).then(|| FontFamily::Name(format!("emoji-{id}").into()))
}
