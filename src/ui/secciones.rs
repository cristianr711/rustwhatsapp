//! Pantallas secundarias con el aspecto de WhatsApp Web (tema oscuro, 2025):
//! inicio de sesión con QR, Llamadas (§4), Estados (§5, editor de texto y visor),
//! Canales (§6: lista, "Buscar canales", "Crear canal", vista e "Info. del canal"),
//! Comunidades (§7) y Contenido multimedia (§9, modal).
//! Los Ajustes viven en `ajustes.rs`.
//!
//! Reglas:
//! - Copiar del estado compartido lo necesario y soltar el candado ANTES de dibujar
//!   (los métodos de `App` también lo bloquean).
//! - El estado extra de la interfaz (vistas, selección, diálogos…) se guarda en la memoria
//!   de egui: no hay campos nuevos en `App`.
//! - Las capas que flotan sobre toda la app (editor de estado de texto, selector de
//!   reenvío) se dibujan desde `visor_estado`, que `mod.rs` llama en cada cuadro.

use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::hash::Hash;
use std::time::{Duration, Instant};

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, CursorIcon, FontId, Id, Key, Modifiers, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, TextureHandle, Ui,
    Vec2, pos2, vec2,
};

use super::capas;
use super::chats::{self, Vista as VistaChats, casilla, interruptor, item};
use super::{
    AZUL_VISTO, App, BURBUJA_OTRO, CAMPO, CHIP_SEL, CHIP_SEL_TEXTO, DIVISOR, FONDO, FONDO_RIEL, GRIS, GRIS_ICONO, HORA_BURBUJA, HOVER, ROJO,
    Seccion, TEXTO, VERDE, boton_icono, emojis, etiqueta_dia, fecha_larga, fuente, hora_corta, hora_lista, iconos, mismo_dia,
    mmss, negrita, pintar_linea, tamano, una_linea,
};
use crate::conexion::Comando;
use crate::estado::{Cita, Fase, Media, Mensaje, TipoMedia};

type Icono = fn(&Painter, Pos2, f32, Color32);

/// Colores de las ilustraciones.
const VERDE_CLARO: Color32 = Color32::from_rgb(0xd9, 0xfd, 0xd3);
const CREMA: Color32 = Color32::from_rgb(0xfc, 0xf5, 0xeb);
const TRAZO: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x1b);
const VERDE_OSCURO: Color32 = Color32::from_rgb(0x0a, 0x7a, 0x45);

const SIN_LLAMADAS: &str = "Las llamadas no están disponibles en este cliente";

/// Segundos que dura cada estado en el visor.
const DURACION_ESTADO: f32 = 5.0;

/// Fondos de los estados de texto (ARGB, como los de WhatsApp).
const COLORES_ESTADO: [u32; 12] = [
    0xFF26C4DC, 0xFF8294C9, 0xFFC69FCC, 0xFF7ACBA5, 0xFFAE8774, 0xFFF0B330, 0xFF5696FF, 0xFFA62C71, 0xFF6E267B, 0xFF243640, 0xFF792138,
    0xFF54C265,
];

/// Reacciones rápidas (menú de una actualización de canal).
const REACCIONES: [&str; 6] = ["👍", "❤", "😂", "😮", "😢", "🙏"];

// ---------------------------------------------------------------------------
// Utilidades comunes
// ---------------------------------------------------------------------------

/// Muestra un aviso flotante (lo dibuja `mod.rs`).
fn aviso(app: &App, texto: &str) {
    app.estado.lock().unwrap().aviso = Some(texto.to_string());
}

/// Lee un valor temporal guardado en la memoria de egui.
fn leer<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, clave: &str) -> Option<T> {
    ctx.memory_mut(|m| m.data.get_temp::<T>(Id::new(clave)))
}

/// Guarda un valor temporal en la memoria de egui.
fn guardar<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, clave: &str, v: T) {
    ctx.memory_mut(|m| m.data.insert_temp(Id::new(clave), v));
}

fn aclarar(c: Color32) -> Color32 {
    Color32::from_rgb(c.r().saturating_add(20), c.g().saturating_add(20), c.b().saturating_add(20))
}

/// Color opaco a partir de un ARGB.
fn color_argb(argb: u32) -> Color32 {
    Color32::from_rgb((argb >> 16) as u8, (argb >> 8) as u8, argb as u8)
}

fn ancho_texto(p: &Painter, texto: &str, f: FontId) -> f32 {
    p.layout_no_wrap(texto.to_string(), f, TEXTO()).size().x
}

/// Texto multilínea centrado en `cx` (ajuste por palabras). Devuelve la `y` final.
fn texto_centrado(p: &Painter, cx: f32, y: f32, texto: &str, f: FontId, color: Color32, ancho: f32) -> f32 {
    let alto = p.layout_no_wrap("Ág".into(), f.clone(), color).size().y + 2.0;
    let mut y = y;
    for parrafo in texto.split('\n') {
        let mut linea = String::new();
        for palabra in parrafo.split_whitespace() {
            let prueba = if linea.is_empty() { palabra.to_string() } else { format!("{linea} {palabra}") };
            if !linea.is_empty() && ancho_texto(p, &prueba, f.clone()) > ancho {
                p.text(pos2(cx, y), Align2::CENTER_TOP, &linea, f.clone(), color);
                y += alto;
                linea = palabra.to_string();
            } else {
                linea = prueba;
            }
        }
        p.text(pos2(cx, y), Align2::CENTER_TOP, &linea, f.clone(), color);
        y += alto;
    }
    y
}

/// Texto centrado con salto de línea a `ancho` (corta también palabras largas y enlaces).
/// `max_filas = 0` = sin límite (si no, termina en "…"). Se pinta con `p.galley(pos2(cx, y), …)`:
/// las filas quedan centradas alrededor de `cx`.
fn galley_centrado(p: &Painter, texto: &str, f: FontId, color: Color32, ancho: f32, max_filas: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::single_section(texto.to_string(), TextFormat::simple(f, color));
    job.wrap.max_width = ancho.max(20.0);
    if max_filas > 0 {
        job.wrap.max_rows = max_filas;
    }
    job.halign = Align::Center;
    p.layout_job(job)
}

/// Pie de foto/video de un estado: franja oscura semitransparente abajo del cuadro con el texto
/// centrado y con salto de línea (como el original).
fn pie_estado(p: &Painter, cuadro: Rect, texto: &str) {
    let g = galley_centrado(p, texto.trim(), fuente(15.0), Color32::WHITE, cuadro.width() - 32.0, 6);
    let alto = (g.size().y + 24.0).min(cuadro.height());
    let franja = Rect::from_min_max(pos2(cuadro.left(), cuadro.bottom() - alto), cuadro.max);
    p.rect_filled(franja, egui::CornerRadius { nw: 0, ne: 0, sw: 6, se: 6 }, Color32::from_black_alpha(150));
    p.with_clip_rect(franja).galley(pos2(cuadro.center().x, franja.top() + 12.0), g, Color32::WHITE);
}

/// Cabecera de lista: título en negrita a la izquierda. Devuelve su rectángulo.
fn cabecera(ui: &mut Ui, titulo: &str) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    ui.painter().text(pos2(rect.left() + 20.0, rect.top() + 31.0), Align2::LEFT_CENTER, titulo, negrita(22.0), TEXTO());
    rect
}

/// Cabecera "← Título" (o "✕ Título") de un sub-panel. Devuelve (rect, volver).
/// `volver` es true con la flecha o con Escape (si no hay un menú abierto).
fn cabecera_atras(ui: &mut Ui, titulo: &str, id: &str, cruz: bool) -> (Rect, bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    let y = rect.center().y;
    let r = boton_icono(ui, pos2(rect.left() + 32.0, y), 18.0, ("atras", id), |p, c, col| {
        if cruz {
            iconos::cerrar(p, c, 22.0, col)
        } else {
            iconos::atras(p, c, 22.0, col)
        }
    })
    .on_hover_text(if cruz { "Cerrar" } else { "Atrás" });
    ui.painter().text(pos2(rect.left() + 62.0, y), Align2::LEFT_CENTER, titulo, negrita(19.0), TEXTO());
    let escape = capas::esc(ui.ctx(), capas::PANEL);
    (rect, r.clicked() || escape)
}

/// Buscador en forma de píldora (alto 40, fondo CAMPO()).
fn buscador(ui: &mut Ui, texto: &mut String, hint: &str, id: &str) {
    let (fila, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    let pil = Rect::from_min_max(pos2(fila.left() + 20.0, fila.top()), pos2(fila.right() - 20.0, fila.top() + 40.0));
    ui.painter().rect_filled(pil, 20.0, CAMPO());
    iconos::buscar(ui.painter(), pos2(pil.left() + 24.0, pil.center().y), 20.0, GRIS_ICONO());
    let reserva = if texto.is_empty() { 14.0 } else { 40.0 };
    let campo = Rect::from_min_max(pos2(pil.left() + 48.0, pil.center().y - 13.0), pos2(pil.right() - reserva, pil.center().y + 13.0));
    let r = ui.put(
        campo,
        egui::TextEdit::singleline(texto)
            .id_salt(("buscador", id))
            .frame(egui::Frame::NONE)
            .hint_text(egui::RichText::new(hint).color(GRIS()))
            .font(fuente(15.0))
            .text_color(TEXTO())
            .desired_width(campo.width()),
    );
    if r.has_focus() {
        ui.painter().rect_stroke(pil, 20.0, Stroke::new(2.0, VERDE()), egui::StrokeKind::Inside);
    }
    if !texto.is_empty()
        && boton_icono(ui, pos2(pil.right() - 22.0, pil.center().y), 14.0, ("limpiar", id), |p, c, col| iconos::cerrar(p, c, 16.0, col))
            .on_hover_text("Cancelar búsqueda")
            .clicked()
    {
        texto.clear();
    }
}

/// Fila clicable de lista (hover HOVER(), seleccionada CAMPO(), margen 10 px).
/// Devuelve el rectángulo interior y la respuesta.
fn fila(ui: &mut Ui, alto: f32, sel: bool) -> (Rect, Response) {
    let (exterior, resp) = ui.allocate_exact_size(vec2(ui.available_width(), alto), Sense::click());
    let interior = exterior.shrink2(vec2(10.0, 0.0));
    if sel {
        ui.painter().rect_filled(interior, 10.0, CAMPO());
    } else if resp.hovered() {
        ui.painter().rect_filled(interior, 10.0, HOVER());
    }
    (interior, resp.on_hover_cursor(CursorIcon::PointingHand))
}

/// Flecha ▾ que aparece al pasar el ratón por una fila (abre un menú).
/// Devuelve la respuesta del botón; la flecha solo se dibuja si `encima` o si su menú está abierto.
fn flecha_fila(ui: &mut Ui, centro: Pos2, id: impl Hash + std::fmt::Debug, encima: bool) -> Response {
    let r = ui.interact(Rect::from_center_size(centro, Vec2::splat(26.0)), ui.id().with(("flecha", id)), Sense::click());
    let abierto = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&r));
    if encima || r.hovered() || abierto {
        iconos::chevron_abajo(ui.painter(), centro, 20.0, GRIS_ICONO());
    }
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Título de sub-sección dentro de una lista ("Favoritos", "Recientes"…).
fn titulo_lista(ui: &mut Ui, texto: &str, f: FontId, color: Color32, alto: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), alto), Sense::hover());
    ui.painter().text(pos2(r.left() + 20.0, r.center().y), Align2::LEFT_CENTER, texto, f, color);
}

/// Botón redondo relleno con icono.
#[allow(clippy::too_many_arguments)]
fn boton_redondo(ui: &mut Ui, centro: Pos2, radio: f32, id: impl Hash + std::fmt::Debug, fondo: Color32, icono: Icono, tam: f32, color: Color32) -> Response {
    let rect = Rect::from_center_size(centro, Vec2::splat(radio * 2.0));
    let r = ui.interact(rect, ui.id().with(id), Sense::click());
    ui.painter().circle_filled(centro, radio, if r.hovered() { aclarar(fondo) } else { fondo });
    icono(ui.painter(), centro, tam, color);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Botón redondo grande (r=30) con etiqueta debajo (pantallas vacías).
fn boton_accion(ui: &mut Ui, centro: Pos2, id: impl Hash + std::fmt::Debug, fondo: Color32, icono: Icono, color_icono: Color32, etiqueta: &str) -> Response {
    let r = boton_redondo(ui, centro, 30.0, id, fondo, icono, 22.0, color_icono);
    ui.painter().text(centro + vec2(0.0, 48.0), Align2::CENTER_CENTER, etiqueta, fuente(12.5), TEXTO());
    r
}

/// Píldora clicable con texto centrado.
#[allow(clippy::too_many_arguments)]
fn pildora(ui: &mut Ui, rect: Rect, id: impl Hash + std::fmt::Debug, fondo: Color32, texto: &str, f: FontId, color: Color32, borde: Option<Color32>) -> Response {
    let r = ui.interact(rect, ui.id().with(id), Sense::click());
    ui.painter().rect_filled(rect, rect.height() / 2.0, if r.hovered() { aclarar(fondo) } else { fondo });
    if let Some(b) = borde {
        ui.painter().rect_stroke(rect, rect.height() / 2.0, Stroke::new(1.0, b), egui::StrokeKind::Inside);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, texto, f, color);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Enlace verde (texto clicable). Devuelve la respuesta.
fn enlace_verde(ui: &mut Ui, pos: Pos2, alinear: Align2, texto: &str, f: FontId, id: impl Hash + std::fmt::Debug) -> Response {
    let w = ancho_texto(ui.painter(), texto, f.clone());
    let h = f.size + 4.0;
    let rect = alinear.anchor_size(pos, vec2(w, h));
    let r = ui.interact(rect, ui.id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, texto, f, VERDE());
    if r.hovered() {
        ui.painter().hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(1.0, VERDE()));
    }
    r
}

/// "🔒 Tus … están cifrados de extremo a extremo" centrado en `cx`.
fn pie_cifrado(p: &Painter, cx: f32, y: f32, texto: &str) {
    let w = ancho_texto(p, texto, fuente(14.0));
    // Si no cabe en el panel (ventana angosta), se parte en varias líneas centradas.
    let disponible = (p.clip_rect().width() - 40.0).max(120.0);
    if w + 22.0 > disponible {
        let yf = texto_centrado(p, cx, y - 8.0, texto, fuente(13.0), GRIS(), disponible - 20.0);
        let _ = yf;
        iconos::candado(p, pos2(cx, y - 20.0), 14.0, GRIS());
        return;
    }
    let x0 = cx - (w + 22.0) / 2.0;
    iconos::candado(p, pos2(x0 + 7.0, y), 15.0, GRIS());
    p.text(pos2(x0 + 22.0, y), Align2::LEFT_CENTER, texto, fuente(14.0), GRIS());
}

/// Badge verde con número (no leídos).
fn badge(p: &Painter, centro: Pos2, n: u32) {
    let t = if n > 999 { "999+".to_string() } else { n.to_string() };
    let w = (t.len() as f32 * 7.0 + 10.0).max(20.0);
    p.rect_filled(Rect::from_center_size(centro, vec2(w, 20.0)), 10.0, VERDE());
    p.text(centro, Align2::CENTER_CENTER, t, negrita(12.0), Color32::BLACK);
}

/// Arco de circunferencia (ángulos en radianes).
fn arco(p: &Painter, c: Pos2, r: f32, a0: f32, a1: f32, st: Stroke) {
    let k = ((a1 - a0).abs() * r / 3.0).ceil().max(2.0) as usize;
    let pts: Vec<Pos2> = (0..=k)
        .map(|j| {
            let a = a0 + (a1 - a0) * j as f32 / k as f32;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    p.add(Shape::line(pts, st));
}

/// Anillo segmentado de estados (un segmento por estado, huecos pequeños).
fn anillo(p: &Painter, c: Pos2, r: f32, n: usize, color: Color32) {
    let n = n.clamp(1, 30);
    let st = Stroke::new(2.2, color);
    if n == 1 {
        p.circle_stroke(c, r, st);
        return;
    }
    let paso = TAU / n as f32;
    let hueco = 0.13_f32.min(paso * 0.3);
    for i in 0..n {
        let a0 = -FRAC_PI_2 + i as f32 * paso + hueco / 2.0;
        arco(p, c, r, a0, a0 + paso - hueco, st);
    }
}

/// Chevron izquierda (-1) o derecha (+1).
fn chevron(p: &Painter, c: Pos2, dir: f32, tam: f32, color: Color32) {
    let h = tam * 0.28;
    let st = Stroke::new(2.0, color);
    p.line_segment([c + vec2(-h * 0.5 * dir, -h), c + vec2(h * 0.5 * dir, 0.0)], st);
    p.line_segment([c + vec2(h * 0.5 * dir, 0.0), c + vec2(-h * 0.5 * dir, h)], st);
}

/// Círculo de opción (radio) de 18 px.
fn radio(p: &Painter, c: Pos2, sel: bool) {
    p.circle_stroke(c, 9.0, Stroke::new(2.0, if sel { VERDE() } else { GRIS_ICONO() }));
    if sel {
        p.circle_filled(c, 5.0, VERDE());
    }
}

/// Fila con radio + título (+ subtítulo gris). Devuelve la respuesta.
fn fila_radio(ui: &mut Ui, titulo: &str, sub: &str, sel: bool) -> Response {
    let alto = if sub.is_empty() { 52.0 } else { 68.0 };
    let (r, resp) = fila(ui, alto, false);
    radio(ui.painter(), pos2(r.left() + 26.0, r.center().y), sel);
    if sub.is_empty() {
        pintar_linea(ui, pos2(r.left() + 56.0, r.center().y - 10.0), titulo, fuente(16.0), TEXTO(), r.width() - 66.0);
    } else {
        pintar_linea(ui, pos2(r.left() + 56.0, r.top() + 13.0), titulo, fuente(16.0), TEXTO(), r.width() - 66.0);
        pintar_linea(ui, pos2(r.left() + 56.0, r.top() + 37.0), sub, fuente(13.5), GRIS(), r.width() - 66.0);
    }
    resp
}

/// Párrafo gris con ajuste de línea (ocupa su alto en el layout).
fn parrafo(ui: &mut Ui, texto: &str, color: Color32, margen: f32) {
    let ancho = ui.available_width() - margen * 2.0;
    let g = ui.painter().layout(texto.to_string(), fuente(13.5), color, ancho.max(80.0));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 16.0), Sense::hover());
    ui.painter().galley(pos2(r.left() + margen, r.top() + 8.0), g, color);
}

/// Chip de filtro (píldora contorneada; rellena si está seleccionada). Devuelve (respuesta, ancho).
fn chip(ui: &mut Ui, pos: Pos2, t: &str, sel: bool, id: impl Hash + std::fmt::Debug) -> Response {
    let g = ui.painter().layout_no_wrap(t.to_string(), negrita(14.0), if sel { CHIP_SEL_TEXTO() } else { GRIS() });
    let rect = Rect::from_min_size(pos, vec2(g.size().x + 28.0, 32.0));
    let resp = ui.interact(rect, ui.id().with(id), Sense::click());
    if sel {
        ui.painter().rect_filled(rect, 16.0, CHIP_SEL());
    } else {
        if resp.hovered() {
            ui.painter().rect_filled(rect, 16.0, HOVER());
        }
        ui.painter().rect_stroke(rect, 16.0, Stroke::new(1.0, super::BORDE()), egui::StrokeKind::Inside);
    }
    let color = if sel { CHIP_SEL_TEXTO() } else { GRIS() };
    ui.painter().galley(pos2(rect.left() + 14.0, rect.center().y - g.size().y / 2.0), g, color);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn ancho_chip(p: &Painter, t: &str) -> f32 {
    ancho_texto(p, t, negrita(14.0)) + 28.0
}

/// Imagen recortada para cubrir `rect` (como `object-fit: cover`).
fn imagen_cubrir(ui: &Ui, tex: &TextureHandle, rect: Rect, radio: u8) {
    let [w, h] = tex.size();
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let ar_t = w / h;
    let ar_r = rect.width() / rect.height().max(1.0);
    let uv = if ar_t > ar_r {
        let f = ar_r / ar_t;
        Rect::from_min_max(pos2(0.5 - f / 2.0, 0.0), pos2(0.5 + f / 2.0, 1.0))
    } else {
        let f = ar_t / ar_r;
        Rect::from_min_max(pos2(0.0, 0.5 - f / 2.0), pos2(1.0, 0.5 + f / 2.0))
    };
    egui::Image::new((tex.id(), rect.size())).uv(uv).corner_radius(radio).paint_at(ui, rect);
}

/// Rectángulo que encaja una textura dentro de `zona` conservando proporción.
fn encajar(tex: &TextureHandle, zona: Rect) -> Rect {
    let [w, h] = tex.size();
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let s = (zona.width() / w).min(zona.height() / h);
    Rect::from_center_size(zona.center(), vec2(w * s, h * s))
}

/// Degradado negro en la parte de abajo de `rect` (para texto sobre fotos).
fn degradado_abajo(p: &Painter, rect: Rect, alto: f32) {
    let r = Rect::from_min_max(pos2(rect.left(), rect.bottom() - alto), rect.max);
    let mut m = egui::Mesh::default();
    m.colored_vertex(r.left_top(), Color32::TRANSPARENT);
    m.colored_vertex(r.right_top(), Color32::TRANSPARENT);
    m.colored_vertex(r.left_bottom(), Color32::from_black_alpha(180));
    m.colored_vertex(r.right_bottom(), Color32::from_black_alpha(180));
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 3, 2);
    p.add(Shape::mesh(m));
}

/// Polígono de un rectángulo rotado `ang` radianes alrededor de `c`.
fn rect_rotado(c: Pos2, w: f32, h: f32, ang: f32) -> Vec<Pos2> {
    let (s, co) = ang.sin_cos();
    [(-w / 2.0, -h / 2.0), (w / 2.0, -h / 2.0), (w / 2.0, h / 2.0), (-w / 2.0, h / 2.0)]
        .iter()
        .map(|(x, y)| c + vec2(x * co - y * s, x * s + y * co))
        .collect()
}

/// "+57 300…" a partir de un jid (quita "@…" y ":dispositivo").
fn numero_de(jid: &str) -> String {
    let u = jid.split('@').next().unwrap_or("");
    let u = u.split(':').next().unwrap_or("");
    if u.is_empty() || !jid.ends_with("@s.whatsapp.net") { String::new() } else { crate::estado::formatear_numero(u) }
}

/// Usuario de un jid sin servidor ni dispositivo ("573001234567").
fn usuario_de(jid: &str) -> &str {
    jid.split('@').next().unwrap_or("").split(':').next().unwrap_or("")
}

/// Icono y etiqueta de la vista previa de un mensaje con media.
fn etiqueta_media(m: &Mensaje) -> (Option<Icono>, String) {
    let Some(med) = &m.media else { return (None, m.texto.clone()) };
    let (ic, nombre): (Icono, &str) = match med.tipo {
        TipoMedia::Imagen => (iconos::foto as Icono, "Foto"),
        TipoMedia::Sticker => (iconos::sticker as Icono, "Sticker"),
        TipoMedia::Video => (iconos::video_peq as Icono, "Video"),
        TipoMedia::Audio | TipoMedia::NotaVoz => (iconos::audio_peq as Icono, "Audio"),
        TipoMedia::Documento => (iconos::documento as Icono, if med.nombre.is_empty() { "Documento" } else { med.nombre.as_str() }),
    };
    let t = if m.texto.is_empty() { nombre.to_string() } else { m.texto.clone() };
    (Some(ic), t)
}

/// ¿Hay una capa modal de este módulo abierta encima de todo? (para no cerrar
/// paneles de abajo con Escape).
fn hay_capa_encima(ctx: &egui::Context) -> bool {
    leer::<Option<Reenvio>>(ctx, "reenvio").flatten().is_some()
        || leer::<EditorEstado>(ctx, "est_editor").is_some_and(|e| e.abierto)
        || leer::<bool>(ctx, "can_region_abierta").unwrap_or(false)
        || leer::<bool>(ctx, "crear_canal").unwrap_or(false)
        || leer::<Option<String>>(ctx, "can_dejar").flatten().is_some()
        || leer::<bool>(ctx, "llam_confirmar_borrar").unwrap_or(false)
        || leer::<bool>(ctx, "mm_confirmar_eliminar").unwrap_or(false)
}

/// Diálogo de confirmación modal. Devuelve `Some(true)` si confirma, `Some(false)` si cancela.
fn dialogo_confirmar(ctx: &egui::Context, id: &str, titulo: &str, cuerpo: &str, boton: &str, peligro: bool) -> Option<bool> {
    let mut res = if capas::esc(ctx, capas::CONFIRMAR) { Some(false) } else { None };
    let pantalla = ctx.content_rect();
    egui::Area::new(Id::new(("confirmar", id))).order(egui::Order::Tooltip).fixed_pos(pantalla.min).show(ctx, |ui| {
        let (rect, fondo) = ui.allocate_exact_size(pantalla.size(), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, Color32::from_black_alpha(150));
        let ancho = 460.0_f32.min(rect.width() - 40.0);
        let g = (!cuerpo.is_empty()).then(|| p.layout(cuerpo.to_string(), fuente(14.5), GRIS(), ancho - 56.0));
        let g_titulo = p.layout(titulo.to_string(), fuente(19.0), TEXTO(), ancho - 56.0);
        let alto = 30.0 + g_titulo.size().y + g.as_ref().map(|g| g.size().y + 14.0).unwrap_or(0.0) + 92.0;
        let caja = Rect::from_center_size(rect.center(), vec2(ancho, alto));
        let _bloqueo = ui.interact(caja, ui.id().with(("conf-caja", id)), Sense::click());
        if fondo.clicked() {
            res = Some(false);
        }
        p.rect_filled(caja, 16.0, FONDO_RIEL());
        let mut y = caja.top() + 28.0;
        let ht = g_titulo.size().y;
        p.galley(pos2(caja.left() + 28.0, y), g_titulo, TEXTO());
        y += ht + 14.0;
        if let Some(g) = g {
            p.galley(pos2(caja.left() + 28.0, y), g, GRIS());
        }
        let wb = ancho_texto(&p, boton, negrita(14.5)) + 40.0;
        let b_ok = Rect::from_min_size(pos2(caja.right() - 24.0 - wb, caja.bottom() - 24.0 - 40.0), vec2(wb, 40.0));
        let b_cancelar = Rect::from_min_size(pos2(b_ok.left() - 12.0 - 110.0, b_ok.top()), vec2(110.0, 40.0));
        if pildora(ui, b_cancelar, ("conf-cancelar", id), FONDO_RIEL(), "Cancelar", negrita(14.5), VERDE(), Some(super::BORDE())).clicked() {
            res = Some(false);
        }
        let (fondo_ok, texto_ok) = if peligro { (ROJO(), Color32::from_rgb(0x16, 0x17, 0x17)) } else { (VERDE(), Color32::BLACK) };
        if pildora(ui, b_ok, ("conf-ok", id), fondo_ok, boton, negrita(14.5), texto_ok, None).clicked() {
            res = Some(true);
        }
    });
    res
}

/// Fondo oscuro a pantalla completa para un modal. Devuelve true si se hizo clic fuera de `caja`.
fn fondo_modal(ctx: &egui::Context, id: &str, caja: Rect, orden: egui::Order) -> bool {
    let pantalla = ctx.content_rect();
    let mut fuera = false;
    egui::Area::new(Id::new(("fondo-modal", id))).order(orden).fixed_pos(pantalla.min).show(ctx, |ui| {
        let (rect, resp) = ui.allocate_exact_size(pantalla.size(), Sense::click());
        ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(150));
        if resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| !caja.contains(p)) {
            fuera = true;
        }
    });
    fuera
}

// ---------------------------------------------------------------------------
// Iconos que faltan en iconos.rs (privados)
// ---------------------------------------------------------------------------

/// Paleta de pintor (cambiar color de fondo del estado).
fn icono_paleta(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let r = tam * 0.42;
    let st = Stroke::new((tam * 0.08).max(1.4), color);
    arco(p, c, r, 0.9, TAU - 0.3, st);
    p.circle_stroke(c + vec2(r * 0.45, r * 0.35), r * 0.22, st);
    for (dx, dy) in [(-0.45, -0.2), (-0.05, -0.55), (0.42, -0.35), (-0.4, 0.35)] {
        p.circle_filled(c + vec2(dx * r, dy * r), tam * 0.06, color);
    }
}

/// Globo terráqueo (🌐).
fn icono_globo(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let r = tam * 0.42;
    let st = Stroke::new((tam * 0.07).max(1.3), color);
    p.circle_stroke(c, r, st);
    p.line_segment([c + vec2(-r, 0.0), c + vec2(r, 0.0)], st);
    p.line_segment([c + vec2(0.0, -r), c + vec2(0.0, r)], st);
    arco(p, c + vec2(r * 0.9, 0.0), r * 1.35, std::f32::consts::PI - 0.82, std::f32::consts::PI + 0.82, st);
    arco(p, c - vec2(r * 0.9, 0.0), r * 1.35, -0.82, 0.82, st);
}

