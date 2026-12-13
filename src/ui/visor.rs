//! Visor a pantalla completa (como WhatsApp Web, tema oscuro).
//!
//! - Fotos y videos: barra superior con el autor ("Tú" si es mío) y la fecha; a la derecha
//!   alejar/acercar, ir al mensaje, responder, destacar, reaccionar, reenviar, descargar, ⋮ y ✕.
//!   Zoom con la rueda (o Ctrl+rueda) y los botones; con zoom se arrastra para mover la foto.
//!   Flechas ‹ › (y teclas ← →) para la foto anterior/siguiente del chat y tira de miniaturas abajo.
//! - Documentos (PDF, Word, PowerPoint, Excel, OpenDocument, texto): se descargan a la caché y se
//!   convierten a PNG en un hilo aparte (`soffice` → PDF → `pdftoppm`), en
//!   `~/.cache/whatsapp-rust-nativo/paginas/<id>/`; se muestran como páginas apiladas con un panel
//!   flotante de página actual / total y zoom.
//!
//! Lo abierto es `app.visor` (id del mensaje + media); `conversacion::visor_imagen` llama a [`visor`].

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Id, Key, Layout, Painter, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, TextureHandle, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::conversacion as conv;
use super::video;
use super::{App, CAMPO, DIVISOR, FONDO, FONDO_RIEL, GRIS, GRIS_ICONO, HOVER, TEXTO, VERDE, fuente, iconos, info_chat, negrita, una_linea};
use crate::conexion::Comando;
use crate::estado::{self, Fase, Media, Mensaje, TipoMedia};

const ALTO_BARRA: f32 = 64.0;
const ALTO_TIRA: f32 = 88.0;
const LADO_MINI: f32 = 56.0;
const PASO_MINI: f32 = 64.0;
/// Zoom de las fotos (1 = ajustada a la pantalla).
const ZOOM_FOTO: (f32, f32) = (1.0, 5.0);
/// Zoom de los documentos (1 = 70 % del ancho de la ventana).
const ZOOM_DOC: (f32, f32) = (0.4, 3.0);

// ---------------------------------------------------------------------------
// Entrada
// ---------------------------------------------------------------------------

/// Dibuja el visor si hay algo abierto en `app.visor`.
pub fn visor(app: &mut App, ctx: &egui::Context) {
    let Some((id, md)) = app.visor.clone() else { return };
    if md.tipo == TipoMedia::Documento {
        visor_documento(app, ctx, id, md);
    } else {
        visor_foto(app, ctx, id, md);
    }
}

/// Recorte (uv) centrado para que una textura de tamaño `s` cubra un rectángulo de tamaño `destino`.
pub(super) fn uv_cubrir(s: Vec2, destino: Vec2) -> Rect {
    let ar_t = s.x / s.y.max(1.0);
    let ar_d = destino.x / destino.y.max(1.0);
    if ar_t > ar_d {
        let f = ar_d / ar_t;
        Rect::from_min_max(pos2((1.0 - f) / 2.0, 0.0), pos2((1.0 + f) / 2.0, 1.0))
    } else {
        let f = ar_t / ar_d.max(0.0001);
        Rect::from_min_max(pos2(0.0, (1.0 - f) / 2.0), pos2(1.0, (1.0 + f) / 2.0))
    }
}

// ---------------------------------------------------------------------------
// Datos copiados del estado (sin mantener el candado mientras se dibuja)
// ---------------------------------------------------------------------------

struct Datos {
    chat: String,
    yo: String,
    mensaje: Option<Mensaje>,
    /// "Tú" o el nombre de quien lo envió.
    autor: String,
    /// jid para el avatar.
    autor_jid: String,
    /// Fotos y videos del chat (en orden).
    galeria: Vec<(String, Media)>,
    descargando: bool,
    /// Falló la descarga del video (clave `vid:<id>` en `imagenes_fallidas`).
    fallida_video: bool,
}

fn leer_datos(app: &App, id: &str) -> Datos {
    let e = app.estado.lock().unwrap();
    let yo = e.datos.yo.clone();
    let abierto = e.abierto.clone().unwrap_or_default();
    // Normalmente está en el chat abierto; si no (canales, "Contenido multimedia"), se busca en todos.
    let en_abierto = e.datos.chats.get(&abierto).is_some_and(|c| c.mensajes.iter().any(|m| m.id == id));
    let chat = if en_abierto {
        abierto
    } else {
        e.datos
            .chats
            .iter()
            .find(|(_, c)| c.mensajes.iter().any(|m| m.id == id))
            .map(|(k, _)| k.clone())
            .unwrap_or(abierto)
    };
    let c = e.datos.chats.get(&chat);
    let mensaje = c.and_then(|c| c.mensajes.iter().find(|m| m.id == id).cloned());
    let galeria: Vec<(String, Media)> = c
        .map(|c| {
            c.mensajes
                .iter()
                .filter(|m| !m.eliminado)
                .filter_map(|m| {
                    m.media
                        .as_ref()
                        .filter(|x| matches!(x.tipo, TipoMedia::Imagen | TipoMedia::Video))
                        .map(|x| (m.id.clone(), x.clone()))
                })
                .collect()
        })
        .unwrap_or_default();
    let (autor, autor_jid) = match &mensaje {
        Some(m) if m.de_mi => ("Tú".to_string(), yo.clone()),
        Some(m) => {
            let jid = if m.autor_jid.is_empty() { chat.clone() } else { m.autor_jid.clone() };
            let n = if !m.autor.is_empty() { m.autor.clone() } else { e.nombre_de(&jid) };
            (n, jid)
        }
        None => (e.nombre_de(&chat), chat.clone()),
    };
    let fallida_video = e.imagenes_fallidas.contains(&format!("vid:{id}"));
    Datos { chat, yo, mensaje, autor, autor_jid, galeria, descargando: e.descargando.contains(id), fallida_video }
}

/// "9/12/2026 a la(s) 10:29 p. m."
fn fecha_visor(ts: i64) -> String {
    use chrono::Timelike;
    if ts <= 0 {
        return String::new();
    }
    let Some(t) = super::fecha_local(ts) else { return String::new() };
    let h = t.hour();
    let h12 = if h % 12 == 0 { 12 } else { h % 12 };
    format!("{} a la(s) {}:{:02} {}", t.format("%-d/%-m/%Y"), h12, t.minute(), if h < 12 { "a. m." } else { "p. m." })
}

// ---------------------------------------------------------------------------
// Estado de la interfaz del visor (memoria de egui)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct EstadoVisor {
    id: String,
    zoom: f32,
    desplaz: Vec2,
    reacciones: bool,
    menu: bool,
    /// Documentos: página a la que hay que desplazarse.
    ir_pagina: Option<usize>,
    /// Videos: ya se pidió la descarga a la caché.
    video_pedido: bool,
}

fn id_estado() -> Id {
    Id::new("visor_estado")
}

fn estado_de(ctx: &egui::Context, id: &str) -> EstadoVisor {
    let st: EstadoVisor = ctx.data(|d| d.get_temp(id_estado())).unwrap_or_default();
    if st.id == id { st } else { EstadoVisor { id: id.to_string(), zoom: 1.0, ..Default::default() } }
}

fn guardar_estado(ctx: &egui::Context, st: EstadoVisor) {
    ctx.data_mut(|d| d.insert_temp(id_estado(), st));
}

fn cerrar_visor(app: &mut App, ctx: &egui::Context) {
    video::detener();
    if let Some((id, _)) = app.visor.take() {
        // Si la descarga o la conversión fallaron, al volver a abrirlo se reintenta.
        let id_conv = Id::new(("visor_doc_conv", &id));
        ctx.data_mut(|d| {
            d.remove::<bool>(Id::new(("visor_doc_pedido", &id)));
            let fallida = d
                .get_temp::<Compartida>(id_conv)
                .is_some_and(|c| {
                    let error = c.lock().map(|g| g.error.is_some()).unwrap_or(true);
                    error
                });
            if fallida {
                d.remove::<Compartida>(id_conv);
            }
        });
    }
    ctx.data_mut(|d| d.remove::<EstadoVisor>(id_estado()));
}

fn fondo_visor() -> Color32 {
    let f = FONDO();
    Color32::from_rgba_unmultiplied(f.r(), f.g(), f.b(), 255)
}

// ---------------------------------------------------------------------------
// Barra superior y acciones comunes
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Boton {
    Alejar,
    Acercar,
    IrMensaje,
    Responder,
    Destacar,
    Reaccionar,
    Reenviar,
    Descargar,
    Menu,
    Cerrar,
    Buscar,
    Fijar,
}

fn texto_boton(b: Boton, destacado: bool) -> &'static str {
    match b {
        Boton::Alejar => "Alejar",
        Boton::Acercar => "Acercar",
        Boton::IrMensaje => "Ir al mensaje",
        Boton::Responder => "Responder",
        Boton::Destacar if destacado => "No destacar",
        Boton::Destacar => "Destacar",
        Boton::Reaccionar => "Reaccionar",
        Boton::Reenviar => "Reenviar",
        Boton::Descargar => "Descargar",
        Boton::Menu => "Menú",
        Boton::Cerrar => "Cerrar",
        Boton::Buscar => "Buscar",
        Boton::Fijar => "Fijar",
    }
}

