//! Eventos (como WhatsApp Web):
//! - Tarjeta dentro de la burbuja: icono de calendario, nombre, fecha relativa, ubicación,
//!   "N personas asistirán" con mini avatares y, abajo, "Editar evento" (si es mío) o
//!   "Asistiré" / "No asistiré". Clic en la tarjeta abre "Detalles del evento".
//! - Panel "Detalles del evento" (flotante a la derecha).
//! - Diálogo "Crea un evento" / "Edita el evento" (con selector de fecha y de hora).
//!
//! Uso desde conversacion.rs: `ancho`, `medir` y `pintar` (como ui/encuesta.rs).
//! Cada cuadro hay que llamar a `dibujar` (lo hace `adjuntar::dibujar`).

use std::sync::{Arc, Mutex};

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, Galley, Id, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use super::{App, CAMPO, DIVISOR, FONDO_RIEL, GRIS, HOVER, ROJO, SOBRE_ACENTO, TEXTO, VERDE, fecha_larga, fuente, iconos, negrita, una_linea};
use crate::conexion::Comando;
use crate::estado::Mensaje;
use crate::eventos::{self, ASISTIRE, Evento, NO_ASISTIRE, Parametros};

/// Margen interior a izquierda y derecha.
const PAD: f32 = 10.0;
/// Diámetro del círculo del icono.
const ICONO: f32 = 44.0;
/// Fila de la hora (la pinta conversacion.rs) y fila de botones.
const ALTO_HORA: f32 = 22.0;
const ALTO_BOTON: f32 = 40.0;
/// Ancho máximo de la tarjeta.
pub const ANCHO_MAX: f32 = 340.0;

/// Clave en la memoria de egui del evento cuyos detalles se están viendo: (chat, id).
fn id_panel() -> Id {
    Id::new("evento-detalles")
}

/// Verde oscuro del círculo del icono.
fn verde_oscuro() -> Color32 {
    VERDE().gamma_multiply(0.22)
}

// ---------------------------------------------------------------------------
// Tarjeta dentro de la burbuja
// ---------------------------------------------------------------------------

struct Disposicion {
    nombre: Arc<Galley>,
    fecha: Arc<Galley>,
    y_fecha: f32,
    lugar: Option<(Arc<Galley>, f32)>,
    y_asist: f32,
    /// Separador entre la tarjeta y los botones (None = cancelado, sin botones).
    y_boton: Option<f32>,
    y_hora: f32,
    alto: f32,
}

fn galley_nombre(ui: &Ui, ev: &Evento, ancho: f32, t: f32) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    let color = if ev.cancelado { GRIS() } else { TEXTO() };
    job.append(
        &ev.nombre,
        0.0,
        TextFormat {
            font_id: negrita(t),
            color,
            strikethrough: if ev.cancelado { Stroke::new(1.2, color) } else { Stroke::NONE },
            ..Default::default()
        },
    );
    job.wrap.max_width = ancho.max(40.0);
    ui.painter().layout_job(job)
}

fn disponer(ui: &Ui, ev: &Evento, ancho: f32) -> Disposicion {
    let xt = PAD + ICONO + 12.0;
    let wt = (ancho - xt - PAD).max(40.0);
    let nombre = galley_nombre(ui, ev, wt, 15.0);
    let mut y = 10.0 + nombre.size().y + 2.0;
    let (texto_fecha, color) = if ev.cancelado {
        ("Evento cancelado".to_string(), ROJO())
    } else if eventos::ya_paso(ev) {
        (eventos::fecha_relativa(ev.inicio), GRIS())
    } else {
        (eventos::fecha_relativa(ev.inicio), VERDE())
    };
    let fecha = una_linea(ui, &texto_fecha, fuente(13.0), color, wt);
    let y_fecha = y;
    y += fecha.size().y + 3.0;
    let mut lugar = None;
    if let Some(u) = ev.ubicacion.as_deref().filter(|u| !u.trim().is_empty()) {
        let g = una_linea(ui, u, fuente(13.0), GRIS(), wt - 16.0);
        let top = y;
        y += g.size().y + 3.0;
        lugar = Some((g, top));
    }
    let y_asist = y + 2.0;
    y = y_asist + 22.0;
    y = y.max(10.0 + ICONO + 8.0);
    let y_hora = y + ALTO_HORA - 4.0;
    y += ALTO_HORA;
    let mut y_boton = None;
    if !ev.cancelado {
        y_boton = Some(y);
        y += ALTO_BOTON;
    }
    Disposicion { nombre, fecha, y_fecha, lugar, y_asist, y_boton, y_hora, alto: y }
}

/// Ancho de la tarjeta para una burbuja de ancho máximo `max_b`.
pub fn ancho(max_b: f32) -> f32 {
    max_b.min(ANCHO_MAX)
}

/// Alto de la tarjeta y `y` (relativa a su borde superior) de la línea base de la hora,
/// que conversacion.rs pinta abajo a la derecha, justo encima de los botones.
pub fn medir(ui: &Ui, ev: &Evento, ancho: f32) -> (f32, f32) {
    let d = disponer(ui, ev, ancho);
    (d.alto, d.y_hora)
}

/// Texto "1 persona asistirá" / "N personas asistirán".
fn texto_asistiran(n: usize) -> String {
    if n == 1 { "1 persona asistirá".into() } else { format!("{n} personas asistirán") }
}

