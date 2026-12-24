//! Interfaz nativa (egui) con el aspecto de WhatsApp Web (tema oscuro, diseño 2025).
//!
//! CONTRATO ENTRE MÓDULOS
//! - `mod.rs`        : App, paleta, fuentes, helpers compartidos, barra lateral (riel), despacho.
//! - `iconos.rs`     : iconos vectoriales `pub fn nombre(p: &egui::Painter, centro: Pos2, tam: f32, color: Color32)`.
//! - `chats.rs`      : `pub fn lista(app: &mut App, ui: &mut Ui)` (panel izquierdo de Chats y Archivados).
//! - `conversacion.rs`: `pub fn panel(app: &mut App, ui: &mut Ui)` (panel derecho de Chats) y
//!                      `pub fn visor_imagen(app: &mut App, ctx: &Context)`.
//! - `emojis.rs`     : `pub const CATEGORIAS: &[(&str /*nombre*/, &[&str])]` y búsqueda por nombre.
//! - `secciones.rs`  : pantallas de Llamadas, Estados, Canales, Comunidades, Ajustes, Multimedia y QR.

// egui 0.38 renombró `Ui::id`, `Id::new`… los nombres viejos siguen funcionando.
#![allow(deprecated)]

pub mod adjuntar;
pub mod ajustes;
pub mod atajos;
pub mod buscar;
pub mod capas;
pub mod chats;
pub mod conversacion;
#[allow(dead_code)]
pub mod emojis;
pub mod encuesta;
pub mod evento;
pub mod fondo_video;
pub mod fuentes;
pub mod grupos;
#[allow(dead_code)]
pub mod iconos;
pub mod listas;
pub mod llamada;
pub mod menciones;
pub mod info_chat;
pub mod nuevo_chat;
pub mod secciones;
pub mod tema;
pub mod video;
pub mod visor;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Galley, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, Vec2, pos2, vec2};
use tokio::sync::mpsc::UnboundedSender;

use crate::conexion::Comando;
use crate::estado::{self, Avatar, Cita, Compartido, Fase, Media};
use crate::sonido::{self, Reproductor};

// ---------------------------------------------------------------------------
// Paleta (medida de capturas reales de WhatsApp Web, tema oscuro).
// ---------------------------------------------------------------------------
/// Colores que el usuario no elige, pero que en un tema claro tienen que ser otros.
fn segun_tema(oscuro: [u8; 3], claro: [u8; 3]) -> Color32 {
    let [r, g, b] = if tema::con(|t| t.claro) { claro } else { oscuro };
    Color32::from_rgb(r, g, b)
}
/// Contorno de botones, campos y tarjetas.
#[allow(non_snake_case)]
pub fn BORDE() -> Color32 {
    segun_tema([0x3b, 0x3d, 0x3d], [0xd1, 0xd3, 0xd3])
}
/// Hueco de una imagen que aún no se ha cargado.
#[allow(non_snake_case)]
pub fn RELLENO() -> Color32 {
    segun_tema([0x2a, 0x2c, 0x2c], [0xe2, 0xe4, 0xe4])
}
/// Franja entre bloques de los paneles de información.
#[allow(non_snake_case)]
pub fn BANDA() -> Color32 {
    segun_tema([0x0e, 0x0f, 0x0f], [0xef, 0xf0, 0xf0])
}
/// Letra del aviso "cifrados de extremo a extremo".
#[allow(non_snake_case)]
pub fn AVISO_CIFRADO() -> Color32 {
    segun_tema([0xff, 0xd2, 0x79], [0x7a, 0x5a, 0x10])
}
/// Iconos grandes y texto apagado de las pantallas vacías.
#[allow(non_snake_case)]
pub fn GRIS_VACIO() -> Color32 {
    segun_tema([0x6b, 0x6e, 0x6e], [0x9a, 0x9d, 0x9d])
}
/// Fondo de la palabra encontrada al buscar en un chat.
#[allow(non_snake_case)]
pub fn RESALTADO() -> Color32 {
    segun_tema([0x6b, 0x5a, 0x10], [0xff, 0xe9, 0x8a])
}

