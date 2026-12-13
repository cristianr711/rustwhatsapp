//! Interfaz nativa con egui, con el aspecto de WhatsApp Web (tema oscuro).

use std::collections::{HashMap, HashSet};
use std::num::NonZero;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Galley, Key, Layout, Margin, Pos2, Rect, RichText,
    Sense, Stroke, TextureHandle, Vec2, pos2, vec2,
};
use tokio::sync::mpsc::UnboundedSender;

use crate::conexion::Comando;
use crate::estado::{self, Avatar, Compartido, Fase, Media, Mensaje, TipoMedia};

// Paleta de WhatsApp Web (oscuro).
const FONDO_LISTA: Color32 = Color32::from_rgb(17, 27, 33); // #111b21
const FONDO_CHAT: Color32 = Color32::from_rgb(11, 20, 26); // #0b141a
const CABECERA: Color32 = Color32::from_rgb(32, 44, 51); // #202c33
const CAMPO: Color32 = Color32::from_rgb(42, 57, 66); // #2a3942
const SELECCION: Color32 = Color32::from_rgb(42, 57, 66);
const HOVER: Color32 = Color32::from_rgb(32, 44, 51);
const BURBUJA_MIA: Color32 = Color32::from_rgb(0, 92, 75); // #005c4b
const BURBUJA_OTRO: Color32 = Color32::from_rgb(32, 44, 51); // #202c33
const ACENTO: Color32 = Color32::from_rgb(0, 168, 132); // #00a884
const GRIS: Color32 = Color32::from_rgb(134, 150, 160); // #8696a0
const TEXTO: Color32 = Color32::from_rgb(233, 237, 239); // #e9edef
const DIVISOR: Color32 = Color32::from_rgb(34, 45, 52); // #222d34
const PASTILLA: Color32 = Color32::from_rgb(24, 34, 41); // #182229
const HORA_BURBUJA: Color32 = Color32::from_rgba_premultiplied(160, 170, 175, 200);
const AVATAR_FONDO: Color32 = Color32::from_rgb(106, 113, 117);

/// Colores para los nombres en grupos (como en WhatsApp).
const COLORES_NOMBRE: [Color32; 10] = [
    Color32::from_rgb(83, 189, 235),
    Color32::from_rgb(252, 151, 117),
    Color32::from_rgb(167, 145, 255),
    Color32::from_rgb(6, 207, 156),
    Color32::from_rgb(255, 210, 121),
    Color32::from_rgb(255, 114, 161),
    Color32::from_rgb(113, 235, 133),
    Color32::from_rgb(2, 168, 132),
    Color32::from_rgb(255, 141, 199),
    Color32::from_rgb(166, 214, 255),
];

const EMOJIS: &[&str] = &[
    "😀", "😂", "🤣", "😊", "😍", "😘", "😎", "🤔", "😅", "😭", "😡", "😴", "🥳", "😇", "🙄", "😬",
    "👍", "👎", "👏", "🙏", "💪", "👌", "✌", "🤝", "❤", "💔", "🔥", "✨", "🎉", "💯", "✅", "❌",
];

pub fn aplicar_estilo(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = FONDO_CHAT;
    v.window_fill = CABECERA;
    v.extreme_bg_color = CAMPO;
    v.override_text_color = Some(TEXTO);
    v.selection.bg_fill = Color32::from_rgb(0, 92, 75);
    v.selection.stroke = Stroke::new(1.0, ACENTO);
    v.hyperlink_color = Color32::from_rgb(83, 189, 235);
    v.widgets.inactive.weak_bg_fill = CAMPO;
    v.widgets.inactive.corner_radius = CornerRadius::same(8);
    v.widgets.hovered.corner_radius = CornerRadius::same(8);
    v.widgets.active.corner_radius = CornerRadius::same(8);
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.text_cursor.stroke = Stroke::new(2.0, ACENTO);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 4.0);
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(15.0));
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Filtro {
    Todos,
    NoLeidos,
    Grupos,
}

struct Textura {
    tex: TextureHandle,
    usado: u64,
}

struct Reproductor {
    id: String,
    jugador: rodio::Player,
    duracion: f32,
}

/// Datos de una fila de la lista de chats (copiados para no bloquear el estado).
struct FilaChat {
    id: String,
    nombre: String,
    vista: String,
    de_mi: bool,
    ts: i64,
    no_leidos: u32,
}

pub struct App {
    estado: Compartido,
    tx: UnboundedSender<Comando>,
    entrada: String,
    busqueda: String,
    filtro: Filtro,
    texturas: HashMap<String, Textura>,
    pedidas: HashSet<String>,
    cuadro: u64,
    dispositivo: Option<rodio::MixerDeviceSink>,
    reproductor: Option<Reproductor>,
    visor: Option<(String, Media)>,
    ir_al_final: bool,
    emojis: bool,
    aviso_desde: Option<Instant>,
}

impl App {
    pub fn new(estado: Compartido, tx: UnboundedSender<Comando>) -> Self {
        Self {
            estado,
            tx,
            entrada: String::new(),
            busqueda: String::new(),
            filtro: Filtro::Todos,
            texturas: HashMap::new(),
            pedidas: HashSet::new(),
            cuadro: 0,
            dispositivo: None,
            reproductor: None,
            visor: None,
            ir_al_final: true,
            emojis: false,
            aviso_desde: None,
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if let Ok(mut e) = self.estado.lock() {
            e.sucio = true;
            e.guardar_si_hace_falta();
        }
    }
}

// ---------- utilidades ----------

fn fecha_local(ts: i64) -> Option<chrono::DateTime<chrono::Local>> {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(ts, 0).single()
}

fn dias_atras(ts: i64) -> i64 {
    let Some(t) = fecha_local(ts) else { return i64::MAX };
    (chrono::Local::now().date_naive() - t.date_naive()).num_days()
}

fn dia_semana(ts: i64) -> &'static str {
    use chrono::Datelike;
    match fecha_local(ts).map(|t| t.weekday().num_days_from_monday()) {
        Some(0) => "lunes",
        Some(1) => "martes",
        Some(2) => "miércoles",
        Some(3) => "jueves",
        Some(4) => "viernes",
        Some(5) => "sábado",
        _ => "domingo",
    }
}

