//! Atajos del teclado. La tabla de aquí es la que se ejecuta y la que muestra Ajustes > Atajos del
//! teclado: si algo está en la lista, funciona.

use egui::{Context, Id, InputState, Key};

use super::capas;
use super::chats::{self, Vista};
use super::{App, Filtro, Seccion, conversacion};
use crate::conexion::{AccionChat, Comando};
use crate::estado::TipoMedia;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Accion {
    NoLeido,
    Silenciar,
    Archivar,
    Fijar,
    Favorito,
    Buscar,
    BuscarEnChat,
    NuevoChat,
    NuevoGrupo,
    Siguiente,
    Anterior,
    Ajustes,
    Emojis,
    Bloquear,
    Info,
    Responder,
    Reenviar,
    Destacar,
    Adjuntar,
    Grabar,
    PausarGrabacion,
    EnviarGrabacion,
    EditarUltimo,
    MasRapido,
    MasLento,
    Colgar,
    Camara,
    Silencio,
    Pantalla,
}

/// Combinación: (Ctrl, Alt, Shift, tecla).
type Combo = (bool, bool, bool, Key);

/// (acción, nombre, combinaciones). La primera es la de WhatsApp Web; las demás, alternativas más
/// cómodas en teclados en español (donde `[`, `]` y `/` necesitan otra tecla).
const TABLA: &[(Accion, &str, &[Combo])] = &[
    (Accion::NuevoChat, "Nuevo chat", &[(true, true, false, Key::N), (true, false, false, Key::N)]),
    (Accion::NuevoGrupo, "Nuevo grupo", &[(true, true, true, Key::N), (true, false, true, Key::N)]),
    (Accion::Siguiente, "Chat siguiente", &[(true, true, true, Key::CloseBracket), (true, false, false, Key::Tab)]),
    (Accion::Anterior, "Chat anterior", &[(true, true, true, Key::OpenBracket), (true, false, true, Key::Tab)]),
    (Accion::Buscar, "Buscar", &[(true, true, false, Key::Slash), (true, false, false, Key::F)]),
    (Accion::BuscarEnChat, "Buscar en el chat", &[(true, false, true, Key::F)]),
    (Accion::NoLeido, "Marcar como leído o no leído", &[(true, true, true, Key::U)]),
    (Accion::Silenciar, "Silenciar", &[(true, true, true, Key::M)]),
    (Accion::Archivar, "Archivar chat", &[(true, true, true, Key::E)]),
    (Accion::Fijar, "Fijar chat", &[(true, true, true, Key::P)]),
    (Accion::Favorito, "Añadir el chat a Favoritos", &[(true, true, true, Key::L)]),
    (Accion::Info, "Abrir información del chat", &[(false, true, false, Key::I)]),
    (Accion::Responder, "Responder (mensaje bajo el puntero, o el último)", &[(false, true, false, Key::R)]),
    (Accion::Reenviar, "Reenviar", &[(true, true, false, Key::D)]),
    (Accion::Destacar, "Destacar mensaje", &[(false, true, false, Key::Num8)]),
    (Accion::EditarUltimo, "Editar el último mensaje", &[(true, false, false, Key::ArrowUp)]),
    (Accion::Emojis, "Panel de emojis y stickers", &[(true, true, false, Key::E)]),
    (Accion::Adjuntar, "Adjuntar un archivo", &[(false, true, false, Key::A)]),
    (Accion::Grabar, "Grabar un mensaje de voz", &[(true, true, true, Key::R)]),
    (Accion::PausarGrabacion, "Pausar o seguir la grabación", &[(false, true, false, Key::P)]),
    (Accion::EnviarGrabacion, "Enviar la grabación", &[(true, false, false, Key::Enter)]),
    (Accion::MasRapido, "Aumentar la velocidad del mensaje de voz", &[(false, true, false, Key::Period)]),
    (Accion::MasLento, "Reducir la velocidad del mensaje de voz", &[(false, true, false, Key::Comma)]),
    (Accion::Ajustes, "Ajustes", &[(true, true, false, Key::Comma), (true, false, false, Key::Comma)]),
    (Accion::Bloquear, "Bloquear aplicación", &[(true, true, false, Key::L)]),
];

const LLAMADAS: &[(Accion, &str, &[Combo])] = &[
    (Accion::Camara, "Activar o desactivar cámara", &[(true, true, false, Key::V)]),
    (Accion::Silencio, "Activar o desactivar silencio", &[(true, true, false, Key::M)]),
    (Accion::Pantalla, "Pantalla compartida", &[(true, true, false, Key::S)]),
    (Accion::Colgar, "Finalizar llamada", &[(true, true, false, Key::W)]),
];

