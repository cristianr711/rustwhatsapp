//! Panel derecho de la sección Chats: conversación abierta con el aspecto de
//! WhatsApp Web (tema oscuro, diseño 2025), y el visor de fotos a pantalla completa.
//!
//! Estructura del panel (todo dibujado a mano sobre el `ui` del CentralPanel):
//! - cabecera (64 px) con avatar, nombre, presencia ("en línea", "escribiendo…") e iconos;
//!   clic en el nombre abre "Info. del contacto/grupo", la lupa abre "Buscar mensajes" y ⋮ el menú;
//! - fondo con garabatos ("doodles") y la lista de mensajes en un ScrollArea;
//! - píldora de escribir flotando abajo (con la cita que se responde o el mensaje que se edita),
//!   o la barra "N seleccionados" en el modo "Seleccionar mensajes";
//! - panel lateral derecho (`info_chat`) cuando hay uno abierto;
//! - capas flotantes: menú ⌄ de cada mensaje con la barra de reacciones, menú de adjuntar,
//!   panel de emojis, diálogo "Reenviar mensaje a" y diálogos de confirmación.
//!
//! Lo que usan otros módulos (p. ej. `info_chat.rs`): [`Confirmacion`], [`pedir_confirmacion`],
//! [`accion_chat`], [`avisar`], [`exportar_chat`] e [`ir_a_mensaje`].

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, CornerRadius, Galley, Id, Key, Layout, Margin, Painter, Pos2, Rect, Response,
    Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::capas;
use super::chats::{buscador, casilla, item, item_texto, pildora};
use super::info_chat::{self, PanelDer};
use super::{
    App, AZUL_VISTO, BURBUJA_MIA, BURBUJA_OTRO, CAMPO, CITA_FONDO, CITA_FONDO_MIA, DIVISOR, DOODLE, FONDO, FONDO_RIEL,
    GRIS, GRIS_ICONO, HORA_BURBUJA, HOVER, ROJO, TEXTO, VERDE, boton_icono, color_nombre, emojis,
    etiqueta_dia, fuente, hora_corta, iconos, mmss, negrita, pintar_linea, tamano, una_linea,
};
use crate::conexion::{AccionChat, Comando};
use crate::estado::{Cita, Fase, Media, Mensaje, Mensajes, TipoMedia};
use crate::formato::{self, Enlace, Estilo, Tramo};

/// Firma común de los iconos vectoriales.
type Icono = fn(&Painter, Pos2, f32, Color32);

const ALTO_CABECERA: f32 = 64.0;
/// Con menos ancho que esto, la conversación y el panel de información no caben juntos.
const ANCHO_DOS_COLUMNAS: f32 = 640.0;
const ALTO_PILDORA: f32 = 48.0;
/// Alto extra de la píldora cuando se responde o se edita un mensaje.
const ALTO_CITA_BARRA: f32 = 72.0;
/// Alto de la barra inferior del modo "Seleccionar mensajes".
const ALTO_BARRA_SELECCION: f32 = 62.0;
/// Color del autor "Tú" en las citas.
const AZUL_TU: Color32 = Color32::from_rgb(0x65, 0x8e, 0xff);
/// Reacciones rápidas de la barra (el corazón lleva el selector de variación, como lo envía WhatsApp).
pub(super) const REACCIONES_RAPIDAS: [&str; 6] = ["👍", "❤\u{fe0f}", "😂", "😮", "😢", "🙏"];
/// Solo se pueden editar mensajes de los últimos 15 minutos.
const LIMITE_EDITAR: i64 = 15 * 60;
/// "Eliminar para todos" solo se ofrece durante unas 60 horas.
const LIMITE_PARA_TODOS: i64 = 60 * 3600;
const URL_CIFRADO: &str = "https://faq.whatsapp.com/820124435853543";

// ---------------------------------------------------------------------------
// API pública (la usan `info_chat.rs` y otros módulos)
// ---------------------------------------------------------------------------

/// Referencia mínima a un mensaje (para eliminar uno o varios).
#[derive(Clone, Debug, PartialEq)]
pub struct RefMensaje {
    pub id: String,
    pub autor_jid: String,
    pub de_mi: bool,
}

/// Acción que necesita confirmación con un diálogo modal.
#[derive(Clone, Debug, PartialEq)]
pub enum Confirmacion {
    /// "¿Vaciar este chat?"
    Vaciar { chat: String },
    /// "¿Eliminar este chat?"
    EliminarChat { chat: String },
    /// "¿Bloquear a X?" / "¿Desbloquear a X?"
    Bloquear { jid: String, nombre: String, bloquear: bool },
    /// "¿Salir del grupo "X"?"
    SalirGrupo { jid: String, nombre: String },
    /// "¿Eliminar mensaje?" con "Eliminar para todos" (si `para_todos`) / "Eliminar para mí" / "Cancelar".
    EliminarMensajes { chat: String, mensajes: Vec<RefMensaje>, para_todos: bool },
}

/// Pide confirmación: el diálogo se dibuja en el siguiente cuadro y, al aceptar, se manda el comando.
pub fn pedir_confirmacion(ctx: &egui::Context, c: Confirmacion) {
    guardar(ctx, id_confirmacion(), Some(c));
}

/// Archivar / fijar / silenciar / restringir / marcar como (no) leído: cambia el estado local
/// al instante y manda el cambio al servidor (se sincroniza con el teléfono).
pub fn accion_chat(app: &mut App, chat: &str, a: AccionChat) {
    {
        let mut e = app.estado.lock().unwrap();
        let jid = e.normalizar(chat);
        if let Some(c) = e.datos.chats.get_mut(&jid) {
            match a {
                AccionChat::Archivar(v) => {
                    c.archivado = v;
                    if v {
                        c.fijado = false;
                    }
                }
                AccionChat::Fijar(v) => c.fijado = v,
                AccionChat::Silenciar(v) => c.silenciar(v),
                AccionChat::Restringir(v) => {
                    c.bloqueado = v;
                    if v {
                        c.archivado = false;
                    }
                }
                AccionChat::MarcarLeido(true) => c.no_leidos = 0,
                AccionChat::MarcarLeido(false) => c.no_leidos = c.no_leidos.max(1),
            }
        }
        e.sucio = true;
    }
    app.enviar(Comando::AccionChat { chat: chat.to_string(), accion: a });
}

/// Muestra el aviso flotante de abajo (desaparece solo a los pocos segundos).
pub fn avisar(app: &App, texto: &str) {
    app.estado.lock().unwrap().aviso = Some(texto.to_string());
}

/// Exporta el chat como texto al estilo de WhatsApp ("dd/mm/aa, h:mm a. m. - Autor: texto")
/// en la carpeta de descargas y avisa la ruta.
pub fn exportar_chat(app: &mut App, chat: &str) {
    let (nombre, lineas) = {
        let e = app.estado.lock().unwrap();
        let jid = e.normalizar(chat);
        let nombre = e.nombre_de(&jid);
        let yo = if e.datos.mi_nombre.trim().is_empty() { "Tú".to_string() } else { e.datos.mi_nombre.clone() };
        let grupo = jid.ends_with("@g.us");
        let mut lineas: Vec<String> = Vec::new();
        if let Some(c) = e.datos.chats.get(&jid) {
            if let Some(primero) = c.mensajes.iter().find(|m| m.ts > 0) {
                lineas.push(format!(
                    "{} - Los mensajes y las llamadas están cifrados de extremo a extremo. Solo las personas en este chat pueden leerlos, escucharlos o compartirlos.",
                    fecha_exportar(primero.ts)
                ));
            }
            for m in &c.mensajes {
                let autor = if m.de_mi {
                    yo.clone()
                } else if grupo {
                    if !m.autor.is_empty() { m.autor.clone() } else { e.nombre_de(&m.autor_jid) }
                } else {
                    nombre.clone()
                };
                let cuerpo = if m.eliminado {
                    if m.de_mi { "Eliminaste este mensaje.".to_string() } else { "Se eliminó este mensaje.".to_string() }
                } else if m.media.is_some() {
                    if m.texto.trim().is_empty() {
                        "<Multimedia omitido>".to_string()
                    } else {
                        format!("<Multimedia omitido>\n{}", m.texto)
                    }
                } else if m.editado {
                    format!("{} <Se editó este mensaje.>", m.texto)
                } else {
                    m.texto.clone()
                };
                lineas.push(format!("{} - {}: {}", fecha_exportar(m.ts), autor, cuerpo));
            }
        }
        (nombre, lineas)
    };
    let dir = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from("."));
    let limpio: String = nombre
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    let ruta = dir.join(format!("Chat de WhatsApp con {}.txt", limpio.trim()));
    let mut texto = lineas.join("\n");
    texto.push('\n');
    match std::fs::write(&ruta, texto) {
        Ok(()) => avisar(app, &format!("Chat exportado en {}", ruta.display())),
        Err(err) => avisar(app, &format!("No se pudo exportar el chat: {err}")),
    }
}

/// ¿Se acaba de pedir saltar a un mensaje?
fn hay_salto(ctx: &egui::Context) -> bool {
    leer::<Option<String>>(ctx, id_ir()).flatten().is_some()
}

/// Pide desplazarse hasta un mensaje del chat abierto (se resalta brevemente al llegar).
pub fn ir_a_mensaje(ctx: &egui::Context, id: &str) {
    guardar(ctx, id_ir(), Some(id.to_string()));
    ctx.request_repaint();
}

/// "dd/mm/aa, h:mm a. m." (formato de los chats exportados de WhatsApp en español).
fn fecha_exportar(ts: i64) -> String {
    use chrono::Timelike;
    let Some(t) = super::fecha_local(ts) else { return String::new() };
    let h = t.hour();
    let h12 = if h % 12 == 0 { 12 } else { h % 12 };
    let ampm = if h < 12 { "a. m." } else { "p. m." };
    format!("{}, {}:{:02} {}", t.format("%d/%m/%y"), h12, t.minute(), ampm)
}

// ---------------------------------------------------------------------------
// Estado de la interfaz en la memoria de egui
// ---------------------------------------------------------------------------

fn leer<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, id: Id) -> Option<T> {
    ctx.data(|d| d.get_temp(id))
}

fn guardar<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, id: Id, v: T) {
    ctx.data_mut(|d| d.insert_temp(id, v));
}

fn id_confirmacion() -> Id {
    Id::new("conversacion_confirmacion")
}
fn id_menu_msg() -> Id {
    Id::new("conversacion_menu_mensaje")
}
fn id_reaccion() -> Id {
    Id::new("conversacion_reaccion_pendiente")
}
fn id_edicion() -> Id {
    Id::new("conversacion_edicion")
}
fn id_seleccion() -> Id {
    Id::new("conversacion_seleccion")
}
fn id_reenvio() -> Id {
    Id::new("conversacion_reenvio")
}
fn id_ir() -> Id {
    Id::new("conversacion_ir_a_mensaje")
}
fn id_resaltado() -> Id {
    Id::new("conversacion_resaltado")
}
fn id_tecleo() -> Id {
    Id::new("conversacion_tecleo")
}
/// Chat en el que se está grabando la nota de voz.
fn id_grabacion_chat() -> Id {
    Id::new("conversacion_grabacion_chat")
}
fn id_ultimo_chat() -> Id {
    Id::new("conversacion_ultimo_chat")
}
fn id_presencia() -> Id {
    Id::new("conversacion_presencia_pendiente")
}

fn confirmacion_pendiente(ctx: &egui::Context) -> Option<Confirmacion> {
    leer::<Option<Confirmacion>>(ctx, id_confirmacion()).flatten()
}

/// Menú ⌄ (o solo la barra de reacciones) abierto sobre un mensaje.
#[derive(Clone, Debug)]
struct MenuMsg {
    chat: String,
    id: String,
    /// Punto de anclaje (esquina del ⌄, botón 😊 o puntero).
    ancla: Pos2,
    /// Rectángulo que lo abrió (pulsar en él no lo cierra por "clic fuera").
    origen: Rect,
    /// Solo la barra de reacciones (botón 😊).
    solo_reacciones: bool,
    /// El menú se extiende hacia la izquierda del ancla (mensajes propios).
    derecha: bool,
}

/// Mensaje que se está editando en la barra de redacción.
#[derive(Clone, Debug)]
struct Edicion {
    chat: String,
    id: String,
    original: String,
    /// Lo que había escrito antes de empezar a editar (se recupera al terminar).
    borrador: String,
}

/// Modo "Seleccionar mensajes".
#[derive(Clone, Debug)]
struct Seleccion {
    chat: String,
    ids: Vec<String>,
}

/// Diálogo "Reenviar mensaje a".
#[derive(Clone, Debug)]
struct Reenvio {
    chat: String,
    ids: Vec<String>,
    destinos: Vec<String>,
    busqueda: String,
}

/// "Escribiendo…" enviado al servidor (con antirrebote).
#[derive(Clone, Debug, Default)]
struct Tecleo {
    chat: String,
    activo: bool,
    enviado: f64,
    tecla: f64,
}

fn edicion_de(ctx: &egui::Context, chat: &str) -> Option<Edicion> {
    leer::<Option<Edicion>>(ctx, id_edicion()).flatten().filter(|e| e.chat == chat)
}

fn seleccion_de(ctx: &egui::Context, chat: &str) -> Option<Vec<String>> {
    leer::<Option<Seleccion>>(ctx, id_seleccion()).flatten().filter(|s| s.chat == chat).map(|s| s.ids)
}

fn salir_seleccion(ctx: &egui::Context) {
    guardar(ctx, id_seleccion(), None::<Seleccion>);
}

fn alternar_seleccion(ctx: &egui::Context, chat: &str, id: &str) {
    let mut s = leer::<Option<Seleccion>>(ctx, id_seleccion())
        .flatten()
        .filter(|s| s.chat == chat)
        .unwrap_or(Seleccion { chat: chat.to_string(), ids: Vec::new() });
    if let Some(pos) = s.ids.iter().position(|x| x == id) {
        s.ids.remove(pos);
    } else {
        s.ids.push(id.to_string());
    }
    guardar(ctx, id_seleccion(), Some(s));
}

fn cerrar_menu_msg(ctx: &egui::Context) {
    guardar(ctx, id_menu_msg(), None::<MenuMsg>);
}

pub(super) fn abrir_reenvio(ctx: &egui::Context, chat: &str, ids: Vec<String>) {
    if ids.is_empty() {
        return;
    }
    guardar(
        ctx,
        id_reenvio(),
        Some(Reenvio { chat: chat.to_string(), ids, destinos: Vec::new(), busqueda: String::new() }),
    );
}

fn empezar_edicion(app: &mut App, ctx: &egui::Context, chat: &str, m: &Mensaje) {
    terminar_edicion(app, ctx);
    let borrador = std::mem::take(&mut app.entrada);
    app.entrada = m.texto.clone();
    app.respondiendo = None;
    guardar(
        ctx,
        id_edicion(),
        Some(Edicion { chat: chat.to_string(), id: m.id.clone(), original: m.texto.clone(), borrador }),
    );
    ctx.memory_mut(|mem| mem.request_focus(Id::new("entrada_mensaje")));
}

/// Sale del modo edición y recupera lo que estaba escrito antes.
fn terminar_edicion(app: &mut App, ctx: &egui::Context) {
    if let Some(e) = leer::<Option<Edicion>>(ctx, id_edicion()).flatten() {
        app.entrada = e.borrador;
        guardar(ctx, id_edicion(), None::<Edicion>);
    }
}

// ---- "Escribiendo…" ----

/// Se tecleó algo en la caja: manda "escribiendo" (como mucho cada 10 s).
fn notar_tecla(app: &App, ctx: &egui::Context, chat: &str, ahora: f64) {
    let mut t: Tecleo = leer(ctx, id_tecleo()).unwrap_or_default();
    if t.activo && t.chat != chat {
        app.enviar(Comando::Escribiendo { chat: t.chat.clone(), escribiendo: false });
        t.activo = false;
    }
    if !t.activo || ahora - t.enviado > 10.0 {
        app.enviar(Comando::Escribiendo { chat: chat.to_string(), escribiendo: true });
        t.activo = true;
        t.enviado = ahora;
    }
    t.chat = chat.to_string();
    t.tecla = ahora;
    guardar(ctx, id_tecleo(), t);
}

