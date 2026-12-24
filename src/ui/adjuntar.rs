//! Menú de adjuntar: explorador de archivos del sistema (zenity en Linux, nativo en Windows/Mac),
//! confirmación con comentario, cámara (tomar foto), contacto y encuesta. El evento vive en ui/evento.rs.

use std::path::PathBuf;
use std::sync::Mutex;

use egui::{Color32, Id, RichText, Vec2, vec2};

use super::{App, CAMPO, FONDO_RIEL, GRIS, HOVER, SOBRE_ACENTO, TEXTO, VERDE, fuente, negrita};
use crate::conexion::Comando;

/// Qué se está adjuntando.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    Documento,
    FotoVideo,
    Audio,
    Sticker,
}

/// Archivo elegido esperando confirmación (con comentario).
#[derive(Clone)]
struct Pendiente {
    chat: String,
    ruta: PathBuf,
    tipo: Tipo,
}

/// Ventanita abierta.
#[derive(Clone)]
enum Dialogo {
    Camara { chat: String },
    Contacto { chat: String, busqueda: String },
    Encuesta { chat: String, pregunta: String, opciones: Vec<String>, multiple: bool },
}

static PENDIENTE: Mutex<Option<Pendiente>> = Mutex::new(None);
/// Archivos soltados a la vez que esperan su turno para confirmarse.
static COLA: Mutex<Vec<Pendiente>> = Mutex::new(Vec::new());
static DIALOGO: Mutex<Option<Dialogo>> = Mutex::new(None);

const EXT_IMAGEN: &[&str] = &["jpg", "jpeg", "png", "webp", "gif"];
const EXT_VIDEO: &[&str] = &["mp4", "mov", "m4v", "3gp", "webm", "mkv"];
const EXT_AUDIO: &[&str] = &["mp3", "ogg", "opus", "m4a", "aac", "wav", "flac"];

/// Abre el explorador de archivos del sistema (en un hilo: no congela la ventana).
pub fn elegir(chat: &str, tipo: Tipo) {
    let chat = chat.to_string();
    std::thread::spawn(move || {
        let (titulo, filtros, inicio): (&str, Vec<crate::sistema::Filtro>, Option<PathBuf>) = match tipo {
            Tipo::Documento => ("Enviar documento", vec![], dirs::document_dir().or_else(dirs::home_dir)),
            Tipo::FotoVideo => (
                "Enviar fotos y videos",
                vec![("Fotos y videos", &["jpg", "jpeg", "png", "webp", "gif", "mp4", "mov", "m4v", "3gp", "webm", "mkv"][..]), ("Fotos", EXT_IMAGEN), ("Videos", EXT_VIDEO)],
                dirs::picture_dir().or_else(dirs::home_dir),
            ),
            Tipo::Audio => ("Enviar audio", vec![("Audio", EXT_AUDIO)], dirs::audio_dir().or_else(dirs::home_dir)),
            Tipo::Sticker => ("Crear sticker con una imagen", vec![("Imágenes", &["jpg", "jpeg", "png", "webp"][..])], dirs::picture_dir().or_else(dirs::home_dir)),
        };
        match crate::sistema::elegir_archivo(titulo, &filtros, inicio.as_deref()) {
            Ok(Some(ruta)) => {
                *PENDIENTE.lock().unwrap() = Some(Pendiente { chat, ruta, tipo });
                crate::estado::redibujar();
            }
            Ok(None) => {}
            Err(e) => {
                log::warn!("explorador de archivos: {e}");
                crate::estado::avisar_global(format!("No se pudo abrir el explorador de archivos: {e}"));
            }
        }
    });
}

/// Archivos soltados sobre la ventana: se confirman uno por uno.
pub fn confirmar_rutas(chat: &str, rutas: Vec<PathBuf>) {
    let mut cola = COLA.lock().unwrap();
    for ruta in rutas.into_iter().filter(|r| r.is_file()) {
        let ext = ruta.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let tipo = if EXT_IMAGEN.contains(&ext.as_str()) || EXT_VIDEO.contains(&ext.as_str()) {
            Tipo::FotoVideo
        } else if EXT_AUDIO.contains(&ext.as_str()) {
            Tipo::Audio
        } else {
            Tipo::Documento
        };
        cola.push(Pendiente { chat: chat.to_string(), ruta, tipo });
    }
    crate::estado::redibujar();
}