/// Ojo (👁).
fn icono_ojo(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let w = tam * 0.46;
    let st = Stroke::new((tam * 0.07).max(1.3), color);
    arco(p, c + vec2(0.0, w * 0.9), w * 1.35, -FRAC_PI_2 - 0.85, -FRAC_PI_2 + 0.85, st);
    arco(p, c - vec2(0.0, w * 0.9), w * 1.35, FRAC_PI_2 - 0.85, FRAC_PI_2 + 0.85, st);
    p.circle_stroke(c, tam * 0.15, st);
}

/// Escudo (🛡).
fn icono_escudo(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let s = tam * 0.4;
    let st = Stroke::new((tam * 0.07).max(1.3), color);
    let pts = vec![
        c + vec2(0.0, -s),
        c + vec2(s * 0.85, -s * 0.65),
        c + vec2(s * 0.75, s * 0.25),
        c + vec2(0.0, s),
        c + vec2(-s * 0.75, s * 0.25),
        c + vec2(-s * 0.85, -s * 0.65),
    ];
    p.add(Shape::closed_line(pts, st));
    iconos::check(p, c, tam * 0.5, color);
}

/// Bandera (reportar).
fn icono_bandera(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let s = tam * 0.4;
    let st = Stroke::new((tam * 0.08).max(1.4), color);
    p.line_segment([c + vec2(-s * 0.7, -s), c + vec2(-s * 0.7, s)], st);
    p.add(Shape::closed_line(
        vec![c + vec2(-s * 0.7, -s), c + vec2(s * 0.8, -s * 0.6), c + vec2(-s * 0.7, -s * 0.1)],
        st,
    ));
}

/// Flecha de reenviar (↪).
fn icono_reenviar(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let s = tam * 0.38;
    let st = Stroke::new((tam * 0.08).max(1.4), color);
    arco(p, c + vec2(s * 0.3, s * 0.9), s * 1.2, std::f32::consts::PI + 0.2, std::f32::consts::PI * 1.5, st);
    let punta = c + vec2(s * 0.3, -s * 0.3);
    p.line_segment([punta, punta + vec2(-s * 0.5, -s * 0.5)], st);
    p.line_segment([punta, punta + vec2(-s * 0.5, s * 0.5)], st);
}

/// Copiar (dos hojas).
fn icono_copiar(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let s = tam * 0.3;
    let st = Stroke::new((tam * 0.07).max(1.3), color);
    p.rect_stroke(Rect::from_center_size(c + vec2(s * 0.3, s * 0.3), vec2(s * 1.6, s * 1.9)), 2.0, st, egui::StrokeKind::Middle);
    p.line_segment([c + vec2(-s * 1.1, s * 0.6), c + vec2(-s * 1.1, -s * 1.25)], st);
    p.line_segment([c + vec2(-s * 1.1, -s * 1.25), c + vec2(s * 0.5, -s * 1.25)], st);
}

/// Campana tachada (silenciado).
fn campana_tachada(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    iconos::campana(p, c, tam, color);
    let s = tam * 0.45;
    p.line_segment([c + vec2(-s, -s), c + vec2(s, s)], Stroke::new((tam * 0.08).max(1.5), color));
}

// ---------------------------------------------------------------------------
// Ilustraciones dibujadas
// ---------------------------------------------------------------------------

/// Logo de WhatsApp (bocadillo con teléfono).
fn logo_whatsapp(p: &Painter, c: Pos2, r: f32, color: Color32) {
    p.circle_stroke(c, r, Stroke::new(r * 0.16, color));
    // Colita del bocadillo abajo a la izquierda.
    p.add(Shape::convex_polygon(
        vec![c + vec2(-r * 0.78, r * 0.45), c + vec2(-r * 0.45, r * 0.8), c + vec2(-r * 1.05, r * 1.05)],
        color,
        Stroke::NONE,
    ));
    iconos::llamada(p, c, r * 1.05, color);
}

/// Portátil con ventana de llamada (Llamadas).
fn ilustracion_portatil(p: &Painter, c: Pos2) {
    let st = Stroke::new(1.6, TRAZO);
    let caja = |min: Pos2, max: Pos2, fill: Color32, radio: f32| {
        let r = Rect::from_min_max(min, max);
        p.rect_filled(r, radio, fill);
        p.rect_stroke(r, radio, st, egui::StrokeKind::Middle);
    };
    // Pantalla y base.
    caja(c + vec2(-54.0, -40.0), c + vec2(64.0, 30.0), VERDE_CLARO, 4.0);
    caja(c + vec2(-66.0, 30.0), c + vec2(66.0, 40.0), VERDE_CLARO, 3.0);
    p.line_segment([c + vec2(-14.0, 35.0), c + vec2(14.0, 35.0)], st);
    // Ventana crema con el teléfono.
    caja(c + vec2(-8.0, -40.0), c + vec2(64.0, 22.0), CREMA, 3.0);
    iconos::llamada(p, c + vec2(30.0, -10.0), 30.0, VERDE_OSCURO);
    // Panel verde con líneas.
    caja(c + vec2(-42.0, -44.0), c + vec2(-8.0, 26.0), VERDE(), 3.0);
    for k in 0..3 {
        let y = c.y - 14.0 + k as f32 * 9.0;
        p.line_segment([pos2(c.x - 34.0, y), pos2(c.x - 16.0, y)], Stroke::new(1.4, TRAZO));
    }
    let x = c + vec2(-36.0, -38.0);
    p.line_segment([x + vec2(-2.5, -2.5), x + vec2(2.5, 2.5)], Stroke::new(1.2, TRAZO));
    p.line_segment([x + vec2(-2.5, 2.5), x + vec2(2.5, -2.5)], Stroke::new(1.2, TRAZO));
}

/// Tarjeta verde clara con bocadillo de grupo, chupete, biberón y lápiz.
fn ilustracion_comunidades(p: &Painter, c: Pos2) {
    let st = Stroke::new(1.6, TRAZO);
    let caja = Rect::from_center_size(c, vec2(158.0, 145.0));
    p.rect_filled(caja, 14.0, VERDE_CLARO);
    // Lápiz (arriba a la derecha).
    p.add(Shape::convex_polygon(rect_rotado(caja.right_top() + vec2(-48.0, 30.0), 70.0, 22.0, -0.6), CREMA, st));
    p.add(Shape::convex_polygon(rect_rotado(caja.right_top() + vec2(-20.0, 11.0), 14.0, 22.0, -0.6), VERDE(), st));
    // Bocadillo con el grupo.
    let b = Rect::from_min_size(caja.min + vec2(6.0, 4.0), vec2(60.0, 42.0));
    p.add(Shape::convex_polygon(vec![b.left_bottom() + vec2(36.0, -1.0), b.left_bottom() + vec2(50.0, -1.0), b.left_bottom() + vec2(44.0, 12.0)], Color32::WHITE, st));
    p.rect_filled(b, 8.0, Color32::WHITE);
    p.rect_stroke(b, 8.0, st, egui::StrokeKind::Middle);
    iconos::grupo(p, b.center(), 32.0, VERDE_OSCURO);
    // Biberón (a la derecha).
    let cb = caja.right_bottom() + vec2(-48.0, -50.0);
    p.add(Shape::convex_polygon(rect_rotado(cb, 40.0, 70.0, 0.45), CREMA, st));
    p.add(Shape::convex_polygon(rect_rotado(cb + vec2(16.0, -38.0), 30.0, 12.0, 0.45), VERDE(), st));
    p.add(Shape::convex_polygon(rect_rotado(cb + vec2(22.0, -50.0), 14.0, 14.0, 0.45), VERDE(), st));
    // Chupete (abajo a la izquierda).
    let cc = caja.left_bottom() + vec2(48.0, -42.0);
    p.circle_filled(cc, 32.0, VERDE());
    p.circle_stroke(cc, 32.0, st);
    p.circle_filled(cc, 16.0, VERDE());
    p.circle_stroke(cc, 16.0, st);
    p.circle_stroke(cc, 8.0, st);
}

// ---------------------------------------------------------------------------
// Inicio de sesión con QR
// ---------------------------------------------------------------------------

/// Pinta el código QR (blanco, módulos oscuros, logo central) dentro de `rect`.
fn dibujar_qr(p: &Painter, rect: Rect, codigo: &str) {
    let Ok(qr) = qrcode::QrCode::with_error_correction_level(codigo.as_bytes(), qrcode::EcLevel::H) else {
        p.text(rect.center(), Align2::CENTER_CENTER, "No se pudo generar el QR", fuente(14.0), GRIS());
        return;
    };
    let n = qr.width();
    let colores = qr.to_colors();
    let borde = 2usize;
    let total = (n + borde * 2) as f32;
    p.rect_filled(rect, 8.0, Color32::WHITE);
    let m = rect.width() / total;
    let oscuro = Color32::from_rgb(0x12, 0x12, 0x12);
    for y in 0..n {
        for x in 0..n {
            if colores[y * n + x] == qrcode::Color::Dark {
                let min = rect.min + vec2((x + borde) as f32 * m, (y + borde) as f32 * m);
                p.rect_filled(Rect::from_min_size(min, vec2(m + 0.6, m + 0.6)), 0.0, oscuro);
            }
        }
    }
    // Logo de WhatsApp al centro (fondo blanco, círculo verde, teléfono blanco).
    let c = rect.center();
    let r = rect.width() * 0.085;
    p.rect_filled(Rect::from_center_size(c, Vec2::splat(r * 2.7)), r * 0.6, Color32::WHITE);
    p.circle_filled(c, r, Color32::from_rgb(0x25, 0xd3, 0x66));
    iconos::llamada(p, c, r * 1.1, Color32::WHITE);
}

pub fn pantalla_qr(app: &mut App, ui: &mut Ui, fase: &Fase) {
    egui::CentralPanel::default().frame(egui::Frame::new().fill(FONDO())).show(ui, |ui| {
        let r = ui.max_rect();
        let p = ui.painter().clone();

        // Logo y título arriba a la izquierda.
        logo_whatsapp(&p, pos2(r.left() + 44.0, r.top() + 40.0), 13.0, VERDE());
        p.text(pos2(r.left() + 66.0, r.top() + 40.0), Align2::LEFT_CENTER, "WhatsApp", negrita(22.0), VERDE());

        // Arriba a la derecha: volver a otra cuenta (si se dio "Añadir cuenta" por error).
        let hay_otras = crate::estado::listar_cuentas()
            .iter()
            .any(|c| c.id != crate::estado::cuenta_activa() && !c.jid.is_empty());
        if hay_otras {
            let b = Rect::from_min_size(pos2(r.right() - 32.0 - 190.0, r.top() + 22.0), vec2(190.0, 38.0));
            let id_menu = Id::new("menu_cuentas");
            if pildora(ui, b, "qr-cuentas", CAMPO(), "Cambiar de cuenta", negrita(14.0), TEXTO(), Some(DIVISOR())).clicked() {
                let abierto: bool = ui.ctx().data(|d| d.get_temp(id_menu).unwrap_or(false));
                ui.ctx().data_mut(|d| d.insert_temp(id_menu, !abierto));
            }
            if ui.ctx().data(|d| d.get_temp::<bool>(id_menu).unwrap_or(std::env::var_os("WHATSAPP_MENU_CUENTAS").is_some())) {
                app.menu_cuentas(ui.ctx(), pos2(b.right() - 336.0, b.bottom() + 8.0), true, b);
            }
        }

        // ¿Inicio de sesión con número de teléfono?
        let modo_tel: bool = leer(ui.ctx(), "qr_modo_tel").unwrap_or(std::env::var_os("WHATSAPP_QR_TELEFONO").is_some());
        let codigo_tel = app.estado.lock().unwrap().codigo_vinculacion.clone();

        // Tarjeta central.
        let lado_qr = 240.0;
        let pad = 52.0;
        let ancho = (r.width() - 64.0).clamp(560.0, 1000.0);
        let alto = 470.0;
        let top = (r.center().y - alto / 2.0 - 10.0).max(r.top() + 84.0);
        let tarjeta = Rect::from_min_size(pos2(r.center().x - ancho / 2.0, top), vec2(ancho, alto));
        p.rect_filled(tarjeta, 24.0, FONDO_RIEL());

        // Columna izquierda: pasos.
        let x = tarjeta.left() + pad;
        let ancho_col = tarjeta.width() - pad * 2.0 - lado_qr - 56.0;
        let mut y = tarjeta.top() + pad;
        p.text(pos2(x, y), Align2::LEFT_TOP, "Pasos para iniciar sesión", fuente(28.0), TEXTO());
        y += 66.0;
        let pasos: [&[(&str, bool)]; 4] = [
            &[("Abre WhatsApp ", false), ("en tu teléfono.", false)],
            &[("En Android, toca ", false), ("Menú", true), (" ⋮. En iPhone, toca ", false), ("Ajustes", true), (" ⚙.", false)],
            &[("Toca ", false), ("Dispositivos vinculados", true), (" y, luego, ", false), ("Vincular dispositivo", true), (".", false)],
            &[("Escanea el código QR para confirmar.", false)],
        ];
        let pasos_tel: [&[(&str, bool)]; 4] = [
            &[("Abre WhatsApp ", false), ("en tu teléfono.", false)],
            &[("En Android, toca ", false), ("Menú", true), (" ⋮. En iPhone, toca ", false), ("Ajustes", true), (" ⚙.", false)],
            &[("Toca ", false), ("Dispositivos vinculados", true), (" y, luego, ", false), ("Vincular dispositivo", true), (".", false)],
            &[("Toca ", false), ("Vincular con el número de teléfono", true), (" e ingresa el código que aparece aquí.", false)],
        ];
        let pasos = if modo_tel { pasos_tel } else { pasos };
        for (i, partes) in pasos.iter().enumerate() {
            let c = pos2(x + 16.0, y + 14.0);
            p.circle_stroke(c, 15.0, Stroke::new(1.3, GRIS()));
            p.text(c, Align2::CENTER_CENTER, (i + 1).to_string(), fuente(14.0), TEXTO());
            let mut job = LayoutJob::default();
            for (t, b) in partes.iter() {
                let f = if *b { negrita(17.0) } else { fuente(17.0) };
                job.append(t, 0.0, TextFormat { font_id: f, color: TEXTO(), ..Default::default() });
            }
            job.wrap.max_width = (ancho_col - 48.0).max(120.0);
            let g = p.layout_job(job);
            let h = g.size().y;
            p.galley(pos2(x + 48.0, y + 14.0 - 12.0), g, TEXTO());
            y += h.max(28.0) + 26.0;
        }

        // Columna derecha: QR o estado de la conexión.
        let qr = Rect::from_min_size(pos2(tarjeta.right() - pad - lado_qr, tarjeta.top() + pad), Vec2::splat(lado_qr));
        if modo_tel {
            p.rect_filled(qr, 12.0, CAMPO());
            match codigo_tel.as_deref() {
                Some(c) if !c.is_empty() => {
                    // Código de 8 letras: "ABCD-EFGH".
                    p.text(pos2(qr.center().x, qr.top() + 40.0), Align2::CENTER_CENTER, "Ingresa este código", fuente(15.0), GRIS());
                    let letras: Vec<char> = c.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                    let caja = 24.0;
                    let sep = 3.0;
                    let total = 8.0 * caja + 7.0 * sep + 12.0;
                    let mut cx = qr.center().x - total / 2.0;
                    for (i, l) in letras.iter().enumerate() {
                        if i == 4 {
                            p.text(pos2(cx + 3.0, qr.top() + 100.0), Align2::CENTER_CENTER, "-", negrita(20.0), GRIS());
                            cx += 12.0;
                        }
                        let rc = Rect::from_min_size(pos2(cx, qr.top() + 80.0), vec2(caja, 40.0));
                        p.rect_filled(rc, 6.0, FONDO_RIEL());
                        p.text(rc.center(), Align2::CENTER_CENTER, l.to_string(), negrita(20.0), TEXTO());
                        cx += caja + sep;
                    }
                    texto_centrado(&p, qr.center().x, qr.top() + 146.0, "El código vence en unos minutos.", fuente(13.0), GRIS(), lado_qr - 24.0);
                    let b = Rect::from_center_size(pos2(qr.center().x, qr.bottom() - 34.0), vec2(170.0, 36.0));
                    if pildora(ui, b, "qr-tel-otro", FONDO_RIEL(), "Cambiar número", negrita(13.5), VERDE(), None).clicked() {
                        app.estado.lock().unwrap().codigo_vinculacion = None;
                    }
                }
                Some(_) => {
                    ui.put(Rect::from_center_size(qr.center() - vec2(0.0, 14.0), Vec2::splat(44.0)), egui::Spinner::new().size(44.0).color(VERDE()));
                    p.text(qr.center() + vec2(0.0, 36.0), Align2::CENTER_CENTER, "Pidiendo el código…", fuente(15.0), GRIS());
                }
                None => {
                    texto_centrado(
                        &p,
                        qr.center().x,
                        qr.top() + 24.0,
                        "Escribe tu número de teléfono con el indicativo del país.",
                        fuente(14.0),
                        GRIS(),
                        lado_qr - 32.0,
                    );
                    let mut numero: String = leer(ui.ctx(), "qr_tel_numero").unwrap_or_else(|| "+57 ".to_string());
                    let campo = Rect::from_center_size(pos2(qr.center().x, qr.top() + 116.0), vec2(lado_qr - 36.0, 40.0));
                    p.rect_filled(campo, 8.0, FONDO_RIEL());
                    p.hline(campo.x_range(), campo.bottom(), Stroke::new(2.0, VERDE()));
                    let resp = ui.put(
                        campo.shrink2(vec2(10.0, 8.0)),
                        egui::TextEdit::singleline(&mut numero)
                            .frame(egui::Frame::NONE)
                            .font(fuente(18.0))
                            .text_color(TEXTO())
                            .hint_text("+57 300 1234567")
                            .char_limit(22),
                    );
                    guardar(ui.ctx(), "qr_tel_numero", numero.clone());
                    let digitos = numero.chars().filter(|c| c.is_ascii_digit()).count();
                    let valido = (8..=15).contains(&digitos);
                    let b = Rect::from_center_size(pos2(qr.center().x, qr.bottom() - 40.0), vec2(150.0, 40.0));
                    let fondo = if valido { VERDE() } else { FONDO_RIEL() };
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (pildora(ui, b, "qr-tel-siguiente", fondo, "Siguiente", negrita(14.5), if valido { Color32::BLACK } else { GRIS() }, None).clicked() || enter)
                        && valido
                    {
                        if matches!(fase, Fase::Desconectado(_)) {
                            app.estado.lock().unwrap().codigo_vinculacion = Some(String::new());
                        }
                        app.enviar(Comando::CodigoTelefono(numero));
                    }
                }
            }
        } else {
        match fase {
            Fase::Qr(codigo) => dibujar_qr(&p, qr, codigo),
            Fase::Desconectado(motivo) => {
                p.rect_filled(qr, 12.0, CAMPO());
                let yf = texto_centrado(&p, qr.center().x, qr.top() + 56.0, motivo, fuente(14.5), GRIS(), lado_qr - 32.0);
                let b = Rect::from_center_size(pos2(qr.center().x, (yf + 40.0).min(qr.bottom() - 36.0)), vec2(196.0, 40.0));
                if pildora(ui, b, "qr-nuevo", VERDE(), "Generar nuevo código", negrita(14.5), Color32::BLACK, None).clicked() {
                    app.enviar(Comando::NuevoQr);
                }
            }
            _ => {
                p.rect_filled(qr, 12.0, CAMPO());
                ui.put(Rect::from_center_size(qr.center() - vec2(0.0, 14.0), Vec2::splat(44.0)), egui::Spinner::new().size(44.0).color(VERDE()));
                p.text(qr.center() + vec2(0.0, 36.0), Align2::CENTER_CENTER, "Conectando…", fuente(15.0), GRIS());
            }
        }
        }

        // "Mantener la sesión iniciada": sin marcar, se cierra sola al salir de la app (ver `Drop` de `App`).
        let mut locales = super::ajustes::ajustes_locales(ui.ctx());
        let mantener = locales.mantener_sesion;
        let texto_m = "Mantener la sesión iniciada";
        let wt = ancho_texto(&p, texto_m, fuente(14.5));
        let fila_m = Rect::from_center_size(pos2(qr.center().x, qr.bottom() + 34.0), vec2(wt + 30.0, 24.0));
        let rm = ui.interact(fila_m, ui.id().with("qr-mantener"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        casilla(&p, pos2(fila_m.left() + 9.0, fila_m.center().y), mantener);
        p.text(pos2(fila_m.left() + 30.0, fila_m.center().y), Align2::LEFT_CENTER, texto_m, fuente(14.5), TEXTO());
        if rm.clicked() {
            locales.mantener_sesion = !mantener;
            super::ajustes::guardar_locales(ui.ctx(), &locales);
        }
        let enlace = if modo_tel { "Iniciar sesión con código QR ›" } else { "Iniciar sesión con número de teléfono ›" };
        if enlace_verde(ui, pos2(qr.center().x, qr.bottom() + 76.0), Align2::CENTER_CENTER, enlace, negrita(14.5), "qr-telefono").clicked() {
            guardar(ui.ctx(), "qr_modo_tel", !modo_tel);
        }

        // Pie.
        p.text(
            pos2(tarjeta.left() + pad, tarjeta.bottom() - 40.0),
            Align2::LEFT_CENTER,
            "Cliente nativo en Rust · sin navegador",
            fuente(13.0),
            GRIS(),
        );
        pie_cifrado(&p, r.center().x, (tarjeta.bottom() + 40.0).min(r.bottom() - 20.0), "Tus mensajes personales están cifrados de extremo a extremo");
    });
}

// ---------------------------------------------------------------------------
// Llamadas (§4)
// ---------------------------------------------------------------------------

/// Pantalla del panel izquierdo de Llamadas.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum VistaLlamadas {
    Lista,
    /// "✕ Nueva llamada".
    Nueva,
}

/// Una llamada se identifica por (jid, fecha).
type ClaveLlamada = (String, i64);

struct FilaLlamada {
    jid: String,
    nombre: String,
    ts: i64,
    entrante: bool,
    video: bool,
    perdida: bool,
    duracion: i64,
}

/// (icono, texto, color) del tipo de llamada.
fn tipo_llamada(entrante: bool, perdida: bool) -> (Icono, &'static str, Color32) {
    if perdida {
        (iconos::llamada_perdida as Icono, "Perdida", ROJO())
    } else if entrante {
        (iconos::llamada_entrante as Icono, "Entrante", GRIS())
    } else {
        (iconos::llamada_saliente as Icono, "Saliente", GRIS())
    }
}

/// Tarjeta verde oscura "Las notificaciones están desactivadas" (se puede cerrar).
fn tarjeta_notificaciones(app: &App, ui: &mut Ui) {
    if super::ajustes::notificaciones_activas(ui.ctx()) {
        return;
    }
    if leer::<bool>(ui.ctx(), "llamadas_notif_cerrada").unwrap_or(false) {
        return;
    }
    let (fila, _) = ui.allocate_exact_size(vec2(ui.available_width(), 76.0), Sense::hover());
    let r = Rect::from_min_max(pos2(fila.left() + 12.0, fila.top()), pos2(fila.right() - 12.0, fila.top() + 64.0));
    let p = ui.painter().clone();
    p.rect_filled(r, 12.0, CHIP_SEL());
    campana_tachada(&p, pos2(r.left() + 34.0, r.center().y), 24.0, VERDE());
    pintar_linea(ui, pos2(r.left() + 68.0, r.top() + 12.0), "Las notificaciones están desactivadas.", fuente(14.5), TEXTO(), r.width() - 68.0 - 44.0);
    if enlace_verde(ui, pos2(r.left() + 68.0, r.top() + 42.0), Align2::LEFT_CENTER, "Activar", negrita(14.5), "notif-activar").clicked() {
        super::ajustes::activar_notificaciones(ui.ctx());
        aviso(app, "Notificaciones activadas");
    }
    if boton_icono(ui, pos2(r.right() - 28.0, r.center().y), 16.0, "notif-cerrar", |p, c, _| iconos::cerrar(p, c, 20.0, TEXTO())).clicked() {
        guardar(ui.ctx(), "llamadas_notif_cerrada", true);
    }
}

pub fn llamadas_lista(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let ctx = ui.ctx().clone();
    if leer::<VistaLlamadas>(&ctx, "llam_vista") == Some(VistaLlamadas::Nueva) {
        nueva_llamada(app, ui);
        return;
    }

    // Modo selección ("Selecciona llamadas").
    let mut seleccion: Option<HashSet<ClaveLlamada>> = leer(&ctx, "llam_seleccion").unwrap_or(None);
    let mut salir_seleccion = false;
    let mut borrar_seleccion = false;
    if let Some(sel) = &seleccion {
        let (cab, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
        let y = cab.center().y;
        if boton_icono(ui, pos2(cab.left() + 32.0, y), 18.0, "llam-sel-x", |p, c, col| iconos::cerrar(p, c, 22.0, col))
            .on_hover_text("Cancelar selección")
            .clicked()
        {
            salir_seleccion = true;
        }
        let n = sel.len();
        let t = if n == 1 { "1 seleccionada".to_string() } else { format!("{n} seleccionadas") };
        ui.painter().text(pos2(cab.left() + 62.0, y), Align2::LEFT_CENTER, t, negrita(19.0), TEXTO());
        if n > 0
            && boton_icono(ui, pos2(cab.right() - 40.0, y), 20.0, "llam-sel-borrar", |p, c, col| iconos::papelera(p, c, 22.0, col))
                .on_hover_text("Eliminar")
                .clicked()
        {
            borrar_seleccion = true;
        }
        if capas::esc(&ctx, capas::PANEL) {
            salir_seleccion = true;
        }
    } else {
        let cab = cabecera(ui, "Llamadas");
        if boton_redondo(ui, pos2(cab.right() - 40.0, cab.center().y), 20.0, "llam-nueva", VERDE(), iconos::llamada, 20.0, Color32::BLACK)
            .on_hover_text("Nueva llamada")
            .clicked()
        {
            guardar(&ctx, "llam_vista", VistaLlamadas::Nueva);
            guardar(&ctx, "llam_nueva_busq", String::new());
        }
        let rm = boton_icono(ui, pos2(cab.right() - 88.0, cab.center().y), 20.0, "llam-menu", |p, c, col| iconos::menu(p, c, 22.0, col)).on_hover_text("Menú");
        let mut iniciar_sel = false;
        egui::Popup::menu(&rm).show(|ui| {
            if item(ui, iconos::seleccionar, "Selecciona llamadas", TEXTO()).clicked() {
                iniciar_sel = true;
                ui.close();
            }
            if item(ui, iconos::papelera, "Borrar registro de llamadas", TEXTO()).clicked() {
                guardar(&ctx, "llam_confirmar_borrar", true);
                ui.close();
            }
        });
        if iniciar_sel {
            seleccion = Some(HashSet::new());
            guardar(&ctx, "llam_seleccion", seleccion.clone());
        }
    }
    buscador(ui, &mut app.busqueda_seccion, "Buscar nombre, núm. o @nombre de usuario", "llamadas");
    tarjeta_notificaciones(app, ui);

    // Copia de las llamadas (ya vienen de la más reciente a la más antigua).
    let filtro = super::sin_tildes(&app.busqueda_seccion);
    let filas: Vec<FilaLlamada> = {
        let e = app.estado.lock().unwrap();
        e.datos
            .llamadas
            .iter()
            .map(|l| FilaLlamada {
                jid: l.jid.clone(),
                nombre: e.nombre_de(&l.jid),
                ts: l.ts,
                entrante: l.entrante,
                video: l.video,
                perdida: l.perdida,
                duracion: l.duracion,
            })
            .filter(|f| filtro.is_empty() || super::sin_tildes(&f.nombre).contains(&filtro) || f.jid.contains(&filtro))
            .collect()
    };
    let elegida: Option<ClaveLlamada> = leer(&ctx, "llam_sel").unwrap_or(None);

    let mut elegir: Option<ClaveLlamada> = None;
    let mut alternar: Option<ClaveLlamada> = None;
    let mut eliminar: Option<ClaveLlamada> = None;
    let modo_sel = seleccion.is_some();
    egui::ScrollArea::vertical().id_salt("llamadas").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if filtro.is_empty() && !modo_sel {
            titulo_lista(ui, "Favoritos", negrita(16.0), TEXTO(), 56.0);
            let (r, resp) = fila(ui, 64.0, false);
            let c = pos2(r.left() + 37.0, r.center().y);
            ui.painter().circle_filled(c, 20.0, VERDE());
            iconos::agregar_contacto(ui.painter(), c, 20.0, Color32::BLACK);
            ui.painter().text(pos2(r.left() + 77.0, r.center().y), Align2::LEFT_CENTER, "Añadir favorito", fuente(16.5), TEXTO());
            if resp.clicked() {
                aviso(app, "Los favoritos de llamadas no están disponibles en este cliente");
            }
            ui.add_space(8.0);
        }
        if filtro.is_empty() {
            titulo_lista(ui, "Recientes", negrita(16.0), TEXTO(), 56.0);
        }
        if filas.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new(if filtro.is_empty() { "No hay llamadas recientes" } else { "No se encontraron llamadas" }).color(GRIS()).font(fuente(14.0)));
            });
        }
        for f in &filas {
            let clave: ClaveLlamada = (f.jid.clone(), f.ts);
            let marcada = !modo_sel && elegida.as_ref() == Some(&clave);
            let (r, resp) = fila(ui, 72.0, marcada);
            if !ui.is_rect_visible(r) {
                continue;
            }
            let dx = if modo_sel { 36.0 } else { 0.0 };
            if let Some(s) = &seleccion {
                casilla(ui.painter(), pos2(r.left() + 20.0, r.center().y), s.contains(&clave));
            }
            app.dibujar_avatar(ui, pos2(r.left() + 37.0 + dx, r.center().y), 24.0, &f.jid);
            let x = r.left() + 77.0 + dx;
            let derecha = r.right() - 15.0;
            let hora = hora_lista(f.ts);
            let g_hora = una_linea(ui, &hora, fuente(12.0), GRIS(), 100.0);
            let wh = g_hora.size().x;
            ui.painter().galley(pos2(derecha - wh, r.top() + 17.0), g_hora, GRIS());
            pintar_linea(ui, pos2(x, r.top() + 13.0), &f.nombre, fuente(16.5), if f.perdida { ROJO() } else { TEXTO() }, derecha - x - wh - 10.0);

            // Flecha + tipo de llamada.
            let (icono, texto, color) = tipo_llamada(f.entrante, f.perdida);
            let ym = r.top() + 49.0;
            icono(ui.painter(), pos2(x + 8.0, ym), 16.0, color);
            let mut t = texto.to_string();
            if f.video {
                t.push_str(" · Video");
            }
            if f.duracion > 0 && !f.perdida {
                t.push_str(&format!(" · {}", mmss(f.duracion as f32)));
            }
            pintar_linea(ui, pos2(x + 20.0, ym - 10.0), &t, fuente(14.0), color, derecha - x - 50.0);

            let resp = resp.on_hover_text(fecha_larga(f.ts));
            if !modo_sel {
                // Menú ▾ de la fila (y clic derecho): "Eliminar".
                let fl = flecha_fila(ui, pos2(derecha - 10.0, ym), (&f.jid, f.ts), resp.hovered());
                let menu = |ui: &mut Ui, eliminar: &mut Option<ClaveLlamada>| {
                    if item(ui, iconos::papelera, "Eliminar", TEXTO()).clicked() {
                        *eliminar = Some(clave.clone());
                        ui.close();
                    }
                };
                egui::Popup::menu(&fl).show(|ui| menu(ui, &mut eliminar));
                resp.context_menu(|ui| menu(ui, &mut eliminar));
            }
            if resp.clicked() {
                if modo_sel {
                    alternar = Some(clave.clone());
                } else {
                    elegir = Some(clave.clone());
                }
            }
        }
        ui.add_space(12.0);
    });

    // Aplicar lo pedido en la lista.
    if let Some(c) = elegir {
        guardar(&ctx, "llam_sel", Some(c));
    }
    if let Some(c) = alternar {
        if let Some(sel) = seleccion.as_mut() {
            if !sel.remove(&c) {
                sel.insert(c);
            }
        }
        guardar(&ctx, "llam_seleccion", seleccion.clone());
    }
    if let Some(c) = eliminar {
        borrar_llamadas(app, &ctx, |l| l == &c);
    }
    if borrar_seleccion {
        if let Some(sel) = seleccion.clone() {
            borrar_llamadas(app, &ctx, |l| sel.contains(l));
        }
        salir_seleccion = true;
    }
    if salir_seleccion {
        guardar(&ctx, "llam_seleccion", None::<HashSet<ClaveLlamada>>);
    }

    // "Borrar registro de llamadas" (con confirmación).
    if leer::<bool>(&ctx, "llam_confirmar_borrar").unwrap_or(false) {
        match dialogo_confirmar(
            &ctx,
            "llam-borrar",
            "¿Borrar registro de llamadas?",
            "Se eliminará el registro de todas tus llamadas de este dispositivo.",
            "Borrar registro",
            true,
        ) {
            Some(true) => {
                {
                    let mut e = app.estado.lock().unwrap();
                    e.datos.llamadas.clear();
                    e.sucio = true;
                }
                guardar(&ctx, "llam_confirmar_borrar", false);
                guardar(&ctx, "llam_sel", None::<ClaveLlamada>);
                aviso(app, "Se borró el registro de llamadas");
            }
            Some(false) => guardar(&ctx, "llam_confirmar_borrar", false),
            None => {}
        }
    }
}