/// Para el diálogo: (nombre, teclas). Se muestra la combinación más cómoda de escribir.
pub fn lista(llamadas: bool) -> Vec<(&'static str, Vec<String>)> {
    let fijos: &[(&str, &[&str])] = if llamadas { &[] } else { &[("Ir al chat 1 a 9 de la lista", &["Ctrl", "1…9"]), ("Cerrar chat o panel", &["Esc"]), ("Bajar de línea al escribir", &["Shift", "Enter"])] };
    (if llamadas { LLAMADAS } else { TABLA })
        .iter()
        .map(|(_, n, c)| (*n, teclas(*c.last().unwrap_or(&c[0]))))
        .chain(fijos.iter().map(|(n, t)| (*n, t.iter().map(|x| x.to_string()).collect())))
        .collect()
}

fn teclas((ctrl, alt, shift, k): Combo) -> Vec<String> {
    let mut v = Vec::new();
    let (nombre_ctrl, nombre_alt) = if cfg!(target_os = "macos") { ("⌘", "⌥") } else { ("Ctrl", "Alt") };
    for (si, n) in [(ctrl, nombre_ctrl), (alt, nombre_alt), (shift, "Shift")] {
        if si {
            v.push(n.to_string());
        }
    }
    v.push(match k {
        Key::ArrowUp => "↑".into(),
        Key::Num8 => "8".into(),
        k => k.symbol_or_name().to_string(),
    });
    v
}

/// Quita de la entrada la pulsación de esa combinación y dice si estaba. Cuentan las teclas que la
/// acompañaban, no las que siguen apretadas: en un toque rápido ya se soltaron al dibujar el cuadro.
/// (En Mac, "Ctrl" es la tecla ⌘.)
fn consumir(i: &mut InputState, (ctrl, alt, shift, k): Combo) -> bool {
    let n = i.events.iter().position(|e| {
        matches!(e, egui::Event::Key { key, pressed: true, modifiers: m, .. } if *key == k && m.command == ctrl && m.alt == alt && m.shift == shift)
    });
    n.map(|n| i.events.remove(n)).is_some()
}

/// Mira si se pulsó algún atajo y lo ejecuta. Llamar antes de dibujar (para que el campo de texto no
/// se quede con la tecla).
pub fn atender(app: &mut App, ctx: &Context) {
    // Con el visor de fotos, una ventanita o un menú delante, las teclas son suyas.
    if app.visor.is_some() || !capas::libre(ctx, capas::VISTA) {
        return;
    }
    let en_llamada = app.estado.lock().unwrap().llamada.is_some();
    let grabando = crate::grabadora::grabando();
    let sonando = app.reproductor.is_some();
    let tabla = if en_llamada { LLAMADAS } else { &[] };
    for (a, _, combos) in tabla.iter().chain(TABLA) {
        // Atajos que solo existen en su momento: si no, la tecla sigue su camino normal.
        let vale = match a {
            Accion::EnviarGrabacion | Accion::PausarGrabacion => grabando,
            Accion::MasRapido | Accion::MasLento => sonando,
            _ => true,
        };
        if !vale {
            continue;
        }
        let pulsado = ctx.input_mut(|i| {
            combos.iter().any(|&c| {
                // AltGr llega como Ctrl+Alt en algunos teclados: si además escribió un símbolo, no es un atajo.
                let escribe = c.0 && c.1 && i.events.iter().any(|e| matches!(e, egui::Event::Text(t) if t.chars().any(|c| !c.is_control())));
                !escribe && consumir(i, c)
            })
        });
        if pulsado {
            // Alt+letra también llega como texto: que no acabe escrito en el mensaje.
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
            ejecutar(app, ctx, *a);
            return;
        }
    }
    // Ctrl+1…9: ir a ese chat de la lista.
    const NUMEROS: [Key; 9] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
    if let Some(n) = NUMEROS.iter().position(|k| ctx.input_mut(|i| consumir(i, (true, false, false, *k)))) {
        let ids = visibles(app, ctx);
        if let Some(id) = ids.get(n) {
            app.seccion = Seccion::Chats;
            app.abrir_chat(id);
        }
    }
}

