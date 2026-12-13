//! WhatsApp nativo en Rust.
//!
//! Ventana nativa (tao/GTK) con el motor WebKit del sistema (wry) cargando
//! WhatsApp Web. Escaneas el QR una vez y la sesión queda guardada en
//! `~/.local/share/whatsapp-rust`, así que las siguientes veces entra directo.

use std::path::PathBuf;

use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Icon, WindowBuilder},
};
use wry::{
    NewWindowResponse, PermissionKind, PermissionResponse, WebContext, WebViewBuilder,
};

#[cfg(target_os = "linux")]
use tao::platform::unix::WindowExtUnix;
#[cfg(target_os = "linux")]
use wry::WebViewBuilderExtUnix;

const WHATSAPP_URL: &str = "https://web.whatsapp.com/";

/// WhatsApp Web solo acepta navegadores "soportados"; nos presentamos como Chrome.
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
(KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36";

/// Dominios que se abren dentro de la app. Todo lo demás va al navegador.
const DOMINIOS_INTERNOS: &[&str] = &[
    "web.whatsapp.com",
    "whatsapp.com",
    "whatsapp.net",
    "wa.me",
];

enum UserEvent {
    Titulo(String),
}

fn es_interno(url: &str) -> bool {
    if url.starts_with("blob:") || url.starts_with("data:") || url.starts_with("about:") {
        return true;
    }
    let host = url
        .split("://")
        .nth(1)
        .and_then(|r| r.split(['/', '?', '#']).next())
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("");
    DOMINIOS_INTERNOS
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

fn abrir_fuera(url: &str) {
    if let Err(e) = open::that_detached(url) {
        eprintln!("No se pudo abrir {url}: {e}");
    }
}

fn dir_datos() -> PathBuf {
    let dir = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("whatsapp-rust");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn dir_descargas() -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Icono verde redondo con un "bocadillo" blanco, generado en código.
fn icono() -> Option<Icon> {
    const N: u32 = 128;
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    let c = N as f32 / 2.0;
    for y in 0..N {
        for x in 0..N {
            let (dx, dy) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
            let d = (dx * dx + dy * dy).sqrt();
            let px = if d <= c - 1.0 {
                // aro blanco interior
                let r = c * 0.62;
                if (d - r).abs() < c * 0.09 || (dx < -r * 0.5 && dy > r * 0.5 && dx > -r * 1.05 && dy < r * 1.05 && (dx + dy).abs() < c * 0.12) {
                    [255, 255, 255, 255]
                } else {
                    [37, 211, 102, 255]
                }
            } else {
                [0, 0, 0, 0]
            };
            rgba.extend_from_slice(&px);
        }
    }
    Icon::from_rgba(rgba, N, N).ok()
}

fn main() -> wry::Result<()> {
    // WebKitGTK + algunos drivers dan pantalla en blanco con DMABUF; desactivarlo es inocuo.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY: aún no hay otros hilos.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("WhatsApp")
        .with_inner_size(LogicalSize::new(1200.0, 800.0))
        .with_min_inner_size(LogicalSize::new(480.0, 400.0))
        .with_window_icon(icono())
        .build(&event_loop)
        .expect("no se pudo crear la ventana");

    let mut contexto = WebContext::new(Some(dir_datos()));

    let builder = WebViewBuilder::new_with_web_context(&mut contexto)
        .with_url(WHATSAPP_URL)
        .with_user_agent(USER_AGENT)
        .with_clipboard(true)
        .with_autoplay(true)
        .with_hotkeys_zoom(true)
        .with_devtools(cfg!(debug_assertions))
        .with_document_title_changed_handler(move |t| {
            let _ = proxy.send_event(UserEvent::Titulo(t));
        })
        // Enlaces de chats a webs externas -> navegador del sistema.
        .with_navigation_handler(|url| {
            if es_interno(&url) {
                true
            } else {
                abrir_fuera(&url);
                false
            }
        })
        .with_new_window_req_handler(|url, _| {
            if !url.is_empty() && url != "about:blank" {
                abrir_fuera(&url);
            }
            NewWindowResponse::Deny
        })
        // Notificaciones, notas de voz y cámara.
        .with_permission_handler(|kind| match kind {
            PermissionKind::Notifications
            | PermissionKind::Microphone
            | PermissionKind::Camera => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
        // Archivos descargados -> ~/Descargas
        .with_download_started_handler(|_url, destino| {
            let nombre = destino
                .file_name()
                .map(|n| n.to_owned())
                .unwrap_or_else(|| "archivo".into());
            let mut ruta = dir_descargas().join(&nombre);
            let mut i = 1;
            while ruta.exists() {
                let p = PathBuf::from(&nombre);
                let stem = p.file_stem().unwrap_or_default().to_string_lossy();
                let ext = p
                    .extension()
                    .map(|e| format!(".{}", e.to_string_lossy()))
                    .unwrap_or_default();
                ruta = dir_descargas().join(format!("{stem} ({i}){ext}"));
                i += 1;
            }
            *destino = ruta;
            true
        })
        .with_download_completed_handler(|_url, ruta, ok| {
            if ok {
                if let Some(r) = ruta {
                    eprintln!("Descargado: {}", r.display());
                }
            }
        });

    #[cfg(target_os = "linux")]
    let _webview = builder.build_gtk(window.default_vbox().expect("tao sin vbox"))?;
    #[cfg(not(target_os = "linux"))]
    let _webview = builder.build(&window)?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(UserEvent::Titulo(t)) => {
                let t = if t.trim().is_empty() { "WhatsApp".into() } else { t };
                window.set_title(&t);
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    });
}