/// Quita del registro (local) las llamadas que cumplan `quitar`.
fn borrar_llamadas(app: &App, ctx: &egui::Context, quitar: impl Fn(&ClaveLlamada) -> bool) {
    {
        let mut e = app.estado.lock().unwrap();
        e.datos.llamadas.retain(|l| !quitar(&(l.jid.clone(), l.ts)));
        e.sucio = true;
    }
    if let Some(c) = leer::<Option<ClaveLlamada>>(ctx, "llam_sel").flatten() {
        if quitar(&c) {
            guardar(ctx, "llam_sel", None::<ClaveLlamada>);
        }
    }
}

/// Contactos conocidos (jid, nombre) ordenados alfabéticamente, sin mí mismo.
fn contactos_ordenados(app: &App) -> Vec<(String, String)> {
    let e = app.estado.lock().unwrap();
    let yo = usuario_de(&e.datos.yo).to_string();
    let jids: HashSet<String> = e
        .lista_contactos()
        .into_iter()
        .filter(|j| j.ends_with("@s.whatsapp.net") && usuario_de(j) != yo)
        .collect();
    let mut v: Vec<(String, String)> = jids
        .into_iter()
        .map(|j| {
            let n = e.nombre_de(&j);
            (j, n)
        })
        .collect();
    drop(e);
    v.sort_by_cached_key(|(_, n)| chats::clave_orden(n));
    v
}

/// Panel "✕ Nueva llamada" (§4): buscador, acciones y contactos en orden alfabético.
fn nueva_llamada(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let (_, cerrar) = cabecera_atras(ui, "Nueva llamada", "nueva-llamada", true);
    let mut busq: String = leer(&ctx, "llam_nueva_busq").unwrap_or_default();
    buscador(ui, &mut busq, "Buscar nombre, núm. o @nombre de usuario", "nueva-llamada");
    guardar(&ctx, "llam_nueva_busq", busq.clone());
    let filtro = chats::clave_orden(&busq);
    let contactos: Vec<(String, String)> = contactos_ordenados(app)
        .into_iter()
        .filter(|(j, n)| filtro.is_empty() || chats::clave_orden(n).contains(&filtro) || j.contains(&filtro))
        .collect();

    egui::ScrollArea::vertical().id_salt("nueva-llamada").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if filtro.is_empty() {
            let acciones: [(&str, Icono); 2] = [("Nuevo enlace de llamada", iconos::enlace), ("Llamar a un número", iconos::teclado_numerico)];
            for (t, ic) in acciones {
                let (r, resp) = fila(ui, 64.0, false);
                let c = pos2(r.left() + 37.0, r.center().y);
                ui.painter().circle_filled(c, 24.0, VERDE());
                ic(ui.painter(), c, 22.0, Color32::BLACK);
                ui.painter().text(pos2(r.left() + 77.0, r.center().y), Align2::LEFT_CENTER, t, fuente(16.5), TEXTO());
                if resp.clicked() {
                    aviso(app, SIN_LLAMADAS);
                }
            }
            ui.add_space(6.0);
        }
        if contactos.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new("No se encontraron contactos").color(GRIS()).font(fuente(14.0))));
        }
        let mut letra_prev = String::new();
        for (jid, nombre) in &contactos {
            // Encabezado con la letra inicial.
            let letra = chats::clave_orden(nombre)
                .chars()
                .next()
                .filter(|c| c.is_alphabetic())
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "#".to_string());
            if letra != letra_prev {
                titulo_lista(ui, &letra, fuente(15.0), VERDE(), 48.0);
                letra_prev = letra;
            }
            let (r, resp) = fila(ui, 68.0, false);
            if !ui.is_rect_visible(r) {
                continue;
            }
            app.dibujar_avatar(ui, pos2(r.left() + 37.0, r.center().y), 24.0, jid);
            let x = r.left() + 77.0;
            pintar_linea(ui, pos2(x, r.top() + 14.0), nombre, fuente(16.5), TEXTO(), r.right() - x - 90.0);
            pintar_linea(ui, pos2(x, r.top() + 38.0), &numero_de(jid), fuente(13.5), GRIS(), r.right() - x - 90.0);
            if resp.hovered() {
                iconos::llamada(ui.painter(), pos2(r.right() - 64.0, r.center().y), 20.0, GRIS_ICONO());
                iconos::videollamada(ui.painter(), pos2(r.right() - 28.0, r.center().y), 20.0, GRIS_ICONO());
            }
            if resp.clicked() {
                app.enviar(Comando::Llamar { jid: jid.to_string(), video: false });
            }
        }
        ui.add_space(12.0);
    });
    if cerrar {
        guardar(&ctx, "llam_vista", VistaLlamadas::Lista);
    }
}

pub fn llamadas_derecha(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    if let Some((jid, ts)) = leer::<Option<ClaveLlamada>>(&ctx, "llam_sel").flatten() {
        let existe = app.estado.lock().unwrap().datos.llamadas.iter().any(|l| l.jid == jid && l.ts == ts);
        if existe {
            detalle_llamada(app, ui, &jid);
            return;
        }
        guardar(&ctx, "llam_sel", None::<ClaveLlamada>);
    }

    let r = ui.max_rect();
    let p = ui.painter().clone();
    let tarjeta_h = 236.0;
    let total = tarjeta_h + 40.0 + 60.0 + 30.0;
    let top = (r.center().y - total / 2.0 - 20.0).max(r.top() + 20.0);
    let tarjeta = Rect::from_min_size(pos2(r.center().x - 176.0, top), vec2(352.0, tarjeta_h));
    p.rect_filled(tarjeta, 24.0, FONDO_RIEL());
    ilustracion_portatil(&p, pos2(tarjeta.center().x, tarjeta.top() + 68.0));
    p.text(pos2(tarjeta.center().x, tarjeta.top() + 150.0), Align2::CENTER_CENTER, "Llamadas y videollamadas", fuente(20.0), TEXTO());
    texto_centrado(
        &p,
        tarjeta.center().x,
        tarjeta.top() + 172.0,
        "Comparte tu pantalla, reacciona con emojis y mucho más con hasta 32 personas.",
        fuente(14.0),
        GRIS(),
        300.0,
    );

    // Botones de acción.
    let yb = tarjeta.bottom() + 62.0;
    let cx = r.center().x;
    let botones: [(&str, Icono, Color32, Color32, f32); 3] = [
        ("Iniciar llamada", iconos::videollamada, VERDE(), Color32::BLACK, -150.0),
        ("Nuevo enlace de llamada", iconos::enlace, CAMPO(), TEXTO(), -20.0),
        ("Llamar a un número", iconos::teclado_numerico, CAMPO(), TEXTO(), 130.0),
    ];
    for (i, (t, ic, fondo, col, dx)) in botones.iter().enumerate() {
        if boton_accion(ui, pos2(cx + dx, yb), ("llam-acc", i), *fondo, *ic, *col, t).clicked() {
            if i == 0 {
                // "Iniciar llamada" abre el panel "Nueva llamada" (la llamada en sí no está soportada).
                guardar(&ctx, "llam_vista", VistaLlamadas::Nueva);
            } else {
                aviso(app, SIN_LLAMADAS);
            }
        }
    }
    pie_cifrado(&p, cx, r.bottom() - 50.0, "Tus llamadas personales están cifradas de extremo a extremo");
}

/// Panel derecho con el detalle de las llamadas con un contacto.
fn detalle_llamada(app: &mut App, ui: &mut Ui, jid: &str) {
    let ctx = ui.ctx().clone();
    let (nombre, llamadas) = {
        let e = app.estado.lock().unwrap();
        let ls: Vec<FilaLlamada> = e
            .datos
            .llamadas
            .iter()
            .filter(|l| l.jid == jid)
            .map(|l| FilaLlamada {
                jid: l.jid.clone(),
                nombre: String::new(),
                ts: l.ts,
                entrante: l.entrante,
                video: l.video,
                perdida: l.perdida,
                duracion: l.duracion,
            })
            .collect();
        (e.nombre_de(jid), ls)
    };
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let r = ui.max_rect();

    // Cabecera "✕ Info. de la llamada".
    let cab = Rect::from_min_size(r.min, vec2(r.width(), 64.0));
    ui.painter().rect_filled(cab, 0.0, FONDO_RIEL());
    if boton_icono(ui, pos2(cab.left() + 32.0, cab.center().y), 18.0, "llam-det-x", |p, c, col| iconos::cerrar(p, c, 22.0, col))
        .on_hover_text("Cerrar")
        .clicked()
    {
        guardar(&ctx, "llam_sel", None::<ClaveLlamada>);
    }
    ui.painter().text(pos2(cab.left() + 66.0, cab.center().y), Align2::LEFT_CENTER, "Info. de la llamada", fuente(16.5), TEXTO());

    let cuerpo = Rect::from_min_max(pos2(r.left(), cab.bottom()), r.max);
    let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(cuerpo));
    let mut abrir_chat = false;
    egui::ScrollArea::vertical().id_salt(("llam-det", jid)).auto_shrink([false, false]).show(&mut hija, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let ancho = ui.available_width();
        let col_w = (ancho - 60.0).min(560.0);
        let x0 = (ancho - col_w) / 2.0;

        // Tarjeta con el contacto y los botones.
        let (t, _) = ui.allocate_exact_size(vec2(ancho, 290.0), Sense::hover());
        let caja = Rect::from_min_size(pos2(t.left() + x0, t.top() + 24.0), vec2(col_w, 250.0));
        ui.painter().rect_filled(caja, 16.0, FONDO_RIEL());
        app.dibujar_avatar(ui, pos2(caja.center().x, caja.top() + 64.0), 44.0, jid);
        let p = ui.painter().clone();
        p.text(pos2(caja.center().x, caja.top() + 128.0), Align2::CENTER_CENTER, &nombre, fuente(21.0), TEXTO());
        let num = numero_de(jid);
        if !num.is_empty() && num != nombre {
            p.text(pos2(caja.center().x, caja.top() + 154.0), Align2::CENTER_CENTER, &num, fuente(14.5), GRIS());
        }
        let botones: [(&str, Icono); 3] = [("Chat", iconos::chats), ("Llamada", iconos::llamada), ("Video", iconos::videollamada)];
        for (i, (etq, ic)) in botones.iter().enumerate() {
            let c = pos2(caja.center().x + (i as f32 - 1.0) * 96.0, caja.bottom() - 50.0);
            let b = Rect::from_center_size(c, vec2(84.0, 64.0));
            let resp = ui.interact(b, ui.id().with(("llam-det-b", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            p.rect_stroke(b, 12.0, Stroke::new(1.0, super::BORDE()), egui::StrokeKind::Inside);
            if resp.hovered() {
                p.rect_filled(b.shrink(1.0), 12.0, HOVER());
            }
            ic(&p, c - vec2(0.0, 10.0), 22.0, VERDE());
            p.text(c + vec2(0.0, 16.0), Align2::CENTER_CENTER, *etq, fuente(13.5), TEXTO());
            if resp.clicked() {
                if i == 0 {
                    abrir_chat = true;
                } else {
                    app.enviar(Comando::Llamar { jid: jid.to_string(), video: i == 2 });
                }
            }
        }

        // Lista de llamadas con este contacto.
        let (rt, _) = ui.allocate_exact_size(vec2(ancho, 44.0), Sense::hover());
        ui.painter().text(pos2(rt.left() + x0 + 4.0, rt.center().y), Align2::LEFT_CENTER, "Llamadas", fuente(15.0), GRIS());
        for l in &llamadas {
            let (rf, _) = ui.allocate_exact_size(vec2(ancho, 60.0), Sense::hover());
            let fr = Rect::from_min_size(pos2(rf.left() + x0, rf.top()), vec2(col_w, 60.0));
            let p = ui.painter().clone();
            let (ic, texto, color) = tipo_llamada(l.entrante, l.perdida);
            ic(&p, pos2(fr.left() + 16.0, fr.center().y), 18.0, color);
            let tipo = format!("{} {}", if l.video { "Videollamada" } else { "Llamada" }, texto.to_lowercase());
            p.text(pos2(fr.left() + 40.0, fr.top() + 20.0), Align2::LEFT_CENTER, tipo, fuente(15.0), TEXTO());
            p.text(pos2(fr.left() + 40.0, fr.top() + 41.0), Align2::LEFT_CENTER, fecha_larga(l.ts), fuente(13.0), GRIS());
            let dur = if l.perdida || l.duracion <= 0 { "—".to_string() } else { mmss(l.duracion as f32) };
            p.text(pos2(fr.right() - 8.0, fr.center().y), Align2::RIGHT_CENTER, dur, fuente(13.5), GRIS());
            p.hline(fr.x_range(), fr.bottom() - 0.5, Stroke::new(1.0, DIVISOR()));
        }
        ui.add_space(30.0);
        let (rp, _) = ui.allocate_exact_size(vec2(ancho, 40.0), Sense::hover());
        pie_cifrado(ui.painter(), rp.center().x, rp.center().y, "Tus llamadas personales están cifradas de extremo a extremo");
        ui.add_space(20.0);
    });
    if abrir_chat {
        app.seccion = Seccion::Chats;
        app.abrir_chat(jid);
    }
}

// ---------------------------------------------------------------------------
// Estados (§5)
// ---------------------------------------------------------------------------

/// Pantalla del panel izquierdo de Estados.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum VistaEstados {
    Lista,
    /// "← Privacidad de estados".
    Privacidad,
}

/// Editor "Estado de texto" (pantalla completa sobre un fondo de color).
#[derive(Clone, Debug, Default)]
struct EditorEstado {
    abierto: bool,
    texto: String,
    /// Índice en `COLORES_ESTADO`.
    color: usize,
    /// 0 normal, 1 negrita, 2 monoespaciada.
    fuente: usize,
    /// Panel de emojis abierto.
    emojis: bool,
    /// Ya se le dio el foco al campo de texto.
    foco: bool,
}

struct FilaEstado {
    jid: String,
    nombre: String,
    cantidad: usize,
    ts: i64,
    ultimo_id: String,
    /// id del último estado con miniatura (para el avatar).
    mini: Option<String>,
}

/// Estados vistos: "jid|id del último estado".

fn marcar_visto(app: &App, jid: &str, id: &str) {
    let mut e = app.estado.lock().unwrap();
    if e.datos.estados_vistos.get(jid).is_none_or(|x| x != id) {
        e.datos.estados_vistos.insert(jid.to_string(), id.to_string());
        e.sucio = true;
    }
}

/// Abre el editor de estado de texto con un color de fondo al azar.
fn abrir_editor(ctx: &egui::Context) {
    let semilla = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as usize)
        .unwrap_or(0);
    guardar(ctx, "est_editor", EditorEstado { abierto: true, color: semilla % COLORES_ESTADO.len(), ..Default::default() });
}

/// Fuente del texto del estado según la opción "Aa".
fn fuente_estado(i: usize, tam: f32) -> FontId {
    match i % 3 {
        0 => fuente(tam),
        1 => negrita(tam),
        _ => FontId::monospace(tam),
    }
}

/// Menú ⊕ de Estados: "Fotos y videos" · "Texto". Escribe en `accion` 0 o 1.
fn menu_anadir_estado(ui: &mut Ui, accion: &mut Option<u8>) {
    if item(ui, iconos::foto, "Fotos y videos", TEXTO()).clicked() {
        *accion = Some(0);
        ui.close();
    }
    if item(ui, iconos::lapiz, "Texto", TEXTO()).clicked() {
        *accion = Some(1);
        ui.close();
    }
}

pub fn estados_lista(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let ctx = ui.ctx().clone();
    if leer::<VistaEstados>(&ctx, "est_vista") == Some(VistaEstados::Privacidad) {
        privacidad_estados(app, ui);
        return;
    }
    let cab = cabecera(ui, "Estados");
    let mut accion: Option<u8> = None;
    let r_mas = boton_icono(ui, pos2(cab.right() - 40.0, cab.center().y), 20.0, "est-mas", |p, c, _| iconos::mas_circulo(p, c, 24.0, TEXTO()))
        .on_hover_text("Añadir estado");
    egui::Popup::menu(&r_mas).show(|ui| menu_anadir_estado(ui, &mut accion));
    let r_menu = boton_icono(ui, pos2(cab.right() - 88.0, cab.center().y), 20.0, "est-menu", |p, c, col| iconos::menu(p, c, 22.0, col))
        .on_hover_text("Menú de estados");
    let mut abrir_priv = false;
    egui::Popup::menu(&r_menu).show(|ui| {
        if item(ui, iconos::candado, "Privacidad de estados", TEXTO()).clicked() {
            abrir_priv = true;
            ui.close();
        }
    });

    let (yo, filas) = {
        let e = app.estado.lock().unwrap();
        let filas: Vec<FilaEstado> = e
            .estados()
            .into_iter()
            .map(|(jid, ms)| {
                let ultimo = ms.last();
                FilaEstado {
                    nombre: e.nombre_de(&jid),
                    cantidad: ms.len(),
                    ts: ultimo.map(|m| m.ts).unwrap_or(0),
                    ultimo_id: ultimo.map(|m| m.id.clone()).unwrap_or_default(),
                    mini: ms.iter().rev().find(|m| m.media.as_ref().is_some_and(|x| x.miniatura)).map(|m| m.id.clone()),
                    jid,
                }
            })
            .collect();
        (e.datos.yo.clone(), filas)
    };
    let (vistos, silencio) = {
        let e = app.estado.lock().unwrap();
        (e.datos.estados_vistos.clone(), e.datos.estados_silenciados.clone())
    };
    let (silenciados, filas): (Vec<FilaEstado>, Vec<FilaEstado>) = filas.into_iter().partition(|f| silencio.contains(&f.jid));
    let silenciados: Vec<&FilaEstado> = silenciados.iter().collect();
    let (nuevos, viejos): (Vec<&FilaEstado>, Vec<&FilaEstado>) = filas.iter().partition(|f| vistos.get(&f.jid) != Some(&f.ultimo_id));

    let mut abrir: Option<String> = None;
    egui::ScrollArea::vertical().id_salt("estados").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        // Mi estado (el clic abre el mismo menú que ⊕).
        let (r, resp) = fila(ui, 76.0, false);
        let c = pos2(r.left() + 33.0, r.center().y);
        app.dibujar_avatar(ui, c, 20.0, &yo);
        let cb = c + vec2(15.0, 14.0);
        ui.painter().circle_filled(cb, 8.5, FONDO());
        ui.painter().circle_filled(cb, 7.0, VERDE());
        iconos::mas(ui.painter(), cb, 10.0, Color32::BLACK);
        ui.painter().text(pos2(r.left() + 68.0, r.top() + 27.0), Align2::LEFT_CENTER, "Mi estado", fuente(16.0), TEXTO());
        pintar_linea(ui, pos2(r.left() + 68.0, r.top() + 40.0), "Haz clic para añadir una actualización de estado", fuente(13.0), GRIS(), r.width() - 80.0);
        egui::Popup::menu(&resp).show(|ui| menu_anadir_estado(ui, &mut accion));
        ui.add_space(10.0);

        if filas.is_empty() && silenciados.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new("No hay actualizaciones recientes").color(GRIS()).font(fuente(14.0))));
        }
        for (titulo, grupo, color) in [("RECIENTE", &nuevos, VERDE()), ("VISTO", &viejos, super::GRIS_VACIO()), ("SILENCIADOS", &silenciados, super::GRIS_VACIO())] {
            if grupo.is_empty() {
                continue;
            }
            let (rt, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
            ui.painter().text(pos2(rt.left() + 26.0, rt.center().y), Align2::LEFT_CENTER, titulo, fuente(14.5), GRIS());
            for f in grupo.iter() {
                let (r, resp) = fila(ui, 72.0, false);
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let c = pos2(r.left() + 33.0, r.center().y);
                anillo(ui.painter(), c, 23.5, f.cantidad, color);
                // Miniatura del último estado si la hay; si no, el avatar.
                let mini = f.mini.as_ref().and_then(|id| app.tex_miniatura(ui.ctx(), id));
                match mini {
                    Some(t) => imagen_cubrir(ui, &t, Rect::from_center_size(c, Vec2::splat(40.0)), 20),
                    None => app.dibujar_avatar(ui, c, 20.0, &f.jid),
                }
                let x = r.left() + 68.0;
                pintar_linea(ui, pos2(x, r.top() + 14.0), &f.nombre, fuente(16.0), TEXTO(), r.right() - x - 12.0);
                pintar_linea(ui, pos2(x, r.top() + 39.0), &fecha_larga(f.ts), fuente(13.5), GRIS(), r.right() - x - 12.0);
                if resp.clicked() {
                    abrir = Some(f.jid.clone());
                }
                let callado = silencio.contains(&f.jid);
                resp.context_menu(|ui| {
                    if ui.button(if callado { "Dejar de silenciar" } else { "Silenciar" }).clicked() {
                        app.enviar(Comando::SilenciarEstados { jid: f.jid.clone(), silenciar: !callado });
                        ui.close();
                    }
                });
            }
        }
        ui.add_space(12.0);
    });
    match accion {
        Some(0) => super::elegir_estado_media(app),
        Some(_) => abrir_editor(&ctx),
        None => {}
    }
    if abrir_priv {
        guardar(&ctx, "est_vista", VistaEstados::Privacidad);
        app.enviar(Comando::LeerPrivacidad);
    }
    // Pruebas: WHATSAPP_ESTADO=1 abre el primer estado al iniciar (una sola vez).
    static PRUEBA_ESTADO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if abrir.is_none() && std::env::var_os("WHATSAPP_ESTADO").is_some() && !PRUEBA_ESTADO.swap(true, std::sync::atomic::Ordering::SeqCst) {
        abrir = nuevos.iter().chain(viejos.iter()).next().map(|f| f.jid.clone());
    }
    if let Some(j) = abrir {
        guardar(&ctx, "est_respuesta", String::new());
        guardar(&ctx, "est_pausa", false);
        guardar(&ctx, "est_mantenido", false);
        // Orden de reproducción: primero los recientes y luego los vistos, como en la lista.
        let orden: Vec<String> = nuevos.iter().chain(viejos.iter()).map(|f| f.jid.clone()).collect();
        guardar(&ctx, "est_orden", orden);
        app.estado_abierto = Some((j, 0, Instant::now()));
    }
}

/// Panel "← Privacidad de estados" (§5).
fn privacidad_estados(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let (_, volver) = cabecera_atras(ui, "Privacidad de estados", "priv-estados", false);
    let valor_srv = app.estado.lock().unwrap().privacidad.get("status").cloned();
    // Opciones que la librería no permite cambiar se recuerdan solo aquí.
    let local: Option<usize> = leer(&ctx, "est_priv_local").unwrap_or(None);
    let actual = local.unwrap_or(match valor_srv.as_deref() {
        Some("contact_blacklist") => 1,
        Some("none") => 2,
        _ => 0,
    });
    let opciones: [(&str, &str); 4] = [
        ("Mis contactos", "Se comparte con todos tus contactos."),
        ("Mis contactos, excepto…", "Contactos excluidos"),
        ("Solo compartir con…", "Solo comparte con los contactos seleccionados."),
        ("💜 Mejores amigos", "Comparte con una lista de personas que elijas."),
    ];
    let mut elegido: Option<usize> = None;
    let mut redes = false;
    egui::ScrollArea::vertical().id_salt("priv-estados").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        titulo_lista(ui, "Quién puede ver mis estados en WhatsApp", fuente(15.0), GRIS(), 52.0);
        for (i, (t, sub)) in opciones.iter().enumerate() {
            if fila_radio(ui, t, sub, actual == i).clicked() && actual != i {
                elegido = Some(i);
            }
        }
        ui.add_space(10.0);
        let (sep, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().hline((sep.left() + 20.0)..=(sep.right() - 20.0), sep.center().y, Stroke::new(1.0, DIVISOR()));
        ui.add_space(6.0);
        for (i, t) in ["Historia de Facebook", "Historia de Instagram"].iter().enumerate() {
            let (r, resp) = fila(ui, 56.0, false);
            ui.painter().text(pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, *t, fuente(16.0), TEXTO());
            let ri = interruptor(ui, pos2(r.right() - 36.0, r.center().y), false, ("priv-red", i));
            if resp.clicked() || ri.clicked() {
                redes = true;
            }
        }
        parrafo(
            ui,
            "Comparte automáticamente tus estados en tus historias de Facebook o Instagram. Para administrar los perfiles con los que compartes, en tu teléfono, ve a Ajustes > Cuenta de Meta.",
            GRIS(),
            26.0,
        );
        ui.add_space(16.0);
    });
    match elegido {
        Some(0) => {
            app.enviar(Comando::CambiarPrivacidad { ajuste: "status".into(), valor: "contacts".into() });
            guardar(&ctx, "est_priv_local", None::<usize>);
        }
        Some(1) => {
            app.enviar(Comando::CambiarPrivacidad { ajuste: "status".into(), valor: "contact_blacklist".into() });
            guardar(&ctx, "est_priv_local", None::<usize>);
            aviso(app, "La lista de contactos excluidos se edita desde el teléfono");
        }
        Some(i) => {
            guardar(&ctx, "est_priv_local", Some(i));
            aviso(app, &format!("\"{}\" no está disponible en este cliente: se guardó solo en este equipo", opciones[i].0));
        }
        None => {}
    }
    if redes {
        aviso(app, "Compartir estados en Facebook o Instagram no está disponible en este cliente");
    }
    if volver {
        guardar(&ctx, "est_vista", VistaEstados::Lista);
    }
}

