//! Paneles laterales a la derecha de la conversación (como WhatsApp Web):
//! - "Buscar mensajes" (lupa), "Mensajes temporales" y "Estilo del chat" (con "Burbuja de chat" y "Fondo");
//! - "Info. del contacto" con sus sub-paneles (Archivos, enlaces y documentos; Mensajes destacados;
//!   Notificaciones; Chat limitado; Confirmar código de seguridad; Edita el contacto);
//! - "Info. del grupo" con "Permisos del grupo";
//! - "Info. del mensaje" (estado de envío de mis mensajes).
//!
//! Qué panel está abierto se guarda en la memoria de egui como una pila por chat:
//! "←" vuelve al panel anterior y "✕" cierra el panel. El estilo elegido para cada chat
//! y la duración de los mensajes temporales también viven en la memoria de egui.

use std::f32::consts::TAU;

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, FontId, Id, Layout, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    TextureHandle, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::conversacion::{Confirmacion, accion_chat, avisar, exportar_chat, ir_a_mensaje, pedir_confirmacion};
use super::{
    App, AZUL_VISTO, BURBUJA_MIA, BURBUJA_OTRO, CAMPO, CHIP_SEL, CHIP_SEL_TEXTO, DIVISOR, FONDO, FONDO_RIEL, GRIS,
    GRIS_ICONO, HORA_BURBUJA, HOVER, ROJO, TEXTO, VERDE, boton_icono, fecha_larga, fecha_local, fuente, hora_corta,
    hora_lista, iconos, negrita, pintar_linea, tamano,
};
use crate::conexion::{AccionChat, Comando};
use crate::estado::{EstiloGuardado, Estado, Fase, InfoGrupo, Media, Mensaje, TipoMedia};

/// Firma común de los iconos vectoriales.
type Icono = fn(&Painter, Pos2, f32, Color32);

const ALTO_CAB: f32 = 64.0;

const MESES: [&str; 12] = [
    "ENERO", "FEBRERO", "MARZO", "ABRIL", "MAYO", "JUNIO", "JULIO", "AGOSTO", "SEPTIEMBRE", "OCTUBRE", "NOVIEMBRE",
    "DICIEMBRE",
];

const TONOS: [&str; 12] = [
    "Predeterminado",
    "Ninguno (silencio)",
    "Revoloteo",
    "Ritmo",
    "Ondas",
    "Expedición",
    "Percusión",
    "Susurro",
    "Pulsación",
    "Praderas",
    "Burbujas",
    "Carnaval",
];

/// Duraciones de los mensajes temporales: (segundos, texto).
const DURACIONES: [(u32, &str); 4] = [(0, "Desactivados"), (86_400, "24 horas"), (604_800, "7 días"), (7_776_000, "90 días")];

// ---------------------------------------------------------------------------
// Qué panel está abierto (pila en la memoria de egui)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum PanelDer {
    Buscar,
    Temporales,
    Estilo,
    EstiloBurbuja,
    EstiloFondo,
    InfoContacto,
    EditarContacto,
    Archivos,
    Destacados,
    Notificaciones,
    ChatLimitado,
    Cifrado,
    InfoGrupo,
    Permisos,
    /// Info. del mensaje con este id.
    InfoMensaje(String),
}

#[derive(Clone, Default)]
struct Pila {
    chat: String,
    paneles: Vec<PanelDer>,
}

fn id_pila() -> Id {
    Id::new("pila_panel_derecho")
}

fn leer_pila(ctx: &egui::Context) -> Pila {
    ctx.data(|d| d.get_temp::<Pila>(id_pila())).unwrap_or_default()
}

fn guardar_pila(ctx: &egui::Context, p: Pila) {
    ctx.data_mut(|d| d.insert_temp(id_pila(), p));
}

/// Panel abierto ahora para este chat (el de arriba de la pila).
pub fn panel_abierto(ctx: &egui::Context, chat: &str) -> Option<PanelDer> {
    // Pruebas: WHATSAPP_PANEL=info|archivos|destacados|estilo|temporales abre ese panel al iniciar.
    static PRUEBA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if let Ok(v) = std::env::var("WHATSAPP_PANEL") {
        if !PRUEBA.swap(true, std::sync::atomic::Ordering::SeqCst) {
            let grupo = chat.ends_with("@g.us");
            let info = if grupo { PanelDer::InfoGrupo } else { PanelDer::InfoContacto };
            let mut paneles = vec![info];
            match v.as_str() {
                "archivos" => paneles.push(PanelDer::Archivos),
                "destacados" => paneles.push(PanelDer::Destacados),
                "estilo" => paneles = vec![PanelDer::Estilo],
                "temporales" => paneles = vec![PanelDer::Temporales],
                _ => {}
            }
            guardar_pila(ctx, Pila { chat: chat.to_string(), paneles });
        }
    }
    let p = leer_pila(ctx);
    if p.chat == chat { p.paneles.last().cloned() } else { None }
}

/// Abre un panel desde cero (cabecera, menú ⋮…): muestra "✕".
pub fn abrir_panel(ctx: &egui::Context, chat: &str, panel: PanelDer) {
    guardar_pila(ctx, Pila { chat: chat.to_string(), paneles: vec![panel] });
}

/// Abre un sub-panel encima del actual: muestra "←".
pub fn entrar_panel(ctx: &egui::Context, chat: &str, panel: PanelDer) {
    let mut p = leer_pila(ctx);
    if p.chat != chat {
        p = Pila { chat: chat.to_string(), paneles: Vec::new() };
    }
    p.paneles.push(panel);
    guardar_pila(ctx, p);
}

pub fn volver_panel(ctx: &egui::Context) {
    let mut p = leer_pila(ctx);
    p.paneles.pop();
    guardar_pila(ctx, p);
}

pub fn cerrar_panel(ctx: &egui::Context) {
    guardar_pila(ctx, Pila::default());
}

fn profundidad(ctx: &egui::Context) -> usize {
    leer_pila(ctx).paneles.len()
}

// ---------------------------------------------------------------------------
// Estilo del chat y mensajes temporales (memoria de egui)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EstiloChat {
    /// Color del fondo de la conversación.
    pub fondo: Color32,
    /// Color de mis burbujas.
    pub burbuja: Color32,
    /// Garabatos ("Dibujos de WhatsApp") sobre el fondo.
    pub dibujos: bool,
    /// Tarjeta de estilo elegida (None = personalizado).
    pub indice: Option<usize>,
}

impl Default for EstiloChat {
    fn default() -> Self {
        EstiloChat { fondo: FONDO(), burbuja: BURBUJA_MIA(), dibujos: true, indice: Some(0) }
    }
}

/// Estilos predefinidos: (nombre, fondo, burbuja).
const ESTILOS: [(&str, Color32, Color32); 20] = [
    ("Verde oscuro", Color32::from_rgb(0x16, 0x17, 0x17), Color32::from_rgb(0x14, 0x4d, 0x37)),
    ("Azul oscuro", Color32::from_rgb(0x0d, 0x14, 0x1c), Color32::from_rgb(0x1d, 0x4e, 0x7a)),
    ("Gris medio", Color32::from_rgb(0x1a, 0x1a, 0x1a), Color32::from_rgb(0x4a, 0x4a, 0x4a)),
    ("Azul marino oscuro", Color32::from_rgb(0x0b, 0x12, 0x20), Color32::from_rgb(0x1f, 0x3a, 0x68)),
    ("Morado oscuro", Color32::from_rgb(0x15, 0x10, 0x1c), Color32::from_rgb(0x4a, 0x2c, 0x6e)),
    ("Verde WhatsApp oscuro", Color32::from_rgb(0x0b, 0x14, 0x1a), Color32::from_rgb(0x00, 0x5c, 0x4b)),
    ("Morado medio", Color32::from_rgb(0x17, 0x12, 0x1f), Color32::from_rgb(0x5e, 0x3f, 0x8c)),
    ("Naranja oscuro", Color32::from_rgb(0x1c, 0x13, 0x0c), Color32::from_rgb(0x7a, 0x3e, 0x12)),
    ("Verde azulado oscuro", Color32::from_rgb(0x0c, 0x18, 0x18), Color32::from_rgb(0x0f, 0x5a, 0x5a)),
    ("Verde oliva", Color32::from_rgb(0x15, 0x17, 0x0e), Color32::from_rgb(0x4f, 0x5a, 0x1f)),
    ("Rojo oscuro", Color32::from_rgb(0x1c, 0x0e, 0x0e), Color32::from_rgb(0x7a, 0x1f, 0x24)),
    ("Gris azulado oscuro", Color32::from_rgb(0x12, 0x16, 0x1a), Color32::from_rgb(0x34, 0x46, 0x56)),
    ("Morado rojizo oscuro", Color32::from_rgb(0x1a, 0x0e, 0x16), Color32::from_rgb(0x6b, 0x23, 0x4f)),
    ("Marrón oscuro", Color32::from_rgb(0x18, 0x12, 0x0e), Color32::from_rgb(0x5a, 0x3a, 0x22)),
    ("Azul verdoso oscuro", Color32::from_rgb(0x0c, 0x16, 0x1a), Color32::from_rgb(0x0f, 0x4f, 0x66)),
    ("Azul índigo oscuro", Color32::from_rgb(0x10, 0x10, 0x1e), Color32::from_rgb(0x33, 0x33, 0x80)),
    ("Verde grisáceo oscuro", Color32::from_rgb(0x12, 0x16, 0x14), Color32::from_rgb(0x3a, 0x4f, 0x44)),
    ("Marrón rojizo oscuro", Color32::from_rgb(0x1a, 0x10, 0x0d), Color32::from_rgb(0x6e, 0x30, 0x22)),
    ("Gris oscuro", Color32::from_rgb(0x12, 0x12, 0x12), Color32::from_rgb(0x33, 0x33, 0x33)),
    ("Marrón medio", Color32::from_rgb(0x1a, 0x15, 0x10), Color32::from_rgb(0x7a, 0x5a, 0x3a)),
];

/// Orden de los colores en "Burbuja de chat" (como WhatsApp Web).
const ORDEN_BURBUJAS: [&str; 20] = [
    "Verde WhatsApp oscuro",
    "Verde oscuro",
    "Morado oscuro",
    "Gris azulado oscuro",
    "Morado medio",
    "Morado rojizo oscuro",
    "Naranja oscuro",
    "Marrón oscuro",
    "Verde azulado oscuro",
    "Azul verdoso oscuro",
    "Azul oscuro",
    "Azul marino oscuro",
    "Azul índigo oscuro",
    "Verde oliva",
    "Verde grisáceo oscuro",
    "Rojo oscuro",
    "Marrón rojizo oscuro",
    "Gris medio",
    "Gris oscuro",
    "Marrón medio",
];

/// Estilo elegido para un chat (o el predeterminado).
pub fn estilo_de(app: &App, chat: &str) -> EstiloChat {
    let e = app.estado.lock().unwrap();
    e.datos.chats.get(chat).and_then(|c| c.estilo).map(EstiloChat::from).unwrap_or_default()
}

/// Guarda el estilo del chat (`None` = volver al del tema).
fn guardar_estilo(app: &App, chat: &str, estilo: Option<EstiloChat>) {
    let mut e = app.estado.lock().unwrap();
    e.chat_mut(chat).estilo = estilo.map(EstiloGuardado::from);
}

impl From<EstiloGuardado> for EstiloChat {
    fn from(g: EstiloGuardado) -> Self {
        let c = |v: [u8; 4]| Color32::from_rgba_premultiplied(v[0], v[1], v[2], v[3]);
        EstiloChat { fondo: c(g.fondo), burbuja: c(g.burbuja), dibujos: g.dibujos, indice: g.indice }
    }
}

impl From<EstiloChat> for EstiloGuardado {
    fn from(e: EstiloChat) -> Self {
        EstiloGuardado { fondo: e.fondo.to_array(), burbuja: e.burbuja.to_array(), dibujos: e.dibujos, indice: e.indice }
    }
}

/// Duración elegida de los mensajes temporales (segundos; 0 = desactivados).
pub fn temporal_de(app: &App, chat: &str) -> u32 {
    app.estado.lock().unwrap().datos.chats.get(chat).map(|c| c.temporal).unwrap_or(0)
}

pub fn texto_temporal(segundos: u32) -> &'static str {
    DURACIONES.iter().find(|(s, _)| *s == segundos).map(|(_, t)| *t).unwrap_or("Activados")
}

// ---------------------------------------------------------------------------
// Utilidades compartidas con la conversación
// ---------------------------------------------------------------------------

/// ¿Es el mismo usuario? (compara la parte antes de '@' y del dispositivo ':N').
pub fn mismo_usuario(a: &str, b: &str) -> bool {
    let usuario = |s: &str| s.split('@').next().unwrap_or("").split(':').next().unwrap_or("").to_string();
    let (x, y) = (usuario(a), usuario(b));
    !x.is_empty() && x == y
}

/// Número legible de un jid de teléfono ("+57 300 1234567").
pub fn numero_de(jid: &str) -> Option<String> {
    let (u, s) = jid.split_once('@')?;
    if s != "s.whatsapp.net" {
        return None;
    }
    let u = u.split(':').next().unwrap_or(u);
    if u.is_ascii() && u.starts_with("57") && u.len() == 12 {
        Some(format!("+57 {} {}", &u[2..5], &u[5..]))
    } else {
        Some(crate::estado::formatear_numero(&u))
    }
}