fn hora_corta(ts: i64) -> String {
    fecha_local(ts).map(|t| t.format("%H:%M").to_string()).unwrap_or_default()
}

/// Hora para la lista de chats, como WhatsApp.
fn hora_lista(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    match dias_atras(ts) {
        0 => hora_corta(ts),
        1 => "Ayer".into(),
        2..=6 => dia_semana(ts).into(),
        _ => fecha_local(ts).map(|t| t.format("%d/%m/%Y").to_string()).unwrap_or_default(),
    }
}

/// Separador de fecha dentro del chat.
fn etiqueta_dia(ts: i64) -> String {
    match dias_atras(ts) {
        0 => "HOY".into(),
        1 => "AYER".into(),
        2..=6 => dia_semana(ts).to_uppercase(),
        _ => fecha_local(ts).map(|t| t.format("%d/%m/%Y").to_string()).unwrap_or_default(),
    }
}

fn mismo_dia(a: i64, b: i64) -> bool {
    match (fecha_local(a), fecha_local(b)) {
        (Some(x), Some(y)) => x.date_naive() == y.date_naive(),
        _ => false,
    }
}

fn mmss(s: f32) -> String {
    let s = s.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

fn tamano(b: u64) -> String {
    match b {
        0..=1023 => format!("{b} B"),
        1024..=1_048_575 => format!("{:.0} kB", b as f64 / 1024.0),
        _ => format!("{:.1} MB", b as f64 / 1_048_576.0),
    }
}

fn color_nombre(jid: &str) -> Color32 {
    let h = jid.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    COLORES_NOMBRE[(h as usize) % COLORES_NOMBRE.len()]
}

fn una_linea(ui: &egui::Ui, texto: &str, fuente: FontId, color: Color32, ancho: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(texto.replace('\n', " "), fuente, color);
    job.wrap = TextWrapping::truncate_at_width(ancho.max(10.0));
    ui.painter().layout_job(job)
}

fn tamano_media(m: &Media, tex: Option<Vec2>, max_ancho: f32, max_alto: f32) -> Vec2 {
    let (w, h) = match tex {
        Some(t) => (t.x, t.y),
        None if m.ancho > 0 && m.alto > 0 => (m.ancho as f32, m.alto as f32),
        None => (300.0, 300.0),
    };
    let escala = (max_ancho / w).min(max_alto / h).min(1.0).max(0.01);
    let mut s = vec2(w * escala, h * escala);
    s.x = s.x.max(120.0);
    s.y = s.y.max(80.0);
    s
}

// ---------- texturas ----------

impl App {
    fn tex(&mut self, clave: &str) -> Option<TextureHandle> {
        let cuadro = self.cuadro;
        self.texturas.get_mut(clave).map(|t| {
            t.usado = cuadro;
            t.tex.clone()
        })
    }

    fn subir(&mut self, ctx: &egui::Context, clave: String, img: egui::ColorImage) {
        let tex = ctx.load_texture(clave.clone(), img, egui::TextureOptions::LINEAR);
        self.texturas.insert(clave, Textura { tex, usado: self.cuadro });
    }

    /// Carga sincrónica de un archivo pequeño (miniaturas, fotos de perfil).
    fn tex_archivo(&mut self, ctx: &egui::Context, clave: &str, ruta: &std::path::Path, max: u32) -> Option<TextureHandle> {
        if let Some(t) = self.tex(clave) {
            return Some(t);
        }
        if self.pedidas.contains(clave) {
            return None;
        }
        self.pedidas.insert(clave.to_string());
        let img = std::fs::read(ruta).ok().and_then(|b| crate::media::decodificar_imagen(&b, max))?;
        self.subir(ctx, clave.to_string(), img);
        self.tex(clave)
    }

    /// Imagen grande descargada en segundo plano.
    fn tex_remota(&mut self, clave: &str, id: &str, m: &Media, max: u32, visible: bool) -> Option<TextureHandle> {
        if let Some(t) = self.tex(clave) {
            return Some(t);
        }
        if visible && !self.pedidas.contains(clave) {
            let mut e = self.estado.lock().unwrap();
            if !e.imagenes_fallidas.contains(clave) {
                e.descargando.insert(id.to_string());
                drop(e);
                self.pedidas.insert(clave.to_string());
                let _ = self.tx.send(Comando::CargarImagen {
                    id: id.to_string(),
                    media: m.clone(),
                    clave: clave.to_string(),
                    max,
                });
            }
        }
        None
    }

    fn tex_avatar(&mut self, ctx: &egui::Context, jid: &str, conectado: bool) -> Option<TextureHandle> {
        let clave = format!("av:{jid}");
        if let Some(t) = self.tex(&clave) {
            return Some(t);
        }
        let ruta = estado::ruta_avatar(jid);
        if ruta.exists() {
            return self.tex_archivo(ctx, &clave, &ruta, 128);
        }
        if !conectado || jid.is_empty() {
            return None;
        }
        let mut e = self.estado.lock().unwrap();
        let pedir = match e.avatares.get(jid) {
            None => true,
            Some(Avatar::Error(t)) => t.elapsed() > Duration::from_secs(90),
            Some(Avatar::Listo) => {
                // Ya está en disco: permitir cargarla.
                self.pedidas.remove(&clave);
                false
            }
            _ => false,
        };
        if pedir {
            e.avatares.insert(jid.to_string(), Avatar::Pedido);
            drop(e);
            let _ = self.tx.send(Comando::Avatar { jid: jid.to_string() });
        }
        None
    }

    /// Libera texturas viejas para no acumular memoria de video.
    fn limpiar_texturas(&mut self) {
        const MAX: usize = 150;
        if self.texturas.len() <= MAX {
            return;
        }
        let mut v: Vec<(String, u64)> = self
            .texturas
            .iter()
            .filter(|(k, _)| !k.starts_with("av:"))
            .map(|(k, t)| (k.clone(), t.usado))
            .collect();
        v.sort_by_key(|x| x.1);
        for (k, _) in v.into_iter().take(self.texturas.len() - MAX + 20) {
            self.texturas.remove(&k);
            self.pedidas.remove(&k);
        }
    }

    fn dibujar_avatar(&mut self, ui: &egui::Ui, centro: Pos2, radio: f32, jid: &str, nombre: &str, conectado: bool) {
        let rect = Rect::from_center_size(centro, Vec2::splat(radio * 2.0));
        if let Some(t) = self.tex_avatar(ui.ctx(), jid, conectado) {
            egui::Image::new((t.id(), rect.size()))
                .corner_radius(CornerRadius::same(radio.min(255.0) as u8))
                .paint_at(ui, rect);
            return;
        }
        let p = ui.painter();
        p.circle_filled(centro, radio, AVATAR_FONDO);
        let glifo = if jid.ends_with("@g.us") {
            "👥".to_string()
        } else {
            nombre
                .chars()
                .find(|c| c.is_alphabetic())
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "👤".into())
        };
        p.text(centro, Align2::CENTER_CENTER, glifo, FontId::proportional(radio * 0.9), Color32::from_rgb(207, 212, 214));
    }
}