pub fn estados_derecha(app: &mut App, ui: &mut Ui) {
    let r = ui.max_rect();
    let p = ui.painter().clone();
    let cx = r.center().x;
    let y0 = r.center().y - 120.0;
    iconos::estados(&p, pos2(cx, y0), 64.0, super::GRIS_VACIO());
    p.text(pos2(cx, y0 + 78.0), Align2::CENTER_CENTER, "Comparte estados", fuente(30.0), TEXTO());
    let y = texto_centrado(&p, cx, y0 + 108.0, "Comparte fotos, videos y texto que desaparecen después de 24 horas.", fuente(16.0), GRIS(), (r.width() - 80.0).min(560.0));
    let yb = y + 54.0;
    if boton_accion(ui, pos2(cx - 53.0, yb), "est-texto", CAMPO(), iconos::lapiz, TEXTO(), "Estado de texto").clicked() {
        abrir_editor(ui.ctx());
    }
    if boton_accion(ui, pos2(cx + 57.0, yb), "est-foto", CAMPO(), iconos::camara, TEXTO(), "Foto y video").clicked() {
        super::elegir_estado_media(app);
    }
    pie_cifrado(&p, cx, r.bottom() - 50.0, "Tus actualizaciones de estado están cifradas de extremo a extremo");
}

/// Editor "Estado de texto" a pantalla completa (§5): ✕, Emoji, Fuente ("Aa"), Paleta,
/// campo central "Escribe un estado", píldora de audiencia y botón verde Enviar.
fn editor_estado_texto(app: &mut App, ctx: &egui::Context) {
    let mut ed: EditorEstado = leer(ctx, "est_editor").unwrap_or_default();
    if !ed.abierto {
        return;
    }
    let audiencia = match app.estado.lock().unwrap().privacidad.get("status").map(String::as_str) {
        Some("contact_blacklist") => "Estado (contactos excluidos)",
        Some("contacts") => "Estado (Mis contactos)",
        Some("all") => "Estado (Todos)",
        _ => "Estado",
    };
    let escape = capas::esc(ctx, capas::DIALOGO);
    let mut cerrar = false;
    if escape {
        if ed.emojis {
            ed.emojis = false;
        } else {
            cerrar = true;
        }
    }
    // Enter (sin Mayús) publica; Mayús+Enter hace un salto de línea.
    let mut publicar = ctx.input_mut(|i| !i.modifiers.shift && i.consume_key(Modifiers::NONE, Key::Enter));
    let fondo = color_argb(COLORES_ESTADO[ed.color % COLORES_ESTADO.len()]);
    let blanco = Color32::WHITE;
    let pantalla = ctx.content_rect();
    let mut emoji_elegido: Option<&'static str> = None;
    egui::Area::new(Id::new("editor_estado")).order(egui::Order::Foreground).fixed_pos(pantalla.min).show(ctx, |ui| {
        let (rect, _) = ui.allocate_exact_size(pantalla.size(), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, fondo);

        // Barra superior.
        let y = rect.top() + 40.0;
        if boton_icono(ui, pos2(rect.left() + 40.0, y), 22.0, "ed-cerrar", |p, c, _| iconos::cerrar(p, c, 26.0, blanco))
            .on_hover_text("Cerrar")
            .clicked()
        {
            cerrar = true;
        }
        if boton_icono(ui, pos2(rect.right() - 40.0, y), 22.0, "ed-paleta", |p, c, _| icono_paleta(p, c, 26.0, blanco))
            .on_hover_text("Paleta")
            .clicked()
        {
            ed.color = (ed.color + 1) % COLORES_ESTADO.len();
        }
        if boton_icono(ui, pos2(rect.right() - 92.0, y), 22.0, "ed-fuente", |p, c, _| {
            p.text(c, Align2::CENTER_CENTER, "Aa", negrita(19.0), blanco);
        })
        .on_hover_text("Fuente")
        .clicked()
        {
            ed.fuente = (ed.fuente + 1) % 3;
        }
        if boton_icono(ui, pos2(rect.right() - 144.0, y), 22.0, "ed-emoji", |p, c, _| iconos::emoji(p, c, 26.0, blanco))
            .on_hover_text("Emoji")
            .clicked()
        {
            ed.emojis = !ed.emojis;
        }

        // Campo central (el tamaño de letra baja cuando el texto crece).
        let n = ed.texto.chars().count();
        let tam = if n > 250 {
            24.0
        } else if n > 120 {
            30.0
        } else if n > 40 {
            36.0
        } else {
            42.0
        };
        let f = fuente_estado(ed.fuente, tam);
        let ancho = (rect.width() - 200.0).clamp(240.0, 900.0);
        let muestra = if ed.texto.is_empty() { "Escribe un estado".to_string() } else { ed.texto.clone() };
        let alto_txt = p.layout(muestra, f.clone(), blanco, ancho).size().y;
        let max_alto = (rect.height() - 240.0).max(tam * 1.5);
        let alto = (alto_txt + 12.0).clamp(tam * 1.4, max_alto);
        let campo = Rect::from_center_size(rect.center(), vec2(ancho, alto));
        let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(campo));
        let te = egui::TextEdit::multiline(&mut ed.texto)
            .id(Id::new("editor_estado_texto"))
            .frame(egui::Frame::NONE)
            .font(f.clone())
            .text_color(blanco)
            .hint_text(egui::RichText::new("Escribe un estado").font(f.clone()).color(Color32::from_white_alpha(170)))
            .horizontal_align(Align::Center)
            .desired_width(ancho)
            .desired_rows(1)
            .char_limit(700);
        let resp = if alto_txt + 12.0 > max_alto {
            egui::ScrollArea::vertical().id_salt("ed-scroll").max_height(alto).show(&mut hija, |ui| ui.add(te)).inner
        } else {
            hija.add(te)
        };
        if !ed.foco {
            resp.request_focus();
            ed.foco = true;
        }

        // Panel de emojis (debajo del botón Emoji).
        if ed.emojis {
            let panel = Rect::from_min_size(pos2(rect.right() - 400.0, y + 34.0), vec2(370.0, 300.0));
            let _bloqueo = ui.interact(panel, ui.id().with("ed-emojis-panel"), Sense::click());
            p.rect_filled(panel, 12.0, FONDO_RIEL());
            let lista: &'static [&'static str] = emojis::CATEGORIAS.first().map(|c| c.1).unwrap_or(&[]);
            let lado = 38.0;
            let cols = 9usize;
            let mut zona = ui.new_child(egui::UiBuilder::new().max_rect(panel.shrink(10.0)));
            egui::ScrollArea::vertical().id_salt("ed-emojis").auto_shrink([false, false]).show(&mut zona, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for fila_e in lista.chunks(cols) {
                    let (rf, _) = ui.allocate_exact_size(vec2(lado * cols as f32, lado), Sense::hover());
                    if !ui.is_rect_visible(rf) {
                        continue;
                    }
                    for (k, e) in fila_e.iter().enumerate() {
                        let rc = Rect::from_min_size(pos2(rf.left() + k as f32 * lado, rf.top()), Vec2::splat(lado));
                        let r = ui.interact(rc, ui.id().with(("ed-emoji", *e)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                        if r.hovered() {
                            ui.painter().rect_filled(rc, 6.0, HOVER());
                        }
                        ui.painter().text(rc.center(), Align2::CENTER_CENTER, *e, fuente(24.0), TEXTO());
                        if r.clicked() {
                            emoji_elegido = Some(*e);
                        }
                    }
                }
            });
        }

        // Abajo a la izquierda: audiencia; abajo a la derecha: Enviar.
        let w_aud = ancho_texto(&p, audiencia, fuente(14.0)) + 50.0;
        let pil = Rect::from_min_size(pos2(rect.left() + 32.0, rect.bottom() - 76.0), vec2(w_aud, 40.0));
        p.rect_filled(pil, 20.0, Color32::from_black_alpha(70));
        let ci = pos2(pil.left() + 20.0, pil.center().y);
        p.circle_stroke(ci, 7.0, Stroke::new(1.6, blanco));
        p.circle_filled(ci, 2.5, blanco);
        p.text(pos2(pil.left() + 36.0, pil.center().y), Align2::LEFT_CENTER, audiencia, fuente(14.0), blanco);
        if boton_redondo(ui, pos2(rect.right() - 64.0, rect.bottom() - 56.0), 28.0, "ed-enviar", VERDE(), iconos::enviar, 24.0, Color32::BLACK)
            .on_hover_text("Enviar")
            .clicked()
        {
            publicar = true;
        }
    });
    if let Some(e) = emoji_elegido {
        ed.texto.push_str(e);
    }
    if publicar {
        let texto = ed.texto.trim().to_string();
        if texto.is_empty() {
            aviso(app, "Escribe un estado");
        } else {
            let color_argb = COLORES_ESTADO[ed.color % COLORES_ESTADO.len()];
            app.enviar(Comando::EstadoTexto { texto, color_argb });
            aviso(app, "Publicando estado…");
            cerrar = true;
        }
    }
    if cerrar {
        guardar(ctx, "est_editor", EditorEstado::default());
    } else {
        guardar(ctx, "est_editor", ed);
    }
}

/// Segundos que dura un estado en el visor: 5 s las fotos y los textos; los videos y audios,
/// lo que dure el archivo (máximo 30 s).
fn duracion_estado(m: &Mensaje) -> f32 {
    match &m.media {
        Some(med) if matches!(med.tipo, TipoMedia::Video | TipoMedia::Audio | TipoMedia::NotaVoz) && med.segundos > 0 => {
            med.segundos.min(30) as f32
        }
        _ => DURACION_ESTADO,
    }
}

/// Color de fondo de un estado de texto (uno de los de WhatsApp, fijo para cada estado).
fn color_estado_texto(id: &str) -> Color32 {
    let h = id.bytes().fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
    color_argb(COLORES_ESTADO[h % COLORES_ESTADO.len()])
}

/// Pasa al estado anterior (-1) o siguiente (+1). Al acabar los del contacto salta al siguiente
/// contacto con estados de `orden` (jid, cantidad); al acabar todos, cierra el visor.
fn mover_estado(app: &mut App, jid: String, idx: usize, n: usize, d: i32, orden: &[(String, usize)]) {
    // El video del estado que se deja (si lo había) se detiene.
    super::video::detener();
    let nuevo = idx as i32 + d;
    if nuevo >= 0 && (nuevo as usize) < n {
        app.estado_abierto = Some((jid, nuevo as usize, Instant::now()));
        return;
    }
    let pos = orden.iter().position(|(j, _)| *j == jid);
    let vecino = pos.and_then(|p| if d > 0 { orden.get(p + 1) } else if p > 0 { orden.get(p - 1) } else { None });
    app.estado_abierto = match vecino {
        // Hacia atrás se entra por el último estado del contacto anterior.
        Some((j, cant)) => Some((j.clone(), if d > 0 { 0 } else { cant.saturating_sub(1) }, Instant::now())),
        None if d > 0 => None,
        None => Some((jid, 0, Instant::now())),
    };
}

/// Altavoz (con ✕ si está silenciado).
fn icono_altavoz(p: &Painter, c: Pos2, tam: f32, color: Color32, mudo: bool) {
    let s = tam * 0.4;
    p.rect_filled(Rect::from_min_max(c + vec2(-s, -s * 0.35), c + vec2(-s * 0.4, s * 0.35)), 1.0, color);
    p.add(Shape::convex_polygon(
        vec![c + vec2(-s * 0.4, -s * 0.35), c + vec2(s * 0.15, -s * 0.9), c + vec2(s * 0.15, s * 0.9), c + vec2(-s * 0.4, s * 0.35)],
        color,
        Stroke::NONE,
    ));
    let st = Stroke::new((tam * 0.07).max(1.4), color);
    if mudo {
        let x = c + vec2(s * 0.75, 0.0);
        p.line_segment([x + vec2(-s * 0.3, -s * 0.3), x + vec2(s * 0.3, s * 0.3)], st);
        p.line_segment([x + vec2(-s * 0.3, s * 0.3), x + vec2(s * 0.3, -s * 0.3)], st);
    } else {
        arco(p, c + vec2(s * 0.1, 0.0), s * 0.55, -0.8, 0.8, st);
        arco(p, c + vec2(s * 0.1, 0.0), s * 0.95, -0.8, 0.8, st);
    }
}

/// Corazón de contorno (botón "♥" de la barra de respuesta de estados).
fn icono_corazon(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let k = tam / 34.0;
    let pts: Vec<Pos2> = (0..56)
        .map(|i| {
            let t = i as f32 / 56.0 * TAU;
            let x = 16.0 * t.sin().powi(3);
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            c + vec2(x, -y - 1.5) * k
        })
        .collect();
    p.add(Shape::closed_line(pts, Stroke::new((tam * 0.08).max(1.6), color)));
}

/// Envía una respuesta (texto o emoji de reacción) al chat privado del autor, citando el estado.
fn responder_estado(app: &App, jid: &str, m: &Mensaje, texto: String) {
    let cita = Cita {
        id: m.id.clone(),
        autor_jid: jid.to_string(),
        de_mi: false,
        texto: if m.texto.is_empty() { "Estado".to_string() } else { m.texto.clone() },
        media: m.media.as_ref().map(|x| x.tipo),
    };
    app.enviar(Comando::Enviar { chat: jid.to_string(), texto, cita: Some(cita) });
}

/// Capas globales de este módulo + visor de estados. `mod.rs` la llama en cada cuadro.
pub fn visor_estado(app: &mut App, ctx: &egui::Context) {
    editor_estado_texto(app, ctx);
    visor(app, ctx);
    selector_reenvio(app, ctx);
}

/// Visor de estados como el de WhatsApp Web: barras de progreso que se llenan solas (una por
/// estado del contacto), avatar + nombre + hora, pausa/silencio/menú, el estado a toda la altura
/// con el fondo difuminado alrededor, flechas ‹ › y la barra "Escribe una respuesta…" con
/// reacciones rápidas. Avanza solo al siguiente estado y al siguiente contacto.
fn visor(app: &mut App, ctx: &egui::Context) {
    let Some((jid, idx, inicio)) = app.estado_abierto.clone() else { return };
    // Copiar del estado y soltar el candado.
    let (nombre, mensajes, todos) = {
        let e = app.estado.lock().unwrap();
        let lista = e.estados();
        let ms = lista.iter().find(|(j, _)| *j == jid).map(|(_, m)| m.clone()).unwrap_or_default();
        let cuentas: Vec<(String, usize)> = lista.iter().map(|(j, m)| (j.clone(), m.len())).collect();
        (e.nombre_de(&jid), ms, cuentas)
    };
    if mensajes.is_empty() {
        app.estado_abierto = None;
        return;
    }
    // Orden de reproducción de los contactos: el de la lista al abrir (recientes y luego vistos).
    let orden: Vec<(String, usize)> = match leer::<Vec<String>>(ctx, "est_orden") {
        Some(o) if o.contains(&jid) => o.iter().filter_map(|j| todos.iter().find(|(k, _)| k == j).cloned()).collect(),
        _ => todos.clone(),
    };
    let n = mensajes.len();
    let idx = idx.min(n - 1);
    let m = mensajes[idx].clone();
    let dur = duracion_estado(&m);
    // Visto en la interfaz cuando se llega al último estado del contacto.
    if idx == n - 1 {
        marcar_visto(app, &jid, &m.id);
    }

    let id_respuesta = Id::new("est-responder");
    let escribiendo = ctx.memory(|mm| mm.has_focus(id_respuesta));
    let mut pausa: bool = leer(ctx, "est_pausa").unwrap_or(false);
    let mut silencio: bool = leer(ctx, "est_silencio").unwrap_or(false);
    // Ratón pulsado sobre el estado o un menú abierto (del cuadro anterior) también detienen.
    let mantenido: bool = leer(ctx, "est_mantenido").unwrap_or(false);
    let detenido = pausa || escribiendo || mantenido || egui::Popup::is_any_open(ctx);

    // Estados de video: se bajan a la caché (girador mientras tanto) y se reproducen solos, con
    // sonido; la barra de progreso sigue al video y al terminar se pasa al siguiente estado.
    let mut tex_video: Option<TextureHandle> = None;
    let mut video_cargando = false;
    let mut video_fallo = false;
    let mut prog_video: Option<(f32, f32)> = None;
    let mut video_fin = false;
    if let Some(med) = m.media.as_ref().filter(|x| x.tipo == TipoMedia::Video) {
        let ruta = crate::media::ruta_cache(&m.id, med);
        let clave = format!("estvid:{}", m.id);
        let (bajando, fallida, conectado) = {
            let e = app.estado.lock().unwrap();
            (e.descargando.contains(&m.id), e.imagenes_fallidas.contains(&clave), e.fase == Fase::Conectado)
        };
        let listo = !bajando && std::fs::metadata(&ruta).is_ok_and(|x| x.is_file() && x.len() > 0);
        if listo {
            super::video::reproducir(&m.id, &ruta, med.ancho, med.alto, true, false, silencio);
            tex_video = super::video::textura(ctx, &m.id);
            let info = super::video::con(&m.id, |r| {
                // La pausa y el silencio del visor mandan sobre el reproductor.
                if detenido {
                    r.pausar();
                } else {
                    r.reanudar();
                }
                r.silenciar(silencio);
                let (t, total) = r.progreso();
                (t, total, r.terminado(), r.error(), r.empezado())
            });
            if let Some((tv, total, fin, err, empezado)) = info {
                if err {
                    video_fallo = true;
                } else {
                    video_cargando = !empezado && !fin;
                    let total = if total > 0.0 { total } else { med.segundos as f32 };
                    prog_video = Some((tv, total.max(0.1)));
                    video_fin = fin;
                }
            }
        } else if fallida || !conectado {
            video_fallo = true;
        } else {
            video_cargando = true;
            if !bajando {
                let nuevo = {
                    let mut e = app.estado.lock().unwrap();
                    e.imagenes_fallidas.remove(&clave);
                    e.descargando.insert(m.id.clone())
                };
                if nuevo {
                    app.enviar(Comando::Descargar { id: m.id.clone(), media: med.clone(), clave });
                }
            }
        }
    }

    // Avance automático (los videos, al terminar; mientras bajan, el reloj no corre).
    let (t, dur) = match prog_video {
        Some((tv, total)) => (tv.min(total), total),
        None if video_cargando => (0.0, dur),
        None => (inicio.elapsed().as_secs_f32().min(dur), dur),
    };
    let avanzar = if prog_video.is_some() { video_fin } else { !video_cargando && t >= dur };
    if !detenido && avanzar {
        mover_estado(app, jid, idx, n, 1, &orden);
        ctx.request_repaint();
        return;
    }

    let mut mover = 0i32;
    let esc = capas::esc(ctx, capas::VISTA);
    let mut cerrar = false;
    if !escribiendo && !hay_capa_encima(ctx) && !egui::Popup::is_any_open(ctx) {
        cerrar = esc;
        ctx.input(|i| {
            if i.key_pressed(Key::ArrowLeft) {
                mover = -1;
            }
            if i.key_pressed(Key::ArrowRight) {
                mover = 1;
            }
            if i.key_pressed(Key::Space) {
                pausa = !pausa;
            }
        });
    }

    let mut respuesta: String = leer(ctx, "est_respuesta").unwrap_or_default();
    let mut responder = false;
    let mut reaccion: Option<&'static str> = None;
    let mut ir_al_chat = false;
    let mut silenciar_contacto = false;
    let mut aviso_sticker = false;
    let mut pulsado_desde: Option<f64> = leer::<Option<f64>>(ctx, "est_pulsado").flatten();
    let mut mantener = false;
    let ahora = ctx.input(|i| i.time);
    let pantalla = ctx.content_rect();
    egui::Area::new(Id::new("visor_estado")).order(egui::Order::Foreground).fixed_pos(pantalla.min).show(ctx, |ui| {
        let (rect, _fondo) = ui.allocate_exact_size(pantalla.size(), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, Color32::from_rgb(0x0b, 0x0c, 0x0c));

        // Fondo difuminado: la miniatura (de poca resolución) estirada a toda la pantalla, o el
        // color del estado de texto, oscurecidos.
        let fondo_texto = color_estado_texto(&m.id);
        match &m.media {
            Some(_) => {
                if let Some(tx) = app.tex_miniatura(ctx, &m.id) {
                    imagen_cubrir(ui, &tx, rect, 0);
                }
            }
            None => {
                p.rect_filled(rect, 0.0, fondo_texto);
            }
        }
        p.rect_filled(rect, 0.0, Color32::from_black_alpha(200));

        // Geometría: columna centrada; el estado ocupa toda la altura entre la cabecera y la barra.
        let col_w = (rect.width() - 240.0).clamp(300.0, 620.0);
        let cx = rect.center().x;
        let top = rect.top() + 14.0;
        let izq = cx - col_w / 2.0;
        let der = cx + col_w / 2.0;
        let yc = top + 36.0;
        let barra = Rect::from_min_max(pos2(izq, rect.bottom() - 16.0 - 48.0), pos2(der, rect.bottom() - 16.0));
        let area = Rect::from_min_max(pos2(izq, yc + 32.0), pos2(der, barra.top() - 14.0));
        // Tarjeta vertical (texto, audio, documento o media sin cargar).
        let tarjeta = Rect::from_center_size(area.center(), vec2((area.height() * 0.62).clamp(280.0, col_w), area.height()));

        // Barras de progreso (una por estado del contacto).
        let hueco = 4.0;
        let wseg = (col_w - hueco * (n - 1) as f32) / n as f32;
        for k in 0..n {
            let b = Rect::from_min_size(pos2(izq + k as f32 * (wseg + hueco), top), vec2(wseg, 3.0));
            p.rect_filled(b, 2.0, Color32::from_white_alpha(70));
            let frac = if k < idx {
                1.0
            } else if k == idx {
                (t / dur).clamp(0.0, 1.0)
            } else {
                0.0
            };
            if frac > 0.0 {
                p.rect_filled(Rect::from_min_size(b.min, vec2(wseg * frac, 3.0)), 2.0, Color32::WHITE);
            }
        }

        // Avatar, nombre y hora.
        app.dibujar_avatar(ui, pos2(izq + 20.0, yc), 20.0, &jid);
        pintar_linea(ui, pos2(izq + 50.0, yc - 19.0), &nombre, negrita(15.5), Color32::WHITE, col_w - 190.0);
        pintar_linea(ui, pos2(izq + 50.0, yc + 2.0), &fecha_larga(m.ts), fuente(13.0), Color32::from_gray(0xc8), col_w - 190.0);

        // Pausa · silencio · menú.
        let rm = boton_icono(ui, pos2(der - 18.0, yc), 18.0, "est-v-menu", |p, c, _| iconos::menu(p, c, 22.0, Color32::WHITE)).on_hover_text("Menú");
        let menu = egui::Popup::menu(&rm).show(|ui| {
            if item(ui, iconos::chats, "Ir al chat", TEXTO()).clicked() {
                ir_al_chat = true;
                ui.close();
            }
            if item(ui, iconos::silenciado, "Silenciar", TEXTO()).clicked() {
                silenciar_contacto = true;
                ui.close();
            }
        });
        if menu.is_some() {
            mantener = true;
        }
        if boton_icono(ui, pos2(der - 62.0, yc), 18.0, "est-v-silencio", |p, c, _| icono_altavoz(p, c, 22.0, Color32::WHITE, silencio))
            .on_hover_text(if silencio { "Activar sonido" } else { "Silenciar" })
            .clicked()
        {
            silencio = !silencio;
        }
        if boton_icono(ui, pos2(der - 106.0, yc), 18.0, "est-v-pausa", |p, c, _| {
            if pausa {
                iconos::play(p, c, 20.0, Color32::WHITE)
            } else {
                iconos::pausa(p, c, 20.0, Color32::WHITE)
            }
        })
        .on_hover_text(if pausa { "Reproducir" } else { "Pausar" })
        .clicked()
        {
            pausa = !pausa;
        }

        // Contenido.
        let mut cuadro = tarjeta;
        match m.media.clone() {
            Some(med) if matches!(med.tipo, TipoMedia::Imagen | TipoMedia::Sticker | TipoMedia::Video) => {
                let es_video = med.tipo == TipoMedia::Video;
                let tex = if es_video {
                    tex_video.clone().or_else(|| app.tex_miniatura(ctx, &m.id))
                } else {
                    app.tex_remota(&format!("full:{}", m.id), &m.id, &med, 1600, true).or_else(|| app.tex_miniatura(ctx, &m.id))
                };
                match tex {
                    Some(tx) => {
                        cuadro = encajar(&tx, area);
                        egui::Image::new((tx.id(), cuadro.size())).corner_radius(6).paint_at(ui, cuadro);
                    }
                    None => {
                        p.rect_filled(cuadro, 8.0, Color32::from_rgb(0x1d, 0x1f, 0x1f));
                        if !es_video {
                            ui.put(Rect::from_center_size(cuadro.center(), Vec2::splat(40.0)), egui::Spinner::new().size(40.0).color(VERDE()));
                        }
                    }
                }
                if es_video && video_cargando {
                    p.circle_filled(cuadro.center(), 30.0, Color32::from_black_alpha(150));
                    ui.put(Rect::from_center_size(cuadro.center(), Vec2::splat(36.0)), egui::Spinner::new().size(36.0).color(Color32::WHITE));
                }
                if !m.texto.is_empty() {
                    pie_estado(&p, cuadro, &m.texto);
                }
            }
            Some(med) => {
                // Audio o documento: icono grande y botón.
                p.rect_filled(cuadro, 8.0, Color32::from_rgb(0x1d, 0x1f, 0x1f));
                let c = cuadro.center() - vec2(0.0, 30.0);
                let t_med = if med.tipo == TipoMedia::Documento { med.nombre.clone() } else { "Audio".to_string() };
                let g = galley_centrado(&p, &t_med, fuente(16.0), Color32::WHITE, cuadro.width() - 40.0, 2);
                p.galley(pos2(c.x, c.y + 52.0), g, Color32::WHITE);
                if !m.texto.is_empty() {
                    pie_estado(&p, cuadro, &m.texto);
                }
            }
            None => {
                // Estado de texto: fondo de color y texto grande centrado.
                // Salto de línea dentro del cuadro (también en palabras largas o enlaces) y, si no
                // cabe en alto, letra más pequeña.
                p.rect_filled(cuadro, 8.0, fondo_texto);
                let ancho = cuadro.width() - 48.0;
                let alto_max = cuadro.height() - 48.0;
                let largo = m.texto.chars().count();
                let mut tam: f32 = if largo > 120 { 22.0 } else if largo > 50 { 26.0 } else { 32.0 };
                let mut g = galley_centrado(&p, &m.texto, fuente(tam), Color32::WHITE, ancho, 0);
                while g.size().y > alto_max && tam > 11.0 {
                    tam -= 2.0;
                    g = galley_centrado(&p, &m.texto, fuente(tam), Color32::WHITE, ancho, 0);
                }
                let y = cuadro.center().y - g.size().y.min(alto_max) / 2.0;
                p.with_clip_rect(cuadro.shrink(8.0)).galley(pos2(cuadro.center().x, y), g, Color32::WHITE);
            }
        }

        // Clic corto en la mitad izquierda = anterior, derecha = siguiente; mantener pulsado = pausa.
        let ra = ui.interact(cuadro, ui.id().with("est-area"), Sense::click());
        let abajo = ra.is_pointer_button_down_on();
        if abajo {
            if pulsado_desde.is_none() {
                pulsado_desde = Some(ahora);
            }
            mantener = true;
        }
        if ra.clicked() {
            let corto = pulsado_desde.map(|d| ahora - d < 0.35).unwrap_or(true);
            if corto {
                if let Some(pp) = ra.interact_pointer_pos() {
                    mover = if pp.x < cuadro.center().x { -1 } else { 1 };
                }
            }
        }
        if !abajo {
            pulsado_desde = None;
        }

        // Botones encima del contenido (se registran después del área, así ganan el clic).
        if let Some(med) = m.media.clone() {
            match med.tipo {
                // Solo si no se pudo reproducir aquí: abrirlo con el reproductor del sistema.
                TipoMedia::Video if video_fallo => {
                    if boton_redondo(ui, cuadro.center(), 34.0, "est-video", Color32::from_black_alpha(160), iconos::play, 30.0, Color32::WHITE)
                        .on_hover_text("Abrir con otra aplicación")
                        .clicked()
                    {
                        app.enviar(Comando::Abrir { id: m.id.clone(), media: med.clone() });
                        pausa = true;
                    }
                }
                TipoMedia::Imagen | TipoMedia::Sticker | TipoMedia::Video => {}
                _ => {
                    let c = cuadro.center() - vec2(0.0, 30.0);
                    let es_doc = med.tipo == TipoMedia::Documento;
                    let ic: Icono = if es_doc { iconos::documento as Icono } else { iconos::play as Icono };
                    if boton_redondo(ui, c, 36.0, "est-media", VERDE(), ic, 30.0, Color32::BLACK).clicked() {
                        if es_doc {
                            app.enviar(Comando::Abrir { id: m.id.clone(), media: med.clone() });
                        } else if !silencio {
                            app.pulsar_audio(&m.id, &med);
                        }
                    }
                }
            }
        }

        // Barra de abajo: emoji · sticker · "Escribe una respuesta…" · 😍 😂 😮 · ♥.
        let cy = barra.center().y;
        let r_emoji = boton_icono(ui, pos2(barra.left() + 20.0, cy), 19.0, "est-emoji", |p, c, _| iconos::emoji(p, c, 24.0, Color32::WHITE))
            .on_hover_text("Emojis");
        let menu_emojis = egui::Popup::menu(&r_emoji).show(|ui| {
            ui.set_max_width(320.0);
            ui.horizontal_wrapped(|ui| {
                let lista = emojis::CATEGORIAS.first().map(|c| c.1).unwrap_or(&[]);
                for e in lista.iter().take(48) {
                    if ui.add(egui::Label::new(egui::RichText::new(*e).font(fuente(24.0))).sense(Sense::click())).clicked() {
                        respuesta.push_str(e);
                    }
                }
            });
        });
        if menu_emojis.is_some() {
            mantener = true;
        }
        if boton_icono(ui, pos2(barra.left() + 60.0, cy), 19.0, "est-sticker", |p, c, _| iconos::sticker(p, c, 24.0, Color32::WHITE))
            .on_hover_text("Stickers")
            .clicked()
        {
            aviso_sticker = true;
        }
        let hay_texto = !respuesta.trim().is_empty();
        let fin_campo = if hay_texto { barra.right() - 56.0 } else { barra.right() - 172.0 };
        let pil = Rect::from_min_max(pos2(barra.left() + 86.0, barra.top()), pos2(fin_campo, barra.bottom()));
        p.rect_filled(pil, 24.0, Color32::from_white_alpha(28));
        let campo = Rect::from_min_max(pos2(pil.left() + 18.0, pil.center().y - 12.0), pos2(pil.right() - 14.0, pil.center().y + 12.0));
        let r = ui.put(
            campo,
            egui::TextEdit::singleline(&mut respuesta)
                .id(id_respuesta)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new("Escribe una respuesta…").color(Color32::from_gray(0xb0)))
                .font(fuente(15.0))
                .text_color(Color32::WHITE)
                .desired_width(campo.width()),
        );
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            responder = true;
        }
        if hay_texto {
            if boton_redondo(ui, pos2(barra.right() - 24.0, cy), 22.0, "est-enviar", VERDE(), iconos::enviar, 20.0, Color32::BLACK)
                .on_hover_text("Enviar")
                .clicked()
            {
                responder = true;
            }
        } else {
            // Reacciones rápidas y corazón.
            for (k, e) in ["😍", "😂", "😮"].into_iter().enumerate() {
                let c = pos2(barra.right() - 144.0 + k as f32 * 40.0, cy);
                let rr = ui.interact(Rect::from_center_size(c, Vec2::splat(38.0)), ui.id().with(("est-reac", k)), Sense::click());
                if rr.hovered() {
                    p.circle_filled(c, 19.0, Color32::from_white_alpha(30));
                }
                let tam = if rr.hovered() { 26.0 } else { 23.0 };
                p.text(c, Align2::CENTER_CENTER, e, fuente(tam), Color32::WHITE);
                if rr.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    reaccion = Some(e);
                }
            }
            let c = pos2(barra.right() - 20.0, cy);
            let rh = ui.interact(Rect::from_center_size(c, Vec2::splat(38.0)), ui.id().with("est-corazon"), Sense::click());
            if rh.hovered() {
                p.circle_filled(c, 19.0, Color32::from_white_alpha(30));
            }
            icono_corazon(&p, c, 22.0, if rh.hovered() { ROJO() } else { Color32::WHITE });
            if rh.on_hover_text("Me encanta").on_hover_cursor(CursorIcon::PointingHand).clicked() {
                reaccion = Some("❤️");
            }
        }

        // Flechas ‹ › a los lados, fuera del cuadro.
        for dir in [-1i32, 1] {
            let x = if dir < 0 { (cuadro.left() - 44.0).max(rect.left() + 28.0) } else { (cuadro.right() + 44.0).min(rect.right() - 28.0) };
            let c = pos2(x, cuadro.center().y);
            let r = ui.interact(Rect::from_center_size(c, Vec2::splat(44.0)), ui.id().with(("est-flecha", dir)), Sense::click());
            p.circle_filled(c, 22.0, Color32::from_white_alpha(if r.hovered() { 50 } else { 25 }));
            chevron(&p, c, dir as f32, 26.0, Color32::WHITE);
            if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                mover = dir;
            }
        }

        // Atrás y cerrar.
        if boton_icono(ui, pos2(rect.left() + 36.0, rect.top() + 36.0), 20.0, "est-atras", |p, c, _| iconos::atras(p, c, 22.0, Color32::WHITE)).clicked() {
            cerrar = true;
        }
        if boton_icono(ui, pos2(rect.right() - 36.0, rect.top() + 36.0), 20.0, "est-cerrar", |p, c, _| iconos::cerrar(p, c, 22.0, Color32::WHITE)).clicked() {
            cerrar = true;
        }
    });

    // Responder al estado (o reaccionar): va al chat privado con el autor, citando el estado.
    if responder {
        let texto = respuesta.trim().to_string();
        if !texto.is_empty() {
            responder_estado(app, &jid, &m, texto);
            aviso(app, "Respuesta enviada");
            respuesta.clear();
        }
    }
    if let Some(e) = reaccion {
        responder_estado(app, &jid, &m, e.to_string());
        aviso(app, "Reacción enviada");
    }
    if aviso_sticker {
        aviso(app, "Responder con stickers no está disponible en este cliente");
    }
    guardar(ctx, "est_respuesta", respuesta);
    guardar(ctx, "est_pausa", pausa);
    guardar(ctx, "est_silencio", silencio);
    guardar(ctx, "est_mantenido", mantener);
    guardar(ctx, "est_pulsado", pulsado_desde);
    if silenciar_contacto {
        app.enviar(Comando::SilenciarEstados { jid: jid.clone(), silenciar: true });
        aviso(app, "Se silenciaron sus actualizaciones de estado");
    }

    if ir_al_chat {
        super::video::detener();
        app.estado_abierto = None;
        app.seccion = Seccion::Chats;
        app.abrir_chat(&jid);
        return;
    }
    if cerrar {
        super::video::detener();
        app.estado_abierto = None;
        guardar(ctx, "est_respuesta", String::new());
        guardar(ctx, "est_mantenido", false);
    } else if mover != 0 {
        mover_estado(app, jid, idx, n, mover, &orden);
    } else if pausa || mantener || video_cargando || ctx.memory(|mm| mm.has_focus(id_respuesta)) || egui::Popup::is_any_open(ctx) {
        // Detenido: se "congela" el tiempo transcurrido.
        let desde = Instant::now().checked_sub(Duration::from_secs_f32(t)).unwrap_or_else(Instant::now);
        app.estado_abierto = Some((jid, idx, desde));
    }
    ctx.request_repaint_after(Duration::from_millis(30));
}

