//! Encuesta dentro de la burbuja (como WhatsApp Web): pregunta en negrita,
//! "Selecciona una opción" / "Selecciona una o más opciones", cada opción con su
//! círculo, texto, avatares de quién votó, número de votos y barra verde; abajo
//! "Ver votos" abre la ventana con los votantes de cada opción.
//!
//! Uso desde conversacion.rs: `medir` (alto y posición de la hora) y `pintar`.
//! Cada cuadro hay que llamar a `ventana_votos` (mod.rs) para la ventana "Ver votos".

use std::sync::Arc;

use egui::{Color32, Galley, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::{App, DIVISOR, FONDO_RIEL, GRIS, HOVER, SOBRE_ACENTO, TEXTO, VERDE, fuente, iconos, negrita, una_linea};
use crate::conexion::Comando;
use crate::encuestas::Encuesta;
use crate::estado::Mensaje;

/// Margen interior a izquierda y derecha.
const PAD: f32 = 8.0;
/// Diámetro del círculo de cada opción.
const CIRCULO: f32 = 20.0;
/// Espacio a la derecha de cada opción para avatares + número de votos.
const DERECHA: f32 = 64.0;
/// Fila de la hora (la pinta conversacion.rs) y botón "Ver votos".
const ALTO_HORA: f32 = 22.0;
const ALTO_VER: f32 = 40.0;
/// Ancho máximo del bloque de la encuesta.
pub const ANCHO_MAX: f32 = 360.0;

/// Clave en la memoria de egui de la encuesta cuyos votos se están viendo: (chat, id).
fn id_ventana() -> Id {
    Id::new("encuesta-ver-votos")
}

struct Disposicion {
    pregunta: Arc<Galley>,
    subtitulo_y: f32,
    /// (texto de la opción, arriba de la fila, alto de la fila de texto).
    filas: Vec<(Arc<Galley>, f32, f32)>,
    y_hora: f32,
    y_ver: f32,
    alto: f32,
}

fn disponer(ui: &Ui, enc: &Encuesta, ancho: f32) -> Disposicion {
    let p = ui.painter();
    let pregunta = p.layout(enc.pregunta.clone(), negrita(15.0), TEXTO(), (ancho - PAD * 2.0).max(40.0));
    let mut y = 8.0 + pregunta.size().y + 4.0;
    let subtitulo_y = y;
    y += 18.0 + 10.0;
    let ancho_texto = (ancho - PAD * 2.0 - CIRCULO - 10.0 - DERECHA).max(40.0);
    let mut filas = Vec::new();
    for o in &enc.opciones {
        let g = p.layout(o.clone(), fuente(14.5), TEXTO(), ancho_texto);
        let h = g.size().y.max(CIRCULO);
        filas.push((g, y, h));
        // texto + separación + barra (6) + espacio hasta la siguiente.
        y += h + 6.0 + 6.0 + 12.0;
    }
    let y_hora = y + ALTO_HORA - 4.0;
    y += ALTO_HORA;
    let y_ver = y;
    Disposicion { pregunta, subtitulo_y, filas, y_hora, y_ver, alto: y + ALTO_VER }
}

/// Ancho del bloque para una burbuja de ancho máximo `max_b`.
pub fn ancho(max_b: f32) -> f32 {
    max_b.min(ANCHO_MAX)
}

/// Alto del bloque y `y` (relativa a su borde superior) de la línea base de la hora,
/// que conversacion.rs pinta abajo a la derecha, justo encima de "Ver votos".
pub fn medir(ui: &Ui, enc: &Encuesta, ancho: f32) -> (f32, f32) {
    let d = disponer(ui, enc, ancho);
    (d.alto, d.y_hora)
}

/// Alto del bloque (atajo de `medir`).
pub fn alto(ui: &Ui, enc: &Encuesta, ancho: f32) -> f32 {
    medir(ui, enc, ancho).0
}

/// Pinta la encuesta en `rect` (el bloque dentro de la burbuja). `chat` = id del chat,
/// `yo` = mi jid (para mi avatar), `fondo` = color de la burbuja (borde de los avatares).
#[allow(clippy::too_many_arguments)]
pub fn pintar(app: &mut App, ui: &mut Ui, rect: Rect, chat: &str, yo: &str, m: &Mensaje, enc: &Encuesta, fondo: Color32) {
    let d = disponer(ui, enc, rect.width());
    let p = ui.painter().clone();
    let x0 = rect.left() + PAD;
    let x1 = rect.right() - PAD;

    // Pregunta.
    p.galley(pos2(x0, rect.top() + 8.0), d.pregunta.clone(), TEXTO());

    // "Selecciona una opción" con su icono.
    let ys = rect.top() + d.subtitulo_y + 9.0;
    if enc.seleccion_multiple {
        iconos::doble_check(&p, pos2(x0 + 7.0, ys), 15.0, GRIS());
    } else {
        iconos::check(&p, pos2(x0 + 6.0, ys), 14.0, GRIS());
    }
    let sub = if enc.seleccion_multiple { "Selecciona una o más opciones" } else { "Selecciona una opción" };
    let g = una_linea(ui, sub, fuente(12.5), GRIS(), x1 - x0 - 20.0);
    p.galley(pos2(x0 + 18.0, ys - g.size().y / 2.0), g, GRIS());

    let total = enc.total_votantes();
    let mut nueva: Option<Vec<String>> = None;

    for (i, (opcion, (g, top, h))) in enc.opciones.iter().zip(d.filas.iter()).enumerate() {
        let top = rect.top() + top;
        let votantes = enc.votantes_de(opcion);
        let marcada = enc.mi_seleccion.iter().any(|o| o == opcion);

        // Toda la fila es clicable.
        let fila = Rect::from_min_max(pos2(rect.left() + 2.0, top - 4.0), pos2(rect.right() - 2.0, top + h + 16.0));
        let resp = ui
            .interact(fila, ui.id().with(("encuesta-opcion", &m.id, i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.hovered() {
            p.rect_filled(fila, 6.0, HOVER().gamma_multiply(0.35));
        }

        // Círculo (vacío o verde con ✓).
        let c = pos2(x0 + CIRCULO / 2.0, top + CIRCULO / 2.0);
        if marcada {
            p.circle_filled(c, CIRCULO / 2.0, VERDE());
            iconos::check(&p, c, 14.0, SOBRE_ACENTO());
        } else {
            p.circle_stroke(c, CIRCULO / 2.0 - 1.0, Stroke::new(1.6, GRIS()));
        }

        // Texto de la opción.
        let xt = x0 + CIRCULO + 10.0;
        let dy = if g.size().y < CIRCULO { (CIRCULO - g.size().y) / 2.0 } else { 0.0 };
        p.galley(pos2(xt, top + dy), g.clone(), TEXTO());

        // Número de votos (derecha) y avatares de los últimos votantes.
        let n = votantes.len();
        let gn = una_linea(ui, &n.to_string(), fuente(13.0), GRIS(), 40.0);
        let xn = x1 - gn.size().x;
        p.galley(pos2(xn, top + (CIRCULO - gn.size().y) / 2.0), gn, GRIS());
        let radio = 8.5;
        let mut xa = xn - 6.0 - radio;
        for v in votantes.iter().rev().take(3) {
            let jid = if v.is_empty() { yo } else { v.as_str() };
            let ca = pos2(xa, top + CIRCULO / 2.0);
            p.circle_filled(ca, radio + 1.5, fondo);
            app.dibujar_avatar(ui, ca, radio, jid);
            xa -= radio * 1.3;
        }

        // Barra de progreso.
        let yb = top + h + 6.0;
        let barra = Rect::from_min_max(pos2(xt, yb), pos2(x1, yb + 6.0));
        p.rect_filled(barra, 3.0, DIVISOR());
        if total > 0 && n > 0 {
            let w = barra.width() * (n as f32 / total as f32).clamp(0.0, 1.0);
            p.rect_filled(Rect::from_min_size(barra.min, vec2(w.max(6.0), 6.0)), 3.0, VERDE());
        }

        if resp.clicked() {
            let mut sel = enc.mi_seleccion.clone();
            if enc.seleccion_multiple {
                if marcada {
                    sel.retain(|o| o != opcion);
                } else {
                    sel.push(opcion.clone());
                }
            } else if marcada {
                sel.clear();
            } else {
                sel = vec![opcion.clone()];
            }
            // En el orden de la encuesta.
            sel = enc.opciones.iter().filter(|o| sel.contains(o)).cloned().collect();
            nueva = Some(sel);
        }
    }

    // Separador y "Ver votos".
    let yv = rect.top() + d.y_ver;
    p.hline(rect.left()..=rect.right(), yv, Stroke::new(1.0, DIVISOR()));
    let rv = Rect::from_min_max(pos2(rect.left(), yv), pos2(rect.right(), rect.top() + d.alto));
    let activo = total > 0;
    let rver = ui.interact(rv, ui.id().with(("encuesta-ver", &m.id)), if activo { Sense::click() } else { Sense::hover() });
    let rver = if activo { rver.on_hover_cursor(egui::CursorIcon::PointingHand) } else { rver };
    if activo && rver.hovered() {
        p.rect_filled(rv.shrink(2.0), 6.0, HOVER().gamma_multiply(0.35));
    }
    let gv = una_linea(ui, "Ver votos", negrita(14.0), if activo { VERDE() } else { GRIS() }, rv.width());
    p.galley(rv.center() - gv.size() / 2.0, gv, VERDE());
    if activo && rver.clicked() {
        ui.ctx().data_mut(|dm| dm.insert_temp(id_ventana(), Some((chat.to_string(), m.id.clone()))));
    }

    if let Some(opciones) = nueva {
        app.enviar(Comando::VotarEncuesta { chat: chat.to_string(), id: m.id.clone(), opciones });
    }
}

/// Ventana "Ver votos" (llamar cada cuadro desde mod.rs, después de dibujar la conversación).
pub fn ventana_votos(app: &mut App, ctx: &egui::Context) {
    let Some(Some((chat, id))) = ctx.data(|dm| dm.get_temp::<Option<(String, String)>>(id_ventana())) else { return };
    // Copiamos lo necesario y soltamos el candado antes de dibujar (dibujar_avatar usa `app`).
    let datos = {
        let e = app.estado.lock().unwrap();
        e.mensaje(&chat, &id).and_then(|m| m.encuesta.clone()).map(|enc| {
            let yo = e.datos.yo.clone();
            let filas: Vec<(String, Vec<(String, String)>)> = enc
                .resultados
                .iter()
                .map(|(o, vs)| {
                    let personas = vs
                        .iter()
                        .map(|v| {
                            if v.is_empty() {
                                (yo.clone(), "Tú".to_string())
                            } else {
                                (v.clone(), e.nombre_de(v))
                            }
                        })
                        .collect();
                    (o.clone(), personas)
                })
                .collect();
            (enc.pregunta.clone(), filas)
        })
    };
    let Some((pregunta, filas)) = datos else {
        ctx.data_mut(|dm| dm.remove::<Option<(String, String)>>(id_ventana()));
        return;
    };

    let mut cerrar = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let pantalla = ctx.content_rect();
    // Fondo oscuro: clic fuera cierra.
    egui::Area::new(Id::new("encuesta-votos-fondo")).order(egui::Order::Foreground).fixed_pos(pantalla.min).show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(pantalla.size(), Sense::click());
        ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(150));
        if resp.clicked() {
            cerrar = true;
        }
    });
    let ancho = 420.0_f32.min(pantalla.width() - 40.0);
    let alto_max = (pantalla.height() - 160.0).max(160.0);
    egui::Area::new(Id::new("encuesta-votos-ventana"))
        .order(egui::Order::Tooltip)
        .pivot(egui::Align2::CENTER_CENTER)
        .fixed_pos(pantalla.center())
        .show(ctx, |ui| {
            egui::Frame::new().fill(FONDO_RIEL()).corner_radius(16).inner_margin(egui::Margin::same(20)).show(ui, |ui| {
                ui.set_width(ancho - 40.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                // Cabecera: título + ✕.
                let (rc, _) = ui.allocate_exact_size(vec2(ancho - 40.0, 28.0), Sense::hover());
                let gt = una_linea(ui, "Detalles de la encuesta", negrita(17.0), TEXTO(), rc.width() - 40.0);
                ui.painter().galley(pos2(rc.left(), rc.center().y - gt.size().y / 2.0), gt, TEXTO());
                let rx = Rect::from_center_size(pos2(rc.right() - 14.0, rc.center().y), vec2(28.0, 28.0));
                let resp_x = ui.interact(rx, Id::new("encuesta-votos-cerrar"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp_x.hovered() {
                    ui.painter().circle_filled(rx.center(), 14.0, HOVER());
                }
                iconos::cerrar(ui.painter(), rx.center(), 18.0, GRIS());
                if resp_x.clicked() {
                    cerrar = true;
                }
                // Pregunta.
                ui.label(egui::RichText::new(&pregunta).font(negrita(15.0)).color(TEXTO()));
                egui::ScrollArea::vertical().max_height(alto_max - 120.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (opcion, personas) in &filas {
                        ui.add_space(4.0);
                        let w = ui.available_width();
                        // Opción + "N votos".
                        let n = personas.len();
                        let cuenta = if n == 1 { "1 voto".to_string() } else { format!("{n} votos") };
                        let gc = una_linea(ui, &cuenta, fuente(13.0), GRIS(), 100.0);
                        let go = ui.painter().layout(opcion.clone(), negrita(14.5), TEXTO(), (w - gc.size().x - 16.0).max(40.0));
                        let (r, _) = ui.allocate_exact_size(vec2(w, go.size().y.max(gc.size().y) + 4.0), Sense::hover());
                        ui.painter().galley(r.min, go, TEXTO());
                        ui.painter().galley(pos2(r.right() - gc.size().x, r.top()), gc, GRIS());
                        // Votantes.
                        for (jid, nombre) in personas {
                            let (r, _) = ui.allocate_exact_size(vec2(w, 44.0), Sense::hover());
                            let c = pos2(r.left() + 20.0, r.center().y);
                            app.dibujar_avatar(ui, c, 18.0, jid);
                            let gn = una_linea(ui, nombre, fuente(15.0), TEXTO(), w - 60.0);
                            ui.painter().galley(pos2(r.left() + 50.0, r.center().y - gn.size().y / 2.0), gn, TEXTO());
                        }
                        if personas.is_empty() {
                            ui.label(egui::RichText::new("Sin votos").font(fuente(13.5)).color(GRIS()));
                        }
                        let (rl, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
                        ui.painter().rect_stroke(rl, 0.0, Stroke::new(0.5, DIVISOR()), StrokeKind::Inside);
                    }
                });
            });
        });
    if cerrar {
        ctx.data_mut(|dm| dm.remove::<Option<(String, String)>>(id_ventana()));
    }
}