/// Pinta la tarjeta en `rect`. `chat` = id del chat, `yo` = mi jid (para mi avatar),
/// `fondo` = color de la burbuja (borde de los avatares).
#[allow(clippy::too_many_arguments)]
pub fn pintar(app: &mut App, ui: &mut Ui, rect: Rect, chat: &str, yo: &str, m: &Mensaje, ev: &Evento, fondo: Color32) {
    let d = disponer(ui, ev, rect.width());
    let p = ui.painter().clone();
    let x0 = rect.left() + PAD;
    let xt = x0 + ICONO + 12.0;

    // Zona clicable (todo menos los botones): abre los detalles.
    let y_fin_tarjeta = d.y_boton.map(|y| rect.top() + y).unwrap_or(rect.bottom());
    let zona = Rect::from_min_max(rect.min, pos2(rect.right(), y_fin_tarjeta));
    let resp = ui
        .interact(zona, ui.id().with(("evento-tarjeta", &m.id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        p.rect_filled(zona.shrink(1.0), 6.0, HOVER().gamma_multiply(0.25));
    }

    // Icono de calendario en un círculo verde oscuro.
    let c = pos2(x0 + ICONO / 2.0, rect.top() + 10.0 + ICONO / 2.0);
    p.circle_filled(c, ICONO / 2.0, verde_oscuro());
    iconos::evento(&p, c, 22.0, if ev.cancelado { GRIS() } else { VERDE() });

    // Nombre, fecha y ubicación.
    p.galley(pos2(xt, rect.top() + 10.0), d.nombre.clone(), TEXTO());
    p.galley(pos2(xt, rect.top() + d.y_fecha), d.fecha.clone(), GRIS());
    if let Some((g, top)) = &d.lugar {
        let alto = g.size().y;
        iconos::ubicacion(&p, pos2(xt + 6.0, rect.top() + top + alto / 2.0), 13.0, GRIS());
        p.galley(pos2(xt + 16.0, rect.top() + top), g.clone(), GRIS());
    }

    // "N personas asistirán" con mini avatares.
    let asis = ev.asistiran();
    let ya = rect.top() + d.y_asist + 10.0;
    let radio = 9.0;
    let mut xa = xt + radio;
    for (q, _, _) in asis.iter().take(3) {
        let jid = if q.is_empty() { yo } else { q.as_str() };
        let ca = pos2(xa, ya);
        p.circle_filled(ca, radio + 1.5, fondo);
        app.dibujar_avatar(ui, ca, radio, jid);
        xa += radio * 1.3;
    }
    let n_av = asis.len().min(3);
    let xtxt = if n_av == 0 { xt } else { xt + radio * 2.0 + (n_av - 1) as f32 * radio * 1.3 + 6.0 };
    let ga = una_linea(ui, &texto_asistiran(asis.len()), fuente(12.5), GRIS(), (rect.right() - PAD - xtxt).max(30.0));
    p.galley(pos2(xtxt, ya - ga.size().y / 2.0), ga, GRIS());

    if resp.clicked() {
        ui.ctx().data_mut(|dm| dm.insert_temp(id_panel(), Some((chat.to_string(), m.id.clone()))));
    }

    // Separador y botones.
    let Some(yb) = d.y_boton else { return };
    let yb = rect.top() + yb;
    p.hline(rect.left()..=rect.right(), yb, Stroke::new(1.0, DIVISOR()));
    let fila = Rect::from_min_max(pos2(rect.left(), yb), pos2(rect.right(), rect.top() + d.alto));
    if m.de_mi {
        let r = ui
            .interact(fila, ui.id().with(("evento-editar", &m.id)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.hovered() {
            p.rect_filled(fila.shrink(2.0), 6.0, HOVER().gamma_multiply(0.35));
        }
        let g = una_linea(ui, "Editar evento", negrita(14.0), VERDE(), fila.width());
        p.galley(fila.center() - g.size() / 2.0, g, VERDE());
        if r.clicked() {
            abrir_editar(chat, &m.id, ev);
        }
    } else {
        let mitad = fila.width() / 2.0;
        let opciones = [("Asistiré", ASISTIRE), ("No asistiré", NO_ASISTIRE)];
        for (k, (texto, tipo)) in opciones.iter().enumerate() {
            let r = Rect::from_min_size(pos2(fila.left() + mitad * k as f32, fila.top()), vec2(mitad, fila.height()));
            let resp = ui
                .interact(r, ui.id().with(("evento-responder", &m.id, k)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let elegido = ev.mi_respuesta.as_deref() == Some(*tipo);
            if elegido {
                p.rect_filled(r.shrink(3.0), 6.0, VERDE().gamma_multiply(0.15));
            } else if resp.hovered() {
                p.rect_filled(r.shrink(3.0), 6.0, HOVER().gamma_multiply(0.35));
            }
            let f = if elegido { negrita(14.0) } else { fuente(14.0) };
            let g = una_linea(ui, texto, f, VERDE(), mitad - 24.0);
            let mut pos = r.center() - g.size() / 2.0;
            if elegido {
                pos.x += 9.0;
                iconos::check(&p, pos2(pos.x - 11.0, r.center().y), 14.0, VERDE());
            }
            p.galley(pos, g, VERDE());
            if resp.clicked() && !elegido {
                app.enviar(Comando::ResponderEvento { chat: chat.to_string(), id: m.id.clone(), tipo: tipo.to_string() });
            }
        }
        p.vline(fila.center().x, (fila.top() + 8.0)..=(fila.bottom() - 8.0), Stroke::new(1.0, DIVISOR()));
    }
}

// ---------------------------------------------------------------------------
// Panel "Detalles del evento"
// ---------------------------------------------------------------------------

/// (jid para el avatar, nombre, hora de respuesta en segundos, es el creador).
type Persona = (String, String, i64, bool);

fn panel_detalles(app: &mut App, ctx: &egui::Context) {
    let Some(Some((chat, id))) = ctx.data(|dm| dm.get_temp::<Option<(String, String)>>(id_panel())) else { return };
    // Copiamos lo necesario y soltamos el candado antes de dibujar (dibujar_avatar usa `app`).
    let datos = {
        let e = app.estado.lock().unwrap();
        e.mensaje(&chat, &id).and_then(|m| m.evento.clone().map(|ev| (ev, m.de_mi, m.ts))).map(|(ev, de_mi, ts)| {
            let yo = e.datos.yo.clone();
            let persona = |q: &str| -> (String, String) {
                if q.is_empty() { (yo.clone(), "Tú".to_string()) } else { (q.to_string(), e.nombre_de(q)) }
            };
            let asis: Vec<Persona> = ev
                .asistiran()
                .into_iter()
                .map(|(q, t, creador)| {
                    let (jid, nombre) = persona(&q);
                    (jid, nombre, t.map(|x| x / 1000).unwrap_or(ts), creador)
                })
                .collect();
            let no: Vec<Persona> = ev
                .no_asistiran()
                .into_iter()
                .map(|(q, t)| {
                    let (jid, nombre) = persona(&q);
                    let creador = q == ev.creador;
                    (jid, nombre, t / 1000, creador)
                })
                .collect();
            (ev, de_mi, e.nombre_de(&chat), asis, no)
        })
    };
    let Some((ev, de_mi, nombre_chat, asis, no)) = datos else {
        ctx.data_mut(|dm| dm.remove::<Option<(String, String)>>(id_panel()));
        return;
    };

    let mut cerrar = super::capas::esc(ctx, super::capas::VISTA);
    let pantalla = ctx.content_rect();
    let ancho = 400.0_f32.min(pantalla.width() * 0.6).max(280.0);
    let mut editar = false;
    egui::Area::new(Id::new("evento-detalles-panel"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(pantalla.right() - ancho, pantalla.top()))
        .show(ctx, |ui| {
            let (marco, _) = ui.allocate_exact_size(vec2(ancho, pantalla.height()), Sense::click_and_drag());
            ui.painter().rect_filled(marco, 0.0, FONDO_RIEL());
            ui.painter().vline(marco.left(), marco.y_range(), Stroke::new(1.0, DIVISOR()));
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(marco));

            // Cabecera: ✕ + "Detalles del evento".
            let (rc, _) = ui.allocate_exact_size(vec2(ancho, 60.0), Sense::hover());
            let rx = Rect::from_center_size(pos2(rc.left() + 30.0, rc.center().y), vec2(36.0, 36.0));
            let resp_x = ui.interact(rx, Id::new("evento-detalles-cerrar"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp_x.hovered() {
                ui.painter().circle_filled(rx.center(), 18.0, HOVER());
            }
            iconos::cerrar(ui.painter(), rx.center(), 20.0, GRIS());
            if resp_x.clicked() {
                cerrar = true;
            }
            let gt = una_linea(&ui, "Detalles del evento", negrita(16.0), TEXTO(), ancho - 90.0);
            ui.painter().galley(pos2(rc.left() + 62.0, rc.center().y - gt.size().y / 2.0), gt, TEXTO());

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 8)).show(ui, |ui| {
                    let w = ancho - 48.0;
                    ui.set_width(w);
                    ui.spacing_mut().item_spacing = vec2(8.0, 10.0);

                    // Icono + nombre.
                    let gn = galley_nombre(ui, &ev, w - 60.0, 19.0);
                    let (r, _) = ui.allocate_exact_size(vec2(w, gn.size().y.max(ICONO)), Sense::hover());
                    let c = pos2(r.left() + ICONO / 2.0, r.top() + ICONO / 2.0);
                    ui.painter().circle_filled(c, ICONO / 2.0, verde_oscuro());
                    iconos::evento(ui.painter(), c, 22.0, if ev.cancelado { GRIS() } else { VERDE() });
                    ui.painter().galley(pos2(r.left() + ICONO + 14.0, r.top() + (r.height() - gn.size().y) / 2.0), gn, TEXTO());

                    if ev.cancelado {
                        ui.label(RichText::new("Evento cancelado").font(negrita(14.0)).color(ROJO()));
                    }
                    if !ev.descripcion.trim().is_empty() {
                        ui.label(RichText::new(&ev.descripcion).font(fuente(14.5)).color(TEXTO()));
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Creado para:").font(fuente(13.5)).color(GRIS()));
                        ui.label(RichText::new(&nombre_chat).font(negrita(13.5)).color(TEXTO()));
                    });
                    separador(ui, w);

                    // Fecha + "Añadir al calendario".
                    fila_icono(ui, w, iconos::reloj, |ui| {
                        ui.label(RichText::new(eventos::rango(&ev)).font(fuente(14.5)).color(TEXTO()));
                        if enlace(ui, "Añadir al calendario") {
                            match eventos::anadir_al_calendario(&id, &ev) {
                                Ok(ruta) => crate::estado::avisar_global(format!("Evento guardado en {}", ruta.display())),
                                Err(e) => crate::estado::avisar_global(e),
                            }
                        }
                    });
                    // Ubicación + "Ver en Maps".
                    if let Some(u) = ev.ubicacion.as_deref().filter(|u| !u.trim().is_empty()) {
                        fila_icono(ui, w, iconos::ubicacion, |ui| {
                            ui.label(RichText::new(u).font(fuente(14.5)).color(TEXTO()));
                            if enlace(ui, "Ver en Maps") {
                                eventos::ver_en_maps(u);
                            }
                        });
                    }
                    // Enlace de llamada.
                    if let Some(l) = ev.enlace_llamada.as_deref() {
                        fila_icono(ui, w, iconos::videollamada, |ui| {
                            ui.label(RichText::new("Enlace de llamada de WhatsApp").font(fuente(14.5)).color(TEXTO()));
                            if enlace(ui, l) {
                                let _ = open::that_detached(l);
                            }
                        });
                    }
                    separador(ui, w);

                    // "N persona respondió" + "Editar evento".
                    let n = ev.total_respondieron();
                    let t = if n == 1 { "1 persona respondió".to_string() } else { format!("{n} personas respondieron") };
                    ui.label(RichText::new(t).font(fuente(13.5)).color(GRIS()));
                    if de_mi && !ev.cancelado {
                        let b = egui::Button::new(RichText::new("Editar evento").font(negrita(14.0)).color(VERDE()))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::new(1.0, DIVISOR()))
                            .corner_radius(18)
                            .min_size(vec2(w, 36.0));
                        if ui.add(b).clicked() {
                            editar = true;
                        }
                    }

                    // Listas.
                    lista(app, ui, w, &format!("Asistirá ({})", asis.len()), &asis);
                    if !no.is_empty() {
                        lista(app, ui, w, &format!("No asistirá ({})", no.len()), &no);
                    }
                });
            });
        });
    if editar {
        abrir_editar(&chat, &id, &ev);
    }
    if cerrar {
        ctx.data_mut(|dm| dm.remove::<Option<(String, String)>>(id_panel()));
    }
}

fn separador(ui: &mut Ui, w: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, DIVISOR()));
}