// ---------------------------------------------------------------------------
// Canales (§6)
// ---------------------------------------------------------------------------

/// Pantalla del panel izquierdo de Canales.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum VistaCanales {
    Lista,
    /// "← Buscar canales" (§6.1).
    Buscar,
}

/// Categorías del directorio (chips de "Buscar canales").
const CATEGORIAS_CANALES: [&str; 9] = [
    "Todos",
    "Explorar",
    "Entretenimiento",
    "Deportes",
    "Noticias e información",
    "Estilo de vida",
    "Organizaciones",
    "Personas",
    "Negocios",
];

/// Países del diálogo "Región".
const PAISES: [&str; 72] = [
    "Alemania", "Arabia Saudita", "Argelia", "Argentina", "Australia", "Austria", "Bangladés", "Bélgica", "Bolivia", "Brasil", "Canadá", "Chile",
    "China", "Colombia", "Comoras", "Congo", "Corea del Norte", "Corea del Sur", "Costa Rica", "Cuba", "Dinamarca", "Ecuador", "Egipto",
    "El Salvador", "Emiratos Árabes Unidos", "España", "Estados Unidos", "Etiopía", "Filipinas", "Finlandia", "Francia", "Ghana", "Grecia",
    "Guatemala", "Haití", "Honduras", "India", "Indonesia", "Irlanda", "Israel", "Italia", "Jamaica", "Japón", "Kenia", "Malasia", "Marruecos",
    "México", "Nicaragua", "Nigeria", "Noruega", "Nueva Zelanda", "Países Bajos", "Pakistán", "Panamá", "Paraguay", "Perú", "Polonia",
    "Portugal", "Puerto Rico", "Reino Unido", "República Dominicana", "Rusia", "Senegal", "Sudáfrica", "Suecia", "Suiza", "Tailandia",
    "Turquía", "Ucrania", "Uruguay", "Venezuela", "Vietnam",
];

struct FilaCanal {
    id: String,
    nombre: String,
    verificado: bool,
    ts: i64,
    no_leidos: u32,
    fijado: bool,
    silenciado: bool,
    ultimo: Option<Mensaje>,
}

/// Acciones del menú ▾ de una fila de canal.
#[derive(Clone, Debug)]
enum AccCanal {
    Info(String),
    Fijar(String, bool),
    Silenciar(String, bool),
    NoLeido(String, bool),
    CopiarEnlace(String),
    Dejar(String),
}

/// Acciones del menú de una actualización (mensaje) de canal.
#[derive(Clone, Debug)]
enum AccMensaje {
    Copiar(String),
    Reaccionar(&'static str),
    Reenviar,
    MetaAi,
    CopiarEnlace,
    Reportar,
}

/// Datos de un canal copiados del estado.
struct DatosCanal {
    nombre: String,
    verificado: bool,
    seguidores: u64,
    descripcion: String,
    silenciado: bool,
    mensajes: Vec<Mensaje>,
}

/// "3.6 K seguidores" / "227.7 M de seguidores".
fn texto_seguidores(n: u64) -> String {
    if n >= 1_000_000 { format!("{} de seguidores", seguidores(n)) } else { format!("{} seguidores", seguidores(n)) }
}

/// "227,793,282" (separador de miles).
fn miles(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Cuadrícula 2×2 (⊞ "Descubrir más" / "Explorar canales").
fn icono_cuadricula(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let s = tam * 0.17;
    let st = Stroke::new((tam * 0.07).max(1.3), color);
    for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        p.rect_stroke(Rect::from_center_size(c + vec2(dx * s * 1.25, dy * s * 1.25), Vec2::splat(s * 2.0)), 2.0, st, egui::StrokeKind::Middle);
    }
}

/// Abre un canal en el panel derecho (pide sus mensajes y lo marca como leído).
fn abrir_canal(app: &mut App, id: &str) {
    app.enviar(Comando::CanalMensajes { jid: id.to_string() });
    {
        let mut e = app.estado.lock().unwrap();
        if let Some(c) = e.datos.chats.get_mut(id) {
            c.no_leidos = 0;
        }
        e.sucio = true;
    }
    app.canal_abierto = Some(id.to_string());
}

/// Cambia una propiedad local de un canal (y muestra un aviso opcional) sin soltar y
/// volver a tomar el candado.
fn cambiar_canal(app: &App, id: &str, aviso_txt: Option<&str>, f: impl FnOnce(&mut crate::estado::Chat)) {
    let mut e = app.estado.lock().unwrap();
    if let Some(c) = e.datos.chats.get_mut(id) {
        f(c);
    }
    e.sucio = true;
    if let Some(t) = aviso_txt {
        e.aviso = Some(t.to_string());
    }
}

/// Opciones del menú ▾ de una fila de canal (§6).
fn menu_fila_canal(ui: &mut Ui, f: &FilaCanal, acc: &mut Option<AccCanal>) {
    let mut a = None;
    if item(ui, iconos::info, "Info. del canal", TEXTO()).clicked() {
        a = Some(AccCanal::Info(f.id.clone()));
    }
    if item(ui, iconos::fijar, if f.fijado { "Desfijar canal" } else { "Fijar canal" }, TEXTO()).clicked() {
        a = Some(AccCanal::Fijar(f.id.clone(), !f.fijado));
    }
    if f.silenciado {
        if item(ui, iconos::campana, "Desactivar silencio de notificaciones", TEXTO()).clicked() {
            a = Some(AccCanal::Silenciar(f.id.clone(), false));
        }
    } else if item(ui, iconos::silenciado, "Silenciar notificaciones", TEXTO()).clicked() {
        a = Some(AccCanal::Silenciar(f.id.clone(), true));
    }
    if f.no_leidos > 0 {
        if item(ui, iconos::chats, "Marcar como leído", TEXTO()).clicked() {
            a = Some(AccCanal::NoLeido(f.id.clone(), false));
        }
    } else if item(ui, iconos::chats, "Marcar como no leído", TEXTO()).clicked() {
        a = Some(AccCanal::NoLeido(f.id.clone(), true));
    }
    if item(ui, iconos::enlace, "Copiar enlace", TEXTO()).clicked() {
        a = Some(AccCanal::CopiarEnlace(f.id.clone()));
    }
    if item(ui, iconos::salir, "Dejar de seguir", TEXTO()).clicked() {
        a = Some(AccCanal::Dejar(f.id.clone()));
    }
    if a.is_some() {
        *acc = a;
        ui.close();
    }
}

/// Fila de un canal del directorio con el botón "Seguir".
fn fila_directorio(app: &mut App, ui: &mut Ui, d: &crate::estado::CanalDirectorio, seguir: &mut Option<String>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
    let r = r.shrink2(vec2(10.0, 0.0));
    if !ui.is_rect_visible(r) {
        return;
    }
    app.dibujar_avatar(ui, pos2(r.left() + 37.0, r.center().y), 24.0, &d.jid);
    let x = r.left() + 76.0;
    let boton = Rect::from_min_size(pos2(r.right() - 92.0, r.center().y - 16.0), vec2(76.0, 32.0));
    let wn = pintar_linea(ui, pos2(x, r.top() + 14.0), &d.nombre, fuente(16.5), TEXTO(), boton.left() - x - 30.0).x;
    if d.verificado {
        insignia_verificado(ui.painter(), pos2(x + wn + 11.0, r.top() + 25.0));
    }
    pintar_linea(ui, pos2(x, r.top() + 39.0), &texto_seguidores(d.seguidores), fuente(13.5), GRIS(), boton.left() - x - 10.0);
    if pildora(ui, boton, ("seguir", &d.jid), CHIP_SEL(), "Seguir", negrita(14.0), CHIP_SEL_TEXTO(), None).clicked() {
        *seguir = Some(d.jid.clone());
    }
}

/// Pide el directorio de canales una sola vez por sesión (o siempre con `forzar`).
fn pedir_directorio(app: &App, ctx: &egui::Context, forzar: bool) {
    if forzar || !leer::<bool>(ctx, "can_dir_pedido").unwrap_or(false) {
        guardar(ctx, "can_dir_pedido", true);
        app.enviar(Comando::Directorio);
    }
}

pub fn canales_lista(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let ctx = ui.ctx().clone();
    if leer::<VistaCanales>(&ctx, "can_vista") == Some(VistaCanales::Buscar) {
        buscar_canales(app, ui);
        dialogos_canales(app, &ctx);
        return;
    }
    let cab = cabecera(ui, "Canales");
    let rm = boton_icono(ui, pos2(cab.right() - 40.0, cab.center().y), 20.0, "can-mas", |p, c, _| iconos::mas_circulo(p, c, 24.0, TEXTO())).on_hover_text("Menú");
    let mut ir_buscar = false;
    egui::Popup::menu(&rm).show(|ui| {
        if item(ui, iconos::mas, "Crear canal", TEXTO()).clicked() {
            guardar(&ctx, "crear_canal", true);
            guardar(&ctx, "crear_canal_paso", 0u8);
            ui.close();
        }
        if item(ui, iconos::buscar, "Buscar canales", TEXTO()).clicked() {
            ir_buscar = true;
            ui.close();
        }
    });
    buscador(ui, &mut app.busqueda_seccion, "Buscar", "canales");

    let filtro = super::sin_tildes(&app.busqueda_seccion);
    let (mut filas, directorio): (Vec<FilaCanal>, Vec<crate::estado::CanalDirectorio>) = {
        let e = app.estado.lock().unwrap();
        let filas = e
            .canales()
            .into_iter()
            .map(|c| FilaCanal {
                id: c.id.clone(),
                nombre: e.nombre_de(&c.id),
                verificado: c.verificado,
                ts: c.ultimo_ts,
                no_leidos: c.no_leidos,
                fijado: c.fijado,
                silenciado: c.silenciado,
                ultimo: c.mensajes.last().cloned(),
            })
            .filter(|f| filtro.is_empty() || super::sin_tildes(&f.nombre).contains(&filtro))
            .collect();
        let dir = e
            .directorio
            .iter()
            .filter(|d| filtro.is_empty() || super::sin_tildes(&d.nombre).contains(&filtro))
            .take(5)
            .cloned()
            .collect();
        (filas, dir)
    };
    // Fijados primero.
    filas.sort_by(|a, b| b.fijado.cmp(&a.fijado).then(b.ts.cmp(&a.ts)));
    if directorio.is_empty() {
        pedir_directorio(app, &ctx, false);
    }

    let mut seguir: Option<String> = None;
    let mut abrir: Option<String> = None;
    let mut accion: Option<AccCanal> = None;
    let mut boton: Option<usize> = None;
    egui::ScrollArea::vertical().id_salt("canales").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if filas.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new(if filtro.is_empty() { "Aún no sigues ningún canal" } else { "No se encontraron canales" }).color(GRIS()).font(fuente(14.0)));
            });
            ui.add_space(10.0);
        }
        for f in &filas {
            let sel = app.canal_abierto.as_deref() == Some(f.id.as_str());
            let (r, resp) = fila(ui, 72.0, sel);
            if !ui.is_rect_visible(r) {
                continue;
            }
            app.dibujar_avatar(ui, pos2(r.left() + 37.0, r.center().y), 24.0, &f.id);
            let x = r.left() + 76.0;
            let derecha = r.right() - 15.0;
            let color_hora = if f.no_leidos > 0 { VERDE() } else { GRIS() };
            let g_hora = una_linea(ui, &hora_lista(f.ts), fuente(12.0), color_hora, 100.0);
            let wh = g_hora.size().x;
            ui.painter().galley(pos2(derecha - wh, r.top() + 17.0), g_hora, color_hora);
            let wn = pintar_linea(ui, pos2(x, r.top() + 13.0), &f.nombre, fuente(16.5), TEXTO(), derecha - x - wh - 30.0).x;
            if f.verificado {
                insignia_verificado(ui.painter(), pos2(x + wn + 11.0, r.top() + 24.0));
            }

            // Vista previa con icono de media; a la derecha iconos de estado, badge y ▾.
            let encima = resp.hovered();
            let mut reserva = 30.0;
            if f.no_leidos > 0 {
                badge(ui.painter(), pos2(derecha - 10.0 - if encima { 28.0 } else { 0.0 }, r.top() + 48.0), f.no_leidos);
                reserva += 30.0;
            }
            let mut xi = derecha - reserva + 8.0;
            if f.silenciado {
                iconos::silenciado(ui.painter(), pos2(xi, r.top() + 48.0), 16.0, GRIS_ICONO());
                xi -= 22.0;
                reserva += 22.0;
            }
            if f.fijado {
                iconos::fijar(ui.painter(), pos2(xi, r.top() + 48.0), 16.0, GRIS_ICONO());
                reserva += 22.0;
            }
            let mut xv = x;
            if let Some(m) = &f.ultimo {
                let (ic, t) = etiqueta_media(m);
                if let Some(ic) = ic {
                    ic(ui.painter(), pos2(xv + 8.0, r.top() + 48.0), 16.0, GRIS());
                    xv += 21.0;
                }
                pintar_linea(ui, pos2(xv, r.top() + 38.0), &t, fuente(14.0), GRIS(), derecha - xv - reserva);
            }
            let fl = flecha_fila(ui, pos2(derecha - 8.0, r.top() + 48.0), ("canal", &f.id), encima);
            egui::Popup::menu(&fl).show(|ui| menu_fila_canal(ui, f, &mut accion));
            resp.context_menu(|ui| menu_fila_canal(ui, f, &mut accion));
            if resp.clicked() {
                abrir = Some(f.id.clone());
            }
        }

        // Sugerencias: "Busca canales para seguir".
        if !directorio.is_empty() {
            ui.add_space(8.0);
            titulo_lista(ui, "Busca canales para seguir", negrita(16.0), TEXTO(), 48.0);
            for d in &directorio {
                fila_directorio(app, ui, d, &mut seguir);
            }
        }
        // Botones "Descubrir más" y "Crear canal".
        ui.add_space(12.0);
        for (i, (texto, icono)) in [("Descubrir más", icono_cuadricula as Icono), ("Crear canal", iconos::mas as Icono)].into_iter().enumerate() {
            let (fr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
            let rb = fr.shrink2(vec2(20.0, 4.0));
            let resp = ui.interact(rb, ui.id().with(("can-boton", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            ui.painter().rect_filled(rb, 21.0, if resp.hovered() { HOVER() } else { FONDO() });
            ui.painter().rect_stroke(rb, 21.0, Stroke::new(1.0, super::BORDE()), egui::StrokeKind::Inside);
            let wt = ancho_texto(ui.painter(), texto, negrita(14.5));
            let x0 = rb.center().x - (wt + 26.0) / 2.0;
            icono(ui.painter(), pos2(x0 + 9.0, rb.center().y), 18.0, VERDE());
            ui.painter().text(pos2(x0 + 26.0, rb.center().y), Align2::LEFT_CENTER, texto, negrita(14.5), VERDE());
            if resp.clicked() {
                boton = Some(i);
            }
        }
        ui.add_space(12.0);
    });

    match boton {
        Some(0) => ir_buscar = true,
        Some(_) => {
            guardar(&ctx, "crear_canal", true);
            guardar(&ctx, "crear_canal_paso", 0u8);
        }
        None => {}
    }
    if ir_buscar {
        guardar(&ctx, "can_vista", VistaCanales::Buscar);
        pedir_directorio(app, &ctx, true);
    }
    if let Some(jid) = seguir {
        app.enviar(Comando::SeguirCanal { jid, seguir: true });
    }
    if let Some(a) = accion {
        aplicar_acc_canal(app, &ctx, a);
    }
    if let Some(id) = abrir {
        abrir_canal(app, &id);
    }
    dialogos_canales(app, &ctx);
}

/// Aplica una acción del menú ▾ de un canal.
fn aplicar_acc_canal(app: &mut App, ctx: &egui::Context, a: AccCanal) {
    match a {
        AccCanal::Info(id) => {
            abrir_canal(app, &id);
            guardar(ctx, "can_info", true);
        }
        AccCanal::Fijar(id, si) => cambiar_canal(app, &id, None, |c| c.fijado = si),
        AccCanal::Silenciar(id, si) => {
            cambiar_canal(app, &id, Some(if si { "Canal silenciado" } else { "Se desactivó el silencio del canal" }), |c| c.silenciar(if si { -1 } else { 0 }));
            app.enviar(Comando::SilenciarCanal { jid: id, silenciar: si });
        }
        AccCanal::NoLeido(id, si) => cambiar_canal(app, &id, None, |c| c.no_leidos = if si { c.no_leidos.max(1) } else { 0 }),
        AccCanal::CopiarEnlace(id) => {
            let enlace = app.estado.lock().unwrap().datos.chats.get(&id).map(|c| c.enlace.clone()).unwrap_or_default();
            if enlace.is_empty() {
                aviso(app, "WhatsApp no dio un enlace para este canal");
            } else {
                ctx.copy_text(enlace);
                aviso(app, "Enlace del canal copiado");
            }
        }
        AccCanal::Dejar(id) => guardar(ctx, "can_dejar", Some(id)),
    }
}

/// Diálogos de Canales: "Crear canal", "Región" y confirmación de "Dejar de seguir".
fn dialogos_canales(app: &mut App, ctx: &egui::Context) {
    dialogo_crear_canal(app, ctx);
    dialogo_region(app, ctx);
    if let Some(id) = leer::<Option<String>>(ctx, "can_dejar").flatten() {
        let nombre = app.estado.lock().unwrap().nombre_de(&id);
        match dialogo_confirmar(
            ctx,
            "can-dejar",
            &format!("¿Quieres dejar de seguir {nombre}?"),
            "Ya no recibirás las actualizaciones de este canal.",
            "Dejar de seguir",
            true,
        ) {
            Some(true) => {
                app.enviar(Comando::SeguirCanal { jid: id.clone(), seguir: false });
                if app.canal_abierto.as_deref() == Some(id.as_str()) {
                    app.canal_abierto = None;
                    guardar(ctx, "can_info", false);
                }
                guardar(ctx, "can_dejar", None::<String>);
            }
            Some(false) => guardar(ctx, "can_dejar", None::<String>),
            None => {}
        }
    }
}

/// Panel "← Buscar canales" (§6.1): buscador, chips de categorías, región y directorio.
fn buscar_canales(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let (cab, volver) = cabecera_atras(ui, "Buscar canales", "buscar-canales", false);
    if boton_icono(ui, pos2(cab.right() - 36.0, cab.center().y), 18.0, "can-region", |p, c, col| iconos::filtro(p, c, 22.0, col))
        .on_hover_text("Seleccionar región")
        .clicked()
    {
        guardar(&ctx, "can_region_abierta", true);
    }
    let mut busq: String = leer(&ctx, "can_busq").unwrap_or_default();
    buscador(ui, &mut busq, "Buscar", "buscar-canales");
    guardar(&ctx, "can_busq", busq.clone());

    // Chips de categorías (en varias líneas si no caben).
    let cat: usize = leer(&ctx, "can_cat").unwrap_or(0);
    let ancho = ui.available_width();
    let posiciones: Vec<(f32, f32)> = {
        let p = ui.painter();
        let (mut x, mut y) = (20.0, 0.0);
        CATEGORIAS_CANALES
            .iter()
            .map(|t| {
                let w = ancho_chip(p, t);
                if x + w > ancho - 20.0 && x > 20.0 {
                    x = 20.0;
                    y += 40.0;
                }
                let pos = (x, y);
                x += w + 8.0;
                pos
            })
            .collect()
    };
    let alto_chips = posiciones.last().map(|(_, y)| y + 40.0).unwrap_or(40.0) + 8.0;
    let (zona, _) = ui.allocate_exact_size(vec2(ancho, alto_chips), Sense::hover());
    for (i, (t, (x, y))) in CATEGORIAS_CANALES.iter().zip(posiciones.iter()).enumerate() {
        if chip(ui, pos2(zona.left() + x, zona.top() + y), t, cat == i, ("can-cat", i)).clicked() {
            guardar(&ctx, "can_cat", i);
        }
    }
    let region: String = leer(&ctx, "can_region").unwrap_or_default();

    let filtro = super::sin_tildes(&busq);
    let directorio: Vec<crate::estado::CanalDirectorio> = {
        let e = app.estado.lock().unwrap();
        e.directorio.iter().filter(|d| filtro.is_empty() || super::sin_tildes(&d.nombre).contains(&filtro)).cloned().collect()
    };
    let pedido = leer::<bool>(&ctx, "can_dir_pedido").unwrap_or(false);

    let mut seguir: Option<String> = None;
    let mut ver_todos = false;
    let mut reintentar = false;
    egui::ScrollArea::vertical().id_salt("buscar-canales").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if !region.is_empty() {
            titulo_lista(ui, &format!("Región: {region}"), fuente(13.5), GRIS(), 28.0);
        }
        if directorio.is_empty() {
            ui.add_space(30.0);
            if pedido && filtro.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add(egui::Spinner::new().size(28.0).color(VERDE()));
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new("Cargando canales…").color(GRIS()).font(fuente(14.0)));
                });
            } else {
                ui.vertical_centered(|ui| ui.label(egui::RichText::new("No se encontraron canales").color(GRIS()).font(fuente(14.0))));
            }
            ui.add_space(14.0);
            let (fr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
            if pildora(ui, Rect::from_center_size(fr.center(), vec2(130.0, 36.0)), "can-reintentar", CHIP_SEL(), "Reintentar", negrita(14.0), CHIP_SEL_TEXTO(), None).clicked() {
                reintentar = true;
            }
            return;
        }
        // Encabezado de sección con enlace "Ver todos" opcional.
        let mut encabezado = |ui: &mut Ui, t: &str, enlace: bool| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
            ui.painter().text(pos2(r.left() + 20.0, r.center().y), Align2::LEFT_CENTER, t, negrita(16.0), TEXTO());
            if enlace && enlace_verde(ui, pos2(r.right() - 20.0, r.center().y), Align2::RIGHT_CENTER, "Ver todos", negrita(14.0), ("ver-todos", t)).clicked() {
                ver_todos = true;
            }
        };
        if !filtro.is_empty() {
            encabezado(ui, "Resultados", false);
            for d in &directorio {
                fila_directorio(app, ui, d, &mut seguir);
            }
        } else if cat == 0 {
            encabezado(ui, "Explora canales", directorio.len() > 4);
            for d in directorio.iter().take(4) {
                fila_directorio(app, ui, d, &mut seguir);
            }
            if directorio.len() > 4 {
                ui.add_space(8.0);
                encabezado(ui, "Explorar más canales", false);
                for d in directorio.iter().skip(4) {
                    fila_directorio(app, ui, d, &mut seguir);
                }
            }
        } else {
            encabezado(ui, if cat == 1 { "Explora canales" } else { CATEGORIAS_CANALES[cat] }, false);
            if cat >= 2 {
                parrafo(ui, "Este cliente todavía no puede filtrar el directorio por categoría: se muestran los canales recomendados.", GRIS(), 20.0);
            }
            for d in &directorio {
                fila_directorio(app, ui, d, &mut seguir);
            }
        }
        ui.add_space(16.0);
    });
    if ver_todos {
        guardar(&ctx, "can_cat", 1usize);
    }
    if reintentar {
        pedir_directorio(app, &ctx, true);
        aviso(app, "Buscando canales…");
    }
    if let Some(jid) = seguir {
        app.enviar(Comando::SeguirCanal { jid, seguir: true });
    }
    if volver {
        guardar(&ctx, "can_vista", VistaCanales::Lista);
    }
}