/// Imagen pegada del portapapeles: se guarda en la caché y se confirma como una foto.
pub fn confirmar_imagen(chat: &str, img: &egui::ColorImage) -> Result<(), String> {
    let [w, h] = img.size();
    let bytes: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
    let rgba = image::RgbaImage::from_raw(w as u32, h as u32, bytes).ok_or("La imagen copiada no es válida")?;
    let ruta = crate::estado::dir_cache("pegadas").join(format!("imagen-{}.png", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    rgba.save(&ruta).map_err(|e| format!("No se pudo pegar la imagen: {e}"))?;
    COLA.lock().unwrap().push(Pendiente { chat: chat.to_string(), ruta, tipo: Tipo::FotoVideo });
    crate::estado::redibujar();
    Ok(())
}

pub fn abrir_camara(chat: &str) {
    if let Err(e) = crate::videollamada::abrir_vista() {
        crate::estado::avisar_global(format!("No se pudo abrir la cámara: {e}"));
        return;
    }
    *DIALOGO.lock().unwrap() = Some(Dialogo::Camara { chat: chat.to_string() });
}

pub fn abrir_contacto(chat: &str) {
    *DIALOGO.lock().unwrap() = Some(Dialogo::Contacto { chat: chat.to_string(), busqueda: String::new() });
}

pub fn abrir_encuesta(chat: &str) {
    *DIALOGO.lock().unwrap() = Some(Dialogo::Encuesta { chat: chat.to_string(), pregunta: String::new(), opciones: vec![String::new(), String::new()], multiple: true });
}

/// "Crea un evento" (diálogo en ui/evento.rs, igual que WhatsApp Web).
pub fn abrir_evento(chat: &str) {
    super::evento::abrir_crear(chat);
}

/// Fondo oscuro + tarjeta centrada. Devuelve true si se pulsó fuera (cerrar).
pub(super) fn ventana(ctx: &egui::Context, id: &str, ancho: f32, contenido: impl FnOnce(&mut egui::Ui)) -> bool {
    let pantalla = ctx.content_rect();
    let mut fuera = false;
    egui::Area::new(Id::new((id, "fondo"))).order(egui::Order::Foreground).fixed_pos(pantalla.min).show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(pantalla.size(), egui::Sense::click());
        ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(150));
        fuera = resp.clicked();
    });
    let ancho = ancho.min(pantalla.width() - 40.0);
    egui::Area::new(Id::new((id, "ventana")))
        .order(egui::Order::Tooltip)
        .pivot(egui::Align2::CENTER_CENTER)
        .fixed_pos(pantalla.center())
        .show(ctx, |ui| {
            egui::Frame::new().fill(FONDO_RIEL()).corner_radius(16).inner_margin(egui::Margin::same(20)).show(ui, |ui| {
                ui.set_width(ancho - 40.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                contenido(ui);
            });
        });
    fuera
}

pub(super) fn boton_verde(ui: &mut egui::Ui, texto: &str, activo: bool) -> bool {
    ui.add_enabled(activo, egui::Button::new(RichText::new(texto).font(negrita(14.5)).color(SOBRE_ACENTO())).fill(VERDE()).corner_radius(18).min_size(vec2(100.0, 34.0)))
        .clicked()
}

/// Botón secundario de las ventanitas: texto verde sin relleno, igual de alto que el verde.
pub(super) fn boton_plano(ui: &mut egui::Ui, texto: &str) -> egui::Response {
    let g = ui.painter().layout_no_wrap(texto.to_string(), negrita(14.5), VERDE());
    let (r, resp) = ui.allocate_exact_size(vec2((g.size().x + 28.0).max(80.0), 34.0), egui::Sense::click());
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 17.0, HOVER());
    }
    ui.painter().galley(r.center() - g.size() / 2.0, g, VERDE());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, texto));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn campo(ui: &mut egui::Ui, texto: &mut String, pista: &str) -> egui::Response {
    ui.add(egui::TextEdit::singleline(texto).hint_text(pista).font(fuente(15.0)).desired_width(f32::INFINITY).margin(vec2(10.0, 8.0)).background_color(CAMPO()))
}