/// "Ana, Luis, Tú": nombres de los participantes de un grupo ("Tú" al final).
pub fn nombres_participantes(e: &Estado, g: &InfoGrupo) -> String {
    let yo = e.datos.yo.clone();
    let mut otros: Vec<String> = Vec::new();
    let mut estoy = false;
    for (j, _) in &g.participantes {
        let n = e.normalizar(j);
        if mismo_usuario(&n, &yo) {
            estoy = true;
        } else {
            otros.push(e.nombre_de(&n));
        }
    }
    otros.sort_by_key(|n| n.to_lowercase());
    if estoy {
        otros.push("Tú".into());
    }
    otros.join(", ")
}

/// Pide los metadatos del grupo una vez por sesión si faltan.
pub fn pedir_info_grupo(app: &App, ctx: &egui::Context, chat: &str) {
    let clave = Id::new(("info_grupo_pedida", chat));
    if ctx.data(|d| d.get_temp::<bool>(clave)).unwrap_or(false) {
        return;
    }
    let (falta, conectado) = {
        let e = app.estado.lock().unwrap();
        (!e.info_grupos.contains_key(chat), e.fase == Fase::Conectado)
    };
    if falta && conectado {
        ctx.data_mut(|d| d.insert_temp(clave, true));
        app.enviar(Comando::InfoGrupo { jid: chat.to_string() });
    }
}

/// Pide la "Info." de un contacto una vez por sesión si falta.
pub fn pedir_info_contacto(app: &App, ctx: &egui::Context, chat: &str) {
    if !(chat.ends_with("@s.whatsapp.net") || chat.ends_with("@lid")) {
        return;
    }
    let clave = Id::new(("info_contacto_pedida", chat));
    if ctx.data(|d| d.get_temp::<bool>(clave)).unwrap_or(false) {
        return;
    }
    let (falta, conectado) = {
        let e = app.estado.lock().unwrap();
        (!e.info_contactos.contains_key(chat), e.fase == Fase::Conectado)
    };
    if falta && conectado {
        ctx.data_mut(|d| d.insert_temp(clave, true));
        app.enviar(Comando::InfoContacto { jid: chat.to_string() });
    }
}

// ---------------------------------------------------------------------------
// Panel principal
// ---------------------------------------------------------------------------

fn titulo_de(p: &PanelDer) -> &'static str {
    match p {
        PanelDer::Buscar => "Buscar mensajes",
        PanelDer::Temporales => "Mensajes temporales",
        PanelDer::Estilo => "Estilo del chat",
        PanelDer::EstiloBurbuja => "Burbuja de chat",
        PanelDer::EstiloFondo => "Fondo",
        PanelDer::InfoContacto => "Info. del contacto",
        PanelDer::EditarContacto => "Edita el contacto",
        PanelDer::Archivos => "Archivos, enlaces y documentos",
        PanelDer::Destacados => "Mensajes destacados",
        PanelDer::Notificaciones => "Notificaciones",
        PanelDer::ChatLimitado => "Chat limitado",
        PanelDer::Cifrado => "Confirmar código de seguridad",
        PanelDer::InfoGrupo => "Info. del grupo",
        PanelDer::Permisos => "Permisos del grupo",
        PanelDer::InfoMensaje(_) => "Info. del mensaje",
    }
}

/// Dibuja el panel derecho `actual` en el rectángulo `r`.
#[allow(clippy::too_many_arguments)]
pub fn panel(app: &mut App, ui: &mut Ui, r: Rect, chat: &str, nombre: &str, mensajes: &[Mensaje], actual: PanelDer) {
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    p.rect_filled(r, 0.0, FONDO());
    p.vline(r.left() + 0.5, r.y_range(), Stroke::new(1.0, DIVISOR()));

    // Cabecera: ✕ o ←, título y un icono extra según el panel.
    let titulo = titulo_de(&actual);
    let extra: Option<(Icono, &str)> = match &actual {
        PanelDer::Buscar => Some((ico_calendario as Icono, "Ir a la fecha")),
        PanelDer::Estilo => Some((ico_restablecer as Icono, "Restablecer estilo")),
        PanelDer::EstiloBurbuja => Some((ico_restablecer as Icono, "Restablecer color del chat")),
        PanelDer::EstiloFondo => Some((ico_restablecer as Icono, "Restablecer fondo")),
        PanelDer::InfoContacto => Some((iconos::lapiz as Icono, "Editar")),
        PanelDer::EditarContacto => Some((iconos::papelera as Icono, "Eliminar contacto")),
        _ => None,
    };
    let cab = Rect::from_min_size(r.min, vec2(r.width(), ALTO_CAB));
    let atras = profundidad(&ctx) > 1;
    let (salir, extra_pulsado) = cabecera(ui, cab, titulo, atras, extra);
    if salir {
        if atras {
            volver_panel(&ctx);
        } else {
            cerrar_panel(&ctx);
            app.buscar_en_chat = None;
        }
    }
    if extra_pulsado {
        match &actual {
            PanelDer::Buscar => {
                let id = Id::new("ir_a_fecha_abierto");
                let v = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
                ctx.data_mut(|d| d.insert_temp(id, !v));
            }
            PanelDer::Estilo => guardar_estilo(app, chat, None),
            PanelDer::EstiloBurbuja => {
                let mut e = estilo_de(app, chat);
                e.burbuja = BURBUJA_MIA();
                e.indice = if e.fondo == FONDO() { Some(0) } else { None };
                guardar_estilo(app, chat, Some(e));
            }
            PanelDer::EstiloFondo => {
                let mut e = estilo_de(app, chat);
                e.fondo = FONDO();
                e.indice = if e.burbuja == BURBUJA_MIA() { Some(0) } else { None };
                guardar_estilo(app, chat, Some(e));
            }
            PanelDer::InfoContacto => entrar_panel(&ctx, chat, PanelDer::EditarContacto),
            PanelDer::EditarContacto => avisar(app, "Eliminar contactos no está disponible en este cliente"),
            _ => {}
        }
    }

    // Contenido con desplazamiento.
    let cont = Rect::from_min_max(pos2(r.left() + 1.0, cab.bottom()), r.max);
    let mut hijo = ui.new_child(
        UiBuilder::new()
            .id_salt(("panel_der", chat))
            .max_rect(cont)
            .layout(Layout::top_down(Align::Min)),
    );
    egui::ScrollArea::vertical()
        .id_salt(("scroll_panel_der", titulo))
        .auto_shrink([false, false])
        .show(&mut hijo, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            match &actual {
                PanelDer::Buscar => buscar(app, ui, chat, nombre, mensajes),
                PanelDer::Temporales => temporales(app, ui, chat),
                PanelDer::Estilo => estilo(app, ui, chat),
                PanelDer::EstiloBurbuja => estilo_burbuja(app, ui, chat),
                PanelDer::EstiloFondo => estilo_fondo(app, ui, chat),
                PanelDer::InfoContacto => info_contacto(app, ui, chat, nombre, mensajes),
                PanelDer::EditarContacto => editar_contacto(app, ui, chat, nombre),
                PanelDer::Archivos => archivos(app, ui, mensajes),
                PanelDer::Destacados => destacados(app, ui, chat, mensajes),
                PanelDer::Notificaciones => notificaciones(app, ui, chat),
                PanelDer::ChatLimitado => chat_limitado(app, ui),
                PanelDer::Cifrado => cifrado(app, ui, nombre),
                PanelDer::InfoGrupo => info_grupo(app, ui, chat, nombre, mensajes),
                PanelDer::Permisos => permisos(app, ui, chat),
                PanelDer::InfoMensaje(id) => info_mensaje(app, ui, chat, mensajes, id),
            }
            ui.add_space(30.0);
        });

    // Botón flotante verde "Guardar contacto".
    if actual == PanelDer::EditarContacto {
        let c = pos2(r.right() - 52.0, r.bottom() - 52.0);
        let resp = ui
            .interact(Rect::from_center_size(c, Vec2::splat(56.0)), ui.id().with("guardar_contacto"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Guardar contacto");
        let p = ui.painter();
        p.circle_filled(c + vec2(0.0, 2.0), 28.0, Color32::from_black_alpha(80));
        p.circle_filled(c, 28.0, if resp.hovered() { Color32::from_rgb(0x21, 0xe0, 0x7c) } else { VERDE() });
        iconos::check(p, c, 26.0, Color32::BLACK);
        if resp.clicked() {
            guardar_contacto(app, &ctx, chat);
        }
    }
}

/// Cabecera de un panel. Devuelve (se pulsó ✕/←, se pulsó el icono extra).
fn cabecera(ui: &mut Ui, r: Rect, titulo: &str, atras: bool, extra: Option<(Icono, &str)>) -> (bool, bool) {
    let p = ui.painter().clone();
    p.rect_filled(r, 0.0, FONDO());
    let c = pos2(r.left() + 30.0, r.center().y);
    let b = boton_icono(ui, c, 18.0, ("cabecera_panel_der", atras), move |p, c, col| {
        if atras {
            iconos::atras(p, c, 22.0, col)
        } else {
            iconos::cerrar(p, c, 22.0, col)
        }
    })
    .on_hover_text(if atras { "Atrás" } else { "Cerrar" });
    let reserva = if extra.is_some() { 120.0 } else { 80.0 };
    pintar_linea(ui, pos2(r.left() + 62.0, r.center().y - 11.0), titulo, fuente(16.5), TEXTO(), r.width() - reserva);
    let mut extra_pulsado = false;
    if let Some((ico, texto)) = extra {
        let e = boton_icono(ui, pos2(r.right() - 32.0, r.center().y), 18.0, "extra_panel_der", move |p, c, col| {
            ico(p, c, 22.0, col)
        });
        extra_pulsado = e.on_hover_text(texto).clicked();
    }
    (b.clicked(), extra_pulsado)
}

// ---------------------------------------------------------------------------
// Piezas comunes de los paneles
// ---------------------------------------------------------------------------

fn banda(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, super::BANDA());
}

fn titulo_seccion(ui: &mut Ui, texto: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 30.0, r.center().y + 4.0), Align2::LEFT_CENTER, texto, fuente(14.0), GRIS());
}

/// Párrafo con margen izquierdo de 30 px.
fn parrafo(ui: &mut Ui, texto: &str, f: FontId, color: Color32) {
    let ancho = ui.available_width();
    let g = ui.painter().layout(texto.to_string(), f, color, (ancho - 60.0).max(50.0));
    let (r, _) = ui.allocate_exact_size(vec2(ancho, g.size().y + 6.0), Sense::hover());
    ui.painter().galley(pos2(r.left() + 30.0, r.top() + 3.0), g, color);
}

/// Texto centrado (con saltos de línea).
fn centrado(ui: &mut Ui, texto: &str, f: FontId, color: Color32) {
    let ancho = ui.available_width();
    let mut job = LayoutJob::simple(texto.to_string(), f, color, (ancho - 60.0).max(50.0));
    job.halign = Align::Center;
    let g = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(vec2(ancho, g.size().y + 6.0), Sense::hover());
    ui.painter().galley(pos2(r.center().x, r.top() + 3.0), g, color);
}

/// Párrafo gris terminado en un enlace verde ("Más información").
fn parrafo_enlace(ui: &mut Ui, texto: &str, enlace: &str, centrar: bool) {
    let ancho = ui.available_width();
    let mut job = LayoutJob::default();
    job.wrap.max_width = (ancho - 60.0).max(50.0);
    if centrar {
        job.halign = Align::Center;
    }
    job.append(texto, 0.0, TextFormat { font_id: fuente(14.0), color: GRIS(), ..Default::default() });
    job.append(enlace, 0.0, TextFormat { font_id: fuente(14.0), color: VERDE(), ..Default::default() });
    let g = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(vec2(ancho, g.size().y + 8.0), Sense::hover());
    let x = if centrar { r.center().x } else { r.left() + 30.0 };
    ui.painter().galley(pos2(x, r.top() + 4.0), g, GRIS());
}

/// Fila de opción: icono, título, subtítulo opcional y texto gris a la derecha.
fn fila(ui: &mut Ui, icono: Option<Icono>, titulo: &str, sub: Option<&str>, color: Color32, derecha: Option<&str>) -> Response {
    let col_icono = if color == TEXTO() { GRIS_ICONO() } else { color };
    fila_ext(ui, icono.map(|i| (i, col_icono)), titulo, sub, color, derecha)
}