/// Chats en el orden de la lista (los no archivados, con el filtro puesto).
fn visibles(app: &App, ctx: &Context) -> Vec<String> {
    let lista = super::listas::activa(ctx);
    let favoritos = lista.is_empty() && chats::leer::<bool>(ctx, "filtro-favoritos").unwrap_or(false);
    let e = app.estado.lock().unwrap();
    let lista = e.datos.listas.iter().find(|l| l.id == lista);
    e.chats_ordenados()
        .iter()
        .filter(|c| c.archivado == app.ver_archivados)
        .filter(|c| match app.filtro {
            _ if lista.is_some() => lista.is_some_and(|l| l.chats.contains(&c.id)),
            _ if favoritos => c.favorito,
            Filtro::Todos => true,
            Filtro::NoLeidos => c.no_leidos > 0,
            Filtro::Grupos => c.id.ends_with("@g.us"),
        })
        .map(|c| c.id.clone())
        .collect()
}

fn ejecutar(app: &mut App, ctx: &Context, a: Accion) {
    let abierto = if app.seccion == Seccion::Chats { app.estado.lock().unwrap().abierto.clone() } else { None };
    match a {
        Accion::NuevoChat | Accion::NuevoGrupo => {
            app.seccion = Seccion::Chats;
            if a == Accion::NuevoGrupo {
                chats::guardar(ctx, "grupo-miembros", Vec::<String>::new());
            } else {
                chats::guardar(ctx, "nc-foco", true);
            }
            chats::abrir_vista(ctx, if a == Accion::NuevoGrupo { Vista::NuevoGrupo } else { Vista::NuevoChat });
        }
        Accion::Buscar => {
            app.seccion = Seccion::Chats;
            app.ver_archivados = false;
            chats::abrir_vista(ctx, Vista::Lista);
            ctx.memory_mut(|m| m.request_focus(Id::new("busqueda-chats")));
        }
        Accion::Siguiente | Accion::Anterior => {
            let ids = visibles(app, ctx);
            if ids.is_empty() {
                return;
            }
            let actual = abierto.and_then(|x| ids.iter().position(|i| *i == x));
            let n = ids.len();
            let i = match (actual, a == Accion::Siguiente) {
                (None, true) => 0,
                (None, false) => n - 1,
                (Some(i), true) => (i + 1) % n,
                (Some(i), false) => (i + n - 1) % n,
            };
            app.seccion = Seccion::Chats;
            app.abrir_chat(&ids[i]);
        }
        Accion::Ajustes => app.seccion = Seccion::Ajustes,
        Accion::Bloquear => {
            let mut e = app.estado.lock().unwrap();
            if e.datos.bloqueo_app.is_some() {
                e.bloqueada = true;
            } else {
                e.aviso = Some("Primero pon una contraseña en Ajustes > Privacidad > Bloqueo de aplicación".into());
            }
        }
        Accion::Colgar => app.enviar(Comando::Colgar),
        Accion::Camara | Accion::Silencio | Accion::Pantalla => {
            let Some(l) = app.estado.lock().unwrap().llamada.clone() else { return };
            app.enviar(match a {
                Accion::Camara => Comando::CamaraLlamada(!l.camara),
                Accion::Silencio => Comando::SilenciarLlamada(!l.silenciado),
                _ => Comando::CompartirPantalla(!l.compartiendo),
            });
        }
        Accion::MasRapido => app.cambiar_velocidad(1),
        Accion::MasLento => app.cambiar_velocidad(-1),
        // El resto necesita un chat abierto.
        _ => {
            if let Some(chat) = abierto {
                en_chat(app, ctx, &chat, a);
            }
        }
    }
}

