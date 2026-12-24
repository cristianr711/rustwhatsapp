//! Integración con el escritorio en Linux por D-Bus: notificaciones y ícono en la bandeja.
//!
//! - Notificaciones: una por chat (la nueva reemplaza a la anterior), con "Marcar como leído"; se
//!   retiran solas al abrir el chat. No se lanza ningún proceso.
//! - Bandeja: protocolo StatusNotifierItem (Cinnamon, KDE, Xfce, GNOME con extensión) con su menú.
//!   Con ella la app puede seguir recibiendo mensajes al cerrar la ventana.
//!
//! Lo que pide el usuario desde fuera de la ventana queda en [`peticiones`], que la app recoge.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// Algo que el usuario hizo fuera de la ventana.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Peticion {
    /// Traer la ventana al frente.
    Mostrar,
    /// Clic en la bandeja: mostrar la ventana u ocultarla si ya está delante.
    Alternar,
    /// Clic en la notificación de un chat.
    AbrirChat(String),
    /// Botón "Marcar como leído" de una notificación.
    MarcarLeido(String),
    /// "Salir" del menú de la bandeja.
    Salir,
}

static PETICIONES: Mutex<Vec<Peticion>> = Mutex::new(Vec::new());

pub fn pedir(p: Peticion) {
    PETICIONES.lock().unwrap_or_else(|e| e.into_inner()).push(p);
    crate::estado::redibujar();
}