fn fila_ext(
    ui: &mut Ui,
    icono: Option<(Icono, Color32)>,
    titulo: &str,
    sub: Option<&str>,
    color: Color32,
    derecha: Option<&str>,
) -> Response {
    let ancho = ui.available_width();
    let alto = if sub.is_some() { 66.0 } else { 54.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(ancho, alto), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 0.0, HOVER());
    }
    let mut x = r.left() + 30.0;
    if let Some((ico, c)) = icono {
        ico(ui.painter(), pos2(x + 10.0, r.center().y), 22.0, c);
        x += 50.0;
    }
    let mut der_w = 0.0;
    if let Some(t) = derecha {
        let g = ui.painter().layout_no_wrap(t.to_string(), fuente(13.5), GRIS());
        der_w = g.size().x + 12.0;
        ui.painter().galley(pos2(r.right() - 24.0 - g.size().x, r.center().y - g.size().y / 2.0), g, GRIS());
    }
    let ancho_txt = (r.right() - 24.0 - der_w - x).max(30.0);
    match sub {
        Some(s) => {
            pintar_linea(ui, pos2(x, r.center().y - 21.0), titulo, fuente(15.5), color, ancho_txt);
            pintar_linea(ui, pos2(x, r.center().y + 1.0), s, fuente(13.5), GRIS(), ancho_txt);
        }
        None => {
            pintar_linea(ui, pos2(x, r.center().y - 11.0), titulo, fuente(15.5), color, ancho_txt);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Interruptor verde (encendido) / gris (apagado).
fn interruptor(p: &Painter, c: Pos2, activo: bool, habilitado: bool) {
    let r = Rect::from_center_size(c, vec2(38.0, 22.0));
    let mut pista = if activo { VERDE() } else { super::BORDE() };
    let mut boton = if activo { FONDO() } else { Color32::from_gray(0xa0) };
    if !habilitado {
        pista = pista.gamma_multiply(0.45);
        boton = boton.gamma_multiply(0.6);
    }
    p.rect_filled(r, 11.0, pista);
    let x = if activo { r.right() - 11.0 } else { r.left() + 11.0 };
    p.circle_filled(pos2(x, c.y), 8.0, boton);
}

/// Fila con título, subtítulo opcional (varias líneas) e interruptor a la derecha.
fn fila_interruptor(ui: &mut Ui, titulo: &str, sub: Option<&str>, activo: bool, habilitado: bool) -> Response {
    let ancho = ui.available_width();
    let ancho_txt = (ancho - 30.0 - 90.0).max(60.0);
    let g_sub = sub.map(|s| ui.painter().layout(s.to_string(), fuente(13.5), GRIS(), ancho_txt));
    let alto = match &g_sub {
        Some(g) => (16.0 + 22.0 + g.size().y + 14.0).max(66.0),
        None => 54.0,
    };
    let (r, resp) = ui.allocate_exact_size(vec2(ancho, alto), Sense::click());
    if habilitado && resp.hovered() {
        ui.painter().rect_filled(r, 0.0, HOVER());
    }
    let color = if habilitado { TEXTO() } else { GRIS() };
    match g_sub {
        Some(g) => {
            pintar_linea(ui, pos2(r.left() + 30.0, r.top() + 14.0), titulo, fuente(15.5), color, ancho_txt);
            ui.painter().galley(pos2(r.left() + 30.0, r.top() + 38.0), g, GRIS());
        }
        None => {
            pintar_linea(ui, pos2(r.left() + 30.0, r.center().y - 11.0), titulo, fuente(15.5), color, ancho_txt);
        }
    }
    interruptor(ui.painter(), pos2(r.right() - 46.0, r.center().y), activo, habilitado);
    if habilitado { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// Fila con botón de opción (radio).
fn fila_radio(ui: &mut Ui, texto: &str, marcado: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, 0.0, HOVER());
    }
    let c = pos2(r.left() + 42.0, r.center().y);
    p.circle_stroke(c, 9.5, Stroke::new(2.0, if marcado { VERDE() } else { GRIS() }));
    if marcado {
        p.circle_filled(c, 5.5, VERDE());
    }
    p.text(pos2(c.x + 28.0, c.y), Align2::LEFT_CENTER, texto, fuente(15.5), TEXTO());
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Fila con avatar (miembros, grupos en común). `insignia` = "Admin. del grupo".
fn fila_avatar(app: &mut App, ui: &mut Ui, jid: &str, titulo: &str, sub: &str, insignia: Option<&str>) -> Response {
    let ancho = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(ancho, 68.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 0.0, HOVER());
    }
    app.dibujar_avatar(ui, pos2(r.left() + 52.0, r.center().y), 24.0, jid);
    let x = r.left() + 92.0;
    let mut der = 0.0;
    if let Some(t) = insignia {
        let g = ui.painter().layout_no_wrap(t.to_string(), fuente(12.0), CHIP_SEL_TEXTO());
        let w = g.size().x + 16.0;
        let rp = Rect::from_min_size(pos2(r.right() - 24.0 - w, r.center().y - 11.0), vec2(w, 22.0));
        ui.painter().rect_filled(rp, 6.0, CHIP_SEL());
        ui.painter().galley(rp.center() - g.size() / 2.0, g, CHIP_SEL_TEXTO());
        der = w + 12.0;
    }
    let w = (r.right() - 24.0 - der - x).max(30.0);
    if sub.is_empty() {
        pintar_linea(ui, pos2(x, r.center().y - 11.0), titulo, fuente(15.5), TEXTO(), w);
    } else {
        pintar_linea(ui, pos2(x, r.center().y - 21.0), titulo, fuente(15.5), TEXTO(), w);
        pintar_linea(ui, pos2(x, r.center().y + 1.0), sub, fuente(13.5), GRIS(), w);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Fila de botones con contorno, icono verde y texto ("Llamar", "Video", "Buscar").
fn botones_redondos(ui: &mut Ui, items: &[(Icono, &str)]) -> Option<usize> {
    let ancho = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(ancho, 96.0), Sense::hover());
    let n = items.len() as f32;
    let w = ((ancho - 40.0 - (n - 1.0).max(0.0) * 10.0) / n.max(1.0)).min(96.0);
    let total = n * w + (n - 1.0).max(0.0) * 10.0;
    let mut x = r.center().x - total / 2.0;
    let mut pulsado = None;
    for (k, (ico, texto)) in items.iter().enumerate() {
        let rb = Rect::from_min_size(pos2(x, r.top() + 10.0), vec2(w, 76.0));
        let resp = ui
            .interact(rb, ui.id().with(("boton_redondo", k)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rb, 12.0, HOVER());
        }
        p.rect_stroke(rb, 12.0, Stroke::new(1.0, super::BORDE()), StrokeKind::Inside);
        ico(p, pos2(rb.center().x, rb.top() + 28.0), 24.0, VERDE());
        p.text(pos2(rb.center().x, rb.bottom() - 18.0), Align2::CENTER_CENTER, *texto, fuente(14.0), TEXTO());
        if resp.clicked() {
            pulsado = Some(k);
        }
        x += w + 10.0;
    }
    pulsado
}

/// Botón con forma de píldora (verde relleno o con contorno).
fn boton_pildora(ui: &mut Ui, texto: &str, relleno: bool) -> Response {
    let color_txt = if relleno { Color32::BLACK } else { VERDE() };
    let g = ui.painter().layout_no_wrap(texto.to_string(), fuente(14.5), color_txt);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 40.0, 40.0), Sense::click());
    let p = ui.painter();
    if relleno {
        p.rect_filled(r, 20.0, if resp.hovered() { Color32::from_rgb(0x21, 0xe0, 0x7c) } else { VERDE() });
    } else {
        if resp.hovered() {
            p.rect_filled(r, 20.0, HOVER());
        }
        p.rect_stroke(r, 20.0, Stroke::new(1.0, super::BORDE()), StrokeKind::Inside);
    }
    p.galley(r.center() - g.size() / 2.0, g, color_txt);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Ilustración: círculo verde oscuro con un icono verde.
fn ilustracion(ui: &mut Ui, ico: Icono) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
    let c = r.center();
    ui.painter().circle_filled(c, 62.0, CHIP_SEL());
    ico(ui.painter(), c, 70.0, VERDE());
}

/// Avatar grande centrado (≈200 px).
fn avatar_grande(app: &mut App, ui: &mut Ui, jid: &str, ayuda: &str) {
    ui.add_space(24.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 200.0), Sense::hover());
    let c = r.center();
    let _ = ui
        .interact(Rect::from_center_size(c, Vec2::splat(200.0)), ui.id().with("avatar_grande"), Sense::hover())
        .on_hover_text(ayuda);
    app.dibujar_avatar(ui, c, 100.0, jid);
    ui.add_space(14.0);
}

/// Abre un video/documento con el programa del sistema.
fn abrir_media(app: &App, id: &str, md: &Media) {
    let nuevo = app.estado.lock().unwrap().descargando.insert(id.to_string());
    if nuevo {
        app.enviar(Comando::Abrir { id: id.to_string(), media: md.clone() });
    }
}

/// Primer enlace de un texto (http://, https:// o www.).
fn enlace_de(texto: &str) -> Option<String> {
    texto
        .split_whitespace()
        .find(|p| p.starts_with("http://") || p.starts_with("https://") || p.starts_with("www."))
        .map(|p| p.trim_end_matches(['.', ',', ')', ';']).to_string())
}

/// Recorte centrado para que una textura se vea cuadrada.
fn uv_cuadrado(t: &TextureHandle) -> Rect {
    let [w, h] = t.size();
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    if w > h {
        let f = h / w;
        Rect::from_min_max(pos2((1.0 - f) / 2.0, 0.0), pos2((1.0 + f) / 2.0, 1.0))
    } else {
        let f = w / h;
        Rect::from_min_max(pos2(0.0, (1.0 - f) / 2.0), pos2(1.0, (1.0 + f) / 2.0))
    }
}

/// Miniatura de una foto/video: la grande si ya está, la local o la pide.
fn miniatura(app: &mut App, ui: &Ui, m: &Mensaje, md: &Media, visible: bool) -> Option<TextureHandle> {
    let clave = format!("img:{}", m.id);
    if let Some(t) = app.tex(&clave) {
        return Some(t);
    }
    if md.miniatura && visible {
        if let Some(t) = app.tex_miniatura(ui.ctx(), &m.id) {
            return Some(t);
        }
    }
    if md.tipo == TipoMedia::Imagen {
        return app.tex_remota(&clave, &m.id, md, 900, visible);
    }
    None
}

/// Celda cuadrada con la miniatura de una foto o video (clic: abrir).
fn celda_media(app: &mut App, ui: &mut Ui, rc: Rect, m: &Mensaje, md: &Media) {
    let visible = ui.is_rect_visible(rc);
    let resp = ui
        .interact(rc, ui.id().with(("celda_media", &m.id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    match miniatura(app, ui, m, md, visible) {
        Some(t) => {
            egui::Image::new((t.id(), rc.size())).uv(uv_cuadrado(&t)).corner_radius(6).paint_at(ui, rc);
        }
        None => {
            ui.painter().rect_filled(rc, 6.0, super::RELLENO());
            iconos::foto(ui.painter(), rc.center(), 28.0, GRIS_ICONO());
        }
    }
    if md.tipo == TipoMedia::Video {
        ui.painter().circle_filled(rc.center(), 16.0, Color32::from_black_alpha(140));
        iconos::play(ui.painter(), rc.center() + vec2(1.5, 0.0), 18.0, Color32::WHITE);
    }
    if resp.clicked() {
        // Fotos y videos se ven dentro de la app (el visor reproduce los videos).
        if matches!(md.tipo, TipoMedia::Imagen | TipoMedia::Video) {
            app.visor = Some((m.id.clone(), md.clone()));
        } else {
            abrir_media(app, &m.id, md);
        }
    }
}

fn es_visual(m: &Mensaje) -> bool {
    !m.eliminado && matches!(m.media.as_ref().map(|x| x.tipo), Some(TipoMedia::Imagen | TipoMedia::Video))
}

fn es_documento(m: &Mensaje) -> bool {
    !m.eliminado && matches!(m.media.as_ref().map(|x| x.tipo), Some(TipoMedia::Documento))
}

fn es_enlace(m: &Mensaje) -> bool {
    !m.eliminado && enlace_de(&m.texto).is_some()
}

/// Acciones finales comunes de los paneles de info.
fn accion_favoritos_lista_exportar_vaciar(app: &mut App, ui: &mut Ui, chat: &str) {
    let favorito = super::chats::favoritos(app).contains(chat);
    if fila(ui, Some(ico_corazon), if favorito { "Quitar de Favoritos" } else { "Añadir a Favoritos" }, None, TEXTO(), None).clicked() {
        super::chats::poner_favorito(app, chat, !favorito);
    }
    if fila(ui, Some(ico_lista), "Añadir a la lista", None, TEXTO(), None).clicked() {
        super::listas::elegir(chat);
    }
    if fila(ui, Some(iconos::descarga), "Exportar chat", None, TEXTO(), None).clicked() {
        exportar_chat(app, chat);
    }
    if fila(ui, Some(ico_vaciar), "Vaciar chat", None, TEXTO(), None).clicked() {
        pedir_confirmacion(ui.ctx(), Confirmacion::Vaciar { chat: chat.to_string() });
    }
}

// ---------------------------------------------------------------------------
// 3.3 Buscar mensajes
// ---------------------------------------------------------------------------

fn buscar(app: &mut App, ui: &mut Ui, _chat: &str, nombre: &str, mensajes: &[Mensaje]) {
    let ctx = ui.ctx().clone();
    ui.add_space(8.0);
    let ancho = ui.available_width();
    let (rf, _) = ui.allocate_exact_size(vec2(ancho, 44.0), Sense::hover());
    let campo = Rect::from_min_max(pos2(rf.left() + 16.0, rf.top() + 2.0), pos2(rf.right() - 16.0, rf.bottom() - 2.0));
    ui.painter().rect_filled(campo, 22.0, CAMPO());
    iconos::buscar(ui.painter(), pos2(campo.left() + 22.0, campo.center().y), 18.0, GRIS_ICONO());
    let r_txt = Rect::from_min_max(pos2(campo.left() + 44.0, campo.top()), pos2(campo.right() - 14.0, campo.bottom()));
    let mut hijo = ui.new_child(
        UiBuilder::new()
            .id_salt("campo_buscar_mensajes")
            .max_rect(r_txt)
            .layout(Layout::left_to_right(Align::Center)),
    );
    if app.buscar_en_chat.is_none() {
        app.buscar_en_chat = Some(String::new());
    }
    if let Some(q) = app.buscar_en_chat.as_mut() {
        hijo.add(
            egui::TextEdit::singleline(q)
                .id(Id::new("buscar_en_chat"))
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new("Busca").color(GRIS()))
                .font(fuente(15.0))
                .text_color(TEXTO())
                .desired_width(r_txt.width()),
        );
    }
    ui.add_space(8.0);

    // "Ir a la fecha": lista de días con mensajes.
    let id_fecha = Id::new("ir_a_fecha_abierto");
    if ctx.data(|d| d.get_temp::<bool>(id_fecha)).unwrap_or(false) {
        titulo_seccion(ui, "Ir a la fecha");
        let mut dias: Vec<(i64, String)> = Vec::new();
        for m in mensajes.iter().filter(|m| m.ts > 0) {
            if !dias.last().is_some_and(|(ts, _)| super::mismo_dia(*ts, m.ts)) {
                dias.push((m.ts, m.id.clone()));
            }
        }
        if dias.is_empty() {
            centrado(ui, "No hay mensajes", fuente(14.0), GRIS());
        }
        for (ts, id) in dias.iter().rev() {
            let fecha = fecha_local(*ts).map(|t| t.format("%-d/%-m/%Y").to_string()).unwrap_or_default();
            if fila(ui, Some(ico_calendario), &super::etiqueta_dia(*ts), Some(&fecha), TEXTO(), None).clicked() {
                ir_a_mensaje(&ctx, id);
                ctx.data_mut(|d| d.insert_temp(id_fecha, false));
            }
        }
        banda(ui);
    }

    let q = super::sin_tildes(&app.buscar_en_chat.clone().unwrap_or_default().trim());
    if q.is_empty() {
        ui.add_space(40.0);
        centrado(ui, &format!("Buscar mensajes con {nombre}"), fuente(14.0), GRIS());
        return;
    }
    let resultados: Vec<&Mensaje> = mensajes
        .iter()
        .rev()
        .filter(|m| {
            !m.eliminado
                && (super::sin_tildes(&m.texto).contains(&q)
                    || super::sin_tildes(&m.resumen()).contains(&q)
                    // Documentos por su nombre de archivo (como WhatsApp Web).
                    || m.media.as_ref().is_some_and(|md| super::sin_tildes(&md.nombre).contains(&q))
                    || m.enlace.as_ref().is_some_and(|e| super::sin_tildes(&e.titulo).contains(&q)))
        })
        .collect();
    if resultados.is_empty() {
        ui.add_space(40.0);
        centrado(ui, "No se encontraron mensajes", fuente(14.0), GRIS());
        return;
    }
    for m in resultados {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::click());
        if !ui.is_rect_visible(r) {
            continue;
        }
        if resp.hovered() {
            ui.painter().rect_filled(r, 0.0, HOVER());
        }
        ui.painter().hline((r.left() + 30.0)..=(r.right() - 16.0), r.bottom() - 0.5, Stroke::new(1.0, DIVISOR()));
        let w = r.width() - 60.0;
        pintar_linea(ui, pos2(r.left() + 30.0, r.top() + 12.0), &hora_lista(m.ts), fuente(12.5), GRIS(), w);
        let texto = if m.de_mi { format!("Tú: {}", m.resumen()) } else { m.resumen() };
        pintar_linea(ui, pos2(r.left() + 30.0, r.top() + 36.0), &texto, fuente(14.5), TEXTO(), w);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            ir_a_mensaje(&ctx, &m.id);
        }
    }
}

