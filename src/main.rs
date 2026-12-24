//! WhatsApp 100% nativo en Rust.
//!
//! - Protocolo: whatsapp-rust (WebSocket + Noise + Signal, multi-dispositivo).
//! - Interfaz: egui/eframe dibujada con OpenGL. Sin navegador ni motor web.
//!
//! Escaneas el QR una vez; la sesión queda en `~/.local/share/whatsapp-rust-nativo`.

mod almacen;
mod compartido;
mod conexion;
mod estado;
mod ui;
mod media;
mod ipc;
mod listas;
mod llamadas;
mod sistema;
mod videollamada;
mod adjuntos;
mod notificaciones;
mod grabadora;
mod encuestas;
mod eventos;
mod demo;
#[cfg(target_os = "linux")]
mod dbus;
mod descargas;
mod envios;
mod escritorio;
mod instancia;
mod sonido;
mod formato;
mod grupos;

fn icono() -> egui::IconData {
    // Icono de la app (assets/whatsapp.png, el mismo del banner), incluido en el ejecutable.
    let img = image::load_from_memory(include_bytes!("../assets/whatsapp.png"))
        .map(|i| i.thumbnail(256, 256).to_rgba8())
        .unwrap_or_else(|_| image::RgbaImage::new(1, 1));
    let (width, height) = img.dimensions();
    egui::IconData { rgba: img.into_raw(), width, height }
}

fn main() -> eframe::Result {
    // Registro: a la terminal y también a <datos>/registro.log (la app abierta desde el menú no tiene
    // terminal; así se puede ver por qué falló una llamada, etc.). Las llamadas se registran con detalle.
    let mut registro = env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn,whatsapp_rust::voip=info,wacore::voip_control=info,whatsapp=info"),
    );
    let ruta_log = estado::dir_base().join("registro.log");
    // Si el registro creció mucho, se empieza de cero.
    if std::fs::metadata(&ruta_log).map(|m| m.len() > 5_000_000).unwrap_or(false) {
        let _ = std::fs::remove_file(&ruta_log);
    }
    if let Ok(archivo) = std::fs::OpenOptions::new().create(true).append(true).open(&ruta_log) {
        registro.target(env_logger::Target::Pipe(Box::new(archivo)));
    }
    registro.format_timestamp_secs().init();

    if !demo::activo() {
        match instancia::reclamar() {
            instancia::Turno::Mio => {}
            instancia::Turno::Ocupado => {
                eprintln!("WhatsApp ya está abierto: se muestra esa ventana.");
                return Ok(());
            }
            instancia::Turno::VersionVieja => {
                let texto = "Sigue abierta la versión anterior de WhatsApp Rust. Ciérrala y vuelve a abrir la app para usar la nueva.";
                eprintln!("{texto}");
                notificaciones::simple_y_esperar("Cierra WhatsApp para actualizarlo", texto);
                return Ok(());
            }
        }
    }
    escritorio::iniciar();
    let oculto = std::env::args().any(|a| a == "--oculto");

    estado::limpiar_cuentas();
    let estado = estado::Estado::cargar();
    estado::registrar_global(&estado);
    estado::iniciar_guardado(estado.clone());
    // Modo demo: chats inventados, sin red, sin sesión y sin control externo.
    let tx = if demo::activo() { demo::iniciar(estado.clone()) } else { conexion::iniciar(estado.clone()) };
    // Control local para el servidor MCP (mcp/whatsapp_mcp.py).
    if !demo::activo() {
        ipc::iniciar(estado.clone(), tx.clone());
    }
    // Para pruebas: WHATSAPP_PRUEBA_VIDEO=1 abre la ventana de videollamada en espejo (mi cámara
    // se codifica y se decodifica como si fuera el video del otro). No llama a nadie.
    if std::env::var_os("WHATSAPP_PRUEBA_VIDEO").is_some() {
        videollamada::prueba_espejo(estado.clone());
    }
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

    // Para pruebas: WHATSAPP_TAMANO=900x600 abre la ventana con ese tamaño.
    let tamano = std::env::var("WHATSAPP_TAMANO")
        .ok()
        .and_then(|t| {
            let (w, h) = t.split_once('x')?;
            Some([w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?])
        })
        .unwrap_or([1100.0, 750.0]);
    let opciones = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("WhatsApp")
            .with_app_id("whatsapp-rust")
            .with_inner_size(tamano)
            .with_min_inner_size([640.0, 420.0])
            .with_visible(!oculto)
            .with_icon(icono()),
        ..Default::default()
    };

    eframe::run_native(
        "WhatsApp",
        opciones,
        Box::new(move |cc| {
            estado::registrar_ctx(cc.egui_ctx.clone());
            ui::aplicar_estilo(&cc.egui_ctx);
            let mut app = ui::App::new(estado, tx);
            app.arrancar_oculta = oculto;
            Ok(Box::new(app))
        }),
    )
}