/// A los 5 s sin teclear se manda "dejó de escribir".
fn revisar_tecleo(app: &App, ctx: &egui::Context, ahora: f64) {
    let t: Tecleo = leer(ctx, id_tecleo()).unwrap_or_default();
    if !t.activo {
        return;
    }
    if ahora - t.tecla > 5.0 {
        dejar_de_escribir(app, ctx);
    } else {
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

fn dejar_de_escribir(app: &App, ctx: &egui::Context) {
    let mut t: Tecleo = leer(ctx, id_tecleo()).unwrap_or_default();
    if t.activo {
        app.enviar(Comando::Escribiendo { chat: t.chat.clone(), escribiendo: false });
        t.activo = false;
        guardar(ctx, id_tecleo(), t);
    }
}

// ---------------------------------------------------------------------------
// Datos copiados del estado (para no mantener el candado mientras se dibuja)
// ---------------------------------------------------------------------------

/// De qué depende [`DatosChat`]: mientras no cambie, se reutiliza el del cuadro anterior.
#[derive(Clone, PartialEq)]
pub(super) struct ClaveDatos {
    id: String,
    cambios: u64,
    tema: u64,
    recien: bool,
    citando: Option<String>,
}

pub(super) struct DatosChat {
    id: String,
    nombre: String,
    yo: String,
    grupo: bool,
    conectado: bool,
    /// Copia instantánea (no duplica los mensajes: ver `compartido::Mensajes`).
    mensajes: Mensajes,
    /// jid -> nombre (autores de citas, de mensajes de grupo sin `autor` y de reacciones).
    nombres: HashMap<String, String>,
    descargando: HashSet<String>,
    /// Línea gris bajo el nombre: presencia, participantes o "haz clic aquí…".
    subtitulo: String,
    silenciado: bool,
    restringido: bool,
    contacto_bloqueado: bool,
    /// El grupo tiene más miembros aparte de mí (muestra los iconos de llamada).
    grupo_con_otros: bool,
    /// Estilo del chat (info_chat::estilo_de).
    burbuja_mia: Color32,
    cita_mia: Color32,
    fondo: Color32,
    dibujos: bool,
    /// Mensajes temporales (segundos; 0 = desactivados).
    temporal: u32,
    /// El usuario eligió un estilo propio para este chat (tiene prioridad sobre el fondo del tema).
    estilo_propio: bool,
    /// Datos de la tarjeta de inicio del grupo (si ya llegó la info del grupo).
    inicio_grupo: Option<InicioGrupo>,
    /// Mensajes fijados vigentes: (id, texto corto), el más nuevo al final.
    fijados: Vec<(String, String)>,
    /// Menciones que aparecen en los mensajes: número tal como viene ("57300…" o un LID) → (jid, nombre).
    menciones: HashMap<String, (String, String)>,
}

/// Lo que muestra la tarjeta de inicio de un grupo.
struct InicioGrupo {
    miembros: usize,
    /// "ti" o el nombre de quien lo creó ("" si no se sabe).
    creador: String,
    creado: i64,
    descripcion: String,
}

impl DatosChat {
    /// Los datos del chat, recalculados solo si algo cambió desde el cuadro anterior.
    fn obtener(app: &mut App, id: &str, segundos_abierto: f64) -> Rc<Self> {
        let clave = ClaveDatos {
            id: id.to_string(),
            cambios: app.estado.cambios(),
            tema: app.tema_version,
            recien: segundos_abierto < 6.0,
            citando: app.respondiendo.as_ref().map(|c| c.autor_jid.clone()),
        };
        if let Some((k, d)) = &app.cache_chat {
            if *k == clave {
                return d.clone();
            }
        }
        let d = Rc::new(Self::leer(app, id, segundos_abierto));
        app.cache_chat = Some((clave, d.clone()));
        d
    }

    fn leer(app: &App, id: &str, segundos_abierto: f64) -> Self {
        let estilo = info_chat::estilo_de(app, id);
        let estilo_propio = estilo != info_chat::EstiloChat::default();
        let fondo = if estilo_propio {
            estilo.fondo
        } else {
            super::tema::con(|t| match &t.fondo_chat {
                super::tema::FondoChat::Solido(c) => c.color(),
                super::tema::FondoChat::Degradado(a, _) => a.color(),
                _ => FONDO(),
            })
        };
        let temporal = info_chat::temporal_de(app, id);
        let e = app.estado.lock().unwrap();
        let chat = e.datos.chats.get(id);
        let mensajes = chat.map(|c| c.mensajes.clone()).unwrap_or_default();
        let (silenciado, restringido) = chat.map(|c| (c.silenciado, c.bloqueado)).unwrap_or((false, false));
        let grupo = id.ends_with("@g.us");
        let mut nombres: HashMap<String, String> = HashMap::new();
        let mut menciones = HashMap::new();
        for m in &mensajes {
            if m.texto.contains('@') {
                buscar_menciones(&e, &m.texto, &mut menciones);
            }
            if let Some(c) = &m.cita {
                if !c.de_mi && !nombres.contains_key(&c.autor_jid) {
                    nombres.insert(c.autor_jid.clone(), e.nombre_de(&c.autor_jid));
                }
            }
            if grupo && !m.de_mi && !nombres.contains_key(&m.autor_jid) {
                nombres.insert(m.autor_jid.clone(), e.nombre_de(&m.autor_jid));
            }
            for (_, q) in &m.reacciones {
                if !q.is_empty() && !nombres.contains_key(q) {
                    nombres.insert(q.clone(), e.nombre_de(q));
                }
            }
        }
        if let Some(c) = &app.respondiendo {
            if !c.de_mi && !nombres.contains_key(&c.autor_jid) {
                nombres.insert(c.autor_jid.clone(), e.nombre_de(&c.autor_jid));
            }
        }

        // Subtítulo de la cabecera.
        let presencia = e.presencias.get(id).cloned().filter(|p| !p.trim().is_empty());
        let recien = segundos_abierto < 6.0;
        let (subtitulo, grupo_con_otros) = if grupo {
            match e.info_grupos.get(id) {
                Some(g) => {
                    let lista = info_chat::nombres_participantes(&e, g);
                    (presencia.unwrap_or(lista), g.participantes.len() > 1)
                }
                None => {
                    let t = if recien { "haz clic aquí para ver la info. del grupo".to_string() } else { String::new() };
                    (presencia.unwrap_or(t), false)
                }
            }
        } else {
            let t = if recien { "haz clic aquí para ver la info. del contacto".to_string() } else { String::new() };
            (presencia.unwrap_or(t), false)
        };
        let contacto_bloqueado =
            e.bloqueados.iter().any(|b| b == id) || e.info_contactos.get(id).is_some_and(|i| i.bloqueado);
        let cita_mia = if estilo.burbuja == BURBUJA_MIA() { CITA_FONDO_MIA() } else { oscurecer(estilo.burbuja, 0.72) };
        let inicio_grupo = if grupo {
            e.info_grupos.get(id).map(|g| {
                let creador = if g.creador.trim().is_empty() {
                    String::new()
                } else if info_chat::mismo_usuario(&e.normalizar(&g.creador), &e.datos.yo) {
                    "ti".to_string()
                } else {
                    e.nombre_de(&g.creador)
                };
                InicioGrupo { miembros: g.participantes.len(), creador, creado: g.creado, descripcion: g.descripcion.clone() }
            })
        } else {
            None
        };

        let ahora = ahora_unix();
        let fijados = chat
            .map(|c| c.mensajes_fijados.iter().filter(|f| f.hasta > ahora).filter_map(|f| c.mensajes.iter().rfind(|m| m.id == f.id && !m.eliminado)).collect::<Vec<_>>())
            .unwrap_or_default()
            .iter()
            .map(|m| (m.id.clone(), formato::plano(&m.resumen(), &|n| menciones.get(n).cloned())))
            .collect();

        DatosChat {
            id: id.to_string(),
            nombre: e.nombre_de(id),
            yo: e.datos.yo.clone(),
            grupo,
            conectado: e.fase == Fase::Conectado,
            mensajes,
            nombres,
            descargando: e.descargando.clone(),
            subtitulo,
            silenciado,
            restringido,
            contacto_bloqueado,
            grupo_con_otros,
            burbuja_mia: estilo.burbuja,
            cita_mia,
            fondo,
            dibujos: estilo.dibujos,
            temporal,
            estilo_propio,
            inicio_grupo,
            fijados,
            menciones,
        }
    }

    /// Nombre a mostrar como autor de una cita.
    fn autor_cita(&self, c: &Cita) -> String {
        if c.de_mi {
            return "Tú".into();
        }
        match self.nombres.get(&c.autor_jid) {
            Some(n) if !n.is_empty() => n.clone(),
            _ => self.nombre.clone(),
        }
    }

    /// Nombre de quien escribió un mensaje.
    fn autor_de(&self, m: &Mensaje) -> String {
        if m.de_mi {
            "Tú".into()
        } else if !m.autor.is_empty() {
            m.autor.clone()
        } else if self.grupo {
            self.nombres.get(&m.autor_jid).cloned().filter(|n| !n.is_empty()).unwrap_or_else(|| self.nombre.clone())
        } else {
            self.nombre.clone()
        }
    }

    fn buscar(&self, id: &str) -> Option<&Mensaje> {
        self.mensajes.iter().find(|m| m.id == id)
    }
}

/// Apunta quién es cada "@número" de un texto (número de teléfono o LID).
pub(super) fn buscar_menciones(e: &crate::estado::Estado, texto: &str, out: &mut HashMap<String, (String, String)>) {
    for trozo in texto.split('@').skip(1) {
        let n: String = trozo.chars().take_while(char::is_ascii_digit).collect();
        if n.len() < 5 || out.contains_key(&n) {
            continue;
        }
        let lid = format!("{n}@lid");
        let jid = match e.datos.lid_a_pn.get(&lid) {
            Some(pn) => pn.clone(),
            None if e.datos.nombres.contains_key(&lid) => lid,
            None => format!("{n}@s.whatsapp.net"),
        };
        // Un número que no es de nadie conocido se deja como está escrito.
        let conocido = info_chat::mismo_usuario(&jid, &e.datos.yo) || e.datos.nombres.contains_key(&jid) || e.datos.chats.contains_key(&jid) || jid.ends_with("@lid");
        if conocido {
            let nombre = if info_chat::mismo_usuario(&jid, &e.datos.yo) && !e.datos.mi_nombre.is_empty() { e.datos.mi_nombre.clone() } else { e.nombre_de(&jid) };
            out.insert(n, (jid, nombre));
        }
    }
}

fn oscurecer(c: Color32, f: f32) -> Color32 {
    Color32::from_rgb((c.r() as f32 * f) as u8, (c.g() as f32 * f) as u8, (c.b() as f32 * f) as u8)
}

/// Acciones que se aplican después de dibujar la lista (evita préstamos cruzados).
enum Accion {
    Visor(String, Media),
    AbrirMenu(MenuMsg),
    CerrarMenu,
    Reaccionar { id: String, emoji: String },
    AlternarSeleccion(String),
    Reenviar(String),
    /// Pulsar un enlace, una mención o un teléfono del texto.
    Enlace(Enlace),
    /// Volver a enviar un mensaje que falló.
    Reintentar(String),
}

// ---------------------------------------------------------------------------
// Panel principal
// ---------------------------------------------------------------------------

pub fn panel(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let ahora = ctx.input(|i| i.time);
    revisar_tecleo(app, &ctx, ahora);
    let abierto = app.estado.lock().unwrap().abierto.clone();
    let Some(id) = abierto else {
        guardar(&ctx, id_ultimo_chat(), (String::new(), 0.0_f64));
        pantalla_vacia(ui);
        dialogo_confirmacion(app, &ctx);
        return;
    };
    let desde = al_abrir(app, &ctx, &id, ahora);
    if ahora - desde < 6.0 {
        // El texto "haz clic aquí…" de la cabecera se quita solo.
        ctx.request_repaint_after(Duration::from_secs_f64((6.05 - (ahora - desde)).max(0.05)));
    }
    let d = DatosChat::obtener(app, &id, ahora - desde);
    let d = &*d;
    marcar_leidos(app, &ctx, d);
    recibir_archivos(app, &ctx, &id);

    // Presencia ("en línea", "últ. vez…") y datos del grupo.
    if let Some(j) = leer::<Option<String>>(&ctx, id_presencia()).flatten() {
        if j == id && d.conectado {
            app.enviar(Comando::SuscribirPresencia { jid: j });
            guardar(&ctx, id_presencia(), None::<String>);
        }
    }
    if d.grupo {
        info_chat::pedir_info_grupo(app, &ctx, &id);
    }

    // Panel lateral derecho (info, buscar, estilo…).
    let todo = ui.max_rect();
    let panel_der = info_chat::panel_abierto(&ctx, &id);
    if panel_der != Some(PanelDer::Buscar) && app.buscar_en_chat.is_some() {
        app.buscar_en_chat = None;
    }
    // Ventana estrecha: no caben los dos, y el panel ocupa el sitio de la conversación (como en WhatsApp Web).
    if let Some(p) = panel_der.clone().filter(|_| todo.width() < ANCHO_DOS_COLUMNAS) {
        info_chat::panel(app, ui, todo, &id, &d.nombre, &d.mensajes, p);
        dialogo_reenviar(app, &ctx);
        dialogo_confirmacion(app, &ctx);
        if capas::esc(&ctx, capas::CONVERSACION) {
            info_chat::volver_panel(&ctx);
        }
        // Se pulsó un resultado de la búsqueda, un destacado…: hay que ver el mensaje.
        if hay_salto(&ctx) {
            info_chat::cerrar_panel(&ctx);
        }
        return;
    }
    let ancho_der = if panel_der.is_some() {
        (todo.width() * 0.42).clamp(300.0, 450.0).min((todo.width() - 300.0).max(260.0))
    } else {
        0.0
    };
    let total = Rect::from_min_max(todo.min, pos2(todo.right() - ancho_der, todo.bottom()));

    // Modos de la barra inferior.
    let seleccion = seleccion_de(&ctx, &id);
    let edicion = edicion_de(&ctx, &id);
    let alto_barra = if seleccion.is_some() {
        ALTO_BARRA_SELECCION
    } else {
        let alto_cita = if app.respondiendo.is_some() || edicion.is_some() { ALTO_CITA_BARRA } else { 0.0 };
        let ancho_campo = total.width() - 24.0 - MARGEN_CAMPO_IZQ - MARGEN_CAMPO_DER;
        4.0 + alto_caja(app, ui, ancho_campo) + alto_cita + 10.0
    };
    let r_cab = Rect::from_min_size(total.min, vec2(total.width(), ALTO_CABECERA));
    let alto_fijado = if d.fijados.is_empty() { 0.0 } else { 44.0 };
    let r_fijado = Rect::from_min_size(pos2(total.left(), r_cab.bottom()), vec2(total.width(), alto_fijado));
    let r_fondo = Rect::from_min_max(pos2(total.left(), r_cab.bottom()), total.max);
    let r_barra = Rect::from_min_max(pos2(total.left(), total.bottom() - alto_barra), total.max);
    let r_msj = Rect::from_min_max(pos2(total.left(), r_fijado.bottom()), pos2(total.right(), r_barra.top()));

    // Fondo (también detrás de la píldora de escribir): el estilo propio del chat o el del tema.
    pintar_fondo(app, ui, r_fondo, d);

    // Mensajes.
    let al_final = lista_mensajes(app, ui, r_msj, d, seleccion.as_ref());

    // Botón flotante "Desplazarse hasta el final".
    if !al_final {
        let c = pos2(r_msj.right() - 38.0, r_msj.bottom() - 30.0);
        let resp = ui
            .interact(Rect::from_center_size(c, Vec2::splat(42.0)), ui.id().with("bajar_al_final"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Desplazarse hasta el final");
        let p = ui.painter();
        p.circle_filled(c + vec2(0.0, 2.0), 21.0, Color32::from_black_alpha(70));
        p.circle_filled(c, 21.0, if resp.hovered() { CAMPO() } else { BURBUJA_OTRO() });
        iconos::flecha_abajo(p, c, 22.0, GRIS_ICONO());
        // Cuántos llegaron mientras se leía más arriba.
        let nuevos = match &app.visto_abajo {
            Some((c, visto)) if *c == id => d.mensajes.iter().rev().take_while(|m| m.id != *visto).filter(|m| !m.de_mi).count(),
            _ => 0,
        };
        if nuevos > 0 {
            let t = if nuevos > 99 { "99+".to_string() } else { nuevos.to_string() };
            let cb = c + vec2(0.0, -20.0);
            let g = p.layout_no_wrap(t, negrita(11.0), super::SOBRE_ACENTO());
            p.rect_filled(Rect::from_center_size(cb, vec2((g.size().x + 10.0).max(19.0), 19.0)), 9.5, VERDE());
            p.galley(cb - g.size() / 2.0, g, super::SOBRE_ACENTO());
        }
        if resp.clicked() {
            app.ir_al_final = true;
        }
    } else if let Some(m) = d.mensajes.last() {
        if !matches!(&app.visto_abajo, Some((c, v)) if *c == id && *v == m.id) {
            app.visto_abajo = Some((id.clone(), m.id.clone()));
        }
    }

    // Barra de escribir o barra de selección.
    let capas = match &seleccion {
        Some(ids) => {
            app.menu_adjuntar = false;
            app.panel_emojis = false;
            barra_seleccion(app, ui, r_barra, d, ids);
            None
        }
        None => Some(barra_escribir(app, ui, r_barra, d, edicion.as_ref())),
    };

    // Mensaje fijado (debajo de la cabecera) y cabecera, encima de la lista.
    if !d.fijados.is_empty() {
        banda_fijado(app, ui, r_fijado, d);
    }
    cabecera(app, ui, r_cab, d, panel_der.as_ref());

    // Panel derecho.
    if let Some(p) = panel_der.clone() {
        let r_der = Rect::from_min_max(pos2(total.right(), todo.top()), todo.max);
        info_chat::panel(app, ui, r_der, &id, &d.nombre, &d.mensajes, p);
    }

    // Capas flotantes.
    if let Some((pildora_r, r_clip, r_emoji)) = capas {
        if app.menu_adjuntar {
            menu_adjuntar(app, &ctx, pos2(r_clip.center().x, pildora_r.top() - 4.0), r_clip, d);
        }
        if app.panel_emojis {
            panel_emojis(app, &ctx, pos2(r_emoji.center().x, pildora_r.top() - 12.0), pildora_r, d);
        }
    }
    menu_mensaje(app, &ctx, d);
    dialogo_reenviar(app, &ctx);
    dialogo_confirmacion(app, &ctx);

    // Esc cierra una cosa cada vez, empezando por la de más arriba.
    let hay_algo = crate::grabadora::grabando()
        || leer::<Option<MenuMsg>>(&ctx, id_menu_msg()).flatten().is_some()
        || app.panel_emojis
        || app.menu_adjuntar
        || edicion.is_some()
        || app.respondiendo.is_some()
        || seleccion.is_some()
        || panel_der.is_some();
    if hay_algo && capas::esc(&ctx, capas::CONVERSACION) {
        // egui quita el foco con Esc: se devuelve al cuadro de mensaje para seguir escribiendo.
        ctx.memory_mut(|m| m.request_focus(Id::new("entrada_mensaje")));
        if crate::grabadora::grabando() {
            crate::grabadora::cancelar();
        } else if leer::<Option<MenuMsg>>(&ctx, id_menu_msg()).flatten().is_some() {
            cerrar_menu_msg(&ctx);
        } else if app.panel_emojis || app.menu_adjuntar {
            app.panel_emojis = false;
            app.menu_adjuntar = false;
            guardar(&ctx, id_reaccion(), None::<String>);
        } else if edicion.is_some() {
            terminar_edicion(app, &ctx);
        } else if app.respondiendo.is_some() {
            app.respondiendo = None;
        } else if seleccion.is_some() {
            salir_seleccion(&ctx);
        } else if panel_der.is_some() {
            // De un subpanel ("Archivos", "Cifrado"…) se vuelve al anterior.
            info_chat::volver_panel(&ctx);
        }
    }
}

/// Banda con el mensaje fijado: pulsarla lleva al mensaje (con varios, va pasando de uno a otro).
fn banda_fijado(app: &mut App, ui: &mut Ui, r: Rect, d: &DatosChat) {
    let clave = Id::new(("fijado_actual", &d.id));
    let n = d.fijados.len();
    // Se empieza por el más nuevo.
    let k = ui.ctx().data(|x| x.get_temp::<usize>(clave)).unwrap_or(0) % n;
    let (id, texto) = &d.fijados[n - 1 - k];
    let resp = ui.interact(r, ui.id().with("banda_fijado"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter().clone();
    p.rect_filled(r, 0.0, if resp.hovered() { HOVER() } else { FONDO_RIEL() });
    p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, DIVISOR()));
    // Rayitas a la izquierda: cuántos hay y cuál se ve.
    for i in 0..n {
        let h = (r.height() - 14.0) / n as f32;
        let y = r.top() + 7.0 + i as f32 * h;
        p.rect_filled(Rect::from_min_size(pos2(r.left() + 10.0, y + 1.0), vec2(3.0, h - 2.0)), 1.5, if i == n - 1 - k { VERDE() } else { CAMPO() });
    }
    iconos::fijar(&p, pos2(r.left() + 32.0, r.center().y), 17.0, GRIS_ICONO());
    pintar_linea(ui, pos2(r.left() + 52.0, r.center().y - 9.5), texto, fuente(14.0), TEXTO(), r.width() - 110.0);
    let x = boton_icono(ui, pos2(r.right() - 26.0, r.center().y), 15.0, "desfijar", |p, c, col| iconos::cerrar(p, c, 17.0, col)).on_hover_text("Desfijar para todos");
    if x.clicked() {
        if let Some(m) = d.buscar(id) {
            app.enviar(Comando::FijarMensaje { chat: d.id.clone(), id: id.clone(), autor_jid: m.autor_jid.clone(), de_mi: m.de_mi, segundos: 0 });
        }
    } else if resp.clicked() {
        ir_a_mensaje(ui.ctx(), id);
        ui.ctx().data_mut(|x| x.insert_temp(clave, (k + 1) % n));
    }
}

/// Fondo de la conversación. Si el usuario eligió un estilo para este chat (Info → "Estilo del
/// chat"), manda ese; si no, el `fondo_chat` del tema (garabatos, sólido, degradado o imagen).
fn pintar_fondo(app: &mut App, ui: &Ui, r: Rect, d: &DatosChat) {
    let p = ui.painter_at(r);
    if d.estilo_propio {
        p.rect_filled(r, 0.0, d.fondo);
        if d.dibujos {
            fondo_garabatos(&p, r, DOODLE());
        }
        return;
    }
    let fondo = super::tema::con(|t| t.fondo_chat.clone());
    // Si ya no hay fondo animado, se detiene su reproductor (libera CPU).
    if !matches!(&fondo, super::tema::FondoChat::Imagen { ruta, .. } if super::fondo_video::es_video(ruta)) {
        super::fondo_video::detener();
    }
    match fondo {
        super::tema::FondoChat::Garabatos => {
            p.rect_filled(r, 0.0, FONDO());
            fondo_garabatos(&p, r, DOODLE());
        }
        super::tema::FondoChat::Solido(c) => {
            p.rect_filled(r, 0.0, c.color());
        }
        super::tema::FondoChat::Degradado(a, b) => {
            let (a, b) = (a.color(), b.color());
            let mut malla = egui::Mesh::default();
            malla.colored_vertex(r.left_top(), a);
            malla.colored_vertex(r.right_top(), a);
            malla.colored_vertex(r.right_bottom(), b);
            malla.colored_vertex(r.left_bottom(), b);
            malla.add_triangle(0, 1, 2);
            malla.add_triangle(0, 2, 3);
            p.add(Shape::mesh(malla));
        }
        super::tema::FondoChat::Imagen { ruta, oscurecer } => {
            p.rect_filled(r, 0.0, FONDO());
            let clave = format!("fondo_chat:{}", ruta.display());
            // Fondo animado (video/GIF) o imagen fija.
            let tex = if super::fondo_video::es_video(&ruta) {
                super::fondo_video::textura(ui.ctx(), &ruta)
            } else {
                app.tex_archivo(ui.ctx(), &clave, &ruta, 2048)
            };
            if let Some(t) = tex {
                // "Cover": llena el área recortando lo que sobre, centrado.
                let uv = super::visor::uv_cubrir(tam_tex(&t), r.size());
                p.image(t.id(), r, uv, Color32::WHITE);
            }
            if oscurecer > 0 {
                p.rect_filled(r, 0.0, Color32::from_black_alpha(oscurecer));
            }
        }
    }
}

/// Detecta que se abrió otro chat: reinicia los modos y prepara la suscripción a la presencia.
/// Devuelve el instante (tiempo de egui) en que se abrió el chat.
fn al_abrir(app: &mut App, ctx: &egui::Context, id: &str, ahora: f64) -> f64 {
    let previo: (String, f64) = leer(ctx, id_ultimo_chat()).unwrap_or_default();
    if previo.0 == id {
        return previo.1;
    }
    dejar_de_escribir(app, ctx);
    terminar_edicion(app, ctx);
    crate::grabadora::cancelar();
    cambiar_borrador(app, Some(id));
    app.alturas = Alturas::default();
    ctx.memory_mut(|mem| mem.request_focus(Id::new("entrada_mensaje")));
    guardar(ctx, id_ultimo_chat(), (id.to_string(), ahora));
    cerrar_menu_msg(ctx);
    salir_seleccion(ctx);
    guardar(ctx, id_reaccion(), None::<String>);
    let individual = id.ends_with("@s.whatsapp.net") || id.ends_with("@lid");
    guardar(ctx, id_presencia(), individual.then(|| id.to_string()));
    ahora
}

/// Cierra el chat abierto ("Cerrar chat").
fn cerrar_chat(app: &mut App, ctx: &egui::Context) {
    crate::grabadora::cancelar();
    dejar_de_escribir(app, ctx);
    terminar_edicion(app, ctx);
    cambiar_borrador(app, None);
    app.divisor = None;
    app.estado.lock().unwrap().abierto = None;
    app.respondiendo = None;
    app.buscar_en_chat = None;
    app.menu_adjuntar = false;
    app.panel_emojis = false;
    info_chat::cerrar_panel(ctx);
    salir_seleccion(ctx);
    cerrar_menu_msg(ctx);
    guardar(ctx, id_ultimo_chat(), (String::new(), 0.0_f64));
}

/// Guarda lo escrito como borrador del chat al que pertenece y recupera el del chat `nuevo`.
pub(super) fn cambiar_borrador(app: &mut App, nuevo: Option<&str>) {
    let mut e = app.estado.lock().unwrap();
    if let Some(viejo) = app.entrada_de.take() {
        let texto = if app.entrada.trim().is_empty() { String::new() } else { app.entrada.clone() };
        if e.datos.chats.get(&viejo).is_some_and(|c| c.borrador != texto) {
            e.chat_mut(&viejo).borrador = texto;
        }
    }
    app.entrada = nuevo.and_then(|n| e.datos.chats.get(n)).map(|c| c.borrador.clone()).unwrap_or_default();
    app.entrada_de = nuevo.map(str::to_string);
}

/// Archivos soltados sobre la ventana o una imagen pegada con Ctrl+V: abre la confirmación de envío.
fn recibir_archivos(app: &mut App, ctx: &egui::Context, chat: &str) {
    let (rutas, encima, imagen) = ctx.input(|i| {
        let rutas: Vec<PathBuf> = i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect();
        let imagen = i.events.iter().find_map(|e| match e {
            egui::Event::PasteImage(img) => Some(img.clone()),
            _ => None,
        });
        (rutas, !i.raw.hovered_files.is_empty(), imagen)
    });
    if encima {
        let r = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("soltar_archivos")));
        p.rect_filled(r, 0.0, Color32::from_black_alpha(170));
        p.rect_stroke(r.shrink(24.0), 18.0, Stroke::new(2.0, VERDE()), StrokeKind::Inside);
        iconos::documento(&p, r.center() - vec2(0.0, 34.0), 54.0, VERDE());
        p.text(r.center() + vec2(0.0, 24.0), Align2::CENTER_CENTER, "Suelta aquí los archivos para enviarlos", negrita(19.0), Color32::WHITE);
    }
    if !rutas.is_empty() {
        super::adjuntar::confirmar_rutas(chat, rutas);
    }
    if let Some(img) = imagen {
        if let Err(err) = super::adjuntar::confirmar_imagen(chat, &img) {
            avisar(app, &err);
        }
    }
}

/// Pantalla sin chat abierto (como WhatsApp Web 2025).
fn pantalla_vacia(ui: &mut Ui) {
    let r = ui.max_rect();
    let p = ui.painter();
    p.rect_filled(r, 0.0, FONDO());
    let c = pos2(r.center().x, r.center().y - 70.0);

    // Ilustración sencilla: portátil con dos burbujas.
    let gris = Color32::from_gray(70);
    let pantalla = Rect::from_center_size(c, vec2(220.0, 140.0));
    p.rect_filled(pantalla, 10.0, FONDO_RIEL());
    p.rect_stroke(pantalla, 10.0, Stroke::new(2.0, gris), StrokeKind::Inside);
    let base = Rect::from_center_size(pos2(c.x, pantalla.bottom() + 8.0), vec2(270.0, 12.0));
    p.rect_filled(base, CornerRadius { nw: 2, ne: 2, sw: 8, se: 8 }, gris);
    let b1 = Rect::from_min_size(pantalla.min + vec2(22.0, 26.0), vec2(110.0, 26.0));
    let b2 = Rect::from_min_size(pos2(pantalla.right() - 22.0 - 96.0, pantalla.top() + 62.0), vec2(96.0, 26.0));
    let b3 = Rect::from_min_size(pantalla.min + vec2(22.0, 98.0), vec2(70.0, 22.0));
    p.rect_filled(b1, CornerRadius { nw: 0, ne: 8, sw: 8, se: 8 }, BURBUJA_OTRO());
    p.rect_filled(b2, CornerRadius { nw: 8, ne: 0, sw: 8, se: 8 }, BURBUJA_MIA());
    p.rect_filled(b3, CornerRadius { nw: 0, ne: 8, sw: 8, se: 8 }, BURBUJA_OTRO());

    p.text(pos2(c.x, pantalla.bottom() + 64.0), Align2::CENTER_CENTER, "WhatsApp Rust", fuente(32.0), TEXTO());
    p.text(pos2(c.x, pantalla.bottom() + 92.0), Align2::CENTER_CENTER, "By Cris", fuente(11.0), GRIS());
    p.text(
        pos2(c.x, pantalla.bottom() + 120.0),
        Align2::CENTER_CENTER,
        "Envía y recibe mensajes sin mantener tu teléfono conectado.",
        fuente(14.0),
        GRIS(),
    );

    // Pie: candado + texto, centrados.
    let g = p.layout("Tus mensajes personales están cifrados de extremo a extremo".into(), fuente(13.0), GRIS(), (r.width() - 70.0).max(120.0));
    let ancho = 14.0 + 6.0 + g.size().x;
    let x0 = r.center().x - ancho / 2.0;
    let y = r.bottom() - 40.0;
    iconos::candado(p, pos2(x0 + 7.0, y), 14.0, GRIS());
    p.galley(pos2(x0 + 20.0, y - g.size().y / 2.0), g, GRIS());
}

/// Envía confirmaciones de lectura de los mensajes entrantes nuevos del chat abierto.
fn marcar_leidos(app: &mut App, ctx: &egui::Context, d: &DatosChat) {
    // La primera vez que se dibuja el chat, lo existente ya se trató en `abrir_chat`.
    let clave = Id::new(("leidos_iniciado", &d.id));
    if !ctx.data(|m| m.get_temp::<bool>(clave)).unwrap_or(false) {
        for m in d.mensajes.iter().filter(|m| !m.de_mi) {
            app.leidos_enviados.insert(m.id.clone());
        }
        ctx.data_mut(|m| m.insert_temp(clave, true));
        return;
    }
    // Solo si la ventana tiene el foco (si no, se marcarán al volver).
    let enfocada = ctx.input(|i| i.viewport().focused.unwrap_or(true));
    if !d.conectado || !enfocada {
        return;
    }
    let nuevos: Vec<(String, String)> = d
        .mensajes
        .iter()
        .rev()
        .take(100)
        .filter(|m| !m.de_mi && !m.id.is_empty() && !app.leidos_enviados.contains(&m.id))
        .map(|m| (m.id.clone(), m.autor_jid.clone()))
        .collect();
    if nuevos.is_empty() {
        return;
    }
    for (i, _) in &nuevos {
        app.leidos_enviados.insert(i.clone());
    }
    if let Some(c) = app.estado.lock().unwrap().datos.chats.get_mut(&d.id) {
        c.no_leidos = 0;
    }
    app.enviar(Comando::MarcarLeido { chat: d.id.clone(), mensajes: nuevos });
}

// ---------------------------------------------------------------------------
// Cabecera y menú ⋮ (3.1 y 3.2 del inventario)
// ---------------------------------------------------------------------------

/// Opciones del menú ⋮ de la cabecera.
#[derive(Clone, Debug, PartialEq)]
enum OpCabecera {
    Info,
    Buscar,
    Seleccionar,
    Silenciar(i64),
    /// Meter o sacar el chat de una lista: (id, dentro).
    EnLista(String, bool),
    Temporales,
    Restringir(bool),
    Estilo,
    Favorito(bool),
    NuevaLista,
    Exportar,
    Cerrar,
    EnlaceLlamada,
    LlamadaGrupo,
    Reportar,
    Bloquear(bool),
    Vaciar,
    Eliminar,
    AnadirMiembro,
    SalirGrupo,
}

fn cabecera(app: &mut App, ui: &mut Ui, r: Rect, d: &DatosChat, panel: Option<&PanelDer>) {
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    p.rect_filled(r, 0.0, FONDO());
    p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, DIVISOR()));

    // Iconos de la derecha: en grupos, las llamadas solo si hay más miembros.
    let mut botones: Vec<(Icono, &'static str, u8)> = Vec::new();
    if !d.grupo || d.grupo_con_otros {
        botones.push((iconos::videollamada as Icono, "Videollamada", 0));
        botones.push((iconos::llamada as Icono, "Llamada", 1));
    }
    botones.push((iconos::buscar as Icono, "Buscar", 2));
    botones.push((iconos::menu as Icono, "Menú", 3));
    let primer_x = r.right() - 36.0 - (botones.len() - 1) as f32 * 56.0;

    // Avatar + nombre + subtítulo: clic → Info. del contacto / del grupo.
    let zona = Rect::from_min_max(pos2(r.left() + 12.0, r.top() + 4.0), pos2((primer_x - 30.0).max(r.left() + 80.0), r.bottom() - 4.0));
    let rz = ui
        .interact(zona, ui.id().with("cabecera_info"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let c_av = pos2(r.left() + 36.0, r.center().y);
    app.dibujar_avatar(ui, c_av, 20.0, &d.id);
    if d.temporal > 0 {
        // Insignia de mensajes temporales sobre el avatar.
        let cb = c_av + vec2(14.0, 13.0);
        p.circle_filled(cb, 8.5, FONDO());
        iconos::reloj(&p, cb, 12.0, GRIS_ICONO());
    }
    let x_txt = r.left() + 68.0;
    let ancho_txt = (zona.right() - x_txt).max(40.0);
    let g = una_linea(ui, &d.nombre, negrita(16.0), TEXTO(), ancho_txt);
    if d.subtitulo.is_empty() {
        p.galley(pos2(x_txt, r.center().y - g.size().y / 2.0), g, TEXTO());
    } else {
        let s = una_linea(ui, &d.subtitulo, fuente(13.0), GRIS(), ancho_txt);
        let alto_g = g.size().y;
        let y0 = r.center().y - (alto_g + 1.0 + s.size().y) / 2.0;
        p.galley(pos2(x_txt, y0), g, TEXTO());
        p.galley(pos2(x_txt, y0 + alto_g + 1.0), s, GRIS());
    }
    if rz.clicked() {
        let que = if d.grupo { PanelDer::InfoGrupo } else { PanelDer::InfoContacto };
        info_chat::abrir_panel(&ctx, &d.id, que);
    }

    let id_menu_cab = Id::new("conversacion_menu_cabecera_abierto");
    let menu_abierto: bool = leer(&ctx, id_menu_cab).unwrap_or(false);
    let buscando = panel == Some(&PanelDer::Buscar);
    let mut resp_menu: Option<Response> = None;
    for (k, (ico, texto, tag)) in botones.iter().enumerate() {
        let c = pos2(primer_x + k as f32 * 56.0, r.center().y);
        if (*tag == 2 && buscando) || (*tag == 3 && menu_abierto) {
            p.circle_filled(c, 20.0, HOVER());
        }
        let ico = *ico;
        let resp = boton_icono(ui, c, 20.0, ("cabecera", *tag), move |p, c, _| ico(p, c, 24.0, TEXTO())).on_hover_text(*texto);
        match *tag {
            0 | 1 => {
                if resp.clicked() {
                    if d.id.ends_with("@g.us") {
                        avisar(app, "Las llamadas de grupo todavía no están disponibles en este cliente");
                    } else {
                        app.enviar(Comando::Llamar { jid: d.id.clone(), video: *tag == 0 });
                    }
                }
            }
            2 => {
                if resp.clicked() {
                    if buscando {
                        info_chat::cerrar_panel(&ctx);
                        app.buscar_en_chat = None;
                    } else {
                        abrir_busqueda(app, &ctx, &d.id);
                    }
                }
            }
            _ => resp_menu = Some(resp),
        }
    }

    // Menú ⋮.
    let mut op: Option<OpCabecera> = None;
    let mut abierto_ahora = false;
    if let Some(rm) = resp_menu {
        let favorito = super::chats::favoritos(app).contains(&d.id);
        abierto_ahora = egui::Popup::menu(&rm)
            .align(egui::RectAlign::BOTTOM_END)
            .show(|ui| {
                op = menu_cabecera(ui, d, favorito, &super::listas::de_chat(app, &d.id));
            })
            .is_some();
    }
    guardar(&ctx, id_menu_cab, abierto_ahora);
    if let Some(o) = op {
        aplicar_op_cabecera(app, &ctx, d, o);
    }
}

/// Abre el panel "Buscar mensajes" con el foco en el campo.
pub(super) fn abrir_busqueda(app: &mut App, ctx: &egui::Context, chat: &str) {
    info_chat::abrir_panel(ctx, chat, PanelDer::Buscar);
    app.buscar_en_chat = Some(String::new());
    ctx.memory_mut(|mem| mem.request_focus(Id::new("buscar_en_chat")));
}

/// Opción del menú ⋮: devuelve si se pulsó (y cierra el menú).
fn opcion_menu(ui: &mut Ui, ico: Icono, texto: &str) -> bool {
    let pulsada = item(ui, ico, texto, TEXTO()).clicked();
    if pulsada {
        ui.close();
    }
    pulsada
}

/// Contenido del menú ⋮ (opciones exactas de WhatsApp Web para chat individual y grupo).
fn menu_cabecera(ui: &mut Ui, d: &DatosChat, favorito: bool, listas: &[(String, String, bool)]) -> Option<OpCabecera> {
    let mut op: Option<OpCabecera> = None;
    if d.grupo {
        if opcion_menu(ui, iconos::agregar_contacto, "Añadir miembro") {
            op = Some(OpCabecera::AnadirMiembro);
        }
        if opcion_menu(ui, iconos::info, "Info. del grupo") {
            op = Some(OpCabecera::Info);
        }
    } else if opcion_menu(ui, iconos::info, "Info. del contacto") {
        op = Some(OpCabecera::Info);
    }
    if opcion_menu(ui, iconos::buscar, "Buscar") {
        op = Some(OpCabecera::Buscar);
    }
    if opcion_menu(ui, iconos::seleccionar, "Seleccionar mensajes") {
        op = Some(OpCabecera::Seleccionar);
    }

    // Silenciar notificaciones ▸
    if d.silenciado {
        if opcion_menu(ui, iconos::campana, "Desactivar silencio de notificaciones") {
            op = Some(OpCabecera::Silenciar(0));
        }
    } else {
        submenu(ui, iconos::silenciado, "Silenciar notificaciones", |ui| {
            for (t, hasta) in super::chats::opciones_silencio() {
                if item_texto(ui, t, TEXTO()).clicked() {
                    op = Some(OpCabecera::Silenciar(hasta));
                    ui.close();
                }
            }
        });
    }

    if opcion_menu(ui, iconos::reloj, "Mensajes temporales") {
        op = Some(OpCabecera::Temporales);
    }
    let (t_restr, v_restr) = if d.restringido { ("Quitar restricción", false) } else { ("Restringir chat", true) };
    if opcion_menu(ui, iconos::candado, t_restr) {
        op = Some(OpCabecera::Restringir(v_restr));
    }
    if opcion_menu(ui, info_chat::ico_paleta, "Estilo del chat") {
        op = Some(OpCabecera::Estilo);
    }
    let t_fav = if favorito { "Quitar de Favoritos" } else { "Añadir a Favoritos" };
    if opcion_menu(ui, info_chat::ico_corazon, t_fav) {
        op = Some(OpCabecera::Favorito(!favorito));
    }

    // Añadir a la lista ▸
    submenu(ui, info_chat::ico_lista, "Añadir a la lista", |ui| {
        for (id, nombre, dentro) in listas {
            if item_texto(ui, &if *dentro { format!("✓ {nombre}") } else { nombre.clone() }, TEXTO()).clicked() {
                op = Some(OpCabecera::EnLista(id.clone(), !dentro));
                ui.close();
            }
        }
        if item_texto(ui, "+ Nueva lista", VERDE()).clicked() {
            op = Some(OpCabecera::NuevaLista);
            ui.close();
        }
    });

    if opcion_menu(ui, iconos::descarga, "Exportar chat") {
        op = Some(OpCabecera::Exportar);
    }
    if opcion_menu(ui, iconos::cerrar, "Cerrar chat") {
        op = Some(OpCabecera::Cerrar);
    }
    if d.grupo {
        ui.separator();
        if opcion_menu(ui, info_chat::ico_vaciar, "Vaciar chat") {
            op = Some(OpCabecera::Vaciar);
        }
        if opcion_menu(ui, iconos::salir, "Salir del grupo") {
            op = Some(OpCabecera::SalirGrupo);
        }
    } else {
        if opcion_menu(ui, iconos::enlace, "Enviar enlace de llamada") {
            op = Some(OpCabecera::EnlaceLlamada);
        }
        if opcion_menu(ui, iconos::llamada, "Nueva llamada en grupo") {
            op = Some(OpCabecera::LlamadaGrupo);
        }
        if opcion_menu(ui, info_chat::ico_reportar, "Reportar") {
            op = Some(OpCabecera::Reportar);
        }
        let t_bloq = if d.contacto_bloqueado { "Desbloquear" } else { "Bloquear" };
        if opcion_menu(ui, info_chat::ico_prohibido, t_bloq) {
            op = Some(OpCabecera::Bloquear(!d.contacto_bloqueado));
        }
        if opcion_menu(ui, info_chat::ico_vaciar, "Vaciar chat") {
            op = Some(OpCabecera::Vaciar);
        }
        if opcion_menu(ui, iconos::papelera, "Eliminar chat") {
            op = Some(OpCabecera::Eliminar);
        }
    }
    op
}

/// Submenú ▸ con icono (usa el submenú de egui y pinta el icono en el hueco del texto).
fn submenu(ui: &mut Ui, icono: Icono, texto: &str, contenido: impl FnOnce(&mut Ui)) {
    let anterior = ui.spacing().button_padding;
    ui.spacing_mut().button_padding = vec2(8.0, 11.0);
    let etiqueta = egui::RichText::new(format!("          {texto}")).font(fuente(14.5)).color(TEXTO());
    let r = ui.menu_button(etiqueta, |ui| {
        ui.set_min_width(160.0);
        contenido(ui);
    });
    ui.spacing_mut().button_padding = anterior;
    icono(ui.painter(), pos2(r.response.rect.left() + 22.0, r.response.rect.center().y), 18.0, GRIS_ICONO());
}

fn aplicar_op_cabecera(app: &mut App, ctx: &egui::Context, d: &DatosChat, op: OpCabecera) {
    let chat = d.id.as_str();
    match op {
        OpCabecera::Info => {
            let que = if d.grupo { PanelDer::InfoGrupo } else { PanelDer::InfoContacto };
            info_chat::abrir_panel(ctx, chat, que);
        }
        OpCabecera::Buscar => abrir_busqueda(app, ctx, chat),
        OpCabecera::Seleccionar => {
            terminar_edicion(app, ctx);
            app.respondiendo = None;
            cerrar_menu_msg(ctx);
            guardar(ctx, id_seleccion(), Some(Seleccion { chat: chat.to_string(), ids: Vec::new() }));
        }
        OpCabecera::Silenciar(v) => accion_chat(app, chat, AccionChat::Silenciar(v)),
        OpCabecera::Temporales => info_chat::abrir_panel(ctx, chat, PanelDer::Temporales),
        OpCabecera::Restringir(v) => accion_chat(app, chat, AccionChat::Restringir(v)),
        OpCabecera::Estilo => info_chat::abrir_panel(ctx, chat, PanelDer::Estilo),
        OpCabecera::Favorito(v) => {
            super::chats::poner_favorito(app, chat, v);
            avisar(app, if v { "Se añadió a Favoritos" } else { "Se quitó de Favoritos" });
        }
        OpCabecera::NuevaLista => super::listas::nueva(&[chat.to_string()]),
        OpCabecera::EnLista(id, dentro) => super::listas::alternar(app, &id, chat, dentro),
        OpCabecera::Exportar => exportar_chat(app, chat),
        OpCabecera::Cerrar => cerrar_chat(app, ctx),
        OpCabecera::EnlaceLlamada => {
            avisar(app, "Creando el enlace de llamada…");
            app.enviar(Comando::EnlaceLlamada { video: true });
        }
        OpCabecera::LlamadaGrupo => avisar(app, "Las llamadas de grupo todavía no están disponibles en este cliente"),
        OpCabecera::Reportar => avisar(app, "Reportar no está disponible en este cliente"),
        OpCabecera::Bloquear(v) => pedir_confirmacion(
            ctx,
            Confirmacion::Bloquear { jid: chat.to_string(), nombre: d.nombre.clone(), bloquear: v },
        ),
        OpCabecera::Vaciar => pedir_confirmacion(ctx, Confirmacion::Vaciar { chat: chat.to_string() }),
        OpCabecera::Eliminar => pedir_confirmacion(ctx, Confirmacion::EliminarChat { chat: chat.to_string() }),
        OpCabecera::AnadirMiembro => super::grupos::anadir_miembros(chat),
        OpCabecera::SalirGrupo => {
            pedir_confirmacion(ctx, Confirmacion::SalirGrupo { jid: chat.to_string(), nombre: d.nombre.clone() })
        }
    }
}

// ---------------------------------------------------------------------------
// Lista de mensajes
// ---------------------------------------------------------------------------

/// Alturas ya medidas de los mensajes del chat abierto. Con esto solo se dibuja (y se mide) lo que
/// se ve: un chat con miles de mensajes cuesta lo mismo por cuadro que uno con veinte.
#[derive(Default)]
pub(super) struct Alturas {
    chat: String,
    /// Ancho de burbuja y versión del tema con los que se midió.
    con: (u32, u64),
    rev: u64,
    filas: Vec<FilaMedida>,
    /// Alto de lo que va antes del primer mensaje (botón, tarjeta del grupo, avisos).
    cabecera: f32,
    /// Desplazamiento de la lista en el cuadro anterior.
    desplazado: f32,
    /// Lo que cambió de alto por encima de lo visible: se compensa para que la lista no salte.
    ajuste: f32,
}

#[derive(Clone, Copy)]
struct FilaMedida {
    id: u64,
    /// Resumen de lo que influye en el alto; si cambia, hay que medir otra vez.
    huella: u64,
    alto: Option<f32>,
    /// Primer mensaje de una racha del mismo autor (lleva colita y más separación).
    primero: bool,
    /// Primer mensaje de un día (lleva la pastilla con la fecha encima).
    nuevo_dia: bool,
}

/// Alto de la pastilla de día con sus márgenes.
const ALTO_DIA: f32 = 12.0 + 26.0 + 4.0;
/// Alto de la línea "N mensajes no leídos".
const ALTO_DIVISOR: f32 = 44.0;

impl FilaMedida {
    /// Espacio por encima de la burbuja.
    fn antes(&self) -> f32 {
        (if self.nuevo_dia { ALTO_DIA } else { 0.0 }) + if self.primero { 10.0 } else { 2.0 }
    }
}

fn huella_alto(m: &Mensaje, primero: bool) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    (&m.texto, primero, m.eliminado, m.editado, m.destacado, m.fallido, m.reenviado, m.reacciones.is_empty()).hash(&mut h);
    if let Some(x) = &m.media {
        (x.tipo as u8, x.ancho, x.alto, x.segundos, x.miniatura).hash(&mut h);
    }
    if let Some(c) = &m.cita {
        (&c.texto, c.media.map(|t| t as u8)).hash(&mut h);
    }
    if let Some(l) = &m.enlace {
        (&l.titulo, &l.descripcion, l.miniatura, l.hq.is_some()).hash(&mut h);
    }
    if let Some(e) = &m.encuesta {
        (&e.pregunta, &e.opciones).hash(&mut h);
    }
    if let Some(e) = &m.evento {
        (&e.nombre, &e.descripcion, e.inicio, &e.ubicacion, &e.enlace_llamada, e.cancelado).hash(&mut h);
    }
    h.finish()
}

impl Alturas {
    /// Alinea las medidas con los mensajes actuales, conservando las que siguen valiendo.
    fn actualizar(&mut self, d: &DatosChat, max_b: f32, tema: u64) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let con = (max_b.round() as u32, tema);
        if self.chat != d.id || self.con != con {
            let mismo = self.chat == d.id;
            *self = Alturas { chat: d.id.clone(), con, cabecera: if mismo { self.cabecera } else { 0.0 }, desplazado: self.desplazado, ..Default::default() };
        } else if self.rev == d.mensajes.rev() {
            return;
        }
        self.rev = d.mensajes.rev();
        let viejas: HashMap<u64, FilaMedida> = self.filas.iter().map(|f| (f.id, *f)).collect();
        let ancla = self.filas.first().map(|f| f.id);
        let mut nuevas = Vec::with_capacity(d.mensajes.len());
        let mut previo: Option<(&Mensaje, i32)> = None;
        let mut agregado_arriba = 0.0;
        let mut antes_del_ancla = ancla.is_some();
        for m in &d.mensajes {
            let dia = super::fecha_local(m.ts).map(|t| chrono::Datelike::num_days_from_ce(&t)).unwrap_or(0);
            let nuevo_dia = m.ts > 0 && previo.is_none_or(|(_, x)| x != dia);
            let primero = nuevo_dia || previo.is_none_or(|(p, _)| p.de_mi != m.de_mi || p.autor_jid != m.autor_jid);
            let mut h = DefaultHasher::new();
            m.id.hash(&mut h);
            if m.id.is_empty() {
                (m.ts, &m.texto).hash(&mut h);
            }
            let id = h.finish();
            let huella = huella_alto(m, primero);
            let alto = viejas.get(&id).filter(|f| f.huella == huella).and_then(|f| f.alto);
            let f = FilaMedida { id, huella, alto, primero, nuevo_dia };
            if ancla == Some(id) {
                antes_del_ancla = false;
            }
            if antes_del_ancla {
                agregado_arriba += f.antes() + alto.unwrap_or_else(|| estimar(m, max_b));
            }
            nuevas.push(f);
            previo = Some((m, dia));
        }
        // Llegaron mensajes más viejos: se sigue viendo lo mismo que antes.
        if ancla.is_some() && !antes_del_ancla {
            self.ajuste += agregado_arriba;
        }
        self.filas = nuevas;
    }

    fn alto(&self, i: usize, m: &Mensaje, max_b: f32) -> f32 {
        self.filas[i].alto.unwrap_or_else(|| estimar(m, max_b))
    }
}

/// Alto aproximado de un mensaje sin medirlo (se corrige en cuanto se mide de verdad).
fn estimar(m: &Mensaje, max_b: f32) -> f32 {
    let lineas = m.texto.split('\n').map(|l| 1.0 + (l.chars().count() as f32 * 7.6 / (max_b - 17.0).max(80.0)).floor()).sum::<f32>();
    let media = match m.media.as_ref().map(|x| x.tipo) {
        Some(TipoMedia::Imagen | TipoMedia::Video) => 240.0,
        Some(TipoMedia::Sticker) => 150.0,
        Some(_) => 50.0,
        None => 0.0,
    };
    14.0 + lineas * 20.0 + media + if m.cita.is_some() { 60.0 } else { 0.0 } + if m.reacciones.is_empty() { 0.0 } else { 20.0 }
}

/// Lo que necesita cada mensaje al dibujarse.
struct Pinta<'a> {
    d: &'a DatosChat,
    /// Texto buscado en el panel "Buscar mensajes" (en minúsculas) para resaltarlo.
    busqueda: String,
    /// Modo "Seleccionar mensajes": ids marcados.
    sel: Option<Vec<String>>,
    /// Mensaje al que hay que desplazarse.
    ir: Option<String>,
    ir_hecho: bool,
    /// Mensaje resaltado brevemente: (id, instante).
    resaltado: Option<(String, f64)>,
    /// Mensaje con el menú ⌄ abierto (mantiene visibles sus botones).
    menu_de: Option<String>,
    ahora: f64,
    lado: f32,
    max_b: f32,
    acciones: Vec<Accion>,
}