// ---------------------------------------------------------------------------
// 3.4 Mensajes temporales
// ---------------------------------------------------------------------------

fn temporales(app: &mut App, ui: &mut Ui, chat: &str) {
    ui.add_space(16.0);
    ilustracion(ui, iconos::reloj);
    centrado(ui, "Activa los mensajes temporales en este chat", fuente(17.0), TEXTO());
    ui.add_space(10.0);
    parrafo_enlace(
        ui,
        "A fin de brindarte más privacidad y almacenamiento, los mensajes nuevos desaparecerán para todos los \
         participantes de este chat después de transcurrido el tiempo seleccionado, excepto los mensajes que se \
         conserven. Cualquier participante del chat puede cambiar este ajuste. ",
        "Más información",
        false,
    );
    ui.add_space(12.0);
    let actual = temporal_de(app, chat);
    for (seg, texto) in DURACIONES {
        if fila_radio(ui, texto, actual == seg) && actual != seg {
            app.estado.lock().unwrap().chat_mut(chat).temporal = seg;
            app.enviar(Comando::MensajesTemporales { chat: chat.to_string(), segundos: seg });
        }
    }
    ui.add_space(16.0);
    parrafo_enlace(ui, "Actualiza tu duración predeterminada de los mensajes en ", "Ajustes", false);
}

// ---------------------------------------------------------------------------
// 3.5 Estilo del chat
// ---------------------------------------------------------------------------

