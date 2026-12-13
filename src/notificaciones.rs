//! Notificaciones de escritorio (como WhatsApp Web), en Linux, Windows y macOS.
//!
//! Flujo:
//! - La red (hilo de `conexion.rs`) llama a `mensaje_entrante(...)` / `llamada_entrante(...)` con el
//!   estado ya bloqueado: aquí se descartan los mensajes míos, de estados/canales, de chats silenciados
//!   o restringidos y los viejos (los que llegan al reconectar), y lo demás va a la cola `PENDIENTES`.
//! - La interfaz llama a `atender(app, ctx)` en cada cuadro: con el foco de la ventana, el chat abierto
//!   y los ajustes locales (Ajustes > Notificaciones) decide si se muestra, y la lanza en un hilo.
//! - Linux: `notify-send` (libnotify). Varias del mismo chat se reemplazan ("3 mensajes nuevos") y el
//!   clic vuelve por la cola `CLICS`: `atender` trae la ventana al frente y abre ese chat.
//! - Windows/macOS: crate `notify-rust`. Solo se muestran (sin reemplazo ni clic: notify-rust no da
//!   un callback de clic sencillo en esos sistemas).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::estado::{self, Estado, Mensaje, TipoMedia};
use crate::ui::{App, Seccion};

/// Mensajes con más antigüedad que esto (segundos) no notifican: son los que llegan de golpe al
/// reconectar o al abrir la app.
const EDAD_MAXIMA: i64 = 300;
/// Largo máximo del cuerpo de la notificación (caracteres).
const LARGO_MAXIMO: usize = 200;

/// Lo que la red deja en la cola para que la interfaz decida si lo muestra.
#[derive(Clone, Debug)]
pub struct Aviso {
    /// jid normalizado del chat (o del que llama).
    pub chat: String,
    /// Nombre del chat (grupo o contacto).
    pub nombre_chat: String,
    /// En grupos: nombre del autor del mensaje.
    pub autor: String,
    /// Texto o resumen ("📷 Foto", …). En llamadas: "Llamada de voz entrante" / "Videollamada entrante".
    pub texto: String,
    pub grupo: bool,
    pub llamada: bool,
}

/// Cola que llena la red y vacía la interfaz.
static PENDIENTES: Mutex<Vec<Aviso>> = Mutex::new(Vec::new());
/// Chats cuyas notificaciones se pulsaron (las llena el hilo de `notify-send`).
static CLICS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Mensajes seguidos sin leer por chat, para agrupar ("3 mensajes nuevos").
static CONTEO: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);
/// Linux: id de la última notificación de cada chat (para reemplazarla con `-r`).
#[cfg(target_os = "linux")]
static IDS: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);

/// Deja un aviso en la cola y pide un redibujo para que la interfaz lo atienda.
pub fn encolar(aviso: Aviso) {
    if let Ok(mut p) = PENDIENTES.lock() {
        p.push(aviso);
    }
    estado::redibujar();
}

fn ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Llamar desde `conexion::manejar_mensaje` ANTES de `e.agregar(...)` (con el estado bloqueado).
pub fn mensaje_entrante(e: &Estado, chat: &str, m: &Mensaje) {
    if m.de_mi || m.eliminado {
        return;
    }
    let chat = e.normalizar(chat);
    // Estados, canales y listas de difusión no notifican.
    if chat == "status@broadcast" || chat.ends_with("@newsletter") || chat.ends_with("@broadcast") {
        return;
    }
    if m.ts > 0 && ahora() - m.ts > EDAD_MAXIMA {
        return;
    }
    if let Some(c) = e.datos.chats.get(&chat) {
        if c.silenciado || c.bloqueado {
            return;
        }
    }
    let grupo = chat.ends_with("@g.us");
    let autor = if grupo {
        if m.autor.is_empty() { e.nombre_de(&m.autor_jid) } else { m.autor.clone() }
    } else {
        String::new()
    };
    encolar(Aviso { nombre_chat: e.nombre_de(&chat), chat, autor, texto: resumen(m), grupo, llamada: false });
}

/// Llamar desde `conexion::registrar_llamada` en la rama `CallAction::Offer` (con el estado bloqueado).
/// `jid` ya normalizado; `ts` en segundos.
pub fn llamada_entrante(e: &Estado, jid: &str, video: bool, ts: i64) {
    if ts > 0 && ahora() - ts > 60 {
        return;
    }
    let texto = if video { "Videollamada entrante" } else { "Llamada de voz entrante" };
    encolar(Aviso {
        chat: jid.to_string(),
        nombre_chat: e.nombre_de(jid),
        autor: String::new(),
        texto: texto.into(),
        grupo: jid.ends_with("@g.us"),
        llamada: true,
    });
}