/// Dibuja la lista. Devuelve si se está viendo el final.
fn lista_mensajes(app: &mut App, ui: &mut Ui, r: Rect, d: &DatosChat, sel: Option<&Vec<String>>) -> bool {
    let ctx = ui.ctx().clone();
    let ahora = ctx.input(|i| i.time);
    let mut v = Pinta {
        d,
        busqueda: app.buscar_en_chat.as_deref().map(|q| q.trim().to_string()).unwrap_or_default(),
        sel: sel.cloned(),
        ir: leer::<Option<String>>(&ctx, id_ir()).flatten(),
        ir_hecho: false,
        resaltado: leer::<Option<(String, f64)>>(&ctx, id_resaltado()).flatten(),
        menu_de: leer::<Option<MenuMsg>>(&ctx, id_menu_msg()).flatten().map(|mm| mm.id),
        ahora,
        lado: 24.0,
        max_b: 240.0,
        acciones: Vec::new(),
    };
    // Medidas (el ancho útil descuenta la barra de desplazamiento flotante, que no ocupa sitio).
    let ancho = r.width();
    v.lado = (ancho * 0.06).clamp(24.0, 90.0);
    let util = (ancho - 2.0 * v.lado).max(120.0);
    v.max_b = (util * 0.65).max(240.0).min(util);
    let mut alturas = std::mem::take(&mut app.alturas);
    let recien_abierto = alturas.chat != d.id;
    alturas.actualizar(d, v.max_b, app.tema_version);

    // Bajar al último mensaje (al abrir el chat, al enviar o con el botón ⌄).
    let bajar = std::mem::take(&mut app.ir_al_final);
    let id_hasta = Id::new(("bajar_hasta", &d.id));
    let divisor = app.divisor.clone().filter(|x| x.0 == d.id);
    // Con mensajes sin leer, el chat se abre en la línea "N mensajes no leídos".
    let i_divisor = divisor.as_ref().and_then(|x| d.mensajes.iter().position(|m| m.id == x.1));

    let mut hijo = ui.new_child(UiBuilder::new().id_salt(("lista_mensajes", &d.id)).max_rect(r));
    let mut area = egui::ScrollArea::vertical().id_salt(("mensajes", &d.id)).stick_to_bottom(true).auto_shrink([false, false]);
    if bajar && recien_abierto {
        // Primer cuadro del chat: directo a su sitio, sin pasar por el principio de la conversación.
        let alto_de = |hasta: usize| -> f32 {
            d.mensajes.iter().take(hasta).enumerate().map(|(i, m)| alturas.filas[i].antes() + alturas.alto(i, m, v.max_b)).sum()
        };
        let total = alto_de(d.mensajes.len()) + 160.0 - r.height();
        let destino = i_divisor.map(|i| alto_de(i) + 100.0).unwrap_or(f32::INFINITY).min(total).max(0.0);
        area = area.vertical_scroll_offset(destino);
    } else if alturas.ajuste.abs() > 0.5 {
        area = area.vertical_scroll_offset((alturas.desplazado + alturas.ajuste).max(0.0));
    }
    alturas.ajuste = 0.0;

    // Pastilla de día "pegada" arriba (la del día que se está viendo).
    let mut dia_fijo: Option<i64> = None;
    let mut primera_pastilla_visible = f32::INFINITY;

    let salida = area.show(&mut hijo, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let ancho = ui.available_width();
        let vista = ui.clip_rect();
        let arriba = vista.top();
        let y_inicial = ui.cursor().min.y;
        ui.add_space(8.0);

        // Botón para pedir al teléfono mensajes más antiguos.
        if !d.mensajes.is_empty() {
            let (fila, _) = ui.allocate_exact_size(vec2(ancho, 34.0), Sense::hover());
            let t = "Haz clic aquí para obtener mensajes anteriores de tu teléfono.";
            let g = ui.painter().layout_no_wrap(t.to_string(), fuente(13.0), GRIS());
            let rb = Rect::from_center_size(fila.center(), vec2(g.size().x + 28.0, 28.0));
            let resp = ui
                .interact(rb, ui.id().with(("anteriores", &d.id)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().rect_filled(rb, 14.0, if resp.hovered() { HOVER() } else { FONDO_RIEL() });
            ui.painter().galley(pos2(rb.center().x - g.size().x / 2.0, rb.center().y - g.size().y / 2.0), g, GRIS());
            if resp.clicked() {
                app.estado.lock().unwrap().chat_mut(&d.id).ampliar_limite(1000);
                app.enviar(Comando::Historial { chat: d.id.clone(), anteriores: true });
                avisar(app, "Pidiendo mensajes anteriores a tu teléfono…");
            }
            ui.add_space(6.0);
        }

        // Grupos: tarjeta de inicio (foto, miembros, creador, descripción y botones).
        if d.grupo {
            tarjeta_inicio_grupo(app, ui, ancho, d);
        }

        // Aviso de cifrado (enlace a "más información").
        let texto_cifrado = if d.grupo {
            "Los mensajes y las llamadas están cifrados de extremo a extremo. Solo las personas en este chat pueden leerlos, escucharlos o compartirlos. Haz clic para obtener más información."
        } else {
            "Tus mensajes personales están cifrados de extremo a extremo"
        };
        let cifrado = aviso_sistema(ui, ancho, texto_cifrado, super::AVISO_CIFRADO(), true, "aviso_cifrado");
        if cifrado.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            let _ = open::that_detached(URL_CIFRADO);
        }
        // Aviso de mensajes temporales.
        if d.temporal > 0 {
            let duracion = info_chat::texto_temporal(d.temporal);
            let t = if duracion == "Activados" {
                "Los mensajes temporales están activados. Los mensajes nuevos desaparecerán de este chat después de transcurrido el tiempo seleccionado.".to_string()
            } else {
                format!(
                    "Los mensajes temporales están activados. Los mensajes nuevos desaparecerán de este chat {duracion} después de que se envíen, excepto los que se conserven."
                )
            };
            ui.add_space(4.0);
            let _ = aviso_sistema(ui, ancho, &t, GRIS(), false, "aviso_temporal");
        }
        alturas.cabecera = ui.cursor().min.y - y_inicial;

        // Solo se dibuja lo visible (con un margen); el resto es espacio vacío del alto ya medido.
        const MARGEN: f32 = 250.0;
        let mut y = ui.cursor().min.y;
        let mut salto = 0.0;
        let mut y_divisor = None;
        for (i, m) in d.mensajes.iter().enumerate() {
            let f = alturas.filas[i];
            let con_divisor = i_divisor == Some(i);
            let antes = f.antes() + if con_divisor { ALTO_DIVISOR } else { 0.0 };
            let alto = alturas.alto(i, m, v.max_b);
            if con_divisor {
                y_divisor = Some(y);
            }
            if f.nuevo_dia && y + 12.0 < arriba + 8.0 {
                dia_fijo = Some(m.ts);
            }
            let buscado = !v.ir_hecho && v.ir.as_deref() == Some(m.id.as_str());
            if y + antes + alto < vista.top() - MARGEN || y > vista.bottom() + MARGEN {
                if buscado {
                    ui.scroll_to_rect(Rect::from_min_size(pos2(vista.left(), y + antes), vec2(ancho, alto)), Some(Align::Center));
                    v.ir_hecho = true;
                }
                salto += antes + alto;
                y += antes + alto;
                continue;
            }
            if salto > 0.0 {
                ui.add_space(salto);
                salto = 0.0;
            }
            if f.nuevo_dia {
                ui.add_space(12.0);
                let (fila, _) = ui.allocate_exact_size(vec2(ancho, 26.0), Sense::hover());
                if fila.top() >= arriba + 8.0 {
                    primera_pastilla_visible = primera_pastilla_visible.min(fila.top());
                    if ui.is_rect_visible(fila) {
                        pastilla(ui, fila.center(), &etiqueta_dia(m.ts));
                    }
                }
                ui.add_space(4.0);
            }
            if con_divisor {
                let n = divisor.as_ref().map(|x| x.2).unwrap_or(1);
                let (fila, _) = ui.allocate_exact_size(vec2(ancho, ALTO_DIVISOR), Sense::hover());
                let banda = Rect::from_center_size(fila.center(), vec2(ancho, 30.0));
                ui.painter().rect_filled(banda, 0.0, Color32::from_black_alpha(70));
                pastilla(ui, fila.center(), &if n == 1 { "1 mensaje no leído".to_string() } else { format!("{n} mensajes no leídos") });
            }
            ui.add_space(if f.primero { 10.0 } else { 2.0 });
            let real = mensaje(app, ui, m, i, f.primero, &mut v);
            if y + antes + alto < vista.top() {
                alturas.ajuste += real - alto;
            }
            alturas.filas[i].alto = Some(real);
            y = ui.cursor().min.y;
        }
        if salto > 0.0 {
            ui.add_space(salto);
        }
        ui.add_space(14.0);

        // Lo que falta por medir se mide por partes, unos milisegundos por cuadro, de abajo arriba.
        let t0 = Instant::now();
        let faltan: Vec<usize> = (0..alturas.filas.len()).rev().filter(|&i| alturas.filas[i].alto.is_none()).collect();
        if !faltan.is_empty() {
            let tope = alturas.filas.iter().enumerate().scan(vista.top().min(y_inicial) + alturas.cabecera, |y, (i, f)| {
                *y += f.antes() + alturas.alto(i, &d.mensajes[i], v.max_b);
                Some(*y)
            });
            let fondos: Vec<f32> = tope.collect();
            for i in faltan {
                let m = &d.mensajes[i];
                let real = alto_de_mensaje(app, ui, m, d, alturas.filas[i].primero, v.max_b).2;
                if fondos[i] < vista.top() {
                    alturas.ajuste += real - estimar(m, v.max_b);
                }
                alturas.filas[i].alto = Some(real);
                if t0.elapsed() > Duration::from_millis(5) {
                    break;
                }
            }
            ui.ctx().request_repaint();
        }

        // Al bajar seguimos "pegados" al final ~1,5 s: las fotos y stickers que terminan de cargar
        // cambian la altura y, si no, el chat queda a medias. Se cancela si el usuario mueve la rueda.
        // (Si se pidió ir a un mensaje concreto, eso tiene prioridad.)
        if bajar {
            ui.ctx().data_mut(|m| m.insert_temp(id_hasta, ahora + 1.5));
        }
        let hasta: f64 = ui.ctx().data(|m| m.get_temp(id_hasta).unwrap_or(0.0));
        let rueda = ui.ctx().input(|i| i.smooth_scroll_delta.y != 0.0 || i.pointer.any_down());
        if rueda || v.ir_hecho {
            ui.ctx().data_mut(|m| m.remove::<f64>(id_hasta));
        }
        let pegado = !v.ir_hecho && (bajar || (!rueda && ahora < hasta));
        if pegado {
            let animado = bajar && !recien_abierto && super::tema::con(|t| t.animaciones);
            let anim = if animado { egui::style::ScrollAnimation::default() } else { egui::style::ScrollAnimation::none() };
            // Si lo no leído no cabe en pantalla, se queda en la línea divisoria; si cabe, al final.
            match y_divisor.filter(|yd| ui.cursor().min.y - yd > r.height() - 60.0) {
                Some(yd) => ui.scroll_to_rect_animation(Rect::from_min_size(pos2(vista.left(), yd - 40.0), vec2(ancho, r.height() - 2.0)), Some(Align::TOP), anim),
                None => ui.scroll_to_cursor_animation(Some(Align::BOTTOM), anim),
            }
            alturas.ajuste = 0.0;
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        } else if v.ir_hecho {
            ui.ctx().request_repaint();
        }
        // ¿Se ve el final del contenido? (decide si mostrar el botón ⌄).
        // Tolerancia: el último mensaje deja ~60 px de margen bajo él.
        let al_final = ui.cursor().min.y <= ui.clip_rect().bottom() + 90.0;
        if al_final {
            // Pegado al final manda `stick_to_bottom`: compensar movería la lista de más.
            alturas.ajuste = 0.0;
        }
        al_final
    });
    alturas.desplazado = salida.state.offset().y;
    app.alturas = alturas;

    // Ir a un mensaje: ya se pidió el desplazamiento; ahora se resalta.
    let Pinta { acciones, ir, ir_hecho, .. } = v;
    if let Some(id) = ir {
        guardar(&ctx, id_ir(), None::<String>);
        if ir_hecho {
            guardar(&ctx, id_resaltado(), Some((id, ahora)));
        } else {
            avisar(app, "Ese mensaje no está guardado en este equipo");
        }
    }

    for a in acciones {
        ejecutar(app, &ctx, d, a);
    }

    // Pastilla fija arriba, salvo que la siguiente ya esté llegando.
    if let Some(ts) = dia_fijo {
        if primera_pastilla_visible > r.top() + 44.0 {
            pastilla(ui, pos2(r.center().x, r.top() + 21.0), &etiqueta_dia(ts));
        }
    }

    salida.inner
}