/// Dibuja lo que esté abierto (llamar cada cuadro desde mod.rs).
pub fn dibujar(app: &mut App, ctx: &egui::Context) {
    // Pruebas: WHATSAPP_ADJUNTO=encuesta|evento|contacto|camara abre esa ventanita en el chat de WHATSAPP_CHAT.
    static PRUEBA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if let (Ok(v), Ok(chat)) = (std::env::var("WHATSAPP_ADJUNTO"), std::env::var("WHATSAPP_CHAT")) {
        if !PRUEBA.swap(true, std::sync::atomic::Ordering::SeqCst) {
            match v.as_str() {
                "encuesta" => abrir_encuesta(&chat),
                "evento" => abrir_evento(&chat),
                "contacto" => abrir_contacto(&chat),
                "camara" => abrir_camara(&chat),
                _ => {}
            }
        }
    }
    // Eventos: panel "Detalles del evento" y diálogo "Crea un evento" / "Edita el evento".
    super::evento::dibujar(app, ctx);
    confirmar_archivo(app, ctx);
    let dialogo = DIALOGO.lock().unwrap().clone();
    let Some(mut d) = dialogo else { return };
    let mut cerrar = super::capas::esc(ctx, super::capas::DIALOGO);
    match &mut d {
        Dialogo::Camara { chat } => {
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
            let chat = chat.clone();
            let mut tomar = false;
            if ventana(ctx, "adj-camara", 700.0, |ui| {
                ui.label(RichText::new("Tomar foto").font(negrita(18.0)).color(TEXTO()));
                let ancho = ui.available_width();
                let alto = ancho * 0.75;
                let (r, _) = ui.allocate_exact_size(vec2(ancho, alto), egui::Sense::hover());
                ui.painter().rect_filled(r, 12.0, Color32::BLACK);
                match crate::videollamada::cuadro_propio() {
                    Some(c) => {
                        let tex = super::llamada::textura(ctx, "vista-camara", &c);
                        ui.put(r, egui::Image::new(&tex).fit_to_exact_size(r.size()).corner_radius(12));
                    }
                    None => {
                        ui.put(egui::Rect::from_center_size(r.center(), Vec2::splat(40.0)), egui::Spinner::new().size(40.0).color(GRIS()));
                    }
                }
                ui.horizontal(|ui| {
                    if boton_verde(ui, "📷  Tomar foto", crate::videollamada::cuadro_propio().is_some()) {
                        tomar = true;
                    }
                    if boton_plano(ui, "Cancelar").clicked() {
                        cerrar = true;
                    }
                });
            }) {
                cerrar = true;
            }
            if tomar {
                match crate::videollamada::guardar_foto() {
                    Ok(ruta) => {
                        *PENDIENTE.lock().unwrap() = Some(Pendiente { chat, ruta, tipo: Tipo::FotoVideo });
                        cerrar = true;
                    }
                    Err(e) => app.estado.lock().unwrap().aviso = Some(e),
                }
            }
            if cerrar {
                crate::videollamada::cerrar_camara();
            }
        }
        Dialogo::Contacto { chat, busqueda } => {
            let lista: Vec<(String, String)> = {
                let e = app.estado.lock().unwrap();
                let q = super::sin_tildes(&busqueda);
                let fuente_jids: Vec<String> = if e.datos.contactos.is_empty() {
                    e.datos.nombres.keys().cloned().collect()
                } else {
                    e.datos.contactos.iter().cloned().collect()
                };
                let mut v: Vec<(String, String)> = fuente_jids
                    .into_iter()
                    .filter(|j| j.ends_with("@s.whatsapp.net"))
                    .map(|j| {
                        let n = e.nombre_de(&j);
                        (j, n)
                    })
                    .filter(|(j, n)| q.is_empty() || super::sin_tildes(&n).contains(&q) || j.contains(&q))
                    .collect();
                v.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
                v.truncate(200);
                v
            };
            let mut elegido: Option<(String, String)> = None;
            if ventana(ctx, "adj-contacto", 460.0, |ui| {
                ui.label(RichText::new("Enviar contacto").font(negrita(18.0)).color(TEXTO()));
                campo(ui, busqueda, "Buscar un nombre o número").request_focus();
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    if lista.is_empty() {
                        ui.label(RichText::new("No hay contactos con ese nombre").color(GRIS()));
                    }
                    for (jid, nombre) in &lista {
                        let numero = jid.split('@').next().unwrap_or("");
                        let t = format!("{nombre}\n{}", crate::estado::formatear_numero(numero));
                        if ui.add(egui::Button::new(RichText::new(t).font(fuente(14.5)).color(TEXTO())).frame(false).min_size(vec2(ui.available_width(), 44.0))).clicked() {
                            elegido = Some((nombre.clone(), numero.to_string()));
                        }
                    }
                });
                if boton_plano(ui, "Cancelar").clicked() {
                    cerrar = true;
                }
            }) {
                cerrar = true;
            }
            if let Some((nombre, numero)) = elegido {
                app.enviar(Comando::EnviarContacto { chat: chat.clone(), nombre, numero });
                cerrar = true;
            }
        }
        Dialogo::Encuesta { chat, pregunta, opciones, multiple } => {
            let mut enviar = false;
            if ventana(ctx, "adj-encuesta", 460.0, |ui| {
                ui.label(RichText::new("Crear encuesta").font(negrita(18.0)).color(TEXTO()));
                ui.label(RichText::new("Pregunta").font(fuente(13.0)).color(GRIS()));
                campo(ui, pregunta, "Haz una pregunta");
                ui.label(RichText::new("Opciones").font(fuente(13.0)).color(GRIS()));
                let mut quitar = None;
                for (i, o) in opciones.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(o).hint_text("+ Añadir").font(fuente(15.0)).desired_width(ui.available_width() - 34.0).margin(vec2(10.0, 7.0)).background_color(CAMPO()));
                        if i >= 2 && ui.small_button("✕").clicked() {
                            quitar = Some(i);
                        }
                    });
                }
                if let Some(i) = quitar {
                    opciones.remove(i);
                }
                // Siempre hay una casilla vacía al final (hasta 12 opciones), como WhatsApp.
                if opciones.len() < 12 && opciones.last().is_some_and(|o| !o.trim().is_empty()) {
                    opciones.push(String::new());
                }
                ui.checkbox(multiple, RichText::new("Permitir varias respuestas").color(TEXTO()));
                let validas = opciones.iter().filter(|o| !o.trim().is_empty()).count();
                ui.horizontal(|ui| {
                    if boton_verde(ui, "Enviar", !pregunta.trim().is_empty() && validas >= 2) {
                        enviar = true;
                    }
                    if boton_plano(ui, "Cancelar").clicked() {
                        cerrar = true;
                    }
                });
            }) {
                cerrar = true;
            }
            if enviar {
                let ops: Vec<String> = opciones.iter().map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect();
                app.enviar(Comando::CrearEncuesta { chat: chat.clone(), pregunta: pregunta.trim().to_string(), opciones: ops, multiple: *multiple });
                cerrar = true;
            }
        }
    }
    let mut g = DIALOGO.lock().unwrap();
    if cerrar {
        *g = None;
    } else {
        *g = Some(d);
    }
}