/// Diálogo modal "✕ Región" con buscador y lista de países (§6.1).
fn dialogo_region(app: &mut App, ctx: &egui::Context) {
    if !leer::<bool>(ctx, "can_region_abierta").unwrap_or(false) {
        return;
    }
    let actual: String = leer(ctx, "can_region").unwrap_or_default();
    let mut busq: String = leer(ctx, "can_region_busq").unwrap_or_default();
    let mut cerrar = capas::esc(ctx, capas::DIALOGO);
    let mut elegido: Option<&'static str> = None;
    let pantalla = ctx.content_rect();
    let caja = Rect::from_center_size(pantalla.center(), vec2(420.0_f32.min(pantalla.width() - 40.0), (pantalla.height() - 80.0).clamp(300.0, 560.0)));
    if fondo_modal(ctx, "region", caja, egui::Order::Foreground) {
        cerrar = true;
    }
    egui::Area::new(Id::new("dialogo-region")).order(egui::Order::Tooltip).fixed_pos(caja.min).show(ctx, |ui| {
        let (rect, _) = ui.allocate_exact_size(caja.size(), Sense::click());
        ui.painter().rect_filled(rect, 16.0, FONDO_RIEL());
        let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        hija.spacing_mut().item_spacing = Vec2::ZERO;
        let (_, x) = cabecera_atras(&mut hija, "Región", "region", true);
        if x {
            cerrar = true;
        }
        buscador(&mut hija, &mut busq, "Buscar país", "region");
        let filtro = chats::clave_orden(&busq);
        egui::ScrollArea::vertical().id_salt("region-lista").auto_shrink([false, false]).show(&mut hija, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for pais in PAISES.iter().filter(|p| filtro.is_empty() || chats::clave_orden(p).contains(&filtro)) {
                if fila_radio(ui, pais, "", actual == *pais).clicked() {
                    elegido = Some(*pais);
                }
            }
            ui.add_space(10.0);
        });
    });
    if let Some(p) = elegido {
        guardar(ctx, "can_region", p.to_string());
        aviso(app, "El directorio de canales todavía no se puede filtrar por región en este cliente");
        cerrar = true;
    }
    if cerrar {
        guardar(ctx, "can_region_abierta", false);
        guardar(ctx, "can_region_busq", String::new());
    } else {
        guardar(ctx, "can_region_busq", busq);
    }
}

/// Pantalla vacía de Canales.
fn canales_vacio(app: &mut App, ui: &mut Ui) {
    let r = ui.max_rect();
    let p = ui.painter().clone();
    let cx = r.center().x;
    let y0 = r.center().y - 120.0;
    iconos::canales(&p, pos2(cx, y0), 64.0, super::GRIS_VACIO());
    p.text(pos2(cx, y0 + 80.0), Align2::CENTER_CENTER, "Descubre canales", fuente(30.0), TEXTO());
    let y = texto_centrado(
        &p,
        cx,
        y0 + 112.0,
        "Entretenimiento, deportes, noticias, estilo de vida, personas y mucho más. Sigue los canales que te interesan.",
        fuente(16.0),
        GRIS(),
        (r.width() - 80.0).min(540.0),
    );
    let yb = y + 50.0;
    if boton_accion(ui, pos2(cx - 53.0, yb), "can-crear", CAMPO(), iconos::mas, TEXTO(), "Crear canal").clicked() {
        guardar(ui.ctx(), "crear_canal", true);
        guardar(ui.ctx(), "crear_canal_paso", 0u8);
    }
    if boton_accion(ui, pos2(cx + 53.0, yb), "can-explorar", CAMPO(), icono_cuadricula, TEXTO(), "Explorar canales").clicked() {
        guardar(ui.ctx(), "can_vista", VistaCanales::Buscar);
        pedir_directorio(app, ui.ctx(), true);
    }
}

pub fn canales_derecha(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let Some(id) = app.canal_abierto.clone() else {
        canales_vacio(app, ui);
        return;
    };
    // Copia de los datos del canal (y lo mantiene como leído).
    let datos = {
        let mut e = app.estado.lock().unwrap();
        let nombre = e.nombre_de(&id);
        match e.datos.chats.get_mut(&id) {
            Some(c) => {
                c.no_leidos = 0;
                let ini = c.mensajes.len().saturating_sub(200);
                Some(DatosCanal {
                    nombre,
                    verificado: c.verificado,
                    seguidores: c.seguidores,
                    descripcion: c.descripcion.clone(),
                    silenciado: c.silenciado,
                    mensajes: c.mensajes[ini..].to_vec(),
                })
            }
            None => None,
        }
    };
    let Some(d) = datos else {
        app.canal_abierto = None;
        canales_vacio(app, ui);
        return;
    };

    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let r = ui.max_rect();
    let info_abierta: bool = leer(&ctx, "can_info").unwrap_or(false);
    let ancho_info = if info_abierta { (r.width() * 0.42).clamp(320.0, 430.0) } else { 0.0 };
    let zona_chat = Rect::from_min_max(r.min, pos2(r.right() - ancho_info, r.bottom()));
    let mut ui_chat = ui.new_child(egui::UiBuilder::new().max_rect(zona_chat));
    ui_chat.set_clip_rect(zona_chat);
    vista_canal(app, &mut ui_chat, &id, &d);
    if info_abierta && app.canal_abierto.is_some() {
        let zona_info = Rect::from_min_max(pos2(zona_chat.right(), r.top()), r.max);
        ui.painter().rect_filled(zona_info, 0.0, FONDO());
        ui.painter().vline(zona_info.left(), zona_info.y_range(), Stroke::new(1.0, DIVISOR()));
        let mut ui_info = ui.new_child(egui::UiBuilder::new().max_rect(zona_info));
        ui_info.set_clip_rect(zona_info);
        panel_info_canal(app, &mut ui_info, &id, &d);
    }
}

/// Cabecera, buscador y mensajes de un canal (§6.3).
fn vista_canal(app: &mut App, ui: &mut Ui, id: &str, d: &DatosCanal) {
    let ctx = ui.ctx().clone();
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let r = ui.max_rect();
    let p = ui.painter().clone();

    // Cabecera: avatar + nombre + ✔ + seguidores; campana · Buscar · Menú.
    let cab = Rect::from_min_size(r.min, vec2(r.width(), 64.0));
    p.rect_filled(cab, 0.0, FONDO_RIEL());
    let zona_nombre = Rect::from_min_max(cab.min, pos2(cab.right() - 160.0, cab.bottom()));
    let r_nombre = ui.interact(zona_nombre, ui.id().with(("can-cab", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    app.dibujar_avatar(ui, pos2(cab.left() + 36.0, cab.center().y), 20.0, id);
    let wn = pintar_linea(ui, pos2(cab.left() + 68.0, cab.top() + 12.0), &d.nombre, fuente(16.5), TEXTO(), cab.width() - 240.0).x;
    if d.verificado {
        insignia_verificado(&p, pos2(cab.left() + 68.0 + wn + 11.0, cab.top() + 23.0));
    }
    let sub = if d.seguidores > 0 { texto_seguidores(d.seguidores) } else { "Canal".to_string() };
    pintar_linea(ui, pos2(cab.left() + 68.0, cab.top() + 36.0), &sub, fuente(13.0), GRIS(), cab.width() - 240.0);
    if r_nombre.clicked() {
        let abierta: bool = leer(&ctx, "can_info").unwrap_or(false);
        guardar(&ctx, "can_info", !abierta);
    }

    let mut accion_menu: Option<u8> = None;
    let rm = boton_icono(ui, pos2(cab.right() - 32.0, cab.center().y), 20.0, ("can-menu", id), |p, c, col| iconos::menu(p, c, 22.0, col)).on_hover_text("Menú");
    egui::Popup::menu(&rm).show(|ui| {
        let opciones: [(Icono, &str, Color32); 6] = [
            (iconos::info, "Info. del canal", TEXTO()),
            (iconos::buscar, "Buscar", TEXTO()),
            (iconos::seleccionar, "Seleccionar actualizaciones", TEXTO()),
            (iconos::cerrar, "Cerrar canal", TEXTO()),
            (icono_bandera, "Reportar", TEXTO()),
            (iconos::salir, "Dejar de seguir", TEXTO()),
        ];
        for (i, (ic, t, col)) in opciones.iter().enumerate() {
            if item(ui, *ic, t, *col).clicked() {
                accion_menu = Some(i as u8);
                ui.close();
            }
        }
    });
    let buscando: Option<String> = leer(&ctx, "can_buscar").unwrap_or(None);
    if boton_icono(ui, pos2(cab.right() - 78.0, cab.center().y), 20.0, ("can-lupa", id), |p, c, col| iconos::buscar(p, c, 22.0, col))
        .on_hover_text("Buscar")
        .clicked()
    {
        accion_menu = Some(1);
    }
    if boton_icono(ui, pos2(cab.right() - 124.0, cab.center().y), 20.0, ("can-campana", id), |p, c, col| {
        if d.silenciado {
            campana_tachada(p, c, 22.0, col)
        } else {
            iconos::campana(p, c, 22.0, col)
        }
    })
    .on_hover_text(if d.silenciado { "Desactivar silencio" } else { "Silenciar" })
    .clicked()
    {
        aplicar_acc_canal(app, &ctx, AccCanal::Silenciar(id.to_string(), !d.silenciado));
    }
    match accion_menu {
        Some(0) => guardar(&ctx, "can_info", true),
        Some(1) => guardar(&ctx, "can_buscar", if buscando.is_some() { None } else { Some(String::new()) }),
        Some(2) => aviso(app, "Seleccionar actualizaciones no está disponible en este cliente"),
        Some(3) => {
            app.canal_abierto = None;
            guardar(&ctx, "can_info", false);
            guardar(&ctx, "can_buscar", None::<String>);
            return;
        }
        Some(4) => aviso(app, "Reportar canales no está disponible en este cliente"),
        Some(_) => guardar(&ctx, "can_dejar", Some(id.to_string())),
        None => {}
    }

    // Buscador opcional bajo la cabecera.
    let mut top = cab.bottom();
    let mut filtro = String::new();
    if let Some(mut texto) = buscando {
        let zona = Rect::from_min_size(pos2(r.left(), top + 6.0), vec2(r.width(), 52.0));
        let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(zona));
        buscador(&mut hija, &mut texto, "Buscar", "canal-buscar");
        filtro = texto.to_lowercase();
        guardar(&ctx, "can_buscar", Some(texto));
        top += 58.0;
    }

    // Desplazamiento al final al abrir el canal (y mientras llegan sus mensajes).
    let ahora = ctx.input(|i| i.time);
    let (prev_id, prev_n, abierto_en): (String, usize, f64) = leer(&ctx, "can_scroll").unwrap_or_default();
    let mut bajar: u8 = leer(&ctx, "can_bajar").unwrap_or(0);
    let n = d.mensajes.len();
    let abierto_en = if prev_id != id {
        bajar = 12;
        ahora
    } else {
        if prev_n != n && ahora - abierto_en < 8.0 {
            bajar = 12;
        }
        abierto_en
    };
    guardar(&ctx, "can_scroll", (id.to_string(), n, abierto_en));

    // Mensajes (sin barra de redacción para seguidores).
    let medio = Rect::from_min_max(pos2(r.left(), top), r.max);
    let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(medio));
    hija.set_clip_rect(medio.intersect(ui.clip_rect()));
    let mut acc: Option<(String, AccMensaje)> = None;
    egui::ScrollArea::vertical()
        .id_salt(("canal", id))
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(&mut hija, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.add_space(12.0);
            let ancho = ui.available_width();
            let margen = (ancho * 0.06).clamp(16.0, 64.0);
            let maxw = (ancho * 0.7).min(520.0);
            let mut ts_prev = 0i64;
            let mut alguno = false;
            for m in d.mensajes.iter().filter(|m| filtro.is_empty() || super::sin_tildes(&m.texto).contains(&filtro)) {
                alguno = true;
                // Pastilla de día.
                if ts_prev == 0 || !mismo_dia(ts_prev, m.ts) {
                    let (rd, _) = ui.allocate_exact_size(vec2(ancho, 40.0), Sense::hover());
                    let t = etiqueta_dia(m.ts);
                    let w = ancho_texto(ui.painter(), &t, fuente(12.5)) + 24.0;
                    ui.painter().rect_filled(Rect::from_center_size(rd.center(), vec2(w, 26.0)), 8.0, FONDO_RIEL());
                    ui.painter().text(rd.center(), Align2::CENTER_CENTER, t, fuente(12.5), GRIS());
                }
                ts_prev = m.ts;
                if let Some(a) = burbuja_canal(app, ui, m, margen, maxw) {
                    acc = Some((m.id.clone(), a));
                }
            }
            if !alguno {
                ui.add_space(40.0);
                let t = if filtro.is_empty() { "Cargando actualizaciones…" } else { "No se encontraron actualizaciones" };
                ui.vertical_centered(|ui| ui.label(egui::RichText::new(t).color(GRIS()).font(fuente(14.0))));
            }
            ui.add_space(10.0);
            if bajar > 0 && filtro.is_empty() {
                ui.scroll_to_cursor(Some(Align::BOTTOM));
            }
        });
    if bajar > 0 {
        guardar(&ctx, "can_bajar", bajar - 1);
        ctx.request_repaint();
    } else {
        guardar(&ctx, "can_bajar", 0u8);
    }

    if let Some((mid, a)) = acc {
        match a {
            AccMensaje::Copiar(t) => {
                if t.is_empty() {
                    aviso(app, "No hay texto para copiar");
                } else {
                    ctx.copy_text(t);
                    aviso(app, "Mensaje copiado");
                }
            }
            AccMensaje::Reaccionar(emoji) => {
                let mut e = app.estado.lock().unwrap();
                let ya = e.mensaje(id, &mid).is_some_and(|m| m.reacciones.iter().any(|(em, q)| q.is_empty() && em == emoji));
                e.poner_reaccion(id, &mid, if ya { "" } else { emoji }, "");
                e.aviso = Some("Las reacciones en canales solo se guardan en este equipo".into());
            }
            AccMensaje::Reenviar => abrir_reenvio(&ctx, vec![(id.to_string(), mid)]),
            AccMensaje::MetaAi => aviso(app, "Meta AI no está disponible en este cliente"),
            AccMensaje::CopiarEnlace => aviso(app, "El enlace de la actualización no está disponible en este cliente"),
            AccMensaje::Reportar => aviso(app, "Reportar no está disponible en este cliente"),
        }
    }
}

/// Menú de una actualización de canal (§6.3): Copiar · Reaccionar · Reenviar ·
/// Pregúntale a Meta AI · Copiar enlace · Reportar.
fn menu_mensaje_canal(ui: &mut Ui, m: &Mensaje, acc: &mut Option<AccMensaje>) {
    let mut a = None;
    if item(ui, icono_copiar, "Copiar", TEXTO()).clicked() {
        a = Some(AccMensaje::Copiar(m.texto.clone()));
    }
    // "Reaccionar" abre un submenú con las reacciones rápidas.
    let anterior = ui.spacing().button_padding;
    ui.spacing_mut().button_padding = vec2(8.0, 11.0);
    let etiqueta = egui::RichText::new(format!("          {}", "Reaccionar")).font(fuente(14.5)).color(TEXTO());
    let sub = ui.menu_button(etiqueta, |ui| {
        ui.horizontal(|ui| {
            for e in REACCIONES {
                let ya = m.reacciones.iter().any(|(em, q)| q.is_empty() && em == e);
                let mut b = egui::Button::new(egui::RichText::new(e).font(fuente(22.0))).frame(ya).min_size(Vec2::splat(38.0));
                if ya {
                    b = b.fill(CAMPO());
                }
                if ui.add(b).clicked() {
                    a = Some(AccMensaje::Reaccionar(e));
                    ui.close();
                }
            }
        });
    });
    ui.spacing_mut().button_padding = anterior;
    iconos::emoji(ui.painter(), pos2(sub.response.rect.left() + 22.0, sub.response.rect.center().y), 18.0, GRIS_ICONO());
    if item(ui, icono_reenviar, "Reenviar", TEXTO()).clicked() {
        a = Some(AccMensaje::Reenviar);
    }
    if item(ui, iconos::meta_ai, "Pregúntale a Meta AI", TEXTO()).clicked() {
        a = Some(AccMensaje::MetaAi);
    }
    if item(ui, iconos::enlace, "Copiar enlace", TEXTO()).clicked() {
        a = Some(AccMensaje::CopiarEnlace);
    }
    if item(ui, icono_bandera, "Reportar", TEXTO()).clicked() {
        a = Some(AccMensaje::Reportar);
    }
    if a.is_some() {
        *acc = a;
        ui.close();
    }
}