/// Texto corto de un mensaje para la notificación.
fn resumen(m: &Mensaje) -> String {
    let texto = m.texto.trim();
    let Some(media) = &m.media else { return texto.to_string() };
    let (emoji, nombre) = match media.tipo {
        TipoMedia::Imagen => ("📷", "Foto"),
        TipoMedia::Sticker => ("💟", "Sticker"),
        TipoMedia::Video => ("🎥", "Video"),
        TipoMedia::NotaVoz => ("🎤", "Mensaje de voz"),
        TipoMedia::Audio => ("🎵", "Audio"),
        TipoMedia::Documento => ("📄", if media.nombre.is_empty() { "Documento" } else { media.nombre.as_str() }),
    };
    if texto.is_empty() { format!("{emoji} {nombre}") } else { format!("{emoji} {texto}") }
}

/// Recorta a `LARGO_MAXIMO` caracteres (sin partir un carácter).
fn recortar(s: &str) -> String {
    if s.chars().count() <= LARGO_MAXIMO {
        return s.to_string();
    }
    let mut r: String = s.chars().take(LARGO_MAXIMO).collect();
    r.push('…');
    r
}

/// Lo que se manda al sistema.
struct Notif {
    chat: String,
    titulo: String,
    cuerpo: String,
    icono: Option<PathBuf>,
    sonido: bool,
    llamada: bool,
}

/// ¿Están activadas las notificaciones de llamadas? (misma regla que Ajustes > Notificaciones > Llamadas).
fn llamadas_activadas(hasta: i64) -> bool {
    hasta == 0 || (hasta != i64::MAX && hasta < ahora())
}

/// La interfaz lo llama en cada cuadro (al principio de `App::ui`).
pub fn atender(app: &mut App, ctx: &egui::Context) {
    // 1) Clics en notificaciones: ventana al frente y abrir ese chat.
    let clics: Vec<String> = CLICS.lock().map(|mut c| std::mem::take(&mut *c)).unwrap_or_default();
    if let Some(chat) = clics.last() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        app.seccion = Seccion::Chats;
        app.abrir_chat(chat);
        if let Ok(mut c) = CONTEO.lock() {
            c.get_or_insert_with(HashMap::new).remove(chat);
        }
    }

    let enfocada = ctx.input(|i| i.viewport().focused).unwrap_or(true);
    let abierto = app.estado.lock().map(|e| e.abierto.clone()).unwrap_or(None);
    let viendo = |chat: &str| enfocada && app.seccion == Seccion::Chats && abierto.as_deref() == Some(chat);

    // El chat que se está viendo ya no tiene mensajes "seguidos" pendientes.
    if let Some(a) = abierto.as_deref() {
        if viendo(a) {
            if let Ok(mut c) = CONTEO.lock() {
                if let Some(mapa) = c.as_mut() {
                    mapa.remove(a);
                }
            }
        }
    }

    // 2) Avisos nuevos.
    let avisos: Vec<Aviso> = PENDIENTES.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default();
    if avisos.is_empty() {
        return;
    }
    let l = crate::ui::ajustes::ajustes_locales(ctx);
    for a in avisos {
        if a.llamada {
            // Con la ventana delante ya se ve la ventana de llamada entrante.
            if enfocada || !llamadas_activadas(l.llamadas_silencio_hasta) {
                continue;
            }
            mostrar(Notif {
                icono: icono_de(&a.chat),
                titulo: a.nombre_chat,
                cuerpo: a.texto,
                chat: a.chat,
                sonido: true,
                llamada: true,
            });
            continue;
        }
        if viendo(&a.chat) {
            continue;
        }
        // Tipo: 0 = Mensajes, 1 = Grupos (índices de `notif_mostrar` / `notif_sonido`).
        let tipo = if a.grupo { 1 } else { 0 };
        if !l.notif_mostrar[tipo] {
            continue;
        }
        let n = match CONTEO.lock() {
            Ok(mut c) => {
                let v = c.get_or_insert_with(HashMap::new).entry(a.chat.clone()).or_insert(0);
                *v += 1;
                *v
            }
            Err(_) => 1,
        };
        let titulo = if a.grupo && l.vista_previa && !a.autor.is_empty() {
            format!("{}: {}", a.nombre_chat, a.autor)
        } else {
            a.nombre_chat.clone()
        };
        let cuerpo = match (n, l.vista_previa) {
            (1, true) => recortar(&a.texto),
            (1, false) => "Mensaje nuevo".to_string(),
            (n, true) => format!("{n} mensajes nuevos\n{}", recortar(&a.texto)),
            (n, false) => format!("{n} mensajes nuevos"),
        };
        mostrar(Notif { icono: icono_de(&a.chat), titulo, cuerpo, chat: a.chat, sonido: l.notif_sonido[tipo], llamada: false });
    }
}

/// Notificación de prueba (botón "Enviar" de Ajustes > Notificaciones).
pub fn prueba() {
    mostrar(Notif {
        chat: String::new(),
        titulo: "WhatsApp".into(),
        cuerpo: "Esta es una notificación de prueba.".into(),
        icono: None,
        sonido: true,
        llamada: false,
    });
}