/// Texto verde clicable. Devuelve true si se pulsó.
fn enlace(ui: &mut Ui, texto: &str) -> bool {
    ui.add(egui::Label::new(RichText::new(texto).font(fuente(14.0)).color(VERDE())).sense(Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Fila con un icono a la izquierda y contenido vertical a la derecha.
fn fila_icono(ui: &mut Ui, w: f32, icono: fn(&egui::Painter, Pos2, f32, Color32), contenido: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(28.0, 22.0), Sense::hover());
        icono(ui.painter(), r.center(), 18.0, GRIS());
        ui.vertical(|ui| {
            ui.set_width(w - 40.0);
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            contenido(ui);
        });
    });
}

fn lista(app: &mut App, ui: &mut Ui, w: f32, titulo: &str, personas: &[Persona]) {
    ui.add_space(4.0);
    ui.label(RichText::new(titulo).font(negrita(14.5)).color(TEXTO()));
    for (jid, nombre, ts, creador) in personas {
        let (r, _) = ui.allocate_exact_size(vec2(w, 52.0), Sense::hover());
        let c = pos2(r.left() + 20.0, r.center().y);
        app.dibujar_avatar(ui, c, 20.0, jid);
        let mut ancho_nombre = w - 60.0;
        if *creador {
            let ge = una_linea(ui, "Creador del evento", fuente(12.0), GRIS(), 140.0);
            let re = Rect::from_min_size(pos2(r.right() - ge.size().x - 14.0, r.center().y - ge.size().y / 2.0 - 3.0), ge.size() + vec2(14.0, 6.0));
            ui.painter().rect_filled(re, 10.0, CAMPO());
            ui.painter().galley(re.min + vec2(7.0, 3.0), ge, GRIS());
            ancho_nombre -= re.width() + 8.0;
        }
        let gn = una_linea(ui, nombre, fuente(15.0), TEXTO(), ancho_nombre);
        let gh = una_linea(ui, &fecha_larga(*ts), fuente(12.5), GRIS(), ancho_nombre);
        let alto = gn.size().y + 2.0 + gh.size().y;
        let y0 = r.center().y - alto / 2.0;
        let yh = y0 + gn.size().y + 2.0;
        ui.painter().galley(pos2(r.left() + 52.0, y0), gn, TEXTO());
        ui.painter().galley(pos2(r.left() + 52.0, yh), gh, GRIS());
    }
}