// ---------- audio ----------

impl App {
    fn atender_audio(&mut self, ctx: &egui::Context) {
        let listo = self.estado.lock().unwrap().audio_listo.take();
        if let Some(a) = listo {
            if self.dispositivo.is_none() {
                match rodio::DeviceSinkBuilder::open_default_sink() {
                    Ok(mut d) => {
                        d.log_on_drop(false);
                        self.dispositivo = Some(d);
                    }
                    Err(e) => {
                        self.estado.lock().unwrap().aviso = Some(format!("No hay salida de audio: {e}"));
                    }
                }
            }
            if let (Some(d), Some(c), Some(f)) = (&self.dispositivo, NonZero::new(a.canales), NonZero::new(a.frecuencia)) {
                if let Some(r) = self.reproductor.take() {
                    r.jugador.stop();
                }
                let duracion = a.muestras.len() as f32 / (a.canales as f32 * a.frecuencia as f32);
                let jugador = rodio::Player::connect_new(d.mixer());
                jugador.append(rodio::buffer::SamplesBuffer::new(c, f, a.muestras));
                self.reproductor = Some(Reproductor { id: a.id, jugador, duracion });
            }
        }
        if let Some(r) = &self.reproductor {
            if r.jugador.empty() {
                self.reproductor = None;
            } else if !r.jugador.is_paused() {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
    }

    fn pulsar_audio(&mut self, id: &str, m: &Media) {
        if let Some(r) = &self.reproductor {
            if r.id == id {
                if r.jugador.is_paused() {
                    r.jugador.play();
                } else {
                    r.jugador.pause();
                }
                return;
            }
        }
        if let Some(r) = self.reproductor.take() {
            r.jugador.stop();
        }
        let mut e = self.estado.lock().unwrap();
        if e.descargando.insert(id.to_string()) {
            drop(e);
            let _ = self.tx.send(Comando::Reproducir { id: id.to_string(), media: m.clone() });
        }
    }
}

// ---------- aplicación ----------

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.cuadro += 1;
        let ctx = ui.ctx().clone();

        let listas = std::mem::take(&mut self.estado.lock().unwrap().imagenes_listas);
        for (clave, img) in listas {
            self.subir(&ctx, clave, img);
        }
        self.limpiar_texturas();
        self.atender_audio(&ctx);

        let (fase, hay_chats) = {
            let e = self.estado.lock().unwrap();
            (e.fase.clone(), !e.datos.chats.is_empty())
        };
        let inicio = match &fase {
            Fase::Qr(_) => true,
            Fase::Conectado => false,
            Fase::Conectando | Fase::Desconectado(_) => !hay_chats,
        };
        if inicio {
            self.pantalla_qr(ui, &fase);
        } else {
            self.pantalla_principal(ui, &fase);
        }
        self.dibujar_visor(&ctx);
    }
}

