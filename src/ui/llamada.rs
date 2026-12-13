//! Ventana de llamada (como la de WhatsApp Web): llamada entrante con Aceptar/Rechazar, y
//! llamada en curso con cronómetro, silenciar micrófono, cámara, compartir pantalla y colgar.
//! Lee `Estado::llamada`.
//! Con video (mi cámara o la del otro) la ventana crece: video del otro grande y el mío en una esquina.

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

    let llega_video = crate::videollamada::cuadro_remoto().is_some_and(|c| c.llegada.elapsed() < std::time::Duration::from_millis(1500));
    if !sonando && (llamada.camara || llamada.compartiendo || llamada.video_remoto || llega_video) {
        ventana_video(app, ctx, &llamada, &nombre, &estado_txt);
        return;
    }

    let pantalla = ctx.content_rect();
    let tam = vec2(420.0, 440.0);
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
                    if llamada.peticion_video && !sonando {
                        p.text(pos2(r.center().x, r.top() + 272.0), Align2::CENTER_CENTER, "Quiere cambiar a videollamada", negrita(13.0), TEXTO());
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
                        if boton(ui, pos2(r.center().x - 150.0, y), fondo_mic, if silenciado { "Activar micrófono" } else { "Silenciar" }, "mic", move |p, c| {
                            icono_mic(p, c, color_mic, silenciado)
                        }) {
                            app.enviar(Comando::SilenciarLlamada(!silenciado));
                        }
                        let fondo_cam = if llamada.peticion_video { VERDE_ACEPTAR } else { HOVER() };
                        if boton(ui, pos2(r.center().x - 50.0, y), fondo_cam, "Activar cámara", "camara", |p, c| icono_camara(p, c, TEXTO(), true)) {
                            app.enviar(Comando::CamaraLlamada(true));
                        }
                        let compartiendo = llamada.compartiendo;
                        let (fondo_pan, color_pan) = if compartiendo { (VERDE_ACEPTAR, Color32::WHITE) } else { (HOVER(), TEXTO()) };
                        if boton(
                            ui,
                            pos2(r.center().x + 50.0, y),
                            fondo_pan,
                            if compartiendo { "Dejar de compartir" } else { "Compartir pantalla" },
                            "pantalla",
                            move |p, c| icono_pantalla(p, c, color_pan),
                        ) {
                            app.enviar(Comando::CompartirPantalla(!compartiendo));
                        }
                        if boton(ui, pos2(r.center().x + 150.0, y), ROJO_COLGAR, "Colgar", "colgar", |p, c| {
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

/// Sube (o actualiza) la textura de un cuadro de video. Solo sube si el cuadro cambió.
pub(crate) fn textura(ctx: &egui::Context, clave: &str, cuadro: &crate::videollamada::Cuadro) -> egui::TextureHandle {
    let id = egui::Id::new(("textura_video", clave));
    let guardada: Option<(egui::TextureHandle, u64, [usize; 2])> = ctx.data(|d| d.get_temp(id));
    let imagen = || egui::ColorImage::from_rgba_unmultiplied([cuadro.w, cuadro.h], &cuadro.rgba);
    match guardada {
        Some((t, n, tam)) if n == cuadro.n && tam == [cuadro.w, cuadro.h] => t,
        Some((mut t, _, tam)) if tam == [cuadro.w, cuadro.h] => {
            t.set(imagen(), egui::TextureOptions::LINEAR);
            ctx.data_mut(|d| d.insert_temp(id, (t.clone(), cuadro.n, tam)));
            t
        }
        _ => {
            let t = ctx.load_texture(format!("video-{clave}"), imagen(), egui::TextureOptions::LINEAR);
            ctx.data_mut(|d| d.insert_temp(id, (t.clone(), cuadro.n, [cuadro.w, cuadro.h])));
            t
        }
    }
}

/// Pinta una textura ajustada dentro de `zona` (sin deformar), girada `cuartos` cuartos de vuelta
/// (en sentido contrario al reloj).
fn pintar_video(ui: &mut egui::Ui, zona: Rect, tex: &egui::TextureHandle, w: usize, h: usize, cuartos: u8, redondeo: u8) {
    let girada = cuartos % 2 == 1;
    let (vw, vh) = if girada { (h as f32, w as f32) } else { (w as f32, h as f32) };
    let escala = (zona.width() / vw).min(zona.height() / vh);
    let (dw, dh) = (vw * escala, vh * escala);
    // Tamaño sin girar del rectángulo donde se dibuja la imagen.
    let (iw, ih) = if girada { (dh, dw) } else { (dw, dh) };
    let rect = Rect::from_center_size(zona.center(), vec2(iw, ih));
    let mut img = egui::Image::new(tex).fit_to_exact_size(vec2(iw, ih)).corner_radius(redondeo);
    if cuartos != 0 {
        // La orientación de WhatsApp va en sentido contrario al reloj (probado con un teléfono real:
        // orientación 1 = girar 90° a la izquierda).
        img = img.rotate(-(cuartos as f32) * std::f32::consts::FRAC_PI_2, Vec2::splat(0.5));
    }
    ui.put(rect, img);
}

/// Ventana grande de videollamada.
fn ventana_video(app: &mut App, ctx: &egui::Context, llamada: &crate::estado::EstadoLlamada, nombre: &str, estado_txt: &str) {
    ctx.request_repaint_after(std::time::Duration::from_millis(30));
    let pantalla = ctx.content_rect();
    let tam = vec2((pantalla.width() - 40.0).clamp(460.0, 980.0), (pantalla.height() - 40.0).clamp(320.0, 700.0));
    let pos = pos2(pantalla.center().x - tam.x / 2.0, pantalla.center().y - tam.y / 2.0);
    egui::Area::new(egui::Id::new("ventana_videollamada"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgb(0x0b, 0x0b, 0x0b))
                .corner_radius(18)
                .shadow(egui::Shadow { offset: [0, 8], blur: 32, spread: 0, color: Color32::from_black_alpha(170) })
                .show(ui, |ui| {
                    let (r, _) = ui.allocate_exact_size(tam, Sense::hover());
                    let zona = r.shrink2(vec2(0.0, 0.0));
                    // Video del otro (o su foto si no manda video).
                    // Si deja de llegar video (apagó la cámara o salió de la app), se muestra su foto.
                    // (No se espera el aviso "Enabled": en una videollamada desde el inicio el teléfono no
                    // lo manda; basta con que lleguen cuadros.)
                    let remoto = crate::videollamada::cuadro_remoto()
                        .filter(|c| c.llegada.elapsed() < std::time::Duration::from_millis(1500));
                    match remoto {
                        Some(c) => {
                            let tex = textura(ctx, "remoto", &c);
                            pintar_video(ui, zona, &tex, c.w, c.h, crate::videollamada::orientacion(), 0);
                        }
                        None => {
                            app.dibujar_avatar(ui, pos2(r.center().x, r.center().y - 30.0), 64.0, &llamada.jid);
                            let reciente = crate::videollamada::cuadro_remoto().is_some_and(|c| c.llegada.elapsed() < std::time::Duration::from_secs(4));
                            let t = if llamada.video_remoto && !reciente && crate::videollamada::cuadro_remoto().is_none() {
                                "Conectando video…"
                            } else {
                                "Cámara apagada"
                            };
                            ui.painter().text(pos2(r.center().x, r.center().y + 56.0), Align2::CENTER_CENTER, t, fuente(14.0), GRIS());
                        }
                    }
                    let p = ui.painter().clone();
                    // Arriba: nombre y tiempo, con sombra para que se lea sobre el video.
                    p.rect_filled(Rect::from_min_size(r.min, vec2(r.width(), 64.0)), egui::CornerRadius { nw: 18, ne: 18, sw: 0, se: 0 }, Color32::from_black_alpha(110));
                    p.text(pos2(r.left() + 22.0, r.top() + 22.0), Align2::LEFT_CENTER, nombre, negrita(17.0), Color32::WHITE);
                    p.text(pos2(r.left() + 22.0, r.top() + 44.0), Align2::LEFT_CENTER, estado_txt, fuente(13.0), Color32::from_gray(200));
                    p.text(pos2(r.right() - 22.0, r.top() + 22.0), Align2::RIGHT_CENTER, "🔒 Cifrado de extremo a extremo", fuente(12.0), Color32::from_gray(170));

                    // Compartiendo: rótulo arriba, al centro.
                    if llamada.compartiendo {
                        let texto = "Estás compartiendo tu pantalla";
                        let galeria = p.layout_no_wrap(texto.to_string(), negrita(13.5), Color32::WHITE);
                        let ancho = galeria.size().x + 44.0;
                        let pildora = Rect::from_center_size(pos2(r.center().x, r.top() + 90.0), vec2(ancho, 32.0));
                        p.rect_filled(pildora, 16.0, VERDE_ACEPTAR.gamma_multiply(0.92));
                        icono_pantalla(&p, pos2(pildora.left() + 20.0, pildora.center().y), Color32::WHITE);
                        p.galley(pos2(pildora.left() + 34.0, pildora.center().y - galeria.size().y / 2.0), galeria, Color32::WHITE);
                    }

                    // Mi vista (esquina inferior derecha): la cámara, o la pantalla que comparto (16:9).
                    if llamada.camara || llamada.compartiendo {
                        let tam_mini = if llamada.compartiendo { vec2(240.0, 135.0) } else { vec2(200.0, 150.0) };
                        let mini = Rect::from_min_size(pos2(r.right() - 16.0 - tam_mini.x, r.bottom() - 124.0 - tam_mini.y), tam_mini);
                        p.rect_filled(mini, 12.0, Color32::from_rgb(0x20, 0x20, 0x20));
                        match crate::videollamada::cuadro_propio() {
                            Some(c) => {
                                let tex = textura(ctx, "propio", &c);
                                pintar_video(ui, mini, &tex, c.w, c.h, 0, 12);
                            }
                            None => {
                                ui.put(Rect::from_center_size(mini.center(), Vec2::splat(28.0)), egui::Spinner::new().size(28.0).color(GRIS()));
                            }
                        }
                    }

                    // Abajo: micrófono, cámara, colgar (sobre una franja oscura para que se lean).
                    p.rect_filled(
                        Rect::from_min_max(pos2(r.left(), r.bottom() - 112.0), r.max),
                        egui::CornerRadius { nw: 0, ne: 0, sw: 18, se: 18 },
                        Color32::from_black_alpha(120),
                    );
                    let y = r.bottom() - 62.0;
                    let silenciado = llamada.silenciado;
                    let fondo_mic = if silenciado { Color32::WHITE } else { Color32::from_white_alpha(40) };
                    let color_mic = if silenciado { Color32::BLACK } else { Color32::WHITE };
                    if boton(ui, pos2(r.center().x - 150.0, y), fondo_mic, if silenciado { "Activar micrófono" } else { "Silenciar" }, "v-mic", move |p, c| {
                        icono_mic(p, c, color_mic, silenciado)
                    }) {
                        app.enviar(Comando::SilenciarLlamada(!silenciado));
                    }
                    let cam = llamada.camara;
                    let fondo_cam = if !cam { Color32::WHITE } else { Color32::from_white_alpha(40) };
                    let color_cam = if !cam { Color32::BLACK } else { Color32::WHITE };
                    if boton(ui, pos2(r.center().x - 50.0, y), fondo_cam, if cam { "Apagar cámara" } else { "Activar cámara" }, "v-cam", move |p, c| {
                        icono_camara(p, c, color_cam, cam)
                    }) {
                        app.enviar(Comando::CamaraLlamada(!cam));
                    }
                    let compartiendo = llamada.compartiendo;
                    let fondo_pan = if compartiendo { VERDE_ACEPTAR } else { Color32::from_white_alpha(40) };
                    if boton(
                        ui,
                        pos2(r.center().x + 50.0, y),
                        fondo_pan,
                        if compartiendo { "Dejar de compartir" } else { "Compartir pantalla" },
                        "v-pantalla",
                        |p, c| icono_pantalla(p, c, Color32::WHITE),
                    ) {
                        app.enviar(Comando::CompartirPantalla(!compartiendo));
                    }
                    if boton(ui, pos2(r.center().x + 150.0, y), ROJO_COLGAR, "Colgar", "v-colgar", |p, c| iconos::llamada(p, c, 24.0, Color32::WHITE)) {
                        app.enviar(Comando::Colgar);
                    }
                });
        });
}

/// Cámara de video (tachada si está apagada).
fn icono_camara(p: &egui::Painter, c: Pos2, color: Color32, encendida: bool) {
    let s = Stroke::new(2.0, color);
    let cuerpo = Rect::from_center_size(c + vec2(-3.0, 0.0), vec2(16.0, 12.0));
    p.rect_stroke(cuerpo, 3.0, s, egui::StrokeKind::Middle);
    p.add(egui::Shape::closed_line(
        vec![c + vec2(5.0, -2.0), c + vec2(11.0, -6.0), c + vec2(11.0, 6.0), c + vec2(5.0, 2.0)],
        s,
    ));
    if !encendida {
        p.line_segment([c + vec2(-11.0, -10.0), c + vec2(11.0, 10.0)], s);
    }
}

/// Monitor con una flecha hacia arriba (compartir pantalla).
fn icono_pantalla(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(2.0, color);
    let centro = c + vec2(0.0, -2.0);
    p.rect_stroke(Rect::from_center_size(centro, vec2(22.0, 15.0)), 2.5, s, egui::StrokeKind::Middle);
    // Pie del monitor.
    p.line_segment([c + vec2(0.0, 5.5), c + vec2(0.0, 9.0)], s);
    p.line_segment([c + vec2(-5.0, 9.5), c + vec2(5.0, 9.5)], s);
    // Flecha.
    let punta = centro + vec2(0.0, -4.0);
    p.line_segment([centro + vec2(0.0, 3.5), punta], s);
    p.line_segment([punta + vec2(-3.5, 3.5), punta], s);
    p.line_segment([punta + vec2(3.5, 3.5), punta], s);
}