// ---------------------------------------------------------------------------
// Diálogo "Crea un evento" / "Edita el evento"
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Selector {
    Ninguno,
    FechaInicio,
    HoraInicio,
    FechaFin,
    HoraFin,
}

#[derive(Clone)]
struct Formulario {
    chat: String,
    /// Id del evento que se edita (None = crear).
    editando: Option<String>,
    nombre: String,
    descripcion: String,
    inicio: NaiveDateTime,
    con_fin: bool,
    fin: NaiveDateTime,
    ubicacion: String,
    llamada: bool,
    selector: Selector,
    /// Primer día del mes que muestra el calendario.
    mes: NaiveDate,
    emojis: bool,
    confirmar_cancelar: bool,
    error: String,
}

static FORM: Mutex<Option<Formulario>> = Mutex::new(None);

fn local(ts: i64) -> NaiveDateTime {
    super::fecha_local(ts).map(|t| t.naive_local()).unwrap_or_else(|| chrono::Local::now().naive_local())
}

fn a_ts(n: NaiveDateTime) -> Option<i64> {
    n.and_local_timezone(chrono::Local).earliest().map(|t| t.timestamp())
}

fn primero_del_mes(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

/// Abre "Crea un evento" para `chat`.
pub fn abrir_crear(chat: &str) {
    // Por defecto: la próxima hora en punto.
    let ahora = chrono::Local::now().naive_local();
    let inicio = ahora
        .date()
        .and_hms_opt(ahora.hour(), 0, 0)
        .map(|t| t + chrono::Duration::hours(1))
        .unwrap_or(ahora);
    *FORM.lock().unwrap() = Some(Formulario {
        chat: chat.to_string(),
        editando: None,
        nombre: String::new(),
        descripcion: String::new(),
        inicio,
        con_fin: false,
        fin: inicio + chrono::Duration::hours(1),
        ubicacion: String::new(),
        llamada: false,
        selector: Selector::Ninguno,
        mes: primero_del_mes(inicio.date()),
        emojis: false,
        confirmar_cancelar: false,
        error: String::new(),
    });
}

/// Abre "Edita el evento" con los datos de `ev`.
pub fn abrir_editar(chat: &str, id: &str, ev: &Evento) {
    let inicio = local(ev.inicio);
    *FORM.lock().unwrap() = Some(Formulario {
        chat: chat.to_string(),
        editando: Some(id.to_string()),
        nombre: ev.nombre.clone(),
        descripcion: ev.descripcion.clone(),
        inicio,
        con_fin: ev.fin.is_some(),
        fin: ev.fin.map(local).unwrap_or(inicio + chrono::Duration::hours(1)),
        ubicacion: ev.ubicacion.clone().unwrap_or_default(),
        llamada: ev.enlace_llamada.is_some(),
        selector: Selector::Ninguno,
        mes: primero_del_mes(inicio.date()),
        emojis: false,
        confirmar_cancelar: false,
        error: String::new(),
    });
}

/// Panel de detalles + diálogo (llamar cada cuadro).
pub fn dibujar(app: &mut App, ctx: &egui::Context) {
    panel_detalles(app, ctx);
    dialogo(app, ctx);
}

/// "14 de diciembre de 2026".
fn texto_fecha(d: NaiveDate) -> String {
    format!("{} de {} de {}", d.day(), eventos::MESES[d.month0() as usize], d.year())
}

/// "07:30 p.m."
fn texto_hora(t: NaiveTime) -> String {
    let (pm, h) = t.hour12();
    format!("{:02}:{:02} {}", h, t.minute(), if pm { "p.m." } else { "a.m." })
}

/// Caja con fondo de campo.
fn caja<R>(ui: &mut Ui, contenido: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CAMPO())
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, contenido)
        .inner
}