fn dibujar_boton(p: &Painter, b: Boton, c: Pos2, col: Color32, destacado: bool) {
    let t = 22.0;
    match b {
        Boton::Alejar => ico_lupa(p, c, t, col, false),
        Boton::Acercar => ico_lupa(p, c, t, col, true),
        Boton::IrMensaje => ico_ir_mensaje(p, c, t, col),
        Boton::Responder => info_chat::ico_responder(p, c, t, col),
        Boton::Destacar if destacado => info_chat::ico_estrella(p, c, t, col),
        Boton::Destacar => info_chat::ico_estrella_contorno(p, c, t, col),
        Boton::Reaccionar => iconos::emoji(p, c, t, col),
        Boton::Reenviar => info_chat::ico_reenviar(p, c, t, col),
        Boton::Descargar => iconos::descarga(p, c, t, col),
        Boton::Menu => iconos::menu(p, c, t, col),
        Boton::Cerrar => iconos::cerrar(p, c, t, col),
        Boton::Buscar => iconos::buscar(p, c, t, col),
        Boton::Fijar => iconos::fijar(p, c, t, col),
    }
}

/// Avatar + título + fecha a la izquierda y los botones a la derecha.
/// Devuelve el botón pulsado y el rectángulo de cada botón (para anclar menús).
fn barra_superior(
    app: &mut App,
    ui: &mut Ui,
    r: Rect,
    d: &Datos,
    titulo: &str,
    botones: &[Boton],
    activos: &[Boton],
) -> (Option<Boton>, Vec<(Boton, Rect)>) {
    let destacado = d.mensaje.as_ref().is_some_and(|m| m.destacado);
    let mut pulsado = None;
    let mut rects = Vec::new();
    let n = botones.len();
    for (k, b) in botones.iter().enumerate() {
        let c = pos2(r.right() - 32.0 - (n - 1 - k) as f32 * 46.0, r.center().y);
        let rb = Rect::from_center_size(c, Vec2::splat(40.0));
        let resp = ui
            .interact(rb, Id::new(("visor_boton", k, *b as u8)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.hovered() || activos.contains(b) {
            ui.painter().circle_filled(c, 20.0, HOVER());
        }
        let col = if *b == Boton::Destacar && destacado { TEXTO() } else { GRIS_ICONO() };
        dibujar_boton(ui.painter(), *b, c, col, destacado);
        if resp.on_hover_text(texto_boton(*b, destacado)).clicked() {
            pulsado = Some(*b);
        }
        rects.push((*b, rb));
    }

    // Izquierda: avatar, autor (y nombre del archivo) y fecha.
    let x_der = rects.first().map(|(_, rb)| rb.left() - 16.0).unwrap_or(r.right() - 16.0);
    app.dibujar_avatar(ui, pos2(r.left() + 36.0, r.center().y), 20.0, &d.autor_jid);
    let ancho = (x_der - r.left() - 68.0).max(40.0);
    let fecha = d.mensaje.as_ref().map(|m| fecha_visor(m.ts)).unwrap_or_default();
    let p = ui.painter().clone();
    let g = una_linea(ui, titulo, negrita(15.5), TEXTO(), ancho);
    if fecha.is_empty() {
        p.galley(pos2(r.left() + 68.0, r.center().y - g.size().y / 2.0), g, TEXTO());
    } else {
        let gf = una_linea(ui, &fecha, fuente(13.0), GRIS(), ancho);
        let alto = g.size().y + 2.0 + gf.size().y;
        let y0 = r.center().y - alto / 2.0;
        let alto_t = g.size().y;
        p.galley(pos2(r.left() + 68.0, y0), g, TEXTO());
        p.galley(pos2(r.left() + 68.0, y0 + alto_t + 2.0), gf, GRIS());
    }
    (pulsado, rects)
}

/// Si el mensaje es de otro chat (abierto desde "Contenido multimedia"), abre ese chat.
fn ir_al_chat(app: &mut App, d: &Datos) -> bool {
    if d.chat.is_empty() || d.chat.ends_with("@newsletter") {
        return false;
    }
    let abierto = app.estado.lock().unwrap().abierto.clone();
    if abierto.as_deref() != Some(d.chat.as_str()) {
        app.abrir_chat(&d.chat);
    }
    app.seccion = super::Seccion::Chats;
    app.multimedia_abierto = false;
    true
}

/// Acciones comunes de la barra. Devuelve `true` si hay que cerrar el visor.
fn aplicar_boton(app: &mut App, ctx: &egui::Context, d: &Datos, id: &str, md: &Media, b: Boton, st: &mut EstadoVisor) -> bool {
    match b {
        Boton::IrMensaje => {
            if ir_al_chat(app, d) {
                conv::ir_a_mensaje(ctx, id);
            }
            true
        }
        Boton::Responder => {
            if let Some(m) = &d.mensaje {
                if ir_al_chat(app, d) {
                    conv::responder_a(app, ctx, m);
                }
            }
            true
        }
        Boton::Destacar => {
            if let Some(m) = &d.mensaje {
                app.enviar(Comando::Destacar {
                    chat: d.chat.clone(),
                    id: m.id.clone(),
                    autor_jid: m.autor_jid.clone(),
                    de_mi: m.de_mi,
                    destacar: !m.destacado,
                });
            }
            false
        }
        Boton::Reaccionar => {
            st.reacciones = !st.reacciones;
            st.menu = false;
            false
        }
        Boton::Reenviar => {
            if ir_al_chat(app, d) {
                conv::abrir_reenvio(ctx, &d.chat, vec![id.to_string()]);
            }
            true
        }
        Boton::Descargar => {
            descargar(app, id, md);
            false
        }
        Boton::Menu => {
            st.menu = !st.menu;
            st.reacciones = false;
            false
        }
        Boton::Cerrar => true,
        Boton::Buscar => {
            conv::avisar(app, "Buscar dentro del documento no está disponible en este cliente");
            false
        }
        Boton::Fijar => {
            conv::avisar(app, "Fijar mensajes no está disponible en este cliente");
            false
        }
        // El zoom lo aplica cada visor (límites distintos).
        Boton::Alejar | Boton::Acercar => false,
    }
}

/// Barra de reacciones rápidas bajo `ancla`. Devuelve (emoji elegido, rectángulo de la barra).
fn barra_reacciones(ui: &mut Ui, pantalla: Rect, ancla: Rect, mia: Option<&str>) -> (Option<&'static str>, Rect) {
    let n = conv::REACCIONES_RAPIDAS.len() as f32;
    let tam = vec2(n * 44.0 + 12.0, 52.0);
    let x0 = (ancla.center().x - tam.x / 2.0).min(pantalla.right() - 8.0 - tam.x).max(pantalla.left() + 8.0);
    let r = Rect::from_min_size(pos2(x0, ancla.bottom() + 6.0), tam);
    let p = ui.painter().clone();
    p.rect_filled(r.translate(vec2(0.0, 4.0)), 26.0, Color32::from_black_alpha(90));
    p.rect_filled(r, 26.0, FONDO_RIEL());
    let _bloqueo = ui.interact(r, Id::new("visor_reacciones_fondo"), Sense::click());
    let mut elegido = None;
    for (k, e) in conv::REACCIONES_RAPIDAS.iter().enumerate() {
        let c = pos2(r.left() + 6.0 + 22.0 + k as f32 * 44.0, r.center().y);
        let resp = ui
            .interact(Rect::from_center_size(c, Vec2::splat(42.0)), Id::new(("visor_reaccion", k)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let visible = conv::sin_vs(e);
        if mia == Some(visible.as_str()) {
            p.circle_filled(c, 20.0, CAMPO());
        } else if resp.hovered() {
            p.circle_filled(c, 20.0, HOVER());
        }
        p.text(c, Align2::CENTER_CENTER, &visible, fuente(if resp.hovered() { 28.0 } else { 24.0 }), Color32::WHITE);
        if resp.clicked() {
            elegido = Some(*e);
        }
    }
    (elegido, r)
}

/// Menú ⋮ con "Abrir con otra aplicación". Devuelve (pulsado, rectángulo del menú).
fn menu_puntos(ui: &mut Ui, ancla: Rect) -> (bool, Rect) {
    let ancho = 260.0;
    let r = Rect::from_min_size(pos2(ancla.right() - ancho, ancla.bottom() + 6.0), vec2(ancho, 56.0));
    let p = ui.painter().clone();
    p.rect_filled(r.translate(vec2(0.0, 4.0)), 12.0, Color32::from_black_alpha(90));
    p.rect_filled(r, 12.0, FONDO_RIEL());
    let fila = Rect::from_min_size(r.min + vec2(0.0, 8.0), vec2(ancho, 40.0));
    let resp = ui
        .interact(fila, Id::new("visor_abrir_con"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        p.rect_filled(fila.shrink2(vec2(6.0, 1.0)), 8.0, HOVER());
    }
    ico_abrir_fuera(&p, pos2(fila.left() + 27.0, fila.center().y), 20.0, GRIS_ICONO());
    p.text(pos2(fila.left() + 52.0, fila.center().y), Align2::LEFT_CENTER, "Abrir con otra aplicación", fuente(14.5), TEXTO());
    (resp.clicked(), r)
}

/// ¿Se pulsó el ratón fuera de todos estos rectángulos en este cuadro?
fn presion_fuera(ctx: &egui::Context, dentro: &[Rect]) -> bool {
    ctx.input(|i| i.pointer.any_pressed() && i.pointer.press_origin().is_some_and(|p| !dentro.iter().any(|r| r.contains(p))))
}

// ---------------------------------------------------------------------------
// Descargas
// ---------------------------------------------------------------------------

/// Pide a la red que baje el archivo a la caché (`media::ruta_cache`) sin abrirlo.
/// Se usa `CargarImagen` con una clave propia: descarga y guarda en la caché; si el archivo no es
/// una imagen, la decodificación falla en silencio (solo queda en `imagenes_fallidas`).
fn pedir_descarga(app: &App, id: &str, md: &Media, prefijo: &str) -> bool {
    let clave = format!("{prefijo}:{id}");
    let mut e = app.estado.lock().unwrap();
    if e.fase != Fase::Conectado {
        return false;
    }
    if !e.descargando.insert(id.to_string()) {
        return true;
    }
    e.imagenes_fallidas.remove(&clave);
    drop(e);
    app.enviar(Comando::Descargar { id: id.to_string(), media: md.clone(), clave });
    true
}

/// Nombre con el que se guarda en Descargas.
fn nombre_archivo(id: &str, md: &Media, origen: &Path) -> String {
    let limpio = |s: &str| -> String {
        s.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0') { '_' } else { c }).collect()
    };
    if !md.nombre.trim().is_empty() {
        return limpio(md.nombre.trim());
    }
    let ext = origen.extension().and_then(|x| x.to_str()).unwrap_or("bin");
    let corto: String = id.chars().filter(|c| c.is_ascii_alphanumeric()).take(10).collect();
    match md.tipo {
        TipoMedia::Imagen => format!("WhatsApp Imagen {corto}.{ext}"),
        TipoMedia::Video => format!("WhatsApp Video {corto}.{ext}"),
        TipoMedia::Documento => format!("Documento {corto}.{ext}"),
        _ => format!("WhatsApp {corto}.{ext}"),
    }
}

/// Ruta que no pise un archivo existente ("nombre (1).ext").
fn ruta_libre(dir: &Path, nombre: &str) -> PathBuf {
    let r = dir.join(nombre);
    if !r.exists() {
        return r;
    }
    let (base, ext) = match nombre.rsplit_once('.') {
        Some((b, e)) if !b.is_empty() => (b.to_string(), format!(".{e}")),
        _ => (nombre.to_string(), String::new()),
    };
    for k in 1..1000 {
        let r = dir.join(format!("{base} ({k}){ext}"));
        if !r.exists() {
            return r;
        }
    }
    dir.join(nombre)
}

/// Copia el archivo de la caché a ~/Descargas y avisa la ruta (lo baja antes si hace falta).
fn descargar(app: &App, id: &str, md: &Media) {
    let origen = crate::media::ruta_cache(id, md);
    if !origen.exists() {
        if pedir_descarga(app, id, md, "dl") {
            conv::avisar(app, "Descargando el archivo… vuelve a pulsar Descargar en unos segundos.");
        } else {
            conv::avisar(app, "No se puede descargar: no hay conexión.");
        }
        return;
    }
    let dir = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from("."));
    let destino = ruta_libre(&dir, &nombre_archivo(id, md, &origen));
    match std::fs::copy(&origen, &destino) {
        Ok(_) => conv::avisar(app, &format!("Guardado en {}", destino.display())),
        Err(err) => conv::avisar(app, &format!("No se pudo guardar el archivo: {err}")),
    }
}

// ---------------------------------------------------------------------------
// Visor de fotos y videos
// ---------------------------------------------------------------------------

/// Miniatura de la tira: la de la burbuja, la local o (fotos) la descarga.
fn tex_mini(app: &mut App, ctx: &egui::Context, id: &str, md: &Media, visible: bool) -> Option<TextureHandle> {
    let clave = format!("img:{id}");
    if let Some(t) = app.tex(&clave) {
        return Some(t);
    }
    if md.miniatura {
        if let Some(t) = app.tex_miniatura(ctx, id) {
            return Some(t);
        }
    }
    if md.tipo == TipoMedia::Imagen {
        return app.tex_remota(&clave, id, md, 900, visible);
    }
    None
}

fn visor_foto(app: &mut App, ctx: &egui::Context, id: String, md: Media) {
    let d = leer_datos(app, &id);
    let mut st = estado_de(ctx, &id);
    if st.zoom < ZOOM_FOTO.0 {
        st.zoom = ZOOM_FOTO.0;
    }
    let pantalla = ctx.content_rect();
    let pos = d.galeria.iter().position(|(g, _)| *g == id);
    let (izq, der, esc, espacio) = ctx.input(|i| {
        (i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::ArrowRight), i.key_pressed(Key::Escape), i.key_pressed(Key::Space))
    });
    let mut ir_a: Option<usize> = None;
    let mut cerrar = false;
    let mut pulsado: Option<Boton> = None;
    let mut emoji: Option<&'static str> = None;
    let mut abrir_con = false;
    let es_foto = md.tipo == TipoMedia::Imagen;

    // --- Video: se baja a la caché y se reproduce dentro de la app (video.rs) ---
    let id_mudo = Id::new("visor_video_mudo");
    let mut mudo: bool = ctx.data(|m| m.get_temp(id_mudo)).unwrap_or(false);
    let ruta_video = crate::media::ruta_cache(&id, &md);
    let video_listo = !es_foto && !d.descargando && archivo_listo(&ruta_video);
    // Falló la descarga (o no hay conexión): se ofrece reintentar con un clic.
    let fallo_descarga = !es_foto && !video_listo && !d.descargando && (d.fallida_video || st.video_pedido);
    if !es_foto && !video_listo && !d.descargando && !d.fallida_video && !st.video_pedido {
        st.video_pedido = true;
        pedir_descarga(app, &id, &md, "vid");
    }
    let mut tex_video: Option<TextureHandle> = None;
    // (pausado, terminado, error, segundos, duración)
    let mut ev: Option<(bool, bool, bool, f32, f32)> = None;
    if video_listo {
        video::reproducir(&id, &ruta_video, md.ancho, md.alto, true, false, mudo);
        tex_video = video::textura(ctx, &id);
        ev = video::con(&id, |r| {
            let (t, total) = r.progreso();
            (r.pausado(), r.terminado(), r.error(), t, total)
        });
    }
    let video_error = ev.is_some_and(|e| e.2);
    let video_terminado = ev.is_some_and(|e| e.1);
    let mut alternar_video = false;
    let mut reiniciar_video = false;
    let mut reintentar = false;
    let mut cambiar_mudo = false;

    egui::Area::new(Id::new("visor_imagen"))
        .order(egui::Order::Foreground)
        .fixed_pos(pantalla.min)
        .show(ctx, |ui| {
            let (r, _fondo) = ui.allocate_exact_size(pantalla.size(), Sense::click());
            let p = ui.painter().clone();
            p.rect_filled(r, 0.0, fondo_visor());

            let cab = Rect::from_min_size(r.min, vec2(r.width(), ALTO_BARRA));
            let hay_tira = d.galeria.len() > 1;
            let tira = Rect::from_min_max(pos2(r.left(), r.bottom() - if hay_tira { ALTO_TIRA } else { 12.0 }), r.max);
            let zona = Rect::from_min_max(pos2(r.left() + 84.0, cab.bottom() + 8.0), pos2(r.right() - 84.0, tira.top() - 8.0));

            // --- Foto (o miniatura del video) con zoom y arrastre ---
            let clave_full = format!("full:{id}");
            let completa = if es_foto {
                app.tex(&clave_full).or_else(|| app.tex_remota(&clave_full, &id, &md, 2000, true))
            } else {
                None
            };
            let hay_completa = completa.is_some();
            let tex = completa
                .or_else(|| tex_video.clone())
                .or_else(|| app.tex(&format!("img:{id}")))
                .or_else(|| if md.miniatura { app.tex_miniatura(ctx, &id) } else { None });

            let resp_zona = ui.interact(zona, Id::new("visor_zona"), Sense::click_and_drag());
            match tex {
                Some(t) => {
                    let s = conv::tam_tex(&t);
                    // Los videos se ajustan a la zona (la miniatura y el video, del mismo tamaño).
                    let tope = if es_foto { 2.0 } else { f32::MAX };
                    let esc_base = (zona.width() / s.x).min(zona.height() / s.y).min(tope).max(0.01);
                    let base = s * esc_base;
                    // Rueda (o Ctrl+rueda / pellizco) sobre la foto: zoom alrededor del puntero.
                    if resp_zona.hovered() && es_foto {
                        let (dy, zd) = ctx.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
                        let factor = (dy / 240.0).exp() * zd;
                        if (factor - 1.0).abs() > 0.0001 {
                            let nuevo = (st.zoom * factor).clamp(ZOOM_FOTO.0, ZOOM_FOTO.1);
                            if let Some(ptr) = ctx.input(|i| i.pointer.hover_pos()) {
                                let rel = ptr - zona.center() - st.desplaz;
                                st.desplaz -= rel * (nuevo / st.zoom - 1.0);
                            }
                            st.zoom = nuevo;
                        }
                    }
                    if st.zoom > 1.001 && resp_zona.dragged() {
                        st.desplaz += resp_zona.drag_delta();
                    }
                    if st.zoom <= 1.001 {
                        st.desplaz = Vec2::ZERO;
                    }
                    let tam = base * st.zoom;
                    let max_x = ((tam.x - zona.width()) / 2.0).max(0.0);
                    let max_y = ((tam.y - zona.height()) / 2.0).max(0.0);
                    st.desplaz = vec2(st.desplaz.x.clamp(-max_x, max_x), st.desplaz.y.clamp(-max_y, max_y));
                    let ri = Rect::from_center_size(zona.center() + st.desplaz, tam);
                    ui.painter_at(zona).image(t.id(), ri, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    if st.zoom > 1.001 {
                        let cursor = if resp_zona.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab };
                        ctx.set_cursor_icon(cursor);
                    }
                    if !es_foto {
                        let (pausado, terminado, _, seg, total) = ev.unwrap_or((false, false, false, 0.0, 0.0));
                        let total = if total > 0.0 { total } else { md.segundos as f32 };
                        let cargando = !fallo_descarga && (!video_listo || (tex_video.is_none() && !video_error));
                        if cargando {
                            // Bajando el video o esperando el primer cuadro.
                            p.circle_filled(ri.center(), 30.0, Color32::from_black_alpha(150));
                            conv::girador(ui, ri.center(), 16.0, Color32::WHITE);
                        } else if fallo_descarga || video_error || terminado || pausado {
                            p.circle_filled(ri.center(), 32.0, Color32::from_black_alpha(150));
                            iconos::play(&p, ri.center() + vec2(3.0, 0.0), 32.0, Color32::WHITE);
                            let aviso = if fallo_descarga {
                                Some("No se pudo descargar el video. Haz clic para reintentar.")
                            } else if video_error {
                                Some("No se pudo reproducir aquí. Haz clic para abrirlo con otra aplicación.")
                            } else {
                                None
                            };
                            if let Some(a) = aviso {
                                p.text(ri.center() + vec2(0.0, 56.0), Align2::CENTER_CENTER, a, fuente(14.0), Color32::WHITE);
                            }
                        }
                        // Controles abajo (como WhatsApp Web): play/pausa, tiempo, progreso, silencio.
                        let encima = ctx.input(|i| i.pointer.hover_pos()).is_some_and(|q| ri.contains(q));
                        if video_listo && !video_error && tex_video.is_some() && (encima || pausado || terminado) {
                            let barra = Rect::from_min_max(pos2(ri.left(), ri.bottom() - 48.0), ri.max).intersect(zona);
                            p.rect_filled(barra, 0.0, Color32::from_black_alpha(140));
                            let cy = barra.center().y;
                            let parado = pausado || terminado;
                            let c_play = pos2(barra.left() + 24.0, cy);
                            let r_play = ui
                                .interact(Rect::from_center_size(c_play, Vec2::splat(36.0)), Id::new("visor_video_play"), Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if parado {
                                iconos::play(&p, c_play + vec2(1.0, 0.0), 22.0, Color32::WHITE);
                            } else {
                                iconos::pausa(&p, c_play, 22.0, Color32::WHITE);
                            }
                            if r_play.on_hover_text(if parado { "Reproducir" } else { "Pausar" }).clicked() {
                                if terminado {
                                    reiniciar_video = true;
                                } else {
                                    alternar_video = true;
                                }
                            }
                            let g = p.layout_no_wrap(
                                format!("{} / {}", super::mmss(seg), super::mmss(total)),
                                fuente(13.0),
                                Color32::WHITE,
                            );
                            let x_t = c_play.x + 22.0;
                            let w_t = g.size().x;
                            p.galley(pos2(x_t, cy - g.size().y / 2.0), g, Color32::WHITE);
                            let c_mudo = pos2(barra.right() - 24.0, cy);
                            let r_mudo = ui
                                .interact(Rect::from_center_size(c_mudo, Vec2::splat(36.0)), Id::new("visor_video_mudo_btn"), Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            ico_altavoz(&p, c_mudo, 22.0, Color32::WHITE, mudo);
                            if r_mudo.on_hover_text(if mudo { "Activar sonido" } else { "Silenciar" }).clicked() {
                                cambiar_mudo = true;
                            }
                            // Barra de progreso (solo indica: gst-launch no permite saltar).
                            let (x0, x1) = (x_t + w_t + 14.0, c_mudo.x - 26.0);
                            if x1 > x0 + 10.0 {
                                let frac = if total > 0.0 { (seg / total).clamp(0.0, 1.0) } else { 0.0 };
                                let xf = x0 + (x1 - x0) * frac;
                                let pista = Rect::from_min_max(pos2(x0, cy - 2.0), pos2(x1, cy + 2.0));
                                p.rect_filled(pista, 2.0, Color32::from_white_alpha(80));
                                p.rect_filled(Rect::from_min_max(pista.min, pos2(xf, pista.bottom())), 2.0, VERDE());
                                p.circle_filled(pos2(xf, cy), 6.0, VERDE());
                            }
                        }
                    }
                    if !hay_completa && es_foto && d.descargando {
                        conv::girador(ui, ri.right_bottom() - vec2(24.0, 24.0), 10.0, Color32::WHITE);
                    }
                    if resp_zona.clicked() {
                        let dentro = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|q| ri.contains(q));
                        if !es_foto && dentro {
                            // Clic en el video: pausa / reanuda (o reintenta / vuelve a empezar).
                            if fallo_descarga {
                                reintentar = true;
                            } else if video_error {
                                abrir_con = true;
                            } else if video_terminado {
                                reiniciar_video = true;
                            } else if video_listo {
                                alternar_video = true;
                            }
                        } else if !dentro && st.zoom <= 1.001 {
                            // Clic en el fondo: cierra (como WhatsApp Web).
                            cerrar = true;
                        }
                    }
                    if resp_zona.double_clicked() && es_foto {
                        st.zoom = if st.zoom > 1.001 { 1.0 } else { 2.0 };
                        st.desplaz = Vec2::ZERO;
                    }
                }
                None => {
                    if fallo_descarga {
                        p.text(
                            zona.center(),
                            Align2::CENTER_CENTER,
                            "No se pudo descargar el video. Haz clic para reintentar.",
                            fuente(15.0),
                            GRIS(),
                        );
                        if resp_zona.clicked() {
                            reintentar = true;
                        }
                    } else {
                        conv::girador(ui, zona.center() - vec2(0.0, 18.0), 16.0, GRIS());
                        p.text(zona.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, "Cargando…", fuente(15.0), GRIS());
                    }
                }
            }

            // --- Flechas anterior / siguiente ---
            if let Some(k) = pos {
                let cy = zona.center().y;
                if k > 0 {
                    let c = pos2(r.left() + 42.0, cy);
                    if boton_redondo(ui, c, ("visor_ant", 0), "Anterior", |p, c, col| ico_chevron(p, c, 22.0, col, -1.0)).clicked() {
                        ir_a = Some(k - 1);
                    }
                }
                if k + 1 < d.galeria.len() {
                    let c = pos2(r.right() - 42.0, cy);
                    if boton_redondo(ui, c, ("visor_sig", 0), "Siguiente", |p, c, col| ico_chevron(p, c, 22.0, col, 1.0)).clicked() {
                        ir_a = Some(k + 1);
                    }
                }
            }

            // --- Tira de miniaturas (la actual centrada, con borde verde) ---
            if hay_tira {
                p.hline(tira.x_range(), tira.top(), Stroke::new(1.0, DIVISOR()));
                let actual = pos.unwrap_or(0);
                let cy = tira.center().y;
                let medio = tira.center().x;
                let n_vis = ((tira.width() / PASO_MINI) / 2.0).ceil() as usize + 1;
                let desde = actual.saturating_sub(n_vis);
                let hasta = (actual + n_vis + 1).min(d.galeria.len());
                for k in desde..hasta {
                    let (gid, gmd) = &d.galeria[k];
                    let cx = medio + (k as f32 - actual as f32) * PASO_MINI;
                    let rm = Rect::from_center_size(pos2(cx, cy), Vec2::splat(LADO_MINI));
                    if rm.right() < tira.left() || rm.left() > tira.right() {
                        continue;
                    }
                    let resp = ui
                        .interact(rm, Id::new(("visor_mini", k)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    match tex_mini(app, ctx, gid, gmd, true) {
                        Some(t) => {
                            let uv = uv_cubrir(conv::tam_tex(&t), rm.size());
                            egui::Image::new((t.id(), rm.size())).uv(uv).corner_radius(6).paint_at(ui, rm);
                        }
                        None => {
                            p.rect_filled(rm, 6.0, CAMPO());
                            if gmd.tipo == TipoMedia::Imagen {
                                iconos::foto(&p, rm.center(), 22.0, GRIS_ICONO());
                            }
                        }
                    }
                    if gmd.tipo == TipoMedia::Video {
                        p.circle_filled(rm.center(), 12.0, Color32::from_black_alpha(140));
                        iconos::play(&p, rm.center() + vec2(1.0, 0.0), 14.0, Color32::WHITE);
                    }
                    if k == actual && pos.is_some() {
                        p.rect_stroke(rm.expand(1.0), 7.0, Stroke::new(3.0, VERDE()), StrokeKind::Outside);
                    } else if !resp.hovered() {
                        // Las demás, un poco apagadas (como el original).
                        p.rect_filled(rm, 6.0, Color32::from_black_alpha(70));
                    }
                    if resp.clicked() && Some(k) != pos {
                        ir_a = Some(k);
                    }
                }
            }

            // --- Barra superior ---
            p.rect_filled(cab, 0.0, fondo_visor());
            let mut botones = Vec::new();
            if es_foto {
                botones.extend([Boton::Alejar, Boton::Acercar]);
            }
            botones.extend([
                Boton::IrMensaje,
                Boton::Responder,
                Boton::Destacar,
                Boton::Reaccionar,
                Boton::Reenviar,
                Boton::Descargar,
                Boton::Menu,
                Boton::Cerrar,
            ]);
            let mut activos = Vec::new();
            if st.reacciones {
                activos.push(Boton::Reaccionar);
            }
            if st.menu {
                activos.push(Boton::Menu);
            }
            let titulo = d.autor.clone();
            let (b, rects) = barra_superior(app, ui, cab, &d, &titulo, &botones, &activos);
            pulsado = b;

            // --- Capas: reacciones y menú ⋮ ---
            let mut dentro: Vec<Rect> = rects.iter().filter(|(b, _)| matches!(b, Boton::Reaccionar | Boton::Menu)).map(|(_, r)| *r).collect();
            if st.reacciones {
                if let Some((_, ancla)) = rects.iter().find(|(b, _)| *b == Boton::Reaccionar) {
                    let mia = d.mensaje.as_ref().and_then(|m| conv::mi_reaccion(m, &d.yo)).map(|e| conv::sin_vs(&e));
                    let (e, rb) = barra_reacciones(ui, r, *ancla, mia.as_deref());
                    emoji = e;
                    dentro.push(rb);
                }
            }
            if st.menu {
                if let Some((_, ancla)) = rects.iter().find(|(b, _)| *b == Boton::Menu) {
                    let (clic, rm) = menu_puntos(ui, *ancla);
                    abrir_con |= clic;
                    dentro.push(rm);
                }
            }
            if (st.reacciones || st.menu) && pulsado.is_none() && presion_fuera(ctx, &dentro) {
                st.reacciones = false;
                st.menu = false;
            }
        });

    // Teclado: ← → navegan, Esc cierra (o primero el menú abierto).
    if esc {
        if st.reacciones || st.menu {
            st.reacciones = false;
            st.menu = false;
        } else {
            cerrar = true;
        }
    }
    if let Some(k) = pos {
        if izq && k > 0 {
            ir_a = Some(k - 1);
        } else if der && k + 1 < d.galeria.len() {
            ir_a = Some(k + 1);
        }
    }

    if let Some(b) = pulsado {
        match b {
            Boton::Acercar => {
                st.zoom = (st.zoom * 1.25).clamp(ZOOM_FOTO.0, ZOOM_FOTO.1);
            }
            Boton::Alejar => {
                st.zoom = (st.zoom / 1.25).clamp(ZOOM_FOTO.0, ZOOM_FOTO.1);
            }
            _ => cerrar |= aplicar_boton(app, ctx, &d, &id, &md, b, &mut st),
        }
    }
    if let Some(e) = emoji {
        if let Some(m) = &d.mensaje {
            conv::reaccionar(app, &d.chat, &d.yo, m, e);
        }
        st.reacciones = false;
    }
    // Controles del video.
    if espacio && !es_foto && !st.reacciones && !st.menu {
        if video_terminado {
            reiniciar_video = true;
        } else if video_listo {
            alternar_video = true;
        }
    }
    if alternar_video {
        video::con(&id, |r| r.alternar_pausa());
    }
    if reiniciar_video {
        // El siguiente cuadro `video::reproducir` lo vuelve a lanzar desde el principio.
        video::detener();
    }
    if cambiar_mudo {
        mudo = !mudo;
        ctx.data_mut(|m| m.insert_temp(id_mudo, mudo));
        video::con(&id, |r| r.silenciar(mudo));
    }
    if reintentar {
        st.video_pedido = true;
        if !pedir_descarga(app, &id, &md, "vid") {
            conv::avisar(app, "No se puede descargar: no hay conexión.");
        }
    }
    if abrir_con {
        st.menu = false;
        if !es_foto {
            video::con(&id, |r| r.pausar());
        }
        conv::abrir_media(app, id.clone(), md.clone());
    }

    if cerrar {
        cerrar_visor(app, ctx);
        return;
    }
    if let Some(k) = ir_a {
        if let Some(sig) = d.galeria.get(k) {
            video::detener();
            app.visor = Some(sig.clone());
            ctx.data_mut(|m| m.remove::<EstadoVisor>(id_estado()));
            return;
        }
    }
    guardar_estado(ctx, st);
}

/// El video ya está entero en la caché (la red lo escribe de una vez al terminar de bajarlo; además
/// se comprueba que no esté en `descargando`).
fn archivo_listo(ruta: &Path) -> bool {
    std::fs::metadata(ruta).is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// Altavoz (con ✕ si está silenciado), para los controles del video.
fn ico_altavoz(p: &Painter, c: Pos2, tam: f32, color: Color32, mudo: bool) {
    let s = tam * 0.4;
    p.rect_filled(Rect::from_min_max(c + vec2(-s, -s * 0.35), c + vec2(-s * 0.4, s * 0.35)), 1.0, color);
    p.add(egui::Shape::convex_polygon(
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
        for radio in [s * 0.55, s * 0.95] {
            let pts: Vec<Pos2> = (0..=12)
                .map(|k| {
                    let a = -0.8 + 1.6 * k as f32 / 12.0;
                    c + vec2(s * 0.1 + radio * a.cos(), radio * a.sin())
                })
                .collect();
            p.add(egui::Shape::line(pts, st));
        }
    }
}

/// Botón redondo con fondo oscuro (flechas ‹ ›).
fn boton_redondo(
    ui: &mut Ui,
    c: Pos2,
    id: impl std::hash::Hash + std::fmt::Debug,
    ayuda: &str,
    dibujar: impl FnOnce(&Painter, Pos2, Color32),
) -> Response {
    let resp = ui
        .interact(Rect::from_center_size(c, Vec2::splat(46.0)), Id::new(id), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().circle_filled(c, 23.0, if resp.hovered() { CAMPO() } else { FONDO_RIEL() });
    dibujar(ui.painter(), c, TEXTO());
    resp.on_hover_text(ayuda)
}

// ---------------------------------------------------------------------------
// Visor de documentos
// ---------------------------------------------------------------------------

/// Progreso de la conversión a imágenes (compartido con el hilo que convierte).
#[derive(Default)]
struct Conversion {
    paginas: Vec<PathBuf>,
    /// Páginas esperadas (0 = aún no se sabe).
    total: usize,
    terminado: bool,
    texto: Option<Arc<str>>,
    error: Option<String>,
}

type Compartida = Arc<Mutex<Conversion>>;

#[derive(Clone, Copy, PartialEq, Debug)]
enum TipoDoc {
    Pdf,
    Office,
    Texto,
    Otro,
}

fn extension_doc(md: &Media) -> String {
    md.nombre.rsplit_once('.').map(|(_, e)| e.trim().to_lowercase()).filter(|e| !e.is_empty() && e.len() <= 5).unwrap_or_default()
}

fn tipo_doc(md: &Media) -> TipoDoc {
    let ext = extension_doc(md);
    let mime = md.mimetype.to_lowercase();
    match ext.as_str() {
        "pdf" => TipoDoc::Pdf,
        "doc" | "docx" | "ppt" | "pptx" | "pps" | "ppsx" | "xls" | "xlsx" | "odt" | "odp" | "ods" | "rtf" | "csv" => {
            TipoDoc::Office
        }
        "txt" | "log" | "md" | "json" | "xml" | "ini" | "srt" => TipoDoc::Texto,
        _ if mime.contains("pdf") => TipoDoc::Pdf,
        _ if mime.starts_with("text/") => TipoDoc::Texto,
        _ if mime.contains("officedocument")
            || mime.contains("msword")
            || mime.contains("ms-excel")
            || mime.contains("ms-powerpoint")
            || mime.contains("opendocument") =>
        {
            TipoDoc::Office
        }
        _ => TipoDoc::Otro,
    }
}

/// Extensión para la copia que se pasa a LibreOffice (según el nombre o el mimetype).
fn extension_office(md: &Media) -> String {
    let ext = extension_doc(md);
    if !ext.is_empty() {
        return ext;
    }
    let m = md.mimetype.to_lowercase();
    let e = (if m.contains("wordprocessingml") {
        "docx"
    } else if m.contains("msword") {
        "doc"
    } else if m.contains("spreadsheetml") {
        "xlsx"
    } else if m.contains("ms-excel") {
        "xls"
    } else if m.contains("presentationml") {
        "pptx"
    } else if m.contains("ms-powerpoint") {
        "ppt"
    } else if m.contains("opendocument.text") {
        "odt"
    } else if m.contains("opendocument.spreadsheet") {
        "ods"
    } else if m.contains("opendocument.presentation") {
        "odp"
    } else {
        "bin"
    })
    .to_string();
    e
}

/// PNG de las páginas ya generadas ("p-1.png", "p-01.png"…), en orden.
fn listar_png(carpeta: &Path) -> Vec<PathBuf> {
    let mut v: Vec<(u32, PathBuf)> = std::fs::read_dir(carpeta)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter_map(|p| {
                    let nombre = p.file_name()?.to_str()?.to_string();
                    let num = nombre.strip_prefix("p-")?.strip_suffix(".png")?.parse::<u32>().ok()?;
                    Some((num, p))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

/// Ejecuta un programa con límite de tiempo. Devuelve si terminó bien.
fn ejecutar(mut c: Command, limite: Duration) -> Result<bool, String> {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut h = c.spawn().map_err(|e| e.to_string())?;
    let inicio = Instant::now();
    loop {
        match h.try_wait() {
            Ok(Some(s)) => return Ok(s.success()),
            Ok(None) => {
                if inicio.elapsed() > limite {
                    let _ = h.kill();
                    let _ = h.wait();
                    return Err("tardó demasiado".into());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Número de páginas de un PDF (`pdfinfo`).
fn paginas_pdf(pdf: &Path) -> usize {
    crate::sistema::programa("pdfinfo")
        .arg(pdf)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .find_map(|l| l.strip_prefix("Pages:").and_then(|n| n.trim().parse::<usize>().ok()))
        })
        .unwrap_or(0)
}

/// Hilo de conversión: texto plano, o (Office →) PDF → PNG por tandas de páginas.
fn convertir(id: String, md: Media, origen: PathBuf, c: Compartida) {
    let fijar = |f: &dyn Fn(&mut Conversion)| {
        if let Ok(mut g) = c.lock() {
            f(&mut *g);
        }
        estado::redibujar();
    };
    let fallo = |t: String| fijar(&|g: &mut Conversion| g.error = Some(t.clone()));
    let tipo = tipo_doc(&md);

    if tipo == TipoDoc::Texto {
        match std::fs::read(&origen) {
            Ok(b) => {
                let mut t = String::from_utf8_lossy(&b).into_owned();
                const MAX: usize = 200_000;
                if t.len() > MAX {
                    let mut corte = MAX;
                    while !t.is_char_boundary(corte) {
                        corte -= 1;
                    }
                    t.truncate(corte);
                    t.push_str("\n\n…");
                }
                let t: Arc<str> = Arc::from(t.replace('\r', "").replace('\t', "    "));
                fijar(&|g: &mut Conversion| {
                    g.texto = Some(t.clone());
                    g.terminado = true;
                });
            }
            Err(e) => fallo(format!("No se pudo leer el archivo: {e}")),
        }
        return;
    }
    if tipo == TipoDoc::Otro {
        fallo("No hay vista previa para este tipo de archivo.".into());
        return;
    }

    let carpeta = estado::dir_cache("paginas").join(estado::seguro(&id));
    // Ya convertido antes: se reutiliza.
    if carpeta.join("completo").exists() {
        let paginas = listar_png(&carpeta);
        if !paginas.is_empty() {
            fijar(&|g: &mut Conversion| {
                g.total = paginas.len();
                g.paginas = paginas.clone();
                g.terminado = true;
            });
            return;
        }
    }
    if let Err(e) = std::fs::create_dir_all(&carpeta) {
        fallo(format!("No se pudo crear la carpeta de páginas: {e}"));
        return;
    }

    // Office → PDF con LibreOffice (perfil propio para no chocar con una ventana abierta).
    let pdf = if tipo == TipoDoc::Office {
        let copia = carpeta.join(format!("documento.{}", extension_office(&md)));
        if let Err(e) = std::fs::copy(&origen, &copia) {
            fallo(format!("No se pudo preparar el documento: {e}"));
            return;
        }
        let perfil = estado::dir_cache("libreoffice-perfil");
        let url = format!("file://{}", perfil.display().to_string().replace(' ', "%20"));
        let mut cmd = crate::sistema::programa("soffice");
        cmd.arg(format!("-env:UserInstallation={url}"))
            .args(["--headless", "--norestore", "--convert-to", "pdf", "--outdir"])
            .arg(&carpeta)
            .arg(&copia);
        let res = ejecutar(cmd, Duration::from_secs(180));
        let pdf = carpeta.join("documento.pdf");
        match res {
            _ if pdf.exists() => {}
            Ok(_) => {
                fallo("No se pudo convertir el documento para verlo.".into());
                return;
            }
            Err(e) => {
                fallo(format!("No se pudo convertir el documento (¿está instalado LibreOffice?): {e}"));
                return;
            }
        }
        let _ = std::fs::remove_file(&copia);
        pdf
    } else {
        origen.clone()
    };

    // PDF → PNG por tandas (las primeras páginas se ven enseguida).
    let total = paginas_pdf(&pdf);
    fijar(&|g: &mut Conversion| g.total = total);
    let salida = carpeta.join("p");
    let mut tandas: Vec<(usize, usize)> = Vec::new();
    if total > 0 {
        let mut a = 1;
        while a <= total {
            let b = (a + 3).min(total);
            tandas.push((a, b));
            a = b + 1;
        }
    } else {
        tandas.push((0, 0));
    }
    for (a, b) in tandas {
        let mut cmd = crate::sistema::programa("pdftoppm");
        cmd.args(["-r", "110", "-png"]);
        if a > 0 {
            cmd.arg("-f").arg(a.to_string()).arg("-l").arg(b.to_string());
        }
        cmd.arg(&pdf).arg(&salida);
        if let Err(e) = ejecutar(cmd, Duration::from_secs(120)) {
            fallo(format!("No se pudo mostrar el PDF (¿está instalado poppler-utils?): {e}"));
            return;
        }
        let paginas = listar_png(&carpeta);
        fijar(&|g: &mut Conversion| g.paginas = paginas.clone());
    }
    let paginas = listar_png(&carpeta);
    if paginas.is_empty() {
        fallo("No se pudo mostrar el documento.".into());
        return;
    }
    let _ = std::fs::write(carpeta.join("completo"), b"");
    fijar(&|g: &mut Conversion| {
        g.paginas = paginas.clone();
        if g.total == 0 {
            g.total = paginas.len();
        }
        g.terminado = true;
    });
}

fn visor_documento(app: &mut App, ctx: &egui::Context, id: String, md: Media) {
    let d = leer_datos(app, &id);
    let mut st = estado_de(ctx, &id);
    if st.zoom <= 0.0 {
        st.zoom = 1.0;
    }
    let pantalla = ctx.content_rect();
    let origen = crate::media::ruta_cache(&id, &md);
    let existe = origen.exists();

    // Descarga a la caché (una vez por apertura) y conversión en un hilo aparte.
    let id_pedido = Id::new(("visor_doc_pedido", &id));
    let id_conv = Id::new(("visor_doc_conv", &id));
    let mut error_descarga = false;
    if !existe {
        let pedido: bool = ctx.data(|m| m.get_temp(id_pedido)).unwrap_or(false);
        if !pedido {
            if pedir_descarga(app, &id, &md, "doc") {
                ctx.data_mut(|m| m.insert_temp(id_pedido, true));
            } else {
                error_descarga = true;
            }
        } else if !d.descargando {
            error_descarga = true;
        }
    }
    let mut compartida: Option<Compartida> = ctx.data(|m| m.get_temp(id_conv));
    if compartida.is_none() && existe {
        let c: Compartida = Arc::new(Mutex::new(Conversion::default()));
        ctx.data_mut(|m| m.insert_temp(id_conv, c.clone()));
        let (i2, m2, o2, c2) = (id.clone(), md.clone(), origen.clone(), c.clone());
        let lanzado = std::thread::Builder::new().name("visor-documento".into()).spawn(move || convertir(i2, m2, o2, c2));
        if let Err(e) = lanzado {
            if let Ok(mut g) = c.lock() {
                g.error = Some(format!("No se pudo iniciar la conversión: {e}"));
            }
        }
        compartida = Some(c);
    }
    let (paginas, total, terminado, texto, error) = match &compartida {
        Some(c) => match c.lock() {
            Ok(g) => (g.paginas.clone(), g.total, g.terminado, g.texto.clone(), g.error.clone()),
            Err(_) => (Vec::new(), 0, true, None, Some("Error interno al convertir".to_string())),
        },
        None => (Vec::new(), 0, false, None, None),
    };
    let error = if error_descarga {
        Some("No se pudo descargar el documento.".to_string())
    } else {
        error
    };
    let hay_paginas = !paginas.is_empty();
    let total_mostrar = if total > 0 { total } else { paginas.len() };

    let esc = ctx.input(|i| i.key_pressed(Key::Escape));
    let mut cerrar = false;
    let mut pulsado: Option<Boton> = None;
    let mut emoji: Option<&'static str> = None;
    let mut abrir_con = false;
    let mut pagina_actual = 0usize;

    egui::Area::new(Id::new("visor_documento"))
        .order(egui::Order::Foreground)
        .fixed_pos(pantalla.min)
        .show(ctx, |ui| {
            let (r, _fondo) = ui.allocate_exact_size(pantalla.size(), Sense::click());
            let p = ui.painter().clone();
            p.rect_filled(r, 0.0, fondo_visor());
            let cab = Rect::from_min_size(r.min, vec2(r.width(), ALTO_BARRA));
            let zona = Rect::from_min_max(pos2(r.left(), cab.bottom()), r.max);

            if let Some(err) = &error {
                // Sin vista previa: tarjeta con el archivo, el motivo y "Abrir con otra aplicación".
                let caja = Rect::from_center_size(zona.center(), vec2(420.0_f32.min(zona.width() - 40.0), 250.0));
                p.rect_filled(caja, 16.0, FONDO_RIEL());
                iconos::documento(&p, pos2(caja.center().x, caja.top() + 50.0), 48.0, GRIS_ICONO());
                let nombre = if md.nombre.is_empty() { "Documento" } else { md.nombre.as_str() };
                let g = una_linea(ui, nombre, negrita(15.5), TEXTO(), caja.width() - 40.0);
                p.galley(pos2(caja.center().x - g.size().x / 2.0, caja.top() + 88.0), g, TEXTO());
                let ge = p.layout(err.clone(), fuente(13.5), GRIS(), caja.width() - 48.0);
                let alto_e = ge.size().y;
                p.galley(pos2(caja.center().x - ge.size().x / 2.0, caja.top() + 116.0), ge, GRIS());
                let rb = Rect::from_center_size(pos2(caja.center().x, (caja.top() + 116.0 + alto_e + 40.0).min(caja.bottom() - 34.0)), vec2(240.0, 40.0));
                if super::chats::pildora(ui, rb, "visor_doc_abrir_con", VERDE(), "Abrir con otra aplicación", super::SOBRE_ACENTO(), None).clicked() {
                    abrir_con = true;
                }
            } else if let Some(t) = &texto {
                // Texto plano: una "hoja" blanca con el contenido.
                let mut hijo = ui.new_child(UiBuilder::new().id_salt(("visor_doc_txt", &id)).max_rect(zona).layout(Layout::top_down(Align::Center)));
                egui::ScrollArea::both().id_salt(("visor_doc_scroll", &id)).auto_shrink([false, false]).show(&mut hijo, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    let ancho_hoja = (zona.width() * 0.7 * st.zoom).max(200.0);
                    let ancho_total = ui.available_width().max(ancho_hoja + 48.0);
                    ui.add_space(20.0);
                    let g = ui.painter().layout(t.to_string(), FontId::monospace(13.0 * st.zoom.max(0.5)), Color32::from_gray(25), ancho_hoja - 64.0);
                    let (fila, _) = ui.allocate_exact_size(vec2(ancho_total, g.size().y + 64.0), Sense::hover());
                    let hoja = Rect::from_min_size(pos2(fila.center().x - ancho_hoja / 2.0, fila.top()), vec2(ancho_hoja, fila.height()));
                    let pp = ui.painter();
                    pp.rect_filled(hoja.translate(vec2(0.0, 3.0)).expand(2.0), 3.0, Color32::from_black_alpha(100));
                    pp.rect_filled(hoja, 2.0, Color32::WHITE);
                    pp.galley(hoja.min + vec2(32.0, 32.0), g, Color32::from_gray(25));
                    ui.add_space(30.0);
                });
                pagina_actual = 0;
            } else if hay_paginas {
                // Páginas apiladas, centradas, con sombra.
                let mut hijo = ui.new_child(UiBuilder::new().id_salt(("visor_doc_pag", &id)).max_rect(zona).layout(Layout::top_down(Align::Center)));
                let prop0 = app.tex(&format!("pag:{id}:0")).map(|t| {
                    let s = conv::tam_tex(&t);
                    s.y / s.x
                });
                egui::ScrollArea::both().id_salt(("visor_doc_scroll", &id)).auto_shrink([false, false]).show(&mut hijo, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    let ancho_pag = (zona.width() * 0.7 * st.zoom).max(160.0);
                    let ancho_total = ui.available_width().max(ancho_pag + 48.0);
                    let centro_vista = ui.clip_rect().center().y;
                    ui.add_space(20.0);
                    for (k, ruta) in paginas.iter().enumerate() {
                        let clave = format!("pag:{id}:{k}");
                        let ya = app.tex(&clave);
                        let prop = ya
                            .as_ref()
                            .map(|t| {
                                let s = conv::tam_tex(t);
                                s.y / s.x
                            })
                            .or(prop0)
                            .unwrap_or(1.414);
                        let alto = ancho_pag * prop;
                        let (fila, _) = ui.allocate_exact_size(vec2(ancho_total, alto + 18.0), Sense::hover());
                        let rp = Rect::from_min_size(pos2(fila.center().x - ancho_pag / 2.0, fila.top()), vec2(ancho_pag, alto));
                        if st.ir_pagina == Some(k) {
                            ui.scroll_to_rect(rp, Some(Align::TOP));
                            st.ir_pagina = None;
                        }
                        if fila.top() <= centro_vista && fila.bottom() > centro_vista {
                            pagina_actual = k;
                        }
                        if !ui.is_rect_visible(fila) {
                            continue;
                        }
                        let tex = ya.or_else(|| app.tex_archivo(ctx, &clave, ruta, 1600));
                        let pp = ui.painter().clone();
                        pp.rect_filled(rp.translate(vec2(0.0, 3.0)).expand(2.0), 3.0, Color32::from_black_alpha(100));
                        match tex {
                            Some(t) => {
                                pp.image(t.id(), rp, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                            }
                            None => {
                                pp.rect_filled(rp, 2.0, Color32::WHITE);
                                conv::girador(ui, rp.center(), 14.0, Color32::from_gray(140));
                            }
                        }
                    }
                    if !terminado {
                        let (fila, _) = ui.allocate_exact_size(vec2(ancho_total, 40.0), Sense::hover());
                        conv::girador(ui, fila.center(), 10.0, GRIS());
                    }
                    ui.add_space(30.0);
                });
                if st.ir_pagina.is_some_and(|k| k >= paginas.len()) {
                    st.ir_pagina = None;
                }

                // Panel flotante a la derecha: ▲, página / total, ▼, zoom + y −.
                let panel = Rect::from_min_size(pos2(zona.right() - 24.0 - 64.0, zona.center().y - 118.0), vec2(64.0, 236.0));
                p.rect_filled(panel.translate(vec2(0.0, 4.0)), 18.0, Color32::from_black_alpha(90));
                p.rect_filled(panel, 18.0, FONDO_RIEL());
                let _bloqueo = ui.interact(panel, Id::new("visor_doc_panel"), Sense::click());
                let cx = panel.center().x;
                let mut y = panel.top() + 28.0;
                if boton_panel(ui, pos2(cx, y), "visor_doc_arriba", "Página anterior", |p, c, col| ico_chevron_v(p, c, 20.0, col, -1.0)).clicked() {
                    st.ir_pagina = Some(pagina_actual.saturating_sub(1));
                }
                y += 38.0;
                p.text(pos2(cx, y - 6.0), Align2::CENTER_CENTER, format!("{}", pagina_actual + 1), negrita(15.0), TEXTO());
                p.text(pos2(cx, y + 12.0), Align2::CENTER_CENTER, format!("de {total_mostrar}"), fuente(12.0), GRIS());
                y += 38.0;
                if boton_panel(ui, pos2(cx, y), "visor_doc_abajo", "Página siguiente", |p, c, col| ico_chevron_v(p, c, 20.0, col, 1.0)).clicked() {
                    st.ir_pagina = Some((pagina_actual + 1).min(paginas.len().saturating_sub(1)));
                }
                y += 26.0;
                p.hline((panel.left() + 12.0)..=(panel.right() - 12.0), y, Stroke::new(1.0, DIVISOR()));
                y += 26.0;
                if boton_panel(ui, pos2(cx, y), "visor_doc_mas", "Acercar", |p, c, col| ico_mas_menos(p, c, 18.0, col, true)).clicked() {
                    st.zoom = (st.zoom * 1.2).clamp(ZOOM_DOC.0, ZOOM_DOC.1);
                }
                y += 42.0;
                if boton_panel(ui, pos2(cx, y), "visor_doc_menos", "Alejar", |p, c, col| ico_mas_menos(p, c, 18.0, col, false)).clicked() {
                    st.zoom = (st.zoom / 1.2).clamp(ZOOM_DOC.0, ZOOM_DOC.1);
                }
            } else {
                // Descargando o convirtiendo.
                conv::girador(ui, zona.center() - vec2(0.0, 18.0), 16.0, GRIS());
                let t = if existe { "Cargando…" } else { "Descargando…" };
                p.text(zona.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, t, fuente(15.0), GRIS());
            }

            // --- Barra superior: "Tú · presentacion.pdf" + fecha ---
            p.rect_filled(cab, 0.0, fondo_visor());
            p.hline(cab.x_range(), cab.bottom(), Stroke::new(1.0, DIVISOR()));
            let nombre = if md.nombre.is_empty() { "Documento" } else { md.nombre.as_str() };
            let titulo = format!("{} · {}", d.autor, nombre);
            let botones = [
                Boton::Buscar,
                Boton::Destacar,
                Boton::Fijar,
                Boton::Reaccionar,
                Boton::Reenviar,
                Boton::Descargar,
                Boton::Menu,
                Boton::Cerrar,
            ];
            let mut activos = Vec::new();
            if st.reacciones {
                activos.push(Boton::Reaccionar);
            }
            if st.menu {
                activos.push(Boton::Menu);
            }
            let (b, rects) = barra_superior(app, ui, cab, &d, &titulo, &botones, &activos);
            pulsado = b;

            let mut dentro: Vec<Rect> = rects.iter().filter(|(b, _)| matches!(b, Boton::Reaccionar | Boton::Menu)).map(|(_, r)| *r).collect();
            if st.reacciones {
                if let Some((_, ancla)) = rects.iter().find(|(b, _)| *b == Boton::Reaccionar) {
                    let mia = d.mensaje.as_ref().and_then(|m| conv::mi_reaccion(m, &d.yo)).map(|e| conv::sin_vs(&e));
                    let (e, rb) = barra_reacciones(ui, r, *ancla, mia.as_deref());
                    emoji = e;
                    dentro.push(rb);
                }
            }
            if st.menu {
                if let Some((_, ancla)) = rects.iter().find(|(b, _)| *b == Boton::Menu) {
                    let (clic, rm) = menu_puntos(ui, *ancla);
                    abrir_con |= clic;
                    dentro.push(rm);
                }
            }
            if (st.reacciones || st.menu) && pulsado.is_none() && presion_fuera(ctx, &dentro) {
                st.reacciones = false;
                st.menu = false;
            }
        });

    if esc {
        if st.reacciones || st.menu {
            st.reacciones = false;
            st.menu = false;
        } else {
            cerrar = true;
        }
    }
    if let Some(b) = pulsado {
        cerrar |= aplicar_boton(app, ctx, &d, &id, &md, b, &mut st);
    }
    if let Some(e) = emoji {
        if let Some(m) = &d.mensaje {
            conv::reaccionar(app, &d.chat, &d.yo, m, e);
        }
        st.reacciones = false;
    }
    if abrir_con {
        st.menu = false;
        conv::abrir_media(app, id.clone(), md.clone());
    }
    if !terminado && error.is_none() {
        ctx.request_repaint_after(Duration::from_millis(250));
    }
    if cerrar {
        cerrar_visor(app, ctx);
        return;
    }
    guardar_estado(ctx, st);
}

/// Botón redondo del panel flotante de páginas.
fn boton_panel(ui: &mut Ui, c: Pos2, id: &str, ayuda: &str, dibujar: impl FnOnce(&Painter, Pos2, Color32)) -> Response {
    let resp = ui
        .interact(Rect::from_center_size(c, Vec2::splat(36.0)), Id::new(id), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().circle_filled(c, 18.0, HOVER());
    }
    dibujar(ui.painter(), c, GRIS_ICONO());
    resp.on_hover_text(ayuda)
}

// ---------------------------------------------------------------------------
// Iconos propios del visor (rejilla de 24 unidades, como iconos.rs)
// ---------------------------------------------------------------------------

fn pt(c: Pos2, u: f32, x: f32, y: f32) -> Pos2 {
    pos2(c.x + (x - 12.0) * u, c.y + (y - 12.0) * u)
}

fn trazo(tam: f32, color: Color32) -> Stroke {
    Stroke::new((tam * 0.08).max(1.2), color)
}

/// Lupa con + (acercar) o − (alejar).
fn ico_lupa(p: &Painter, c: Pos2, tam: f32, color: Color32, mas: bool) {
    let u = tam / 24.0;
    let s = trazo(tam, color);
    p.circle_stroke(pt(c, u, 10.0, 10.0), 6.8 * u, s);
    p.line_segment([pt(c, u, 15.0, 15.0), pt(c, u, 20.5, 20.5)], s);
    p.line_segment([pt(c, u, 7.0, 10.0), pt(c, u, 13.0, 10.0)], s);
    if mas {
        p.line_segment([pt(c, u, 10.0, 7.0), pt(c, u, 10.0, 13.0)], s);
    }
}

/// Bocadillo con una flecha → ("Ir al mensaje").
fn ico_ir_mensaje(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let u = tam / 24.0;
    let s = trazo(tam, color);
    let r = Rect::from_min_max(pt(c, u, 3.0, 4.0), pt(c, u, 21.0, 17.0));
    p.rect_stroke(r, CornerRadius::same((3.0 * u).clamp(1.0, 20.0) as u8), s, StrokeKind::Middle);
    p.line_segment([pt(c, u, 7.0, 17.0), pt(c, u, 6.5, 21.0)], s);
    p.line_segment([pt(c, u, 6.5, 21.0), pt(c, u, 11.0, 17.0)], s);
    p.line_segment([pt(c, u, 8.0, 10.5), pt(c, u, 16.0, 10.5)], s);
    p.line_segment([pt(c, u, 13.0, 7.5), pt(c, u, 16.0, 10.5)], s);
    p.line_segment([pt(c, u, 13.0, 13.5), pt(c, u, 16.0, 10.5)], s);
}

/// Cuadro con flecha saliendo ("Abrir con otra aplicación").
fn ico_abrir_fuera(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let u = tam / 24.0;
    let s = trazo(tam, color);
    p.line_segment([pt(c, u, 10.0, 5.0), pt(c, u, 5.0, 5.0)], s);
    p.line_segment([pt(c, u, 5.0, 5.0), pt(c, u, 5.0, 19.0)], s);
    p.line_segment([pt(c, u, 5.0, 19.0), pt(c, u, 19.0, 19.0)], s);
    p.line_segment([pt(c, u, 19.0, 19.0), pt(c, u, 19.0, 14.0)], s);
    p.line_segment([pt(c, u, 11.0, 13.0), pt(c, u, 19.5, 4.5)], s);
    p.line_segment([pt(c, u, 14.0, 4.5), pt(c, u, 19.5, 4.5)], s);
    p.line_segment([pt(c, u, 19.5, 4.5), pt(c, u, 19.5, 10.0)], s);
}

/// Chevron horizontal: `dir` = -1 (‹) o 1 (›).
fn ico_chevron(p: &Painter, c: Pos2, tam: f32, color: Color32, dir: f32) {
    let u = tam / 24.0;
    let s = Stroke::new((tam * 0.1).max(1.5), color);
    let punta = pos2(c.x + 3.5 * u * dir, c.y);
    p.line_segment([pos2(c.x - 3.5 * u * dir, c.y - 7.0 * u), punta], s);
    p.line_segment([pos2(c.x - 3.5 * u * dir, c.y + 7.0 * u), punta], s);
}

/// Chevron vertical: `dir` = -1 (▲) o 1 (▼).
fn ico_chevron_v(p: &Painter, c: Pos2, tam: f32, color: Color32, dir: f32) {
    let u = tam / 24.0;
    let s = Stroke::new((tam * 0.1).max(1.5), color);
    let punta = pos2(c.x, c.y + 3.5 * u * dir);
    p.line_segment([pos2(c.x - 7.0 * u, c.y - 3.5 * u * dir), punta], s);
    p.line_segment([pos2(c.x + 7.0 * u, c.y - 3.5 * u * dir), punta], s);
}

/// + o −.
fn ico_mas_menos(p: &Painter, c: Pos2, tam: f32, color: Color32, mas: bool) {
    let u = tam / 24.0;
    let s = Stroke::new((tam * 0.1).max(1.5), color);
    p.line_segment([pos2(c.x - 8.0 * u, c.y), pos2(c.x + 8.0 * u, c.y)], s);
    if mas {
        p.line_segment([pos2(c.x, c.y - 8.0 * u), pos2(c.x, c.y + 8.0 * u)], s);
    }
}