/// Tarjeta centrada al principio de un grupo (como WhatsApp Web): foto grande, nombre,
/// "N miembros · Creado por X el 30/10/2026", descripción (o "Añadir descripción…" en verde)
/// y los botones "Añadir miembros" e "Invitar al grupo con un enlace".
fn tarjeta_inicio_grupo(app: &mut App, ui: &mut Ui, ancho: f32, d: &DatosChat) {
    let w = (ancho * 0.8).clamp(260.0, 460.0).min((ancho - 16.0).max(200.0));
    let interior = w - 48.0;
    let p = ui.painter().clone();
    let g_nombre = galley_filas(ui, &d.nombre, negrita(19.0), TEXTO(), interior, 2);
    let linea = match &d.inicio_grupo {
        Some(g) => {
            let mut t = if g.miembros == 1 { "1 miembro".to_string() } else { format!("{} miembros", g.miembros) };
            if !g.creador.is_empty() {
                t.push_str(&format!(" · Creado por {}", g.creador));
                if g.creado > 0 {
                    if let Some(f) = super::fecha_local(g.creado) {
                        t.push_str(&format!(" el {}", f.format("%-d/%-m/%Y")));
                    }
                }
            }
            t
        }
        None => "Grupo".to_string(),
    };
    let g_linea = galley_filas(ui, &linea, fuente(13.5), GRIS(), interior, 2);
    let descripcion = d.inicio_grupo.as_ref().map(|g| g.descripcion.trim().to_string()).filter(|t| !t.is_empty());
    let g_desc = match &descripcion {
        Some(t) => galley_filas(ui, t, fuente(13.5), TEXTO(), interior, 3),
        None => galley_filas(ui, "Añadir descripción…", fuente(14.0), VERDE(), interior, 1),
    };
    // Botones: lado a lado si caben, si no uno debajo del otro.
    let t1 = "Añadir miembros";
    let t2 = "Invitar al grupo con un enlace";
    let ancho_boton = |t: &str| p.layout_no_wrap(t.to_string(), negrita(13.5), VERDE()).size().x + 54.0;
    let (w1, w2) = (ancho_boton(t1), ancho_boton(t2));
    let en_fila = w1 + w2 + 12.0 <= interior;
    let alto_botones = if en_fila { 36.0 } else { 36.0 * 2.0 + 10.0 };
    let foto = 96.0;
    let alto = 24.0 + foto + 14.0 + g_nombre.size().y + 4.0 + g_linea.size().y + 10.0 + g_desc.size().y + 18.0 + alto_botones + 22.0;

    ui.add_space(6.0);
    let (fila, _) = ui.allocate_exact_size(vec2(ancho, alto + 10.0), Sense::hover());
    if !ui.is_rect_visible(fila) {
        return;
    }
    let caja = Rect::from_min_size(pos2(fila.center().x - w / 2.0, fila.top()), vec2(w, alto));
    p.rect_filled(caja.translate(vec2(0.0, 1.0)), 12.0, Color32::from_black_alpha(40));
    p.rect_filled(caja, 12.0, FONDO_RIEL());
    let cx = caja.center().x;
    let mut y = caja.top() + 24.0;
    app.dibujar_avatar(ui, pos2(cx, y + foto / 2.0), foto / 2.0, &d.id);
    y += foto + 14.0;
    let alto_n = g_nombre.size().y;
    p.galley(pos2(cx - g_nombre.size().x / 2.0, y), g_nombre, TEXTO());
    y += alto_n + 4.0;
    let alto_l = g_linea.size().y;
    p.galley(pos2(cx - g_linea.size().x / 2.0, y), g_linea, GRIS());
    y += alto_l + 10.0;
    let rd = Rect::from_min_size(pos2(cx - g_desc.size().x / 2.0, y), g_desc.size());
    let color_desc = if descripcion.is_some() { TEXTO() } else { VERDE() };
    let alto_d = g_desc.size().y;
    p.galley(rd.min, g_desc, color_desc);
    let resp_desc = ui
        .interact(rd.expand(3.0), ui.id().with(("grupo_desc", &d.id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp_desc.clicked() {
        info_chat::abrir_panel(ui.ctx(), &d.id, PanelDer::InfoGrupo);
    }
    y += alto_d + 18.0;

    let (r1, r2) = if en_fila {
        let x0 = cx - (w1 + w2 + 12.0) / 2.0;
        (Rect::from_min_size(pos2(x0, y), vec2(w1, 36.0)), Rect::from_min_size(pos2(x0 + w1 + 12.0, y), vec2(w2, 36.0)))
    } else {
        (
            Rect::from_min_size(pos2(cx - w1 / 2.0, y), vec2(w1, 36.0)),
            Rect::from_min_size(pos2(cx - w2 / 2.0, y + 46.0), vec2(w2, 36.0)),
        )
    };
    if boton_contorno(ui, r1, ("grupo_anadir", &d.id), iconos::agregar_contacto, t1).clicked() {
        super::grupos::anadir_miembros(&d.id);
    }
    if boton_contorno(ui, r2, ("grupo_invitar", &d.id), iconos::enlace, t2).clicked() {
        super::grupos::enlace(app, &d.id);
    }
    ui.add_space(4.0);
}

/// Botón con borde redondeado, icono y texto verdes.
fn boton_contorno(ui: &mut Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug, icono: Icono, texto: &str) -> Response {
    let resp = ui.interact(r, ui.id().with(id), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, r.height() / 2.0, HOVER());
    }
    p.rect_stroke(r, r.height() / 2.0, Stroke::new(1.0, super::BORDE()), StrokeKind::Inside);
    icono(p, pos2(r.left() + 22.0, r.center().y), 18.0, VERDE());
    p.text(pos2(r.left() + 38.0, r.center().y), Align2::LEFT_CENTER, texto, negrita(13.5), VERDE());
    resp
}

fn ejecutar(app: &mut App, ctx: &egui::Context, d: &DatosChat, a: Accion) {
    match a {
        Accion::Visor(id, m) => app.visor = Some((id, m)),
        Accion::AbrirMenu(mm) => guardar(ctx, id_menu_msg(), Some(mm)),
        Accion::CerrarMenu => cerrar_menu_msg(ctx),
        Accion::Reaccionar { id, emoji } => {
            if let Some(m) = d.buscar(&id) {
                reaccionar(app, &d.id, &d.yo, m, &emoji);
            }
        }
        Accion::AlternarSeleccion(id) => alternar_seleccion(ctx, &d.id, &id),
        Accion::Reenviar(id) => abrir_reenvio(ctx, &d.id, vec![id]),
        Accion::Reintentar(id) => app.enviar(Comando::Reintentar { chat: d.id.clone(), id }),
        Accion::Enlace(Enlace::Web(url)) => {
            if let Err(err) = open::that_detached(&url) {
                avisar(app, &format!("No se pudo abrir el enlace: {err}"));
            }
        }
        Accion::Enlace(Enlace::Persona(jid)) => {
            if !info_chat::mismo_usuario(&jid, &d.yo) {
                app.estado.lock().unwrap().chat_mut(&jid);
                app.abrir_chat(&jid);
            }
        }
    }
}

/// Descarga y abre con el programa del sistema (videos, documentos…).
pub(super) fn abrir_media(app: &mut App, id: String, m: Media) {
    let nuevo = app.estado.lock().unwrap().descargando.insert(id.clone());
    if nuevo {
        app.enviar(Comando::Abrir { id, media: m });
    }
}

/// Pastilla centrada (días y avisos dentro del chat).
fn pastilla(ui: &Ui, centro: Pos2, texto: &str) {
    let p = ui.painter();
    let g = p.layout_no_wrap(texto.to_string(), fuente(12.5), GRIS());
    let r = Rect::from_center_size(centro, vec2(g.size().x + 24.0, 26.0));
    p.rect_filled(r.translate(vec2(0.0, 1.0)), 8.0, Color32::from_black_alpha(40));
    p.rect_filled(r, 8.0, FONDO_RIEL());
    p.galley(r.center() - g.size() / 2.0, g, GRIS());
}

/// Aviso del sistema centrado en varias líneas (cifrado, mensajes temporales).
fn aviso_sistema(ui: &mut Ui, ancho: f32, texto: &str, color: Color32, candado: bool, id: &str) -> Response {
    let max_w = (ancho * 0.72).clamp(160.0, 560.0);
    let extra = if candado { 18.0 } else { 0.0 };
    let g = ui.painter().layout(texto.to_string(), fuente(12.5), color, max_w - 24.0 - extra);
    let alto = g.size().y + 12.0;
    let (fila, _) = ui.allocate_exact_size(vec2(ancho, alto + 8.0), Sense::hover());
    let r = Rect::from_center_size(fila.center(), vec2(g.size().x + 24.0 + extra, alto));
    let resp = ui.interact(r, ui.id().with(id), Sense::click());
    if ui.is_rect_visible(r) {
        let p = ui.painter();
        p.rect_filled(r.translate(vec2(0.0, 1.0)), 8.0, Color32::from_black_alpha(40));
        p.rect_filled(r, 8.0, FONDO_RIEL());
        if candado {
            iconos::candado(p, pos2(r.left() + 18.0, r.top() + 6.0 + 8.0), 11.0, color);
        }
        p.galley(pos2(r.left() + 12.0 + extra, r.top() + 6.0), g, color);
    }
    resp
}

fn cita_de(m: &Mensaje) -> Cita {
    Cita {
        id: m.id.clone(),
        autor_jid: m.autor_jid.clone(),
        de_mi: m.de_mi,
        texto: m.texto.clone(),
        media: m.media.as_ref().map(|x| x.tipo),
    }
}

fn ref_de(m: &Mensaje) -> RefMensaje {
    RefMensaje { id: m.id.clone(), autor_jid: m.autor_jid.clone(), de_mi: m.de_mi }
}

fn ahora_unix() -> i64 {
    chrono::Utc::now().timestamp()
}

/// "Editar" solo en mis mensajes de texto de los últimos 15 minutos.
fn puede_editar(m: &Mensaje, ahora: i64) -> bool {
    m.de_mi
        && !m.eliminado
        && !m.fallido
        && m.media.is_none()
        && !m.id.is_empty()
        && !m.texto.trim().is_empty()
        && m.ts > 0
        && ahora - m.ts < LIMITE_EDITAR
}

/// "Eliminar para todos": mis mensajes recientes.
fn puede_para_todos(m: &Mensaje, ahora: i64) -> bool {
    m.de_mi && !m.eliminado && !m.id.is_empty() && (m.ts <= 0 || ahora - m.ts < LIMITE_PARA_TODOS)
}

/// Quita el selector de variación (U+FE0F) para pintar emojis (egui no hace "shaping").
pub(super) fn sin_vs(e: &str) -> String {
    e.replace('\u{fe0f}', "")
}

/// Mi reacción a un mensaje, si la hay.
pub(super) fn mi_reaccion(m: &Mensaje, yo: &str) -> Option<String> {
    m.reacciones
        .iter()
        .find(|(_, q)| q.is_empty() || info_chat::mismo_usuario(q, yo))
        .map(|(e, _)| e.clone())
}

/// Reacciona con `emoji` (si ya era mi reacción, la quita).
pub(super) fn reaccionar(app: &App, chat: &str, yo: &str, m: &Mensaje, emoji: &str) {
    let actual = mi_reaccion(m, yo);
    let emoji = if actual.as_deref().map(sin_vs) == Some(sin_vs(emoji)) { String::new() } else { emoji.to_string() };
    app.enviar(Comando::Reaccionar {
        chat: chat.to_string(),
        id: m.id.clone(),
        autor_jid: m.autor_jid.clone(),
        de_mi: m.de_mi,
        emoji,
    });
}

/// Un mensaje: reserva su fila, dibuja la burbuja (o el sticker), las reacciones y los
/// botones que aparecen al pasar el ratón (⌄ y 😊); en modo selección, la casilla.
/// Devuelve el alto que ocupó.
fn mensaje(app: &mut App, ui: &mut Ui, m: &Mensaje, i: usize, primero: bool, v: &mut Pinta) -> f32 {
    let d = v.d;
    let ancho = ui.available_width();
    let seleccionando = v.sel.is_some();
    let marcado = v.sel.as_ref().is_some_and(|s| s.iter().any(|x| *x == m.id));
    let lado_izq = if seleccionando { v.lado.max(64.0) } else { v.lado };
    let (plan, tam, alto_fila) = alto_de_mensaje(app, ui, m, d, primero, v.max_b);
    let sin_burbuja = !matches!(plan, Dibujo::Burbuja(_));
    let (fila, _) = ui.allocate_exact_size(vec2(ancho, alto_fila), Sense::hover());

    // ¿Hay que desplazarse hasta este mensaje? (antes de saltar los que no se ven).
    if !v.ir_hecho && v.ir.as_deref() == Some(m.id.as_str()) {
        ui.scroll_to_rect(fila, Some(Align::Center));
        v.ir_hecho = true;
    }
    if !ui.is_rect_visible(fila) {
        return alto_fila;
    }

    let x = if m.de_mi { fila.right() - v.lado - tam.x } else { fila.left() + lado_izq };
    let b = Rect::from_min_size(pos2(x, fila.top()), tam);
    let p = ui.painter().clone();

    // Resaltado breve al llegar desde "Buscar mensajes" o "Mensajes destacados".
    if let Some((rid, t0)) = &v.resaltado {
        if *rid == m.id {
            let k = ((v.ahora - t0) / 2.0) as f32;
            if (0.0..1.0).contains(&k) {
                p.rect_filled(fila.expand2(vec2(0.0, 3.0)), 0.0, Color32::from_white_alpha((36.0 * (1.0 - k)) as u8));
                ui.ctx().request_repaint();
            }
        }
    }
    if marcado {
        p.rect_filled(fila.expand2(vec2(0.0, 2.0)), 0.0, Color32::from_rgba_unmultiplied(0x00, 0xd3, 0x65, 22));
    }

    let resp = ui.interact(b, ui.id().with(("burbuja", i)), Sense::click());
    let mut resp_media: Option<Response> = None;
    match &plan {
        Dibujo::Burbuja(pl) => resp_media = pintar_burbuja(app, ui, m, pl, b, d, primero, &resp, &v.busqueda, &mut v.acciones),
        Dibujo::Emojis(g) => pintar_emojis(ui, m, b, g),
        Dibujo::Sticker => pintar_sticker(app, ui, m, b, d),
    }
    if m.fallido && m.de_mi && !m.eliminado {
        // "No se envió": pulsar para volver a intentarlo.
        let g = p.layout_no_wrap("No se envió · Reintentar".into(), fuente(12.0), ROJO());
        let rf = Rect::from_min_size(pos2(b.right() - g.size().x - 4.0, fila.bottom() - g.size().y - 1.0), g.size());
        let resp = ui.interact(rf.expand(3.0), ui.id().with(("reintentar", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        p.galley(rf.min, g, ROJO());
        if resp.clicked() {
            v.acciones.push(Accion::Reintentar(m.id.clone()));
        }
    }
    if !m.reacciones.is_empty() {
        pintar_reacciones(ui, m, b, i, v);
    }

    // Modo selección: casilla a la izquierda y la fila entera alterna la marca.
    if seleccionando {
        let rf = ui
            .interact(fila.expand2(vec2(0.0, 2.0)), ui.id().with(("fila_seleccion", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        casilla(&p, pos2(fila.left() + 28.0, fila.top() + 16.0), marcado);
        if rf.clicked() && !m.id.is_empty() {
            v.acciones.push(Accion::AlternarSeleccion(m.id.clone()));
        }
        return alto_fila;
    }
    if m.id.is_empty() {
        return alto_fila;
    }

    // Doble clic en la burbuja: responder a ese mensaje (como en WhatsApp Web).
    if resp.double_clicked() && !m.eliminado {
        let ctx = ui.ctx().clone();
        aplicar_op_msg(app, &ctx, d, m, OpMsg::Responder);
    }

    // Clic derecho: el mismo menú, en el puntero.
    if resp.secondary_clicked() || resp_media.as_ref().is_some_and(|r| r.secondary_clicked()) {
        let pos = ui.ctx().input(|i| i.pointer.interact_pos()).unwrap_or(b.center());
        v.acciones.push(Accion::AbrirMenu(MenuMsg {
            chat: d.id.clone(),
            id: m.id.clone(),
            ancla: pos,
            origen: Rect::from_center_size(pos, Vec2::splat(2.0)),
            solo_reacciones: false,
            derecha: m.de_mi,
        }));
    }

    // Botones al pasar el ratón: ⌄ en la esquina y 😊 fuera de la burbuja.
    let menu_abierto = v.menu_de.as_deref() == Some(m.id.as_str());
    let zona = Rect::from_min_max(pos2(b.left() - 56.0, b.top()), pos2(b.right() + 56.0, b.bottom()));
    if !(menu_abierto || ui.rect_contains_pointer(zona)) {
        return alto_fila;
    }
    app.apuntado = Some(m.id.clone());
    let sobre_media = sin_burbuja
        || matches!(&plan, Dibujo::Burbuja(pl) if pl.nombre.is_none()
                && pl.cita.is_none()
                && pl.media.is_some()
                && matches!(m.media.as_ref().map(|x| x.tipo), Some(TipoMedia::Imagen | TipoMedia::Video)));
    // En stickers con sonido el altavoz ocupa la esquina: el ⌄ va debajo.
    let baja = if sin_burbuja && m.media.as_ref().is_some_and(|x| x.sonido.is_some()) { 34.0 } else { 0.0 };
    let c = pos2(b.right() - 17.0, b.top() + 13.0 + baja);
    let rc = Rect::from_center_size(c, vec2(26.0, 22.0));
    if sobre_media {
        p.circle_filled(c, 11.0, Color32::from_black_alpha(120));
    } else {
        let fondo = if m.de_mi { d.burbuja_mia } else { BURBUJA_OTRO() };
        p.rect_filled(rc.expand2(vec2(4.0, 0.0)), 10.0, fondo);
    }
    iconos::chevron_abajo(&p, c, 18.0, if sobre_media { Color32::WHITE } else { GRIS_ICONO() });
    let rch = ui
        .interact(rc, ui.id().with(("chevron", i)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Menú");
    if rch.clicked() {
        if menu_abierto {
            v.acciones.push(Accion::CerrarMenu);
        } else {
            v.acciones.push(Accion::AbrirMenu(MenuMsg {
                chat: d.id.clone(),
                id: m.id.clone(),
                ancla: pos2(if m.de_mi { rc.right() } else { rc.left() }, rc.bottom() + 2.0),
                origen: rc,
                solo_reacciones: false,
                derecha: m.de_mi,
            }));
        }
    }
    if !m.eliminado {
        // 😊 fuera de la burbuja; en archivos multimedia, debajo, el botón de reenviar.
        let tiene_media = m.media.is_some();
        let base_x = if m.de_mi { b.left() - 26.0 } else { b.right() + 26.0 };
        let ce = pos2(base_x, b.center().y - if tiene_media { 18.0 } else { 0.0 });
        if tiene_media {
            let cf = pos2(base_x, b.center().y + 18.0);
            let rf_r = Rect::from_center_size(cf, Vec2::splat(30.0));
            let rf = ui
                .interact(rf_r, ui.id().with(("boton_reenviar", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Reenviar archivo multimedia");
            p.circle_filled(cf, 15.0, if rf.hovered() { CAMPO() } else { Color32::from_black_alpha(90) });
            info_chat::ico_reenviar(&p, cf, 18.0, GRIS_ICONO());
            if rf.clicked() {
                v.acciones.push(Accion::Reenviar(m.id.clone()));
            }
        }
        let re_r = Rect::from_center_size(ce, Vec2::splat(30.0));
        let re = ui
            .interact(re_r, ui.id().with(("boton_reaccion", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Reaccionar al mensaje");
        p.circle_filled(ce, 15.0, if re.hovered() { CAMPO() } else { Color32::from_black_alpha(90) });
        iconos::emoji(&p, ce, 18.0, GRIS_ICONO());
        if re.clicked() {
            v.acciones.push(Accion::AbrirMenu(MenuMsg {
                chat: d.id.clone(),
                id: m.id.clone(),
                ancla: ce,
                origen: re_r,
                solo_reacciones: true,
                derecha: m.de_mi,
            }));
        }
    }
    alto_fila
}

/// Cómo se dibuja un mensaje, ya medido.
enum Dibujo {
    Burbuja(Box<Plan>),
    /// Solo 1 a 3 emojis: grandes y sin burbuja.
    Emojis(Arc<Galley>),
    Sticker,
}

/// Mide un mensaje sin dibujarlo: (cómo se dibuja, tamaño de la burbuja, alto de la fila).
fn alto_de_mensaje(app: &mut App, ui: &Ui, m: &Mensaje, d: &DatosChat, primero: bool, max_b: f32) -> (Dibujo, Vec2, f32) {
    let sticker = !m.eliminado && m.media.as_ref().is_some_and(|x| x.tipo == TipoMedia::Sticker);
    let con_algo = m.eliminado || m.media.is_some() || m.cita.is_some() || m.enlace.is_some() || m.reenviado > 0 || m.encuesta.is_some() || m.evento.is_some();
    let (dibujo, tam) = if sticker {
        (Dibujo::Sticker, Vec2::splat(160.0))
    } else if let Some(g) = if con_algo { None } else { galley_emojis(ui, m) } {
        let t = tam_emojis(ui, m, &g);
        (Dibujo::Emojis(g), t)
    } else {
        let p = medir(app, ui, m, d, primero, max_b);
        let t = vec2(p.ancho, p.alto);
        (Dibujo::Burbuja(Box::new(p)), t)
    };
    let mut alto = tam.y + if m.reacciones.is_empty() { 0.0 } else { 20.0 };
    if !matches!(dibujo, Dibujo::Burbuja(_)) {
        alto += 4.0;
    }
    if m.fallido && m.de_mi && !m.eliminado {
        alto += 18.0;
    }
    (dibujo, tam, alto)
}

/// ¿Es un carácter de emoji? (rangos principales de Unicode).
fn es_emoji(c: char) -> bool {
    matches!(
        c as u32,
        0x1F000..=0x1FAFF
            | 0x2600..=0x27BF
            | 0x2B05..=0x2B07
            | 0x2B1B
            | 0x2B1C
            | 0x2B50
            | 0x2B55
            | 0x231A
            | 0x231B
            | 0x2328
            | 0x23CF
            | 0x23E9..=0x23F3
            | 0x23F8..=0x23FA
            | 0x2194..=0x2199
            | 0x21A9
            | 0x21AA
            | 0x2934
            | 0x2935
            | 0x25AA
            | 0x25AB
            | 0x25B6
            | 0x25C0
            | 0x25FB..=0x25FE
            | 0x3030
            | 0x303D
            | 0x3297
            | 0x3299
            | 0x00A9
            | 0x00AE
            | 0x203C
            | 0x2049
            | 0x2122
            | 0x2139
            | 0x24C2
    )
}

/// Si el texto son solo emojis (1 a 3, sin otro texto), cuántos son. Cuenta las secuencias
/// unidas con ZWJ, los tonos de piel, las banderas (pares regionales) y las teclas (1️⃣) como uno.
fn solo_emojis(t: &str) -> Option<usize> {
    let v: Vec<char> = t.trim().chars().collect();
    if v.is_empty() {
        return None;
    }
    let mut n = 0usize;
    let mut pegar = false;
    let mut i = 0;
    while i < v.len() {
        let c = v[i];
        let u = c as u32;
        if c.is_whitespace() {
            pegar = false;
            i += 1;
            continue;
        }
        match u {
            // Modificadores: selector de variación, tecla, tonos de piel, etiquetas.
            0xFE0E | 0xFE0F | 0x20E3 | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F => {}
            // ZWJ: el siguiente emoji forma parte del mismo.
            0x200D => {
                pegar = true;
                i += 1;
                continue;
            }
            // Banderas: par de indicadores regionales.
            0x1F1E6..=0x1F1FF => {
                if i + 1 < v.len() && (0x1F1E6..=0x1F1FF).contains(&(v[i + 1] as u32)) {
                    i += 1;
                }
                if !pegar {
                    n += 1;
                }
            }
            _ if c.is_ascii_digit() || c == '#' || c == '*' => {
                let mut k = i + 1;
                if k < v.len() && v[k] == '\u{fe0f}' {
                    k += 1;
                }
                if k < v.len() && v[k] == '\u{20e3}' {
                    n += 1;
                    i = k;
                } else {
                    return None;
                }
            }
            _ if es_emoji(c) => {
                if !pegar {
                    n += 1;
                }
            }
            _ => return None,
        }
        pegar = false;
        i += 1;
        if n > 3 {
            return None;
        }
    }
    (n >= 1).then_some(n)
}

/// Galería de los emojis grandes (tamaño del tema; algo menores si son 2 o 3).
fn galley_emojis(ui: &Ui, m: &Mensaje) -> Option<Arc<Galley>> {
    let n = solo_emojis(&m.texto)?;
    let base = super::tema::con(|t| t.emoji_grande).clamp(20.0, 96.0);
    let tam = if n == 1 { base } else { base * 0.85 };
    let texto: String = m.texto.trim().chars().map(|c| if c.is_whitespace() { ' ' } else { c }).collect();
    Some(ui.painter().layout_no_wrap(texto, fuente(tam), Color32::WHITE))
}

/// Tamaño del bloque de emojis grandes (con la hora debajo).
fn tam_emojis(ui: &Ui, m: &Mensaje, g: &Arc<Galley>) -> Vec2 {
    let hora = ui.painter().layout_no_wrap(texto_hora(m), fuente(11.0), Color32::WHITE);
    let meta_w = ancho_meta(m, &hora) + 13.0;
    vec2(g.size().x.max(meta_w) + 8.0, g.size().y + 24.0)
}

/// Emojis grandes sin burbuja; la hora en una pastilla oscura (como los stickers).
fn pintar_emojis(ui: &Ui, m: &Mensaje, r: Rect, g: &Arc<Galley>) {
    let p = ui.painter();
    let x = if m.de_mi { r.right() - 4.0 - g.size().x } else { r.left() + 4.0 };
    p.galley(pos2(x, r.top() + 2.0), g.clone(), Color32::WHITE);
    let hora = p.layout_no_wrap(texto_hora(m), fuente(11.0), Color32::WHITE);
    let meta_w = ancho_meta(m, &hora);
    let abajo_der = pos2(r.right() - 8.0, r.bottom() - 4.0);
    let pil = Rect::from_min_max(pos2(abajo_der.x - meta_w - 7.0, abajo_der.y - 17.0), pos2(abajo_der.x + 6.0, abajo_der.y + 3.0));
    p.rect_filled(pil, 10.0, Color32::from_black_alpha(120));
    pintar_meta(p, abajo_der, &hora, m, true);
}

/// Stickers: sin burbuja, con la hora en una pastilla oscura.
fn pintar_sticker(app: &mut App, ui: &mut Ui, m: &Mensaje, r: Rect, d: &DatosChat) {
    let Some(md) = m.media.as_ref() else { return };
    let clave = format!("stk:{}", m.id);
    let mut tex = app.tex(&clave);
    if tex.is_none() && d.conectado {
        tex = app.tex_remota(&clave, &m.id, md, 320, true);
    }
    let p = ui.painter().clone();
    match tex {
        Some(t) => {
            let s = tam_tex(&t);
            let esc = (160.0 / s.x).min(160.0 / s.y);
            let ri = Rect::from_center_size(r.center(), s * esc);
            egui::Image::new((t.id(), ri.size())).paint_at(ui, ri);
            // Sticker con sonido: botón de altavoz arriba a la derecha (tachado si no suena).
            if let Some(snd) = md.sonido.as_deref() {
                let c = pos2(ri.right() - 18.0, ri.top() + 18.0);
                let rb = Rect::from_center_size(c, egui::vec2(28.0, 28.0));
                let resp = ui.interact(rb, ui.id().with(("snd", &m.id)), Sense::click());
                let (sonando, _, _) = app.estado_audio(&m.id);
                p.circle_filled(c, 14.0, Color32::from_black_alpha(if resp.hovered() { 170 } else { 130 }));
                altavoz(&p, c, 16.0, Color32::WHITE, !sonando);
                if resp.clicked() {
                    app.pulsar_audio(&m.id, snd);
                }
                if sonando {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        None => {
            p.rect_filled(r, 12.0, super::RELLENO());
            if d.descargando.contains(&m.id) {
                girador(ui, r.center(), 16.0, GRIS());
            } else {
                iconos::sticker(&p, r.center(), 36.0, GRIS_ICONO());
            }
        }
    }
    let hora = p.layout_no_wrap(texto_hora(m), fuente(11.0), Color32::WHITE);
    let meta_w = ancho_meta(m, &hora);
    let abajo_der = pos2(r.right() - 8.0, r.bottom() - 6.0);
    let pil = Rect::from_min_max(pos2(abajo_der.x - meta_w - 7.0, abajo_der.y - 17.0), pos2(abajo_der.x + 6.0, abajo_der.y + 3.0));
    p.rect_filled(pil, 10.0, Color32::from_black_alpha(120));
    pintar_meta(&p, abajo_der, &hora, m, true);
}

/// Pastilla de reacciones bajo la burbuja (emojis distintos + total). Clic: quita la mía
/// (o abre la barra de reacciones si no he reaccionado).
fn pintar_reacciones(ui: &mut Ui, m: &Mensaje, b: Rect, i: usize, v: &mut Pinta) {
    let d = v.d;
    let mut grupos: Vec<(String, usize)> = Vec::new();
    for (e, _) in &m.reacciones {
        let e = sin_vs(e);
        match grupos.iter_mut().find(|g| g.0 == e) {
            Some(g) => g.1 += 1,
            None => grupos.push((e, 1)),
        }
    }
    grupos.sort_by(|a, b| b.1.cmp(&a.1));
    let total = m.reacciones.len();
    let caras: String = grupos.iter().take(3).map(|g| g.0.as_str()).collect::<Vec<_>>().join("");
    let texto = if total > 1 { format!("{caras} {total}") } else { caras };
    let g = ui.painter().layout_no_wrap(texto, fuente(13.5), TEXTO());
    let (w, h) = (g.size().x + 16.0, 24.0);
    let x = if m.de_mi { b.right() - 10.0 - w } else { b.left() + 10.0 };
    let r = Rect::from_min_size(pos2(x, b.bottom() - 4.0), vec2(w, h));
    let p = ui.painter();
    p.rect_filled(r.expand(2.0), h / 2.0 + 2.0, d.fondo);
    p.rect_filled(r, h / 2.0, BURBUJA_OTRO());
    p.galley(r.center() - g.size() / 2.0, g, TEXTO());

    // Quién reaccionó (al pasar el ratón).
    let quien: Vec<String> = m
        .reacciones
        .iter()
        .map(|(e, q)| {
            let nombre = if q.is_empty() || info_chat::mismo_usuario(q, &d.yo) {
                "Tú".to_string()
            } else {
                d.nombres.get(q).cloned().unwrap_or_else(|| q.split('@').next().unwrap_or("").to_string())
            };
            format!("{}  {}", sin_vs(e), nombre)
        })
        .collect();
    let resp = ui
        .interact(r, ui.id().with(("reacciones", i)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(quien.join("\n"));
    if resp.clicked() && !m.id.is_empty() {
        match mi_reaccion(m, &d.yo) {
            Some(mia) => v.acciones.push(Accion::Reaccionar { id: m.id.clone(), emoji: mia }),
            None => v.acciones.push(Accion::AbrirMenu(MenuMsg {
                chat: d.id.clone(),
                id: m.id.clone(),
                ancla: r.center_top(),
                origen: r,
                solo_reacciones: true,
                derecha: m.de_mi,
            })),
        }
    }
}

// ---------------------------------------------------------------------------
// Burbujas: medida y pintado
// ---------------------------------------------------------------------------

/// Cita ya preparada para pintar.
struct CitaLista {
    autor: Arc<Galley>,
    texto: Arc<Galley>,
    color: Color32,
    mini: Option<TextureHandle>,
    alto: f32,
    /// Ancho natural (sin estirar).
    natural: f32,
}

/// Texto del mensaje ya compuesto, con las zonas que se pueden pulsar.
struct TextoListo {
    g: Arc<Galley>,
    y: f32,
    /// Caracteres del texto compuesto → qué abren.
    enlaces: Vec<(Range<usize>, Enlace)>,
}

/// Posiciones de cada parte de la burbuja (relativas a su esquina superior izquierda).
struct Plan {
    ancho: f32,
    alto: f32,
    hora: Arc<Galley>,
    /// Esquina inferior derecha de hora + vistos.
    meta: Vec2,
    meta_ancho: f32,
    /// Hora en blanco sobre una pastilla oscura (fotos/videos sin texto).
    meta_sobre_foto: bool,
    nombre: Option<(Arc<Galley>, f32)>,
    /// Etiqueta "Reenviado" / "Reenviado muchas veces".
    reenviado: Option<(Arc<Galley>, f32)>,
    cita: Option<(CitaLista, f32)>,
    /// Vista previa del enlace (arriba del texto).
    enlace: Option<(TarjetaEnlace, f32)>,
    media: Option<(Vec2, f32)>,
    texto: Option<TextoListo>,
    /// Encuesta: (arriba, ancho, alto, y de la hora), relativo a la burbuja.
    encuesta: Option<(f32, f32, f32, f32)>,
    /// Evento: (arriba, ancho, alto, y de la hora), relativo a la burbuja.
    evento: Option<(f32, f32, f32, f32)>,
}

/// "Editado 3:25 p. m." o solo la hora.
fn texto_hora(m: &Mensaje) -> String {
    if m.editado && !m.eliminado {
        format!("Editado  {}", hora_corta(m.ts))
    } else {
        hora_corta(m.ts)
    }
}

/// Ancho de la zona de hora: estrella (destacado) + hora + vistos.
fn ancho_meta(m: &Mensaje, hora: &Galley) -> f32 {
    let mut w = hora.size().x;
    if m.de_mi && !m.eliminado {
        w += 20.0;
    }
    if m.destacado && !m.eliminado {
        w += 15.0;
    }
    w
}

fn medir(app: &mut App, ui: &Ui, m: &Mensaje, d: &DatosChat, primero: bool, max_b: f32) -> Plan {
    let hora = ui.painter().layout_no_wrap(texto_hora(m), fuente(11.0), HORA_BURBUJA());
    let meta_ancho = ancho_meta(m, &hora);
    let media = if m.eliminado { None } else { m.media.as_ref() };
    let visual = matches!(media.map(|x| x.tipo), Some(TipoMedia::Imagen | TipoMedia::Video));
    let tam_media = media.map(|md| tamano_bloque(app, md, &m.id, max_b - 6.0));
    // Ancho máximo del texto: el de la foto (pie de foto) o el de la burbuja.
    let mx = match (visual, tam_media) {
        (true, Some(t)) => (t.x - 12.0).max(60.0),
        _ => max_b - 17.0,
    };
    let mut ancho: f32 = meta_ancho + 17.0;
    let mut y = 0.0;

    // Nombre del autor (grupos, primer mensaje de la racha).
    let mut nombre = None;
    if d.grupo && !m.de_mi && primero {
        // Nombre actual del autor (puede haber cambiado desde que llegó el mensaje).
        let n = match d.nombres.get(&m.autor_jid) {
            Some(x) if !x.is_empty() => x.clone(),
            _ if m.autor.starts_with('+') && m.autor[1..].chars().all(|c| c.is_ascii_digit()) => {
                crate::estado::formatear_numero(&m.autor[1..])
            }
            _ => m.autor.clone(),
        };
        if !n.is_empty() {
            let g = una_linea(ui, &n, negrita(13.0), color_nombre(&m.autor_jid), mx);
            ancho = ancho.max(g.size().x + 17.0);
            y = 6.0 + g.size().y;
            nombre = Some((g, 6.0));
        }
    }

    // "↪ Reenviado" arriba del contenido.
    let mut reenviado = None;
    if m.reenviado > 0 && !m.eliminado {
        let t = if m.reenviado >= 2 { "Reenviado muchas veces" } else { "Reenviado" };
        let mut job = LayoutJob::default();
        job.append(t, 0.0, TextFormat { font_id: fuente(12.5), color: GRIS(), italics: true, ..Default::default() });
        let g = ui.painter().layout_job(job);
        let top = y + if nombre.is_some() { 1.0 } else { 6.0 };
        ancho = ancho.max(g.size().x + 17.0 + 19.0);
        y = top + g.size().y;
        reenviado = Some((g, top));
    }
    let cabecera = nombre.is_some() || reenviado.is_some();

    // Mensaje citado.
    let mut cita = None;
    if let Some(c) = m.cita.as_ref().filter(|_| !m.eliminado) {
        let top = y + if cabecera { 3.0 } else { 4.0 };
        let cl = preparar_cita(app, ui, d, c, &d.autor_cita(c), mx + 9.0);
        ancho = ancho.max(cl.natural + 8.0);
        y = top + cl.alto;
        cita = Some((cl, top));
    }

    // Vista previa del enlace (tarjeta arriba del texto).
    let mut enlace = None;
    if !m.eliminado && media.is_none() {
        let ancho_tarjeta = (max_b - 6.0).min(380.0);
        if let Some(te) = preparar_enlace(app, ui, m, ancho_tarjeta) {
            let top = y + if cita.is_some() { 4.0 } else { 3.0 };
            ancho = ancho.max(te.ancho + 6.0);
            y = top + te.alto;
            enlace = Some((te, top));
        }
    }

    // Bloque multimedia.
    let mut bloque = None;
    if let Some(t) = tam_media {
        let top = y + 3.0;
        ancho = ancho.max(t.x + 6.0);
        y = top + t.y;
        bloque = Some((t, top));
    }

    // Encuesta (pregunta, opciones, barras y "Ver votos").
    let mut encuesta = None;
    if let Some(enc) = m.encuesta.as_ref().filter(|_| !m.eliminado) {
        let w = super::encuesta::ancho(max_b - 6.0);
        let (alto_e, y_hora) = super::encuesta::medir(ui, enc, w);
        let top = y + if cita.is_some() || cabecera { 3.0 } else { 2.0 };
        ancho = ancho.max(w + 6.0);
        y = top + alto_e;
        encuesta = Some((top, w, alto_e, y_hora));
    }

    // Evento (nombre, fecha, lugar, asistentes y botones).
    let mut evento = None;
    if let Some(ev) = m.evento.as_ref().filter(|_| !m.eliminado) {
        let w = super::evento::ancho(max_b - 6.0);
        let (alto_e, y_hora) = super::evento::medir(ui, ev, w);
        let top = y + if cita.is_some() || cabecera { 3.0 } else { 2.0 };
        ancho = ancho.max(w + 6.0);
        y = top + alto_e;
        evento = Some((top, w, alto_e, y_hora));
    }

    // Texto (o pie de foto) y posición de la hora.
    let hay_texto = m.eliminado || (encuesta.is_none() && evento.is_none() && (!m.texto.trim().is_empty() || media.is_none()));
    let mut texto = None;
    let alto;
    let meta_y;
    let mut sobre = false;
    if hay_texto {
        let (t, color, cursiva) = if m.eliminado {
            let t = if m.de_mi { "🚫 Eliminaste este mensaje" } else { "🚫 Se eliminó este mensaje" };
            (t, GRIS(), true)
        } else if m.texto.trim().is_empty() {
            ("Este mensaje no está disponible", GRIS(), false)
        } else {
            (m.texto.as_str(), TEXTO(), false)
        };
        let (g, enlaces) = galley_texto(ui, d, t, mx, color, cursiva);
        let top = y + if bloque.is_some() || enlace.is_some() {
            6.0
        } else if cita.is_some() {
            5.0
        } else if cabecera {
            1.0
        } else {
            6.0
        };
        ancho = ancho.max(g.size().x + 17.0);
        // Si la última línea deja hueco, la hora va en la misma línea (como WhatsApp).
        let ultima = g.rows.last().map(|f| f.rect().right()).unwrap_or(0.0);
        if ultima + 10.0 + meta_ancho <= mx {
            ancho = ancho.max(9.0 + ultima + 10.0 + meta_ancho + 8.0);
            alto = top + g.size().y + 7.0;
            meta_y = alto - 5.0;
        } else {
            alto = top + g.size().y + 20.0;
            meta_y = alto - 5.0;
        }
        texto = Some(TextoListo { g, y: top, enlaces });
    } else if let Some((top, _, alto_e, y_hora)) = encuesta.or(evento) {
        alto = top + alto_e + 3.0;
        meta_y = top + y_hora;
    } else if visual {
        alto = y + 3.0;
        meta_y = alto - 9.0;
        sobre = true;
    } else {
        // Audio y documentos: la hora va dentro del bloque, abajo a la derecha.
        alto = y + 4.0;
        meta_y = alto - 6.0;
    }

    let ancho = match (visual, tam_media) {
        (true, Some(t)) => t.x + 6.0,
        _ => ancho.min(max_b),
    };
    let meta = vec2(ancho - if sobre { 11.0 } else { 8.0 }, meta_y);
    Plan { ancho, alto, hora, meta, meta_ancho, meta_sobre_foto: sobre, nombre, reenviado, cita, enlace, media: bloque, texto, encuesta, evento }
}

/// Pinta la burbuja ya medida. Devuelve la respuesta del bloque multimedia, si lo hay.
#[allow(clippy::too_many_arguments)]
fn pintar_burbuja(
    app: &mut App,
    ui: &mut Ui,
    m: &Mensaje,
    plan: &Plan,
    b: Rect,
    d: &DatosChat,
    primero: bool,
    resp: &Response,
    busqueda: &str,
    acciones: &mut Vec<Accion>,
) -> Option<Response> {
    let p = ui.painter().clone();
    let fondo = if m.de_mi { d.burbuja_mia } else { BURBUJA_OTRO() };
    let mut radio = CornerRadius::same(super::tema::con(|t| t.radio_burbuja).clamp(0.0, 30.0) as u8);
    if primero {
        if m.de_mi {
            radio.ne = 0;
        } else {
            radio.nw = 0;
        }
    }
    // Sombra suave + burbuja.
    p.rect_filled(b.translate(vec2(0.0, 1.0)), radio, Color32::from_black_alpha(45));
    p.rect_filled(b, radio, fondo);
    // Colita en el primer mensaje de la racha.
    if primero {
        let pts = if m.de_mi {
            vec![b.right_top() - vec2(1.0, 0.0), b.right_top() + vec2(8.0, 0.0), b.right_top() + vec2(0.0, 10.0)]
        } else {
            vec![b.left_top() + vec2(1.0, 0.0), b.left_top() - vec2(8.0, 0.0), b.left_top() + vec2(0.0, 10.0)]
        };
        p.add(Shape::convex_polygon(pts, fondo, Stroke::NONE));
    }

    if let Some((g, y)) = &plan.nombre {
        p.galley(b.min + vec2(9.0, *y), g.clone(), TEXTO());
    }
    if let Some((g, y)) = &plan.reenviado {
        let alto = g.size().y;
        info_chat::ico_reenviar(&p, b.min + vec2(9.0 + 8.0, *y + alto / 2.0), 15.0, GRIS());
        p.galley(b.min + vec2(9.0 + 19.0, *y), g.clone(), GRIS());
    }
    if let Some((cl, y)) = &plan.cita {
        let rc = Rect::from_min_size(b.min + vec2(4.0, *y), vec2(b.width() - 8.0, cl.alto));
        pintar_cita(ui, rc, cl, if m.de_mi { d.cita_mia } else { CITA_FONDO() });
        // Clic en la cita: salta al mensaje original y lo resalta.
        if let Some(c) = m.cita.as_ref().filter(|c| !c.id.is_empty()) {
            let rcita = ui.interact(rc, ui.id().with(("cita", &m.id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if rcita.clicked() {
                ir_a_mensaje(ui.ctx(), &c.id);
            }
        }
    }
    if let Some((te, y)) = &plan.enlace {
        let re = Rect::from_min_size(b.min + vec2(3.0, *y), vec2(b.width() - 6.0, te.alto));
        pintar_enlace(ui, m, te, re, if m.de_mi { d.cita_mia } else { CITA_FONDO() });
    }
    let mut resp_media = None;
    if let (Some(md), Some((t, y))) = (m.media.as_ref().filter(|_| !m.eliminado), plan.media) {
        let rm = Rect::from_min_size(b.min + vec2(3.0, y), t);
        resp_media = Some(match md.tipo {
            TipoMedia::Imagen | TipoMedia::Video => pintar_visual(app, ui, m, md, rm, d, acciones),
            TipoMedia::NotaVoz | TipoMedia::Audio => pintar_audio(app, ui, m, md, rm, d),
            TipoMedia::Documento | TipoMedia::Sticker => pintar_documento(ui, m, md, rm, d, acciones),
        });
    }
    if let (Some(enc), Some((top, w, alto_e, _))) = (m.encuesta.as_ref().filter(|_| !m.eliminado), plan.encuesta) {
        let re = Rect::from_min_size(b.min + vec2(3.0, top), vec2(w, alto_e));
        super::encuesta::pintar(app, ui, re, &d.id, &d.yo, m, enc, if m.de_mi { d.burbuja_mia } else { BURBUJA_OTRO() });
    }
    if let (Some(ev), Some((top, w, alto_e, _))) = (m.evento.as_ref().filter(|_| !m.eliminado), plan.evento) {
        let re = Rect::from_min_size(b.min + vec2(3.0, top), vec2(w, alto_e));
        super::evento::pintar(app, ui, re, &d.id, &d.yo, m, ev, if m.de_mi { d.burbuja_mia } else { BURBUJA_OTRO() });
    }
    if let Some(t) = &plan.texto {
        let r = Rect::from_min_size(b.min + vec2(9.0, t.y), t.g.size());
        if !busqueda.is_empty() && !m.eliminado {
            resaltar(&p, r.min, &t.g, busqueda);
        }
        if m.id.is_empty() {
            p.galley(r.min, t.g.clone(), TEXTO());
        } else {
            // Arrastrar selecciona el texto (Ctrl+C lo copia); el clic y el doble clic siguen siendo de la burbuja.
            let rt = ui.interact(r, ui.id().with(("texto", &m.id)), Sense::drag());
            egui::text_selection::LabelSelectionState::label_text_selection(ui, &rt, r.min, t.g.clone(), TEXTO(), Stroke::NONE);
        }
        if let Some(pos) = ui.input(|i| i.pointer.hover_pos()).filter(|_| resp.hovered() && !t.enlaces.is_empty()) {
            if let Some((_, e)) = caracter_en(&t.g, pos - r.min).and_then(|c| t.enlaces.iter().find(|(z, _)| z.contains(&c))) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if resp.clicked() {
                    acciones.push(Accion::Enlace(e.clone()));
                }
            }
        }
    }

    let meta = b.min + plan.meta;
    if plan.meta_sobre_foto {
        let pil = Rect::from_min_max(
            pos2(meta.x - plan.meta_ancho - 7.0, meta.y - 17.0),
            pos2(meta.x + 6.0, meta.y + 3.0),
        );
        p.rect_filled(pil, 10.0, Color32::from_black_alpha(110));
    }
    pintar_meta(&p, meta, &plan.hora, m, plan.meta_sobre_foto);
    resp_media
}

/// Estrella (destacado), hora ("Editado" incluido) y estado de envío;
/// `abajo_der` es la esquina inferior derecha.
fn pintar_meta(p: &Painter, abajo_der: Pos2, hora: &Arc<Galley>, m: &Mensaje, claro: bool) {
    let color = if claro { Color32::WHITE } else { HORA_BURBUJA() };
    let mut x = abajo_der.x;
    if m.de_mi && !m.eliminado {
        let c = pos2(x - 8.0, abajo_der.y - 7.5);
        if m.fallido {
            iconos::info(p, c, 14.0, ROJO());
        } else {
            match m.envio {
                0 => iconos::reloj(p, c, 12.0, color),
                1 => iconos::check(p, c, 15.0, color),
                2 => iconos::doble_check(p, c, 16.0, color),
                _ => iconos::doble_check(p, c, 16.0, AZUL_VISTO()),
            }
        }
        x -= 20.0;
    }
    p.galley_with_override_text_color(pos2(x - hora.size().x, abajo_der.y - hora.size().y), hora.clone(), color);
    x -= hora.size().x;
    if m.destacado && !m.eliminado {
        info_chat::ico_estrella(p, pos2(x - 8.0, abajo_der.y - 7.5), 13.0, color);
    }
}

/// Texto del mensaje con su formato (negrita, enlaces, menciones…) y las zonas que se pueden pulsar.
fn galley_texto(ui: &Ui, d: &DatosChat, texto: &str, ancho: f32, color: Color32, cursiva: bool) -> (Arc<Galley>, Vec<(Range<usize>, Enlace)>) {
    let tramos = if cursiva {
        vec![Tramo { texto: texto.to_string(), estilo: Estilo { cursiva: true, ..Default::default() }, enlace: None }]
    } else {
        formato::analizar(texto, &|n| d.menciones.get(n).cloned())
    };
    let mut job = LayoutJob::default();
    job.wrap.max_width = ancho;
    let mut enlaces = Vec::new();
    let mut n = 0;
    for t in &tramos {
        let e = t.estilo;
        let color = if t.enlace.is_some() { AZUL_VISTO() } else if e.tenue { GRIS() } else { color };
        let font_id = if e.mono {
            egui::FontId::monospace(13.5)
        } else if e.negrita {
            negrita(14.5)
        } else {
            fuente(14.5)
        };
        job.append(
            &t.texto,
            0.0,
            TextFormat {
                font_id,
                color,
                italics: e.cursiva,
                strikethrough: if e.tachado { Stroke::new(1.2, color) } else { Stroke::NONE },
                underline: if matches!(t.enlace, Some(Enlace::Web(_))) { Stroke::new(1.0, color.gamma_multiply(0.6)) } else { Stroke::NONE },
                background: if e.mono { Color32::from_black_alpha(60) } else { Color32::TRANSPARENT },
                ..Default::default()
            },
        );
        let largo = t.texto.chars().count();
        if let Some(e) = &t.enlace {
            enlaces.push((n..n + largo, e.clone()));
        }
        n += largo;
    }
    (ui.painter().layout_job(job), enlaces)
}

/// Carácter que hay justo debajo de `p` (relativo al texto); `None` si cae fuera de las letras.
fn caracter_en(g: &Galley, p: Vec2) -> Option<usize> {
    let mut n = 0;
    for fila in &g.rows {
        if fila.rect().contains(p.to_pos2()) {
            let x = p.x - fila.pos.x;
            return fila.glyphs.iter().position(|l| x >= l.pos.x && x < l.pos.x + l.advance_width).map(|i| n + i);
        }
        n += fila.char_count_including_newline().0;
    }
    None
}

/// Pinta el fondo amarillo de lo buscado (sin distinguir mayúsculas ni tildes).
fn resaltar(p: &Painter, origen: Pos2, g: &Galley, busqueda: &str) {
    let texto = super::sin_tildes(&g.job.text);
    let buscado = super::sin_tildes(busqueda);
    if buscado.is_empty() {
        return;
    }
    let mut desde = 0;
    while let Some(pos) = texto[desde..].find(&buscado) {
        let a = texto[..desde + pos].chars().count();
        let b = a + buscado.chars().count();
        let mut n = 0;
        for fila in &g.rows {
            let (ini, fin) = (a.max(n), b.min(n + fila.glyphs.len()));
            if ini < fin {
                let (x0, ult) = (fila.glyphs[ini - n].pos.x, &fila.glyphs[fin - n - 1]);
                let r = Rect::from_min_max(pos2(x0, 0.0), pos2(ult.pos.x + ult.advance_width, fila.size.y));
                p.rect_filled(r.translate(origen.to_vec2() + fila.pos.to_vec2()).expand2(vec2(1.0, 0.0)), 3.0, super::RESALTADO());
            }
            n += fila.char_count_including_newline().0;
        }
        desde += pos + buscado.len();
    }
}

// ---------------------------------------------------------------------------
// Vista previa de enlaces
// ---------------------------------------------------------------------------

/// Lado de la miniatura cuadrada (enlaces con imagen pequeña).
const LADO_ENLACE: f32 = 84.0;

/// Tarjeta de vista previa de un enlace, ya medida.
struct TarjetaEnlace {
    url: String,
    /// Imagen grande arriba (true) o cuadrada a la izquierda (false).
    grande: bool,
    tex: Option<TextureHandle>,
    video: bool,
    alto_img: f32,
    titulo: Option<Arc<Galley>>,
    desc: Option<Arc<Galley>>,
    dominio: Option<Arc<Galley>>,
    ancho: f32,
    alto: f32,
}

/// "https://vt.tiktok.com/ZS.../" → "vt.tiktok.com".
fn dominio_de(url: &str) -> String {
    let sin = url.trim().split_once("://").map(|x| x.1).unwrap_or(url.trim());
    let host = sin.split(['/', '?', '#']).next().unwrap_or(sin);
    host.rsplit('@').next().unwrap_or(host).to_string()
}

/// Texto envuelto con un máximo de filas (termina en "…").
fn galley_filas(ui: &Ui, t: &str, f: egui::FontId, color: Color32, ancho: f32, filas: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(t.replace('\n', " "), f, color, ancho.max(20.0));
    job.wrap.max_rows = filas;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    ui.painter().layout_job(job)
}

fn preparar_enlace(app: &mut App, ui: &Ui, m: &Mensaje, ancho: f32) -> Option<TarjetaEnlace> {
    let e = m.enlace.as_ref()?;
    if e.url.trim().is_empty() && e.titulo.trim().is_empty() && e.descripcion.trim().is_empty() {
        return None;
    }
    // Miniatura guardada por la red en miniaturas/<id>.jpg (algo más grande que la de las citas).
    let ruta = crate::estado::ruta_miniatura(&m.id);
    // La miniatura grande (cifrada en el CDN) si existe; si no, la pequeña incrustada.
    let hq = e.hq.as_ref().and_then(|h| {
        let clave = format!("enlhq:{}", m.id);
        app.tex(&clave).or_else(|| app.tex_remota(&clave, &format!("{}-enl", m.id), h, 640, true))
    });
    let tex = hq.or_else(|| if e.miniatura && ruta.exists() { app.tex_archivo(ui.ctx(), &format!("enl:{}", m.id), &ruta, 640) } else { None });
    let tam_t = tex.as_ref().map(tam_tex);
    let ancho_orig = if e.ancho > 0 { e.ancho as f32 } else { tam_t.map(|s| s.x).unwrap_or(0.0) };
    let grande = tex.is_some() && ancho_orig >= 200.0;
    let x_txt = if tex.is_some() && !grande { LADO_ENLACE + 10.0 } else { 10.0 };
    let ancho_txt = (ancho - x_txt - 10.0).max(40.0);

    let titulo = (!e.titulo.trim().is_empty()).then(|| galley_filas(ui, e.titulo.trim(), negrita(14.0), TEXTO(), ancho_txt, 2));
    let desc = (!e.descripcion.trim().is_empty()).then(|| galley_filas(ui, e.descripcion.trim(), fuente(13.0), GRIS(), ancho_txt, 2));
    let dom = dominio_de(&e.url);
    let dominio = (!dom.is_empty()).then(|| una_linea(ui, &dom, fuente(12.0), GRIS(), ancho_txt));
    let mut alto_txt = 8.0;
    for g in [&titulo, &desc, &dominio].into_iter().flatten() {
        alto_txt += g.size().y + 2.0;
    }
    alto_txt += 6.0;

    let (alto_img, alto) = if grande {
        let prop = if e.ancho > 0 && e.alto > 0 {
            e.alto as f32 / e.ancho as f32
        } else {
            tam_t.map(|s| s.y / s.x).unwrap_or(0.52)
        };
        let ai = (ancho * prop).clamp(100.0, 260.0);
        (ai, ai + alto_txt)
    } else if tex.is_some() {
        (0.0, alto_txt.max(LADO_ENLACE))
    } else {
        (0.0, alto_txt)
    };
    Some(TarjetaEnlace { url: e.url.trim().to_string(), grande, tex, video: e.video, alto_img, titulo, desc, dominio, ancho, alto })
}

/// Tarjeta del enlace dentro de la burbuja. Clic: abre la URL en el navegador.
fn pintar_enlace(ui: &mut Ui, m: &Mensaje, te: &TarjetaEnlace, r: Rect, fondo: Color32) {
    let mut resp = ui.interact(r, ui.id().with(("enlace", &m.id)), Sense::click());
    if !te.url.is_empty() {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(te.url.as_str());
    }
    let p = ui.painter().clone();
    p.rect_filled(r, 6.0, fondo);
    let mut x_txt = r.left() + 10.0;
    let mut y = r.top();
    if let Some(t) = &te.tex {
        let ri = if te.grande {
            Rect::from_min_size(r.min, vec2(r.width(), te.alto_img))
        } else {
            Rect::from_min_size(r.min, vec2(LADO_ENLACE, r.height()))
        };
        let uv = super::visor::uv_cubrir(tam_tex(t), ri.size());
        let radio = if te.grande { CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 } } else { CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 } };
        egui::Image::new((t.id(), ri.size())).uv(uv).corner_radius(radio).paint_at(ui, ri);
        if te.video {
            let rad = if te.grande { 26.0 } else { 16.0 };
            p.circle_filled(ri.center(), rad, Color32::from_black_alpha(150));
            iconos::play(&p, ri.center() + vec2(rad * 0.08, 0.0), rad, Color32::WHITE);
        }
        if te.grande {
            y = ri.bottom();
        } else {
            x_txt = ri.right() + 10.0;
        }
    }
    y += 8.0;
    if let Some(g) = &te.titulo {
        p.galley(pos2(x_txt, y), g.clone(), TEXTO());
        y += g.size().y + 2.0;
    }
    if let Some(g) = &te.desc {
        p.galley(pos2(x_txt, y), g.clone(), GRIS());
        y += g.size().y + 2.0;
    }
    if let Some(g) = &te.dominio {
        p.galley(pos2(x_txt, y), g.clone(), GRIS());
    }
    if resp.clicked() && !te.url.is_empty() {
        let url = if te.url.contains("://") { te.url.clone() } else { format!("https://{}", te.url) };
        let _ = open::that_detached(url);
    }
}

// ---------------------------------------------------------------------------
// Citas
// ---------------------------------------------------------------------------

/// Texto corto del mensaje citado ("📷 Foto", "🎤 Nota de voz", …).
fn texto_cita(c: &Cita) -> String {
    let (emoji, etiqueta) = match c.media {
        Some(TipoMedia::Imagen) => ("📷", "Foto"),
        Some(TipoMedia::Sticker) => ("", "Sticker"),
        Some(TipoMedia::NotaVoz) => ("🎤", "Nota de voz"),
        Some(TipoMedia::Audio) => ("🎵", "Audio"),
        Some(TipoMedia::Video) => ("🎥", "Video"),
        Some(TipoMedia::Documento) => ("📄", "Documento"),
        None => return c.texto.replace('\n', " "),
    };
    let cuerpo = if c.texto.trim().is_empty() { etiqueta.to_string() } else { c.texto.replace('\n', " ") };
    format!("{emoji} {cuerpo}").trim().to_string()
}

fn preparar_cita(app: &mut App, ui: &Ui, d: &DatosChat, c: &Cita, autor: &str, max_w: f32) -> CitaLista {
    let color = if c.de_mi { AZUL_TU } else { color_nombre(&c.autor_jid) };
    // Miniatura a la derecha si el citado es una foto, video o sticker.
    let mini = match c.media {
        Some(TipoMedia::Imagen | TipoMedia::Video | TipoMedia::Sticker) => app
            .tex(&format!("img:{}", c.id))
            .or_else(|| app.tex(&format!("stk:{}", c.id)))
            .or_else(|| app.tex_miniatura(ui.ctx(), &c.id)),
        _ => None,
    };
    let lado_mini = if mini.is_some() { 56.0 } else { 0.0 };
    let ancho_txt = (max_w - 12.0 - 10.0 - lado_mini).max(40.0);
    let autor = una_linea(ui, autor, negrita(13.0), color, ancho_txt);
    let mut job = LayoutJob::simple(formato::plano(&texto_cita(c), &|n| d.menciones.get(n).cloned()), fuente(13.0), GRIS(), ancho_txt);
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    let texto = ui.painter().layout_job(job);
    let alto = (6.0 + autor.size().y + 1.0 + texto.size().y + 7.0).max(if mini.is_some() { 56.0 } else { 0.0 });
    let natural = 12.0 + autor.size().x.max(texto.size().x) + 10.0 + lado_mini;
    CitaLista { autor, texto, color, mini, alto, natural }
}

fn pintar_cita(ui: &Ui, r: Rect, cl: &CitaLista, fondo: Color32) {
    let p = ui.painter();
    p.rect_filled(r, 6.0, fondo);
    let barra = Rect::from_min_size(r.min, vec2(4.0, r.height()));
    p.rect_filled(barra, CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 }, cl.color);
    p.galley(r.min + vec2(12.0, 6.0), cl.autor.clone(), cl.color);
    p.galley(r.min + vec2(12.0, 7.0 + cl.autor.size().y), cl.texto.clone(), GRIS());
    if let Some(t) = &cl.mini {
        let lado = r.height();
        let rm = Rect::from_min_max(pos2(r.right() - lado, r.top()), r.max);
        // Recorte centrado para que la miniatura sea cuadrada.
        let s = tam_tex(t);
        let uv = if s.x > s.y {
            let f = s.y / s.x;
            Rect::from_min_max(pos2((1.0 - f) / 2.0, 0.0), pos2((1.0 + f) / 2.0, 1.0))
        } else {
            let f = s.x / s.y.max(1.0);
            Rect::from_min_max(pos2(0.0, (1.0 - f) / 2.0), pos2(1.0, (1.0 + f) / 2.0))
        };
        egui::Image::new((t.id(), rm.size()))
            .uv(uv)
            .corner_radius(CornerRadius { nw: 0, sw: 0, ne: 6, se: 6 })
            .paint_at(ui, rm);
    }
}

// ---------------------------------------------------------------------------
// Multimedia
// ---------------------------------------------------------------------------

pub(super) fn tam_tex(t: &TextureHandle) -> Vec2 {
    let [w, h] = t.size();
    vec2(w.max(1) as f32, h.max(1) as f32)
}

/// Tamaño de una foto/video ajustado a los máximos (sin agrandar).
fn tamano_media(m: &Media, tex: Option<Vec2>, max_ancho: f32, max_alto: f32) -> Vec2 {
    let (w, h) = match tex {
        Some(t) => (t.x, t.y),
        None if m.ancho > 0 && m.alto > 0 => (m.ancho as f32, m.alto as f32),
        None => (300.0, 300.0),
    };
    let escala = (max_ancho / w).min(max_alto / h).min(1.0).max(0.01);
    vec2((w * escala).max(120.0), (h * escala).max(80.0))
}

/// Tamaño del bloque multimedia dentro de la burbuja.
fn tamano_bloque(app: &mut App, md: &Media, id: &str, max_w: f32) -> Vec2 {
    match md.tipo {
        TipoMedia::Imagen | TipoMedia::Video => {
            let t = app.tex(&format!("img:{id}")).map(|t| tam_tex(&t));
            tamano_media(md, t, max_w.min(330.0), 380.0)
        }
        TipoMedia::NotaVoz | TipoMedia::Audio => vec2(max_w.min(320.0), 52.0),
        TipoMedia::Documento => vec2(max_w.min(300.0), 76.0),
        TipoMedia::Sticker => Vec2::splat(160.0),
    }
}

/// Fotos y videos.
fn pintar_visual(app: &mut App, ui: &mut Ui, m: &Mensaje, md: &Media, r: Rect, d: &DatosChat, acciones: &mut Vec<Accion>) -> Response {
    let resp = ui
        .interact(r, ui.id().with(("media", &m.id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let visible = ui.is_rect_visible(r);
    let es_foto = md.tipo == TipoMedia::Imagen;
    let clave = format!("img:{}", m.id);
    let mut tex = app.tex(&clave);
    if tex.is_none() && es_foto && d.conectado {
        tex = app.tex_remota(&clave, &m.id, md, 900, visible);
    }
    if tex.is_none() && md.miniatura && visible {
        tex = app.tex_miniatura(ui.ctx(), &m.id);
    }
    let p = ui.painter().clone();
    match tex {
        Some(t) => {
            egui::Image::new((t.id(), r.size())).corner_radius(6).paint_at(ui, r);
        }
        None => {
            p.rect_filled(r, 6.0, super::RELLENO());
            if es_foto {
                iconos::foto(&p, r.center(), 40.0, GRIS_ICONO());
            }
        }
    }
    if !es_foto {
        // Círculo con play y duración.
        p.circle_filled(r.center(), 26.0, Color32::from_black_alpha(140));
        iconos::play(&p, r.center() + vec2(2.0, 0.0), 26.0, Color32::WHITE);
        if md.segundos > 0 {
            let base = pos2(r.left() + 10.0, r.bottom() - 12.0);
            iconos::video_peq(&p, base + vec2(8.0, 0.0), 16.0, Color32::WHITE);
            p.text(base + vec2(20.0, 0.0), Align2::LEFT_CENTER, mmss(md.segundos as f32), fuente(11.5), Color32::WHITE);
        }
    }
    if d.descargando.contains(&m.id) {
        p.circle_filled(r.center(), 22.0, Color32::from_black_alpha(150));
        girador(ui, r.center(), 13.0, Color32::WHITE);
    }
    if resp.clicked() {
        // Fotos y videos se abren en el visor (los videos se reproducen dentro de la app).
        acciones.push(Accion::Visor(m.id.clone(), md.clone()));
    }
    resp
}

/// Notas de voz y audios: avatar, play/pausa, forma de onda y duración.
fn pintar_audio(app: &mut App, ui: &mut Ui, m: &Mensaje, md: &Media, r: Rect, d: &DatosChat) -> Response {
    let descargando = d.descargando.contains(&m.id);
    let (sonando, progreso, actual) = app.estado_audio(&m.id);
    let activo = app.reproductor.as_ref().is_some_and(|x| x.id == m.id);
    let total = if md.segundos > 0 {
        md.segundos as f32
    } else {
        app.reproductor.as_ref().filter(|x| x.id == m.id).map(|x| x.duracion).unwrap_or(0.0)
    };
    let p = ui.painter().clone();
    let cy = r.top() + 24.0;

    // Avatar (nota de voz) o icono naranja de auriculares (audio).
    let c_av = pos2(r.left() + 26.0, cy);
    if md.tipo == TipoMedia::NotaVoz {
        let jid = if m.de_mi {
            d.yo.clone()
        } else if !m.autor_jid.is_empty() {
            m.autor_jid.clone()
        } else {
            d.id.clone()
        };
        app.dibujar_avatar(ui, c_av, 22.0, &jid);
        let fondo = if m.de_mi { d.burbuja_mia } else { BURBUJA_OTRO() };
        let c_mic = c_av + vec2(-16.0, 15.0);
        p.circle_filled(c_mic, 8.0, fondo);
        iconos::microfono(&p, c_mic, 13.0, if activo { AZUL_VISTO() } else { VERDE() });
    } else {
        p.circle_filled(c_av, 22.0, Color32::from_rgb(0xff, 0x8a, 0x00));
        iconos::auriculares(&p, c_av, 22.0, Color32::WHITE);
    }

    // Botón play/pausa.
    let c_play = pos2(r.left() + 72.0, cy);
    let resp = ui
        .interact(Rect::from_center_size(c_play, Vec2::splat(40.0)), ui.id().with(("audio", &m.id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if descargando {
        girador(ui, c_play, 11.0, GRIS_ICONO());
    } else if sonando {
        iconos::pausa(&p, c_play, 26.0, GRIS_ICONO());
    } else {
        iconos::play(&p, c_play, 26.0, GRIS_ICONO());
    }

    // Forma de onda: la que mandó WhatsApp o, si no trae, una inventada (siempre igual por mensaje).
    let x0 = c_play.x + 24.0;
    let x1 = r.right() - if activo { 58.0 } else { 12.0 };
    let n = (((x1 - x0) / 4.0) as usize).max(1);
    let mut s = hash(&m.id) | 1;
    let reproducido = Color32::from_rgb(0x8a, 0xd0, 0xf0);
    let pendiente = TEXTO().gamma_multiply(0.28);
    for k in 0..n {
        let h = match md.ondas.get(k * md.ondas.len() / n) {
            Some(v) => 3.0 + (*v).min(100) as f32 * 0.19,
            None => 4.0 + azar(&mut s) * 16.0,
        };
        let x = x0 + k as f32 * 4.0 + 1.0;
        let color = if (k as f32 + 0.5) / n as f32 <= progreso { reproducido } else { pendiente };
        p.rect_filled(Rect::from_center_size(pos2(x, cy), vec2(2.5, h)), 1.0, color);
    }
    let xp = x0 + (x1 - x0) * progreso;
    p.circle_filled(pos2(xp, cy), 6.5, AZUL_VISTO());
    if activo {
        // Pulsar o arrastrar sobre la onda salta a ese punto.
        let ro = ui
            .interact(Rect::from_min_max(pos2(x0 - 6.0, cy - 14.0), pos2(x1 + 6.0, cy + 14.0)), ui.id().with(("onda", &m.id)), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if let Some(pos) = ro.interact_pointer_pos().filter(|_| ro.clicked() || ro.drag_stopped()) {
            app.saltar_audio((pos.x - x0) / (x1 - x0));
        }
        // Velocidad: 1× → 1,5× → 2×.
        let rv = Rect::from_center_size(pos2(r.right() - 27.0, cy), vec2(40.0, 22.0));
        let resp_v = ui
            .interact(rv, ui.id().with(("velocidad", &m.id)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Velocidad de reproducción");
        p.rect_filled(rv, 11.0, Color32::from_black_alpha(if resp_v.hovered() { 120 } else { 80 }));
        let t = if app.velocidad.fract() == 0.0 { format!("{}×", app.velocidad as u8) } else { format!("{:.1}×", app.velocidad).replace('.', ",") };
        p.text(rv.center(), Align2::CENTER_CENTER, t, negrita(12.0), Color32::WHITE);
        if resp_v.clicked() {
            app.cambiar_velocidad(0);
        }
    }

    // Duración (o posición actual) abajo a la izquierda.
    let t = if activo { mmss(actual) } else { mmss(total) };
    p.text(pos2(x0, r.bottom() - 7.0), Align2::LEFT_CENTER, t, fuente(11.0), HORA_BURBUJA());

    if resp.clicked() && !descargando {
        app.pulsar_audio(&m.id, md);
    }
    resp
}

/// Documentos: tarjeta con icono, nombre y "PDF · 1.2 MB".
fn pintar_documento(ui: &mut Ui, m: &Mensaje, md: &Media, r: Rect, d: &DatosChat, acciones: &mut Vec<Accion>) -> Response {
    let tarjeta = Rect::from_min_size(r.min, vec2(r.width(), 56.0));
    let resp = ui
        .interact(tarjeta, ui.id().with(("doc", &m.id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter().clone();
    p.rect_filled(tarjeta, 6.0, Color32::from_black_alpha(if resp.hovered() { 60 } else { 40 }));

    let ext = md
        .nombre
        .rsplit('.')
        .next()
        .filter(|e| e.len() <= 5 && *e != md.nombre)
        .unwrap_or("")
        .to_uppercase();
    let color_ext = match ext.as_str() {
        "PDF" => Color32::from_rgb(0xe5, 0x4b, 0x4b),
        "DOC" | "DOCX" | "ODT" => Color32::from_rgb(0x4a, 0x8a, 0xf4),
        "XLS" | "XLSX" | "ODS" | "CSV" => Color32::from_rgb(0x1f, 0xa4, 0x63),
        "PPT" | "PPTX" | "ODP" => Color32::from_rgb(0xf0, 0x8c, 0x2b),
        "ZIP" | "RAR" | "7Z" => Color32::from_rgb(0xa7, 0x91, 0xff),
        _ => GRIS_ICONO(),
    };
    iconos::documento(&p, pos2(tarjeta.left() + 26.0, tarjeta.center().y), 30.0, color_ext);
    let nombre = if md.nombre.is_empty() { "Documento" } else { md.nombre.as_str() };
    let g = una_linea(ui, nombre, fuente(14.5), TEXTO(), tarjeta.width() - 52.0 - 44.0);
    p.galley(pos2(tarjeta.left() + 50.0, tarjeta.center().y - g.size().y / 2.0), g, TEXTO());

    // Descargar / descargando a la derecha.
    let c = pos2(tarjeta.right() - 22.0, tarjeta.center().y);
    if d.descargando.contains(&m.id) {
        girador(ui, c, 10.0, GRIS_ICONO());
    } else {
        p.circle_stroke(c, 14.0, Stroke::new(1.5, GRIS_ICONO()));
        iconos::descarga(&p, c, 16.0, GRIS_ICONO());
    }

    let info = if ext.is_empty() { tamano(md.file_length) } else { format!("{ext} · {}", tamano(md.file_length)) };
    p.text(pos2(r.left() + 4.0, tarjeta.bottom() + 11.0), Align2::LEFT_CENTER, info, fuente(11.5), HORA_BURBUJA());

    // Clic: se abre dentro de la app (visor de documentos); "Abrir con otra aplicación" está en el menú.
    if resp.clicked() {
        acciones.push(Accion::Visor(m.id.clone(), md.clone()));
    }
    resp
}

/// Indicador giratorio (descargas en curso).
pub(super) fn girador(ui: &Ui, c: Pos2, r: f32, color: Color32) {
    let t = ui.input(|i| i.time) as f32;
    let a0 = (t * 5.0) % TAU;
    let pts: Vec<Pos2> = (0..=24)
        .map(|k| {
            let a = a0 + k as f32 / 24.0 * 4.6;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    ui.painter().add(Shape::line(pts, Stroke::new(2.5, color)));
    ui.ctx().request_repaint_after(Duration::from_millis(50));
}

// ---------------------------------------------------------------------------
// Barra de escribir (3.8) y barra de selección
// ---------------------------------------------------------------------------

/// Márgenes del campo de texto dentro de la píldora (clip y emojis a la izquierda, micrófono a la derecha).
const MARGEN_CAMPO_IZQ: f32 = 94.0;
const MARGEN_CAMPO_DER: f32 = 56.0;
/// Líneas que crece la caja antes de tener su propia barra de desplazamiento.
const LINEAS_MAXIMAS: f32 = 7.0;

/// Alto de la caja de escribir: una línea, o las que ocupe el texto (hasta `LINEAS_MAXIMAS`).
fn alto_caja(app: &App, ui: &Ui, ancho: f32) -> f32 {
    if app.entrada.is_empty() || crate::grabadora::grabando() {
        return ALTO_PILDORA;
    }
    let f = fuente(15.0);
    let una = ui.fonts_mut(|x| x.row_height(&f));
    let alto = ui.painter().layout(app.entrada.clone(), f, TEXTO(), ancho.max(60.0)).size().y;
    ALTO_PILDORA + (alto.min(una * LINEAS_MAXIMAS) - una).max(0.0)
}

/// Devuelve (rect de la píldora, rect del botón clip, rect del botón emoji).
fn barra_escribir(app: &mut App, ui: &mut Ui, r: Rect, d: &DatosChat, edicion: Option<&Edicion>) -> (Rect, Rect, Rect) {
    let ctx = ui.ctx().clone();
    let ahora = ctx.input(|i| i.time);
    let pild = Rect::from_min_max(pos2(r.left() + 12.0, r.top() + 4.0), pos2(r.right() - 12.0, r.bottom() - 10.0));
    let p = ui.painter().clone();
    p.rect_filled(pild.translate(vec2(0.0, 1.0)), 24.0, Color32::from_black_alpha(50));
    p.rect_filled(pild, 24.0, BURBUJA_OTRO());
    // Los iconos van abajo aunque la caja crezca.
    let fila = Rect::from_min_max(pos2(pild.left(), pild.bottom() - ALTO_PILDORA), pild.max);

    // Vista previa: mensaje que se edita o mensaje al que se responde.
    let rc = Rect::from_min_max(pos2(pild.left() + 10.0, pild.top() + 8.0), pos2(pild.right() - 54.0, pild.top() + ALTO_CITA_BARRA));
    if let Some(ed) = edicion {
        pintar_previa(ui, rc, "Editar mensaje", VERDE(), &ed.original);
        let x = boton_icono(ui, pos2(pild.right() - 28.0, rc.center().y), 18.0, "cancelar_edicion", |p, c, col| {
            iconos::cerrar(p, c, 20.0, col)
        });
        if x.on_hover_text("Cancelar").clicked() {
            terminar_edicion(app, &ctx);
        }
    } else if let Some(c) = app.respondiendo.clone() {
        let autor = d.autor_cita(&c);
        let cl = preparar_cita(app, ui, d, &c, &autor, rc.width());
        pintar_cita(ui, rc, &cl, CITA_FONDO());
        let x = boton_icono(ui, pos2(pild.right() - 28.0, rc.center().y), 18.0, "cancelar_respuesta", |p, c, col| {
            iconos::cerrar(p, c, 20.0, col)
        });
        if x.clicked() {
            app.respondiendo = None;
        }
    }

    // Errores de la grabadora (sin micrófono, sin GStreamer…).
    if let Some(err) = crate::grabadora::error() {
        avisar(app, &err);
    }
    // Grabando una nota de voz: la fila cambia a la barra de grabación.
    if edicion.is_none() {
        if let Some((dur, niveles)) = crate::grabadora::estado() {
            let chat_grab: Option<String> = leer(&ctx, id_grabacion_chat());
            if chat_grab.as_deref() == Some(d.id.as_str()) {
                app.menu_adjuntar = false;
                app.panel_emojis = false;
                barra_grabacion(app, ui, fila, d, dur, &niveles, ahora);
                return (pild, Rect::NOTHING, Rect::NOTHING);
            }
            // Grabación de otro chat (no debería pasar): se descarta.
            crate::grabadora::cancelar();
        }
    }

    // Clip (adjuntar) y emojis.
    let c_clip = pos2(pild.left() + 26.0, fila.center().y);
    let c_emoji = pos2(pild.left() + 66.0, fila.center().y);
    if app.menu_adjuntar {
        p.circle_filled(c_clip, 20.0, CAMPO());
    }
    if app.panel_emojis {
        p.circle_filled(c_emoji, 20.0, CAMPO());
    }
    let r_clip = boton_icono(ui, c_clip, 20.0, "adjuntar", |p, c, _| iconos::clip(p, c, 24.0, TEXTO())).on_hover_text("Adjuntar");
    if r_clip.clicked() {
        app.menu_adjuntar = !app.menu_adjuntar;
        app.panel_emojis = false;
    }
    let r_emoji = boton_icono(ui, c_emoji, 20.0, "emojis", |p, c, _| iconos::sticker(p, c, 24.0, TEXTO()))
        .on_hover_text("Emojis, GIF y stickers");
    if r_emoji.clicked() {
        app.panel_emojis = !app.panel_emojis;
        app.menu_adjuntar = false;
        guardar(&ctx, id_reaccion(), None::<String>);
    }

    // Campo de texto sin marco: crece con lo escrito. Enter envía y Shift+Enter baja de línea
    // (al revés si en Ajustes > Chats se desactiva "Enter para enviar").
    let enter_envia = super::ajustes::ajustes_locales(&ctx).enter_envia;
    let ancho_campo = pild.width() - MARGEN_CAMPO_IZQ - MARGEN_CAMPO_DER;
    let campo = Rect::from_min_max(
        pos2(pild.left() + MARGEN_CAMPO_IZQ, pild.bottom() - alto_caja(app, ui, ancho_campo)),
        pos2(pild.right() - MARGEN_CAMPO_DER, pild.bottom()),
    );
    let una_fila = ui.fonts_mut(|x| x.row_height(&fuente(15.0)));
    let hueco = campo.shrink2(vec2(0.0, (ALTO_PILDORA - una_fila) / 2.0));
    let mut hijo = ui.new_child(UiBuilder::new().id_salt("campo_mensaje").max_rect(hueco));
    let tecla = if enter_envia { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
    // Escribir sin tener ningún campo elegido va al mensaje, como en WhatsApp Web.
    if ctx.memory(|m| m.focused().is_none())
        && capas::libre(&ctx, capas::CONVERSACION)
        && ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(t) if !t.trim().is_empty())))
    {
        ctx.memory_mut(|m| m.request_focus(Id::new("entrada_mensaje")));
    }
    super::menciones::teclas(app, &ctx);
    let resp = egui::ScrollArea::vertical()
        .id_salt("campo_mensaje_lineas")
        .auto_shrink([false, false])
        .show(&mut hijo, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut app.entrada)
                    .id(Id::new("entrada_mensaje"))
                    .frame(egui::Frame::NONE)
                    .margin(Margin::ZERO)
                    .hint_text(egui::RichText::new("Escribe un mensaje").color(GRIS()))
                    .font(fuente(15.0))
                    .text_color(TEXTO())
                    .desired_rows(1)
                    .desired_width(ancho_campo)
                    .return_key(egui::KeyboardShortcut::new(tecla, Key::Enter)),
            )
        })
        .inner;
    menu_pegar(&resp, &mut app.entrada, Id::new("entrada_mensaje"));
    if resp.changed() && super::ajustes::ajustes_locales(&ctx).emojis_texto {
        super::menciones::caritas(app, &ctx);
    }
    if d.grupo && resp.has_focus() {
        super::menciones::actualizar(app, &ctx, &d.id, pild);
    } else {
        app.mencion = None;
    }
    // "Escribiendo…" (no al editar un mensaje ya enviado).
    if resp.changed() && edicion.is_none() && d.conectado {
        if app.entrada.trim().is_empty() {
            dejar_de_escribir(app, &ctx);
        } else {
            notar_tecla(app, &ctx, &d.id, ahora);
        }
    }
    let mut enviar = resp.has_focus()
        && ui.input(|i| {
            i.events.iter().any(|e| match e {
                egui::Event::Key { key: Key::Enter, pressed: true, repeat: false, modifiers, .. } => {
                    if enter_envia { !modifiers.shift && !modifiers.alt } else { modifiers.command }
                }
                _ => false,
            })
        });

    // Micrófono, enviar o confirmar la edición.
    let c_der = pos2(pild.right() - 26.0, fila.center().y);
    if edicion.is_none() && app.entrada.trim().is_empty() {
        let mic = boton_icono(ui, c_der, 20.0, "microfono", |p, c, _| iconos::microfono(p, c, 24.0, TEXTO()));
        if mic.on_hover_text("Mensaje de voz").clicked() {
            empezar_grabacion(app, &ctx, &d.id);
        }
    } else {
        let rb = Rect::from_center_size(c_der, Vec2::splat(40.0));
        let b = ui
            .interact(rb, ui.id().with("enviar_mensaje"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if edicion.is_some() { "Guardar" } else { "Enviar" });
        let verde = if b.hovered() { Color32::from_rgb(0x21, 0xe0, 0x7c) } else { VERDE() };
        p.circle_filled(c_der, 20.0, verde);
        if edicion.is_some() {
            iconos::check(&p, c_der, 22.0, FONDO());
        } else {
            iconos::enviar(&p, c_der, 20.0, FONDO());
        }
        if b.clicked() {
            enviar = true;
        }
    }

    if enviar {
        let texto = super::menciones::a_numeros(&app.estado.lock().unwrap(), &d.id, app.entrada.trim());
        if let Some(ed) = edicion {
            if !texto.is_empty() && texto != ed.original.trim() {
                app.enviar(Comando::EditarMensaje { chat: d.id.clone(), id: ed.id.clone(), texto });
            }
            terminar_edicion(app, &ctx);
        } else if !texto.is_empty() {
            dejar_de_escribir(app, &ctx);
            let cita = app.respondiendo.take();
            app.enviar(Comando::Enviar { chat: d.id.clone(), texto, cita });
            app.entrada.clear();
            app.divisor = None;
            app.ir_al_final = true;
        }
    }
    (pild, r_clip.rect, r_emoji.rect)
}

/// Barra de grabación de nota de voz (como WhatsApp Web): papelera (cancelar), punto rojo
/// parpadeante con el contador, ondas en vivo que se desplazan, pausa/reanudar y enviar.
fn barra_grabacion(app: &mut App, ui: &mut Ui, fila: Rect, d: &DatosChat, dur: Duration, niveles: &[f32], ahora: f64) {
    let p = ui.painter().clone();
    let pausado = crate::grabadora::pausado();
    let y = fila.center().y;

    // Papelera: descarta la grabación (roja al pasar el ratón).
    let c_basura = pos2(fila.left() + 26.0, y);
    let rb = ui
        .interact(Rect::from_center_size(c_basura, Vec2::splat(40.0)), ui.id().with("grabacion_cancelar"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Eliminar");
    if rb.hovered() {
        p.circle_filled(c_basura, 20.0, HOVER());
    }
    iconos::papelera(&p, c_basura, 22.0, if rb.hovered() { ROJO() } else { GRIS_ICONO() });
    if rb.clicked() {
        crate::grabadora::cancelar();
        return;
    }

    // Punto rojo (parpadea mientras graba) y contador.
    let c_punto = pos2(fila.left() + 62.0, y);
    let visible = pausado || (ahora * 1.6).fract() < 0.6;
    if visible {
        p.circle_filled(c_punto, 5.0, if pausado { GRIS() } else { ROJO() });
    }
    let reloj = p.layout_no_wrap(mmss(dur.as_secs_f32()), fuente(15.0), TEXTO());
    let ancho_reloj = reloj.size().x;
    p.galley(pos2(c_punto.x + 12.0, y - reloj.size().y / 2.0), reloj, TEXTO());

    // Botones de la derecha: enviar (verde) y pausa/reanudar.
    let c_enviar = pos2(fila.right() - 26.0, y);
    let c_pausa = pos2(fila.right() - 76.0, y);

    // Ondas en vivo: barras de 2 px cada 4 px; la más nueva a la derecha.
    let izq = c_punto.x + 12.0 + ancho_reloj + 16.0;
    let der = c_pausa.x - 30.0;
    if der - izq > 20.0 {
        let paso = 4.0;
        let n = ((der - izq) / paso).floor() as usize;
        let alto_max = (fila.height() - 18.0).clamp(10.0, 26.0);
        let color = if pausado { GRIS() } else { TEXTO() };
        let tomados = &niveles[niveles.len().saturating_sub(n)..];
        let vacias = n - tomados.len();
        for i in 0..n {
            let x = izq + i as f32 * paso + 1.0;
            if i < vacias {
                // Aún sin sonido: puntitos de relleno.
                p.circle_filled(pos2(x, y), 1.0, GRIS());
                continue;
            }
            let v = tomados[i - vacias];
            let h = (3.0 + v * alto_max).min(alto_max);
            p.rect_filled(Rect::from_center_size(pos2(x, y), vec2(2.0, h)), 1.0, color);
        }
    }

    // Pausa / reanudar.
    let rp = ui
        .interact(Rect::from_center_size(c_pausa, Vec2::splat(40.0)), ui.id().with("grabacion_pausa"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if pausado { "Reanudar" } else { "Pausar" });
    if rp.hovered() {
        p.circle_filled(c_pausa, 20.0, HOVER());
    }
    if pausado {
        iconos::microfono(&p, c_pausa, 24.0, ROJO());
    } else {
        p.circle_stroke(c_pausa, 13.0, Stroke::new(2.0, ROJO()));
        iconos::pausa(&p, c_pausa, 14.0, ROJO());
    }
    if rp.clicked() {
        crate::grabadora::pausar(!pausado);
    }

    // Enviar.
    let re = ui
        .interact(Rect::from_center_size(c_enviar, Vec2::splat(40.0)), ui.id().with("grabacion_enviar"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Enviar");
    let verde = if re.hovered() { Color32::from_rgb(0x21, 0xe0, 0x7c) } else { VERDE() };
    p.circle_filled(c_enviar, 20.0, verde);
    iconos::enviar(&p, c_enviar, 20.0, FONDO());
    if re.clicked() {
        enviar_grabacion(app, &d.id);
        return;
    }

    // Mientras graba, el contador y las ondas avanzan solos.
    if !pausado {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    } else {
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
}

/// Recuadro con barra de color, título y dos líneas de texto (p. ej. "Editar mensaje").
fn pintar_previa(ui: &Ui, r: Rect, titulo: &str, color: Color32, texto: &str) {
    let p = ui.painter();
    p.rect_filled(r, 6.0, CITA_FONDO());
    p.rect_filled(Rect::from_min_size(r.min, vec2(4.0, r.height())), CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 }, color);
    let ancho = (r.width() - 22.0).max(40.0);
    let g1 = una_linea(ui, titulo, negrita(13.0), color, ancho);
    let mut job = LayoutJob::simple(texto.replace('\n', " "), fuente(13.0), GRIS(), ancho);
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    let g2 = p.layout_job(job);
    let h1 = g1.size().y;
    p.galley(r.min + vec2(12.0, 6.0), g1, color);
    p.galley(r.min + vec2(12.0, 7.0 + h1), g2, GRIS());
}

/// Barra del modo "Seleccionar mensajes": "✕ N seleccionados" y acciones.
fn barra_seleccion(app: &mut App, ui: &mut Ui, r: Rect, d: &DatosChat, ids: &[String]) {
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    p.rect_filled(r, 0.0, FONDO_RIEL());
    p.hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, DIVISOR()));
    let cy = r.center().y;

    let x = boton_icono(ui, pos2(r.left() + 32.0, cy), 18.0, "salir_seleccion", |p, c, col| iconos::cerrar(p, c, 22.0, col));
    if x.on_hover_text("Cancelar selección").clicked() {
        salir_seleccion(&ctx);
        return;
    }
    let n = ids.len();
    let t = if n == 1 { "1 seleccionado".to_string() } else { format!("{n} seleccionados") };
    p.text(pos2(r.left() + 64.0, cy), Align2::LEFT_CENTER, t, fuente(15.5), TEXTO());

    // Mensajes elegidos, en el orden del chat.
    let elegidos: Vec<&Mensaje> = d.mensajes.iter().filter(|m| ids.iter().any(|x| *x == m.id)).collect();
    let vivos: Vec<&Mensaje> = elegidos.iter().copied().filter(|m| !m.eliminado).collect();
    let todos_destacados = !vivos.is_empty() && vivos.iter().all(|m| m.destacado);
    let (ico_dest, t_dest) = if todos_destacados {
        (info_chat::ico_estrella as Icono, "No destacar")
    } else {
        (info_chat::ico_estrella_contorno as Icono, "Destacar")
    };
    let acciones: [(Icono, &str, u8); 4] = [
        (info_chat::ico_copiar as Icono, "Copiar", 0),
        (ico_dest, t_dest, 1),
        (iconos::papelera as Icono, "Eliminar", 2),
        (info_chat::ico_reenviar as Icono, "Reenviar", 3),
    ];
    let mut pulsado: Option<u8> = None;
    for (k, (ico, texto, tag)) in acciones.iter().enumerate() {
        let c = pos2(r.right() - 32.0 - (3 - k) as f32 * 52.0, cy);
        let activo = if *tag == 2 { !elegidos.is_empty() } else { !vivos.is_empty() };
        let color = if activo { GRIS_ICONO() } else { Color32::from_gray(80) };
        let ico = *ico;
        let resp = boton_icono(ui, c, 20.0, ("accion_seleccion", *tag), move |p, c, _| ico(p, c, 22.0, color)).on_hover_text(*texto);
        if resp.clicked() && activo {
            pulsado = Some(*tag);
        }
    }

    match pulsado {
        Some(0) => {
            let texto = if vivos.len() == 1 {
                let m = vivos[0];
                if m.texto.trim().is_empty() { m.resumen() } else { m.texto.clone() }
            } else {
                vivos
                    .iter()
                    .map(|m| {
                        let fecha = super::fecha_local(m.ts).map(|t| t.format("%-d/%-m/%Y").to_string()).unwrap_or_default();
                        format!("[{}, {}] {}: {}", hora_corta(m.ts), fecha, d.autor_de(m), m.resumen())
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            ctx.copy_text(texto);
            avisar(app, if vivos.len() == 1 { "Mensaje copiado" } else { "Mensajes copiados" });
            salir_seleccion(&ctx);
        }
        Some(1) => {
            for m in vivos.iter().filter(|m| m.destacado == todos_destacados && !m.id.is_empty()) {
                app.enviar(Comando::Destacar {
                    chat: d.id.clone(),
                    id: m.id.clone(),
                    autor_jid: m.autor_jid.clone(),
                    de_mi: m.de_mi,
                    destacar: !todos_destacados,
                });
            }
            salir_seleccion(&ctx);
        }
        Some(2) => {
            let ahora = ahora_unix();
            let para_todos = elegidos.iter().all(|m| puede_para_todos(m, ahora));
            let mensajes: Vec<RefMensaje> = elegidos.iter().filter(|m| !m.id.is_empty()).map(|m| ref_de(m)).collect();
            if !mensajes.is_empty() {
                // La selección se cierra al confirmar.
                pedir_confirmacion(&ctx, Confirmacion::EliminarMensajes { chat: d.id.clone(), mensajes, para_todos });
            }
        }
        Some(3) => {
            let ids: Vec<String> = vivos.iter().filter(|m| !m.id.is_empty()).map(|m| m.id.clone()).collect();
            abrir_reenvio(&ctx, &d.id, ids);
            salir_seleccion(&ctx);
        }
        _ => {}
    }
}


// ---------------------------------------------------------------------------
// Capas flotantes
// ---------------------------------------------------------------------------

fn marco_flotante() -> egui::Frame {
    egui::Frame::new()
        .fill(FONDO_RIEL())
        .corner_radius(12)
        .inner_margin(Margin::symmetric(0, 8))
        .shadow(egui::Shadow { offset: [0, 4], blur: 18, spread: 0, color: Color32::from_black_alpha(120) })
}

/// Fila de menú con icono opcional (hover redondeado).
fn fila_menu(ui: &mut Ui, ancho: f32, icono: Option<(Icono, Color32)>, texto: &str, color: Color32) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ancho, 40.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r.shrink2(vec2(6.0, 1.0)), 8.0, HOVER());
    }
    let mut x = r.left() + 18.0;
    if let Some((ico, col)) = icono {
        ico(p, pos2(x + 9.0, r.center().y), 20.0, col);
        x += 34.0;
    }
    p.text(pos2(x, r.center().y), Align2::LEFT_CENTER, texto, fuente(14.5), color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Línea separadora dentro de un menú flotante.
fn separador_menu(ui: &mut Ui, ancho: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ancho, 9.0), Sense::hover());
    ui.painter().hline((r.left() + 12.0)..=(r.right() - 12.0), r.center().y, Stroke::new(1.0, DIVISOR()));
}

/// ¿Se pulsó el ratón fuera de todos estos rectángulos en este cuadro?
fn presion_fuera(ctx: &egui::Context, dentro: &[Rect]) -> bool {
    ctx.input(|i| {
        i.pointer.any_pressed() && i.pointer.press_origin().is_some_and(|p| !dentro.iter().any(|r| r.contains(p)))
    })
}

/// Menú de adjuntar (encima del clip).
fn menu_adjuntar(app: &mut App, ctx: &egui::Context, ancla: Pos2, r_clip: Rect, d: &DatosChat) {
    let opciones: [(&str, Icono, Color32); 8] = [
        ("Documento", iconos::documento as Icono, Color32::from_rgb(0x7f, 0x66, 0xff)),
        ("Fotos y videos", iconos::foto, Color32::from_rgb(0x00, 0x7b, 0xfc)),
        ("Cámara", iconos::camara, Color32::from_rgb(0xff, 0x2e, 0x74)),
        ("Audio", iconos::auriculares, Color32::from_rgb(0xff, 0x8a, 0x00)),
        ("Contacto", iconos::contacto, Color32::from_rgb(0x00, 0x9d, 0xe2)),
        ("Encuesta", iconos::encuesta, Color32::from_rgb(0xff, 0xbc, 0x38)),
        ("Evento", iconos::evento, Color32::from_rgb(0xff, 0x2e, 0x74)),
        ("Nuevo sticker", iconos::nuevo_sticker, Color32::from_rgb(0x00, 0xd3, 0x65)),
    ];
    let mut elegido = None;
    let area = egui::Area::new(Id::new("menu_adjuntar"))
        .order(egui::Order::Foreground)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(ancla)
        .show(ctx, |ui| {
            marco_flotante().show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for (k, (texto, ico, color)) in opciones.iter().enumerate() {
                    if fila_menu(ui, 190.0, Some((*ico, *color)), texto, TEXTO()).clicked() {
                        elegido = Some(k);
                    }
                }
            });
        });
    use super::adjuntar::{self, Tipo};
    match elegido {
        Some(k) => {
            app.menu_adjuntar = false;
            match k {
                0 => adjuntar::elegir(&d.id, Tipo::Documento),
                1 => adjuntar::elegir(&d.id, Tipo::FotoVideo),
                2 => adjuntar::abrir_camara(&d.id),
                3 => adjuntar::elegir(&d.id, Tipo::Audio),
                4 => adjuntar::abrir_contacto(&d.id),
                5 => adjuntar::abrir_encuesta(&d.id),
                6 => adjuntar::abrir_evento(&d.id),
                _ => adjuntar::elegir(&d.id, Tipo::Sticker),
            }
        }
        None => {
            if presion_fuera(ctx, &[area.response.rect, r_clip]) {
                app.menu_adjuntar = false;
            }
        }
    }
}

/// Panel de emojis. Si hay una reacción pendiente (botón "+" o "Reaccionar" del menú de un
/// mensaje), el emoji elegido se usa como reacción en vez de escribirse en la caja.
fn panel_emojis(app: &mut App, ctx: &egui::Context, ancla: Pos2, pildora_r: Rect, d: &DatosChat) {
    let reaccion: Option<String> = leer::<Option<String>>(ctx, id_reaccion()).flatten();
    let pantalla = ctx.content_rect();
    let ancho = 560.0_f32.min(pantalla.width() - 16.0);
    let alto = (ancla.y - pantalla.top() - 16.0).clamp(220.0, 450.0);
    let x = (ancla.x - ancho / 2.0).clamp(pantalla.left() + 8.0, (pantalla.right() - 8.0 - ancho).max(pantalla.left() + 8.0));
    let pos = pos2(x, ancla.y - alto);
    let mut elegido: Option<&'static str> = None;
    // 0 = emojis, 1 = GIF, 2 = stickers (en reacciones solo emojis).
    let id_modo = Id::new("panel_emojis_modo");
    let mut modo: u8 = if reaccion.is_some() { 0 } else { ctx.data(|m| m.get_temp(id_modo).unwrap_or(0)) };
    let mut sticker_elegido: Option<(String, Media)> = None;

    let area = egui::Area::new(Id::new("panel_emojis"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(FONDO_RIEL())
                .corner_radius(12)
                .shadow(egui::Shadow { offset: [0, 4], blur: 20, spread: 0, color: Color32::from_black_alpha(130) })
                .show(ui, |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(ancho, alto), Sense::click());
                    let p = ui.painter().clone();
                    let buscando = !app.emoji_busqueda.trim().is_empty();
                    if app.emoji_categoria >= emojis::CATEGORIAS.len() {
                        app.emoji_categoria = 0;
                    }

                    if modo == 2 {
                        sticker_elegido = rejilla_stickers(app, ui, r);
                    } else if modo == 1 {
                        p.text(r.center() - vec2(0.0, 30.0), Align2::CENTER_CENTER, "GIF", negrita(22.0), GRIS());
                        p.text(r.center(), Align2::CENTER_CENTER, "Los GIF todavía no están disponibles en este cliente", fuente(14.0), GRIS());
                    } else {
                    // Pestañas de categorías.
                    let n = emojis::CATEGORIAS.len();
                    let ancho_tab = (r.width() - 16.0) / n as f32;
                    for (k, (nombre, lista)) in emojis::CATEGORIAS.iter().enumerate() {
                        let c = pos2(r.left() + 8.0 + ancho_tab * (k as f32 + 0.5), r.top() + 26.0);
                        let rt = Rect::from_center_size(c, vec2(ancho_tab, 44.0));
                        let resp = ui
                            .interact(rt, Id::new(("pestana_emoji", k)), Sense::click())
                            .on_hover_text(*nombre)
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        let activa = app.emoji_categoria == k && !buscando;
                        if resp.hovered() {
                            p.circle_filled(c, 18.0, HOVER());
                        }
                        let tinte = if activa || resp.hovered() { Color32::WHITE } else { Color32::from_gray(150) };
                        p.text(c, Align2::CENTER_CENTER, lista.first().copied().unwrap_or("?"), fuente(20.0), tinte);
                        if activa {
                            p.rect_filled(Rect::from_center_size(pos2(c.x, r.top() + 49.0), vec2(28.0, 3.0)), 1.5, VERDE());
                        }
                        if resp.clicked() {
                            app.emoji_categoria = k;
                            app.emoji_busqueda.clear();
                        }
                    }

                    // Buscador con borde verde.
                    let rb = Rect::from_min_size(pos2(r.left() + 14.0, r.top() + 60.0), vec2(r.width() - 28.0, 40.0));
                    p.rect_stroke(rb, 20.0, Stroke::new(2.0, VERDE()), StrokeKind::Inside);
                    iconos::buscar(&p, pos2(rb.left() + 22.0, rb.center().y), 18.0, GRIS_ICONO());
                    let r_txt = Rect::from_min_max(pos2(rb.left() + 44.0, rb.top()), pos2(rb.right() - 16.0, rb.bottom()));
                    let mut hijo = ui.new_child(
                        UiBuilder::new()
                            .id_salt("buscar_emoji")
                            .max_rect(r_txt)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    hijo.add(
                        egui::TextEdit::singleline(&mut app.emoji_busqueda)
                            .id(Id::new("buscar_emoji"))
                            .frame(egui::Frame::NONE)
                            .hint_text(egui::RichText::new("Buscar emoji").color(GRIS()))
                            .font(fuente(15.0))
                            .text_color(TEXTO())
                            .desired_width(r_txt.width()),
                    );

                    // Título y rejilla.
                    let buscando = !app.emoji_busqueda.trim().is_empty();
                    let (titulo, lista): (&str, Vec<&'static str>) = if buscando {
                        ("Resultados de la búsqueda", emojis::buscar(&app.emoji_busqueda))
                    } else {
                        let (nombre, lista) = emojis::CATEGORIAS[app.emoji_categoria];
                        (nombre, lista.to_vec())
                    };
                    p.text(pos2(r.left() + 18.0, r.top() + 118.0), Align2::LEFT_CENTER, titulo, fuente(14.0), GRIS());

                    let rg = Rect::from_min_max(pos2(r.left() + 10.0, r.top() + 132.0), pos2(r.right() - 6.0, r.bottom() - 54.0));
                    if lista.is_empty() {
                        p.text(rg.center_top() + vec2(0.0, 40.0), Align2::CENTER_CENTER, "No se encontraron emojis", fuente(14.0), GRIS());
                    } else {
                        let celda = 44.0;
                        let cols = ((rg.width() - 10.0) / celda).floor().max(1.0) as usize;
                        let filas = lista.len().div_ceil(cols);
                        let mut rejilla = ui.new_child(UiBuilder::new().id_salt("rejilla_emojis").max_rect(rg));
                        rejilla.spacing_mut().item_spacing = Vec2::ZERO;
                        egui::ScrollArea::vertical()
                            .id_salt(("rejilla_emojis", app.emoji_categoria, buscando))
                            .auto_shrink([false, false])
                            .show_rows(&mut rejilla, celda, filas, |ui, rango| {
                                for f in rango {
                                    let (fila, _) = ui.allocate_exact_size(vec2(ui.available_width(), celda), Sense::hover());
                                    for c in 0..cols {
                                        let k = f * cols + c;
                                        let Some(e) = lista.get(k).copied() else { break };
                                        let cr = Rect::from_min_size(pos2(fila.left() + c as f32 * celda, fila.top()), Vec2::splat(celda));
                                        let resp = ui
                                            .interact(cr, Id::new(("emoji", k)), Sense::click())
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        if resp.hovered() {
                                            ui.painter().rect_filled(cr.shrink(2.0), 8.0, HOVER());
                                        }
                                        ui.painter().text(cr.center(), Align2::CENTER_CENTER, e, fuente(28.0), Color32::WHITE);
                                        if resp.clicked() {
                                            elegido = Some(e);
                                        }
                                    }
                                }
                            });
                    }

                    }

                    // Pestañas inferiores (emoji / GIF / sticker).
                    if reaccion.is_none() {
                        let rs = Rect::from_center_size(pos2(r.center().x, r.bottom() - 27.0), vec2(210.0, 34.0));
                        let seg = rs.width() / 3.0;
                        p.rect_filled(rs, 17.0, FONDO_RIEL());
                        for k in 0..3u8 {
                            let sk = Rect::from_min_size(pos2(rs.left() + seg * k as f32, rs.top()), vec2(seg, rs.height()));
                            let resp = ui
                                .interact(sk, Id::new(("pestana_inferior", k)), Sense::click())
                                .on_hover_text(["Emojis", "GIF", "Stickers"][k as usize])
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let radio = match k {
                                0 => CornerRadius { nw: 16, sw: 16, ne: 0, se: 0 },
                                2 => CornerRadius { nw: 0, sw: 0, ne: 16, se: 16 },
                                _ => CornerRadius::ZERO,
                            };
                            if modo == k || resp.hovered() {
                                p.rect_filled(sk.shrink(1.0), radio, HOVER());
                            }
                            let color = if modo == k { TEXTO() } else { GRIS_ICONO() };
                            match k {
                                0 => iconos::emoji(&p, sk.center(), 20.0, color),
                                1 => {
                                    p.text(sk.center(), Align2::CENTER_CENTER, "GIF", negrita(12.0), color);
                                }
                                _ => iconos::sticker(&p, sk.center(), 20.0, color),
                            }
                            if resp.clicked() {
                                modo = k;
                            }
                        }
                        p.rect_stroke(rs, 17.0, Stroke::new(1.0, super::BORDE()), StrokeKind::Inside);
                        for k in 1..3 {
                            p.vline(rs.left() + seg * k as f32, rs.y_range(), Stroke::new(1.0, super::BORDE()));
                        }
                    }
                });
        });

    if reaccion.is_none() {
        ctx.data_mut(|m| m.insert_temp(id_modo, modo));
    }
    if let Some((origen, md)) = sticker_elegido {
        app.enviar(Comando::EnviarSticker { chat: d.id.clone(), media: md, origen });
        app.panel_emojis = false;
        app.ir_al_final = true;
    }
    if let Some(e) = elegido {
        match reaccion.as_deref().and_then(|id| d.buscar(id)) {
            Some(m) => {
                reaccionar(app, &d.id, &d.yo, m, e);
                app.panel_emojis = false;
                guardar(ctx, id_reaccion(), None::<String>);
            }
            None => app.entrada.push_str(e),
        }
    }
    // Clic fuera (salvo en la barra de escribir) cierra el panel.
    if presion_fuera(ctx, &[area.response.rect, pildora_r]) {
        app.panel_emojis = false;
        guardar(ctx, id_reaccion(), None::<String>);
    }
}

// ---------------------------------------------------------------------------
// Menú ⌄ de un mensaje (3.7) con la barra de reacciones
// ---------------------------------------------------------------------------

/// Opciones del menú de un mensaje.
#[derive(Clone, Copy, Debug, PartialEq)]
enum OpMsg {
    Info,
    Responder,
    Copiar,
    Editar,
    Reaccionar,
    Reenviar,
    AbrirCon,
    Fijar,
    MetaAi,
    Destacar(bool),
    FavoritoSticker,
    CopiarSticker,
    Seleccionar,
    Reportar,
    Eliminar,
}

/// Opciones según el tipo de mensaje (None = separador), con los textos de WhatsApp Web.
fn opciones_menu(m: &Mensaje, fijado: bool, ahora: i64) -> Vec<Option<(OpMsg, &'static str, Icono)>> {
    let mut v: Vec<Option<(OpMsg, &'static str, Icono)>> = Vec::new();
    if m.eliminado {
        v.push(Some((OpMsg::Seleccionar, "Seleccionar", iconos::seleccionar as Icono)));
        v.push(None);
        v.push(Some((OpMsg::Eliminar, "Eliminar", iconos::papelera as Icono)));
        return v;
    }
    let tipo = m.media.as_ref().map(|x| x.tipo);
    let sticker = tipo == Some(TipoMedia::Sticker);
    if m.de_mi {
        v.push(Some((OpMsg::Info, "Info. del mensaje", iconos::info as Icono)));
    }
    v.push(Some((OpMsg::Responder, "Responder", info_chat::ico_responder as Icono)));
    if !sticker && !m.texto.trim().is_empty() {
        v.push(Some((OpMsg::Copiar, "Copiar", info_chat::ico_copiar as Icono)));
    }
    if puede_editar(m, ahora) {
        v.push(Some((OpMsg::Editar, "Editar", iconos::lapiz as Icono)));
    }
    v.push(Some((OpMsg::Reaccionar, "Reaccionar", iconos::emoji as Icono)));
    v.push(Some((OpMsg::Reenviar, "Reenviar", info_chat::ico_reenviar as Icono)));
    if tipo == Some(TipoMedia::Imagen) {
        v.push(Some((OpMsg::CopiarSticker, "Copiar imagen", info_chat::ico_copiar as Icono)));
    }
    if tipo.is_some() && !sticker {
        v.push(Some((OpMsg::AbrirCon, "Abrir con otra aplicación", iconos::descarga as Icono)));
    }
    v.push(Some((OpMsg::Fijar, if fijado { "Desfijar" } else { "Fijar" }, iconos::fijar as Icono)));
    if !sticker {
        v.push(Some((OpMsg::MetaAi, "Pregúntale a Meta AI", iconos::meta_ai as Icono)));
    }
    if m.destacado {
        v.push(Some((OpMsg::Destacar(false), "No destacar", info_chat::ico_estrella as Icono)));
    } else {
        v.push(Some((OpMsg::Destacar(true), "Destacar", info_chat::ico_estrella_contorno as Icono)));
    }
    if sticker {
        v.push(Some((OpMsg::FavoritoSticker, "Añadir a Favoritos", info_chat::ico_corazon as Icono)));
        v.push(Some((OpMsg::CopiarSticker, "Copiar imagen del sticker", info_chat::ico_copiar as Icono)));
    }
    v.push(Some((OpMsg::Seleccionar, "Seleccionar", iconos::seleccionar as Icono)));
    v.push(None);
    if !m.de_mi {
        v.push(Some((OpMsg::Reportar, "Reportar", info_chat::ico_reportar as Icono)));
    }
    v.push(Some((OpMsg::Eliminar, "Eliminar", iconos::papelera as Icono)));
    v
}

fn menu_mensaje(app: &mut App, ctx: &egui::Context, d: &DatosChat) {
    let Some(mm) = leer::<Option<MenuMsg>>(ctx, id_menu_msg()).flatten() else { return };
    if mm.chat != d.id {
        cerrar_menu_msg(ctx);
        return;
    }
    let Some(m) = d.buscar(&mm.id) else {
        cerrar_menu_msg(ctx);
        return;
    };
    let opciones = if mm.solo_reacciones { Vec::new() } else { opciones_menu(m, d.fijados.iter().any(|f| f.0 == m.id), ahora_unix()) };
    let alto_menu: f32 = opciones.iter().map(|o| if o.is_some() { 40.0 } else { 9.0 }).sum::<f32>() + 16.0;
    let pantalla = ctx.content_rect();
    // Cerca del borde de abajo el menú se abre hacia arriba (y la barra de reacciones, debajo).
    let hacia_arriba = !opciones.is_empty() && mm.ancla.y + alto_menu > pantalla.bottom() - 8.0;
    let mia = mi_reaccion(m, &d.yo).map(|e| sin_vs(&e));
    let mut op: Option<OpMsg> = None;
    let mut emoji: Option<&'static str> = None;
    let mut mas = false;
    let mut dentro = vec![mm.origen];

    // Barra de reacciones rápidas: 👍 ❤️ 😂 😮 😢 🙏 y "+".
    if !m.eliminado {
        let (pivote, pos) = if mm.solo_reacciones {
            (Align2::CENTER_BOTTOM, pos2(mm.ancla.x, mm.origen.top() - 6.0))
        } else if hacia_arriba {
            (if mm.derecha { Align2::RIGHT_TOP } else { Align2::LEFT_TOP }, pos2(mm.ancla.x, mm.ancla.y + 4.0))
        } else {
            (if mm.derecha { Align2::RIGHT_BOTTOM } else { Align2::LEFT_BOTTOM }, pos2(mm.ancla.x, mm.origen.top() - 6.0))
        };
        let area = egui::Area::new(Id::new("conversacion_barra_reacciones"))
            .order(egui::Order::Foreground)
            .pivot(pivote)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(FONDO_RIEL())
                    .corner_radius(26)
                    .inner_margin(Margin::symmetric(6, 4))
                    .shadow(egui::Shadow { offset: [0, 4], blur: 18, spread: 0, color: Color32::from_black_alpha(120) })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                            for e in REACCIONES_RAPIDAS {
                                let (r, resp) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
                                let visible = sin_vs(e);
                                let elegido = mia.as_deref() == Some(visible.as_str());
                                if elegido {
                                    ui.painter().circle_filled(r.center(), 20.0, CAMPO());
                                } else if resp.hovered() {
                                    ui.painter().circle_filled(r.center(), 20.0, HOVER());
                                }
                                let tam = if resp.hovered() { 28.0 } else { 24.0 };
                                ui.painter().text(r.center(), Align2::CENTER_CENTER, visible, fuente(tam), Color32::WHITE);
                                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    emoji = Some(e);
                                }
                            }
                            let (r, resp) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
                            ui.painter().circle_filled(r.center(), 17.0, if resp.hovered() { HOVER() } else { CAMPO() });
                            iconos::mas(ui.painter(), r.center(), 20.0, GRIS_ICONO());
                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Más reacciones").clicked() {
                                mas = true;
                            }
                        });
                    });
            });
        dentro.push(area.response.rect);
    }

    // Menú de opciones.
    if !opciones.is_empty() {
        let (pivote, pos) = if hacia_arriba {
            (if mm.derecha { Align2::RIGHT_BOTTOM } else { Align2::LEFT_BOTTOM }, pos2(mm.ancla.x, mm.origen.top() - 6.0))
        } else {
            (if mm.derecha { Align2::RIGHT_TOP } else { Align2::LEFT_TOP }, mm.ancla)
        };
        let area = egui::Area::new(Id::new("conversacion_menu_mensaje"))
            .order(egui::Order::Foreground)
            .pivot(pivote)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                marco_flotante().show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    for o in &opciones {
                        match o {
                            Some((o2, texto, ico)) => {
                                if fila_menu(ui, 230.0, Some((*ico, GRIS_ICONO())), texto, TEXTO()).clicked() {
                                    op = Some(*o2);
                                }
                            }
                            None => separador_menu(ui, 230.0),
                        }
                    }
                });
            });
        dentro.push(area.response.rect);
    }

    let desplazado = ctx.input(|i| i.smooth_scroll_delta.y != 0.0);
    if let Some(e) = emoji {
        cerrar_menu_msg(ctx);
        reaccionar(app, &d.id, &d.yo, m, e);
    } else if mas {
        // "+": el selector de emojis completo, en modo reacción.
        cerrar_menu_msg(ctx);
        guardar(ctx, id_reaccion(), Some(m.id.clone()));
        app.panel_emojis = true;
        app.menu_adjuntar = false;
    } else if let Some(o) = op {
        cerrar_menu_msg(ctx);
        aplicar_op_msg(app, ctx, d, m, o);
    } else if desplazado || presion_fuera(ctx, &dentro) {
        cerrar_menu_msg(ctx);
    }
}

fn aplicar_op_msg(app: &mut App, ctx: &egui::Context, d: &DatosChat, m: &Mensaje, op: OpMsg) {
    match op {
        OpMsg::Info => info_chat::abrir_panel(ctx, &d.id, PanelDer::InfoMensaje(m.id.clone())),
        OpMsg::Responder => responder_a(app, ctx, m),
        OpMsg::Copiar => ctx.copy_text(m.texto.clone()),
        OpMsg::Editar => empezar_edicion(app, ctx, &d.id, m),
        OpMsg::Reaccionar => {
            guardar(ctx, id_reaccion(), Some(m.id.clone()));
            app.panel_emojis = true;
            app.menu_adjuntar = false;
        }
        OpMsg::Reenviar => abrir_reenvio(ctx, &d.id, vec![m.id.clone()]),
        OpMsg::AbrirCon => {
            if let Some(md) = &m.media {
                abrir_media(app, m.id.clone(), md.clone());
            }
        }
        OpMsg::Fijar => {
            if d.fijados.iter().any(|f| f.0 == m.id) {
                app.enviar(Comando::FijarMensaje { chat: d.id.clone(), id: m.id.clone(), autor_jid: m.autor_jid.clone(), de_mi: m.de_mi, segundos: 0 });
            } else {
                super::grupos::fijar(&d.id, m);
            }
        }
        OpMsg::MetaAi => avisar(app, "Meta AI no está disponible en este cliente"),
        OpMsg::Destacar(v) => app.enviar(Comando::Destacar {
            chat: d.id.clone(),
            id: m.id.clone(),
            autor_jid: m.autor_jid.clone(),
            de_mi: m.de_mi,
            destacar: v,
        }),
        OpMsg::FavoritoSticker => avisar(app, "Los stickers favoritos todavía no están disponibles en este cliente"),
        OpMsg::CopiarSticker => {
            if let Some(md) = &m.media {
                copiar_imagen(app, ctx, &m.id, md);
            }
        }
        OpMsg::Seleccionar => {
            terminar_edicion(app, ctx);
            app.respondiendo = None;
            app.panel_emojis = false;
            app.menu_adjuntar = false;
            guardar(ctx, id_seleccion(), Some(Seleccion { chat: d.id.clone(), ids: vec![m.id.clone()] }));
        }
        OpMsg::Reportar => avisar(app, "Reportar no está disponible en este cliente"),
        OpMsg::Eliminar => pedir_confirmacion(
            ctx,
            Confirmacion::EliminarMensajes {
                chat: d.id.clone(),
                mensajes: vec![ref_de(m)],
                para_todos: puede_para_todos(m, ahora_unix()),
            },
        ),
    }
}

/// Abre o cierra el panel "Info." del chat (atajo Alt+I).
pub(super) fn alternar_info(ctx: &egui::Context, chat: &str) {
    if info_chat::panel_abierto(ctx, chat).is_some() {
        info_chat::cerrar_panel(ctx);
    } else {
        info_chat::abrir_panel(ctx, chat, if chat.ends_with("@g.us") { PanelDer::InfoGrupo } else { PanelDer::InfoContacto });
    }
}

/// Empieza a editar si todavía se puede (mío, de texto y reciente).
pub(super) fn editar_mensaje(app: &mut App, ctx: &egui::Context, chat: &str, m: &Mensaje) -> bool {
    let puede = puede_editar(m, ahora_unix());
    if puede {
        empezar_edicion(app, ctx, chat, m);
    }
    puede
}

/// Empieza a grabar un mensaje de voz en este chat.
pub(super) fn empezar_grabacion(app: &mut App, ctx: &egui::Context, chat: &str) {
    if crate::grabadora::grabando() {
        return;
    }
    // Que no se grabe lo que esté sonando.
    if let Some(r) = app.reproductor.take() {
        r.jugador.stop();
    }
    match crate::grabadora::empezar() {
        Ok(()) => {
            guardar(ctx, id_grabacion_chat(), chat.to_string());
            app.menu_adjuntar = false;
            app.panel_emojis = false;
            dejar_de_escribir(app, ctx);
        }
        Err(err) => avisar(app, &err),
    }
}

/// Termina la grabación y la manda.
pub(super) fn enviar_grabacion(app: &mut App, chat: &str) {
    match crate::grabadora::terminar() {
        Some(g) => {
            let cita = app.respondiendo.take();
            app.enviar(Comando::EnviarNotaVoz { chat: chat.to_string(), ruta: g.ruta, segundos: g.segundos, ondas: g.ondas, cita });
            app.ir_al_final = true;
        }
        None => {
            let msg = crate::grabadora::error().unwrap_or_else(|| "El mensaje de voz es demasiado corto".to_string());
            avisar(app, &msg);
        }
    }
}

/// Empieza a responder a un mensaje (cita en la barra de escribir y foco en la caja).
pub(super) fn responder_a(app: &mut App, ctx: &egui::Context, m: &Mensaje) {
    terminar_edicion(app, ctx);
    app.respondiendo = Some(cita_de(m));
    app.menu_adjuntar = false;
    ctx.memory_mut(|mem| mem.request_focus(Id::new("entrada_mensaje")));
}

/// Copia al portapapeles una foto o sticker ya descargado en la caché.
pub(super) fn copiar_imagen(app: &App, ctx: &egui::Context, id: &str, md: &Media) {
    let ruta = crate::media::ruta_cache(id, md);
    let imagen = std::fs::read(&ruta).ok().and_then(|b| image::load_from_memory(&b).ok());
    match imagen {
        Some(img) => {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            ctx.copy_image(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw()));
            avisar(app, "Imagen copiada");
        }
        None => avisar(app, "La imagen todavía no se ha descargado"),
    }
}

// ---------------------------------------------------------------------------
// Diálogo "Reenviar mensaje a"
// ---------------------------------------------------------------------------

fn dialogo_reenviar(app: &mut App, ctx: &egui::Context) {
    let Some(mut rv) = leer::<Option<Reenvio>>(ctx, id_reenvio()).flatten() else { return };
    let chats: Vec<(String, String)> = {
        let e = app.estado.lock().unwrap();
        e.chats_ordenados().iter().map(|c| (c.id.clone(), e.nombre_de(&c.id))).collect()
    };
    let pantalla = ctx.content_rect();
    let mut cerrar = capas::esc(ctx, capas::DIALOGO);
    let mut enviar = false;

    egui::Area::new(Id::new("conversacion_modal_reenviar"))
        .order(egui::Order::Foreground)
        .fixed_pos(pantalla.min)
        .show(ctx, |ui| {
            let (rect, fondo) = ui.allocate_exact_size(pantalla.size(), Sense::click());
            let p = ui.painter().clone();
            p.rect_filled(rect, 0.0, Color32::from_black_alpha(150));
            let ancho = 440.0_f32.min(rect.width() - 40.0).max(280.0);
            let alto = (rect.height() - 80.0).clamp(300.0, 640.0);
            let caja = Rect::from_center_size(rect.center(), vec2(ancho, alto));
            let _bloqueo = ui.interact(caja, ui.id().with("reenviar_caja"), Sense::click());
            if fondo.clicked() {
                cerrar = true;
            }
            p.rect_filled(caja, 16.0, FONDO_RIEL());

            // Cabecera.
            let cy = caja.top() + 32.0;
            let x = boton_icono(ui, pos2(caja.left() + 32.0, cy), 18.0, "cerrar_reenviar", |p, c, col| {
                iconos::cerrar(p, c, 22.0, col)
            });
            if x.on_hover_text("Cerrar").clicked() {
                cerrar = true;
            }
            p.text(pos2(caja.left() + 62.0, cy), Align2::LEFT_CENTER, "Reenviar mensaje a", fuente(17.0), TEXTO());

            // Buscador.
            let rb = Rect::from_min_size(pos2(caja.left() + 20.0, caja.top() + 60.0), vec2(caja.width() - 40.0, 38.0));
            buscador(ui, rb, &mut rv.busqueda, "Buscar", "buscar_reenviar");
            let filtro = super::sin_tildes(&rv.busqueda.trim());

            // Lista de chats con casillas.
            let pie = Rect::from_min_max(pos2(caja.left(), caja.bottom() - 72.0), caja.max);
            let lista = Rect::from_min_max(pos2(caja.left(), rb.bottom() + 10.0), pos2(caja.right(), pie.top()));
            let mut hijo = ui.new_child(
                UiBuilder::new().id_salt("lista_reenviar").max_rect(lista).layout(Layout::top_down(Align::Min)),
            );
            egui::ScrollArea::vertical().id_salt("scroll_reenviar").auto_shrink([false, false]).show(&mut hijo, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let (rt, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
                ui.painter().text(pos2(rt.left() + 26.0, rt.center().y), Align2::LEFT_CENTER, "Chats recientes", fuente(14.0), VERDE());
                let mut alguno = false;
                for (jid, nombre) in &chats {
                    if !filtro.is_empty() && !super::sin_tildes(&nombre).contains(&filtro) {
                        continue;
                    }
                    alguno = true;
                    let (fr, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::click());
                    if !ui.is_rect_visible(fr) {
                        continue;
                    }
                    if resp.hovered() {
                        ui.painter().rect_filled(fr, 0.0, HOVER());
                    }
                    let marcado = rv.destinos.iter().any(|x| x == jid);
                    casilla(ui.painter(), pos2(fr.left() + 30.0, fr.center().y), marcado);
                    app.dibujar_avatar(ui, pos2(fr.left() + 76.0, fr.center().y), 22.0, jid);
                    pintar_linea(ui, pos2(fr.left() + 110.0, fr.center().y - 10.0), nombre, fuente(15.5), TEXTO(), fr.width() - 130.0);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        if marcado {
                            rv.destinos.retain(|x| x != jid);
                        } else {
                            rv.destinos.push(jid.clone());
                        }
                    }
                }
                if !alguno {
                    ui.add_space(30.0);
                    let (rn, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                    ui.painter().text(rn.center(), Align2::CENTER_CENTER, "No se encontraron chats", fuente(14.0), GRIS());
                }
            });

            // Pie: destinatarios elegidos y botón de enviar.
            p.hline(pie.x_range(), pie.top(), Stroke::new(1.0, DIVISOR()));
            if !rv.destinos.is_empty() {
                let nombres = rv
                    .destinos
                    .iter()
                    .map(|j| chats.iter().find(|c| c.0 == *j).map(|c| c.1.clone()).unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join(", ");
                pintar_linea(ui, pos2(pie.left() + 24.0, pie.center().y - 10.0), &nombres, fuente(14.5), GRIS(), pie.width() - 110.0);
                let c = pos2(pie.right() - 46.0, pie.center().y);
                let b = ui
                    .interact(Rect::from_center_size(c, Vec2::splat(52.0)), ui.id().with("enviar_reenvio"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Enviar");
                p.circle_filled(c, 26.0, if b.hovered() { Color32::from_rgb(0x21, 0xe0, 0x7c) } else { VERDE() });
                iconos::enviar(&p, c, 22.0, FONDO());
                if b.clicked() {
                    enviar = true;
                }
            }
        });

    if enviar {
        for id in &rv.ids {
            app.enviar(Comando::Reenviar { chat: rv.chat.clone(), id: id.clone(), destinos: rv.destinos.clone() });
        }
        avisar(app, if rv.ids.len() == 1 { "Reenviando mensaje…" } else { "Reenviando mensajes…" });
        guardar(ctx, id_reenvio(), None::<Reenvio>);
    } else if cerrar {
        guardar(ctx, id_reenvio(), None::<Reenvio>);
    } else {
        guardar(ctx, id_reenvio(), Some(rv));
    }
}

// ---------------------------------------------------------------------------
// Diálogos de confirmación
// ---------------------------------------------------------------------------

fn dialogo_confirmacion(app: &mut App, ctx: &egui::Context) {
    let Some(c) = confirmacion_pendiente(ctx) else { return };
    let (titulo, cuerpo, boton, peligro): (String, String, String, bool) = match &c {
        Confirmacion::Vaciar { .. } => (
            "¿Vaciar este chat?".into(),
            "Se eliminarán todos los mensajes de este chat.".into(),
            "Vaciar chat".into(),
            true,
        ),
        Confirmacion::EliminarChat { .. } => (
            "¿Eliminar este chat?".into(),
            "Los mensajes se eliminarán de este dispositivo.".into(),
            "Eliminar chat".into(),
            true,
        ),
        Confirmacion::Bloquear { nombre, bloquear: true, .. } => (
            format!("¿Bloquear a {nombre}?"),
            "Los contactos bloqueados no podrán llamarte ni enviarte mensajes.".into(),
            "Bloquear".into(),
            true,
        ),
        Confirmacion::Bloquear { nombre, .. } => (format!("¿Desbloquear a {nombre}?"), String::new(), "Desbloquear".into(), false),
        Confirmacion::SalirGrupo { nombre, .. } => (
            format!("¿Salir del grupo \"{nombre}\"?"),
            "Solo los admins del grupo recibirán una notificación de que saliste del grupo.".into(),
            "Salir del grupo".into(),
            true,
        ),
        Confirmacion::EliminarMensajes { mensajes, .. } => {
            let t = if mensajes.len() == 1 { "¿Eliminar mensaje?".to_string() } else { format!("¿Eliminar {} mensajes?", mensajes.len()) };
            (t, String::new(), String::new(), true)
        }
    };
    // "Eliminar mensaje": botones en columna, a la derecha (como WhatsApp Web).
    let columna: Vec<(u8, &str)> = match &c {
        Confirmacion::EliminarMensajes { para_todos, .. } => {
            let mut v = Vec::new();
            if *para_todos {
                v.push((2u8, "Eliminar para todos"));
            }
            v.push((3u8, "Eliminar para mí"));
            v.push((0u8, "Cancelar"));
            v
        }
        _ => Vec::new(),
    };

    let mut decision: Option<u8> = None;
    if capas::esc(ctx, capas::CONFIRMAR) {
        decision = Some(0);
    }
    let pantalla = ctx.content_rect();
    egui::Area::new(Id::new("conversacion_modal_confirmar"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pantalla.min)
        .show(ctx, |ui| {
            let (rect, fondo) = ui.allocate_exact_size(pantalla.size(), Sense::click());
            let p = ui.painter().clone();
            p.rect_filled(rect, 0.0, Color32::from_black_alpha(150));
            let ancho = 460.0_f32.min(rect.width() - 32.0).max(260.0);
            let g_tit = p.layout(titulo.clone(), fuente(20.0), TEXTO(), ancho - 56.0);
            let g_cuerpo = (!cuerpo.is_empty()).then(|| p.layout(cuerpo.clone(), fuente(14.5), GRIS(), ancho - 56.0));
            let alto_botones = if columna.is_empty() { 40.0 } else { columna.len() as f32 * 52.0 - 12.0 };
            let alto = 28.0 + g_tit.size().y + g_cuerpo.as_ref().map(|g| g.size().y + 14.0).unwrap_or(0.0) + 32.0 + alto_botones + 24.0;
            let caja = Rect::from_center_size(rect.center(), vec2(ancho, alto));
            let _bloqueo = ui.interact(caja, ui.id().with("modal_caja"), Sense::click());
            if fondo.clicked() {
                decision = Some(0);
            }
            p.rect_filled(caja, 16.0, FONDO_RIEL());
            let mut y = caja.top() + 28.0;
            let alto_tit = g_tit.size().y;
            p.galley(pos2(caja.left() + 28.0, y), g_tit, TEXTO());
            y += alto_tit + 14.0;
            if let Some(g) = g_cuerpo {
                p.galley(pos2(caja.left() + 28.0, y), g, GRIS());
            }

            if columna.is_empty() {
                let ancho_ok = (p.layout_no_wrap(boton.clone(), negrita(14.5), TEXTO()).size().x + 40.0).max(110.0);
                let b_ok = Rect::from_min_size(pos2(caja.right() - 24.0 - ancho_ok, caja.bottom() - 24.0 - 40.0), vec2(ancho_ok, 40.0));
                let b_cancelar = Rect::from_min_size(pos2(b_ok.left() - 12.0 - 110.0, b_ok.top()), vec2(110.0, 40.0));
                if pildora(ui, b_cancelar, "modal_cancelar", FONDO_RIEL(), "Cancelar", VERDE(), Some(super::BORDE())).clicked() {
                    decision = Some(0);
                }
                if pildora(ui, b_ok, "modal_aceptar", if peligro { ROJO() } else { VERDE() }, &boton, FONDO(), None).clicked() {
                    decision = Some(1);
                }
            } else {
                let ancho_b = columna
                    .iter()
                    .map(|(_, t)| p.layout_no_wrap(t.to_string(), negrita(14.5), VERDE()).size().x + 44.0)
                    .fold(150.0_f32, f32::max);
                let mut yb = caja.bottom() - 24.0 - alto_botones;
                for (k, t) in &columna {
                    let rb = Rect::from_min_size(pos2(caja.right() - 24.0 - ancho_b, yb), vec2(ancho_b, 40.0));
                    if pildora(ui, rb, ("modal_eliminar", *k), FONDO_RIEL(), t, VERDE(), Some(super::BORDE())).clicked() {
                        decision = Some(*k);
                    }
                    yb += 52.0;
                }
            }
        });

    let Some(dec) = decision else { return };
    guardar(ctx, id_confirmacion(), None::<Confirmacion>);
    if dec == 0 {
        return;
    }
    match c {
        Confirmacion::Vaciar { chat } => app.enviar(Comando::VaciarChat { chat }),
        Confirmacion::EliminarChat { chat } => {
            let abierto = app.estado.lock().unwrap().abierto.clone();
            if abierto.as_deref() == Some(chat.as_str()) {
                cerrar_chat(app, ctx);
            }
            app.enviar(Comando::EliminarChat { chat });
        }
        Confirmacion::Bloquear { jid, bloquear, .. } => {
            // En pantalla al instante; la conexión lo confirma con el servidor.
            {
                let mut e = app.estado.lock().unwrap();
                let n = e.normalizar(&jid);
                e.bloqueados.retain(|b| *b != n);
                if bloquear {
                    e.bloqueados.push(n.clone());
                }
                e.info_contactos.entry(n).or_default().bloqueado = bloquear;
            }
            app.enviar(Comando::Bloquear { jid, bloquear });
        }
        Confirmacion::SalirGrupo { jid, .. } => app.enviar(Comando::SalirGrupo { jid }),
        Confirmacion::EliminarMensajes { chat, mensajes, .. } => {
            for r in mensajes {
                app.enviar(Comando::EliminarMensaje {
                    chat: chat.clone(),
                    id: r.id,
                    autor_jid: r.autor_jid,
                    de_mi: r.de_mi,
                    para_todos: dec == 2,
                });
            }
            salir_seleccion(ctx);
        }
    }
}

// ---------------------------------------------------------------------------
// Visor a pantalla completa (fotos, videos y documentos: `visor.rs`)
// ---------------------------------------------------------------------------

/// Visor a pantalla completa de fotos, videos y documentos (ver `visor.rs`).
pub fn visor_imagen(app: &mut App, ctx: &egui::Context) {
    super::visor::visor(app, ctx);
}

// ---------------------------------------------------------------------------
// Fondo con garabatos (doodles) procedurales
// ---------------------------------------------------------------------------

/// Generador pseudoaleatorio xorshift: devuelve un valor en [0, 1).
fn azar(s: &mut u32) -> f32 {
    *s ^= *s << 13;
    *s ^= *s >> 17;
    *s ^= *s << 5;
    (*s % 10_000) as f32 / 10_000.0
}

fn hash(s: &str) -> u32 {
    s.bytes().fold(2_166_136_261u32, |a, b| (a ^ b as u32).wrapping_mul(16_777_619))
}

/// Puntos de un arco (en unidades de la forma; ángulos en grados, y hacia abajo).
fn arco(c: (f32, f32), r: f32, a0: f32, a1: f32, n: usize) -> Vec<Vec2> {
    (0..=n)
        .map(|k| {
            let a = (a0 + (a1 - a0) * k as f32 / n as f32).to_radians();
            vec2(c.0 + a.cos() * r, c.1 + a.sin() * r)
        })
        .collect()
}

/// Rellena `r` con mosaicos de 260 px con formas en contorno; solo los visibles.
fn fondo_garabatos(p: &Painter, r: Rect, color: Color32) {
    const LADO: f32 = 260.0;
    const CELDAS: usize = 4;
    let vis = p.clip_rect().intersect(r);
    if !vis.is_positive() {
        return;
    }
    let trazo = Stroke::new(1.3, color);
    let tx0 = ((vis.left() - r.left()) / LADO).floor() as i32;
    let tx1 = ((vis.right() - r.left()) / LADO).ceil() as i32;
    let ty0 = ((vis.top() - r.top()) / LADO).floor() as i32;
    let ty1 = ((vis.bottom() - r.top()) / LADO).ceil() as i32;
    let celda = LADO / CELDAS as f32;
    for ty in ty0..ty1 {
        for tx in tx0..tx1 {
            let origen = r.min + vec2(tx as f32 * LADO, ty as f32 * LADO);
            // Semilla determinista por mosaico (el patrón se repite cada 3x3 mosaicos).
            let mut s = ((tx.rem_euclid(3) as u32).wrapping_mul(73_856_093) ^ (ty.rem_euclid(3) as u32).wrapping_mul(19_349_663)) | 1;
            for _ in 0..3 {
                azar(&mut s);
            }
            for gy in 0..CELDAS {
                for gx in 0..CELDAS {
                    let c = origen
                        + vec2(
                            (gx as f32 + 0.5) * celda + (azar(&mut s) - 0.5) * 26.0,
                            (gy as f32 + 0.5) * celda + (azar(&mut s) - 0.5) * 26.0,
                        );
                    let tam = 8.0 + azar(&mut s) * 7.0;
                    let ang = azar(&mut s) * TAU;
                    let tipo = (azar(&mut s) * 13.0) as u32;
                    if vis.expand(tam * 1.5).contains(c) {
                        forma(p, tipo, c, tam, ang, trazo);
                    }
                }
            }
        }
    }
}

/// Dibuja una forma (círculo, estrella, corazón, rayo, nube…) centrada en `c`.
fn forma(p: &Painter, tipo: u32, c: Pos2, t: f32, ang: f32, s: Stroke) {
    let (sn, cs) = ang.sin_cos();
    let tf = |v: Vec2| c + vec2(v.x * cs - v.y * sn, v.x * sn + v.y * cs) * t;
    let mapa = |v: Vec<Vec2>| v.into_iter().map(tf).collect::<Vec<Pos2>>();
    let lista = |v: &[(f32, f32)]| v.iter().map(|&(x, y)| tf(vec2(x, y))).collect::<Vec<Pos2>>();
    match tipo {
        // Círculo.
        0 => {
            p.circle_stroke(c, t * 0.7, s);
        }
        // Estrella de cinco puntas.
        1 => {
            let v = (0..10)
                .map(|k| {
                    let a = k as f32 * TAU / 10.0 - TAU / 4.0;
                    let rr = if k % 2 == 0 { 1.0 } else { 0.45 };
                    vec2(a.cos() * rr, a.sin() * rr)
                })
                .collect();
            p.add(Shape::closed_line(mapa(v), s));
        }
        // Corazón.
        2 => {
            let v = (0..28)
                .map(|k| {
                    let u = k as f32 / 28.0 * TAU;
                    let x = 16.0 * u.sin().powi(3);
                    let y = -(13.0 * u.cos() - 5.0 * (2.0 * u).cos() - 2.0 * (3.0 * u).cos() - (4.0 * u).cos());
                    vec2(x, y) / 16.0
                })
                .collect();
            p.add(Shape::closed_line(mapa(v), s));
        }
        // Rayo.
        3 => {
            let v = lista(&[(0.15, -1.0), (-0.45, 0.1), (-0.02, 0.1), (-0.2, 1.0), (0.45, -0.15), (0.03, -0.15)]);
            p.add(Shape::closed_line(v, s));
        }
        // Nube.
        4 => {
            let mut v = arco((-0.5, 0.15), 0.4, 90.0, 300.0, 8);
            v.extend(arco((0.0, -0.1), 0.5, 200.0, 340.0, 8));
            v.extend(arco((0.5, 0.15), 0.4, 240.0, 450.0, 8));
            p.add(Shape::closed_line(mapa(v), s));
        }
        // Luna creciente.
        5 => {
            let mut v = arco((0.0, 0.0), 1.0, 50.0, 310.0, 16);
            v.extend(arco((0.5, 0.0), 0.78, 280.0, 80.0, 14));
            p.add(Shape::closed_line(mapa(v), s));
        }
        // Nota musical.
        6 => {
            p.circle_stroke(tf(vec2(-0.3, 0.6)), t * 0.3, s);
            p.add(Shape::line(lista(&[(0.0, 0.6), (0.0, -0.9), (0.5, -0.6)]), s));
        }
        // Gota.
        7 => {
            let mut v = vec![vec2(0.0, -1.0)];
            v.extend(arco((0.0, 0.3), 0.6, -40.0, 220.0, 14));
            p.add(Shape::closed_line(mapa(v), s));
        }
        // Espiral.
        8 => {
            let v = (0..36)
                .map(|k| {
                    let u = k as f32 / 35.0;
                    let a = u * 2.0 * TAU;
                    let rr = 0.1 + 0.9 * u;
                    vec2(a.cos() * rr, a.sin() * rr)
                })
                .collect();
            p.add(Shape::line(mapa(v), s));
        }
        // Carita sonriente.
        9 => {
            p.circle_stroke(c, t, s);
            p.add(Shape::line(mapa(arco((0.0, 0.05), 0.55, 20.0, 160.0, 10)), s));
            p.circle_filled(tf(vec2(-0.35, -0.3)), t * 0.1, s.color);
            p.circle_filled(tf(vec2(0.35, -0.3)), t * 0.1, s.color);
        }
        // Flor.
        10 => {
            p.circle_stroke(c, t * 0.25, s);
            for k in 0..5 {
                let a = k as f32 * TAU / 5.0;
                p.circle_stroke(tf(vec2(a.cos(), a.sin()) * 0.6), t * 0.32, s);
            }
        }
        // Burbuja de chat.
        11 => {
            let mut v = arco((0.0, -0.1), 0.9, 110.0, 430.0, 20);
            v.push(vec2(-0.55, 1.05));
            p.add(Shape::closed_line(mapa(v), s));
        }
        // Triángulo.
        _ => {
            p.add(Shape::closed_line(lista(&[(0.0, -1.0), (0.87, 0.5), (-0.87, 0.5)]), s));
        }
    }
}

/// Altavoz (con ondas, o tachado si `mudo`).
fn altavoz(p: &egui::Painter, c: Pos2, t: f32, color: Color32, mudo: bool) {
    let k = t / 24.0;
    let pt = |x: f32, y: f32| pos2(c.x + (x - 12.0) * k, c.y + (y - 12.0) * k);
    p.add(egui::Shape::convex_polygon(
        vec![pt(3.0, 9.0), pt(7.0, 9.0), pt(12.0, 4.5), pt(12.0, 19.5), pt(7.0, 15.0), pt(3.0, 15.0)],
        color,
        egui::Stroke::NONE,
    ));
    let s = egui::Stroke::new(1.8 * k.max(0.6), color);
    if mudo {
        p.line_segment([pt(15.0, 9.0), pt(21.0, 15.0)], s);
        p.line_segment([pt(21.0, 9.0), pt(15.0, 15.0)], s);
    } else {
        p.add(egui::Shape::line((0..=8).map(|i| { let a = -0.9 + 1.8 * i as f32 / 8.0; pt(12.0 + 4.5 * a.cos(), 12.0 + 4.5 * a.sin()) }).collect(), s));
        p.add(egui::Shape::line((0..=8).map(|i| { let a = -0.9 + 1.8 * i as f32 / 8.0; pt(12.0 + 8.0 * a.cos(), 12.0 + 8.0 * a.sin()) }).collect(), s));
    }
}

/// Panel de stickers: pestañas "Recientes" y "Favoritos", botón "Crear" y rejilla.
/// Devuelve el sticker elegido (id de origen para la caché, media).
fn rejilla_stickers(app: &mut App, ui: &mut Ui, r: Rect) -> Option<(String, Media)> {
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    let id_tab = Id::new("stickers_pestana");
    let mut tab: u8 = ctx.data(|m| m.get_temp(id_tab).unwrap_or(0));

    // Pestañas de arriba: reloj (recientes) y estrella (favoritos).
    let iconos_tab: [(&str, fn(&Painter, Pos2, f32, Color32)); 2] =
        [("Recientes", icono_reloj), ("Favoritos", info_chat::ico_estrella_contorno)];
    for (k, (nombre, ico)) in iconos_tab.iter().enumerate() {
        let c = pos2(r.left() + 36.0 + k as f32 * 62.0, r.top() + 26.0);
        let rt = Rect::from_center_size(c, vec2(54.0, 44.0));
        let resp = ui
            .interact(rt, Id::new(("tab_sticker", k)), Sense::click())
            .on_hover_text(*nombre)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let activa = tab as usize == k;
        if resp.hovered() {
            p.circle_filled(c, 18.0, HOVER());
        }
        ico(&p, c, 22.0, if activa || resp.hovered() { TEXTO() } else { GRIS_ICONO() });
        if activa {
            p.rect_filled(Rect::from_center_size(pos2(c.x, r.top() + 49.0), vec2(28.0, 3.0)), 1.5, VERDE());
        }
        if resp.clicked() {
            tab = k as u8;
        }
    }
    ctx.data_mut(|m| m.insert_temp(id_tab, tab));
    p.hline(r.x_range(), r.top() + 52.0, Stroke::new(1.0, DIVISOR()));

    let lista: Vec<(String, Media)> = {
        let e = app.estado.lock().unwrap();
        if tab == 0 {
            e.stickers_recientes(60)
        } else {
            e.datos
                .stickers_favoritos
                .iter()
                .map(|f| (format!("fav-{}", f.media.file_sha256.get(..24).unwrap_or(&f.hash)), f.media.clone()))
                .collect()
        }
    };
    let titulo = if tab == 0 { "Recientes" } else { "Favoritos" };
    p.text(pos2(r.left() + 18.0, r.top() + 70.0), Align2::LEFT_CENTER, titulo, fuente(14.0), GRIS());

    let rg = Rect::from_min_max(pos2(r.left() + 10.0, r.top() + 86.0), pos2(r.right() - 6.0, r.bottom() - 54.0));
    let celda = 104.0_f32;
    let cols = ((rg.width() - 10.0) / celda).floor().max(1.0) as usize;
    // En "Recientes" el primer hueco es el botón "Crear".
    let extra = usize::from(tab == 0);
    let total = lista.len() + extra;
    if lista.is_empty() && tab == 1 {
        p.text(rg.center_top() + vec2(0.0, 50.0), Align2::CENTER_CENTER, "Aún no tienes stickers favoritos", fuente(14.0), GRIS());
        return None;
    }
    let filas = total.div_ceil(cols);
    let mut elegido = None;
    let conectado = app.estado.lock().unwrap().fase == crate::estado::Fase::Conectado;
    let mut rejilla = ui.new_child(UiBuilder::new().id_salt(("rejilla_stickers", tab)).max_rect(rg));
    rejilla.spacing_mut().item_spacing = Vec2::ZERO;
    egui::ScrollArea::vertical()
        .id_salt(("scroll_stickers", tab))
        .auto_shrink([false, false])
        .show_rows(&mut rejilla, celda, filas, |ui, rango| {
            for f in rango {
                let (fila, _) = ui.allocate_exact_size(vec2(ui.available_width(), celda), Sense::hover());
                for c in 0..cols {
                    let k = f * cols + c;
                    if k >= total {
                        break;
                    }
                    let cr = Rect::from_min_size(pos2(fila.left() + c as f32 * celda, fila.top()), Vec2::splat(celda)).shrink(6.0);
                    let resp = ui.interact(cr, Id::new(("sticker_celda", tab, k)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let pp = ui.painter();
                    if resp.hovered() {
                        pp.rect_filled(cr, 10.0, HOVER());
                    }
                    if extra == 1 && k == 0 {
                        // Botón "Crear".
                        pp.rect_stroke(cr.shrink(8.0), 12.0, Stroke::new(1.0, super::BORDE()), StrokeKind::Inside);
                        pp.text(cr.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, "+", fuente(26.0), TEXTO());
                        pp.text(cr.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, "Crear", fuente(12.0), GRIS());
                        if resp.clicked() {
                            let abierto = app.estado.lock().unwrap().abierto.clone();
                            if let Some(chat) = abierto {
                                super::adjuntar::elegir(&chat, super::adjuntar::Tipo::Sticker);
                                app.panel_emojis = false;
                            }
                        }
                        continue;
                    }
                    let (id, md) = &lista[k - extra];
                    let clave = format!("stk:{id}");
                    let visible = ui.is_rect_visible(cr);
                    let mut tex = app.tex(&clave);
                    if tex.is_none() && conectado {
                        tex = app.tex_remota(&clave, id, md, 320, visible);
                    }
                    match tex {
                        Some(t) => {
                            let s = tam_tex(&t);
                            let esc = (cr.width() / s.x).min(cr.height() / s.y);
                            let ri = Rect::from_center_size(cr.center(), s * esc);
                            egui::Image::new((t.id(), ri.size())).paint_at(ui, ri);
                        }
                        None => {
                            ui.painter().rect_filled(cr.shrink(10.0), 10.0, super::RELLENO());
                        }
                    }
                    if md.sonido.is_some() {
                        let cs = pos2(cr.right() - 12.0, cr.top() + 12.0);
                        ui.painter().circle_filled(cs, 10.0, Color32::from_black_alpha(140));
                        altavoz(ui.painter(), cs, 13.0, Color32::WHITE, false);
                    }
                    if resp.clicked() {
                        elegido = Some((id.clone(), md.clone()));
                    }
                }
            }
        });
    elegido
}

/// Reloj (pestaña "Recientes").
fn icono_reloj(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let s = Stroke::new((t / 12.0).max(1.4), color);
    p.circle_stroke(c, t * 0.42, s);
    p.line_segment([c, c + vec2(0.0, -t * 0.26)], s);
    p.line_segment([c, c + vec2(t * 0.18, t * 0.1)], s);
}

/// Lee texto del portapapeles del sistema.
pub fn texto_portapapeles() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok().filter(|t| !t.is_empty())
}

/// Menú del clic derecho en un campo de texto: Pegar, Copiar, Cortar, Seleccionar todo.
/// `id` es el id del TextEdit (para saber dónde está el cursor y qué hay seleccionado).
pub fn menu_pegar(resp: &egui::Response, texto: &mut String, id: Id) {
    let ctx = resp.ctx.clone();
    resp.context_menu(|ui| {
        ui.set_min_width(170.0);
        let estado = egui::text_edit::TextEditState::load(&ctx, id);
        let total = texto.chars().count();
        // Selección actual (en caracteres); sin estado = cursor al final.
        let (ini, fin) = estado
            .as_ref()
            .and_then(|s| s.cursor.char_range())
            .map(|r| {
                let (a, b) = (r.primary.index.0.min(total), r.secondary.index.0.min(total));
                (a.min(b), a.max(b))
            })
            .unwrap_or((total, total));
        let byte = |t: &str, c: usize| t.char_indices().nth(c).map(|(i, _)| i).unwrap_or(t.len());
        let seleccion: String = texto.chars().skip(ini).take(fin - ini).collect();
        let mut nuevo_cursor: Option<usize> = None;
        if ui.button("Pegar").clicked() {
            if let Some(p) = texto_portapapeles() {
                let p = p.replace("\r\n", "\n");
                let (bi, bf) = (byte(texto, ini), byte(texto, fin));
                texto.replace_range(bi..bf, &p);
                nuevo_cursor = Some(ini + p.chars().count());
            }
            ui.close();
        }
        if ui.add_enabled(!seleccion.is_empty(), egui::Button::new("Copiar")).clicked() {
            ctx.copy_text(seleccion.clone());
            ui.close();
        }
        if ui.add_enabled(!seleccion.is_empty(), egui::Button::new("Cortar")).clicked() {
            ctx.copy_text(seleccion.clone());
            let (bi, bf) = (byte(texto, ini), byte(texto, fin));
            texto.replace_range(bi..bf, "");
            nuevo_cursor = Some(ini);
            ui.close();
        }
        if ui.add_enabled(total > 0, egui::Button::new("Seleccionar todo")).clicked() {
            if let Some(mut s) = estado.clone() {
                s.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(total),
                )));
                s.store(&ctx, id);
            }
            ctx.memory_mut(|m| m.request_focus(id));
            ui.close();
        }
        if let Some(c) = nuevo_cursor {
            let mut s = estado.unwrap_or_default();
            s.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(c))));
            s.store(&ctx, id);
            ctx.memory_mut(|m| m.request_focus(id));
        }
    });
}