/// Foto del contacto/grupo si está en caché; si no, el icono de la app.
fn icono_de(chat: &str) -> Option<PathBuf> {
    let r = estado::ruta_avatar(chat);
    if std::fs::metadata(&r).map(|m| m.len() > 0).unwrap_or(false) {
        return Some(r);
    }
    icono_app()
}

/// El icono de la app escrito una vez en la caché (las notificaciones necesitan una ruta).
fn icono_app() -> Option<PathBuf> {
    let r = estado::dir_cache("notificaciones").join("whatsapp.png");
    if !r.exists() {
        std::fs::write(&r, include_bytes!("../assets/whatsapp.png")).ok()?;
    }
    Some(r)
}

// ---------------------------------------------------------------------------
// Linux: notify-send
// ---------------------------------------------------------------------------

/// El cuerpo admite marcado (negritas…) en varios escritorios: se escapan &, < y >.
#[cfg(target_os = "linux")]
fn escapar(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(target_os = "linux")]
fn mostrar(n: Notif) {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;

    std::thread::spawn(move || {
        let anterior = if n.chat.is_empty() {
            None
        } else {
            IDS.lock().ok().and_then(|m| m.as_ref().and_then(|m| m.get(&n.chat).copied()))
        };
        let mut cmd = crate::sistema::programa("notify-send");
        cmd.arg("-a").arg("WhatsApp Rust");
        if let Some(i) = &n.icono {
            cmd.arg("-i").arg(i);
        }
        cmd.arg("-c").arg(if n.llamada { "im" } else { "im.received" });
        cmd.arg("-h").arg("string:desktop-entry:whatsapp-rust");
        if n.sonido {
            cmd.arg("-h").arg(if n.llamada { "string:sound-name:phone-incoming-call" } else { "string:sound-name:message-new-instant" });
        } else {
            cmd.arg("-h").arg("boolean:suppress-sound:true");
        }
        if !n.chat.is_empty() {
            // Reemplazar la anterior del mismo chat (Notify-OSD con la pista; GNOME/KDE con -r).
            cmd.arg("-h").arg(format!("string:x-canonical-private-synchronous:{}", n.chat));
            if let Some(id) = anterior {
                cmd.arg("-r").arg(id.to_string());
            }
            // Clic en el cuerpo → "default"; botón "Abrir" → "abrir". -A implica esperar (-w).
            cmd.arg("-A").arg("default=Abrir").arg("-A").arg("abrir=Abrir").arg("-w");
        }
        cmd.arg("-p").arg("--").arg(&n.titulo).arg(escapar(&n.cuerpo));
        let mut hijo = match cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
            Ok(h) => h,
            Err(e) => {
                log::warn!("notificación: no se pudo lanzar notify-send: {e}");
                return;
            }
        };
        if let Some(salida) = hijo.stdout.take() {
            let mut con_id = false;
            for linea in BufReader::new(salida).lines() {
                let Ok(linea) = linea else { break };
                let linea = linea.trim();
                // Primera línea con -p: el id de la notificación.
                if !con_id {
                    if let Ok(id) = linea.parse::<u32>() {
                        con_id = true;
                        if !n.chat.is_empty() {
                            if let Ok(mut m) = IDS.lock() {
                                m.get_or_insert_with(HashMap::new).insert(n.chat.clone(), id);
                            }
                        }
                        continue;
                    }
                }
                if (linea == "default" || linea == "abrir") && !n.chat.is_empty() {
                    if let Ok(mut c) = CLICS.lock() {
                        if !c.contains(&n.chat) {
                            c.push(n.chat.clone());
                        }
                    }
                    estado::redibujar();
                }
            }
        }
        let _ = hijo.wait();
    });
}

// ---------------------------------------------------------------------------
// Windows y macOS: notify-rust (solo mostrar)
// ---------------------------------------------------------------------------

#[cfg(not(target_os = "linux"))]
fn mostrar(n: Notif) {
    std::thread::spawn(move || {
        let mut aviso = notify_rust::Notification::new();
        aviso.summary(&n.titulo).body(&n.cuerpo).appname("WhatsApp Rust");
        if n.sonido {
            aviso.sound_name("Default");
        }
        poner_imagen(&mut aviso, &n.icono);
        let _ = (&n.chat, n.llamada);
        if let Err(e) = aviso.show() {
            log::warn!("notificación: {e}");
        }
    });
}

/// Windows: foto del contacto en el aviso. (macOS usa siempre el icono de la app.)
#[cfg(target_os = "windows")]
fn poner_imagen(aviso: &mut notify_rust::Notification, icono: &Option<PathBuf>) {
    if let Some(i) = icono {
        aviso.image_path(&i.to_string_lossy());
    }
}

#[cfg(all(not(target_os = "linux"), not(target_os = "windows")))]
fn poner_imagen(_aviso: &mut notify_rust::Notification, _icono: &Option<PathBuf>) {}