/// Burbuja entrante de un canal (texto, foto/video, documento o audio) con píldora de
/// reacciones y menú ▾. Devuelve la acción elegida en su menú.
fn burbuja_canal(app: &mut App, ui: &mut Ui, m: &Mensaje, margen: f32, maxw: f32) -> Option<AccMensaje> {
    let ancho = ui.available_width();
    let p = ui.painter().clone();
    let hora = hora_corta(m.ts);
    let w_hora = ancho_texto(&p, &hora, fuente(11.0));
    let visual = m.media.as_ref().filter(|x| matches!(x.tipo, TipoMedia::Imagen | TipoMedia::Video | TipoMedia::Sticker));
    let archivo = m.media.as_ref().filter(|x| matches!(x.tipo, TipoMedia::Documento | TipoMedia::Audio | TipoMedia::NotaVoz));

    // Medidas.
    let (img_w, img_h) = match visual {
        Some(med) => {
            let w = (maxw - 8.0).min(if med.tipo == TipoMedia::Sticker { 160.0 } else { 330.0 });
            let asp = if med.ancho > 0 && med.alto > 0 { med.alto as f32 / med.ancho as f32 } else { 1.0 };
            (w, (w * asp).clamp(80.0, 420.0))
        }
        None => (0.0, 0.0),
    };
    let ancho_txt = if visual.is_some() { img_w - 12.0 } else { maxw - 24.0 };
    let galley = (!m.texto.is_empty()).then(|| p.layout(m.texto.clone(), fuente(14.5), TEXTO(), ancho_txt.max(60.0)));
    let alto_archivo = if archivo.is_some() { 52.0 } else { 0.0 };
    let alto_txt = galley.as_ref().map(|g| g.size().y + 6.0).unwrap_or(0.0);
    let alto_img = if visual.is_some() { img_h + 4.0 } else { 0.0 };
    let bw = if visual.is_some() {
        img_w + 8.0
    } else {
        let wt = galley.as_ref().map(|g| g.size().x).unwrap_or(0.0);
        let wa = if archivo.is_some() { 240.0 } else { 0.0 };
        (wt.max(wa) + 24.0).max(w_hora + 60.0).min(maxw)
    };
    let bh = 6.0 + alto_img + alto_archivo + alto_txt + 18.0;
    let alto_reacciones = if m.reacciones.is_empty() { 0.0 } else { 22.0 };

    let (fila_r, _) = ui.allocate_exact_size(vec2(ancho, bh + 6.0 + alto_reacciones), Sense::hover());
    if !ui.is_rect_visible(fila_r) {
        return None;
    }
    let b = Rect::from_min_size(pos2(fila_r.left() + margen, fila_r.top()), vec2(bw, bh));
    // Respuesta de toda la burbuja (clic derecho = menú); los elementos de dentro van encima.
    let rb = ui.interact(b, ui.id().with(("can-burbuja", &m.id)), Sense::click());
    p.rect_filled(b, 8.0, BURBUJA_OTRO());
    let mut y = b.top() + 4.0;

    if let Some(med) = visual {
        let ri = Rect::from_min_size(pos2(b.left() + 4.0, y), vec2(img_w, img_h));
        let tex = if med.tipo == TipoMedia::Video {
            app.tex_miniatura(ui.ctx(), &m.id)
        } else {
            let clave = if med.tipo == TipoMedia::Sticker { format!("stk:{}", m.id) } else { format!("img:{}", m.id) };
            let max = if med.tipo == TipoMedia::Sticker { 320 } else { 900 };
            app.tex_remota(&clave, &m.id, med, max, true).or_else(|| app.tex_miniatura(ui.ctx(), &m.id))
        };
        match tex {
            Some(t) => imagen_cubrir(ui, &t, ri, 6),
            None => {
                p.rect_filled(ri, 6.0, CAMPO());
                iconos::foto(&p, ri.center(), 32.0, GRIS_ICONO());
            }
        }
        let resp = ui.interact(ri, ui.id().with(("can-img", &m.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if med.tipo == TipoMedia::Video {
            p.circle_filled(ri.center(), 26.0, Color32::from_black_alpha(150));
            iconos::play(&p, ri.center(), 26.0, Color32::WHITE);
            if med.segundos > 0 {
                p.text(ri.left_bottom() + vec2(8.0, -8.0), Align2::LEFT_BOTTOM, mmss(med.segundos as f32), fuente(12.0), Color32::WHITE);
            }
        }
        if resp.clicked() {
            // Fotos y videos en el visor (los videos se reproducen dentro de la app).
            app.visor = Some((m.id.clone(), med.clone()));
        }
        y += alto_img;
    }

    if let Some(med) = archivo {
        let ra = Rect::from_min_size(pos2(b.left() + 6.0, y + 2.0), vec2(bw - 12.0, 46.0));
        p.rect_filled(ra, 6.0, Color32::from_rgb(0x1d, 0x1e, 0x1e));
        let es_doc = med.tipo == TipoMedia::Documento;
        let ic: Icono = if es_doc { iconos::documento as Icono } else { iconos::play as Icono };
        ic(&p, pos2(ra.left() + 22.0, ra.center().y), 22.0, if es_doc { GRIS_ICONO() } else { VERDE() });
        let t = if es_doc {
            if med.nombre.is_empty() { "Documento".to_string() } else { med.nombre.clone() }
        } else if med.segundos > 0 {
            format!("Audio · {}", mmss(med.segundos as f32))
        } else {
            "Audio".to_string()
        };
        pintar_linea(ui, pos2(ra.left() + 42.0, ra.top() + 6.0), &t, fuente(14.0), TEXTO(), ra.width() - 50.0);
        p.text(pos2(ra.left() + 42.0, ra.bottom() - 6.0), Align2::LEFT_BOTTOM, tamano(med.file_length), fuente(12.0), GRIS());
        let resp = ui.interact(ra, ui.id().with(("can-arch", &m.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() {
            if es_doc {
                app.enviar(Comando::Abrir { id: m.id.clone(), media: med.clone() });
            } else {
                app.pulsar_audio(&m.id, med);
            }
        }
        y += alto_archivo;
    }

    if let Some(g) = galley {
        let x = if visual.is_some() { b.left() + 8.0 } else { b.left() + 10.0 };
        p.galley(pos2(x, y + 3.0), g, TEXTO());
    }
    p.text(pos2(b.right() - 8.0, b.bottom() - 4.0), Align2::RIGHT_BOTTOM, hora, fuente(11.0), HORA_BURBUJA());

    // Píldora de reacciones agregadas ("😂❤️👍 12").
    if !m.reacciones.is_empty() {
        let mut cuenta: HashMap<&str, usize> = HashMap::new();
        for (e, _) in &m.reacciones {
            *cuenta.entry(e.as_str()).or_insert(0) += 1;
        }
        let mut orden: Vec<(&str, usize)> = cuenta.into_iter().collect();
        orden.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let emojis_txt: String = orden.iter().take(3).map(|(e, _)| *e).collect();
        let total = m.reacciones.len();
        let texto = if total > 1 { format!("{emojis_txt} {total}") } else { emojis_txt };
        let w = ancho_texto(&p, &texto, fuente(13.0)) + 18.0;
        let pil = Rect::from_min_size(pos2(b.left() + 8.0, b.bottom() - 4.0), vec2(w, 24.0));
        let mia = m.reacciones.iter().any(|(_, q)| q.is_empty());
        p.rect_filled(pil, 12.0, if mia { CHIP_SEL() } else { FONDO_RIEL() });
        p.rect_stroke(pil, 12.0, Stroke::new(2.0, FONDO()), egui::StrokeKind::Outside);
        p.text(pil.center(), Align2::CENTER_CENTER, texto, fuente(13.0), TEXTO());
    }

    // Menú ▾ (al pasar el ratón) y clic derecho.
    let mut acc = None;
    let encima = ui.rect_contains_pointer(b);
    if encima {
        let esquina = Rect::from_min_size(pos2(b.right() - 40.0, b.top() + 2.0), vec2(38.0, 26.0));
        p.rect_filled(esquina, 8.0, BURBUJA_OTRO().gamma_multiply(0.9));
    }
    let fl = flecha_fila(ui, pos2(b.right() - 16.0, b.top() + 15.0), ("can-msg", &m.id), encima);
    egui::Popup::menu(&fl).show(|ui| menu_mensaje_canal(ui, m, &mut acc));
    rb.context_menu(|ui| menu_mensaje_canal(ui, m, &mut acc));
    acc
}

/// Panel derecho "Info. del canal" (§6.3).
fn panel_info_canal(app: &mut App, ui: &mut Ui, id: &str, d: &DatosCanal) {
    let ctx = ui.ctx().clone();
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let (_, cerrar) = cabecera_atras(ui, "Info. del canal", "info-canal", true);
    let leer_mas: bool = leer::<String>(&ctx, "can_info_leer").is_some_and(|x| x == id);
    let mut acc: Option<u8> = None;
    let mut silenciar: Option<bool> = None;
    let mut expandir = false;
    egui::ScrollArea::vertical().id_salt(("info-canal", id)).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let ancho = ui.available_width();

        // Foto grande, nombre y seguidores.
        let (rf, _) = ui.allocate_exact_size(vec2(ancho, 300.0), Sense::hover());
        let cf = pos2(rf.center().x, rf.top() + 116.0);
        app.dibujar_avatar(ui, cf, 96.0, id);
        let p = ui.painter().clone();
        let wn = ancho_texto(&p, &d.nombre, fuente(22.0)).min(ancho - 60.0);
        let g = una_linea(ui, &d.nombre, fuente(22.0), TEXTO(), ancho - 60.0);
        p.galley(pos2(rf.center().x - wn / 2.0 - if d.verificado { 10.0 } else { 0.0 }, rf.top() + 226.0), g, TEXTO());
        if d.verificado {
            insignia_verificado(&p, pos2(rf.center().x + wn / 2.0 + 4.0, rf.top() + 240.0));
        }
        let sub = if d.seguidores >= 1_000_000 {
            format!("Canal · {} de seguidores", miles(d.seguidores))
        } else {
            format!("Canal · {} seguidores", miles(d.seguidores))
        };
        p.text(pos2(rf.center().x, rf.top() + 276.0), Align2::CENTER_CENTER, sub, fuente(14.5), GRIS());

        // Botones "Siguiendo" · "Reenviar" · "Copiar enlace" · "Buscar".
        let (rb, _) = ui.allocate_exact_size(vec2(ancho, 96.0), Sense::hover());
        let botones: [(&str, Icono); 4] = [("Siguiendo", iconos::check), ("Reenviar", icono_reenviar), ("Copiar enlace", iconos::enlace), ("Buscar", iconos::buscar)];
        let wb = ((ancho - 40.0 - 3.0 * 8.0) / 4.0).min(96.0);
        let x0 = rb.center().x - (wb * 4.0 + 24.0) / 2.0;
        for (i, (t, ic)) in botones.iter().enumerate() {
            let caja = Rect::from_min_size(pos2(x0 + i as f32 * (wb + 8.0), rb.top() + 12.0), vec2(wb, 70.0));
            let resp = ui.interact(caja, ui.id().with(("info-can-b", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            p.rect_stroke(caja, 12.0, Stroke::new(1.0, super::BORDE()), egui::StrokeKind::Inside);
            if resp.hovered() {
                p.rect_filled(caja.shrink(1.0), 12.0, HOVER());
            }
            ic(&p, caja.center() - vec2(0.0, 12.0), 22.0, VERDE());
            let g = una_linea(ui, t, fuente(13.0), TEXTO(), wb - 8.0);
            let wg = g.size().x;
            p.galley(pos2(caja.center().x - wg / 2.0, caja.center().y + 8.0), g, TEXTO());
            if resp.clicked() {
                acc = Some(i as u8);
            }
        }

        // Descripción con "Leer más".
        if !d.descripcion.trim().is_empty() {
            let corto = d.descripcion.chars().count() > 240 && !leer_mas;
            let texto = if corto { format!("{}…", d.descripcion.chars().take(240).collect::<String>()) } else { d.descripcion.clone() };
            let g = ui.painter().layout(texto, fuente(14.5), TEXTO(), ancho - 48.0);
            let (rd, _) = ui.allocate_exact_size(vec2(ancho, g.size().y + 24.0), Sense::hover());
            ui.painter().galley(pos2(rd.left() + 24.0, rd.top() + 10.0), g, TEXTO());
            if corto {
                let (rl, _) = ui.allocate_exact_size(vec2(ancho, 26.0), Sense::hover());
                if enlace_verde(ui, pos2(rl.left() + 24.0, rl.center().y), Align2::LEFT_CENTER, "Leer más", negrita(14.0), "can-leer-mas").clicked() {
                    expandir = true;
                }
            }
        }
        let separador = |ui: &mut Ui| {
            let (s, _) = ui.allocate_exact_size(vec2(ui.available_width(), 13.0), Sense::hover());
            ui.painter().rect_filled(Rect::from_min_size(pos2(s.left(), s.top() + 4.0), vec2(s.width(), 5.0)), 0.0, FONDO_RIEL());
        };
        separador(ui);

        // Interruptor "Silenciado".
        let (r, resp) = fila(ui, 60.0, false);
        campana_tachada(ui.painter(), pos2(r.left() + 26.0, r.center().y), 20.0, GRIS_ICONO());
        ui.painter().text(pos2(r.left() + 58.0, r.center().y), Align2::LEFT_CENTER, "Silenciado", fuente(16.0), TEXTO());
        let ri = interruptor(ui, pos2(r.right() - 36.0, r.center().y), d.silenciado, ("can-silenciado", id));
        if resp.clicked() || ri.clicked() {
            silenciar = Some(!d.silenciado);
        }
        separador(ui);

        // "Canal público" y "Privacidad del perfil".
        let filas_info: [(Icono, &str, &str); 2] = [
            (icono_globo, "Canal público", "Cualquier usuario puede encontrar este canal y ver lo que se compartió."),
            (
                iconos::candado,
                "Privacidad del perfil",
                "Este canal ofrece mayor privacidad para tu perfil y número de teléfono. Haz clic para obtener más información.",
            ),
        ];
        for (i, (ic, t, sub)) in filas_info.iter().enumerate() {
            let g = ui.painter().layout(sub.to_string(), fuente(13.5), GRIS(), ancho - 100.0);
            let (r, resp) = fila(ui, 44.0 + g.size().y, false);
            ic(ui.painter(), pos2(r.left() + 26.0, r.top() + 24.0), 20.0, GRIS_ICONO());
            ui.painter().text(pos2(r.left() + 58.0, r.top() + 22.0), Align2::LEFT_CENTER, *t, fuente(16.0), TEXTO());
            ui.painter().galley(pos2(r.left() + 58.0, r.top() + 36.0), g, GRIS());
            if i == 1 && resp.clicked() {
                let _ = open::that_detached("https://faq.whatsapp.com/");
            }
        }
        separador(ui);

        // Acciones en rojo.
        let rojas: [(Icono, &str); 2] = [(iconos::salir, "Dejar de seguir el canal"), (icono_bandera, "Reportar canal")];
        for (i, (ic, t)) in rojas.iter().enumerate() {
            let (r, resp) = fila(ui, 56.0, false);
            ic(ui.painter(), pos2(r.left() + 26.0, r.center().y), 20.0, ROJO());
            ui.painter().text(pos2(r.left() + 58.0, r.center().y), Align2::LEFT_CENTER, *t, fuente(16.0), ROJO());
            if resp.clicked() {
                acc = Some(10 + i as u8);
            }
        }
        ui.add_space(24.0);
    });
    if expandir {
        guardar(&ctx, "can_info_leer", id.to_string());
    }
    if let Some(si) = silenciar {
        aplicar_acc_canal(app, &ctx, AccCanal::Silenciar(id.to_string(), si));
    }
    match acc {
        Some(0) | Some(10) => guardar(&ctx, "can_dejar", Some(id.to_string())),
        Some(1) | Some(2) => aviso(app, "El enlace del canal no está disponible en este cliente"),
        Some(3) => guardar(&ctx, "can_buscar", Some(String::new())),
        Some(_) => aviso(app, "Reportar canales no está disponible en este cliente"),
        None => {}
    }
    if cerrar {
        guardar(&ctx, "can_info", false);
    }
}

/// "3.6 K" como WhatsApp.
fn seguidores(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1000..=999_999 => format!("{:.1} K", n as f64 / 1000.0).replace(".0 K", " K"),
        _ => format!("{:.1} M", n as f64 / 1_000_000.0).replace(".0 M", " M"),
    }
}

/// Insignia de canal verificado.
fn insignia_verificado(p: &Painter, c: Pos2) {
    p.circle_filled(c, 7.5, Color32::from_rgb(0x56, 0x6b, 0xff));
    p.line_segment([c + vec2(-3.2, 0.2), c + vec2(-0.8, 2.6)], Stroke::new(1.6, Color32::WHITE));
    p.line_segment([c + vec2(-0.8, 2.6), c + vec2(3.4, -2.2)], Stroke::new(1.6, Color32::WHITE));
}

/// Diálogo "Crear canal" (§6.2): primero la explicación ("Crea un canal para llegar a
/// seguidores ilimitados", Cerrar / Continuar) y luego el formulario (nombre y descripción).
fn dialogo_crear_canal(app: &mut App, ctx: &egui::Context) {
    if !leer::<bool>(ctx, "crear_canal").unwrap_or(false) {
        return;
    }
    let paso: u8 = leer(ctx, "crear_canal_paso").unwrap_or(0);
    let mut nombre: String = leer(ctx, "crear_canal_nombre").unwrap_or_default();
    let mut desc: String = leer(ctx, "crear_canal_desc").unwrap_or_default();
    let mut cerrar = capas::esc(ctx, capas::DIALOGO);
    let mut continuar = false;
    let pantalla = ctx.content_rect();

    if paso == 0 {
        // Explicación con tres puntos.
        let ancho = 460.0_f32.min(pantalla.width() - 40.0);
        let puntos: [(Icono, &str, &str); 3] = [
            (
                icono_globo,
                "Cualquier persona puede encontrar tu canal",
                "Los canales son públicos, por lo que cualquier usuario puede encontrar tu canal y ver la actividad de los últimos 30 días.",
            ),
            (
                icono_ojo,
                "Las personas ven tu canal, no a ti",
                "Los seguidores no pueden ver tu número de teléfono, foto del perfil ni nombre, pero otros administradores sí pueden ver estos datos.",
            ),
            (icono_escudo, "Eres responsable de tu canal", "Tu canal debe seguir nuestros lineamientos y se revisa en función de ellos."),
        ];
        let medir = egui::Painter::new(ctx.clone(), egui::LayerId::debug(), pantalla);
        let g_titulo = medir.layout("Crea un canal para llegar a seguidores ilimitados".into(), fuente(20.0), TEXTO(), ancho - 64.0);
        let altos: Vec<f32> = puntos.iter().map(|(_, _, d)| medir.layout(d.to_string(), fuente(14.0), GRIS(), ancho - 110.0).size().y + 34.0).collect();
        let alto = 24.0 + 72.0 + 16.0 + g_titulo.size().y + 20.0 + altos.iter().sum::<f32>() + 84.0;
        let caja = Rect::from_center_size(pantalla.center(), vec2(ancho, alto));
        if fondo_modal(ctx, "crear-canal", caja, egui::Order::Foreground) {
            cerrar = true;
        }
        egui::Area::new(Id::new("crear-canal-info")).order(egui::Order::Tooltip).fixed_pos(caja.min).show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(caja.size(), Sense::click());
            let p = ui.painter().clone();
            p.rect_filled(rect, 16.0, FONDO_RIEL());
            let c = pos2(rect.center().x, rect.top() + 24.0 + 36.0);
            p.circle_filled(c, 36.0, CHIP_SEL());
            iconos::canales(&p, c, 36.0, VERDE());
            let mut y = rect.top() + 24.0 + 72.0 + 16.0;
            let hg = g_titulo.size().y;
            let wg = g_titulo.size().x;
            p.galley(pos2(rect.center().x - wg / 2.0, y), g_titulo, TEXTO());
            y += hg + 20.0;
            for (i, (ic, t, d)) in puntos.iter().enumerate() {
                ic(&p, pos2(rect.left() + 44.0, y + 12.0), 22.0, GRIS_ICONO());
                p.text(pos2(rect.left() + 78.0, y + 2.0), Align2::LEFT_TOP, *t, negrita(15.0), TEXTO());
                let mut job = LayoutJob::default();
                if i == 2 {
                    // "lineamientos" en verde (enlace).
                    let (antes, despues) = d.split_once("lineamientos").unwrap_or((*d, ""));
                    job.append(antes, 0.0, TextFormat { font_id: fuente(14.0), color: GRIS(), ..Default::default() });
                    job.append("lineamientos", 0.0, TextFormat { font_id: fuente(14.0), color: VERDE(), ..Default::default() });
                    job.append(despues, 0.0, TextFormat { font_id: fuente(14.0), color: GRIS(), ..Default::default() });
                } else {
                    job.append(d, 0.0, TextFormat { font_id: fuente(14.0), color: GRIS(), ..Default::default() });
                }
                job.wrap.max_width = ancho - 110.0;
                let g = p.layout_job(job);
                let rg = Rect::from_min_size(pos2(rect.left() + 78.0, y + 24.0), g.size());
                p.galley(rg.min, g, GRIS());
                if i == 2 && ui.interact(rg, ui.id().with("lineamientos"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    let _ = open::that_detached("https://www.whatsapp.com/legal/channels-guidelines");
                }
                y += altos[i];
            }
            let b_cont = Rect::from_min_size(pos2(rect.right() - 24.0 - 118.0, rect.bottom() - 24.0 - 40.0), vec2(118.0, 40.0));
            let b_cerrar = Rect::from_min_size(pos2(b_cont.left() - 12.0 - 96.0, b_cont.top()), vec2(96.0, 40.0));
            if pildora(ui, b_cerrar, "cc-cerrar", FONDO_RIEL(), "Cerrar", negrita(14.5), VERDE(), None).clicked() {
                cerrar = true;
            }
            if pildora(ui, b_cont, "cc-continuar", VERDE(), "Continuar", negrita(14.5), Color32::BLACK, None).clicked() {
                continuar = true;
            }
        });
    } else {
        // Formulario: nombre y descripción.
        egui::Area::new(Id::new("crear-canal-fondo")).order(egui::Order::Foreground).fixed_pos(pantalla.min).show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(pantalla.size(), Sense::click());
            ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(150));
            if resp.clicked() {
                cerrar = true;
            }
        });
        egui::Area::new(Id::new("crear-canal")).order(egui::Order::Tooltip).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            egui::Frame::new().fill(FONDO_RIEL()).corner_radius(16).inner_margin(egui::Margin::same(24)).show(ui, |ui| {
                ui.set_width(420.0);
                ui.label(egui::RichText::new("Nuevo canal").font(negrita(20.0)).color(TEXTO()));
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("Los canales son una herramienta de difusión unidireccional para compartir texto, fotos, videos y más.")
                        .color(GRIS())
                        .font(fuente(13.5)),
                );
                ui.add_space(14.0);
                ui.label(egui::RichText::new("Nombre del canal").color(GRIS()).font(fuente(13.0)));
                ui.add(egui::TextEdit::singleline(&mut nombre).desired_width(f32::INFINITY).font(fuente(15.0)).char_limit(100));
                ui.add_space(10.0);
                ui.label(egui::RichText::new("Descripción del canal (opcional)").color(GRIS()).font(fuente(13.0)));
                ui.add(egui::TextEdit::multiline(&mut desc).desired_width(f32::INFINITY).desired_rows(3).font(fuente(14.5)));
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    let listo = !nombre.trim().is_empty();
                    let crear = egui::Button::new(egui::RichText::new("Crear canal").color(Color32::BLACK).font(negrita(14.5))).fill(VERDE()).corner_radius(18);
                    if ui.add_enabled(listo, crear).clicked() {
                        app.enviar(Comando::CrearCanal { nombre: nombre.clone(), descripcion: desc.clone() });
                        aviso(app, "Creando canal…");
                        cerrar = true;
                    }
                    if super::adjuntar::boton_plano(ui, "Cancelar").clicked() {
                        cerrar = true;
                    }
                });
            });
        });
    }
    if continuar {
        guardar(ctx, "crear_canal_paso", 1u8);
    }
    if cerrar {
        guardar(ctx, "crear_canal", false);
        guardar(ctx, "crear_canal_paso", 0u8);
        guardar(ctx, "crear_canal_nombre", String::new());
        guardar(ctx, "crear_canal_desc", String::new());
    } else {
        guardar(ctx, "crear_canal_nombre", nombre);
        guardar(ctx, "crear_canal_desc", desc);
    }
}

// ---------------------------------------------------------------------------
// Comunidades (§7)
// ---------------------------------------------------------------------------

/// Abre el flujo "Nueva comunidad" de Chats (§2.4.4).
fn ir_nueva_comunidad(app: &mut App, ctx: &egui::Context) {
    app.seccion = Seccion::Chats;
    chats::abrir_vista(ctx, VistaChats::NuevaComunidad);
}

pub fn comunidades_lista(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let ctx = ui.ctx().clone();
    let cab = cabecera(ui, "Comunidades");
    let mut nueva = false;
    if boton_icono(ui, pos2(cab.right() - 40.0, cab.center().y), 20.0, "com-mas", |p, c, _| iconos::mas_circulo(p, c, 24.0, TEXTO()))
        .on_hover_text("Crear nueva comunidad")
        .clicked()
    {
        nueva = true;
    }
    let comunidades = app.estado.lock().unwrap().datos.comunidades.clone();
    if !comunidades.is_empty() {
        lista_de_comunidades(app, ui, &comunidades);
        if nueva {
            ir_nueva_comunidad(app, &ctx);
        }
        return;
    }
    egui::ScrollArea::vertical().id_salt("comunidades").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let ancho = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(ancho, 500.0), Sense::hover());
        let p = ui.painter().clone();
        let cx = r.center().x;
        ilustracion_comunidades(&p, pos2(cx, r.top() + 106.0));
        let mut y = texto_centrado(&p, cx, r.top() + 228.0, "Crea una comunidad para mantenerte en contacto", fuente(22.0), TEXTO(), ancho - 20.0);
        y = texto_centrado(
            &p,
            cx,
            y + 10.0,
            "Las comunidades reúnen a los miembros en grupos por temas y facilitan la recepción de avisos de los administradores. Cualquier comunidad a la que te añadan aparecerá aquí.",
            fuente(14.5),
            TEXTO(),
            (ancho - 70.0).min(300.0),
        );
        if enlace_verde(ui, pos2(cx, y + 18.0), Align2::CENTER_CENTER, "Ver ejemplos de comunidades", negrita(14.5), "com-ejemplos").clicked() {
            let _ = open::that_detached("https://www.whatsapp.com/communities/learning");
        }
        let b = Rect::from_center_size(pos2(cx, y + 78.0), vec2(178.0, 38.0));
        if pildora(ui, b, "com-iniciar", VERDE(), "Iniciar tu comunidad", negrita(14.5), Color32::BLACK, None).clicked() {
            nueva = true;
        }
    });
    if nueva {
        ir_nueva_comunidad(app, &ctx);
    }
}

/// Cada comunidad con sus grupos; el clic abre el chat del grupo.
fn lista_de_comunidades(app: &mut App, ui: &mut Ui, comunidades: &[crate::estado::Comunidad]) {
    let mut abrir = None;
    egui::ScrollArea::vertical().id_salt("comunidades").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        for c in comunidades {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
            let ca = pos2(r.left() + 42.0, r.center().y);
            ui.painter().rect_filled(Rect::from_center_size(ca, Vec2::splat(46.0)), 14.0, super::AVATAR_FONDO());
            iconos::comunidades(ui.painter(), ca, 26.0, GRIS_ICONO());
            pintar_linea(ui, pos2(r.left() + 78.0, r.top() + 14.0), &c.nombre, negrita(16.5), TEXTO(), r.width() - 90.0);
            let n = c.grupos.len();
            pintar_linea(ui, pos2(r.left() + 78.0, r.top() + 39.0), &if n == 1 { "1 grupo".to_string() } else { format!("{n} grupos") }, fuente(13.0), GRIS(), r.width() - 90.0);
            for g in &c.grupos {
                let (r, resp) = fila(ui, 60.0, false);
                let cg = pos2(r.left() + 54.0, r.center().y);
                if g.avisos {
                    ui.painter().circle_filled(cg, 18.0, CHIP_SEL());
                    iconos::campana(ui.painter(), cg, 18.0, VERDE());
                } else {
                    app.dibujar_avatar(ui, cg, 18.0, &g.jid);
                }
                pintar_linea(ui, pos2(r.left() + 86.0, r.top() + 11.0), if g.avisos { "Avisos" } else { &g.nombre }, fuente(15.5), TEXTO(), r.width() - 100.0);
                if g.miembros > 0 {
                    pintar_linea(ui, pos2(r.left() + 86.0, r.top() + 33.0), &format!("{} miembros", g.miembros), fuente(12.5), GRIS(), r.width() - 100.0);
                }
                if resp.clicked() {
                    abrir = Some((g.jid.clone(), g.nombre.clone()));
                }
            }
            ui.add_space(10.0);
            ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, DIVISOR()));
        }
    });
    if let Some((jid, nombre)) = abrir {
        let soy_miembro = app.estado.lock().unwrap().datos.chats.contains_key(&jid);
        if soy_miembro {
            app.seccion = Seccion::Chats;
            app.abrir_chat(&jid);
        } else {
            aviso(app, &format!("Todavía no formas parte de \"{nombre}\""));
        }
    }
}

pub fn comunidades_derecha(_app: &mut App, ui: &mut Ui) {
    let r = ui.max_rect();
    let p = ui.painter().clone();
    let cx = r.center().x;
    let y0 = r.center().y - 100.0;
    iconos::comunidades(&p, pos2(cx, y0), 72.0, super::GRIS_VACIO());
    p.text(pos2(cx, y0 + 84.0), Align2::CENTER_CENTER, "Crea comunidades", fuente(30.0), TEXTO());
    texto_centrado(
        &p,
        cx,
        y0 + 118.0,
        "Crea grupos para reunir a los miembros en función de temas y envíales fácilmente avisos del administrador.",
        fuente(16.0),
        GRIS(),
        (r.width() - 80.0).min(520.0),
    );
    pie_cifrado(&p, cx, r.bottom() - 50.0, "Tus mensajes personales en las comunidades están cifrados de extremo a extremo");
}

// ---------------------------------------------------------------------------
// Contenido multimedia (§9, modal)
// ---------------------------------------------------------------------------

struct ItemMedia {
    clave: String,
    id: String,
    media: Media,
    ts: i64,
    remitente: String,
    texto: String,
}

struct ItemEnlace {
    clave: String,
    url: String,
    texto: String,
    ts: i64,
    remitente: String,
    jid_remitente: String,
}

/// Lo necesario para actuar sobre un mensaje (eliminar, reenviar, destacar…).
#[derive(Clone)]
struct Objetivo {
    chat: String,
    id: String,
    autor_jid: String,
    de_mi: bool,
    media: Option<Media>,
    texto: String,
}

/// Acciones del menú ⌄ de un elemento del modal.
#[derive(Clone, Debug)]
enum AccMedia {
    Seleccionar(String),
    IrAlMensaje(String),
    Responder(String),
    Descargar(String),
    Copiar(String),
    CopiarImagen(String),
    Reenviar(String),
    Eliminar(String),
}

fn clave_mensaje(chat: &str, id: &str) -> String {
    format!("{chat}|{id}")
}

/// Extrae los enlaces http(s) de un texto.
fn enlaces_de(texto: &str) -> Vec<String> {
    texto
        .split_whitespace()
        .filter_map(|t| t.find("http").map(|i| &t[i..]))
        .filter(|t| t.starts_with("http://") || t.starts_with("https://"))
        .map(|t| t.trim_end_matches(|c: char| matches!(c, '.' | ',' | ')' | ']' | '>' | '"' | '\'' | '*' | '!' | '?' | ';' | ':')).to_string())
        .filter(|t| t.len() > 8)
        .collect()
}

/// "www.ejemplo.com" a partir de una URL.
fn dominio(url: &str) -> &str {
    url.split("://").nth(1).unwrap_or(url).split(['/', '?', '#']).next().unwrap_or(url)
}

/// Opción con radio dentro de un menú ("Ordenar por").
fn opcion_radio_menu(ui: &mut Ui, texto: &str, sel: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().clamp(220.0, 280.0), 36.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, HOVER());
    }
    radio(ui.painter(), pos2(rect.left() + 20.0, rect.center().y), sel);
    ui.painter().text(pos2(rect.left() + 42.0, rect.center().y), Align2::LEFT_CENTER, texto, fuente(14.5), TEXTO());
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Menú ⌄ de un elemento: Seleccionar · Ir al mensaje · Responder en privado · Descargar ·
/// Copiar · Reenviar · Eliminar.
fn menu_elemento(ui: &mut Ui, clave: &str, copiar: &str, descargable: bool, acc: &mut Option<AccMedia>) {
    let k = clave.to_string();
    let mut a = None;
    if item(ui, iconos::seleccionar, "Seleccionar", TEXTO()).clicked() {
        a = Some(AccMedia::Seleccionar(k.clone()));
    }
    if item(ui, iconos::chats, "Ir al mensaje", TEXTO()).clicked() {
        a = Some(AccMedia::IrAlMensaje(k.clone()));
    }
    if item(ui, icono_reenviar, "Responder en privado", TEXTO()).clicked() {
        a = Some(AccMedia::Responder(k.clone()));
    }
    if descargable && item(ui, iconos::descarga, "Descargar", TEXTO()).clicked() {
        a = Some(AccMedia::Descargar(k.clone()));
    }
    if item(ui, icono_copiar, "Copiar", TEXTO()).clicked() {
        a = Some(if copiar.is_empty() { AccMedia::CopiarImagen(clave.to_string()) } else { AccMedia::Copiar(copiar.to_string()) });
    }
    if item(ui, icono_reenviar, "Reenviar", TEXTO()).clicked() {
        a = Some(AccMedia::Reenviar(k.clone()));
    }
    if item(ui, iconos::papelera, "Eliminar", TEXTO()).clicked() {
        a = Some(AccMedia::Eliminar(k));
    }
    if a.is_some() {
        *acc = a;
        ui.close();
    }
}

