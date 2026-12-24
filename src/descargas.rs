//! Guardar archivos recibidos en la carpeta de Descargas sin pisar los del usuario, y abrirlos sin
//! ejecutar nada peligroso.

use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Extensiones que al "abrirlas" ejecutan código en algún sistema. Se guardan, pero no se abren solas.
const PELIGROSAS: &[&str] = &[
    "exe", "msi", "msix", "bat", "cmd", "com", "scr", "pif", "cpl", "ps1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "lnk", "reg", "jar", "jnlp", "sh",
    "bash", "zsh", "run", "bin", "desktop", "appimage", "deb", "rpm", "flatpakref", "snap", "app", "command", "pkg", "dmg", "workflow", "scpt", "url", "website",
];

/// ¿Abrirlo podría ejecutar un programa? (mira la última extensión: "factura.pdf.exe" sí).
pub fn es_peligroso(nombre: &str) -> bool {
    let limpio = nombre.trim_end_matches(['.', ' ']);
    limpio.rsplit_once('.').is_some_and(|(_, e)| PELIGROSAS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Nombre válido en cualquier sistema a partir del que mandó el otro (no puede salirse de la carpeta).
pub fn nombre_seguro(nombre: &str) -> String {
    let limpio: String = nombre
        .chars()
        // Los caracteres de dirección de texto (U+202E…) disfrazan la extensión ("foto…exe.jpg").
        .filter(|c| !c.is_control() && !matches!(*c as u32, 0x200e | 0x200f | 0x202a..=0x202e | 0x2066..=0x2069))
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    let limpio = limpio.trim().trim_start_matches('.').trim_end_matches(['.', ' ']);
    if limpio.is_empty() {
        return "documento".into();
    }
    // Máximo ~150 letras, conservando la extensión.
    let (base, ext) = match limpio.rsplit_once('.') {
        Some((b, e)) if !b.is_empty() && e.chars().count() <= 10 => (b, format!(".{e}")),
        _ => (limpio, String::new()),
    };
    let base: String = base.chars().take(140).collect();
    format!("{base}{ext}")
}

/// Copia `origen` en `dir` como `nombre`. Si ya hay un archivo igual, lo reutiliza; si hay otro
/// distinto con ese nombre, usa "nombre (1).ext" (nunca lo sobrescribe).
pub fn guardar(dir: &Path, nombre: &str, origen: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let nombre = nombre_seguro(nombre);
    let (base, ext) = match nombre.rsplit_once('.') {
        Some((b, e)) if !b.is_empty() => (b.to_string(), format!(".{e}")),
        _ => (nombre.clone(), String::new()),
    };
    let mut de = File::open(origen)?;
    for n in 0..10_000 {
        let ruta = dir.join(if n == 0 { nombre.clone() } else { format!("{base} ({n}){ext}") });
        // `create_new` falla si existe: no hay forma de pisar nada, ni aunque aparezca justo ahora.
        match OpenOptions::new().write(true).create_new(true).open(&ruta) {
            Ok(mut a) => {
                // Si no cabe en el disco, que no quede medio archivo con pinta de bueno.
                if let Err(e) = std::io::copy(&mut de, &mut a) {
                    drop(a);
                    let _ = std::fs::remove_file(&ruta);
                    return Err(e);
                }
                return Ok(ruta);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if iguales(origen, &ruta).unwrap_or(false) {
                    return Ok(ruta);
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("hay demasiados archivos con ese nombre"))
}

/// ¿Tienen el mismo contenido? (los lee por partes: pueden ser muy grandes).
fn iguales(a: &Path, b: &Path) -> std::io::Result<bool> {
    let (ma, mb) = (std::fs::metadata(a)?, std::fs::metadata(b)?);
    if !mb.is_file() || ma.len() != mb.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    let (mut x, mut y) = (vec![0u8; 256 * 1024], vec![0u8; 256 * 1024]);
    loop {
        let n = a.read(&mut x)?;
        if n == 0 {
            return Ok(true);
        }
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
    }
}

/// Copia un archivo recibido a la carpeta Descargas y dice dónde quedó. Tarda lo que tarde el disco:
/// nunca en el hilo de la ventana.
pub fn a_descargas(nombre: &str, origen: &Path) -> Result<PathBuf, String> {
    let dir = dirs::download_dir().or_else(dirs::home_dir).ok_or("No se encontró la carpeta Descargas")?;
    guardar(&dir, nombre, origen).map_err(|e| format!("No se pudo guardar en Descargas: {e}"))
}

/// Guarda un documento recibido en Descargas y lo abre (salvo que pueda ejecutar código: entonces
/// solo abre la carpeta). Devuelve el aviso para el usuario, si hace falta.
pub fn guardar_y_abrir(nombre: &str, origen: &Path) -> Result<Option<String>, String> {
    let ruta = a_descargas(nombre, origen)?;
    if es_peligroso(&ruta.to_string_lossy()) {
        let _ = ruta.parent().map(open::that_detached);
        let n = ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        return Ok(Some(format!("«{n}» se guardó en Descargas, pero no se abrió: puede ejecutar programas. Ábrelo solo si confías en quien lo envió.")));
    }
    open::that_detached(&ruta).map_err(|e| format!("Se guardó en Descargas, pero no se pudo abrir: {e}"))?;
    Ok(None)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn nombres() {
        assert_eq!(nombre_seguro("Exámen año 2026.pdf"), "Exámen año 2026.pdf");
        assert_eq!(nombre_seguro("../../.bashrc"), "_.._.bashrc");
        assert_eq!(nombre_seguro("a/b\\c:d.txt"), "a_b_c_d.txt");
        assert_eq!(nombre_seguro("foto\u{202e}gpj.exe"), "fotogpj.exe");
        for vacio in ["", "   ", "...", "\n"] {
            assert_eq!(nombre_seguro(vacio), "documento");
        }
        let largo = nombre_seguro(&format!("{}.docx", "ñ".repeat(500)));
        assert!(largo.ends_with(".docx") && largo.chars().count() == 145);
    }

    #[test]
    fn peligrosos() {
        for si in ["virus.EXE", "factura.pdf.exe", "x.desktop", "a.sh", "b.lnk ", "c.js."] {
            assert!(es_peligroso(si), "{si}");
        }
        for no in ["factura.pdf", "exe", "foto.jpg", "notas.txt", "hoja.xlsx", "sin extension"] {
            assert!(!es_peligroso(no), "{no}");
        }
    }

    #[test]
    fn no_pisa_archivos_del_usuario() {
        let dir = std::env::temp_dir().join(format!("wa-descargas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let recibido = |n: &str, b: &[u8]| {
            let r = cache.join(n);
            std::fs::write(&r, b).unwrap();
            r
        };
        // Uno grande, para que la comparación por partes dé varias vueltas.
        let grande = vec![7u8; 700_000];
        let mut casi = grande.clone();
        *casi.last_mut().unwrap() = 8;
        std::fs::write(dir.join("tarea.docx"), b"lo mio").unwrap();
        let a = guardar(&dir, "tarea.docx", &recibido("1", &grande)).unwrap();
        assert_eq!(a.file_name().unwrap(), "tarea (1).docx");
        assert_eq!(std::fs::read(&a).unwrap(), grande);
        assert_eq!(std::fs::read(dir.join("tarea.docx")).unwrap(), b"lo mio");
        assert_eq!(guardar(&dir, "tarea.docx", &recibido("1", &grande)).unwrap(), a, "el mismo archivo no se duplica");
        assert_eq!(guardar(&dir, "tarea.docx", &recibido("2", &casi)).unwrap().file_name().unwrap(), "tarea (2).docx");
        assert_eq!(guardar(&dir, "sinext", &recibido("3", b"1")).unwrap().file_name().unwrap(), "sinext");
        assert!(guardar(&dir, "nada.pdf", &cache.join("no existe")).is_err());
        assert!(!dir.join("nada.pdf").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