// Cada color lee el tema activo (ver tema.rs).
#[allow(non_snake_case)]
#[inline]
pub fn FONDO() -> Color32 {
    tema::con(|t| t.fondo.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn FONDO_RIEL() -> Color32 {
    tema::con(|t| t.fondo_riel.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn RIEL_SEL() -> Color32 {
    tema::con(|t| t.riel_sel.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn CAMPO() -> Color32 {
    tema::con(|t| t.campo.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn HOVER() -> Color32 {
    tema::con(|t| t.hover.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn BURBUJA_MIA() -> Color32 {
    tema::con(|t| t.burbuja_mia.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn BURBUJA_OTRO() -> Color32 {
    tema::con(|t| t.burbuja_otro.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn CITA_FONDO() -> Color32 {
    tema::con(|t| t.cita_fondo.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn CITA_FONDO_MIA() -> Color32 {
    tema::con(|t| t.cita_fondo_mia.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn VERDE() -> Color32 {
    tema::con(|t| t.acento.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn CHIP_SEL() -> Color32 {
    tema::con(|t| t.chip_sel.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn CHIP_SEL_TEXTO() -> Color32 {
    tema::con(|t| t.chip_sel_texto.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn TEXTO() -> Color32 {
    tema::con(|t| t.texto.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn GRIS() -> Color32 {
    tema::con(|t| t.gris.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn GRIS_ICONO() -> Color32 {
    tema::con(|t| t.gris_icono.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn DIVISOR() -> Color32 {
    tema::con(|t| t.divisor.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn AZUL_VISTO() -> Color32 {
    tema::con(|t| t.azul_visto.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn HORA_BURBUJA() -> Color32 {
    tema::con(|t| t.hora_burbuja.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn AVATAR_FONDO() -> Color32 {
    tema::con(|t| t.avatar_fondo.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn ROJO() -> Color32 {
    tema::con(|t| t.rojo.color())
}
#[allow(non_snake_case)]
#[inline]
pub fn DOODLE() -> Color32 {
    tema::con(|t| t.garabatos.color())
}
/// Texto/icono sobre un botón de acento.
#[allow(non_snake_case)]
#[inline]
pub fn SOBRE_ACENTO() -> Color32 {
    tema::con(|t| t.texto_sobre_acento.color())
}

/// Colores de nombres en grupos (como WhatsApp).
pub const COLORES_NOMBRE: [Color32; 10] = [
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

// ---------------------------------------------------------------------------
// Fuentes: Noto Sans del sistema (+ negrita) y Noto Color Emoji a color.
// ---------------------------------------------------------------------------

/// Fuente normal de tamaño `t`.
pub fn fuente(t: f32) -> FontId {
    FontId::proportional(t)
}

/// Fuente en negrita (nombres, títulos).
pub fn negrita(t: f32) -> FontId {
    FontId::new(t, FontFamily::Name("negrita".into()))
}

pub fn aplicar_estilo(ctx: &egui::Context) {
    fuentes::cargar(ctx);
    aplicar_visuales(ctx);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 4.0);
        s.text_styles.insert(egui::TextStyle::Body, fuente(14.5));
        s.text_styles.insert(egui::TextStyle::Button, fuente(14.5));
        s.text_styles.insert(egui::TextStyle::Heading, negrita(22.0));
    });
}

/// Visuales de egui según el tema activo (claro u oscuro, acento, escala, animaciones).
pub fn aplicar_visuales(ctx: &egui::Context) {
    let t = tema::actual();
    let mut v = if t.claro { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.panel_fill = FONDO();
    v.window_fill = FONDO_RIEL();
    v.extreme_bg_color = CAMPO();
    v.override_text_color = Some(TEXTO());
    // Textos de ayuda de los campos ("Buscar…", "Escribe un mensaje") en el gris del tema.
    v.weak_text_color = Some(GRIS());
    v.selection.bg_fill = CHIP_SEL();
    v.selection.stroke = Stroke::new(1.0, VERDE());
    v.hyperlink_color = AZUL_VISTO();
    v.widgets.inactive.weak_bg_fill = CAMPO();
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.weak_bg_fill = HOVER();
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(8);
    }
    v.text_cursor.stroke = Stroke::new(2.0, VERDE());
    v.window_corner_radius = CornerRadius::same(12);
    v.window_stroke = Stroke::NONE;
    let modo = if t.claro { egui::Theme::Light } else { egui::Theme::Dark };
    ctx.set_theme(modo);
    ctx.set_visuals_of(modo, v);
    ctx.all_styles_mut(|s| s.animation_time = if t.animaciones { 1.0 / 12.0 } else { 0.0 });
    ctx.set_zoom_factor(t.escala_letra.clamp(0.7, 1.6));
}

// ---------------------------------------------------------------------------
// Estado de la interfaz
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Seccion {
    Chats,
    Llamadas,
    Estados,
    Canales,
    Comunidades,
    Ajustes,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filtro {
    Todos,
    NoLeidos,
    Grupos,
}

pub struct Textura {
    pub tex: TextureHandle,
    pub usado: u64,
    /// Si es animada: los cuadros con el instante (ms) en que termina cada uno.
    pub cuadros: Vec<(TextureHandle, u32)>,
}

pub struct App {
    pub estado: Compartido,
    pub tx: UnboundedSender<Comando>,
    pub seccion: Seccion,
    // Chats
    pub entrada: String,
    pub busqueda: String,
    pub filtro: Filtro,
    pub ver_archivados: bool,
    pub ver_restringidos: bool,
    pub ir_al_final: bool,
    pub respondiendo: Option<Cita>,
    pub menu_adjuntar: bool,
    pub panel_emojis: bool,
    pub emoji_categoria: usize,
    pub emoji_busqueda: String,
    pub buscar_en_chat: Option<String>,
    // Otras secciones
    pub canal_abierto: Option<String>,
    pub estado_abierto: Option<(String, usize, Instant)>,
    pub multimedia_abierto: bool,
    pub multimedia_pestana: usize,
    pub busqueda_seccion: String,
    // Recursos
    pub texturas: HashMap<String, Textura>,
    /// Reloj común de las animaciones (stickers/GIF).
    pub reloj_anim: std::time::Instant,
    /// Contexto para pedir redibujos mientras hay animaciones en pantalla.
    pub ctx_anim: Option<egui::Context>,
    pub pedidas: HashSet<String>,
    pub cuadro: u64,
    /// Versión del tema ya aplicada a los visuales de egui.
    pub tema_version: u64,
    pub dispositivo: Option<rodio::MixerDeviceSink>,
    pub reproductor: Option<Reproductor>,
    /// Velocidad elegida para los mensajes de voz (se mantiene de uno a otro).
    pub velocidad: f32,
    /// Timbre o tono de llamada sonando: (es entrante, reproductor).
    tono: Option<(bool, rodio::Player)>,
    /// Mensaje bajo el puntero (para los atajos del teclado).
    pub apuntado: Option<String>,
    /// Lista de miembros abierta al escribir "@".
    pub mencion: Option<menciones::Mencion>,
    pub visor: Option<(String, Media)>,
    pub aviso_desde: Option<Instant>,
    pub leidos_enviados: HashSet<String>,
    /// Chat al que pertenece lo escrito en `entrada` (para guardar su borrador al cambiar de chat).
    pub entrada_de: Option<String>,
    /// "N mensajes no leídos": (chat, id del primero sin leer, cuántos).
    pub divisor: Option<(String, String, u32)>,
    /// Último mensaje visto con la lista abajo del todo: (chat, id).
    pub visto_abajo: Option<(String, String)>,
    /// Última vez que se usó la app (bloqueo automático).
    pub ultimo_uso: Instant,
    /// La ventana está escondida en la bandeja.
    pub oculta: bool,
    /// Se eligió "Salir": cerrar de verdad, sin quedarse en la bandeja.
    saliendo: bool,
    /// Se abrió con `--oculto` (inicio de sesión del equipo).
    pub arrancar_oculta: bool,
    /// Chats sin leer que ya muestran el título y la bandeja.
    sin_leer: Option<usize>,
    // Cálculos que se reutilizan mientras no cambie el estado.
    cache_chat: Option<(conversacion::ClaveDatos, std::rc::Rc<conversacion::DatosChat>)>,
    alturas: conversacion::Alturas,
    cache_riel: Option<(u64, i64, (usize, bool, bool, String))>,
    cache_lista: Option<(chats::ClaveLista, std::rc::Rc<chats::DatosLista>)>,
}

impl App {
    pub fn new(estado: Compartido, tx: UnboundedSender<Comando>) -> Self {
        // Para pruebas: WHATSAPP_TEMA=<nombre de un tema predefinido> lo aplica sin guardarlo.
        if let Ok(nombre) = std::env::var("WHATSAPP_TEMA") {
            if let Some((_, crear)) = tema::PRESETS.iter().find(|(n, _)| n.eq_ignore_ascii_case(&nombre)) {
                tema::aplicar(crear());
            }
        }
        // Para pruebas: WHATSAPP_FONDO=<ruta de imagen> la pone de fondo del chat (sin guardarla).
        if let Ok(r) = std::env::var("WHATSAPP_FONDO") {
            let mut t = tema::actual();
            t.fondo_chat = tema::FondoChat::Imagen { ruta: r.into(), oscurecer: 80 };
            t.modo_ambiente = std::env::var_os("WHATSAPP_SIN_AMBIENTE").is_none();
            tema::aplicar(t);
        }
        // Para pruebas: WHATSAPP_SECCION=llamadas|estados|canales|comunidades|ajustes|multimedia
        let prueba = std::env::var("WHATSAPP_SECCION").unwrap_or_default();
        let seccion = match prueba.as_str() {
            "llamadas" => Seccion::Llamadas,
            "estados" => Seccion::Estados,
            "canales" => Seccion::Canales,
            "comunidades" => Seccion::Comunidades,
            "ajustes" => Seccion::Ajustes,
            _ => Seccion::Chats,
        };
        Self {
            estado,
            tx,
            seccion,
            entrada: String::new(),
            busqueda: String::new(),
            filtro: Filtro::Todos,
            ver_archivados: false,
            ver_restringidos: false,
            ir_al_final: true,
            respondiendo: None,
            menu_adjuntar: prueba == "adjuntar",
            panel_emojis: prueba == "emojis",
            emoji_categoria: 0,
            emoji_busqueda: String::new(),
            buscar_en_chat: None,
            canal_abierto: None,
            estado_abierto: None,
            multimedia_abierto: prueba == "multimedia",
            multimedia_pestana: 0,
            busqueda_seccion: String::new(),
            texturas: HashMap::new(),
            reloj_anim: std::time::Instant::now(),
            ctx_anim: None,
            pedidas: HashSet::new(),
            cuadro: 0,
            tema_version: 0,
            dispositivo: None,
            reproductor: None,
            velocidad: 1.0,
            tono: None,
            apuntado: None,
            mencion: None,
            visor: None,
            aviso_desde: None,
            leidos_enviados: HashSet::new(),
            entrada_de: None,
            divisor: None,
            visto_abajo: None,
            ultimo_uso: Instant::now(),
            oculta: false,
            saliendo: false,
            arrancar_oculta: false,
            sin_leer: None,
            cache_chat: None,
            alturas: Default::default(),
            cache_riel: None,
            cache_lista: None,
        }
    }

    /// Envía un comando al hilo de red.
    pub fn enviar(&self, c: Comando) {
        let _ = self.tx.send(c);
    }

    pub fn conectado(&self) -> bool {
        self.estado.lock().unwrap().fase == Fase::Conectado
    }

    /// Abre un chat: lo marca como leído (local y en el servidor) y baja al final.
    pub fn abrir_chat(&mut self, id: &str) {
        let mut e = self.estado.lock().unwrap();
        // Un chat restringido solo se abre desde "Chats restringidos" (después de poner el código): ni
        // desde la búsqueda de contactos, ni desde una mención o una llamada.
        if e.datos.chats.get(id).is_some_and(|c| c.bloqueado) && !self.ver_restringidos {
            e.aviso = Some("Ese chat está restringido. Escribe tu código secreto en el buscador para abrirlo.".into());
            return;
        }
        let mut por_leer = Vec::new();
        self.divisor = None;
        let pedir_historial = e.datos.chats.get(id).map(|c| c.tiene_media_vieja()).unwrap_or(false)
            && e.historial_pedido.insert(id.to_string());
        if let Some(c) = e.datos.chats.get_mut(id) {
            if c.no_leidos > 0 {
                let sin_leer = || c.mensajes.iter().rev().filter(|m| !m.de_mi);
                for m in sin_leer().take(c.no_leidos.min(50) as usize) {
                    por_leer.push((m.id.clone(), m.autor_jid.clone()));
                }
                // Línea "N mensajes no leídos" encima del primero sin leer.
                self.divisor = sin_leer().take(c.no_leidos as usize).last().map(|m| (id.to_string(), m.id.clone(), c.no_leidos));
            }
            c.no_leidos = 0;
        }
        e.abierto = Some(id.to_string());
        e.sucio = true;
        drop(e);
        if pedir_historial {
            // Los mensajes viejos no traen los datos de fotos/audios: se los pedimos al teléfono.
            self.enviar(Comando::Historial { chat: id.to_string(), anteriores: false });
        }
        if !por_leer.is_empty() {
            for (i, _) in &por_leer {
                self.leidos_enviados.insert(i.clone());
            }
            self.enviar(Comando::MarcarLeido { chat: id.to_string(), mensajes: por_leer });
        }
        self.ir_al_final = true;
        self.respondiendo = None;
        self.menu_adjuntar = false;
        self.panel_emojis = false;
        self.buscar_en_chat = None;
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // Lo que estaba a medio escribir queda como borrador.
        let abierto = self.entrada_de.clone();
        conversacion::cambiar_borrador(self, abierto.as_deref());
        crate::envios::terminar_de_preparar();
        self.estado.lock().unwrap().sucio = true;
        estado::guardar(&self.estado);
        // "Mantener la sesión iniciada" sin marcar: al cerrar la app se cierra también la sesión.
        let vinculado = !self.estado.lock().unwrap().datos.yo.is_empty();
        if vinculado && self.ctx_anim.as_ref().is_some_and(|c| !ajustes::ajustes_locales(c).mantener_sesion) {
            self.enviar(Comando::CerrarSesion);
            // Se espera a que el servidor lo sepa y se borren las claves (unos 2 s; sin conexión, 6 como mucho).
            let claves = estado::dir_datos().join("sesion.db");
            for _ in 0..60 {
                std::thread::sleep(Duration::from_millis(100));
                if self.estado.lock().unwrap().datos.yo.is_empty() && !claves.exists() {
                    break;
                }
            }
            estado::guardar(&self.estado);
        }
    }
}

// ---------------------------------------------------------------------------
// Formatos de fecha y texto (como WhatsApp en español).
// ---------------------------------------------------------------------------

pub fn fecha_local(ts: i64) -> Option<chrono::DateTime<chrono::Local>> {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(ts, 0).single()
}

pub fn dias_atras(ts: i64) -> i64 {
    let Some(t) = fecha_local(ts) else { return i64::MAX };
    (chrono::Local::now().date_naive() - t.date_naive()).num_days()
}

pub fn dia_semana(ts: i64) -> &'static str {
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

/// "2:20 p.m."
pub fn hora_corta(ts: i64) -> String {
    use chrono::Timelike;
    let Some(t) = fecha_local(ts) else { return String::new() };
    let (pm, h) = t.hour12();
    format!("{}:{:02} {}", h, t.minute(), if pm { "p.m." } else { "a.m." })
}

/// Hora de la lista de chats: "3:25 p.m.", "Ayer", "miércoles", "1/12/2026".
pub fn hora_lista(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    match dias_atras(ts) {
        0 => hora_corta(ts),
        1 => "Ayer".into(),
        2..=6 => dia_semana(ts).into(),
        _ => fecha_local(ts).map(|t| t.format("%-d/%-m/%Y").to_string()).unwrap_or_default(),
    }
}

/// Pastilla de día dentro del chat: "Hoy", "Ayer", "martes", "1/12/2026".
pub fn etiqueta_dia(ts: i64) -> String {
    match dias_atras(ts) {
        0 => "Hoy".into(),
        1 => "Ayer".into(),
        2..=6 => {
            let d = dia_semana(ts);
            let mut c = d.chars();
            c.next().map(|p| p.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
        _ => fecha_local(ts).map(|t| t.format("%-d/%-m/%Y").to_string()).unwrap_or_default(),
    }
}

/// "Hoy a la(s) 3:37 p.m." (Estados, Llamadas).
pub fn fecha_larga(ts: i64) -> String {
    match dias_atras(ts) {
        0 => format!("Hoy a la(s) {}", hora_corta(ts)),
        1 => format!("Ayer a la(s) {}", hora_corta(ts)),
        _ => hora_lista(ts),
    }
}

pub fn mismo_dia(a: i64, b: i64) -> bool {
    match (fecha_local(a), fecha_local(b)) {
        (Some(x), Some(y)) => x.date_naive() == y.date_naive(),
        _ => false,
    }
}

pub fn mmss(s: f32) -> String {
    let s = s.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

pub fn tamano(b: u64) -> String {
    match b {
        0..=1023 => format!("{b} B"),
        1024..=1_048_575 => format!("{:.0} kB", b as f64 / 1024.0),
        _ => format!("{:.1} MB", b as f64 / 1_048_576.0),
    }
}

pub fn color_nombre(jid: &str) -> Color32 {
    let h = jid.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    COLORES_NOMBRE[(h as usize) % COLORES_NOMBRE.len()]
}

/// Minúsculas y sin tildes, letra por letra (para buscar "jose" y encontrar "José"). Conserva el
/// número de caracteres: la posición en el resultado sirve para el texto original.
pub fn sin_tildes(s: &str) -> String {
    s.chars().map(|c| chats::sin_tilde(c.to_lowercase().next().unwrap_or(c))).collect()
}

/// Texto de una línea truncado con "…" al ancho dado.
pub fn una_linea(ui: &Ui, texto: &str, fuente: FontId, color: Color32, ancho: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(texto.replace('\n', " "), fuente, color);
    job.wrap = TextWrapping::truncate_at_width(ancho.max(10.0));
    ui.painter().layout_job(job)
}

/// Pinta texto de una línea truncado en `pos` (esquina superior izquierda). Devuelve su tamaño.
pub fn pintar_linea(ui: &Ui, pos: Pos2, texto: &str, fuente: FontId, color: Color32, ancho: f32) -> Vec2 {
    let g = una_linea(ui, texto, fuente, color, ancho);
    let s = g.size();
    ui.painter().galley(pos, g, color);
    s
}

/// Botón redondo invisible con icono (hover gris). Devuelve la respuesta.
pub fn boton_icono(
    ui: &mut Ui,
    centro: Pos2,
    radio: f32,
    id: impl std::hash::Hash + std::fmt::Debug,
    dibujar: impl FnOnce(&egui::Painter, Pos2, Color32),
) -> egui::Response {
    let rect = Rect::from_center_size(centro, Vec2::splat(radio * 2.0));
    let r = ui.interact(rect, ui.id().with(id), Sense::click());
    if r.hovered() {
        ui.painter().circle_filled(centro, radio, HOVER());
    }
    dibujar(ui.painter(), centro, GRIS_ICONO());
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ---------------------------------------------------------------------------
// Texturas (fotos, miniaturas, avatares)
// ---------------------------------------------------------------------------

impl App {
    pub fn tex(&mut self, clave: &str) -> Option<TextureHandle> {
        let cuadro = self.cuadro;
        let ms = self.reloj_anim.elapsed().as_millis() as u64;
        let mut animada = false;
        let r = self.texturas.get_mut(clave).map(|t| {
            t.usado = cuadro;
            match t.cuadros.last() {
                Some(&(_, total)) if total > 0 => {
                    animada = true;
                    let pos = (ms % total as u64) as u32;
                    t.cuadros.iter().find(|(_, fin)| pos < *fin).map(|(c, _)| c.clone()).unwrap_or_else(|| t.tex.clone())
                }
                _ => t.tex.clone(),
            }
        });
        if animada {
            // Algo animado está en pantalla: seguimos redibujando (~25 fps).
            if let Some(c) = &self.ctx_anim {
                c.request_repaint_after(std::time::Duration::from_millis(40));
            }
        }
        r
    }

    pub fn subir(&mut self, ctx: &egui::Context, clave: String, img: egui::ColorImage) {
        let tex = ctx.load_texture(clave.clone(), img, egui::TextureOptions::LINEAR);
        self.texturas.insert(clave, Textura { tex, usado: self.cuadro, cuadros: Vec::new() });
    }

    /// Sube una imagen animada: cada cuadro es una textura.
    pub fn subir_animacion(&mut self, ctx: &egui::Context, clave: String, cuadros: Vec<(egui::ColorImage, u32)>) {
        let mut fin = 0u32;
        let mut v = Vec::with_capacity(cuadros.len());
        for (i, (img, ms)) in cuadros.into_iter().enumerate() {
            fin += ms;
            v.push((ctx.load_texture(format!("{clave}#{i}"), img, egui::TextureOptions::LINEAR), fin));
        }
        let Some(primera) = v.first().map(|(t, _)| t.clone()) else { return };
        self.texturas.insert(clave, Textura { tex: primera, usado: self.cuadro, cuadros: v });
    }

    /// Carga sincrónica de un archivo pequeño (miniaturas, fotos de perfil).
    pub fn tex_archivo(&mut self, ctx: &egui::Context, clave: &str, ruta: &std::path::Path, max: u32) -> Option<TextureHandle> {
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

    /// Imagen descargada en segundo plano (solo se pide si `visible`).
    /// Claves usadas: "img:<id>" (foto en burbuja, max 900), "stk:<id>" (sticker, 320),
    /// "full:<id>" (visor, 2000), "mini:<id>" (miniatura local).
    pub fn tex_remota(&mut self, clave: &str, id: &str, m: &Media, max: u32, visible: bool) -> Option<TextureHandle> {
        if let Some(t) = self.tex(clave) {
            return Some(t);
        }
        if visible && !self.pedidas.contains(clave) {
            let mut e = self.estado.lock().unwrap();
            if !e.imagenes_fallidas.contains(clave) && e.fase == Fase::Conectado {
                e.descargando.insert(id.to_string());
                drop(e);
                self.pedidas.insert(clave.to_string());
                self.enviar(Comando::CargarImagen { id: id.to_string(), media: m.clone(), clave: clave.to_string(), max });
            }
        }
        None
    }

    /// Miniatura local de un mensaje (si la hay).
    pub fn tex_miniatura(&mut self, ctx: &egui::Context, id: &str) -> Option<TextureHandle> {
        let ruta = estado::ruta_miniatura(id);
        if !ruta.exists() {
            return None;
        }
        self.tex_archivo(ctx, &format!("mini:{id}"), &ruta, 100)
    }

    pub fn tex_avatar(&mut self, ctx: &egui::Context, jid: &str) -> Option<TextureHandle> {
        let clave = format!("av:{jid}");
        if let Some(t) = self.tex(&clave) {
            return Some(t);
        }
        let ruta = estado::ruta_avatar(jid);
        if ruta.exists() {
            return self.tex_archivo(ctx, &clave, &ruta, 128);
        }
        if jid.is_empty() || jid.ends_with("@broadcast") {
            return None;
        }
        let mut e = self.estado.lock().unwrap();
        if e.fase != Fase::Conectado {
            return None;
        }
        let pedir = match e.avatares.get(jid) {
            None => true,
            Some(Avatar::Error(t)) => t.elapsed() > Duration::from_secs(90),
            Some(Avatar::Listo) => {
                self.pedidas.remove(&clave);
                false
            }
            _ => false,
        };
        if pedir {
            e.avatares.insert(jid.to_string(), Avatar::Pedido);
            drop(e);
            self.enviar(Comando::Avatar { jid: jid.to_string() });
        }
        None
    }

    fn limpiar_texturas(&mut self) {
        const MAX: usize = 160;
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
        let sobran = self.texturas.len() - MAX + 20;
        for (k, _) in v.into_iter().take(sobran) {
            self.texturas.remove(&k);
            self.pedidas.remove(&k);
        }
    }

    /// Avatar redondo: foto de perfil o silueta gris (como WhatsApp).
    pub fn dibujar_avatar(&mut self, ui: &Ui, centro: Pos2, radio: f32, jid: &str) {
        let rect = Rect::from_center_size(centro, Vec2::splat(radio * 2.0));
        if let Some(t) = self.tex_avatar(ui.ctx(), jid) {
            egui::Image::new((t.id(), rect.size()))
                .corner_radius(CornerRadius::same(radio.min(255.0) as u8))
                .paint_at(ui, rect);
            return;
        }
        let p = ui.painter();
        p.circle_filled(centro, radio, AVATAR_FONDO());
        if jid.ends_with("@g.us") {
            iconos::grupo(p, centro, radio * 1.1, Color32::from_rgb(0xa5, 0xa7, 0xa7));
        } else {
            iconos::persona(p, centro, radio * 1.2, Color32::from_rgb(0xa5, 0xa7, 0xa7));
        }
    }
}

// ---------------------------------------------------------------------------
// Audio (notas de voz)
// ---------------------------------------------------------------------------

impl App {
    fn atender_audio(&mut self, ctx: &egui::Context) {
        let listo = {
            let mut e = self.estado.lock().unwrap();
            if e.audio_listo.is_some() { e.audio_listo.take() } else { None }
        };
        if let Some(a) = &listo {
            if std::env::var_os("WHATSAPP_SIN_SONIDO").is_some() {
                eprintln!(
                    "AUDIO_OK id={} muestras={} canales={} duracion={:.1}s",
                    a.id,
                    a.muestras.len(),
                    a.canales,
                    a.muestras.len() as f32 / (a.canales.max(1) as f32 * a.frecuencia as f32)
                );
                return;
            }
        }
        if let Some(a) = listo {
            let v = self.velocidad;
            if let Some(d) = self.salida() {
                if let Some(r) = Reproductor::nuevo(d, a.id, a.muestras, a.canales, a.frecuencia, v) {
                    if let Some(viejo) = self.reproductor.replace(r) {
                        viejo.jugador.stop();
                    }
                }
            }
        }
        if let Some(r) = &self.reproductor {
            if r.jugador.empty() {
                // Terminó: si el siguiente mensaje también es de voz, sigue solo (como WhatsApp).
                let id = r.id.clone();
                self.reproductor = None;
                if let Some((sig, md)) = atajos::voz_siguiente(self, &id) {
                    self.pulsar_audio(&sig, &md);
                }
            } else if !r.jugador.is_paused() {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
    }

    /// Salida de audio (se abre la primera vez que hace falta).
    fn salida(&mut self) -> Option<&rodio::MixerDeviceSink> {
        if self.dispositivo.is_none() {
            match rodio::DeviceSinkBuilder::open_default_sink() {
                Ok(mut d) => {
                    d.log_on_drop(false);
                    self.dispositivo = Some(d);
                }
                Err(e) => self.estado.lock().unwrap().aviso = Some(format!("No hay salida de audio: {e}")),
            }
        }
        self.dispositivo.as_ref()
    }

    /// Siguiente velocidad del mensaje de voz (`+1` más rápido, `-1` más lento, `0` = la próxima en círculo).
    pub fn cambiar_velocidad(&mut self, sentido: i32) {
        let v = sonido::VELOCIDADES;
        let i = v.iter().position(|x| (*x - self.velocidad).abs() < 0.01).unwrap_or(0) as i32;
        let n = v.len() as i32;
        self.velocidad = v[if sentido == 0 { (i + 1) % n } else { (i + sentido).clamp(0, n - 1) } as usize];
        if let (Some(r), Some(d)) = (&mut self.reproductor, &self.dispositivo) {
            let p = r.posicion();
            r.poner(d, p, self.velocidad);
        }
    }

    /// Salta a una parte (0..1) del audio que está sonando.
    pub fn saltar_audio(&mut self, parte: f32) {
        if let (Some(r), Some(d)) = (&mut self.reproductor, &self.dispositivo) {
            let (p, v) = (r.duracion * parte.clamp(0.0, 0.999), r.velocidad);
            r.poner(d, p, v);
        }
    }

    /// Timbre de llamada entrante y tono de espera al llamar.
    fn atender_tono(&mut self, ctx: &egui::Context) {
        let sonando = {
            let e = self.estado.lock().unwrap();
            e.llamada.as_ref().and_then(|l| match l.fase.as_str() {
                "Llamada entrante" if e.datos.chats.get(&l.jid).is_some_and(|c| c.sin_llamadas) => None,
                "Llamada entrante" => Some(true),
                "Sonando…" => Some(false),
                _ => None,
            })
        };
        let sonando = sonando.filter(|entrante| !entrante || crate::notificaciones::llamadas_activadas(ajustes::ajustes_locales(ctx).llamadas_silencio_hasta));
        if self.tono.as_ref().map(|t| t.0) != sonando {
            if let Some((_, j)) = self.tono.take() {
                j.stop();
            }
            if let Some(entrante) = sonando {
                if let Some(d) = self.salida() {
                    self.tono = Some((entrante, rodio::Player::connect_new(d.mixer())));
                }
            }
        }
        if let Some((entrante, j)) = &self.tono {
            if j.empty() {
                j.append(sonido::tono(*entrante));
            }
            ctx.request_repaint_after(Duration::from_millis(400));
        }
    }

    /// Play/pausa de una nota de voz (la descarga si hace falta).
    pub fn pulsar_audio(&mut self, id: &str, m: &Media) {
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
            self.enviar(Comando::Reproducir { id: id.to_string(), media: m.clone() });
        }
    }

    /// (reproduciendo, progreso 0..1, segundos actuales) de un audio.
    pub fn estado_audio(&self, id: &str) -> (bool, f32, f32) {
        match &self.reproductor {
            Some(r) if r.id == id => {
                let pos = r.posicion();
                (!r.jugador.is_paused(), (pos / r.duracion.max(0.1)).clamp(0.0, 1.0), pos)
            }
            _ => (false, 0.0, 0.0),
        }
    }
}

// ---------------------------------------------------------------------------
// Bucle principal y riel lateral
// ---------------------------------------------------------------------------

impl App {
    /// Trae la ventana al frente (desde la bandeja, una notificación u otra instancia).
    pub fn mostrar_ventana(&mut self, ctx: &egui::Context) {
        self.oculta = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    /// Esconde la ventana: la app sigue recibiendo mensajes desde la bandeja.
    pub fn ocultar_ventana(&mut self, ctx: &egui::Context) {
        self.oculta = true;
        self.estado.lock().unwrap().enfocada = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    pub fn salir(&mut self, ctx: &egui::Context) {
        self.saliendo = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Marca un chat como leído sin abrirlo (botón de la notificación).
    pub fn marcar_leido(&mut self, id: &str) {
        let mensajes: Vec<(String, String)> = {
            let mut e = self.estado.lock().unwrap();
            let Some(c) = e.datos.chats.get_mut(id) else { return };
            let v = c.mensajes.iter().rev().filter(|m| !m.de_mi).take(c.no_leidos.clamp(1, 50) as usize).map(|m| (m.id.clone(), m.autor_jid.clone())).collect();
            c.no_leidos = 0;
            e.sucio = true;
            v
        };
        self.leidos_enviados.extend(mensajes.iter().map(|m| m.0.clone()));
        self.enviar(Comando::MarcarLeido { chat: id.to_string(), mensajes });
        self.enviar(Comando::AccionChat { chat: id.to_string(), accion: crate::conexion::AccionChat::MarcarLeido(true) });
        crate::escritorio::cerrar(id);
    }
}

/// Pruebas: `WHATSAPP_CUADROS=1` escribe cada segundo cuántos cuadros se dibujaron, cuánto tardó la
/// interfaz en cada uno (sin contar la GPU) y quién pidió redibujar.
struct Medidor {
    inicio: Instant,
    ctx: egui::Context,
}

impl Medidor {
    fn empezar(ctx: &egui::Context) -> Option<Self> {
        static ACTIVO: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        ACTIVO.get_or_init(|| std::env::var_os("WHATSAPP_CUADROS").is_some()).then(|| Medidor { inicio: Instant::now(), ctx: ctx.clone() })
    }
}

impl Drop for Medidor {
    fn drop(&mut self) {
        type Cuenta = (Option<Instant>, Vec<f32>, HashMap<String, u32>);
        static CUENTA: std::sync::Mutex<Option<Cuenta>> = std::sync::Mutex::new(None);
        let mut g = CUENTA.lock().unwrap_or_else(|e| e.into_inner());
        let c = g.get_or_insert_with(Default::default);
        c.1.push(self.inicio.elapsed().as_secs_f32() * 1000.0);
        for x in self.ctx.repaint_causes() {
            *c.2.entry(format!("{x}")).or_default() += 1;
        }
        if c.0.get_or_insert_with(Instant::now).elapsed().as_secs_f32() >= 1.0 {
            c.1.sort_by(f32::total_cmp);
            let (n, peor) = (c.1.len(), c.1.last().copied().unwrap_or(0.0));
            let mut v: Vec<_> = c.2.iter().collect();
            v.sort_by_key(|x| std::cmp::Reverse(*x.1));
            eprintln!("CUADROS {n}/s · mediana {:.2} ms · peor {peor:.2} ms · {:?}", c.1[n / 2], v.iter().take(4).collect::<Vec<_>>());
            *g = None;
        }
    }
}

impl eframe::App for App {
    /// Lo que tiene que funcionar también con la ventana oculta: notificaciones, bandeja y cierre.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.arrancar_oculta && self.cuadro == 0 {
            // `--oculto`: solo tiene sentido si hay bandeja desde la que volver.
            if crate::escritorio::bandeja_activa() {
                self.arrancar_oculta = false;
                self.ocultar_ventana(ctx);
            } else if self.ultimo_uso.elapsed() > Duration::from_secs(4) {
                self.arrancar_oculta = false;
                self.mostrar_ventana(ctx);
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        crate::notificaciones::atender(self, ctx);
        self.atender_tono(ctx);
        let sin_leer = self.datos_riel().0;
        if self.sin_leer != Some(sin_leer) {
            self.sin_leer = Some(sin_leer);
            crate::escritorio::poner_sin_leer(sin_leer);
            let t = if sin_leer > 0 { format!("({sin_leer}) WhatsApp") } else { "WhatsApp".to_string() };
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(t));
        }
        // Cerrar la ventana = seguir en la bandeja (si hay bandeja y así está en Ajustes > General).
        if ctx.input(|i| i.viewport().close_requested()) && !self.saliendo && crate::escritorio::bandeja_activa() && ajustes::ajustes_locales(ctx).cerrar_a_bandeja {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.ocultar_ventana(ctx);
            ajustes::avisar_bandeja(ctx);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let _medida = Medidor::empezar(ui.ctx());
        self.cuadro += 1;
        if tema::version() != self.tema_version {
            self.tema_version = tema::version();
            aplicar_visuales(ui.ctx());
        }
        let ctx = ui.ctx().clone();
        capas::empezar(&ctx);
        fuentes::atender(&ctx);

        let (listas, animadas) = {
            let mut e = self.estado.lock().unwrap();
            if e.imagenes_listas.is_empty() && e.animaciones_listas.is_empty() {
                Default::default()
            } else {
                (std::mem::take(&mut e.imagenes_listas), std::mem::take(&mut e.animaciones_listas))
            }
        };
        for (clave, img) in listas {
            self.subir(&ctx, clave, img);
        }
        for (clave, cuadros) in animadas {
            self.subir_animacion(&ctx, clave, cuadros);
        }
        self.ctx_anim = Some(ctx.clone());
        self.limpiar_texturas();
        self.atender_audio(&ctx);
        self.atender_foco(&ctx);
        if self.estado.lock().unwrap().bloqueada {
            chats::pantalla_bloqueo(self, &ctx);
            return;
        }
        atajos::atender(self, &ctx);
        self.apuntado = None;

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
            secciones::pantalla_qr(self, ui, &fase);
            return;
        }

        egui::Panel::left("riel")
            .exact_size(64.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(FONDO_RIEL()))
            .show(ui, |ui| self.riel(ui));

        egui::Panel::left("lista")
            .exact_size({
                // Ancho elegido en Personalización (0 = automático).
                let fijo = tema::con(|t| t.ancho_lista);
                if fijo >= 280.0 { fijo.min(ui.available_width() * 0.6) } else { (ui.available_width() * 0.3).clamp(340.0, 480.0) }
            })
            .resizable(false)
            .frame(egui::Frame::new().fill(FONDO()).stroke(Stroke::new(1.0, DIVISOR())))
            .show(ui, |ui| match self.seccion {
                Seccion::Chats => chats::lista(self, ui),
                Seccion::Llamadas => secciones::llamadas_lista(self, ui),
                Seccion::Estados => secciones::estados_lista(self, ui),
                Seccion::Canales => secciones::canales_lista(self, ui),
                Seccion::Comunidades => secciones::comunidades_lista(self, ui),
                Seccion::Ajustes => ajustes::ajustes_lista(self, ui),
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(FONDO()))
            .show(ui, |ui| match self.seccion {
                Seccion::Chats => conversacion::panel(self, ui),
                Seccion::Llamadas => secciones::llamadas_derecha(self, ui),
                Seccion::Estados => secciones::estados_derecha(self, ui),
                Seccion::Canales => secciones::canales_derecha(self, ui),
                Seccion::Comunidades => secciones::comunidades_derecha(self, ui),
                Seccion::Ajustes => ajustes::ajustes_derecha(self, ui),
            });

        // Capas superpuestas.
        conversacion::visor_imagen(self, &ctx);
        secciones::multimedia_modal(self, &ctx);
        secciones::visor_estado(self, &ctx);
        llamada::ventana(self, &ctx);
        dialogo_estado_media(self, &ctx);
        adjuntar::dibujar(self, &ctx);
        grupos::dibujar(self, &ctx);
        listas::dibujar(self, &ctx);
        encuesta::ventana_votos(self, &ctx);
        self.dibujar_aviso(&ctx);
    }
}

impl App {
    /// Anota si la ventana tiene el foco (para contar no leídos) y bloquea la app si lleva mucho sin usarse.
    fn atender_foco(&mut self, ctx: &egui::Context) {
        let (enfocada, usada) = ctx.input(|i| (i.viewport().focused.unwrap_or(true), !i.events.is_empty()));
        if usada {
            self.ultimo_uso = Instant::now();
        }
        let mut e = self.estado.lock().unwrap();
        if e.enfocada != enfocada {
            e.enfocada = enfocada;
        }
        let minutos = e.datos.bloqueo_minutos;
        if minutos > 0 && e.datos.bloqueo_app.is_some() && !e.bloqueada {
            let falta = Duration::from_secs(minutos as u64 * 60).saturating_sub(self.ultimo_uso.elapsed());
            if falta.is_zero() {
                e.bloqueada = true;
            } else {
                ctx.request_repaint_after(falta);
            }
        }
    }

    /// Lo que muestra el riel (contadores e indicadores), recalculado solo cuando algo cambia.
    fn datos_riel(&mut self) -> (usize, bool, bool, String) {
        let cambios = self.estado.cambios();
        // Los estados caducan a las 24 h: se revisa cada minuto aunque no cambie nada.
        let minuto = chrono::Utc::now().timestamp() / 60;
        if let Some((c, m, d)) = &self.cache_riel {
            if *c == cambios && *m == minuto {
                return d.clone();
            }
        }
        let e = self.estado.lock().unwrap();
        let limite = chrono::Utc::now().timestamp() - 24 * 3600;
        let d = (
            e.datos.chats.values().filter(|c| c.no_leidos > 0 && !c.archivado && !c.bloqueado && !c.id.ends_with("@newsletter") && c.id != "status@broadcast").count(),
            e.datos.chats.get("status@broadcast").is_some_and(|c| c.mensajes.iter().any(|m| m.ts >= limite && !m.autor_jid.is_empty() && !m.de_mi && !e.datos.estados_silenciados.contains(&m.autor_jid))),
            e.datos.chats.values().any(|c| c.no_leidos > 0 && c.id.ends_with("@newsletter")),
            e.datos.yo.clone(),
        );
        drop(e);
        self.cache_riel = Some((cambios, minuto, d.clone()));
        d
    }

    fn riel(&mut self, ui: &mut Ui) {
        let r = ui.max_rect();
        let x = r.center().x;
        let (no_leidos, hay_estados, canales_sin_leer, yo) = self.datos_riel();
        type Dib = fn(&egui::Painter, Pos2, f32, Color32);
        let arriba: [(Seccion, Dib, &str); 5] = [
            (Seccion::Chats, iconos::chats, "Chats"),
            (Seccion::Llamadas, iconos::llamada, "Llamadas"),
            (Seccion::Estados, iconos::estados, "Estados"),
            (Seccion::Canales, iconos::canales, "Canales"),
            (Seccion::Comunidades, iconos::comunidades, "Comunidades"),
        ];
        for (i, (sec, dib, nombre)) in arriba.iter().enumerate() {
            let c = pos2(x, r.top() + 30.0 + i as f32 * 44.5);
            let rect = Rect::from_center_size(c, Vec2::splat(40.0));
            let resp = ui.interact(rect, ui.id().with(("riel", i)), Sense::click()).on_hover_text(*nombre);
            let sel = self.seccion == *sec;
            if sel {
                ui.painter().circle_filled(c, 20.0, RIEL_SEL());
            } else if resp.hovered() {
                ui.painter().circle_filled(c, 20.0, HOVER());
            }
            dib(ui.painter(), c, 24.0, if sel { TEXTO() } else { GRIS_ICONO() });
            // Indicadores.
            match sec {
                Seccion::Chats if no_leidos > 0 => {
                    let b = c + vec2(10.0, -10.0);
                    let t = no_leidos.min(99).to_string();
                    let ancho = (t.len() as f32 * 7.0 + 8.0).max(18.0);
                    ui.painter().rect_filled(Rect::from_center_size(b, vec2(ancho, 18.0)), 9.0, VERDE());
                    ui.painter().text(b, Align2::CENTER_CENTER, t, negrita(11.0), Color32::BLACK);
                }
                Seccion::Estados if hay_estados => {
                    ui.painter().circle_filled(c + vec2(11.0, -9.0), 4.5, VERDE());
                }
                Seccion::Canales if canales_sin_leer => {
                    ui.painter().circle_filled(c + vec2(11.0, -9.0), 4.5, VERDE());
                }
                _ => {}
            }
            if resp.clicked() {
                self.seccion = *sec;
                self.busqueda_seccion.clear();
            }
        }
        ui.painter().hline(
            (x - 18.0)..=(x + 18.0),
            r.top() + 30.0 + 4.0 * 44.5 + 33.0,
            Stroke::new(1.0, BORDE()),
        );

        // Meta AI: abre su chat (13135550002).
        let c_ai = pos2(x, r.top() + 30.0 + 4.0 * 44.5 + 65.0);
        let ra = ui.interact(Rect::from_center_size(c_ai, Vec2::splat(40.0)), ui.id().with("riel-ai"), Sense::click());
        if ra.hovered() {
            ui.painter().circle_filled(c_ai, 20.0, HOVER());
        }
        iconos::meta_ai(ui.painter(), c_ai, 24.0, GRIS_ICONO());
        if ra.on_hover_text("Meta AI").clicked() {
            const META_AI: &str = "13135550002@s.whatsapp.net";
            {
                let mut e = self.estado.lock().unwrap();
                let c = e.chat_mut(META_AI);
                if c.nombre.is_none() {
                    c.nombre = Some("Meta AI".into());
                }
            }
            self.seccion = Seccion::Chats;
            self.abrir_chat(META_AI);
        }

        // Selector de cuentas (como Karere): arriba, debajo de Meta AI.
        let c_cuentas = pos2(x, c_ai.y + 48.0);
        let rcu = ui.interact(Rect::from_center_size(c_cuentas, Vec2::splat(40.0)), ui.id().with("riel-cuentas"), Sense::click());
        let id_menu = egui::Id::new("menu_cuentas");
        // Pruebas: WHATSAPP_MENU_CUENTAS=1 lo abre al iniciar.
        static PRUEBA_CUENTAS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if std::env::var_os("WHATSAPP_MENU_CUENTAS").is_some() && !PRUEBA_CUENTAS.swap(true, std::sync::atomic::Ordering::SeqCst) {
            ui.ctx().data_mut(|d| d.insert_temp(id_menu, true));
        }
        let abierto: bool = ui.ctx().data(|d| d.get_temp(id_menu).unwrap_or(false));
        if rcu.hovered() || abierto {
            ui.painter().circle_filled(c_cuentas, 20.0, HOVER());
        }
        dibujar_icono_cuentas(ui.painter(), c_cuentas, GRIS_ICONO());
        if rcu.on_hover_text("Cuentas").clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(id_menu, !abierto));
        }
        if abierto {
            self.menu_cuentas(ui.ctx(), pos2(c_cuentas.x + 30.0, c_cuentas.y - 28.0), true, Rect::from_center_size(c_cuentas, Vec2::splat(40.0)));
        }

        // Abajo: multimedia y perfil/ajustes.
        let c_media = pos2(x, r.bottom() - 74.0);
        let rm = ui.interact(Rect::from_center_size(c_media, Vec2::splat(40.0)), ui.id().with("riel-media"), Sense::click());
        if rm.hovered() || self.multimedia_abierto {
            ui.painter().circle_filled(c_media, 20.0, HOVER());
        }
        iconos::multimedia(ui.painter(), c_media, 24.0, GRIS_ICONO());
        if rm.on_hover_text("Contenido multimedia").clicked() {
            self.multimedia_abierto = !self.multimedia_abierto;
        }
        let c_perfil = pos2(x, r.bottom() - 30.0);
        let rp = ui.interact(Rect::from_center_size(c_perfil, Vec2::splat(40.0)), ui.id().with("riel-perfil"), Sense::click());
        if self.seccion == Seccion::Ajustes {
            ui.painter().circle_filled(c_perfil, 20.0, RIEL_SEL());
        }
        self.dibujar_avatar(ui, c_perfil, 15.0, &yo);
        if rp.on_hover_text("Perfil y ajustes").clicked() {
            self.seccion = Seccion::Ajustes;
        }
    }

    /// Aviso flotante abajo al centro (errores de descarga, etc.).
    fn dibujar_aviso(&mut self, ctx: &egui::Context) {
        let aviso = self.estado.lock().unwrap().aviso.clone();
        let Some(a) = aviso else {
            self.aviso_desde = None;
            return;
        };
        let ahora = Instant::now();
        let desde = *self.aviso_desde.get_or_insert(ahora);
        if ahora.duration_since(desde) > Duration::from_secs(5) {
            self.estado.lock().unwrap().aviso = None;
            self.aviso_desde = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(300));
        let pantalla = ctx.content_rect();
        egui::Area::new(egui::Id::new("aviso"))
            .order(egui::Order::Tooltip)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -90.0))
            .show(ctx, |ui| {
                egui::Frame::new().fill(Color32::from_rgb(0x3b, 0x3d, 0x3d)).corner_radius(8).inner_margin(egui::Margin::symmetric(18, 12)).show(ui, |ui| {
                    ui.set_max_width(pantalla.width() * 0.6);
                    ui.label(egui::RichText::new(a).color(Color32::WHITE).font(fuente(14.0)));
                });
            });
    }
}

/// Foto o video elegido para publicar como estado (falta el comentario, que se pide en la app).
pub static ESTADO_PENDIENTE: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

/// "Fotos y videos" de Estados: abre el explorador de archivos del sistema y, al elegir, la app
/// pide un comentario opcional (`dialogo_estado_media`) y publica el estado para mis contactos.
pub fn elegir_estado_media(app: &mut App) {
    let estado = app.estado.clone();
    std::thread::spawn(move || {
        let filtros: &[crate::sistema::Filtro] = &[("Fotos y videos", &["jpg", "jpeg", "png", "webp", "mp4", "mov", "m4v", "3gp"])];
        match crate::sistema::elegir_archivo("Elige una foto o un video para tu estado", filtros, dirs::picture_dir().as_deref()) {
            Ok(Some(r)) => {
                *ESTADO_PENDIENTE.lock().unwrap() = Some(r);
                estado::redibujar();
            }
            Ok(None) => {}
            Err(e) => {
                estado.lock().unwrap().aviso = Some(e);
                estado::redibujar();
            }
        }
    });
}

/// Diálogo "Añade un comentario" del estado con foto/video elegido.
pub fn dialogo_estado_media(app: &mut App, ctx: &egui::Context) {
    let Some(ruta) = ESTADO_PENDIENTE.lock().unwrap().clone() else { return };
    let id = egui::Id::new("pie_estado_media");
    let mut texto: String = ctx.data(|d| d.get_temp(id).unwrap_or_default());
    let mut enviar = false;
    let mut cerrar = false;
    let pantalla = ctx.content_rect();
    egui::Area::new(egui::Id::new("area_estado_media"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos2(pantalla.center().x - 210.0, pantalla.center().y - 90.0))
        .show(ctx, |ui| {
            egui::Frame::new().fill(FONDO_RIEL()).corner_radius(14).inner_margin(egui::Margin::same(18)).show(ui, |ui| {
                ui.set_width(384.0);
                ui.label(egui::RichText::new("Publicar estado").font(negrita(17.0)).color(TEXTO()));
                ui.add_space(4.0);
                let nombre = ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                ui.label(egui::RichText::new(nombre).font(fuente(13.0)).color(GRIS()));
                ui.add_space(8.0);
                let r = ui.add(egui::TextEdit::singleline(&mut texto).hint_text("Añade un comentario (opcional)").desired_width(f32::INFINITY));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    enviar = true;
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Publicar").color(SOBRE_ACENTO())).fill(VERDE()).corner_radius(18)).clicked() {
                        enviar = true;
                    }
                    if adjuntar::boton_plano(ui, "Cancelar").clicked() {
                        cerrar = true;
                    }
                });
            });
        });
    if enviar {
        app.enviar(Comando::EstadoMedia { ruta, texto: texto.trim().to_string() });
        cerrar = true;
    }
    if capas::esc(ctx, capas::DIALOGO) || cerrar {
        *ESTADO_PENDIENTE.lock().unwrap() = None;
        ctx.data_mut(|d| d.remove::<String>(id));
    } else {
        ctx.data_mut(|d| d.insert_temp(id, texto));
    }
}

/// Icono del selector de cuentas: dos siluetas.
fn dibujar_icono_cuentas(p: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.7, color);
    p.circle_stroke(c + vec2(-4.0, -4.0), 4.0, s);
    p.add(egui::Shape::line(
        (0..=12).map(|i| { let a = std::f32::consts::PI * (1.0 + i as f32 / 12.0); c + vec2(-4.0 + 7.0 * a.cos(), 9.0 + 7.0 * a.sin()) }).collect(),
        s,
    ));
    p.circle_stroke(c + vec2(6.0, -6.0), 3.2, s);
    p.add(egui::Shape::line(
        (0..=10).map(|i| { let a = std::f32::consts::PI * (1.25 + 0.75 * i as f32 / 10.0); c + vec2(6.0 + 5.5 * a.cos(), 4.0 + 5.5 * a.sin()) }).collect(),
        s,
    ));
}

impl App {
    /// Menú de cuentas: lista, cambiar (reinicia la app), eliminar y "Añadir nueva cuenta".
    /// `abajo`: el menú cuelga hacia abajo desde `ancla` (si no, sube). `boton`: el botón que lo abre
    /// (pulsarlo no cuenta como "clic fuera").
    pub(crate) fn menu_cuentas(&mut self, ctx: &egui::Context, ancla: Pos2, abajo: bool, boton: Rect) {
        let cuentas = estado::listar_cuentas();
        let activa = estado::cuenta_activa();
        let alto = 70.0 + cuentas.len() as f32 * 62.0;
        let pos = if abajo {
            let max_y = ctx.content_rect().bottom() - alto - 8.0;
            pos2(ancla.x, ancla.y.min(max_y).max(8.0))
        } else {
            pos2(ancla.x, (ancla.y - alto + 30.0).max(8.0))
        };
        let mut cerrar = false;
        let mut cambiar: Option<u32> = None;
        let mut borrar: Option<u32> = None;
        let area = egui::Area::new(egui::Id::new("area_cuentas")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            egui::Frame::new()
                .fill(FONDO_RIEL())
                .corner_radius(14)
                .stroke(Stroke::new(1.0, DIVISOR()))
                .shadow(egui::Shadow { offset: [0, 4], blur: 18, spread: 0, color: Color32::from_black_alpha(130) })
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(320.0);
                    for c in &cuentas {
                        let (fila, resp) = ui.allocate_exact_size(vec2(320.0, 58.0), Sense::click());
                        let es_activa = c.id == activa;
                        if resp.hovered() || es_activa {
                            ui.painter().rect_filled(fila, 10.0, if es_activa { CAMPO() } else { HOVER() });
                        }
                        let ca = pos2(fila.left() + 28.0, fila.center().y);
                        if c.jid.is_empty() {
                            ui.painter().circle_filled(ca, 19.0, VERDE());
                            ui.painter().text(ca, Align2::CENTER_CENTER, format!("A{}", c.id), negrita(14.0), SOBRE_ACENTO());
                        } else {
                            self.dibujar_avatar(ui, ca, 19.0, &c.jid);
                        }
                        let titulo = if !c.nombre.is_empty() {
                            c.nombre.clone()
                        } else if !c.jid.is_empty() {
                            estado::formatear_numero(c.jid.split('@').next().unwrap_or(""))
                        } else {
                            format!("Cuenta {}", c.id)
                        };
                        let sub = if c.jid.is_empty() {
                            "Esperando el escaneo del QR".to_string()
                        } else if es_activa {
                            format!("Cuenta {} · en uso", c.id)
                        } else {
                            format!("Cuenta {}", c.id)
                        };
                        pintar_linea(ui, pos2(fila.left() + 58.0, fila.center().y - 19.0), &titulo, fuente(15.0), TEXTO(), 320.0 - 58.0 - 44.0);
                        pintar_linea(ui, pos2(fila.left() + 58.0, fila.center().y + 2.0), &sub, fuente(12.5), GRIS(), 320.0 - 58.0 - 44.0);
                        // Papelera (solo cuentas que no están en uso y no son la principal).
                        let mut sobre_papelera = false;
                        if !es_activa && c.id > 1 {
                            let cp = pos2(fila.right() - 22.0, fila.center().y);
                            let rp = ui.interact(Rect::from_center_size(cp, Vec2::splat(30.0)), ui.id().with(("borrar_cuenta", c.id)), Sense::click());
                            sobre_papelera = rp.hovered();
                            iconos::papelera(ui.painter(), cp, 18.0, if rp.hovered() { ROJO() } else { GRIS_ICONO() });
                            if rp.on_hover_text("Eliminar esta cuenta de este equipo").clicked() {
                                borrar = Some(c.id);
                            }
                        } else if es_activa {
                            ui.painter().circle_filled(pos2(fila.right() - 22.0, fila.center().y), 5.0, VERDE());
                        }
                        if resp.clicked() && !es_activa && !sobre_papelera {
                            cambiar = Some(c.id);
                        }
                    }
                    ui.add_space(6.0);
                    let (fila, resp) = ui.allocate_exact_size(vec2(320.0, 44.0), Sense::click());
                    ui.painter().rect_filled(fila, 10.0, if resp.hovered() { CAMPO() } else { HOVER() });
                    ui.painter().text(fila.center(), Align2::CENTER_CENTER, "+  Añadir nueva cuenta", negrita(14.5), TEXTO());
                    if resp.clicked() {
                        let id = estado::nueva_cuenta();
                        // Si ya estás en la cuenta vacía (pantalla del QR), no hay nada que cambiar.
                        if id != activa {
                            cambiar = Some(id);
                        } else {
                            cerrar = true;
                        }
                    }
                });
        });
        let en_boton = ctx.input(|i| i.pointer.interact_pos().is_some_and(|p| boton.contains(p)));
        if capas::esc(ctx, capas::DIALOGO) || (ctx.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() && !en_boton) {
            cerrar = true;
        }
        if let Some(id) = borrar {
            match estado::eliminar_cuenta(id) {
                Ok(()) => self.estado.lock().unwrap().aviso = Some("Cuenta eliminada de este equipo".into()),
                Err(e) => self.estado.lock().unwrap().aviso = Some(e),
            }
        }
        if let Some(id) = cambiar {
            // Guarda los chats de esta cuenta antes de reiniciar.
            crate::envios::terminar_de_preparar();
            self.estado.lock().unwrap().sucio = true;
            estado::guardar(&self.estado);
            estado::cambiar_a_cuenta(id);
        }
        if cerrar {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("menu_cuentas"), false));
        }
    }
}