/// Campo que abre un selector: texto a la izquierda e icono a la derecha.
fn campo_selector(ui: &mut Ui, id: Id, ancho: f32, texto: &str, icono: fn(&egui::Painter, Pos2, f32, Color32), activo: bool) -> egui::Response {
    let (r, _) = ui.allocate_exact_size(vec2(ancho, 40.0), Sense::hover());
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().rect_filled(r, 8.0, CAMPO());
    if activo {
        ui.painter().rect_stroke(r, 8.0, Stroke::new(1.5, VERDE()), egui::StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_stroke(r, 8.0, Stroke::new(1.0, DIVISOR()), egui::StrokeKind::Inside);
    }
    let g = una_linea(ui, texto, fuente(14.5), TEXTO(), ancho - 44.0);
    ui.painter().galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, TEXTO());
    icono(ui.painter(), pos2(r.right() - 18.0, r.center().y), 18.0, GRIS());
    resp
}

/// Interruptor redondo (como el de WhatsApp). Devuelve true si cambió.
fn interruptor(ui: &mut Ui, id: Id, on: &mut bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::hover());
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool(id, *on);
    let fondo = if *on { VERDE() } else { super::GRIS_ICONO().gamma_multiply(0.6) };
    ui.painter().rect_filled(r, 11.0, fondo);
    let x = egui::lerp((r.left() + 11.0)..=(r.right() - 11.0), t);
    ui.painter().circle_filled(pos2(x, r.center().y), 8.0, if *on { SOBRE_ACENTO() } else { TEXTO() });
    resp.clicked()
}