pub fn peticiones() -> Vec<Peticion> {
    std::mem::take(&mut *PETICIONES.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Notificación lista para mostrar.
#[derive(Clone, Debug, Default)]
pub struct Notificacion {
    /// Chat al que pertenece (vacío = ninguno, p. ej. la de prueba).
    pub chat: String,
    pub titulo: String,
    pub cuerpo: String,
    pub icono: Option<std::path::PathBuf>,
    pub sonido: bool,
    pub llamada: bool,
}

static BANDEJA: AtomicBool = AtomicBool::new(false);
static SIN_LEER: AtomicUsize = AtomicUsize::new(0);

/// ¿Hay ícono en la bandeja? (si no, cerrar la ventana cierra la app).
pub fn bandeja_activa() -> bool {
    BANDEJA.load(Ordering::Relaxed)
}

#[cfg(not(target_os = "linux"))]
pub fn iniciar() {}
#[cfg(not(target_os = "linux"))]
pub fn cerrar(_chat: &str) {}
#[cfg(not(target_os = "linux"))]
pub fn poner_sin_leer(n: usize) {
    SIN_LEER.store(n, Ordering::Relaxed);
}

#[cfg(target_os = "linux")]
pub use linux::{cerrar, iniciar, notificar, poner_sin_leer};

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::dbus::{Bus, Mensaje, Valor};

    const NOTIF: &str = "org.freedesktop.Notifications";
    const RUTA_NOTIF: &str = "/org/freedesktop/Notifications";
    const VIGILANTE: &str = "org.kde.StatusNotifierWatcher";
    const ITEM: &str = "org.kde.StatusNotifierItem";
    const RUTA_ITEM: &str = "/StatusNotifierItem";
    const MENU: &str = "com.canonical.dbusmenu";
    const RUTA_MENU: &str = "/Menu";
    const PROPIEDADES: &str = "org.freedesktop.DBus.Properties";

    static BUS: Mutex<Option<Bus>> = Mutex::new(None);
    /// Notificación visible de cada chat.
    static IDS: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);

    fn ids<R>(f: impl FnOnce(&mut HashMap<String, u32>) -> R) -> R {
        f(IDS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
    }

    fn bus() -> Option<Bus> {
        BUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Se conecta al bus y pone el ícono en la bandeja (en un hilo: no retrasa el arranque).
    pub fn iniciar() {
        std::thread::spawn(|| match Bus::conectar(Box::new(atender), Box::new(escuchar)) {
            Ok(b) => {
                *BUS.lock().unwrap_or_else(|e| e.into_inner()) = Some(b.clone());
                b.suscribir(&format!("type='signal',interface='{NOTIF}'"));
                b.suscribir(&format!("type='signal',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{VIGILANTE}'"));
                registrar(&b);
            }
            Err(e) => log::info!("escritorio: sin D-Bus ({e}); se usarán notificaciones simples y no habrá bandeja"),
        });
    }

    fn registrar(b: &Bus) {
        match b.llamar(VIGILANTE, "/StatusNotifierWatcher", VIGILANTE, "RegisterStatusNotifierItem", vec![Valor::t(RUTA_ITEM)]) {
            Ok(_) => {
                BANDEJA.store(true, Ordering::Relaxed);
                log::info!("escritorio: ícono en la bandeja");
            }
            Err(e) => {
                BANDEJA.store(false, Ordering::Relaxed);
                log::info!("escritorio: sin bandeja del sistema ({e})");
            }
        }
    }

    /// Muestra una notificación. `Err` si el escritorio no las ofrece por D-Bus.
    pub fn notificar(n: &Notificacion) -> Result<(), String> {
        let b = bus().ok_or("sin conexión con el escritorio")?;
        let anterior = if n.chat.is_empty() { 0 } else { ids(|m| m.get(&n.chat).copied().unwrap_or(0)) };
        let mut acciones = Vec::new();
        if !n.chat.is_empty() {
            acciones.extend(["default", "Abrir"]);
            if !n.llamada {
                acciones.extend(["leido", "Marcar como leído"]);
            }
        }
        let mut pistas = vec![
            ("desktop-entry", Valor::t("whatsapp-rust")),
            ("category", Valor::t(if n.llamada { "call.incoming" } else { "im.received" })),
            ("urgency", Valor::Byte(if n.llamada { 2 } else { 1 })),
        ];
        match (n.sonido, n.llamada) {
            (false, _) => pistas.push(("suppress-sound", Valor::Bool(true))),
            (true, true) => pistas.push(("sound-name", Valor::t("phone-incoming-call"))),
            (true, false) => pistas.push(("sound-name", Valor::t("message-new-instant"))),
        }
        let icono = n.icono.as_ref().map(|i| i.to_string_lossy().to_string()).unwrap_or_default();
        // El cuerpo admite marcado (<b>…) en varios escritorios: se escapa.
        let cuerpo = n.cuerpo.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let r = b.llamar(
            NOTIF,
            RUTA_NOTIF,
            NOTIF,
            "Notify",
            vec![
                Valor::t("WhatsApp Rust"),
                Valor::U32(anterior),
                Valor::t(icono),
                Valor::t(n.titulo.clone()),
                Valor::t(cuerpo),
                Valor::Lista("s".into(), acciones.into_iter().map(Valor::t).collect()),
                Valor::dic(pistas),
                Valor::I32(-1),
            ],
        )?;
        if let (Some(id), false) = (r.first().and_then(Valor::u32), n.chat.is_empty()) {
            ids(|m| m.insert(n.chat.clone(), id));
        }
        Ok(())
    }

    /// Retira la notificación de un chat (ya se abrió).
    pub fn cerrar(chat: &str) {
        let Some(id) = ids(|m| m.remove(chat)) else { return };
        if let Some(b) = bus() {
            std::thread::spawn(move || {
                let _ = b.llamar(NOTIF, RUTA_NOTIF, NOTIF, "CloseNotification", vec![Valor::U32(id)]);
            });
        }
    }

    /// Señales: clic en una notificación, notificación cerrada, la bandeja se reinició.
    fn escuchar(m: &Mensaje) {
        let id = m.cuerpo.first().and_then(Valor::u32);
        match (m.interfaz.as_str(), m.miembro.as_str()) {
            (NOTIF, "ActionInvoked") => {
                let Some(chat) = id.and_then(|id| ids(|m| m.iter().find(|(_, x)| **x == id).map(|(c, _)| c.clone()))) else { return };
                match m.cuerpo.get(1).and_then(Valor::texto) {
                    Some("leido") => pedir(Peticion::MarcarLeido(chat)),
                    _ => pedir(Peticion::AbrirChat(chat)),
                }
            }
            (NOTIF, "NotificationClosed") => {
                if let Some(id) = id {
                    ids(|m| m.retain(|_, x| *x != id));
                }
            }
            ("org.freedesktop.DBus", "NameOwnerChanged") => {
                // El panel se reinició: hay que volver a poner el ícono.
                if m.cuerpo.get(2).and_then(Valor::texto).is_some_and(|n| !n.is_empty()) {
                    std::thread::spawn(|| {
                        if let Some(b) = bus() {
                            registrar(&b);
                        }
                    });
                } else {
                    BANDEJA.store(false, Ordering::Relaxed);
                }
            }
            _ => {}
        }
    }

    /// Cuántos chats hay sin leer: punto en el ícono y texto de ayuda.
    pub fn poner_sin_leer(n: usize) {
        if SIN_LEER.swap(n, Ordering::Relaxed) == n {
            return;
        }
        if let Some(b) = bus().filter(|_| bandeja_activa()) {
            b.senal(RUTA_ITEM, ITEM, "NewIcon", vec![]);
            b.senal(RUTA_ITEM, ITEM, "NewToolTip", vec![]);
            // Contador en el ícono del panel o el dock (Unity, KDE, Plank…).
            let datos = Valor::dic(vec![("count", Valor::Otro('x', n as u64)), ("count-visible", Valor::Bool(n > 0))]);
            b.senal("/", "com.canonical.Unity.LauncherEntry", "Update", vec![Valor::t("application://whatsapp-rust.desktop"), datos]);
        }
    }

    // ---- Lo que el panel nos pregunta ----

    fn atender(m: &Mensaje) -> Option<Vec<Valor>> {
        let arg = |i: usize| m.cuerpo.get(i);
        match (m.ruta.as_str(), m.interfaz.as_str(), m.miembro.as_str()) {
            (_, "org.freedesktop.DBus.Peer", "Ping") => Some(vec![]),
            (r, PROPIEDADES, "GetAll") => {
                let v = propiedades(r)?;
                Some(vec![Valor::dic(v)])
            }
            (r, PROPIEDADES, "Get") => {
                let n = arg(1)?.texto()?.to_string();
                propiedades(r)?.into_iter().find(|(k, _)| *k == n).map(|(_, v)| vec![Valor::var(v)])
            }
            (_, "org.freedesktop.DBus.Introspectable", "Introspect") => Some(vec![Valor::t("<node/>")]),
            (RUTA_ITEM, _, "Activate") => {
                pedir(Peticion::Alternar);
                Some(vec![])
            }
            (RUTA_ITEM, _, "SecondaryActivate" | "ContextMenu") => {
                pedir(Peticion::Mostrar);
                Some(vec![])
            }
            (RUTA_ITEM, _, "Scroll") => Some(vec![]),
            (RUTA_MENU, MENU, "GetLayout") => {
                let id = match arg(0) {
                    Some(Valor::I32(n)) => *n,
                    _ => 0,
                };
                Some(vec![Valor::U32(1), nodo(id)?])
            }
            (RUTA_MENU, MENU, "GetGroupProperties") => {
                let v = MENU_BANDEJA.iter().map(|(id, _)| Valor::Grupo(vec![Valor::I32(*id), Valor::dic(propiedades_opcion(*id))])).collect();
                Some(vec![Valor::Lista("(ia{sv})".into(), v)])
            }
            (RUTA_MENU, MENU, "Event") => {
                if let (Some(Valor::I32(id)), Some("clicked")) = (arg(0), arg(1).and_then(Valor::texto)) {
                    pulsar(*id);
                }
                Some(vec![])
            }
            (RUTA_MENU, MENU, "EventGroup") => {
                if let Some(Valor::Lista(_, v)) = arg(0) {
                    for g in v {
                        if let Valor::Grupo(g) = g {
                            if let (Some(Valor::I32(id)), Some("clicked")) = (g.first(), g.get(1).and_then(Valor::texto)) {
                                pulsar(*id);
                            }
                        }
                    }
                }
                Some(vec![Valor::Lista("i".into(), vec![])])
            }
            (RUTA_MENU, MENU, "AboutToShow") => Some(vec![Valor::Bool(false)]),
            (RUTA_MENU, MENU, "AboutToShowGroup") => Some(vec![Valor::Lista("i".into(), vec![]), Valor::Lista("i".into(), vec![])]),
            _ => None,
        }
    }

    fn pulsar(id: i32) {
        match id {
            1 => pedir(Peticion::Mostrar),
            3 => pedir(Peticion::Salir),
            _ => {}
        }
    }

    /// Opciones del menú (id, texto); vacío = separador.
    const MENU_BANDEJA: &[(i32, &str)] = &[(1, "Abrir WhatsApp"), (2, ""), (3, "Salir")];

    fn propiedades_opcion(id: i32) -> Vec<(&'static str, Valor)> {
        match MENU_BANDEJA.iter().find(|(x, _)| *x == id) {
            Some((_, "")) => vec![("type", Valor::t("separator"))],
            Some((_, t)) => vec![("label", Valor::t(*t)), ("enabled", Valor::Bool(true)), ("visible", Valor::Bool(true))],
            None => vec![("children-display", Valor::t("submenu"))],
        }
    }

    fn nodo(id: i32) -> Option<Valor> {
        if id != 0 && !MENU_BANDEJA.iter().any(|(x, _)| *x == id) {
            return None;
        }
        let hijos = if id == 0 { MENU_BANDEJA.iter().filter_map(|(x, _)| nodo(*x)).map(Valor::var).collect() } else { vec![] };
        Some(Valor::Grupo(vec![Valor::I32(id), Valor::dic(propiedades_opcion(id)), Valor::Lista("v".into(), hijos)]))
    }

    fn propiedades(ruta: &str) -> Option<Vec<(&'static str, Valor)>> {
        let sin_leer = SIN_LEER.load(Ordering::Relaxed);
        match ruta {
            RUTA_ITEM => Some(vec![
                ("Category", Valor::t("Communications")),
                ("Id", Valor::t("whatsapp-rust")),
                ("Title", Valor::t("WhatsApp")),
                ("Status", Valor::t("Active")),
                ("WindowId", Valor::U32(0)),
                ("IconName", Valor::t("")),
                ("IconThemePath", Valor::t("")),
                ("IconPixmap", iconos(sin_leer > 0)),
                ("OverlayIconName", Valor::t("")),
                ("AttentionIconName", Valor::t("")),
                ("ItemIsMenu", Valor::Bool(false)),
                ("Menu", Valor::Ruta(RUTA_MENU.into())),
                (
                    "ToolTip",
                    Valor::Grupo(vec![
                        Valor::t(""),
                        Valor::Lista("(iiay)".into(), vec![]),
                        Valor::t("WhatsApp"),
                        Valor::t(match sin_leer {
                            0 => String::new(),
                            1 => "1 chat sin leer".into(),
                            n => format!("{n} chats sin leer"),
                        }),
                    ]),
                ),
            ]),
            RUTA_MENU => Some(vec![
                ("Version", Valor::U32(3)),
                ("TextDirection", Valor::t("ltr")),
                ("Status", Valor::t("normal")),
                ("IconThemePath", Valor::Lista("s".into(), vec![])),
            ]),
            _ => None,
        }
    }

    /// El ícono de la app en varios tamaños (ARGB), con un punto si hay mensajes sin leer.
    fn iconos(con_punto: bool) -> Valor {
        static HECHOS: [OnceLock<Valor>; 2] = [OnceLock::new(), OnceLock::new()];
        HECHOS[con_punto as usize]
            .get_or_init(|| {
                let Ok(img) = image::load_from_memory(include_bytes!("../assets/whatsapp.png")) else { return Valor::Lista("(iiay)".into(), vec![]) };
                let v = [22u32, 32, 48]
                    .iter()
                    .map(|&t| {
                        let mut i = img.resize_exact(t, t, image::imageops::FilterType::Lanczos3).to_rgba8();
                        if con_punto {
                            punto(&mut i);
                        }
                        let argb: Vec<u8> = i.pixels().flat_map(|p| [p.0[3], p.0[0], p.0[1], p.0[2]]).collect();
                        Valor::Grupo(vec![Valor::I32(t as i32), Valor::I32(t as i32), Valor::bytes(&argb)])
                    })
                    .collect();
                Valor::Lista("(iiay)".into(), v)
            })
            .clone()
    }

    /// Punto rojo con borde blanco abajo a la derecha.
    fn punto(i: &mut image::RgbaImage) {
        let t = i.width() as f32;
        let (cx, cy, r) = (t * 0.74, t * 0.74, t * 0.24);
        for (x, y, p) in i.enumerate_pixels_mut() {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            if d < r - 1.0 {
                *p = image::Rgba([0xf1, 0x3b, 0x4b, 255]);
            } else if d < r + 0.5 {
                *p = image::Rgba([255, 255, 255, 255]);
            }
        }
    }

    #[cfg(test)]
    mod pruebas {
        use super::*;

        fn llamada(ruta: &str, interfaz: &str, miembro: &str, cuerpo: Vec<Valor>) -> Option<Vec<Valor>> {
            atender(&Mensaje { tipo: 1, ruta: ruta.into(), interfaz: interfaz.into(), miembro: miembro.into(), cuerpo, ..Default::default() })
        }

        #[test]
        fn responde_al_panel() {
            let r = llamada(RUTA_MENU, MENU, "GetLayout", vec![Valor::I32(0), Valor::I32(-1), Valor::Lista("s".into(), vec![])]).unwrap();
            assert_eq!(r[1].firma(), "(ia{sv}av)");
            let r = llamada(RUTA_ITEM, PROPIEDADES, "Get", vec![Valor::t(ITEM), Valor::t("Title")]).unwrap();
            assert_eq!(r[0].texto(), Some("WhatsApp"));
            assert!(llamada(RUTA_ITEM, PROPIEDADES, "GetAll", vec![Valor::t(ITEM)]).is_some());
            assert!(llamada("/otra", "x", "NoExiste", vec![]).is_none());
        }

        #[test]
        fn salir_desde_el_menu() {
            peticiones();
            llamada(RUTA_MENU, MENU, "Event", vec![Valor::I32(3), Valor::t("clicked"), Valor::var(Valor::t("")), Valor::U32(0)]);
            assert!(peticiones().contains(&Peticion::Salir));
        }
    }
}