pub fn multimedia_modal(app: &mut App, ctx: &egui::Context) {
    if !app.multimedia_abierto {
        return;
    }
    // Con el visor de imágenes abierto el modal se oculta (vuelve al cerrarlo).
    if app.visor.is_some() {
        return;
    }
    let mut seleccion: Option<HashSet<String>> = leer(ctx, "mm_sel").unwrap_or(None);
    if capas::esc(ctx, capas::VISTA) {
        if seleccion.is_some() {
            guardar(ctx, "mm_sel", None::<HashSet<String>>);
        } else {
            app.multimedia_abierto = false;
        }
        return;
    }
    let buscando: bool = leer(ctx, "mm_buscando").unwrap_or(false);
    let mut busqueda: String = leer(ctx, "mm_busqueda").unwrap_or_default();
    // Orden: 0 más recientes, 1 más antiguos, 2 más largos. Remitente: 0 todos, 1 tú, 2 otras personas.
    let orden: u8 = leer(ctx, "mm_orden").unwrap_or(0);
    let remitente: u8 = leer(ctx, "mm_remitente").unwrap_or(0);
    let filtro = super::sin_tildes(&busqueda);

    // Copia de los datos de todos los chats.
    let (mut fotos, mut docs, mut enlaces, objetivos) = {
        let e = app.estado.lock().unwrap();
        let mut fotos = Vec::new();
        let mut docs = Vec::new();
        let mut enlaces = Vec::new();
        let mut objetivos: HashMap<String, Objetivo> = HashMap::new();
        for c in e.datos.chats.values().filter(|c| c.id != "status@broadcast") {
            let nombre = e.nombre_de(&c.id);
            let es_grupo = c.id.ends_with("@g.us");
            let coincide_chat = filtro.is_empty() || super::sin_tildes(&nombre).contains(&filtro);
            for m in c.mensajes.iter().filter(|m| !m.eliminado) {
                if (remitente == 1 && !m.de_mi) || (remitente == 2 && m.de_mi) {
                    continue;
                }
                let tiene_media = m.media.as_ref().is_some_and(|x| matches!(x.tipo, TipoMedia::Imagen | TipoMedia::Video | TipoMedia::Documento));
                let tiene_enlace = m.texto.contains("http");
                if !tiene_media && !tiene_enlace {
                    continue;
                }
                let (quien, jid_quien) = if m.de_mi {
                    ("Tú".to_string(), e.datos.yo.clone())
                } else if es_grupo {
                    let n = if m.autor.is_empty() { e.nombre_de(&m.autor_jid) } else { m.autor.clone() };
                    (n, m.autor_jid.clone())
                } else {
                    (nombre.clone(), c.id.clone())
                };
                let clave = clave_mensaje(&c.id, &m.id);
                let coincide = coincide_chat || super::sin_tildes(&m.texto).contains(&filtro) || super::sin_tildes(&quien).contains(&filtro);
                let mut usado = false;
                if let Some(med) = &m.media {
                    match med.tipo {
                        TipoMedia::Imagen | TipoMedia::Video if coincide => {
                            fotos.push(ItemMedia { clave: clave.clone(), id: m.id.clone(), media: med.clone(), ts: m.ts, remitente: quien.clone(), texto: m.texto.clone() });
                            usado = true;
                        }
                        TipoMedia::Documento if coincide || super::sin_tildes(&med.nombre).contains(&filtro) => {
                            docs.push(ItemMedia { clave: clave.clone(), id: m.id.clone(), media: med.clone(), ts: m.ts, remitente: quien.clone(), texto: m.texto.clone() });
                            usado = true;
                        }
                        _ => {}
                    }
                }
                if tiene_enlace {
                    for url in enlaces_de(&m.texto) {
                        if coincide || super::sin_tildes(&url).contains(&filtro) {
                            let resto = m.texto.replace(&url, "");
                            enlaces.push(ItemEnlace {
                                clave: clave.clone(),
                                url,
                                texto: resto.trim().to_string(),
                                ts: m.ts,
                                remitente: quien.clone(),
                                jid_remitente: jid_quien.clone(),
                            });
                            usado = true;
                        }
                    }
                }
                if usado {
                    let autor_jid = if m.de_mi {
                        String::new()
                    } else if m.autor_jid.is_empty() {
                        c.id.clone()
                    } else {
                        m.autor_jid.clone()
                    };
                    objetivos.insert(
                        clave,
                        Objetivo { chat: c.id.clone(), id: m.id.clone(), autor_jid, de_mi: m.de_mi, media: m.media.clone(), texto: m.texto.clone() },
                    );
                }
            }
        }
        (fotos, docs, enlaces, objetivos)
    };
    match orden {
        1 => {
            fotos.sort_by_key(|x| x.ts);
            docs.sort_by_key(|x| x.ts);
            enlaces.sort_by_key(|x| x.ts);
        }
        2 => {
            fotos.sort_by_key(|x| std::cmp::Reverse((x.media.segundos as u64, x.media.file_length)));
            docs.sort_by_key(|x| std::cmp::Reverse(x.media.file_length));
            enlaces.sort_by_key(|x| std::cmp::Reverse(x.ts));
        }
        _ => {
            fotos.sort_by_key(|x| std::cmp::Reverse(x.ts));
            docs.sort_by_key(|x| std::cmp::Reverse(x.ts));
            enlaces.sort_by_key(|x| std::cmp::Reverse(x.ts));
        }
    }
    fotos.truncate(800);

    let pantalla = ctx.content_rect();
    let mut cerrar = false;
    let mut acc: Option<AccMedia> = None;
    let mut alternar: Option<String> = None;
    let mut nuevo_orden: Option<u8> = None;
    let mut nuevo_remitente: Option<u8> = None;
    let mut barra: Option<u8> = None;
    let pestana = app.multimedia_pestana.min(2);
    egui::Area::new(Id::new("multimedia_modal")).order(egui::Order::Foreground).fixed_pos(pantalla.min).show(ctx, |ui| {
        let (rect, fondo) = ui.allocate_exact_size(pantalla.size(), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, Color32::from_black_alpha(140));
        let w = (rect.width() - 120.0).clamp(360.0, 1100.0);
        let h = (rect.height() - 110.0).clamp(300.0, 780.0);
        let win = Rect::from_center_size(rect.center(), vec2(w, h));
        // Bloquea los clics dentro de la ventana; fuera de ella, cierra.
        let _bloqueo = ui.interact(win, ui.id().with("mm-ventana"), Sense::click());
        if fondo.clicked() {
            cerrar = true;
        }
        p.rect_filled(win, 16.0, FONDO_RIEL());

        // Cabecera: títulos, pestañas e iconos.
        let cab = Rect::from_min_size(win.min, vec2(w, 64.0));
        let subtitulos = ["Contenido multimedia de todos los chats", "Documentos de todos los chats", "Enlaces de todos los chats"];
        p.text(pos2(cab.left() + 20.0, cab.top() + 22.0), Align2::LEFT_CENTER, "Contenido multimedia", fuente(16.0), TEXTO());
        p.text(pos2(cab.left() + 20.0, cab.top() + 44.0), Align2::LEFT_CENTER, subtitulos[pestana], fuente(14.0), GRIS());
        let mut xt = cab.left() + (w * 0.34).max(300.0);
        for (i, t) in ["Archivos multimedia", "Documentos", "Enlaces"].iter().enumerate() {
            let tw = ancho_texto(&p, t, fuente(15.5)) + 32.0;
            let rt = Rect::from_min_size(pos2(xt, cab.top()), vec2(tw, 64.0));
            let resp = ui.interact(rt, ui.id().with(("mm-pest", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let activa = pestana == i;
            p.text(rt.center(), Align2::CENTER_CENTER, *t, fuente(15.5), if activa || resp.hovered() { TEXTO() } else { GRIS() });
            if activa {
                p.rect_filled(Rect::from_min_max(pos2(rt.left(), rt.bottom() - 3.0), rt.max), 1.5, VERDE());
            }
            if resp.clicked() {
                app.multimedia_pestana = i;
            }
            xt += tw;
        }
        let yi = cab.center().y;
        if seleccion.is_some() {
            let b = Rect::from_min_size(pos2(cab.right() - 20.0 - 104.0, yi - 18.0), vec2(104.0, 36.0));
            if pildora(ui, b, "mm-cancelar", FONDO_RIEL(), "Cancelar", negrita(14.5), VERDE(), Some(super::BORDE())).clicked() {
                barra = Some(9);
            }
        } else {
            if boton_icono(ui, pos2(cab.right() - 32.0, yi), 18.0, "mm-cerrar", |p, c, _| iconos::cerrar(p, c, 22.0, TEXTO())).on_hover_text("Cerrar").clicked() {
                cerrar = true;
            }
            if boton_icono(ui, pos2(cab.right() - 80.0, yi), 18.0, "mm-sel", |p, c, _| iconos::seleccionar(p, c, 22.0, TEXTO())).on_hover_text("Seleccionar").clicked() {
                barra = Some(8);
            }
            let r_orden = boton_icono(ui, pos2(cab.right() - 128.0, yi), 18.0, "mm-orden", |p, c, _| iconos::filtro(p, c, 22.0, TEXTO())).on_hover_text("Ordenar por");
            egui::Popup::menu(&r_orden).show(|ui| {
                ui.set_min_width(230.0);
                ui.label(egui::RichText::new("Enviado por").font(fuente(13.0)).color(GRIS()));
                for (i, t) in ["Todos", "Tú", "Otras personas"].iter().enumerate() {
                    if opcion_radio_menu(ui, t, remitente == i as u8).clicked() {
                        nuevo_remitente = Some(i as u8);
                    }
                }
                ui.separator();
                ui.label(egui::RichText::new("Ordenar por").font(fuente(13.0)).color(GRIS()));
                for (i, t) in ["Más recientes", "Más antiguos", "Más largos"].iter().enumerate() {
                    if opcion_radio_menu(ui, t, orden == i as u8).clicked() {
                        nuevo_orden = Some(i as u8);
                    }
                }
            });
            if boton_icono(ui, pos2(cab.right() - 176.0, yi), 18.0, "mm-buscar", |p, c, _| iconos::buscar(p, c, 22.0, TEXTO())).on_hover_text("Buscar").clicked() {
                guardar(ui.ctx(), "mm_buscando", !buscando);
                if buscando {
                    guardar(ui.ctx(), "mm_busqueda", String::new());
                }
            }
        }

        // Buscador opcional bajo la cabecera.
        let mut top = cab.bottom();
        if buscando {
            let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(win.left(), top + 4.0), vec2(w.min(520.0), 52.0))));
            buscador(&mut hija, &mut busqueda, "Buscar", "multimedia");
            guardar(ui.ctx(), "mm_busqueda", busqueda.clone());
            top += 56.0;
        }

        // Barra inferior del modo selección: 🗑 · "N seleccionados" · ☆ · ⬇ · ↪.
        let mut fondo_cuerpo = win.bottom() - 8.0;
        if let Some(sel) = &seleccion {
            let bb = Rect::from_min_max(pos2(win.left(), win.bottom() - 60.0), win.max);
            p.hline(bb.x_range(), bb.top(), Stroke::new(1.0, DIVISOR()));
            let n = sel.len();
            let activo = n > 0;
            let color = if activo { TEXTO() } else { super::GRIS_VACIO() };
            if boton_icono(ui, pos2(bb.left() + 36.0, bb.center().y), 18.0, "mm-b-borrar", |p, c, _| iconos::papelera(p, c, 22.0, color)).on_hover_text("Eliminar").clicked()
                && activo
            {
                barra = Some(0);
            }
            let t = if n == 1 { "1 seleccionado".to_string() } else { format!("{n} seleccionados") };
            p.text(pos2(bb.left() + 66.0, bb.center().y), Align2::LEFT_CENTER, t, fuente(15.0), TEXTO());
            let botones: [(&str, Icono); 3] = [("Destacar", chats::estrella), ("Descargar", iconos::descarga), ("Reenviar", icono_reenviar)];
            for (i, (t, ic)) in botones.iter().enumerate() {
                let c = pos2(bb.right() - 36.0 - (2 - i) as f32 * 48.0, bb.center().y);
                if boton_icono(ui, c, 18.0, ("mm-b", i), |p, c, _| ic(p, c, 22.0, color)).on_hover_text(*t).clicked() && activo {
                    barra = Some(1 + i as u8);
                }
            }
            fondo_cuerpo = bb.top();
        }

        // Cuerpo con desplazamiento.
        let cuerpo = Rect::from_min_max(pos2(win.left(), top), pos2(win.right(), fondo_cuerpo));
        let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(cuerpo));
        hija.set_clip_rect(cuerpo);
        egui::ScrollArea::vertical()
            .id_salt(("mm-cuerpo", pestana))
            .auto_shrink([false, false])
            .show(&mut hija, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let sel = seleccion.as_ref();
                match pestana {
                    0 => rejilla_multimedia(app, ui, &fotos, sel, &mut acc, &mut alternar),
                    1 => lista_documentos(app, ui, &docs, sel, &mut acc, &mut alternar),
                    _ => lista_enlaces(app, ui, &enlaces, sel, &mut acc, &mut alternar),
                }
            });
    });

    // Aplicar lo pedido.
    if let Some(o) = nuevo_orden {
        guardar(ctx, "mm_orden", o);
    }
    if let Some(r) = nuevo_remitente {
        guardar(ctx, "mm_remitente", r);
    }
    if let Some(k) = alternar {
        if let Some(s) = seleccion.as_mut() {
            if !s.remove(&k) {
                s.insert(k);
            }
        }
        guardar(ctx, "mm_sel", seleccion.clone());
    }
    let elegidos: Vec<Objetivo> = seleccion.as_ref().map(|s| s.iter().filter_map(|k| objetivos.get(k).cloned()).collect()).unwrap_or_default();
    match barra {
        Some(0) => {
            guardar(ctx, "mm_eliminar", seleccion.clone().unwrap_or_default().into_iter().collect::<Vec<String>>());
            guardar(ctx, "mm_confirmar_eliminar", true);
        }
        Some(1) => {
            for o in &elegidos {
                app.enviar(Comando::Destacar { chat: o.chat.clone(), id: o.id.clone(), autor_jid: o.autor_jid.clone(), de_mi: o.de_mi, destacar: true });
            }
            aviso(app, if elegidos.len() == 1 { "Mensaje destacado" } else { "Mensajes destacados" });
            guardar(ctx, "mm_sel", None::<HashSet<String>>);
        }
        Some(2) => {
            let mut n = 0;
            for o in elegidos.iter().filter(|o| o.media.is_some()).take(10) {
                if let Some(m) = &o.media {
                    app.enviar(Comando::Abrir { id: o.id.clone(), media: m.clone() });
                    n += 1;
                }
            }
            aviso(app, if n == 0 { "No hay archivos para descargar" } else { "Descargando…" });
        }
        Some(3) => {
            abrir_reenvio(ctx, elegidos.iter().map(|o| (o.chat.clone(), o.id.clone())).collect());
        }
        Some(8) => guardar(ctx, "mm_sel", Some(HashSet::<String>::new())),
        Some(9) => guardar(ctx, "mm_sel", None::<HashSet<String>>),
        _ => {}
    }
    if let Some(a) = acc {
        match a {
            AccMedia::Seleccionar(k) => guardar(ctx, "mm_sel", Some(HashSet::from([k]))),
            AccMedia::IrAlMensaje(k) => {
                if let Some(o) = objetivos.get(&k) {
                    app.multimedia_abierto = false;
                    app.seccion = Seccion::Chats;
                    app.abrir_chat(&o.chat);
                }
            }
            AccMedia::Responder(k) => {
                if let Some(o) = objetivos.get(&k).cloned() {
                    if o.de_mi {
                        aviso(app, "No puedes responder en privado a tus propios mensajes");
                    } else {
                        let destino = if o.chat.ends_with("@g.us") && !o.autor_jid.is_empty() { o.autor_jid.clone() } else { o.chat.clone() };
                        app.multimedia_abierto = false;
                        app.seccion = Seccion::Chats;
                        app.abrir_chat(&destino);
                        app.respondiendo = Some(Cita {
                            id: o.id.clone(),
                            autor_jid: o.autor_jid.clone(),
                            de_mi: false,
                            texto: o.texto.clone(),
                            media: o.media.as_ref().map(|m| m.tipo),
                        });
                    }
                }
            }
            AccMedia::Descargar(k) => {
                if let Some(Objetivo { id, media: Some(m), .. }) = objetivos.get(&k).cloned() {
                    app.enviar(Comando::Abrir { id, media: m });
                    aviso(app, "Descargando…");
                }
            }
            AccMedia::Copiar(t) => {
                ctx.copy_text(t);
                aviso(app, "Copiado");
            }
            AccMedia::CopiarImagen(k) => {
                if let Some(Objetivo { id, media: Some(m), .. }) = objetivos.get(&k) {
                    super::conversacion::copiar_imagen(app, ctx, id, m);
                }
            }
            AccMedia::Reenviar(k) => {
                if let Some(o) = objetivos.get(&k) {
                    abrir_reenvio(ctx, vec![(o.chat.clone(), o.id.clone())]);
                }
            }
            AccMedia::Eliminar(k) => {
                guardar(ctx, "mm_eliminar", vec![k]);
                guardar(ctx, "mm_confirmar_eliminar", true);
            }
        }
    }

    // Confirmación de "Eliminar".
    if leer::<bool>(ctx, "mm_confirmar_eliminar").unwrap_or(false) {
        let claves: Vec<String> = leer(ctx, "mm_eliminar").unwrap_or_default();
        let n = claves.len();
        let titulo = if n == 1 { "¿Eliminar mensaje?".to_string() } else { format!("¿Eliminar {n} mensajes?") };
        match dialogo_confirmar(ctx, "mm-eliminar", &titulo, "Se eliminarán solo para ti.", "Eliminar para mí", true) {
            Some(true) => {
                for k in &claves {
                    if let Some(o) = objetivos.get(k) {
                        app.enviar(Comando::EliminarMensaje {
                            chat: o.chat.clone(),
                            id: o.id.clone(),
                            autor_jid: o.autor_jid.clone(),
                            de_mi: o.de_mi,
                            para_todos: false,
                        });
                    }
                }
                guardar(ctx, "mm_confirmar_eliminar", false);
                guardar(ctx, "mm_sel", None::<HashSet<String>>);
            }
            Some(false) => guardar(ctx, "mm_confirmar_eliminar", false),
            None => {}
        }
    }
    if cerrar {
        app.multimedia_abierto = false;
        guardar(ctx, "mm_sel", None::<HashSet<String>>);
    }
}

fn vacio_modal(ui: &mut Ui, texto: &str) {
    ui.add_space(60.0);
    ui.vertical_centered(|ui| ui.label(egui::RichText::new(texto).color(GRIS()).font(fuente(15.0))));
}

/// Rejilla de miniaturas cuadradas (fotos y videos).
fn rejilla_multimedia(
    app: &mut App,
    ui: &mut Ui,
    fotos: &[ItemMedia],
    sel: Option<&HashSet<String>>,
    acc: &mut Option<AccMedia>,
    alternar: &mut Option<String>,
) {
    if fotos.is_empty() {
        vacio_modal(ui, "No hay archivos multimedia");
        return;
    }
    let w = ui.available_width();
    let cols = ((w / 216.0).floor() as usize).max(2);
    let hueco = 2.0;
    let lado = (w - hueco * (cols - 1) as f32) / cols as f32;
    for fila_items in fotos.chunks(cols) {
        let (rf, _) = ui.allocate_exact_size(vec2(w, lado + hueco), Sense::hover());
        if !ui.is_rect_visible(rf) {
            continue;
        }
        for (k, it) in fila_items.iter().enumerate() {
            let r = Rect::from_min_size(pos2(rf.left() + k as f32 * (lado + hueco), rf.top()), Vec2::splat(lado));
            let tex = if it.media.tipo == TipoMedia::Video {
                app.tex_miniatura(ui.ctx(), &it.id)
            } else {
                app.tex_remota(&format!("img:{}", it.id), &it.id, &it.media, 900, true).or_else(|| app.tex_miniatura(ui.ctx(), &it.id))
            };
            let p = ui.painter().clone();
            match tex {
                Some(t) => imagen_cubrir(ui, &t, r, 0),
                None => {
                    p.rect_filled(r, 0.0, CAMPO());
                    iconos::foto(&p, r.center(), 36.0, GRIS_ICONO());
                }
            }
            let resp = ui.interact(r, ui.id().with(("mm-foto", &it.clave)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let encima = resp.hovered();
            if encima {
                p.rect_filled(r, 0.0, Color32::from_white_alpha(18));
            }
            if it.media.tipo == TipoMedia::Video {
                let c = pos2(r.right() - 22.0, r.top() + 22.0);
                p.circle_filled(c, 14.0, Color32::from_black_alpha(150));
                p.circle_stroke(c, 14.0, Stroke::new(1.5, Color32::WHITE));
                iconos::play(&p, c, 14.0, Color32::WHITE);
            }
            degradado_abajo(&p, r, 64.0);
            // Pie: remitente (y el pie de foto al pasar el ratón).
            if encima && !it.texto.is_empty() {
                let g = una_linea(ui, &it.texto, fuente(13.0), Color32::WHITE, lado - 40.0);
                p.galley(pos2(r.left() + 8.0, r.bottom() - 44.0), g, Color32::WHITE);
            }
            let g = una_linea(ui, &it.remitente, fuente(14.5), Color32::WHITE, lado - 40.0);
            p.galley(pos2(r.left() + 8.0, r.bottom() - 24.0), g, Color32::WHITE);
            if let Some(s) = sel {
                let c = pos2(r.left() + 20.0, r.top() + 20.0);
                p.circle_filled(c, 14.0, Color32::from_black_alpha(120));
                casilla(&p, c, s.contains(&it.clave));
            } else {
                let fl = flecha_fila(ui, pos2(r.right() - 18.0, r.bottom() - 16.0), ("mm-foto-m", &it.clave), encima);
                egui::Popup::menu(&fl).show(|ui| menu_elemento(ui, &it.clave, &it.texto, true, acc));
                resp.context_menu(|ui| menu_elemento(ui, &it.clave, &it.texto, true, acc));
            }
            if resp.on_hover_text(fecha_larga(it.ts)).clicked() {
                if sel.is_some() {
                    *alternar = Some(it.clave.clone());
                } else {
                    app.visor = Some((it.id.clone(), it.media.clone()));
                }
            }
        }
    }
}

/// Encabezado de tabla (columnas en fracciones del ancho).
fn encabezado_tabla(ui: &mut Ui, columnas: &[(&str, f32)], dx: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let ancho = r.width() - 40.0 - dx;
    for (t, x) in columnas {
        ui.painter().text(pos2(r.left() + 20.0 + dx + ancho * x, r.center().y), Align2::LEFT_CENTER, *t, negrita(13.5), GRIS());
    }
    ui.painter().hline((r.left() + 20.0)..=(r.right() - 20.0), r.bottom() - 0.5, Stroke::new(1.0, DIVISOR()));
}

/// Tabla "Documento" · "Comentario" · "Enviado por".
fn lista_documentos(
    app: &mut App,
    ui: &mut Ui,
    docs: &[ItemMedia],
    sel: Option<&HashSet<String>>,
    acc: &mut Option<AccMedia>,
    alternar: &mut Option<String>,
) {
    if docs.is_empty() {
        vacio_modal(ui, "No hay documentos");
        return;
    }
    let dx = if sel.is_some() { 36.0 } else { 0.0 };
    encabezado_tabla(ui, &[("Documento", 0.0), ("Comentario", 0.46), ("Enviado por", 0.72)], dx);
    for it in docs {
        let (r, resp) = fila(ui, 64.0, false);
        if !ui.is_rect_visible(r) {
            continue;
        }
        let p = ui.painter().clone();
        if let Some(s) = sel {
            casilla(&p, pos2(r.left() + 22.0, r.center().y), s.contains(&it.clave));
        }
        let x0 = r.left() + 10.0 + dx;
        let ancho = r.right() - 30.0 - x0;
        // Documento.
        let caja = Rect::from_center_size(pos2(x0 + 20.0, r.center().y), vec2(36.0, 42.0));
        p.rect_filled(caja, 6.0, CAMPO());
        iconos::documento(&p, caja.center(), 22.0, GRIS_ICONO());
        let nombre = if it.media.nombre.is_empty() { "Documento" } else { it.media.nombre.as_str() };
        let xc = x0 + 50.0;
        let wc = ancho * 0.46 - 56.0;
        pintar_linea(ui, pos2(xc, r.top() + 12.0), nombre, fuente(15.0), TEXTO(), wc);
        let ext = it.media.nombre.rsplit_once('.').map(|(_, e)| e.to_uppercase()).unwrap_or_default();
        let sub = if ext.is_empty() { tamano(it.media.file_length) } else { format!("{} · {ext}", tamano(it.media.file_length)) };
        pintar_linea(ui, pos2(xc, r.top() + 36.0), &sub, fuente(12.5), GRIS(), wc);
        // Comentario.
        let xm = x0 + ancho * 0.46;
        let (tc, col) = if it.texto.is_empty() { ("Sin comentario", GRIS()) } else { (it.texto.as_str(), TEXTO()) };
        pintar_linea(ui, pos2(xm, r.center().y - 9.0), tc, fuente(14.0), col, ancho * 0.26 - 10.0);
        // Enviado por.
        let xe = x0 + ancho * 0.72;
        pintar_linea(ui, pos2(xe, r.top() + 12.0), &it.remitente, fuente(14.0), TEXTO(), ancho * 0.28 - 30.0);
        pintar_linea(ui, pos2(xe, r.top() + 36.0), &fecha_larga(it.ts), fuente(12.5), GRIS(), ancho * 0.28 - 30.0);
        if sel.is_none() {
            let fl = flecha_fila(ui, pos2(r.right() - 18.0, r.center().y), ("mm-doc-m", &it.clave), resp.hovered());
            egui::Popup::menu(&fl).show(|ui| menu_elemento(ui, &it.clave, &it.texto, true, acc));
            resp.context_menu(|ui| menu_elemento(ui, &it.clave, &it.texto, true, acc));
        }
        if resp.on_hover_text("Abrir").clicked() {
            if sel.is_some() {
                *alternar = Some(it.clave.clone());
            } else {
                app.enviar(Comando::Abrir { id: it.id.clone(), media: it.media.clone() });
            }
        }
    }
}

/// Tabla "Enlace" · "Mensaje" · "Enviado por" (+ abrir ↗ y ⌄).
fn lista_enlaces(
    app: &mut App,
    ui: &mut Ui,
    enlaces: &[ItemEnlace],
    sel: Option<&HashSet<String>>,
    acc: &mut Option<AccMedia>,
    alternar: &mut Option<String>,
) {
    if enlaces.is_empty() {
        vacio_modal(ui, "No hay enlaces");
        return;
    }
    let dx = if sel.is_some() { 36.0 } else { 0.0 };
    encabezado_tabla(ui, &[("Enlace", 0.0), ("Mensaje", 0.42), ("Enviado por", 0.68)], dx);
    for (i, it) in enlaces.iter().enumerate() {
        let (r, resp) = fila(ui, 68.0, false);
        if !ui.is_rect_visible(r) {
            continue;
        }
        let p = ui.painter().clone();
        if let Some(s) = sel {
            casilla(&p, pos2(r.left() + 22.0, r.center().y), s.contains(&it.clave));
        }
        let x0 = r.left() + 10.0 + dx;
        let ancho = r.right() - 70.0 - x0;
        // Enlace: miniatura + título + dominio.
        let caja = Rect::from_center_size(pos2(x0 + 22.0, r.center().y), Vec2::splat(44.0));
        p.rect_filled(caja, 8.0, CAMPO());
        iconos::enlace(&p, caja.center(), 22.0, GRIS_ICONO());
        let xl = x0 + 56.0;
        let wl = ancho * 0.42 - 62.0;
        let titulo = it.url.split("://").nth(1).unwrap_or(&it.url);
        pintar_linea(ui, pos2(xl, r.top() + 13.0), titulo, fuente(14.5), AZUL_VISTO(), wl);
        pintar_linea(ui, pos2(xl, r.top() + 37.0), dominio(&it.url), fuente(12.5), GRIS(), wl);
        // Mensaje.
        let xm = x0 + ancho * 0.42;
        let (tm, col) = if it.texto.is_empty() { ("Sin comentario", GRIS()) } else { (it.texto.as_str(), TEXTO()) };
        pintar_linea(ui, pos2(xm, r.center().y - 9.0), tm, fuente(14.0), col, ancho * 0.26 - 10.0);
        // Enviado por: avatar + nombre + fecha.
        let xe = x0 + ancho * 0.68;
        app.dibujar_avatar(ui, pos2(xe + 14.0, r.center().y), 14.0, &it.jid_remitente);
        pintar_linea(ui, pos2(xe + 36.0, r.top() + 13.0), &it.remitente, fuente(14.0), TEXTO(), ancho * 0.32 - 40.0);
        pintar_linea(ui, pos2(xe + 36.0, r.top() + 37.0), &fecha_larga(it.ts), fuente(12.5), GRIS(), ancho * 0.32 - 40.0);
        // Abrir externo ↗ y menú ⌄.
        let c_abrir = pos2(r.right() - 48.0, r.center().y);
        let ra = boton_icono(ui, c_abrir, 15.0, ("mm-abrir", i), |p, c, col| {
            let s = 5.0;
            let st = Stroke::new(1.6, col);
            p.line_segment([c + vec2(-s, s), c + vec2(s, -s)], st);
            p.line_segment([c + vec2(s, -s), c + vec2(0.0, -s)], st);
            p.line_segment([c + vec2(s, -s), c + vec2(s, 0.0)], st);
        })
        .on_hover_text("Abrir enlace");
        if ra.clicked() {
            let _ = open::that_detached(&it.url);
        }
        if sel.is_none() {
            let fl = flecha_fila(ui, pos2(r.right() - 16.0, r.center().y), ("mm-enl-m", i), resp.hovered());
            egui::Popup::menu(&fl).show(|ui| menu_elemento(ui, &it.clave, &it.url, false, acc));
            resp.context_menu(|ui| menu_elemento(ui, &it.clave, &it.url, false, acc));
        }
        if resp.on_hover_text(it.url.as_str()).clicked() {
            if sel.is_some() {
                *alternar = Some(it.clave.clone());
            } else {
                let _ = open::that_detached(&it.url);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Selector "Reenviar mensaje a" (lo usan el modal multimedia y los canales)
// ---------------------------------------------------------------------------

/// Reenvío pendiente: mensajes (chat, id) y chats de destino elegidos.
#[derive(Clone, Debug, Default)]
struct Reenvio {
    items: Vec<(String, String)>,
    destinos: Vec<String>,
    busqueda: String,
}

fn abrir_reenvio(ctx: &egui::Context, items: Vec<(String, String)>) {
    if items.is_empty() {
        return;
    }
    guardar(ctx, "reenvio", Some(Reenvio { items, ..Default::default() }));
}

fn selector_reenvio(app: &mut App, ctx: &egui::Context) {
    let Some(mut rv) = leer::<Option<Reenvio>>(ctx, "reenvio").flatten() else { return };
    let lista_chats: Vec<(String, String)> = {
        let e = app.estado.lock().unwrap();
        e.chats_ordenados().iter().map(|c| (c.id.clone(), e.nombre_de(&c.id))).collect()
    };
    let filtro = chats::clave_orden(&rv.busqueda);
    let mut cerrar = capas::esc(ctx, capas::DIALOGO);
    let mut enviar = false;
    let pantalla = ctx.content_rect();
    let nombres: Vec<String> = rv.destinos.iter().map(|d| lista_chats.iter().find(|(j, _)| j == d).map(|(_, n)| n.clone()).unwrap_or_else(|| d.clone())).collect();
    egui::Area::new(Id::new("selector-reenvio")).order(egui::Order::Tooltip).fixed_pos(pantalla.min).show(ctx, |ui| {
        let (rect, fondo) = ui.allocate_exact_size(pantalla.size(), Sense::click());
        ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(150));
        let caja = Rect::from_center_size(rect.center(), vec2(440.0_f32.min(rect.width() - 40.0), (rect.height() - 80.0).clamp(320.0, 640.0)));
        let _bloqueo = ui.interact(caja, ui.id().with("reenvio-caja"), Sense::click());
        if fondo.clicked() {
            cerrar = true;
        }
        ui.painter().rect_filled(caja, 16.0, FONDO_RIEL());
        let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(caja));
        hija.set_clip_rect(caja);
        hija.spacing_mut().item_spacing = Vec2::ZERO;
        let (_, x) = cabecera_atras(&mut hija, "Reenviar mensaje a", "reenvio", true);
        if x {
            cerrar = true;
        }
        buscador(&mut hija, &mut rv.busqueda, "Buscar", "reenvio");
        let alto_barra = if rv.destinos.is_empty() { 0.0 } else { 64.0 };
        let lista = Rect::from_min_max(pos2(caja.left(), hija.cursor().top()), pos2(caja.right(), caja.bottom() - alto_barra - 8.0));
        let mut zona = hija.new_child(egui::UiBuilder::new().max_rect(lista));
        let mut alternar: Option<String> = None;
        egui::ScrollArea::vertical().id_salt("reenvio-lista").auto_shrink([false, false]).show(&mut zona, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            titulo_lista(ui, "Chats recientes", fuente(14.5), VERDE(), 40.0);
            for (jid, nombre) in lista_chats.iter().filter(|(j, n)| filtro.is_empty() || chats::clave_orden(n).contains(&filtro) || j.contains(&filtro)) {
                let (r, resp) = fila(ui, 60.0, false);
                if !ui.is_rect_visible(r) {
                    continue;
                }
                casilla(ui.painter(), pos2(r.left() + 22.0, r.center().y), rv.destinos.contains(jid));
                app.dibujar_avatar(ui, pos2(r.left() + 66.0, r.center().y), 20.0, jid);
                pintar_linea(ui, pos2(r.left() + 98.0, r.center().y - 10.0), nombre, fuente(16.0), TEXTO(), r.width() - 110.0);
                if resp.clicked() {
                    alternar = Some(jid.clone());
                }
            }
            ui.add_space(10.0);
        });
        if let Some(j) = alternar {
            if let Some(pos) = rv.destinos.iter().position(|d| *d == j) {
                rv.destinos.remove(pos);
            } else {
                rv.destinos.push(j);
            }
        }
        // Barra inferior con los destinos y el botón verde de enviar.
        if !rv.destinos.is_empty() {
            let bb = Rect::from_min_max(pos2(caja.left(), caja.bottom() - alto_barra), caja.max);
            let p = ui.painter().clone();
            p.rect_filled(bb, egui::CornerRadius { nw: 0, ne: 0, sw: 16, se: 16 }, HOVER());
            pintar_linea(ui, pos2(bb.left() + 20.0, bb.center().y - 10.0), &nombres.join(", "), fuente(14.5), TEXTO(), bb.width() - 100.0);
            if boton_redondo(ui, pos2(bb.right() - 40.0, bb.center().y), 24.0, "reenvio-enviar", VERDE(), iconos::enviar, 22.0, Color32::BLACK)
                .on_hover_text("Enviar")
                .clicked()
            {
                enviar = true;
            }
        }
    });
    if enviar && !rv.destinos.is_empty() {
        for (chat, id) in &rv.items {
            app.enviar(Comando::Reenviar { chat: chat.clone(), id: id.clone(), destinos: rv.destinos.clone() });
        }
        aviso(app, "Reenviando…");
        cerrar = true;
        guardar(ctx, "mm_sel", None::<HashSet<String>>);
    }
    if cerrar {
        guardar(ctx, "reenvio", None::<Reenvio>);
    } else {
        guardar(ctx, "reenvio", Some(rv));
    }
}
