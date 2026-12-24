//! Lo que depende del sistema operativo (Linux, Windows, macOS), en un solo sitio:
//! - `programa(nombre)`: lanza herramientas externas (GStreamer, pdftoppm, LibreOffice…) buscándolas
//!   en el PATH y en las carpetas donde las dejan sus instaladores en cada sistema. En Windows
//!   además evita que se abra una consola negra por cada proceso.
//! - `elegir_archivo(…)`: diálogo nativo para elegir un archivo (zenity en Linux, el del sistema
//!   en Windows/macOS con `rfd`).
//! - `pausar_proceso(…)`: congela/reanuda un proceso (solo Unix; en Windows devuelve `false`).

use std::path::{Path, PathBuf};
use std::process::Command;

/// Carpetas extra donde buscar programas, además del PATH.
fn carpetas_extra() -> Vec<PathBuf> {
    #[allow(unused_mut)]
    let mut v: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "windows")]
    {
        for var in ["GSTREAMER_1_0_ROOT_MSVC_X86_64", "GSTREAMER_1_0_ROOT_X86_64", "GSTREAMER_1_0_ROOT_MINGW_X86_64"] {
            if let Some(r) = std::env::var_os(var) {
                v.push(PathBuf::from(r).join("bin"));
            }
        }
        v.push(PathBuf::from(r"C:\gstreamer\1.0\msvc_x86_64\bin"));
        v.push(PathBuf::from(r"C:\gstreamer\1.0\mingw_x86_64\bin"));
        v.push(PathBuf::from(r"C:\Program Files\gstreamer\1.0\msvc_x86_64\bin"));
        v.push(PathBuf::from(r"C:\Program Files\LibreOffice\program"));
        v.push(PathBuf::from(r"C:\Program Files (x86)\LibreOffice\program"));
        v.push(PathBuf::from(r"C:\Program Files\poppler\Library\bin"));
        if let Some(u) = std::env::var_os("USERPROFILE") {
            v.push(PathBuf::from(&u).join(r"scoop\shims"));
        }
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            v.push(PathBuf::from(l).join(r"Microsoft\WinGet\Links"));
        }
        // Junto al ejecutable (por si se distribuye con las herramientas al lado).
        if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) {
            v.push(d.join("gstreamer").join("bin"));
            v.push(d.join("poppler").join("bin"));
            v.push(d);
        }
    }
    #[cfg(target_os = "macos")]
    {
        v.push(PathBuf::from("/opt/homebrew/bin"));
        v.push(PathBuf::from("/usr/local/bin"));
        v.push(PathBuf::from("/Library/Frameworks/GStreamer.framework/Versions/1.0/bin"));
        v.push(PathBuf::from("/Applications/LibreOffice.app/Contents/MacOS"));
    }
    v
}

/// Ruta completa de un programa (o el nombre tal cual si no se encuentra: lo buscará el sistema).
pub fn ruta_programa(nombre: &str) -> PathBuf {
    let con_ext = if cfg!(target_os = "windows") && !nombre.ends_with(".exe") { format!("{nombre}.exe") } else { nombre.to_string() };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    dirs.extend(carpetas_extra());
    for d in dirs {
        let c = d.join(&con_ext);
        if c.is_file() {
            return c;
        }
    }
    PathBuf::from(con_ext)
}

/// ¿Está instalado ese programa?
pub fn hay_programa(nombre: &str) -> bool {
    ruta_programa(nombre).is_absolute()
}

/// `Command` listo para lanzar un programa externo (sin consola en Windows).
pub fn programa(nombre: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(ruta_programa(nombre));
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Filtro de un diálogo: (nombre, extensiones sin punto).
pub type Filtro<'a> = (&'a str, &'a [&'a str]);

/// Diálogo nativo para elegir un archivo. Bloquea: llámalo desde un hilo aparte.
/// `Err` si no hay forma de mostrar un diálogo; `Ok(None)` si el usuario canceló.
pub fn elegir_archivo(titulo: &str, filtros: &[Filtro], inicio: Option<&Path>) -> Result<Option<PathBuf>, String> {
    #[cfg(target_os = "linux")]
    {
        let mut cmd = Command::new("zenity");
        cmd.arg("--file-selection").arg(format!("--title={titulo}"));
        for (nombre, exts) in filtros {
            let patrones: Vec<String> = exts.iter().flat_map(|e| [format!("*.{e}"), format!("*.{}", e.to_uppercase())]).collect();
            cmd.arg(format!("--file-filter={nombre} | {}", patrones.join(" ")));
        }
        if let Some(d) = inicio {
            cmd.arg(format!("--filename={}/", d.display()));
        }
        let salida = cmd.stderr(std::process::Stdio::null()).output().map_err(|e| format!("no se pudo abrir el explorador de archivos (zenity): {e}"))?;
        if !salida.status.success() {
            return Ok(None);
        }
        let t = String::from_utf8_lossy(&salida.stdout).trim().to_string();
        Ok((!t.is_empty()).then(|| PathBuf::from(t)))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let mut d = rfd::FileDialog::new().set_title(titulo);
        for (nombre, exts) in filtros {
            d = d.add_filter(*nombre, exts);
        }
        if let Some(i) = inicio {
            d = d.set_directory(i);
        }
        Ok(d.pick_file())
    }
}

/// Congela (`true`) o reanuda (`false`) un proceso. Devuelve si se pudo.
pub fn pausar_proceso(pid: u32, pausar: bool) -> bool {
    #[cfg(unix)]
    {
        Command::new("kill")
            .arg(if pausar { "-STOP" } else { "-CONT" })
            .arg(pid.to_string())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        let _ = (pid, pausar);
        false
    }
}

/// Archivo de inicio automático del escritorio (freedesktop).
fn ruta_inicio() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("autostart").join("whatsapp-rust.desktop"))
}

/// ¿Está puesta para arrancar al iniciar sesión en el equipo?
pub fn inicia_con_el_equipo() -> bool {
    cfg!(target_os = "linux") && ruta_inicio().is_some_and(|r| r.is_file())
}

/// Pone o quita el arranque automático (la app arranca oculta en la bandeja).
pub fn iniciar_con_el_equipo(si: bool) -> Result<(), String> {
    let ruta = ruta_inicio().ok_or("no se encontró la carpeta de configuración")?;
    if !si {
        return match std::fs::remove_file(&ruta) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // En `Exec=` las comillas, la barra invertida, `$` y el acento grave van escapados; `%` se duplica.
    let mut exec = String::new();
    for c in exe.to_string_lossy().chars() {
        match c {
            '"' | '$' | '`' => exec.extend(['\\', '\\', c]),
            '\\' => exec.push_str("\\\\\\\\"),
            '%' => exec.push_str("%%"),
            c => exec.push(c),
        }
    }
    if let Some(d) = ruta.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let t = format!("[Desktop Entry]\nType=Application\nName=WhatsApp\nExec=\"{exec}\" --oculto\nIcon=whatsapp-rust\nTerminal=false\nX-GNOME-Autostart-enabled=true\n");
    std::fs::write(&ruta, t).map_err(|e| e.to_string())
}
