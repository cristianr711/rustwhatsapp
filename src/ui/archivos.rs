//! Selector de archivos nativo (egui) para adjuntar fotos y documentos.

use std::path::{Path, PathBuf};

use egui::{Align2, Color32, Id, Rect, Sense, Vec2, pos2, vec2};

use super::{App, CAMPO, FONDO_RIEL, GRIS, GRIS_ICONO, HOVER, TEXTO, VERDE, fuente, iconos, negrita, pintar_linea, tamano};
use crate::conexion::Comando;

const EXT_IMAGEN: &[&str] = &["jpg", "jpeg", "png", "webp"];

fn es_imagen(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| EXT_IMAGEN.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}

/// (ruta, es_carpeta, tamaño) del directorio, carpetas primero, sin ocultos.
fn listar(dir: &Path, solo_imagenes: bool) -> Vec<(PathBuf, bool, u64)> {
    let mut v: Vec<(PathBuf, bool, u64)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .filter_map(|e| {
                    let md = e.metadata().ok()?;
                    let p = e.path();
                    if md.is_dir() {
                        Some((p, true, 0))
                    } else if !solo_imagenes || es_imagen(&p) {
                        Some((p, false, md.len()))
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| {
        b.1.cmp(&a.1).then_with(|| {
            a.0.file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .cmp(&b.0.file_name().map(|n| n.to_string_lossy().to_lowercase()))
        })
    });
    v
}

pub fn selector(app: &mut App, ctx: &egui::Context) {
    let Some(sel) = app.selector.as_mut() else { return };
    let id_elegido = Id::new("archivo-elegido");
    let mut elegido: Option<PathBuf> = ctx.data(|d| d.get_temp(id_elegido));
    let pantalla = ctx.content_rect();
    let mut cerrar = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let mut enviar: Option<(PathBuf, String, String, bool)> = None;
    let mut nuevo_dir: Option<PathBuf> = None;

    // Oscurecer el fondo.
    egui::Area::new(Id::new("selector-fondo"))
        .order(egui::Order::Foreground)
        .fixed_pos(pantalla.min)
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(pantalla.size(), Sense::click());
            ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(150));
            if resp.clicked() {
                cerrar = true;
            }
        });

    let tam = vec2(pantalla.width().min(760.0) - 40.0, pantalla.height().min(620.0) - 40.0);
    egui::Area::new(Id::new("selector-ventana"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pantalla.center() - tam / 2.0)
        .show(ctx, |ui| {
            egui::Frame::new().fill(FONDO_RIEL()).corner_radius(16).inner_margin(egui::Margin::same(18)).show(ui, |ui| {
                ui.set_width(tam.x - 36.0);
                ui.set_height(tam.y - 36.0);
                // Título.
                ui.horizontal(|ui| {
                    let t = if sel.solo_imagenes { "Fotos y videos" } else { "Documento" };
                    ui.label(egui::RichText::new(t).font(negrita(18.0)).color(TEXTO()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                        if resp.hovered() {
                            ui.painter().circle_filled(r.center(), 16.0, HOVER());
                        }
                        iconos::cerrar(ui.painter(), r.center(), 18.0, GRIS_ICONO());
                        if resp.clicked() {
                            cerrar = true;
                        }
                    });
                });
                ui.add_space(6.0);

                // Accesos rápidos.
                ui.horizontal_wrapped(|ui| {
                    let accesos = [
                        ("Inicio", dirs::home_dir()),
                        ("Escritorio", dirs::desktop_dir()),
                        ("Descargas", dirs::download_dir()),
                        ("Imágenes", dirs::picture_dir()),
                        ("Documentos", dirs::document_dir()),
                    ];
                    for (n, d) in accesos {
                        if let Some(d) = d {
                            let b = egui::Button::new(egui::RichText::new(n).font(fuente(13.5)).color(TEXTO())).fill(CAMPO()).corner_radius(14);
                            if ui.add(b).clicked() {
                                nuevo_dir = Some(d);
                            }
                        }
                    }
                });
                ui.add_space(6.0);

                // Ruta actual + subir.
                ui.horizontal(|ui| {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().circle_filled(r.center(), 14.0, HOVER());
                    }
                    iconos::atras(ui.painter(), r.center(), 18.0, GRIS_ICONO());
                    if resp.on_hover_text("Carpeta superior").clicked() {
                        nuevo_dir = sel.dir.parent().map(|p| p.to_path_buf());
                    }
                    ui.label(egui::RichText::new(sel.dir.display().to_string()).font(fuente(13.0)).color(GRIS()));
                });
                ui.add_space(4.0);

                // Lista de archivos.
                let entradas = listar(&sel.dir, sel.solo_imagenes);
                let alto_lista = ui.available_height() - 64.0;
                egui::ScrollArea::vertical().max_height(alto_lista).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    if entradas.is_empty() {
                        ui.add_space(20.0);
                        ui.label(egui::RichText::new("Carpeta vacía").color(GRIS()));
                    }
                    for (ruta, carpeta, peso) in &entradas {
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let marcado = elegido.as_deref() == Some(ruta.as_path());
                        if marcado {
                            ui.painter().rect_filled(rect, 8.0, Color32::from_rgb(0x10, 0x3a, 0x2b));
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, 8.0, HOVER());
                        }
                        let c = pos2(rect.left() + 22.0, rect.center().y);
                        if *carpeta {
                            // Carpeta: rectángulo con pestaña.
                            let r = Rect::from_center_size(c, vec2(20.0, 15.0));
                            ui.painter().rect_filled(r, 2.0, Color32::from_rgb(0x7f, 0x8c, 0x8d));
                            ui.painter().rect_filled(Rect::from_min_size(r.min - vec2(0.0, 3.0), vec2(9.0, 5.0)), 1.5, Color32::from_rgb(0x7f, 0x8c, 0x8d));
                        } else if es_imagen(ruta) {
                            iconos::foto(ui.painter(), c, 20.0, Color32::from_rgb(0x00, 0x7b, 0xfc));
                        } else {
                            iconos::documento(ui.painter(), c, 20.0, Color32::from_rgb(0x7f, 0x66, 0xff));
                        }
                        let nombre = ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        pintar_linea(ui, pos2(rect.left() + 46.0, rect.center().y - 9.0), &nombre, fuente(14.5), TEXTO(), rect.width() - 150.0);
                        if !carpeta {
                            ui.painter().text(pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, tamano(*peso), fuente(12.0), GRIS());
                        }
                        if resp.clicked() {
                            if *carpeta {
                                nuevo_dir = Some(ruta.clone());
                            } else {
                                elegido = Some(ruta.clone());
                            }
                        }
                        if resp.double_clicked() && !carpeta {
                            elegido = Some(ruta.clone());
                        }
                    }
                });

                // Comentario + enviar.
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let ancho = ui.available_width() - 60.0;
                    egui::Frame::new().fill(CAMPO()).corner_radius(20).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut sel.texto)
                                .hint_text("Añade un comentario")
                                .frame(egui::Frame::NONE)
                                .font(fuente(14.5))
                                .desired_width(ancho - 30.0),
                        );
                    });
                    let listo = elegido.is_some();
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
                    ui.painter().circle_filled(r.center(), 22.0, if listo { VERDE() } else { CAMPO() });
                    iconos::enviar(ui.painter(), r.center(), 22.0, if listo { Color32::BLACK } else { GRIS() });
                    if resp.on_hover_text("Enviar").clicked() {
                        if let Some(p) = &elegido {
                            enviar = Some((p.clone(), sel.chat.clone(), sel.texto.clone(), !sel.solo_imagenes));
                        }
                    }
                });
            });
        });

    if let Some(d) = nuevo_dir {
        if d.is_dir() {
            sel.dir = d;
        }
    }
    ctx.data_mut(|d| {
        if let Some(p) = &elegido {
            d.insert_temp(id_elegido, p.clone());
        } else {
            d.remove::<PathBuf>(id_elegido);
        }
    });
    if let Some((ruta, chat, texto, como_documento)) = enviar {
        app.enviar(Comando::EnviarArchivo { chat, ruta, como_documento, texto });
        app.estado.lock().unwrap().aviso = Some("Enviando archivo…".into());
        app.ir_al_final = true;
        cerrar = true;
    }
    if cerrar {
        app.selector = None;
        ctx.data_mut(|d| d.remove::<PathBuf>(id_elegido));
    }
}
