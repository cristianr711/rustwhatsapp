//! Notificaciones de escritorio (como WhatsApp Web), en Linux, Windows y macOS.
//!
//! Flujo:
//! - La red (hilo de `conexion.rs`) llama a `mensaje_entrante(...)` / `llamada_entrante(...)` con el
//!   estado ya bloqueado: aquí se descartan los mensajes míos, de estados/canales, de chats silenciados
//!   o restringidos y los viejos (los que llegan al reconectar), y lo demás va a la cola `PENDIENTES`.
//! - La interfaz llama a `atender(app, ctx)` en cada cuadro: con el foco de la ventana, el chat abierto
//!   y los ajustes locales (Ajustes > Notificaciones) decide si se muestra, y la lanza en un hilo.
//! - Linux: por D-Bus (`escritorio.rs`): una notificación por chat, que se retira al abrirlo; el clic
//!   abre ese chat y hay un botón "Marcar como leído". Si no hay D-Bus, `notify-send` a secas.
//! - Windows/macOS: crate `notify-rust`. Solo se muestran (sin reemplazo ni clic: notify-rust no da
//!   un callback de clic sencillo en esos sistemas).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::escritorio::{self, Notificacion, Peticion};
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
/// Mensajes seguidos sin leer por chat, para agrupar ("3 mensajes nuevos").
static CONTEO: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);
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
        // En un chat silenciado siguen avisando las menciones y las respuestas a lo mío, como en el teléfono.
        if c.bloqueado || (c.silenciado && !me_habla(e, &chat, m)) {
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

/// ¿Es un mensaje de grupo que me menciona o responde a uno mío?
fn me_habla(e: &Estado, chat: &str, m: &Mensaje) -> bool {
    if !chat.ends_with("@g.us") {
        return false;
    }
    let numero = |j: &str| j.split(['@', ':']).next().unwrap_or("").to_string();
    let yo = numero(&e.datos.yo);
    m.cita.as_ref().is_some_and(|c| c.de_mi)
        || m.texto.split('@').skip(1).any(|t| {
            let n: String = t.chars().take_while(char::is_ascii_digit).collect();
            // La mención puede venir con mi número o con mi LID.
            n.len() >= 5 && (n == yo || numero(&e.normalizar(&format!("{n}@lid"))) == yo)
        })
}

/// Llamar desde `conexion::registrar_llamada` en la rama `CallAction::Offer` (con el estado bloqueado).
/// `jid` ya normalizado; `ts` en segundos.
pub fn llamada_entrante(e: &Estado, jid: &str, video: bool, ts: i64) {
    if (ts > 0 && ahora() - ts > 60) || e.datos.chats.get(jid).is_some_and(|c| c.sin_llamadas) {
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
    let texto = crate::formato::plano(m.texto.trim(), &|_| None);
    let texto = texto.trim();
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

/// ¿Están activadas las notificaciones de llamadas? (misma regla que Ajustes > Notificaciones > Llamadas).
pub fn llamadas_activadas(hasta: i64) -> bool {
    hasta == 0 || (hasta != i64::MAX && hasta < ahora())
}

/// La app lo llama en cada vuelta de `App::logic` (también con la ventana oculta o minimizada).
pub fn atender(app: &mut App, ctx: &egui::Context) {
    // 1) Clics en notificaciones y en la bandeja del sistema.
    for p in escritorio::peticiones() {
        match p {
            Peticion::Mostrar => app.mostrar_ventana(ctx),
            Peticion::Alternar => {
                let delante = ctx.input(|i| i.viewport().focused).unwrap_or(false);
                if delante && !app.oculta { app.ocultar_ventana(ctx) } else { app.mostrar_ventana(ctx) }
            }
            Peticion::AbrirChat(chat) => {
                app.mostrar_ventana(ctx);
                app.seccion = Seccion::Chats;
                app.abrir_chat(&chat);
                escritorio::cerrar(&chat);
            }
            Peticion::MarcarLeido(chat) => app.marcar_leido(&chat),
            Peticion::Salir => app.salir(ctx),
        }
    }

    let enfocada = !app.oculta && ctx.input(|i| i.viewport().focused).unwrap_or(true);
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
            escritorio::cerrar(a);
        }
    }

    // 2) Avisos nuevos.
    let avisos: Vec<Aviso> = PENDIENTES.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default();
    // Con la app bloqueada no se enseña nada de los chats.
    if avisos.is_empty() || app.estado.lock().unwrap().bloqueada {
        return;
    }
    let l = crate::ui::ajustes::ajustes_locales(ctx);
    for a in avisos {
        if a.llamada {
            // Con la ventana delante ya se ve la ventana de llamada entrante.
            if enfocada || !llamadas_activadas(l.llamadas_silencio_hasta) {
                continue;
            }
            mostrar(Notificacion {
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
        mostrar(Notificacion { icono: icono_de(&a.chat), titulo, cuerpo, chat: a.chat, sonido: l.notif_sonido[tipo], llamada: false });
    }
}

/// Notificación de prueba (botón "Enviar" de Ajustes > Notificaciones).
pub fn prueba() {
    simple("WhatsApp", "Esta es una notificación de prueba.");
}

fn de_la_app(titulo: &str, cuerpo: &str) -> Notificacion {
    Notificacion { titulo: titulo.into(), cuerpo: cuerpo.into(), icono: icono_app(), sonido: true, ..Default::default() }
}

/// Notificación suelta de la propia app (no es de ningún chat).
pub fn simple(titulo: &str, cuerpo: &str) {
    mostrar(de_la_app(titulo, cuerpo));
}

/// Como [`simple`], pero no vuelve hasta que está puesta (para avisar justo antes de terminar).
pub fn simple_y_esperar(titulo: &str, cuerpo: &str) {
    let _ = mostrar(de_la_app(titulo, cuerpo)).join();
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
// Linux: D-Bus, o `notify-send` si no se puede
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
fn mostrar(n: Notificacion) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let Err(motivo) = escritorio::notificar(&n) else { return };
        // Sin esperar clics (`-A` deja el proceso vivo hasta que se cierra la notificación).
        let mut cmd = crate::sistema::programa("notify-send");
        cmd.args(["-a", "WhatsApp Rust"]);
        if let Some(i) = &n.icono {
            cmd.arg("-i").arg(i);
        }
        cmd.arg("--").arg(&n.titulo).arg(n.cuerpo.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"));
        if let Err(e) = cmd.status() {
            log::warn!("notificación: {motivo}; tampoco con notify-send: {e}");
        }
    })
}

// ---------------------------------------------------------------------------
// Windows y macOS: notify-rust (solo mostrar)
// ---------------------------------------------------------------------------

#[cfg(not(target_os = "linux"))]
fn mostrar(n: Notificacion) -> std::thread::JoinHandle<()> {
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
    })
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

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::estado::{Cita, Datos};

    #[test]
    fn un_grupo_silenciado_solo_avisa_si_me_hablan() {
        let mut e = Estado::nuevo(Datos { yo: "573000000000@s.whatsapp.net".into(), ..Default::default() });
        e.datos.lid_a_pn.insert("88877766655@lid".into(), "573000000000@s.whatsapp.net".into());
        let m = |t: &str| Mensaje { texto: t.into(), ..Default::default() };
        for si in ["oye @573000000000 mira", "@88877766655 ven"] {
            assert!(me_habla(&e, "1@g.us", &m(si)), "{si}");
        }
        for no in ["hola a todos", "@573009998877 mira", "correo@573.com", "@", "vale 573000000000"] {
            assert!(!me_habla(&e, "1@g.us", &m(no)), "{no}");
        }
        let cita = |de_mi| Some(Cita { id: "x".into(), autor_jid: String::new(), de_mi, texto: String::new(), media: None });
        assert!(me_habla(&e, "1@g.us", &Mensaje { cita: cita(true), ..m("sí") }));
        assert!(!me_habla(&e, "1@g.us", &Mensaje { cita: cita(false), ..m("sí") }));
        assert!(!me_habla(&e, "573001112233@s.whatsapp.net", &Mensaje { cita: cita(true), ..m("sí") }), "un chat de dos silenciado no avisa nunca");
    }
}