/// Calendario de un mes. Devuelve true si se eligió un día.
fn calendario(ui: &mut Ui, fecha: &mut NaiveDate, mes: &mut NaiveDate, minimo: Option<NaiveDate>, ancho: f32) -> bool {
    let mut elegido = false;
    let celda = (ancho / 7.0).floor();
    // Cabecera: ‹ diciembre de 2026 ›
    let (rc, _) = ui.allocate_exact_size(vec2(ancho, 30.0), Sense::hover());
    let titulo = format!("{} de {}", eventos::MESES[mes.month0() as usize], mes.year());
    let g = una_linea(ui, &titulo, negrita(14.5), TEXTO(), ancho - 80.0);
    ui.painter().galley(rc.center() - g.size() / 2.0, g, TEXTO());
    for (k, signo) in [(-1i32, "‹"), (1, "›")] {
        let c = if k < 0 { pos2(rc.left() + 16.0, rc.center().y) } else { pos2(rc.right() - 16.0, rc.center().y) };
        let r = Rect::from_center_size(c, vec2(28.0, 28.0));
        let resp = ui.interact(r, ui.id().with(("cal-mes", k)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.hovered() {
            ui.painter().circle_filled(c, 14.0, HOVER());
        }
        let gs = una_linea(ui, signo, negrita(18.0), GRIS(), 30.0);
        ui.painter().galley(c - gs.size() / 2.0, gs, GRIS());
        if resp.clicked() {
            let nuevo = if k < 0 { mes.checked_sub_months(chrono::Months::new(1)) } else { mes.checked_add_months(chrono::Months::new(1)) };
            if let Some(n) = nuevo {
                *mes = n;
            }
        }
    }
    // Días de la semana.
    let (rd, _) = ui.allocate_exact_size(vec2(celda * 7.0, 22.0), Sense::hover());
    for (i, d) in ["L", "M", "X", "J", "V", "S", "D"].iter().enumerate() {
        let c = pos2(rd.left() + celda * (i as f32 + 0.5), rd.center().y);
        let g = una_linea(ui, d, fuente(12.5), GRIS(), celda);
        ui.painter().galley(c - g.size() / 2.0, g, GRIS());
    }
    // Rejilla.
    let desfase = mes.weekday().num_days_from_monday() as i64;
    let dias = mes
        .checked_add_months(chrono::Months::new(1))
        .map(|s| (s - *mes).num_days())
        .unwrap_or(30);
    let filas = ((desfase + dias + 6) / 7) as usize;
    let (rg, _) = ui.allocate_exact_size(vec2(celda * 7.0, 34.0 * filas as f32), Sense::hover());
    let hoy = chrono::Local::now().date_naive();
    for n in 0..dias {
        let Some(dia) = mes.checked_add_signed(chrono::Duration::days(n)) else { continue };
        let pos = desfase + n;
        let (f, c) = ((pos / 7) as f32, (pos % 7) as f32);
        let centro = pos2(rg.left() + celda * (c + 0.5), rg.top() + 34.0 * (f + 0.5));
        let r = Rect::from_center_size(centro, vec2(32.0, 32.0));
        let habilitado = minimo.is_none_or(|m| dia >= m);
        let resp = ui.interact(r, ui.id().with(("cal-dia", dia)), if habilitado { Sense::click() } else { Sense::hover() });
        let sel = dia == *fecha;
        if sel {
            ui.painter().circle_filled(centro, 15.0, VERDE());
        } else if habilitado && resp.hovered() {
            ui.painter().circle_filled(centro, 15.0, HOVER());
        } else if dia == hoy {
            ui.painter().circle_stroke(centro, 14.0, Stroke::new(1.0, VERDE()));
        }
        let color = if sel {
            SOBRE_ACENTO()
        } else if habilitado {
            TEXTO()
        } else {
            GRIS().gamma_multiply(0.5)
        };
        let g = una_linea(ui, &dia.day().to_string(), fuente(13.5), color, celda);
        ui.painter().galley(centro - g.size() / 2.0, g, color);
        if habilitado && resp.clicked() {
            *fecha = dia;
            elegido = true;
        }
    }
    elegido
}

/// Selector de hora (1-12), minutos y a.m./p.m. Devuelve true al pulsar "Listo".
fn selector_hora(ui: &mut Ui, id: Id, hora: &mut NaiveTime) -> bool {
    let (pm0, h12) = hora.hour12();
    let mut h = h12 as i32;
    let mut mi = hora.minute() as i32;
    let mut pm = pm0;
    let mut listo = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Hora").font(fuente(13.5)).color(GRIS()));
        ui.add(egui::DragValue::new(&mut h).range(1..=12).speed(0.1).custom_formatter(|n, _| format!("{:02}", n as i32)));
        ui.label(RichText::new(":").font(negrita(15.0)).color(TEXTO()));
        ui.add(egui::DragValue::new(&mut mi).range(0..=59).speed(0.2).custom_formatter(|n, _| format!("{:02}", n as i32)));
        if ui.selectable_label(!pm, RichText::new("a.m.").font(fuente(14.0))).clicked() {
            pm = false;
        }
        if ui.selectable_label(pm, RichText::new("p.m.").font(fuente(14.0))).clicked() {
            pm = true;
        }
    });
    // Atajos de minutos y "Listo".
    ui.horizontal(|ui| {
        for m in [0, 15, 30, 45] {
            if ui.selectable_label(mi == m, RichText::new(format!(":{m:02}")).font(fuente(13.5))).clicked() {
                mi = m;
            }
        }
        ui.add_space(8.0);
        if ui
            .add(egui::Button::new(RichText::new("Listo").font(negrita(13.5)).color(SOBRE_ACENTO())).fill(VERDE()).corner_radius(14))
            .clicked()
        {
            listo = true;
        }
    });
    let h24 = (h.clamp(1, 12) % 12) + if pm { 12 } else { 0 };
    if let Some(t) = NaiveTime::from_hms_opt(h24 as u32, mi.clamp(0, 59) as u32, 0) {
        *hora = t;
    }
    let _ = id;
    listo
}

/// Fila de fecha + hora con sus selectores desplegables.
fn fila_fecha_hora(ui: &mut Ui, f: &mut Formulario, ancho: f32, fin: bool) {
    let (sel_fecha, sel_hora) = if fin { (Selector::FechaFin, Selector::HoraFin) } else { (Selector::FechaInicio, Selector::HoraInicio) };
    let valor = if fin { f.fin } else { f.inicio };
    let w_fecha = (ancho - 10.0) * 0.58;
    let w_hora = ancho - 10.0 - w_fecha;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let rf = campo_selector(ui, Id::new(("ev-fecha", fin)), w_fecha, &texto_fecha(valor.date()), iconos::evento, f.selector == sel_fecha);
        let rh = campo_selector(ui, Id::new(("ev-hora", fin)), w_hora, &texto_hora(valor.time()), iconos::reloj, f.selector == sel_hora);
        if rf.clicked() {
            f.selector = if f.selector == sel_fecha { Selector::Ninguno } else { sel_fecha };
            f.mes = primero_del_mes(valor.date());
        }
        if rh.clicked() {
            f.selector = if f.selector == sel_hora { Selector::Ninguno } else { sel_hora };
        }
    });
    if f.selector == sel_fecha {
        let mut d = valor.date();
        let hoy = chrono::Local::now().date_naive();
        let minimo = if fin { Some(f.inicio.date()) } else if f.editando.is_none() { Some(hoy) } else { None };
        let mut mes = f.mes;
        let elegido = caja(ui, |ui| calendario(ui, &mut d, &mut mes, minimo, ancho - 20.0));
        f.mes = mes;
        if elegido {
            let nuevo = d.and_time(valor.time());
            if fin { f.fin = nuevo } else { mover_inicio(f, nuevo) }
            f.selector = Selector::Ninguno;
        }
    } else if f.selector == sel_hora {
        let mut t = valor.time();
        let listo = caja(ui, |ui| selector_hora(ui, Id::new(("ev-sel-hora", fin)), &mut t));
        let nuevo = valor.date().and_time(t);
        if nuevo != valor {
            if fin { f.fin = nuevo } else { mover_inicio(f, nuevo) }
        }
        if listo {
            f.selector = Selector::Ninguno;
        }
    }
}