/// Tarjeta de vista previa de un estilo (fondo + burbujas).
fn tarjeta_estilo(ui: &mut Ui, r: Rect, fondo: Color32, burbuja: Color32, seleccionada: bool, ayuda: &str, id: usize) -> bool {
    let resp = ui
        .interact(r, ui.id().with(("tarjeta_estilo", id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(ayuda);
    let p = ui.painter();
    p.rect_filled(r, 10.0, fondo);
    let w = r.width();
    let b1 = Rect::from_min_size(r.min + vec2(w * 0.1, r.height() * 0.22), vec2(w * 0.55, 14.0));
    let b2 = Rect::from_min_size(pos2(r.right() - w * 0.1 - w * 0.55, r.top() + r.height() * 0.52), vec2(w * 0.55, 14.0));
    p.rect_filled(b1, 5.0, BURBUJA_OTRO());
    p.rect_filled(b2, 5.0, burbuja);
    if seleccionada {
        p.rect_stroke(r, 10.0, Stroke::new(2.5, VERDE()), StrokeKind::Inside);
        let c = pos2(r.right() - 14.0, r.top() + 14.0);
        p.circle_filled(c, 9.0, VERDE());
        iconos::check(p, c, 13.0, Color32::BLACK);
    } else if resp.hovered() {
        p.rect_stroke(r, 10.0, Stroke::new(1.0, GRIS()), StrokeKind::Inside);
    }
    resp.clicked()
}

fn estilo(app: &App, ui: &mut Ui, chat: &str) {
    let ctx = ui.ctx().clone();
    let mut est = estilo_de(app, chat);
    let antes = est;
    let ancho = ui.available_width();

    // "Estilos" + "Ver todos".
    let (rh, _) = ui.allocate_exact_size(vec2(ancho, 64.0), Sense::hover());
    ui.painter().text(pos2(rh.left() + 30.0, rh.top() + 22.0), Align2::LEFT_CENTER, "Estilos", fuente(15.5), TEXTO());
    ui.painter().text(
        pos2(rh.left() + 30.0, rh.top() + 44.0),
        Align2::LEFT_CENTER,
        "El color del chat y el fondo cambiarán.",
        fuente(13.5),
        GRIS(),
    );
    let id_todos = Id::new("estilos_ver_todos");
    let mut todos = ctx.data(|d| d.get_temp::<bool>(id_todos)).unwrap_or(false);
    let rb = Rect::from_min_size(pos2(rh.right() - 112.0, rh.top() + 16.0), vec2(90.0, 32.0));
    let vb = ui
        .interact(rb, ui.id().with("ver_todos_estilos"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if vb.hovered() {
        ui.painter().rect_filled(rb, 16.0, HOVER());
    }
    ui.painter().rect_stroke(rb, 16.0, Stroke::new(1.0, super::BORDE()), StrokeKind::Inside);
    ui.painter().text(rb.center(), Align2::CENTER_CENTER, if todos { "Ver menos" } else { "Ver todos" }, fuente(13.5), VERDE());
    if vb.clicked() {
        todos = !todos;
        ctx.data_mut(|d| d.insert_temp(id_todos, todos));
    }

    // Tarjetas (4 por fila).
    let n = if todos { ESTILOS.len() } else { 8 };
    let cols = 4;
    let w = ((ancho - 60.0 - (cols as f32 - 1.0) * 10.0) / cols as f32).max(40.0);
    let h = w * 1.3;
    for fila_k in 0..n.div_ceil(cols) {
        let (rf, _) = ui.allocate_exact_size(vec2(ancho, h + 10.0), Sense::hover());
        for col in 0..cols {
            let k = fila_k * cols + col;
            if k >= n {
                break;
            }
            let (nombre, fondo, burbuja) = ESTILOS[k];
            let rc = Rect::from_min_size(pos2(rf.left() + 30.0 + col as f32 * (w + 10.0), rf.top()), vec2(w, h));
            if tarjeta_estilo(ui, rc, fondo, burbuja, est.indice == Some(k), &format!("Estilo de chat: {nombre}"), k) {
                est.fondo = fondo;
                est.burbuja = burbuja;
                est.indice = Some(k);
            }
        }
    }
    ui.add_space(8.0);
    banda(ui);
    if fila_interruptor(ui, "Dibujos de WhatsApp", None, est.dibujos, true).clicked() {
        est.dibujos = !est.dibujos;
    }
    banda(ui);
    titulo_seccion(ui, "Personalizar");
    let rb = fila(ui, None, "Burbuja de chat", None, TEXTO(), None);
    ui.painter().circle_filled(pos2(rb.rect.right() - 40.0, rb.rect.center().y), 13.0, est.burbuja);
    if rb.clicked() {
        entrar_panel(&ctx, chat, PanelDer::EstiloBurbuja);
    }
    let rf = fila(ui, None, "Fondo", None, TEXTO(), None);
    let mini = Rect::from_center_size(pos2(rf.rect.right() - 40.0, rf.rect.center().y), vec2(28.0, 36.0));
    ui.painter().rect_filled(mini, 4.0, est.fondo);
    ui.painter().rect_stroke(mini, 4.0, Stroke::new(1.0, super::BORDE()), StrokeKind::Inside);
    if rf.clicked() {
        entrar_panel(&ctx, chat, PanelDer::EstiloFondo);
    }
    if est != antes {
        guardar_estilo(app, chat, Some(est));
    }
}

fn estilo_burbuja(app: &App, ui: &mut Ui, chat: &str) {
    let mut est = estilo_de(app, chat);
    let antes = est;
    let ancho = ui.available_width();
    ui.add_space(16.0);
    let cols = 4;
    let celda = ((ancho - 60.0) / cols as f32).max(40.0);
    for fila_k in 0..ORDEN_BURBUJAS.len().div_ceil(cols) {
        let (rf, _) = ui.allocate_exact_size(vec2(ancho, celda), Sense::hover());
        for col in 0..cols {
            let k = fila_k * cols + col;
            let Some(nombre) = ORDEN_BURBUJAS.get(k) else { break };
            let Some((_, _, color)) = ESTILOS.iter().find(|(n, _, _)| n == nombre) else { continue };
            let c = pos2(rf.left() + 30.0 + celda * (col as f32 + 0.5), rf.center().y);
            let resp = ui
                .interact(Rect::from_center_size(c, Vec2::splat(52.0)), ui.id().with(("burbuja", k)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(*nombre);
            let p = ui.painter();
            if resp.hovered() {
                p.circle_stroke(c, 27.0, Stroke::new(1.0, GRIS()));
            }
            p.circle_filled(c, 23.0, *color);
            if est.burbuja == *color {
                p.circle_stroke(c, 27.0, Stroke::new(2.0, VERDE()));
                iconos::check(p, c, 20.0, TEXTO());
            }
            if resp.clicked() {
                est.burbuja = *color;
                est.indice = ESTILOS.iter().position(|(_, f, b)| *f == est.fondo && *b == est.burbuja);
            }
        }
    }
    if est != antes {
        guardar_estilo(app, chat, Some(est));
    }
}

fn estilo_fondo(app: &App, ui: &mut Ui, chat: &str) {
    let mut est = estilo_de(app, chat);
    let antes = est;
    let ancho = ui.available_width();
    // "✎ Color sólido".
    let (r, _) = ui.allocate_exact_size(vec2(ancho, 54.0), Sense::hover());
    iconos::lapiz(ui.painter(), pos2(r.left() + 40.0, r.center().y), 20.0, GRIS_ICONO());
    ui.painter().text(pos2(r.left() + 80.0, r.center().y), Align2::LEFT_CENTER, "Color sólido", fuente(15.5), TEXTO());
    // Cuadrícula de 2 columnas.
    let cols = 2;
    let w = ((ancho - 60.0 - 12.0) / cols as f32).max(60.0);
    let h = w * 1.2;
    for fila_k in 0..ESTILOS.len().div_ceil(cols) {
        let (rf, _) = ui.allocate_exact_size(vec2(ancho, h + 12.0), Sense::hover());
        for col in 0..cols {
            let k = fila_k * cols + col;
            let Some((nombre, fondo, _)) = ESTILOS.get(k) else { break };
            let rc = Rect::from_min_size(pos2(rf.left() + 30.0 + col as f32 * (w + 12.0), rf.top()), vec2(w, h));
            if tarjeta_estilo(ui, rc, *fondo, est.burbuja, est.fondo == *fondo, nombre, 100 + k) {
                est.fondo = *fondo;
                est.indice = ESTILOS.iter().position(|(_, f, b)| *f == est.fondo && *b == est.burbuja);
            }
        }
    }
    if est != antes {
        guardar_estilo(app, chat, Some(est));
    }
}

// ---------------------------------------------------------------------------
// 3.6 Info. del contacto
// ---------------------------------------------------------------------------

fn info_contacto(app: &mut App, ui: &mut Ui, chat: &str, nombre: &str, mensajes: &[Mensaje]) {
    let ctx = ui.ctx().clone();
    pedir_info_contacto(app, &ctx, chat);
    let (info, bloqueado, comunes) = {
        let e = app.estado.lock().unwrap();
        let ic = e.info_contactos.get(chat).cloned();
        let bloqueado = ic.as_ref().is_some_and(|i| i.bloqueado) || e.bloqueados.iter().any(|b| b == chat);
        let mut comunes: Vec<(String, String, String)> = Vec::new();
        for (gid, g) in &e.info_grupos {
            if g.participantes.iter().any(|(j, _)| mismo_usuario(&e.normalizar(j), chat)) {
                let titulo = if g.asunto.is_empty() { e.nombre_de(gid) } else { g.asunto.clone() };
                comunes.push((gid.clone(), titulo, nombres_participantes(&e, g)));
            }
        }
        comunes.sort_by_key(|c| c.1.to_lowercase());
        (ic.map(|i| i.info), bloqueado, comunes)
    };

    avatar_grande(app, ui, chat, "Ver foto");
    centrado(ui, nombre, fuente(22.0), TEXTO());
    if let Some(num) = numero_de(chat) {
        if num != nombre {
            centrado(ui, &num, fuente(15.0), GRIS());
        }
    }
    ui.add_space(6.0);
    match botones_redondos(ui, &[(iconos::llamada, "Llamar"), (iconos::videollamada, "Video"), (iconos::buscar, "Buscar")]) {
        Some(k @ (0 | 1)) => app.enviar(Comando::Llamar { jid: chat.to_string(), video: k == 1 }),
        Some(_) => abrir_busqueda(app, &ctx, chat),
        None => {}
    }
    ui.add_space(10.0);
    banda(ui);

    // "Info."
    if let Some(t) = info.filter(|t| !t.trim().is_empty()) {
        ui.add_space(14.0);
        parrafo(ui, "Info.", fuente(13.5), GRIS());
        ui.add_space(4.0);
        parrafo(ui, &t, fuente(15.0), TEXTO());
        ui.add_space(14.0);
        banda(ui);
    }

    filas_archivos_y_ajustes(app, ui, chat, mensajes, false);
    banda(ui);

    // Grupos en común.
    if !comunes.is_empty() {
        let t = if comunes.len() == 1 { "1 grupo en común".to_string() } else { format!("{} grupos en común", comunes.len()) };
        titulo_seccion(ui, &t);
        for (gid, titulo, miembros) in &comunes {
            if fila_avatar(app, ui, gid, titulo, miembros, None).clicked() {
                app.abrir_chat(gid);
            }
        }
        banda(ui);
    }

    // Acciones.
    accion_favoritos_lista_exportar_vaciar(app, ui, chat);
    let t_bloq = if bloqueado { format!("Desbloquear a {nombre}") } else { format!("Bloquear a {nombre}") };
    if fila(ui, Some(ico_prohibido), &t_bloq, None, ROJO(), None).clicked() {
        pedir_confirmacion(
            &ctx,
            Confirmacion::Bloquear { jid: chat.to_string(), nombre: nombre.to_string(), bloquear: !bloqueado },
        );
    }
    if fila(ui, Some(ico_reportar), &format!("Reportar a {nombre}"), None, ROJO(), None).clicked() {
        avisar(app, "Reportar no está disponible en este cliente");
    }
    if fila(ui, Some(iconos::papelera), "Eliminar chat", None, ROJO(), None).clicked() {
        pedir_confirmacion(&ctx, Confirmacion::EliminarChat { chat: chat.to_string() });
    }
}

/// Abre el panel "Buscar mensajes" con el foco en el campo.
fn abrir_busqueda(app: &mut App, ctx: &egui::Context, chat: &str) {
    abrir_panel(ctx, chat, PanelDer::Buscar);
    app.buscar_en_chat = Some(String::new());
    ctx.memory_mut(|m| m.request_focus(Id::new("buscar_en_chat")));
}

/// Archivos (con tira de miniaturas), destacados, notificaciones, temporales, chat limitado,
/// estilo, cifrado (y permisos en grupos).
fn filas_archivos_y_ajustes(app: &mut App, ui: &mut Ui, chat: &str, mensajes: &[Mensaje], grupo: bool) {
    let ctx = ui.ctx().clone();
    let total = mensajes.iter().filter(|m| es_visual(m) || es_documento(m) || es_enlace(m)).count();
    let num = if total > 0 { Some(total.to_string()) } else { None };
    if fila(ui, Some(ico_archivos), "Archivos, enlaces y documentos", None, TEXTO(), num.as_deref()).clicked() {
        entrar_panel(&ctx, chat, PanelDer::Archivos);
    }
    // Tira de miniaturas (las 3 más recientes).
    let visuales: Vec<&Mensaje> = mensajes.iter().rev().filter(|m| es_visual(m)).take(3).collect();
    if !visuales.is_empty() {
        let ancho = ui.available_width();
        let lado = ((ancho - 60.0 - 2.0 * 8.0) / 3.0).clamp(40.0, 110.0);
        let (rf, _) = ui.allocate_exact_size(vec2(ancho, lado + 12.0), Sense::hover());
        for (k, m) in visuales.iter().enumerate() {
            if let Some(md) = &m.media {
                let rc = Rect::from_min_size(pos2(rf.left() + 30.0 + k as f32 * (lado + 8.0), rf.top()), Vec2::splat(lado));
                celda_media(app, ui, rc, m, md);
            }
        }
    }
    let n_dest = mensajes.iter().filter(|m| m.destacado && !m.eliminado).count();
    let dest = if n_dest > 0 { Some(n_dest.to_string()) } else { None };
    if fila(ui, Some(ico_estrella_contorno), "Mensajes destacados", None, TEXTO(), dest.as_deref()).clicked() {
        entrar_panel(&ctx, chat, PanelDer::Destacados);
    }
    banda(ui);
    if fila(ui, Some(iconos::campana), "Ajustes de notificaciones", None, TEXTO(), None).clicked() {
        entrar_panel(&ctx, chat, PanelDer::Notificaciones);
    }
    if grupo && fila(ui, Some(ico_paleta), "Estilo del chat", None, TEXTO(), None).clicked() {
        entrar_panel(&ctx, chat, PanelDer::Estilo);
    }
    if grupo {
        let r = fila(
            ui,
            Some(iconos::candado),
            "Cifrado",
            Some("Los mensajes están cifrados de extremo a extremo. Haz clic para obtener más información."),
            TEXTO(),
            None,
        );
        if r.clicked() {
            entrar_panel(&ctx, chat, PanelDer::Cifrado);
        }
    }
    let temp = texto_temporal(temporal_de(app, chat));
    if fila(ui, Some(iconos::reloj), "Mensajes temporales", Some(temp), TEXTO(), None).clicked() {
        entrar_panel(&ctx, chat, PanelDer::Temporales);
    }
    if fila(ui, Some(ico_chat_limitado), "Chat limitado", Some("Desactivado"), TEXTO(), None).clicked() {
        entrar_panel(&ctx, chat, PanelDer::ChatLimitado);
    }
    if grupo {
        if fila(ui, Some(ico_engranaje), "Permisos del grupo", None, TEXTO(), None).clicked() {
            entrar_panel(&ctx, chat, PanelDer::Permisos);
        }
    } else {
        if fila(ui, Some(ico_paleta), "Estilo del chat", None, TEXTO(), None).clicked() {
            entrar_panel(&ctx, chat, PanelDer::Estilo);
        }
        let r = fila(
            ui,
            Some(iconos::candado),
            "Cifrado",
            Some("Los mensajes están cifrados de extremo a extremo. Haz clic para verificarlo."),
            TEXTO(),
            None,
        );
        if r.clicked() {
            entrar_panel(&ctx, chat, PanelDer::Cifrado);
        }
    }
}

// ---- Sub-panel: Archivos, enlaces y documentos ----

fn archivos(app: &mut App, ui: &mut Ui, mensajes: &[Mensaje]) {
    use chrono::Datelike;
    let ctx = ui.ctx().clone();
    let id_pest = Id::new("pestana_archivos");
    let mut pest = ctx.data(|d| d.get_temp::<usize>(id_pest)).unwrap_or(0).min(2);

    // Pestañas.
    let ancho = ui.available_width();
    let (rt, _) = ui.allocate_exact_size(vec2(ancho, 48.0), Sense::hover());
    let w = rt.width() / 3.0;
    for (k, nombre) in ["Archivos", "Documentos", "Enlaces"].iter().enumerate() {
        let rk = Rect::from_min_size(pos2(rt.left() + k as f32 * w, rt.top()), vec2(w, rt.height()));
        let resp = ui
            .interact(rk, ui.id().with(("pestana_archivos", k)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let sel = pest == k;
        if resp.hovered() {
            ui.painter().rect_filled(rk, 0.0, HOVER());
        }
        ui.painter().text(rk.center(), Align2::CENTER_CENTER, *nombre, fuente(14.5), if sel { VERDE() } else { GRIS() });
        if sel {
            ui.painter().rect_filled(Rect::from_min_max(pos2(rk.left() + 8.0, rk.bottom() - 3.0), pos2(rk.right() - 8.0, rk.bottom())), 1.5, VERDE());
        }
        if resp.clicked() {
            pest = k;
        }
    }
    ui.painter().hline(rt.x_range(), rt.bottom(), Stroke::new(1.0, DIVISOR()));
    ctx.data_mut(|d| d.insert_temp(id_pest, pest));

    if let Some(primero) = mensajes.iter().find(|m| m.ts > 0) {
        ui.add_space(12.0);
        let fecha = fecha_local(primero.ts).map(|t| t.format("%-d/%-m/%Y").to_string()).unwrap_or_default();
        centrado(ui, &format!("Usa WhatsApp en tu teléfono para ver mensajes anteriores al {fecha}."), fuente(13.0), GRIS());
    }

    let elegidos: Vec<&Mensaje> = mensajes
        .iter()
        .rev()
        .filter(|m| match pest {
            0 => es_visual(m),
            1 => es_documento(m),
            _ => es_enlace(m),
        })
        .collect();
    if elegidos.is_empty() {
        ui.add_space(40.0);
        let t = match pest {
            0 => "No hay archivos",
            1 => "No hay documentos",
            _ => "No hay enlaces",
        };
        centrado(ui, t, fuente(14.0), GRIS());
    }

    // Agrupados por mes.
    let anio_actual = chrono::Local::now().year();
    let mut grupos: Vec<(String, Vec<&Mensaje>)> = Vec::new();
    for m in elegidos {
        let titulo = match fecha_local(m.ts) {
            Some(t) if t.year() == anio_actual => MESES[t.month0() as usize].to_string(),
            Some(t) => format!("{} DE {}", MESES[t.month0() as usize], t.year()),
            None => String::new(),
        };
        match grupos.last_mut() {
            Some((t, v)) if *t == titulo => v.push(m),
            _ => grupos.push((titulo, vec![m])),
        }
    }
    for (titulo, lista) in &grupos {
        titulo_seccion(ui, titulo);
        if pest == 0 {
            let lado = ((ancho - 32.0 - 2.0 * 4.0) / 3.0).max(40.0);
            for trio in lista.chunks(3) {
                let (rf, _) = ui.allocate_exact_size(vec2(ancho, lado + 4.0), Sense::hover());
                for (k, m) in trio.iter().enumerate() {
                    if let Some(md) = &m.media {
                        let rc = Rect::from_min_size(pos2(rf.left() + 16.0 + k as f32 * (lado + 4.0), rf.top()), Vec2::splat(lado));
                        celda_media(app, ui, rc, m, md);
                    }
                }
            }
        } else {
            for m in lista {
                let (r, resp) = ui.allocate_exact_size(vec2(ancho, 64.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, 0.0, HOVER());
                }
                let w = r.width() - 110.0;
                if pest == 1 {
                    let Some(md) = &m.media else { continue };
                    iconos::documento(ui.painter(), pos2(r.left() + 42.0, r.center().y), 30.0, GRIS_ICONO());
                    let nombre = if md.nombre.is_empty() { "Documento" } else { md.nombre.as_str() };
                    pintar_linea(ui, pos2(r.left() + 76.0, r.center().y - 20.0), nombre, fuente(15.0), TEXTO(), w);
                    let sub = format!("{} · {}", tamano(md.file_length), hora_lista(m.ts));
                    pintar_linea(ui, pos2(r.left() + 76.0, r.center().y + 2.0), &sub, fuente(13.0), GRIS(), w);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        abrir_media(app, &m.id, md);
                    }
                } else {
                    let enlace = enlace_de(&m.texto).unwrap_or_default();
                    iconos::enlace(ui.painter(), pos2(r.left() + 42.0, r.center().y), 24.0, GRIS_ICONO());
                    pintar_linea(ui, pos2(r.left() + 76.0, r.center().y - 20.0), &enlace, fuente(14.5), AZUL_VISTO(), w);
                    pintar_linea(ui, pos2(r.left() + 76.0, r.center().y + 2.0), &m.texto, fuente(13.0), GRIS(), w);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Abrir enlace").clicked() {
                        let url = if enlace.starts_with("www.") { format!("https://{enlace}") } else { enlace };
                        if std::process::Command::new("xdg-open").arg(&url).spawn().is_err() {
                            ctx.copy_text(url);
                            avisar(app, "No se pudo abrir el enlace: se copió al portapapeles");
                        }
                    }
                }
            }
        }
    }

    ui.add_space(24.0);
    let ancho = ui.available_width();
    let mut job = egui::text::LayoutJob::simple("Visualiza los archivos multimedia de todos los chats.".into(), fuente(14.0), VERDE(), (ancho - 24.0).max(60.0));
    job.halign = egui::Align::Center;
    let g = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(vec2(ancho, g.size().y + 10.0), Sense::hover());
    let rl = Rect::from_center_size(r.center(), g.size() + vec2(8.0, 6.0));
    let resp = ui
        .interact(rl, ui.id().with("ver_multimedia_todos"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().galley(pos2(r.center().x, r.center().y - g.size().y / 2.0), g, VERDE());
    if resp.clicked() {
        app.multimedia_abierto = true;
    }
}

// ---- Sub-panel: Mensajes destacados ----

fn destacados(app: &mut App, ui: &mut Ui, chat: &str, mensajes: &[Mensaje]) {
    let ctx = ui.ctx().clone();
    let lista: Vec<&Mensaje> = mensajes.iter().rev().filter(|m| m.destacado && !m.eliminado).collect();
    if lista.is_empty() {
        ui.add_space(70.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 36.0, FONDO_RIEL());
        ico_estrella(ui.painter(), r.center(), 40.0, GRIS_ICONO());
        ui.add_space(12.0);
        centrado(ui, "No hay mensajes destacados", fuente(15.0), GRIS());
        return;
    }
    let autores: Vec<String> = {
        let e = app.estado.lock().unwrap();
        lista
            .iter()
            .map(|m| {
                if m.de_mi {
                    "Tú".to_string()
                } else if !m.autor.is_empty() {
                    m.autor.clone()
                } else if !m.autor_jid.is_empty() {
                    e.nombre_de(&m.autor_jid)
                } else {
                    e.nombre_de(chat)
                }
            })
            .collect()
    };
    for (m, autor) in lista.iter().zip(autores.iter()) {
        let ancho = ui.available_width();
        let (r, resp) = ui.allocate_exact_size(vec2(ancho, 76.0), Sense::click());
        if !ui.is_rect_visible(r) {
            continue;
        }
        if resp.hovered() {
            ui.painter().rect_filled(r, 0.0, HOVER());
        }
        ui.painter().hline((r.left() + 30.0)..=(r.right() - 16.0), r.bottom() - 0.5, Stroke::new(1.0, DIVISOR()));
        let fecha = hora_lista(m.ts);
        let gf = ui.painter().layout_no_wrap(fecha, fuente(12.5), GRIS());
        let xf = r.right() - 24.0 - gf.size().x;
        ui.painter().galley(pos2(xf, r.top() + 14.0), gf, GRIS());
        ico_estrella(ui.painter(), pos2(xf - 12.0, r.top() + 22.0), 12.0, GRIS_ICONO());
        pintar_linea(ui, pos2(r.left() + 30.0, r.top() + 12.0), autor, negrita(14.5), TEXTO(), (xf - 24.0 - r.left() - 30.0).max(30.0));
        pintar_linea(ui, pos2(r.left() + 30.0, r.top() + 40.0), &m.resumen(), fuente(14.0), GRIS(), r.width() - 60.0);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            ir_a_mensaje(&ctx, &m.id);
        }
    }
}

// ---- Sub-panel: Notificaciones ----

fn notificaciones(app: &mut App, ui: &mut Ui, chat: &str) {
    let ctx = ui.ctx().clone();
    let (silenciado, hasta, llamadas) = app.estado.lock().unwrap().datos.chats.get(chat).map(|c| (c.silenciado, c.silencio_hasta, c.sin_llamadas)).unwrap_or_default();
    titulo_seccion(ui, "Mensajes");
    let sub = silenciado.then(|| super::chats::texto_silencio(hasta));
    if fila_interruptor(ui, "Silenciar notificaciones", sub.as_deref(), silenciado, true).clicked() {
        accion_chat(app, chat, AccionChat::Silenciar(if silenciado { 0 } else { -1 }));
    }
    banda(ui);
    titulo_seccion(ui, "Llamadas");
    if fila_interruptor(ui, "Silenciar llamadas", Some("No suenan ni avisan en este equipo."), llamadas, true).clicked() {
        app.estado.lock().unwrap().chat_mut(chat).sin_llamadas = !llamadas;
    }
    banda(ui);
    titulo_seccion(ui, "Tono de llamada");
    let id_tono = Id::new(("tono_llamada", chat));
    let mut tono = ctx.data(|d| d.get_temp::<usize>(id_tono)).unwrap_or(0).min(TONOS.len() - 1);
    let antes = tono;
    let ancho = ui.available_width();
    ui.horizontal(|ui| {
        ui.add_space(30.0);
        egui::ComboBox::from_id_salt(("combo_tono", chat))
            .width((ancho - 60.0).max(120.0))
            .selected_text(TONOS[tono])
            .show_ui(ui, |ui| {
                for (k, t) in TONOS.iter().enumerate() {
                    ui.selectable_value(&mut tono, k, *t);
                }
            });
    });
    if tono != antes {
        ctx.data_mut(|d| d.insert_temp(id_tono, tono));
    }
}

// ---- Sub-panel: Chat limitado ----

fn chat_limitado(app: &mut App, ui: &mut Ui) {
    ui.add_space(16.0);
    ilustracion(ui, ico_chat_limitado);
    centrado(ui, "Limita lo que las personas en este chat pueden hacer con los mensajes", fuente(17.0), TEXTO());
    ui.add_space(10.0);
    parrafo_enlace(
        ui,
        "Puedes desactivar algunas funciones estándar de WhatsApp para tus chats más confidenciales. ",
        "Más información",
        true,
    );
    ui.add_space(12.0);
    banda(ui);
    if fila_interruptor(ui, "Chat limitado", Some("Cambia este ajuste en tu teléfono principal."), false, false).clicked() {
        avisar(app, "Cambia este ajuste en tu teléfono principal.");
    }
    banda(ui);
    titulo_seccion(ui, "Si esta opción está activada, las personas:");
    let puntos: [(Icono, &str); 3] = [
        (iconos::foto, "No podrán guardar automáticamente los archivos multimedia de este chat en la galería de sus dispositivos."),
        (iconos::descarga, "No se puede exportar el chat"),
        (iconos::meta_ai, "No se pueden usar las funciones de Meta AI en este chat"),
    ];
    for (ico, texto) in puntos {
        punto(ui, ico, texto, None);
    }
    punto(
        ui,
        iconos::comunidades,
        "No podrán usar dispositivos vinculados en este chat. Esto ayuda a evitar que las personas en el chat usen \
         agentes de IA o clientes no oficiales para acceder a él. ",
        Some("Más información"),
    );
    ui.add_space(8.0);
    banda(ui);
    titulo_seccion(ui, "Nuestra promesa de privacidad");
    parrafo(
        ui,
        "Tus mensajes y llamadas personales están protegidos con el cifrado de extremo a extremo. Nadie fuera del \
         chat, ni siquiera WhatsApp, puede leerlos, escucharlos ni compartirlos.",
        fuente(14.0),
        GRIS(),
    );
}

/// Punto de una lista con icono a la izquierda.
fn punto(ui: &mut Ui, ico: Icono, texto: &str, enlace: Option<&str>) {
    let ancho = ui.available_width();
    let mut job = LayoutJob::default();
    job.wrap.max_width = (ancho - 80.0 - 30.0).max(50.0);
    job.append(texto, 0.0, TextFormat { font_id: fuente(14.5), color: TEXTO(), ..Default::default() });
    if let Some(e) = enlace {
        job.append(e, 0.0, TextFormat { font_id: fuente(14.5), color: VERDE(), ..Default::default() });
    }
    let g = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(vec2(ancho, g.size().y.max(24.0) + 16.0), Sense::hover());
    ico(ui.painter(), pos2(r.left() + 40.0, r.top() + 8.0 + 11.0), 20.0, GRIS_ICONO());
    ui.painter().galley(pos2(r.left() + 76.0, r.top() + 8.0), g, TEXTO());
}

// ---- Sub-panel: Cifrado ("Confirmar código de seguridad") ----

fn cifrado(app: &mut App, ui: &mut Ui, nombre: &str) {
    ui.add_space(16.0);
    centrado(ui, &format!("Tú, {nombre}"), fuente(15.0), GRIS());
    ui.add_space(12.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 220.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 100.0, Color32::WHITE);
    iconos::candado(ui.painter(), r.center(), 90.0, FONDO());
    ui.add_space(14.0);
    // No inventamos el código: la clave de identidad no está disponible en esta interfaz.
    centrado(
        ui,
        "El código de seguridad no está disponible en este dispositivo vinculado. Para confirmarlo, ábrelo desde tu teléfono principal.",
        fuente(14.0),
        TEXTO(),
    );
    ui.add_space(10.0);
    parrafo_enlace(
        ui,
        &format!(
            "Para verificar que los mensajes y las llamadas con {nombre} están cifrados de extremo a extremo, \
             escanea este código en su dispositivo. También puedes comparar el número anterior. "
        ),
        "Más información",
        true,
    );
    ui.add_space(18.0);
    let ancho = ui.available_width();
    let (rb, _) = ui.allocate_exact_size(vec2(ancho, 44.0), Sense::hover());
    let mut hijo = ui.new_child(
        UiBuilder::new()
            .id_salt("botones_cifrado")
            .max_rect(rb)
            .layout(Layout::left_to_right(Align::Center)),
    );
    hijo.spacing_mut().item_spacing = vec2(12.0, 0.0);
    hijo.add_space((ancho - 300.0).max(0.0) / 2.0);
    let a = boton_pildora(&mut hijo, "Escanear código", false).clicked();
    let b = boton_pildora(&mut hijo, "Subir código", false).clicked();
    if a || b {
        avisar(app, "Verificar el código de seguridad no está disponible en este cliente");
    }
}

// ---- Sub-panel: Edita el contacto ----

#[derive(Clone, Default)]
struct EdContacto {
    chat: String,
    nombre: String,
    apellido: String,
}

fn id_ed_contacto() -> Id {
    Id::new("editar_contacto")
}

fn editar_contacto(app: &mut App, ui: &mut Ui, chat: &str, nombre: &str) {
    let ctx = ui.ctx().clone();
    let mut ed: EdContacto = ctx
        .data(|d| d.get_temp::<EdContacto>(id_ed_contacto()))
        .filter(|e| e.chat == chat)
        .unwrap_or_else(|| {
            let limpio = if nombre.starts_with('+') { "" } else { nombre };
            let (n, a) = limpio.split_once(' ').unwrap_or((limpio, ""));
            EdContacto { chat: chat.to_string(), nombre: n.to_string(), apellido: a.to_string() }
        });
    ui.add_space(10.0);
    campo(ui, "Nombre", &mut ed.nombre, Id::new("ed_contacto_nombre"));
    campo(ui, "Apellido", &mut ed.apellido, Id::new("ed_contacto_apellido"));

    // País + teléfono (solo lectura).
    let numero = numero_de(chat).unwrap_or_default();
    let pais = numero.split(' ').next().filter(|p| *p == "+57").map(|_| "CO +57").unwrap_or("");
    let ancho = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(ancho, 64.0), Sense::hover());
    let p = ui.painter();
    p.text(pos2(r.left() + 30.0, r.top() + 12.0), Align2::LEFT_CENTER, "País", fuente(13.0), GRIS());
    p.text(pos2(r.left() + 30.0, r.top() + 38.0), Align2::LEFT_CENTER, pais, fuente(15.5), TEXTO());
    p.hline((r.left() + 30.0)..=(r.left() + 110.0), r.bottom() - 6.0, Stroke::new(1.0, super::BORDE()));
    p.text(pos2(r.left() + 130.0, r.top() + 12.0), Align2::LEFT_CENTER, "Teléfono", fuente(13.0), GRIS());
    let solo_num = numero.split_once(' ').map(|(_, resto)| resto.to_string()).unwrap_or(numero.clone());
    p.text(pos2(r.left() + 130.0, r.top() + 38.0), Align2::LEFT_CENTER, solo_num, fuente(15.5), TEXTO());
    p.hline((r.left() + 130.0)..=(r.right() - 70.0), r.bottom() - 6.0, Stroke::new(1.0, super::BORDE()));
    iconos::check(p, pos2(r.right() - 86.0, r.top() + 38.0), 18.0, VERDE());
    let quitar = boton_icono(ui, pos2(r.right() - 46.0, r.top() + 38.0), 14.0, "quitar_numero", |p, c, col| {
        p.circle_stroke(c, 9.0, Stroke::new(1.5, col));
        p.hline((c.x - 4.5)..=(c.x + 4.5), c.y, Stroke::new(1.5, col));
    })
    .on_hover_text("Quitar número de teléfono");
    if quitar.clicked() {
        avisar(app, "Cambiar el número de un contacto no está disponible en este cliente");
    }
    parrafo(ui, "Este número de teléfono está en WhatsApp.", fuente(13.5), GRIS());
    ui.add_space(8.0);
    if fila_interruptor(
        ui,
        "Sincronizar contacto con el teléfono",
        Some("Se añadirá este contacto a la libreta de contactos de tu teléfono."),
        true,
        false,
    )
    .clicked()
    {
        avisar(app, "Cambia este ajuste en tu teléfono principal.");
    }
    if fila(ui, Some(iconos::persona), "Añadir nombre de usuario", None, TEXTO(), None).clicked() {
        avisar(app, "Los nombres de usuario todavía no están disponibles en este cliente");
    }
    ui.add_space(70.0);
    ctx.data_mut(|d| d.insert_temp(id_ed_contacto(), ed));
}

/// Campo de texto con etiqueta gris y subrayado (verde con foco).
fn campo(ui: &mut Ui, etiqueta: &str, valor: &mut String, id: Id) {
    let ancho = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(ancho, 64.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 30.0, r.top() + 12.0), Align2::LEFT_CENTER, etiqueta, fuente(13.0), GRIS());
    let rc = Rect::from_min_max(pos2(r.left() + 30.0, r.top() + 22.0), pos2(r.right() - 30.0, r.bottom() - 6.0));
    let mut hijo = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rc).layout(Layout::left_to_right(Align::Center)));
    let resp = hijo.add(
        egui::TextEdit::singleline(valor)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(fuente(15.5))
            .text_color(TEXTO())
            .desired_width(rc.width()),
    );
    let (grosor, color) = if resp.has_focus() { (2.0, VERDE()) } else { (1.0, super::BORDE()) };
    ui.painter().hline(rc.x_range(), rc.bottom(), Stroke::new(grosor, color));
}

/// "Guardar contacto": cambia el nombre en este dispositivo.
fn guardar_contacto(app: &mut App, ctx: &egui::Context, chat: &str) {
    let Some(ed) = ctx.data(|d| d.get_temp::<EdContacto>(id_ed_contacto())).filter(|e| e.chat == chat) else {
        volver_panel(ctx);
        return;
    };
    let completo = format!("{} {}", ed.nombre.trim(), ed.apellido.trim()).trim().to_string();
    if completo.is_empty() {
        avisar(app, "Escribe un nombre");
        return;
    }
    {
        let mut e = app.estado.lock().unwrap();
        e.poner_nombre(chat, &completo, true);
        if let Some(c) = e.datos.chats.get_mut(chat) {
            c.nombre = Some(completo.clone());
        }
        e.sucio = true;
    }
    ctx.data_mut(|d| d.insert_temp(id_ed_contacto(), EdContacto::default()));
    avisar(app, "Contacto guardado en este dispositivo");
    volver_panel(ctx);
}

// ---------------------------------------------------------------------------
// 3.9 Info. del grupo y Permisos
// ---------------------------------------------------------------------------

/// Miembro de un grupo ya preparado para dibujar.
struct Miembro {
    jid: String,
    nombre: String,
    sub: String,
    admin: bool,
    soy_yo: bool,
}

fn miembros_de(e: &Estado, g: &InfoGrupo) -> Vec<Miembro> {
    let yo = e.datos.yo.clone();
    let mut v: Vec<Miembro> = g
        .participantes
        .iter()
        .map(|(j, admin)| {
            let n = e.normalizar(j);
            let soy_yo = mismo_usuario(&n, &yo);
            let nombre = if soy_yo { "Tú".to_string() } else { e.nombre_de(&n) };
            let sub = numero_de(&n).filter(|num| *num != nombre).unwrap_or_default();
            Miembro { jid: n, nombre, sub, admin: *admin, soy_yo }
        })
        .collect();
    // "Tú" primero, luego administradores y el resto por nombre.
    v.sort_by(|a, b| {
        b.soy_yo
            .cmp(&a.soy_yo)
            .then(b.admin.cmp(&a.admin))
            .then(a.nombre.to_lowercase().cmp(&b.nombre.to_lowercase()))
    });
    v
}

fn info_grupo(app: &mut App, ui: &mut Ui, chat: &str, nombre: &str, mensajes: &[Mensaje]) {
    let ctx = ui.ctx().clone();
    pedir_info_grupo(app, &ctx, chat);
    let (g, miembros, pie) = {
        let e = app.estado.lock().unwrap();
        let g = e.info_grupos.get(chat).cloned();
        let miembros = g.as_ref().map(|g| miembros_de(&e, g)).unwrap_or_default();
        let pie = g.as_ref().filter(|g| g.creado > 0).map(|g| {
            let quien = if g.creador.is_empty() {
                String::new()
            } else if mismo_usuario(&e.normalizar(&g.creador), &e.datos.yo) {
                "por ti".to_string()
            } else {
                format!("por {}", e.nombre_de(&g.creador))
            };
            let fecha = fecha_local(g.creado).map(|t| t.format("%-d/%-m/%Y").to_string()).unwrap_or_default();
            let quien = if quien.is_empty() { String::new() } else { format!(" {quien}") };
            // "p.m." ya trae su punto final.
            format!("Grupo creado{quien}, el {fecha} a la(s) {}.", hora_corta(g.creado).trim_end_matches('.'))
        });
        (g, miembros, pie)
    };
    let n = miembros.len();
    let asunto = g.as_ref().map(|g| g.asunto.clone()).filter(|a| !a.is_empty()).unwrap_or_else(|| nombre.to_string());

    avatar_grande(app, ui, chat, "Ver foto del perfil del grupo");
    // Asunto + lápiz.
    let ancho = ui.available_width();
    let g_asunto = ui.painter().layout(asunto.clone(), fuente(22.0), TEXTO(), (ancho - 120.0).max(60.0));
    let (ra, _) = ui.allocate_exact_size(vec2(ancho, g_asunto.size().y + 8.0), Sense::hover());
    let x0 = ra.center().x - g_asunto.size().x / 2.0;
    let fin = x0 + g_asunto.size().x;
    ui.painter().galley(pos2(x0, ra.top() + 4.0), g_asunto, TEXTO());
    let lapiz = boton_icono(ui, pos2(fin + 22.0, ra.center().y), 15.0, "editar_asunto", |p, c, col| iconos::lapiz(p, c, 18.0, col))
        .on_hover_text("Editar asunto del grupo");
    if lapiz.clicked() {
        super::grupos::editar_texto(chat, true, &asunto);
    }
    // "Grupo · N miembros".
    if g.is_some() {
        let mut job = LayoutJob::default();
        job.halign = Align::Center;
        job.append("Grupo · ", 0.0, TextFormat { font_id: fuente(15.0), color: GRIS(), ..Default::default() });
        let miembros_txt = if n == 1 { "1 miembro".to_string() } else { format!("{n} miembros") };
        job.append(&miembros_txt, 0.0, TextFormat { font_id: fuente(15.0), color: VERDE(), ..Default::default() });
        let gl = ui.painter().layout_job(job);
        let (rl, _) = ui.allocate_exact_size(vec2(ancho, gl.size().y + 6.0), Sense::hover());
        ui.painter().galley(pos2(rl.center().x, rl.top() + 3.0), gl, GRIS());
    } else {
        centrado(ui, "Cargando info. del grupo…", fuente(14.0), GRIS());
    }
    ui.add_space(6.0);
    let con_llamadas = n > 1;
    let botones: Vec<(Icono, &str)> = if con_llamadas {
        vec![
            (iconos::llamada as Icono, "Llamar"),
            (iconos::videollamada, "Video"),
            (iconos::agregar_contacto, "Añadir"),
            (iconos::buscar, "Buscar"),
        ]
    } else {
        vec![(iconos::agregar_contacto as Icono, "Añadir"), (iconos::buscar, "Buscar")]
    };
    if let Some(k) = botones_redondos(ui, &botones) {
        match botones[k].1 {
            "Llamar" | "Video" => avisar(app, "Las llamadas de grupo todavía no están disponibles en este cliente"),
            "Añadir" => super::grupos::anadir_miembros(chat),
            _ => abrir_busqueda(app, &ctx, chat),
        }
    }
    ui.add_space(10.0);
    banda(ui);

    // Descripción.
    let desc = g.as_ref().map(|g| g.descripcion.clone()).unwrap_or_default();
    if desc.trim().is_empty() {
        let r = fila_ext(ui, Some((iconos::lapiz as Icono, VERDE())), "Añadir descripción del grupo", None, VERDE(), None)
            .on_hover_text("Editar descripción del grupo");
        if r.clicked() {
            super::grupos::editar_texto(chat, false, "");
        }
    } else {
        ui.add_space(14.0);
        parrafo(ui, &desc, fuente(15.0), TEXTO());
        if fila(ui, Some(iconos::lapiz), "Editar descripción", None, VERDE(), None).clicked() {
            super::grupos::editar_texto(chat, false, &desc);
        }
        ui.add_space(6.0);
    }
    banda(ui);

    filas_archivos_y_ajustes(app, ui, chat, mensajes, true);
    banda(ui);
    if fila(ui, Some(iconos::foto), "Cambiar la foto del grupo", None, TEXTO(), None).clicked() {
        let (tx, grupo) = (app.tx.clone(), chat.to_string());
        std::thread::spawn(move || {
            let filtros: &[crate::sistema::Filtro] = &[("Imágenes", &["jpg", "jpeg", "png", "webp"])];
            match crate::sistema::elegir_archivo("Elige la foto del grupo", filtros, dirs::picture_dir().as_deref()) {
                Ok(Some(ruta)) => {
                    let _ = tx.send(Comando::Grupo { jid: grupo, cambio: crate::grupos::Cambio::Foto(ruta) });
                }
                Ok(None) => {}
                Err(e) => crate::estado::avisar_global(e),
            }
        });
    }
    if fila(ui, Some(iconos::comunidades), "Añadir grupo a una comunidad", Some("Reúne a los miembros en grupos por temas."), TEXTO(), None)
        .clicked()
    {
        avisar(app, "Las comunidades todavía no están disponibles en este cliente");
    }
    if fila(
        ui,
        Some(iconos::grupo),
        "Crea un grupo similar",
        Some("Empieza con los mismos miembros. Puedes añadir o quitar personas."),
        TEXTO(),
        None,
    )
    .clicked()
    {
        // Mismo asistente que "Nuevo grupo", con los miembros ya elegidos.
        let v: Vec<String> = miembros.iter().filter(|m| !m.soy_yo).map(|m| m.jid.clone()).collect();
        super::chats::guardar(&ctx, "grupo-miembros", v);
        super::chats::abrir_vista(&ctx, super::chats::Vista::NuevoGrupo);
    }
    banda(ui);

    // Miembros.
    if g.is_some() {
        let t = if n == 1 { "1 miembro".to_string() } else { format!("{n} miembros") };
        titulo_seccion(ui, &t);
    }
    let r = fila_ext(ui, Some((iconos::agregar_contacto as Icono, VERDE())), "Añadir miembro", None, TEXTO(), None);
    if r.clicked() {
        super::grupos::anadir_miembros(chat);
    }
    let r = fila_ext(ui, Some((iconos::enlace as Icono, VERDE())), "Enlace de invitación al grupo", None, TEXTO(), None);
    if r.clicked() {
        super::grupos::enlace(app, chat);
    }
    for m in &miembros {
        let insignia = if m.admin { Some("Admin. del grupo") } else { None };
        let resp = fila_avatar(app, ui, &m.jid, &m.nombre, &m.sub, insignia);
        if !m.soy_yo && (resp.clicked() || resp.secondary_clicked()) {
            super::grupos::miembro(app, chat, &m.jid, &m.nombre);
        }
    }
    banda(ui);

    // Acciones.
    accion_favoritos_lista_exportar_vaciar(app, ui, chat);
    if fila(ui, Some(iconos::salir), "Salir del grupo", None, ROJO(), None).clicked() {
        pedir_confirmacion(&ctx, Confirmacion::SalirGrupo { jid: chat.to_string(), nombre: asunto.clone() });
    }
    if fila(ui, Some(ico_reportar), "Reportar grupo", None, ROJO(), None).clicked() {
        avisar(app, "Reportar no está disponible en este cliente");
    }
    if let Some(t) = pie {
        ui.add_space(16.0);
        centrado(ui, &t, fuente(13.0), GRIS());
    }
}

fn permisos(app: &mut App, ui: &mut Ui, chat: &str) {
    let ctx = ui.ctx().clone();
    use crate::grupos::{Cambio, Permiso};
    let (g, admins, soy_admin) = {
        let e = app.estado.lock().unwrap();
        let g = e.info_grupos.get(chat).cloned().unwrap_or_default();
        let admins: Vec<Miembro> = miembros_de(&e, &g).into_iter().filter(|m| m.admin).collect();
        let soy_admin = g.participantes.iter().any(|(j, a)| *a && mismo_usuario(j, &e.datos.yo));
        (g, admins, soy_admin)
    };
    let cambiar = |app: &mut App, p: Permiso| {
        if soy_admin {
            app.enviar(Comando::Grupo { jid: chat.into(), cambio: Cambio::Permiso(p, !g.permiso(p)) });
        } else {
            avisar(app, "Solo los administradores del grupo pueden cambiar esto");
        }
    };
    titulo_seccion(ui, "Los miembros pueden hacer lo siguiente:");
    let opciones: [(&str, Option<&str>, Permiso); 5] = [
        (
            "Editar ajustes del grupo",
            Some(
                "Se incluye el nombre, el ícono, la descripción, la duración de los mensajes temporales y la función \
                 para fijar mensajes y conservarlos o dejar de hacerlo.",
            ),
            Permiso::Editar,
        ),
        ("Enviar nuevos mensajes", None, Permiso::Enviar),
        ("Añadir a otros miembros", None, Permiso::Anadir),
        ("Enlace de invitación", None, Permiso::Enlace),
        ("Enviar historial de mensajes", Some("Se pueden enviar mensajes anteriores a los miembros nuevos."), Permiso::Historial),
    ];
    for (titulo, sub, permiso) in opciones {
        if fila_interruptor(ui, titulo, sub, g.permiso(permiso), true).clicked() {
            cambiar(app, permiso);
        }
    }
    banda(ui);
    titulo_seccion(ui, "Los administradores pueden hacer lo siguiente:");
    if fila_interruptor(
        ui,
        "Aprobar miembros nuevos",
        Some(
            "Cuando se activa esta opción, quienes administran el grupo deben aprobar a cualquier persona que quiera \
             unirse. Más información",
        ),
        g.permiso(Permiso::Aprobar),
        true,
    )
    .clicked()
    {
        cambiar(app, Permiso::Aprobar);
    }
    banda(ui);
    titulo_seccion(ui, "Administradores del grupo");
    let id_lista = Id::new(("ver_admins", chat));
    let ver = ctx.data(|d| d.get_temp::<bool>(id_lista)).unwrap_or(false);
    if fila(ui, Some(ico_engranaje), "Designar admins. del grupo", None, TEXTO(), None).clicked() {
        ctx.data_mut(|d| d.insert_temp(id_lista, !ver));
    }
    if ver {
        if admins.is_empty() {
            parrafo(ui, "No hay administradores.", fuente(14.0), GRIS());
        }
        for m in &admins {
            let _ = fila_avatar(app, ui, &m.jid, &m.nombre, &m.sub, Some("Admin. del grupo"));
        }
    }
}

// ---------------------------------------------------------------------------
// Info. del mensaje
// ---------------------------------------------------------------------------

fn info_mensaje(app: &App, ui: &mut Ui, chat: &str, mensajes: &[Mensaje], id: &str) {
    let Some(m) = mensajes.iter().find(|m| m.id == id) else {
        ui.add_space(40.0);
        centrado(ui, "Este mensaje ya no está disponible", fuente(14.0), GRIS());
        return;
    };
    // Vista previa de la burbuja.
    let ancho = ui.available_width();
    let max_w = (ancho * 0.75).max(120.0);
    let texto = if m.eliminado { "🚫 Eliminaste este mensaje".to_string() } else { m.resumen() };
    let g = ui.painter().layout(texto, fuente(14.5), TEXTO(), max_w - 20.0);
    let hora = ui.painter().layout_no_wrap(hora_corta(m.ts), fuente(11.0), HORA_BURBUJA());
    let bw = (g.size().x + 20.0).max(hora.size().x + 24.0);
    let bh = g.size().y + 30.0;
    ui.add_space(20.0);
    let (r, _) = ui.allocate_exact_size(vec2(ancho, bh + 10.0), Sense::hover());
    let b = Rect::from_min_size(pos2(r.right() - 30.0 - bw, r.top()), vec2(bw, bh));
    let burbuja = estilo_de(app, chat).burbuja;
    ui.painter().rect_filled(b, 8.0, burbuja);
    ui.painter().galley(b.min + vec2(10.0, 7.0), g, TEXTO());
    ui.painter().galley(pos2(b.right() - 8.0 - hora.size().x, b.bottom() - 4.0 - hora.size().y), hora, HORA_BURBUJA());
    ui.add_space(10.0);
    banda(ui);

    if m.fallido {
        let _ = fila_ext(ui, Some((iconos::info as Icono, ROJO())), "No se pudo enviar", None, ROJO(), None);
        return;
    }
    let estado = |nivel: u8| if m.envio >= nivel { "Sí" } else { "—" };
    let _ = fila_ext(ui, Some((iconos::doble_check as Icono, AZUL_VISTO())), "Leído", Some(estado(3)), TEXTO(), None);
    let _ = fila_ext(ui, Some((iconos::doble_check as Icono, GRIS_ICONO())), "Entregado", Some(estado(2)), TEXTO(), None);
    let enviado = if m.envio >= 1 { fecha_larga(m.ts) } else { "Pendiente".to_string() };
    let _ = fila_ext(ui, Some((iconos::check as Icono, GRIS_ICONO())), "Enviado", Some(&enviado), TEXTO(), None);
}

// ---------------------------------------------------------------------------
// Iconos propios (los que no están en iconos.rs)
// ---------------------------------------------------------------------------

fn trazo(t: f32, color: Color32) -> Stroke {
    Stroke::new((t * 0.08).max(1.2), color)
}

/// Puntos en la rejilla 24×24 de Material, escalados a `t` y centrados en `c`.
fn rejilla(c: Pos2, t: f32, v: &[(f32, f32)]) -> Vec<Pos2> {
    v.iter().map(|&(x, y)| pos2(c.x + (x - 12.0) / 24.0 * t, c.y + (y - 12.0) / 24.0 * t)).collect()
}

fn puntas_estrella(c: Pos2, t: f32) -> (Vec<Pos2>, Vec<Pos2>) {
    let mut fuera = Vec::new();
    let mut dentro = Vec::new();
    for k in 0..5 {
        let a = k as f32 * TAU / 5.0 - TAU / 4.0;
        fuera.push(pos2(c.x + a.cos() * t * 0.46, c.y + a.sin() * t * 0.46));
        let b = a + TAU / 10.0;
        dentro.push(pos2(c.x + b.cos() * t * 0.19, c.y + b.sin() * t * 0.19));
    }
    (fuera, dentro)
}

/// Estrella rellena (mensajes destacados).
pub fn ico_estrella(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let (fuera, dentro) = puntas_estrella(c, t);
    p.add(Shape::convex_polygon(dentro.clone(), color, Stroke::NONE));
    for k in 0..5 {
        let prev = dentro[(k + 4) % 5];
        p.add(Shape::convex_polygon(vec![prev, fuera[k], dentro[k]], color, Stroke::NONE));
    }
}

/// Estrella en contorno.
pub fn ico_estrella_contorno(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let (fuera, dentro) = puntas_estrella(c, t);
    let mut v = Vec::new();
    for k in 0..5 {
        v.push(fuera[k]);
        v.push(dentro[k]);
    }
    p.add(Shape::closed_line(v, trazo(t, color)));
}

pub fn ico_paleta(p: &Painter, c: Pos2, t: f32, color: Color32) {
    p.circle_stroke(c, t * 0.4, trazo(t, color));
    for (x, y) in [(8.0, 10.0), (12.0, 7.5), (16.0, 10.0)] {
        let q = rejilla(c, t, &[(x, y)])[0];
        p.circle_filled(q, t * 0.07, color);
    }
    let q = rejilla(c, t, &[(10.5, 15.5)])[0];
    p.circle_stroke(q, t * 0.09, trazo(t, color));
}

pub fn ico_calendario(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let r = Rect::from_center_size(c + vec2(0.0, t * 0.04), vec2(t * 0.72, t * 0.66));
    p.rect_stroke(r, t * 0.08, trazo(t, color), StrokeKind::Middle);
    p.hline(r.x_range(), r.top() + t * 0.18, trazo(t, color));
    for x in [r.left() + t * 0.2, r.right() - t * 0.2] {
        p.vline(x, (r.top() - t * 0.08)..=(r.top() + t * 0.06), trazo(t, color));
    }
    p.circle_filled(pos2(r.left() + t * 0.22, r.bottom() - t * 0.18), t * 0.05, color);
}

/// Flecha circular "↻" (restablecer).
pub fn ico_restablecer(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let r = t * 0.32;
    let pts: Vec<Pos2> = (0..=24)
        .map(|k| {
            let a = -TAU * 0.2 + k as f32 / 24.0 * TAU * 0.8;
            pos2(c.x + a.cos() * r, c.y + a.sin() * r)
        })
        .collect();
    p.add(Shape::line(pts, trazo(t, color)));
    let a = -TAU * 0.2;
    let punta = pos2(c.x + a.cos() * r, c.y + a.sin() * r);
    p.add(Shape::line(
        vec![punta + vec2(-t * 0.14, -t * 0.06), punta, punta + vec2(-t * 0.02, t * 0.15)],
        trazo(t, color),
    ));
}

/// Círculo tachado (bloquear).
pub fn ico_prohibido(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let r = t * 0.38;
    p.circle_stroke(c, r, trazo(t, color));
    let d = r * std::f32::consts::FRAC_1_SQRT_2;
    p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], trazo(t, color));
}

/// Círculo con una raya (vaciar chat).
pub fn ico_vaciar(p: &Painter, c: Pos2, t: f32, color: Color32) {
    p.circle_stroke(c, t * 0.38, trazo(t, color));
    p.hline((c.x - t * 0.2)..=(c.x + t * 0.2), c.y, trazo(t, color));
}

/// Banderín (reportar).
pub fn ico_reportar(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let s = trazo(t, color);
    let v = rejilla(c, t, &[(6.0, 21.0), (6.0, 4.0)]);
    p.line_segment([v[0], v[1]], s);
    p.add(Shape::closed_line(rejilla(c, t, &[(6.0, 4.5), (18.0, 4.5), (15.5, 8.5), (18.0, 12.5), (6.0, 12.5)]), s));
}

pub fn ico_corazon(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let v: Vec<Pos2> = (0..32)
        .map(|k| {
            let u = k as f32 / 32.0 * TAU;
            let x = 16.0 * u.sin().powi(3);
            let y = -(13.0 * u.cos() - 5.0 * (2.0 * u).cos() - 2.0 * (3.0 * u).cos() - (4.0 * u).cos());
            pos2(c.x + x / 16.0 * t * 0.4, c.y + y / 16.0 * t * 0.4 + t * 0.03)
        })
        .collect();
    p.add(Shape::closed_line(v, trazo(t, color)));
}

pub fn ico_lista(p: &Painter, c: Pos2, t: f32, color: Color32) {
    for k in 0..3 {
        let y = c.y + (k as f32 - 1.0) * t * 0.25;
        p.circle_filled(pos2(c.x - t * 0.3, y), t * 0.05, color);
        p.hline((c.x - t * 0.15)..=(c.x + t * 0.38), y, trazo(t, color));
    }
}

/// Carpeta con hoja (archivos, enlaces y documentos).
pub fn ico_archivos(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let s = trazo(t, color);
    p.add(Shape::closed_line(
        rejilla(c, t, &[(3.0, 6.0), (9.0, 6.0), (11.0, 8.0), (21.0, 8.0), (21.0, 19.0), (3.0, 19.0)]),
        s,
    ));
}

/// Burbuja con candado (chat limitado).
pub fn ico_chat_limitado(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let s = trazo(t, color);
    p.add(Shape::closed_line(
        rejilla(c, t, &[(4.0, 5.0), (20.0, 5.0), (20.0, 16.0), (9.0, 16.0), (5.0, 20.0), (5.0, 16.0), (4.0, 16.0)]),
        s,
    ));
    let cand = rejilla(c, t, &[(12.0, 10.8)])[0];
    iconos::candado(p, cand, t * 0.42, color);
}

/// Engranaje sencillo (permisos).
pub fn ico_engranaje(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let s = trazo(t, color);
    p.circle_stroke(c, t * 0.12, s);
    let v: Vec<Pos2> = (0..32)
        .map(|k| {
            let a = k as f32 / 32.0 * TAU;
            let r = if (k / 2) % 2 == 0 { t * 0.4 } else { t * 0.3 };
            pos2(c.x + a.cos() * r, c.y + a.sin() * r)
        })
        .collect();
    p.add(Shape::closed_line(v, s));
}

/// Flecha curva hacia la derecha (reenviar).
pub fn ico_reenviar(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let s = trazo(t, color);
    p.add(Shape::line(rejilla(c, t, &[(4.0, 19.0), (4.0, 15.0), (5.5, 11.5), (9.0, 10.0), (19.0, 10.0)]), s));
    p.add(Shape::line(rejilla(c, t, &[(14.5, 5.5), (19.0, 10.0), (14.5, 14.5)]), s));
}

/// Flecha curva hacia la izquierda (responder).
pub fn ico_responder(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let s = trazo(t, color);
    p.add(Shape::line(rejilla(c, t, &[(20.0, 19.0), (20.0, 15.0), (18.5, 11.5), (15.0, 10.0), (5.0, 10.0)]), s));
    p.add(Shape::line(rejilla(c, t, &[(9.5, 5.5), (5.0, 10.0), (9.5, 14.5)]), s));
}

/// Dos hojas superpuestas (copiar).
pub fn ico_copiar(p: &Painter, c: Pos2, t: f32, color: Color32) {
    let s = trazo(t, color);
    let a = Rect::from_min_max(rejilla(c, t, &[(8.0, 7.0)])[0], rejilla(c, t, &[(19.0, 20.0)])[0]);
    p.rect_stroke(a, t * 0.06, s, StrokeKind::Middle);
    p.add(Shape::line(rejilla(c, t, &[(5.0, 16.0), (5.0, 4.0), (15.0, 4.0)]), s));
}