fn en_chat(app: &mut App, ctx: &Context, chat: &str, a: Accion) {
    let (no_leidos, silenciado, archivado, fijado, favorito) = {
        let e = app.estado.lock().unwrap();
        let Some(c) = e.datos.chats.get(chat) else { return };
        (c.no_leidos, c.silenciado, c.archivado, c.fijado, c.favorito)
    };
    match a {
        Accion::NoLeido => {
            if no_leidos > 0 {
                app.marcar_leido(chat);
            } else {
                conversacion::accion_chat(app, chat, AccionChat::MarcarLeido(false));
            }
        }
        Accion::Silenciar => conversacion::accion_chat(app, chat, AccionChat::Silenciar(if silenciado { 0 } else { -1 })),
        Accion::Archivar => conversacion::accion_chat(app, chat, AccionChat::Archivar(!archivado)),
        Accion::Fijar => conversacion::accion_chat(app, chat, AccionChat::Fijar(!fijado)),
        Accion::Favorito => {
            chats::poner_favorito(app, chat, !favorito);
            conversacion::avisar(app, if favorito { "Se quitó de Favoritos" } else { "Se añadió a Favoritos" });
        }
        Accion::BuscarEnChat => conversacion::abrir_busqueda(app, ctx, chat),
        Accion::Info => conversacion::alternar_info(ctx, chat),
        Accion::Emojis => {
            app.panel_emojis = !app.panel_emojis;
            app.menu_adjuntar = false;
        }
        Accion::Adjuntar => {
            app.menu_adjuntar = !app.menu_adjuntar;
            app.panel_emojis = false;
        }
        Accion::Grabar => conversacion::empezar_grabacion(app, ctx, chat),
        Accion::PausarGrabacion => crate::grabadora::pausar(!crate::grabadora::pausado()),
        Accion::EnviarGrabacion => conversacion::enviar_grabacion(app, chat),
        Accion::Responder | Accion::Reenviar | Accion::Destacar | Accion::EditarUltimo => {
            let m = {
                let e = app.estado.lock().unwrap();
                let Some(c) = e.datos.chats.get(chat) else { return };
                let apuntado = app.apuntado.as_ref().filter(|_| a != Accion::EditarUltimo).and_then(|id| c.mensajes.iter().rfind(|m| m.id == *id));
                let ultimo = || c.mensajes.iter().rev().find(|m| !m.eliminado && (a != Accion::EditarUltimo || (m.de_mi && m.media.is_none())));
                apuntado.or_else(ultimo).cloned()
            };
            let Some(m) = m.filter(|m| !m.eliminado) else { return };
            match a {
                Accion::Responder => conversacion::responder_a(app, ctx, &m),
                Accion::Reenviar => conversacion::abrir_reenvio(ctx, chat, vec![m.id]),
                Accion::Destacar => app.enviar(Comando::Destacar { chat: chat.into(), id: m.id, autor_jid: m.autor_jid, de_mi: m.de_mi, destacar: !m.destacado }),
                _ => {
                    if !conversacion::editar_mensaje(app, ctx, chat, &m) {
                        conversacion::avisar(app, "Solo se pueden editar mensajes de los últimos 15 minutos");
                    }
                }
            }
        }
        _ => {}
    }
}

/// ¿El siguiente mensaje de voz del chat abierto? (para reproducirlos seguidos, como WhatsApp).
pub fn voz_siguiente(app: &App, id: &str) -> Option<(String, crate::estado::Media)> {
    let e = app.estado.lock().unwrap();
    let c = e.datos.chats.get(e.abierto.as_ref()?)?;
    let i = c.mensajes.iter().rposition(|m| m.id == id)?;
    let (actual, sig) = (&c.mensajes[i], c.mensajes.get(i + 1)?);
    let md = sig.media.as_ref().filter(|x| x.tipo == TipoMedia::NotaVoz)?;
    (sig.de_mi == actual.de_mi && sig.autor_jid == actual.autor_jid).then(|| (sig.id.clone(), md.clone()))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_toque_rapido_tambien_cuenta() {
        let tecla = |pressed, modifiers| egui::Event::Key { key: Key::I, physical_key: None, pressed, repeat: false, modifiers };
        // Alt+I pulsado y soltado (también Alt) antes de que se dibuje nada.
        let entrada = egui::RawInput {
            events: vec![tecla(true, egui::Modifiers::ALT), egui::Event::Text("i".into()), tecla(false, egui::Modifiers::NONE)],
            ..Default::default()
        };
        let ctx = Context::default();
        let mut vistos = Vec::new();
        let _ = ctx.run_ui(entrada, |ui| {
            ui.ctx().input_mut(|i| {
                vistos = vec![consumir(i, (true, false, false, Key::I)), consumir(i, (false, true, false, Key::I)), consumir(i, (false, true, false, Key::I))];
            });
        });
        assert_eq!(vistos, [false, true, false]);
    }

    #[test]
    fn sin_combinaciones_repetidas() {
        let mut vistas = std::collections::HashMap::new();
        for (a, n, combos) in TABLA {
            assert!(!combos.is_empty(), "{n}");
            for c in *combos {
                if let Some(otra) = vistas.insert(format!("{c:?}"), a) {
                    panic!("{c:?} está en {otra:?} y en {a:?}");
                }
            }
        }
        // Las de llamada pueden tapar a las normales, pero no entre ellas.
        let v: std::collections::HashSet<String> = LLAMADAS.iter().flat_map(|x| x.2).map(|c| format!("{c:?}")).collect();
        assert_eq!(v.len(), LLAMADAS.len());
        assert_eq!(teclas((true, false, true, Key::F)), ["Ctrl", "Shift", "F"]);
    }
}