/// Confirmación del archivo elegido: nombre, vista previa (fotos) y comentario.
fn confirmar_archivo(app: &mut App, ctx: &egui::Context) {
    let p = {
        let mut actual = PENDIENTE.lock().unwrap();
        if actual.is_none() {
            let mut cola = COLA.lock().unwrap();
            if !cola.is_empty() {
                *actual = Some(cola.remove(0));
            }
        }
        actual.clone()
    };
    let Some(p) = p else { return };
    let quedan = COLA.lock().unwrap().len();
    let id = Id::new("adj-comentario");
    let mut texto: String = ctx.data(|d| d.get_temp(id).unwrap_or_default());
    let mut enviar = false;
    let mut cerrar = super::capas::esc(ctx, super::capas::DIALOGO);
    let nombre = p.ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tam = std::fs::metadata(&p.ruta).map(|m| m.len()).unwrap_or(0);
    let es_video = crate::adjuntos::es_video(&p.ruta);
    let es_imagen = p
        .ruta
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXT_IMAGEN.contains(&e.to_ascii_lowercase().as_str()));
    let titulo = match p.tipo {
        Tipo::Documento => "Enviar documento",
        Tipo::FotoVideo if es_video => "Enviar video",
        Tipo::FotoVideo => "Enviar foto",
        Tipo::Audio => "Enviar audio",
        Tipo::Sticker => "Enviar sticker",
    };
    let con_comentario = matches!(p.tipo, Tipo::Documento | Tipo::FotoVideo);
    if ventana(ctx, "adj-confirmar", 520.0, |ui| {
        ui.label(RichText::new(titulo).font(negrita(18.0)).color(TEXTO()));
        // Vista previa de la imagen.
        if es_imagen && matches!(p.tipo, Tipo::FotoVideo | Tipo::Sticker) {
            if let Some(tex) = textura_archivo(ctx, &p.ruta) {
                let s = tex.size_vec2();
                let max = vec2(ui.available_width(), 320.0);
                let k = (max.x / s.x).min(max.y / s.y).min(1.0);
                ui.vertical_centered(|ui| {
                    ui.add(egui::Image::new(&tex).fit_to_exact_size(s * k).corner_radius(10));
                });
            }
        }
        let mas = match quedan {
            0 => String::new(),
            1 => " · queda 1 archivo más".to_string(),
            n => format!(" · quedan {n} archivos más"),
        };
        ui.label(RichText::new(format!("{nombre} · {}{mas}", super::tamano(tam))).font(fuente(13.5)).color(GRIS()));
        if p.tipo == Tipo::Sticker {
            ui.label(RichText::new("La imagen se convierte en sticker (512×512).").font(fuente(13.0)).color(GRIS()));
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        if con_comentario {
            // Enter quita el foco del campo: hay que mirarlo antes de volver a pedirlo.
            let r = campo(ui, &mut texto, "Añade un comentario");
            if enter && (r.lost_focus() || r.has_focus()) {
                enviar = true;
            } else {
                r.request_focus();
            }
        } else if enter && ui.memory(|m| m.focused().is_none()) {
            enviar = true;
        }
        ui.horizontal(|ui| {
            if boton_verde(ui, "Enviar", true) {
                enviar = true;
            }
            if boton_plano(ui, "Cancelar").clicked() {
                cerrar = true;
            }
            if quedan > 0 && boton_plano(ui, "Cancelar todos").clicked() {
                COLA.lock().unwrap().clear();
                cerrar = true;
            }
        });
    }) {
        cerrar = true;
    }
    if enviar {
        let texto = texto.trim().to_string();
        match p.tipo {
            Tipo::Documento => app.enviar(Comando::EnviarArchivo { chat: p.chat.clone(), ruta: p.ruta.clone(), como_documento: true, texto }),
            Tipo::FotoVideo if es_video => app.enviar(Comando::EnviarVideo { chat: p.chat.clone(), ruta: p.ruta.clone(), texto }),
            Tipo::FotoVideo => app.enviar(Comando::EnviarArchivo { chat: p.chat.clone(), ruta: p.ruta.clone(), como_documento: false, texto }),
            Tipo::Audio => app.enviar(Comando::EnviarAudio { chat: p.chat.clone(), ruta: p.ruta.clone() }),
            Tipo::Sticker => app.enviar(Comando::CrearSticker { chat: p.chat.clone(), ruta: p.ruta.clone() }),
        }
        cerrar = true;
    }
    if cerrar {
        *PENDIENTE.lock().unwrap() = None;
        ctx.data_mut(|d| d.remove::<String>(id));
    } else {
        ctx.data_mut(|d| d.insert_temp(id, texto));
    }
}

/// Textura de una imagen del disco (para la vista previa), guardada por ruta.
fn textura_archivo(ctx: &egui::Context, ruta: &std::path::Path) -> Option<egui::TextureHandle> {
    let id = Id::new(("adj-vista", ruta.to_path_buf()));
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        return t;
    }
    let t = image::open(ruta).ok().map(|img| {
        let img = img.thumbnail(800, 800).to_rgba8();
        let (w, h) = img.dimensions();
        let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img);
        ctx.load_texture("adj-vista", ci, egui::TextureOptions::LINEAR)
    });
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}