impl App {
    fn pantalla_qr(&mut self, ui: &mut egui::Ui, fase: &Fase) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(FONDO_LISTA))
            .show(ui, |ui| {
                // Franja superior verde como en WhatsApp Web.
                let r = ui.max_rect();
                ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width(), 220.0)), 0.0, ACENTO);
                ui.painter().text(
                    r.min + vec2(40.0, 40.0),
                    Align2::LEFT_CENTER,
                    "🗨  WHATSAPP WEB",
                    FontId::proportional(15.0),
                    Color32::WHITE,
                );
                let ancho = (r.width() - 80.0).min(1000.0);
                let tarjeta = Rect::from_min_size(pos2(r.center().x - ancho / 2.0, r.top() + 95.0), vec2(ancho, 520.0));
                ui.painter().rect_filled(tarjeta, 4.0, CABECERA);
                let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(tarjeta.shrink(48.0)));
                hija.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width((tarjeta.width() - 96.0 - 300.0).max(200.0));
                        ui.label(RichText::new("Usa WhatsApp en tu computadora").size(26.0).color(TEXTO));
                        ui.add_space(30.0);
                        for (i, paso) in [
                            "Abre WhatsApp en tu teléfono.",
                            "Toca Menú ⋮ en Android o Ajustes ⚙ en iPhone.",
                            "Toca Dispositivos vinculados y, luego, Vincular un dispositivo.",
                            "Apunta tu teléfono hacia esta pantalla para escanear el código QR.",
                        ]
                        .iter()
                        .enumerate()
                        {
                            ui.label(RichText::new(format!("{}.  {paso}", i + 1)).size(17.0).color(TEXTO));
                            ui.add_space(14.0);
                        }
                        ui.add_space(20.0);
                        ui.label(RichText::new("Cliente nativo en Rust · sin navegador").size(13.0).color(GRIS));
                    });
                    ui.vertical_centered(|ui| match fase {
                        Fase::Qr(codigo) => dibujar_qr(ui, codigo, 264.0),
                        Fase::Desconectado(motivo) => {
                            ui.add_space(60.0);
                            ui.label(RichText::new(motivo).size(15.0));
                            ui.add_space(12.0);
                            let b = egui::Button::new(RichText::new("Generar nuevo código").color(Color32::BLACK))
                                .fill(ACENTO)
                                .corner_radius(20);
                            if ui.add(b).clicked() {
                                let _ = self.tx.send(Comando::NuevoQr);
                            }
                        }
                        _ => {
                            ui.add_space(110.0);
                            ui.spinner();
                            ui.label(RichText::new("Conectando…").color(GRIS));
                        }
                    });
                });
            });
    }

    fn pantalla_principal(&mut self, ui: &mut egui::Ui, fase: &Fase) {
        let conectado = *fase == Fase::Conectado;
        egui::Panel::left("chats")
            .default_size(420.0)
            .size_range(320.0..=560.0)
            .resizable(true)
            .frame(egui::Frame::new().fill(FONDO_LISTA))
            .show(ui, |ui| self.lista_chats(ui, fase, conectado));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(FONDO_CHAT))
            .show(ui, |ui| self.conversacion(ui, conectado));
    }

    fn lista_chats(&mut self, ui: &mut egui::Ui, fase: &Fase, conectado: bool) {
        // Cabecera.
        egui::Frame::new().fill(FONDO_LISTA).inner_margin(Margin { left: 20, right: 16, top: 14, bottom: 8 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Chats").size(22.0).strong().color(TEXTO));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new("⋮").size(20.0).color(GRIS));
                    match fase {
                        Fase::Conectado => {}
                        Fase::Conectando => {
                            ui.spinner();
                        }
                        Fase::Desconectado(m) => {
                            ui.label(RichText::new(format!("⚠ {m}")).size(12.0).color(Color32::from_rgb(255, 210, 121)));
                        }
                        Fase::Qr(_) => {}
                    }
                });
            });
            ui.add_space(10.0);
            // Buscador.
            egui::Frame::new().fill(CABECERA).corner_radius(8).inner_margin(Margin::symmetric(12, 4)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("🔍").color(GRIS));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.busqueda)
                            .hint_text("Buscar un chat o iniciar uno nuevo")
                            .frame(false)
                            .desired_width(f32::INFINITY),
                    );
                });
            });
            ui.add_space(8.0);
            // Filtros.
            ui.horizontal(|ui| {
                for (f, t) in [(Filtro::Todos, "Todos"), (Filtro::NoLeidos, "No leídos"), (Filtro::Grupos, "Grupos")] {
                    let sel = self.filtro == f;
                    let b = egui::Button::new(RichText::new(t).size(14.0).color(if sel { Color32::from_rgb(216, 253, 210) } else { GRIS }))
                        .fill(if sel { Color32::from_rgb(16, 51, 44) } else { CABECERA })
                        .corner_radius(16)
                        .min_size(vec2(0.0, 30.0));
                    if ui.add(b).clicked() {
                        self.filtro = f;
                    }
                }
            });
        });

        // Filas (copiadas para soltar el candado antes de dibujar).
        let filas: Vec<FilaChat> = {
            let e = self.estado.lock().unwrap();
            let filtro = self.busqueda.to_lowercase();
            e.chats_ordenados()
                .into_iter()
                .filter(|c| match self.filtro {
                    Filtro::Todos => true,
                    Filtro::NoLeidos => c.no_leidos > 0,
                    Filtro::Grupos => c.id.ends_with("@g.us"),
                })
                .filter_map(|c| {
                    let nombre = e.nombre_de(&c.id);
                    if !filtro.is_empty() && !nombre.to_lowercase().contains(&filtro) {
                        return None;
                    }
                    let ultimo = c.mensajes.last();
                    let vista = ultimo
                        .map(|m| {
                            if !m.de_mi && !m.autor.is_empty() {
                                format!("{}: {}", m.autor, m.resumen())
                            } else {
                                m.resumen()
                            }
                        })
                        .unwrap_or_default();
                    Some(FilaChat {
                        id: c.id.clone(),
                        nombre,
                        vista,
                        de_mi: ultimo.map(|m| m.de_mi).unwrap_or(false),
                        ts: c.ultimo_ts,
                        no_leidos: c.no_leidos,
                    })
                })
                .collect()
        };
        let abierto = self.estado.lock().unwrap().abierto.clone();

        let mut abrir = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if filas.is_empty() {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| ui.label(RichText::new("No hay chats").color(GRIS)));
            }
            for f in &filas {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let sel = abierto.as_deref() == Some(f.id.as_str());
                if sel {
                    ui.painter().rect_filled(rect, 0.0, SELECCION);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 0.0, HOVER);
                }
                self.dibujar_avatar(ui, rect.left_center() + vec2(37.0, 0.0), 24.5, &f.id, &f.nombre, conectado);

                let x = rect.left() + 77.0;
                let derecha = rect.right() - 15.0;
                let hora = hora_lista(f.ts);
                let color_hora = if f.no_leidos > 0 { ACENTO } else { GRIS };
                let g_hora = una_linea(ui, &hora, FontId::proportional(12.0), color_hora, 100.0);
                let ancho_hora = g_hora.size().x;
                ui.painter().galley(pos2(derecha - ancho_hora, rect.top() + 16.0), g_hora, color_hora);
                let g_nombre = una_linea(ui, &f.nombre, FontId::proportional(17.0), TEXTO, derecha - x - ancho_hora - 8.0);
                ui.painter().galley(pos2(x, rect.top() + 12.0), g_nombre, TEXTO);

                let mut xv = x;
                if f.de_mi {
                    ui.painter().text(pos2(x, rect.top() + 47.0), Align2::LEFT_CENTER, "✓", FontId::proportional(14.0), GRIS);
                    xv += 16.0;
                }
                let reserva = if f.no_leidos > 0 { 34.0 } else { 0.0 };
                let g_vista = una_linea(ui, &f.vista, FontId::proportional(14.0), GRIS, derecha - xv - reserva);
                ui.painter().galley(pos2(xv, rect.top() + 38.0), g_vista, GRIS);
                if f.no_leidos > 0 {
                    let t = f.no_leidos.min(999).to_string();
                    let ancho = (t.len() as f32 * 7.5 + 12.0).max(20.0);
                    let r = Rect::from_center_size(pos2(derecha - ancho / 2.0, rect.top() + 47.0), vec2(ancho, 20.0));
                    ui.painter().rect_filled(r, 10.0, ACENTO);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, t, FontId::proportional(12.0), FONDO_LISTA);
                }
                ui.painter().hline(x..=rect.right(), rect.bottom() - 0.5, Stroke::new(1.0, DIVISOR));
                if resp.clicked() {
                    abrir = Some(f.id.clone());
                }
            }
        });

        if let Some(id) = abrir {
            let mut e = self.estado.lock().unwrap();
            if let Some(c) = e.datos.chats.get_mut(&id) {
                c.no_leidos = 0;
            }
            e.abierto = Some(id);
            e.sucio = true;
            self.ir_al_final = true;
            self.emojis = false;
        }
    }

    fn conversacion(&mut self, ui: &mut egui::Ui, conectado: bool) {
        let (abierto, aviso) = {
            let e = self.estado.lock().unwrap();
            (e.abierto.clone(), e.aviso.clone())
        };
        let Some(id) = abierto else {
            let r = ui.max_rect();
            ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width(), 6.0)), 0.0, ACENTO);
            ui.vertical_centered(|ui| {
                ui.add_space(r.height() * 0.32);
                ui.label(RichText::new("💻").size(64.0).color(GRIS));
                ui.add_space(16.0);
                ui.label(RichText::new("WhatsApp para Linux").size(30.0).color(TEXTO));
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Envía y recibe mensajes sin mantener tu teléfono conectado.\nCliente nativo escrito en Rust.")
                        .size(14.0)
                        .color(GRIS),
                );
                ui.add_space(r.height() * 0.2);
                ui.label(RichText::new("🔒 Tus mensajes personales están cifrados de extremo a extremo").size(13.0).color(GRIS));
            });
            return;
        };

        let (nombre, mensajes) = {
            let e = self.estado.lock().unwrap();
            let msgs = e.datos.chats.get(&id).map(|c| c.mensajes.clone()).unwrap_or_default();
            (e.nombre_de(&id), msgs)
        };
        let es_grupo = id.ends_with("@g.us");

        // Cabecera del chat.
        egui::Panel::top("cabecera")
            .exact_size(60.0)
            .frame(egui::Frame::new().fill(CABECERA).inner_margin(Margin::symmetric(16, 0)))
            .show(ui, |ui| {
                let r = ui.max_rect();
                self.dibujar_avatar(ui, pos2(r.left() + 20.0, r.center().y), 20.0, &id, &nombre, conectado);
                ui.painter().text(pos2(r.left() + 55.0, r.center().y - 9.0), Align2::LEFT_CENTER, &nombre, FontId::proportional(16.0), TEXTO);
                let sub = if es_grupo {
                    "Grupo".to_string()
                } else {
                    format!("+{}", id.split('@').next().unwrap_or(""))
                };
                ui.painter().text(pos2(r.left() + 55.0, r.center().y + 11.0), Align2::LEFT_CENTER, sub, FontId::proportional(13.0), GRIS);
                ui.painter().text(pos2(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, "🔍    ⋮", FontId::proportional(18.0), GRIS);
            });

        // Barra de escritura.
        let mut enviar = false;
        egui::Panel::bottom("entrada")
            .frame(egui::Frame::new().fill(CABECERA).inner_margin(Margin::symmetric(16, 10)))
            .show(ui, |ui| {
                if self.emojis {
                    ui.horizontal_wrapped(|ui| {
                        for e in EMOJIS {
                            if ui.add(egui::Button::new(RichText::new(*e).size(22.0)).frame(false)).clicked() {
                                self.entrada.push_str(e);
                            }
                        }
                    });
                    ui.add_space(6.0);
                }
                ui.horizontal(|ui| {
                    let emoji = egui::Button::new(RichText::new("😊").size(22.0).color(GRIS)).frame(false);
                    if ui.add(emoji).on_hover_text("Emojis").clicked() {
                        self.emojis = !self.emojis;
                    }
                    ui.label(RichText::new("➕").size(20.0).color(GRIS));
                    let ancho = ui.available_width() - 50.0;
                    let campo = egui::Frame::new().fill(CAMPO).corner_radius(8).inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.entrada)
                                .hint_text("Escribe un mensaje")
                                .frame(false)
                                .font(FontId::proportional(15.0))
                                .desired_width(ancho - 24.0),
                        )
                    });
                    let r = campo.inner;
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        enviar = true;
                        r.request_focus();
                    }
                    let icono = if self.entrada.trim().is_empty() { "🎤" } else { "➤" };
                    let b = egui::Button::new(RichText::new(icono).size(22.0).color(GRIS)).frame(false);
                    if ui.add(b).clicked() {
                        enviar = true;
                    }
                });
            });
        if enviar && !self.entrada.trim().is_empty() {
            let texto = std::mem::take(&mut self.entrada);
            let _ = self.tx.send(Comando::Enviar { chat: id.clone(), texto: texto.trim().to_string() });
            self.ir_al_final = true;
        }

        // Mensajes.
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(FONDO_CHAT).inner_margin(Margin::symmetric(0, 6)))
            .show(ui, |ui| {
                if let Some(a) = &aviso {
                    let ahora = Instant::now();
                    let desde = *self.aviso_desde.get_or_insert(ahora);
                    egui::Frame::new().fill(Color32::from_rgb(90, 60, 20)).corner_radius(6).inner_margin(8).show(ui, |ui| {
                        ui.label(RichText::new(a).color(Color32::WHITE));
                    });
                    if ahora.duration_since(desde) > Duration::from_secs(6) {
                        self.estado.lock().unwrap().aviso = None;
                        self.aviso_desde = None;
                    } else {
                        ui.ctx().request_repaint_after(Duration::from_millis(500));
                    }
                }
                let mut area = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .id_salt(("mensajes", &id));
                if self.ir_al_final {
                    area = area.vertical_scroll_offset(f32::MAX / 4.0);
                    self.ir_al_final = false;
                }
                area.show(ui, |ui| {
                    let lado = ((ui.available_width() - 700.0) / 2.0).clamp(24.0, 90.0);
                    let max_burbuja = ((ui.available_width() - lado * 2.0) * 0.65).max(260.0);
                    egui::Frame::new().inner_margin(Margin::symmetric(lado as i8, 8)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let mut previo: Option<&Mensaje> = None;
                        for m in &mensajes {
                            if previo.map(|p| !mismo_dia(p.ts, m.ts)).unwrap_or(true) && m.ts > 0 {
                                ui.add_space(10.0);
                                ui.vertical_centered(|ui| {
                                    egui::Frame::new().fill(PASTILLA).corner_radius(8).inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
                                        ui.label(RichText::new(etiqueta_dia(m.ts)).size(12.5).color(GRIS));
                                    });
                                });
                                ui.add_space(10.0);
                                previo = None;
                            }
                            let primero = previo.map(|p| p.de_mi != m.de_mi || p.autor_jid != m.autor_jid).unwrap_or(true);
                            ui.add_space(if primero { 10.0 } else { 2.0 });
                            self.burbuja(ui, m, es_grupo, primero, max_burbuja, conectado);
                            previo = Some(m);
                        }
                        ui.add_space(8.0);
                    });
                });
            });
    }

    fn burbuja(&mut self, ui: &mut egui::Ui, m: &Mensaje, es_grupo: bool, primero: bool, max: f32, conectado: bool) {
        let sticker = matches!(m.media.as_ref().map(|x| x.tipo), Some(TipoMedia::Sticker));
        let layout = if m.de_mi { Layout::right_to_left(Align::TOP) } else { Layout::left_to_right(Align::TOP) };
        ui.with_layout(layout, |ui| {
            let mut radio = CornerRadius::same(8);
            if primero {
                if m.de_mi {
                    radio.ne = 0;
                } else {
                    radio.nw = 0;
                }
            }
            let fondo = if sticker {
                Color32::TRANSPARENT
            } else if m.de_mi {
                BURBUJA_MIA
            } else {
                BURBUJA_OTRO
            };
            let margen = if sticker { Margin::same(0) } else if m.media.is_some() { Margin::same(4) } else { Margin { left: 9, right: 8, top: 6, bottom: 6 } };
            let resp = egui::Frame::new().fill(fondo).corner_radius(radio).inner_margin(margen).show(ui, |ui| {
                ui.set_max_width(max);
                ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
                    if es_grupo && !m.de_mi && primero && !m.autor.is_empty() {
                        let pad = if m.media.is_some() { 5.0 } else { 0.0 };
                        ui.horizontal(|ui| {
                            ui.add_space(pad);
                            ui.label(RichText::new(&m.autor).size(13.0).strong().color(color_nombre(&m.autor_jid)));
                        });
                    }
                    if let Some(media) = &m.media {
                        self.contenido_media(ui, m, media, max, conectado);
                    }
                    if !m.texto.is_empty() {
                        let pad = if m.media.is_some() { 5.0 } else { 0.0 };
                        ui.horizontal(|ui| {
                            ui.add_space(pad);
                            ui.add(egui::Label::new(RichText::new(&m.texto).size(14.5).color(TEXTO)).wrap());
                        });
                    }
                    // Hora y estado, abajo a la derecha.
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(if m.media.is_some() { 4.0 } else { 0.0 });
                        if m.de_mi {
                            let (t, c) = if m.fallido { ("⚠", Color32::from_rgb(255, 120, 120)) } else { ("✓", HORA_BURBUJA) };
                            ui.label(RichText::new(t).size(12.0).color(c));
                        }
                        ui.label(RichText::new(hora_corta(m.ts)).size(11.0).color(HORA_BURBUJA));
                    });
                });
            });
            // Colita de la burbuja.
            if primero && !sticker {
                let r = resp.response.rect;
                let pts = if m.de_mi {
                    vec![r.right_top(), r.right_top() + vec2(8.0, 0.0), r.right_top() + vec2(0.0, 12.0)]
                } else {
                    vec![r.left_top(), r.left_top() - vec2(8.0, 0.0), r.left_top() + vec2(0.0, 12.0)]
                };
                ui.painter().add(egui::Shape::convex_polygon(pts, fondo, Stroke::NONE));
            }
        });
    }

    fn contenido_media(&mut self, ui: &mut egui::Ui, m: &Mensaje, media: &Media, max: f32, conectado: bool) {
        let ctx = ui.ctx().clone();
        let descargando = self.estado.lock().unwrap().descargando.contains(&m.id);
        match media.tipo {
            TipoMedia::Imagen | TipoMedia::Video => {
                let clave = format!("img:{}", m.id);
                let mini_clave = format!("mini:{}", m.id);
                let es_foto = media.tipo == TipoMedia::Imagen;
                let ya = self.tex(&clave);
                let tam = tamano_media(media, ya.as_ref().map(|t| t.size_vec2()), max.min(330.0), 380.0);
                let (rect, resp) = ui.allocate_exact_size(tam, Sense::click());
                let visible = ui.is_rect_visible(rect);
                let tex = if es_foto && conectado { ya.or_else(|| self.tex_remota(&clave, &m.id, media, 900, visible)) } else { ya };
                let tex = tex.or_else(|| {
                    if media.miniatura && visible {
                        self.tex_archivo(&ctx, &mini_clave, &estado::ruta_miniatura(&m.id), 100)
                    } else {
                        None
                    }
                });
                match tex {
                    Some(t) => egui::Image::new((t.id(), rect.size())).corner_radius(6).paint_at(ui, rect),
                    None => ui.painter().rect_filled(rect, 6.0, Color32::from_rgb(20, 30, 36)),
                }
                let p = ui.painter();
                if !es_foto {
                    p.circle_filled(rect.center(), 26.0, Color32::from_black_alpha(140));
                    p.text(rect.center() + vec2(2.0, 0.0), Align2::CENTER_CENTER, "▶", FontId::proportional(24.0), Color32::WHITE);
                    if media.segundos > 0 {
                        p.text(rect.left_bottom() + vec2(8.0, -10.0), Align2::LEFT_CENTER, format!("🎥 {}", mmss(media.segundos as f32)), FontId::proportional(12.0), Color32::WHITE);
                    }
                }
                if descargando {
                    p.circle_filled(rect.center(), 22.0, Color32::from_black_alpha(140));
                    p.text(rect.center(), Align2::CENTER_CENTER, "⏳", FontId::proportional(18.0), Color32::WHITE);
                    ui.ctx().request_repaint_after(Duration::from_millis(300));
                }
                if resp.clicked() {
                    if es_foto {
                        self.visor = Some((m.id.clone(), media.clone()));
                    } else if self.estado.lock().unwrap().descargando.insert(m.id.clone()) {
                        let _ = self.tx.send(Comando::Abrir { id: m.id.clone(), media: media.clone() });
                    }
                }
                resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            TipoMedia::Sticker => {
                let clave = format!("stk:{}", m.id);
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(160.0), Sense::hover());
                let visible = ui.is_rect_visible(rect);
                let tex = self.tex(&clave).or_else(|| if conectado { self.tex_remota(&clave, &m.id, media, 320, visible) } else { None });
                match tex {
                    Some(t) => {
                        let s = t.size_vec2();
                        let esc = (160.0 / s.x).min(160.0 / s.y);
                        let r = Rect::from_center_size(rect.center(), s * esc);
                        egui::Image::new((t.id(), r.size())).paint_at(ui, r);
                    }
                    None => {
                        ui.painter().rect_filled(rect, 12.0, Color32::from_rgb(20, 30, 36));
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Sticker", FontId::proportional(13.0), GRIS);
                    }
                }
            }
            TipoMedia::NotaVoz | TipoMedia::Audio => {
                let (estado_audio, progreso, actual) = match &self.reproductor {
                    Some(r) if r.id == m.id => {
                        let pos = r.jugador.get_pos().as_secs_f32();
                        (if r.jugador.is_paused() { 1 } else { 2 }, (pos / r.duracion.max(0.1)).clamp(0.0, 1.0), pos)
                    }
                    _ => (0, 0.0, 0.0),
                };
                let total = if media.segundos > 0 {
                    media.segundos as f32
                } else {
                    self.reproductor.as_ref().filter(|r| r.id == m.id).map(|r| r.duracion).unwrap_or(0.0)
                };
                let (rect, _) = ui.allocate_exact_size(vec2(300.0_f32.min(max), 52.0), Sense::hover());
                let boton = Rect::from_center_size(rect.left_center() + vec2(26.0, 0.0), Vec2::splat(40.0));
                let r_boton = ui.interact(boton, ui.id().with(("audio", &m.id)), Sense::click());
                let p = ui.painter();
                let icono = if descargando {
                    "⏳"
                } else if estado_audio == 2 {
                    "⏸"
                } else {
                    "▶"
                };
                p.text(boton.center(), Align2::CENTER_CENTER, icono, FontId::proportional(24.0), GRIS);
                let x0 = boton.right() + 8.0;
                let x1 = rect.right() - 12.0;
                let y = rect.center().y - 4.0;
                p.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(3.0, Color32::from_rgb(120, 135, 145)));
                let xp = x0 + (x1 - x0) * progreso;
                p.line_segment([pos2(x0, y), pos2(xp, y)], Stroke::new(3.0, Color32::from_rgb(83, 189, 235)));
                p.circle_filled(pos2(xp, y), 6.0, Color32::from_rgb(83, 189, 235));
                let txt = if estado_audio > 0 { mmss(actual) } else { mmss(total) };
                let etiqueta = if media.tipo == TipoMedia::NotaVoz { txt } else { format!("🎵 {txt}") };
                p.text(pos2(x0, rect.bottom() - 6.0), Align2::LEFT_BOTTOM, etiqueta, FontId::proportional(11.5), HORA_BURBUJA);
                if descargando {
                    ui.ctx().request_repaint_after(Duration::from_millis(300));
                }
                if r_boton.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !descargando {
                    self.pulsar_audio(&m.id, media);
                }
            }
            TipoMedia::Documento => {
                let (rect, resp) = ui.allocate_exact_size(vec2(300.0_f32.min(max), 58.0), Sense::click());
                let p = ui.painter();
                p.rect_filled(rect, 6.0, Color32::from_black_alpha(40));
                p.text(rect.left_center() + vec2(24.0, 0.0), Align2::CENTER_CENTER, if descargando { "⏳" } else { "📄" }, FontId::proportional(26.0), TEXTO);
                let g = una_linea(ui, &media.nombre, FontId::proportional(14.5), TEXTO, rect.width() - 60.0);
                ui.painter().galley(pos2(rect.left() + 48.0, rect.top() + 10.0), g, TEXTO);
                let ext = media.nombre.rsplit('.').next().filter(|e| e.len() <= 5 && *e != media.nombre).unwrap_or("").to_uppercase();
                let info = if ext.is_empty() { tamano(media.file_length) } else { format!("{ext} · {}", tamano(media.file_length)) };
                ui.painter().text(pos2(rect.left() + 48.0, rect.bottom() - 12.0), Align2::LEFT_CENTER, info, FontId::proportional(12.0), GRIS);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                    && self.estado.lock().unwrap().descargando.insert(m.id.clone())
                {
                    let _ = self.tx.send(Comando::Abrir { id: m.id.clone(), media: media.clone() });
                }
            }
        }
    }

    /// Foto a pantalla completa.
    fn dibujar_visor(&mut self, ctx: &egui::Context) {
        let Some((id, media)) = self.visor.clone() else { return };
        let pantalla = ctx.content_rect();
        let mut cerrar = ctx.input(|i| i.key_pressed(Key::Escape));
        egui::Area::new(egui::Id::new("visor"))
            .order(egui::Order::Foreground)
            .fixed_pos(pantalla.min)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(pantalla.size(), Sense::click());
                ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(235));
                let clave = format!("full:{id}");
                let tex = self
                    .tex(&clave)
                    .or_else(|| self.tex_remota(&clave, &id, &media, 2000, true))
                    .or_else(|| self.tex(&format!("img:{id}")));
                match tex {
                    Some(t) => {
                        let s = t.size_vec2();
                        let esc = ((r.width() - 80.0) / s.x).min((r.height() - 80.0) / s.y).min(2.0);
                        let ri = Rect::from_center_size(r.center(), s * esc);
                        egui::Image::new((t.id(), ri.size())).paint_at(ui, ri);
                    }
                    None => {
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, "Cargando…", FontId::proportional(18.0), GRIS);
                    }
                }
                ui.painter().text(r.right_top() + vec2(-30.0, 30.0), Align2::CENTER_CENTER, "✕", FontId::proportional(26.0), TEXTO);
                if resp.clicked() {
                    cerrar = true;
                }
            });
        if cerrar {
            self.visor = None;
        }
    }
}

fn dibujar_qr(ui: &mut egui::Ui, codigo: &str, lado: f32) {
    let Ok(qr) = qrcode::QrCode::with_error_correction_level(codigo.as_bytes(), qrcode::EcLevel::H) else {
        ui.label("No se pudo generar el QR");
        return;
    };
    let n = qr.width();
    let colores = qr.to_colors();
    let borde = 3usize;
    let total = (n + borde * 2) as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(lado, lado), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 6.0, Color32::WHITE);
    let m = lado / total;
    for y in 0..n {
        for x in 0..n {
            if colores[y * n + x] == qrcode::Color::Dark {
                let min = rect.min + vec2((x + borde) as f32 * m, (y + borde) as f32 * m);
                p.rect_filled(Rect::from_min_size(min, vec2(m + 0.5, m + 0.5)), 0.0, Color32::from_rgb(17, 27, 33));
            }
        }
    }
    // Logo al centro, como el QR original.
    p.circle_filled(rect.center(), lado * 0.07, Color32::WHITE);
    p.circle_filled(rect.center(), lado * 0.055, ACENTO);
}
