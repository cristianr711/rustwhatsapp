//! Ventana de llamada (como la de WhatsApp Web): llamada entrante con Aceptar/Rechazar, y
//! llamada en curso con cronómetro, silenciar micrófono y colgar. Lee `Estado::llamada`.

use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};

use super::{App, FONDO_RIEL, GRIS, HOVER, TEXTO, fuente, iconos, negrita};
use crate::conexion::Comando;

const ROJO_COLGAR: Color32 = Color32::from_rgb(0xea, 0x00, 0x38);
const VERDE_ACEPTAR: Color32 = Color32::from_rgb(0x00, 0xa8, 0x84);

pub fn ventana(app: &mut App, ctx: &egui::Context) {
    let (llamada, nombre) = {
        let e = app.estado.lock().unwrap();
        match e.llamada.clone() {
            Some(l) => {
                let n = e.nombre_de(&l.jid);
                (l, n)
            }
            None => return,
        }
    };
    let sonando = llamada.entrante && llamada.fase == "Llamada entrante";
    if sonando {
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Critical));
    }
    // Texto de estado: fase o cronómetro.
    let estado_txt = match llamada.inicio {
        Some(i) if llamada.fase.is_empty() => {
            let s = i.elapsed().as_secs();
            format!("{}:{:02}", s / 60, s % 60)
        }
        _ => {
            if sonando {
                if llamada.video { "Videollamada entrante de WhatsApp".into() } else { "Llamada de voz entrante de WhatsApp".into() }
            } else {
                llamada.fase.clone()
            }
        }
    };
    ctx.request_repaint_after(std::time::Duration::from_millis(500));

    let pantalla = ctx.content_rect();
    let tam = vec2(340.0, 440.0);
    let pos = pos2(pantalla.center().x - tam.x / 2.0, pantalla.center().y - tam.y / 2.0);
    egui::Area::new(egui::Id::new("ventana_llamada"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(FONDO_RIEL())
                .corner_radius(18)
                .shadow(egui::Shadow { offset: [0, 8], blur: 32, spread: 0, color: Color32::from_black_alpha(170) })
                .show(ui, |ui| {
                    let (r, _) = ui.allocate_exact_size(tam, Sense::hover());
                    let p = ui.painter().clone();
                    // Cabecera pequeña: "WhatsApp" y el candado de cifrado.
                    p.text(pos2(r.center().x, r.top() + 26.0), Align2::CENTER_CENTER, "🔒 Cifrado de extremo a extremo", fuente(12.0), GRIS());
                    let c_av = pos2(r.center().x, r.top() + 128.0);
                    app.dibujar_avatar(ui, c_av, 60.0, &llamada.jid);
                    if !llamada.fase.is_empty() && !sonando {
                        // Anillo animado mientras conecta.
                        let t = ctx.input(|i| i.time) as f32;
                        let rr = 66.0 + 6.0 * (t * 3.0).sin().abs();
                        p.circle_stroke(c_av, rr, Stroke::new(2.0, Color32::from_white_alpha(40)));
                        ctx.request_repaint();
                    }
                    p.text(pos2(r.center().x, r.top() + 216.0), Align2::CENTER_CENTER, &nombre, negrita(20.0), TEXTO());
                    p.text(pos2(r.center().x, r.top() + 244.0), Align2::CENTER_CENTER, &estado_txt, fuente(14.5), GRIS());
                    if llamada.video && !sonando {
                        p.text(pos2(r.center().x, r.top() + 268.0), Align2::CENTER_CENTER, "(por ahora la videollamada va solo con audio)", fuente(11.5), GRIS());
                    }

                    let y = r.bottom() - 70.0;
                    if sonando {
                        if boton(ui, pos2(r.center().x - 70.0, y), ROJO_COLGAR, "Rechazar", "rechazar", |p, c| {
                            iconos::llamada(p, c, 24.0, Color32::WHITE)
                        }) {
                            app.enviar(Comando::Rechazar);
                        }
                        if boton(ui, pos2(r.center().x + 70.0, y), VERDE_ACEPTAR, "Aceptar", "aceptar", |p, c| {
                            iconos::llamada(p, c, 24.0, Color32::WHITE)
                        }) {
                            app.enviar(Comando::Contestar);
                        }
                    } else {
                        let fondo_mic = if llamada.silenciado { Color32::WHITE } else { HOVER() };
                        let color_mic = if llamada.silenciado { Color32::BLACK } else { TEXTO() };
                        let silenciado = llamada.silenciado;
                        if boton(ui, pos2(r.center().x - 70.0, y), fondo_mic, if silenciado { "Activar micrófono" } else { "Silenciar" }, "mic", move |p, c| {
                            icono_mic(p, c, color_mic, silenciado)
                        }) {
                            app.enviar(Comando::SilenciarLlamada(!silenciado));
                        }
                        if boton(ui, pos2(r.center().x + 70.0, y), ROJO_COLGAR, "Colgar", "colgar", |p, c| {
                            iconos::llamada(p, c, 24.0, Color32::WHITE)
                        }) {
                            app.enviar(Comando::Colgar);
                        }
                    }
                });
        });
}

/// Botón redondo de 56 px con texto debajo. Devuelve si se pulsó.
fn boton(ui: &mut egui::Ui, c: Pos2, fondo: Color32, texto: &str, id: &str, icono: impl FnOnce(&egui::Painter, Pos2)) -> bool {
    let resp = ui
        .interact(Rect::from_center_size(c, Vec2::splat(58.0)), ui.id().with(("boton_llamada", id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(texto);
    let p = ui.painter();
    let f = if resp.hovered() { fondo.gamma_multiply(0.85) } else { fondo };
    p.circle_filled(c, 28.0, f);
    icono(p, c);
    p.text(c + vec2(0.0, 44.0), Align2::CENTER_CENTER, texto, fuente(12.5), GRIS());
    resp.clicked()
}

/// Micrófono (tachado si está silenciado).
fn icono_mic(p: &egui::Painter, c: Pos2, color: Color32, tachado: bool) {
    let s = Stroke::new(2.0, color);
    p.rect_stroke(Rect::from_center_size(c + vec2(0.0, -4.0), vec2(9.0, 15.0)), 4.5, s, egui::StrokeKind::Middle);
    p.add(egui::Shape::line(
        (0..=10).map(|i| { let a = std::f32::consts::PI * i as f32 / 10.0; c + vec2(8.0 * a.cos(), 1.0 + 7.0 * a.sin()) }).collect(),
        s,
    ));
    p.line_segment([c + vec2(0.0, 8.0), c + vec2(0.0, 12.0)], s);
    if tachado {
        p.line_segment([c + vec2(-10.0, -12.0), c + vec2(10.0, 12.0)], s);
    }
}
