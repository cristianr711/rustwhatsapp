//! WhatsApp 100% nativo en Rust.
//!
//! - Protocolo: whatsapp-rust (WebSocket + Noise + Signal, multi-dispositivo).
//! - Interfaz: egui/eframe dibujada con OpenGL. Sin navegador ni motor web.
//!
//! Escaneas el QR una vez; la sesión queda en `~/.local/share/whatsapp-rust-nativo`.

mod conexion;
mod estado;
mod ui;
mod media;
mod ipc;
mod llamadas;
mod sistema;

fn icono() -> egui::IconData {
    const N: u32 = 64;
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    let c = N as f32 / 2.0;
    for y in 0..N {
        for x in 0..N {
            let (dx, dy) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
            let d = (dx * dx + dy * dy).sqrt();
            let r = c * 0.6;
            let px = if d > c - 0.5 {
                [0, 0, 0, 0]
            } else if (d - r).abs() < c * 0.1 {
                [255, 255, 255, 255]
            } else {
                [37, 211, 102, 255]
            };
            rgba.extend_from_slice(&px);
        }
    }
    egui::IconData { rgba, width: N, height: N }
}

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let estado = estado::Estado::cargar();
    let tx = conexion::iniciar(estado.clone());
    // Control local para el servidor MCP (mcp/whatsapp_mcp.py).
    ipc::iniciar(estado.clone(), tx.clone());
    // Para pruebas: abrir un chat al iniciar sin marcarlo como leído.
    if let Ok(chat) = std::env::var("WHATSAPP_CHAT") {
        estado.lock().unwrap().abierto = Some(chat.clone());
        // Para pruebas: WHATSAPP_AUDIO=<id> descarga y decodifica una nota de voz (sin sonar).
        if let Ok(id_audio) = std::env::var("WHATSAPP_AUDIO") {
            let media = estado
                .lock()
                .unwrap()
                .datos
                .chats
                .get(&chat)
                .and_then(|c| c.mensajes.iter().find(|m| m.id == id_audio).and_then(|m| m.media.clone()));
            if let Some(media) = media {
                let tx2 = tx.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(12));
                    let _ = tx2.send(conexion::Comando::Reproducir { id: id_audio, media });
                });
            }
        }
        // Para pruebas: WHATSAPP_HISTORIAL=1 pide al teléfono el historial de ese chat.
        if std::env::var_os("WHATSAPP_HISTORIAL").is_some() {
            let tx2 = tx.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(15));
                let _ = tx2.send(conexion::Comando::Historial { chat, anteriores: false });
            });
        }
    }

    let opciones = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("WhatsApp")
            .with_app_id("whatsapp-rust")
            .with_inner_size([1100.0, 750.0])
            .with_min_inner_size([640.0, 420.0])
            .with_icon(icono()),
        ..Default::default()
    };

    eframe::run_native(
        "WhatsApp",
        opciones,
        Box::new(move |cc| {
            estado::registrar_ctx(cc.egui_ctx.clone());
            ui::aplicar_estilo(&cc.egui_ctx);
            Ok(Box::new(ui::App::new(estado, tx)))
        }),
    )
}