/// Cambia el inicio y arrastra el fin para conservar la duración.
fn mover_inicio(f: &mut Formulario, nuevo: NaiveDateTime) {
    let duracion = f.fin - f.inicio;
    f.inicio = nuevo;
    if f.fin <= f.inicio || f.con_fin {
        f.fin = nuevo + if duracion > chrono::Duration::zero() { duracion } else { chrono::Duration::hours(1) };
    }
}

fn dialogo(app: &mut App, ctx: &egui::Context) {
    let Some(mut f) = FORM.lock().unwrap().clone() else { return };
    let mut cerrar = super::capas::esc(ctx, super::capas::DIALOGO);
    let pantalla = ctx.content_rect();
    egui::Area::new(Id::new("evento-dialogo-fondo")).order(egui::Order::Foreground).fixed_pos(pantalla.min).show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(pantalla.size(), Sense::click());
        ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(150));
        if resp.clicked() {
            cerrar = true;
        }
    });
    let ancho = 480.0_f32.min(pantalla.width() - 40.0);
    let alto_max = (pantalla.height() - 60.0).max(200.0);
    let mut enviar = false;
    let mut cancelar_evento = false;
    let editando = f.editando.is_some();
    egui::Area::new(Id::new("evento-dialogo"))
        .order(egui::Order::Tooltip)
        .pivot(egui::Align2::CENTER_CENTER)
        .fixed_pos(pantalla.center())
        .show(ctx, |ui| {
            egui::Frame::new().fill(FONDO_RIEL()).corner_radius(16).inner_margin(egui::Margin::same(20)).show(ui, |ui| {
                let w = ancho - 40.0;
                ui.set_width(w);
                ui.spacing_mut().item_spacing = vec2(8.0, 10.0);

                // Cabecera: ✕ + título.
                let (rc, _) = ui.allocate_exact_size(vec2(w, 32.0), Sense::hover());
                let rx = Rect::from_center_size(pos2(rc.left() + 14.0, rc.center().y), vec2(30.0, 30.0));
                let resp_x = ui.interact(rx, Id::new("evento-dialogo-cerrar"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp_x.hovered() {
                    ui.painter().circle_filled(rx.center(), 15.0, HOVER());
                }
                iconos::cerrar(ui.painter(), rx.center(), 18.0, GRIS());
                if resp_x.clicked() {
                    cerrar = true;
                }
                let titulo = if editando { "Edita el evento" } else { "Crea un evento" };
                let gt = una_linea(ui, titulo, negrita(18.0), TEXTO(), w - 50.0);
                ui.painter().galley(pos2(rc.left() + 40.0, rc.center().y - gt.size().y / 2.0), gt, TEXTO());

                egui::ScrollArea::vertical().max_height(alto_max - 150.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.set_width(w);
                    // Nombre + botón de emojis.
                    caja(ui, |ui| {
                        ui.horizontal(|ui| {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut f.nombre)
                                    .hint_text("Nombre del evento")
                                    .font(fuente(15.0))
                                    .frame(egui::Frame::NONE)
                                    .desired_width(w - 60.0)
                                    .char_limit(256),
                            );
                            // Al abrir, el cursor va al nombre (si nada más tiene el foco).
                            if f.nombre.is_empty() && f.editando.is_none() && ui.ctx().memory(|m| m.focused().is_none()) {
                                resp.request_focus();
                            }
                            let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                            let re = ui.interact(r, Id::new("evento-emojis"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                            if re.hovered() {
                                ui.painter().circle_filled(r.center(), 13.0, HOVER());
                            }
                            iconos::emoji(ui.painter(), r.center(), 20.0, if f.emojis { VERDE() } else { GRIS() });
                            if re.clicked() {
                                f.emojis = !f.emojis;
                            }
                        });
                    });
                    if f.emojis {
                        caja(ui, |ui| {
                            egui::ScrollArea::vertical().id_salt("evento-emojis-lista").max_height(140.0).show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                                    let lista = super::emojis::CATEGORIAS.iter().flat_map(|(_, v)| v.iter()).take(160);
                                    for e in lista {
                                        if ui.add(egui::Label::new(RichText::new(*e).font(fuente(22.0))).sense(Sense::click())).clicked() {
                                            f.nombre.push_str(e);
                                        }
                                    }
                                });
                            });
                        });
                    }
                    // Descripción.
                    caja(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut f.descripcion)
                                .hint_text("Descripción (opcional)")
                                .font(fuente(14.5))
                                .frame(egui::Frame::NONE)
                                .desired_rows(2)
                                .desired_width(w - 20.0),
                        );
                    });

                    // Fecha y hora de inicio.
                    ui.label(RichText::new("Fecha y hora de inicio").font(fuente(13.0)).color(GRIS()));
                    fila_fecha_hora(ui, &mut f, w, false);

                    // Fecha de finalización.
                    if f.con_fin {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Fecha y hora de finalización").font(fuente(13.0)).color(GRIS()));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if enlace(ui, "Quitar") {
                                    f.con_fin = false;
                                    if matches!(f.selector, Selector::FechaFin | Selector::HoraFin) {
                                        f.selector = Selector::Ninguno;
                                    }
                                }
                            });
                        });
                        if f.con_fin {
                            fila_fecha_hora(ui, &mut f, w, true);
                        }
                    } else if enlace(ui, "+ Añadir fecha de finalización") {
                        f.con_fin = true;
                        if f.fin <= f.inicio {
                            f.fin = f.inicio + chrono::Duration::hours(1);
                        }
                    }

                    // Ubicación.
                    caja(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(20.0, 24.0), Sense::hover());
                            iconos::ubicacion(ui.painter(), r.center(), 18.0, GRIS());
                            ui.add(
                                egui::TextEdit::singleline(&mut f.ubicacion)
                                    .hint_text("Ubicación (opcional)")
                                    .font(fuente(14.5))
                                    .frame(egui::Frame::NONE)
                                    .desired_width(w - 50.0),
                            );
                        });
                    });

                    // Enlace de llamada de WhatsApp.
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(20.0, 24.0), Sense::hover());
                        iconos::videollamada(ui.painter(), r.center(), 18.0, GRIS());
                        ui.label(RichText::new("Enlace de llamada de WhatsApp").font(fuente(14.5)).color(TEXTO()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            interruptor(ui, Id::new("evento-llamada"), &mut f.llamada);
                        });
                    });

                    // Edición: aviso y "Cancelar evento".
                    if editando {
                        ui.label(RichText::new("Los participantes recibirán una notificación sobre la actualización del evento.").font(fuente(12.5)).color(GRIS()));
                        if f.confirmar_cancelar {
                            ui.label(RichText::new("¿Cancelar el evento? Los participantes verán que se canceló.").font(fuente(13.5)).color(TEXTO()));
                            ui.horizontal(|ui| {
                                if ui.add(egui::Button::new(RichText::new("Sí, cancelar evento").font(negrita(14.0)).color(Color32::WHITE)).fill(ROJO()).corner_radius(18)).clicked() {
                                    cancelar_evento = true;
                                }
                                if ui.button("No").clicked() {
                                    f.confirmar_cancelar = false;
                                }
                            });
                        } else if ui
                            .add(egui::Button::new(RichText::new("Cancelar evento").font(negrita(14.0)).color(ROJO())).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0, ROJO())).corner_radius(18))
                            .clicked()
                        {
                            f.confirmar_cancelar = true;
                        }
                    }
                    if !f.error.is_empty() {
                        ui.label(RichText::new(&f.error).font(fuente(13.0)).color(ROJO()));
                    }
                });

                // Botón verde redondo de enviar (abajo a la derecha).
                let (rb, _) = ui.allocate_exact_size(vec2(w, 56.0), Sense::hover());
                let c = pos2(rb.right() - 28.0, rb.center().y);
                let activo = !f.nombre.trim().is_empty();
                let rr = Rect::from_center_size(c, vec2(52.0, 52.0));
                let resp = ui.interact(rr, Id::new("evento-enviar"), if activo { Sense::click() } else { Sense::hover() });
                let resp = if activo { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
                let fondo = if !activo {
                    super::GRIS_ICONO().gamma_multiply(0.5)
                } else if resp.hovered() {
                    VERDE().gamma_multiply(0.85)
                } else {
                    VERDE()
                };
                ui.painter().circle_filled(c, 26.0, fondo);
                iconos::enviar(ui.painter(), c, 24.0, SOBRE_ACENTO());
                if activo && resp.clicked() {
                    enviar = true;
                }
            });
        });

    if enviar {
        match parametros(&f) {
            Ok(params) => {
                match f.editando.clone() {
                    Some(id) => app.enviar(Comando::EditarEvento { chat: f.chat.clone(), id, params }),
                    None => app.enviar(Comando::CrearEvento { chat: f.chat.clone(), params }),
                }
                cerrar = true;
            }
            Err(e) => f.error = e,
        }
    }
    if cancelar_evento {
        if let Some(id) = f.editando.clone() {
            app.enviar(Comando::CancelarEvento { chat: f.chat.clone(), id });
        }
        cerrar = true;
    }
    // Escape con un selector abierto solo cierra el selector.
    if cerrar && f.selector != Selector::Ninguno && ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !enviar {
        f.selector = Selector::Ninguno;
        cerrar = false;
    }
    let mut g = FORM.lock().unwrap();
    *g = if cerrar { None } else { Some(f) };
}

/// Valida el formulario y arma los parámetros.
fn parametros(f: &Formulario) -> Result<Parametros, String> {
    let nombre = f.nombre.trim();
    if nombre.is_empty() {
        return Err("Escribe el nombre del evento.".into());
    }
    let inicio = a_ts(f.inicio).ok_or("La fecha de inicio no es válida.")?;
    if f.editando.is_none() && inicio < chrono::Utc::now().timestamp() - 60 {
        return Err("La fecha y hora de inicio ya pasaron.".into());
    }
    let fin = if f.con_fin {
        let fin = a_ts(f.fin).ok_or("La fecha de finalización no es válida.")?;
        if fin <= inicio {
            return Err("La finalización debe ser después del inicio.".into());
        }
        Some(fin)
    } else {
        None
    };
    Ok(Parametros {
        nombre: nombre.to_string(),
        descripcion: f.descripcion.trim().to_string(),
        inicio,
        fin,
        ubicacion: f.ubicacion.trim().to_string(),
        llamada: f.llamada,
    })
}
