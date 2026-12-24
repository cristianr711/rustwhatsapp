//! Perfil y Ajustes (sección 10 de `INVENTARIO_WHATSAPP_WEB.md`), con el aspecto de WhatsApp Web.
//!
//! - `ajustes_lista`  : panel izquierdo. La pantalla principal se reemplaza por sub-pantallas
//!                      con cabecera "← Título" (como los paneles que se deslizan en WhatsApp Web).
//! - `ajustes_derecha`: panel principal (tarjeta por defecto, vista previa del estilo o vacío).
//!
//! La navegación y los diálogos se guardan en la memoria de egui. Los ajustes que no existen en el
//! protocolo (tema, notificaciones, descargas…) se guardan en `AjustesLocales`: en memoria de egui y,
//! además, en `ajustes_ui.json` dentro de la carpeta de datos para que sobrevivan al reinicio.
//!
//! Regla general: copiar del estado compartido lo necesario y soltar el candado ANTES de dibujar.

#![allow(clippy::too_many_arguments)]

use std::hash::Hash;
use std::path::PathBuf;

use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, CursorIcon, FontId, Id, Key, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

use super::{
    App, AZUL_VISTO, BURBUJA_OTRO, CAMPO, CHIP_SEL, CHIP_SEL_TEXTO, DIVISOR, FONDO, FONDO_RIEL, GRIS, GRIS_ICONO, HORA_BURBUJA,
    HOVER, ROJO, Seccion, TEXTO, VERDE, boton_icono, fuente, hora_corta, iconos, negrita, pintar_linea,
};
use super::capas;
use super::tema::{self, FondoChat, Rgba, Tema};
use crate::conexion::Comando;

type Icono = fn(&Painter, Pos2, f32, Color32);

/// Versión que se muestra en "Ayuda y comentarios".
const VERSION: &str = "WhatsApp Rust 0.2 · By Cris";
const MAS_INFO_URL: &str = "https://faq.whatsapp.com/";

/// Colores de las ilustraciones (iguales a secciones.rs).
const VERDE_CLARO: Color32 = Color32::from_rgb(0xd9, 0xfd, 0xd3);
const CREMA: Color32 = Color32::from_rgb(0xfc, 0xf5, 0xeb);
const TRAZO: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x1b);
const VERDE_OSCURO: Color32 = Color32::from_rgb(0x0a, 0x7a, 0x45);

// Claves de la memoria de egui.
const CLAVE_PANTALLA: &str = "aj2_pantalla";
const CLAVE_MODAL: &str = "aj2_modal";
const CLAVE_LOCALES: &str = "aj2_locales";
const CLAVE_EDITANDO: &str = "aj2_editando";
const CLAVE_BUFFER: &str = "aj2_buffer";
const CLAVE_ENFOCAR: &str = "aj2_enfocar";
const CLAVE_SUBIR_FOTO: &str = "aj2_subir_foto";
const CLAVE_RUTA_FOTO: &str = "aj2_ruta_foto";
const CLAVE_INFO_PEDIDA: &str = "aj2_info_pedida";
const CLAVE_BUSCAR_CONTACTO: &str = "aj2_buscar_contacto";
const CLAVE_CODIGO1: &str = "aj2_codigo1";
const CLAVE_CODIGO2: &str = "aj2_codigo2";

// ---------------------------------------------------------------------------
// Ajustes locales (no existen en el protocolo o solo afectan a este equipo)
// ---------------------------------------------------------------------------

/// Ajustes que se guardan en este equipo. Otros módulos pueden leerlos con [`ajustes_locales`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AjustesLocales {
    /// 0 = Claro, 1 = Oscuro, 2 = Predeterminado del sistema.
    pub tema: u8,
    /// Índice en `ESTILOS`.
    pub estilo_chat: usize,
    /// Color de burbuja propio (índice en `ESTILOS`), si se personalizó.
    pub color_burbuja: Option<usize>,
    /// Color de fondo sólido (índice en `ESTILOS`), si se personalizó.
    pub color_fondo: Option<usize>,
    /// "Dibujos de WhatsApp" en el fondo.
    pub dibujos: bool,
    pub subida_hd: bool,
    pub descarga_hd: bool,
    pub descarga_fotos: bool,
    pub descarga_audio: bool,
    pub descarga_videos: bool,
    pub descarga_documentos: bool,
    pub ortografia: bool,
    pub emojis_texto: bool,
    pub enter_envia: bool,
    /// Notificaciones por tipo: [Mensajes, Grupos, Estados].
    pub notif_mostrar: [bool; 3],
    pub notif_reacciones: [bool; 3],
    pub notif_sonido: [bool; 3],
    /// Llamadas: 0 = activadas, `i64::MAX` = desactivadas siempre, otro = desactivadas hasta ese ts.
    pub llamadas_silencio_hasta: i64,
    /// Índice en `TONOS`.
    pub tono_llamadas: usize,
    pub vista_previa: bool,
    pub sonido_salientes: bool,
    pub sincronizacion: bool,
    pub notif_seguridad: bool,
    pub beta: bool,
    /// Tarjeta "Elige las notificaciones" cerrada.
    pub sugerencia_cerrada: bool,
    /// Duración predeterminada de los mensajes temporales (segundos, 0 = desactivados).
    pub temporales_predeterminado: u32,
    /// Privacidad de estados: 0 Mis contactos, 1 Mis contactos excepto…, 2 Solo compartir con…, 3 Mejores amigos.
    pub estado_audiencia: u8,
    pub historia_facebook: bool,
    pub historia_instagram: bool,
    pub bloquear_desconocidos: bool,
    pub proteger_ip: bool,
    pub sin_vistas_previas: bool,
    pub bloqueo_app: bool,
    /// Sin marcar, la sesión se cierra (y se borran los chats de este equipo) al salir de la app.
    pub mantener_sesion: bool,
    /// Al cerrar la ventana, seguir abierto en la bandeja del sistema.
    pub cerrar_a_bandeja: bool,
    /// Ya se explicó que la app sigue en la bandeja.
    pub bandeja_explicada: bool,
}

impl Default for AjustesLocales {
    fn default() -> Self {
        Self {
            tema: 2,
            estilo_chat: 0,
            color_burbuja: None,
            color_fondo: None,
            dibujos: true,
            subida_hd: false,
            descarga_hd: false,
            descarga_fotos: true,
            descarga_audio: true,
            descarga_videos: false,
            descarga_documentos: false,
            ortografia: true,
            emojis_texto: true,
            enter_envia: true,
            notif_mostrar: [true; 3],
            notif_reacciones: [false; 3],
            notif_sonido: [true; 3],
            llamadas_silencio_hasta: 0,
            tono_llamadas: 0,
            vista_previa: true,
            sonido_salientes: false,
            sincronizacion: false,
            notif_seguridad: true,
            beta: false,
            sugerencia_cerrada: false,
            temporales_predeterminado: 0,
            estado_audiencia: 1,
            historia_facebook: false,
            historia_instagram: false,
            bloquear_desconocidos: false,
            proteger_ip: false,
            sin_vistas_previas: false,
            bloqueo_app: false,
            mantener_sesion: true,
            cerrar_a_bandeja: true,
            bandeja_explicada: false,
        }
    }
}

fn ruta_locales() -> PathBuf {
    crate::estado::dir_datos().join("ajustes_ui.json")
}

/// Ajustes locales actuales (se cargan del disco la primera vez).
pub fn ajustes_locales(ctx: &egui::Context) -> AjustesLocales {
    if let Some(a) = leer::<AjustesLocales>(ctx, CLAVE_LOCALES) {
        return a;
    }
    let a: AjustesLocales = std::fs::read(ruta_locales())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    crate::media::SUBIDA_HD.store(a.subida_hd, std::sync::atomic::Ordering::Relaxed);
    guardar(ctx, CLAVE_LOCALES, a.clone());
    a
}

/// ¿Se muestran las notificaciones de mensajes y llamadas?
pub fn notificaciones_activas(ctx: &egui::Context) -> bool {
    let l = ajustes_locales(ctx);
    l.notif_mostrar[0] && crate::notificaciones::llamadas_activadas(l.llamadas_silencio_hasta)
}

pub fn activar_notificaciones(ctx: &egui::Context) {
    let mut l = ajustes_locales(ctx);
    l.notif_mostrar = [true; 3];
    l.llamadas_silencio_hasta = 0;
    guardar_locales(ctx, &l);
}

/// La primera vez que la ventana se esconde en la bandeja, se avisa de que la app sigue abierta.
pub fn avisar_bandeja(ctx: &egui::Context) {
    let mut l = ajustes_locales(ctx);
    if !l.bandeja_explicada {
        l.bandeja_explicada = true;
        guardar_locales(ctx, &l);
        crate::notificaciones::simple("WhatsApp sigue abierto", "Lo encuentras en la bandeja del sistema. Para cerrarlo del todo, clic derecho en su ícono > Salir.");
    }
}

pub(super) fn guardar_locales(ctx: &egui::Context, a: &AjustesLocales) {
    crate::media::SUBIDA_HD.store(a.subida_hd, std::sync::atomic::Ordering::Relaxed);
    guardar(ctx, CLAVE_LOCALES, a.clone());
    if let Ok(b) = serde_json::to_vec_pretty(a) {
        let tmp = ruta_locales().with_extension("json.tmp");
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(tmp, ruta_locales());
        }
    }
}

fn colores_de(l: &AjustesLocales) -> (Color32, Color32, bool) {
    let est = ESTILOS.get(l.estilo_chat).unwrap_or(&ESTILOS[0]);
    let fondo = l.color_fondo.and_then(|i| ESTILOS.get(i)).map(|e| e.1).unwrap_or(est.1);
    let burbuja = l.color_burbuja.and_then(|i| ESTILOS.get(i)).map(|e| e.2).unwrap_or(est.2);
    (fondo, burbuja, l.dibujos)
}

/// (nombre, fondo, burbuja propia). El primero es el aspecto actual de la app.
const ESTILOS: &[(&str, Color32, Color32)] = &[
    ("Verde oscuro", Color32::from_rgb(0x16, 0x17, 0x17), Color32::from_rgb(0x14, 0x4d, 0x37)),
    ("Azul oscuro", Color32::from_rgb(0x0f, 0x1a, 0x24), Color32::from_rgb(0x1d, 0x3c, 0x5a)),
    ("Gris medio", Color32::from_rgb(0x1c, 0x1c, 0x1c), Color32::from_rgb(0x4a, 0x4a, 0x4a)),
    ("Azul marino oscuro", Color32::from_rgb(0x0d, 0x14, 0x22), Color32::from_rgb(0x1f, 0x2f, 0x55)),
    ("Morado oscuro", Color32::from_rgb(0x17, 0x10, 0x1f), Color32::from_rgb(0x3e, 0x24, 0x5c)),
    ("Verde WhatsApp oscuro", Color32::from_rgb(0x0b, 0x14, 0x1a), Color32::from_rgb(0x00, 0x5c, 0x4b)),
    ("Morado medio", Color32::from_rgb(0x1a, 0x14, 0x24), Color32::from_rgb(0x5b, 0x3f, 0x8c)),
    ("Naranja oscuro", Color32::from_rgb(0x1f, 0x15, 0x0e), Color32::from_rgb(0x7a, 0x3e, 0x12)),
    ("Verde azulado oscuro", Color32::from_rgb(0x0c, 0x1a, 0x1a), Color32::from_rgb(0x0f, 0x4f, 0x4f)),
    ("Verde oliva", Color32::from_rgb(0x17, 0x19, 0x0e), Color32::from_rgb(0x4b, 0x55, 0x1f)),
    ("Rojo oscuro", Color32::from_rgb(0x1f, 0x0e, 0x10), Color32::from_rgb(0x6e, 0x1c, 0x24)),
    ("Gris azulado oscuro", Color32::from_rgb(0x12, 0x17, 0x1c), Color32::from_rgb(0x34, 0x45, 0x55)),
    ("Morado rojizo oscuro", Color32::from_rgb(0x1c, 0x0f, 0x18), Color32::from_rgb(0x5e, 0x1f, 0x4a)),
    ("Marrón oscuro", Color32::from_rgb(0x1a, 0x13, 0x0e), Color32::from_rgb(0x4e, 0x34, 0x22)),
    ("Azul verdoso oscuro", Color32::from_rgb(0x0b, 0x17, 0x1c), Color32::from_rgb(0x0f, 0x46, 0x5c)),
    ("Azul índigo oscuro", Color32::from_rgb(0x11, 0x11, 0x22), Color32::from_rgb(0x30, 0x30, 0x7a)),
    ("Verde grisáceo oscuro", Color32::from_rgb(0x13, 0x18, 0x15), Color32::from_rgb(0x3a, 0x4d, 0x42)),
    ("Marrón rojizo oscuro", Color32::from_rgb(0x1c, 0x10, 0x0d), Color32::from_rgb(0x5c, 0x2a, 0x1e)),
    ("Gris oscuro", Color32::from_rgb(0x12, 0x12, 0x12), Color32::from_rgb(0x30, 0x30, 0x30)),
    ("Marrón medio", Color32::from_rgb(0x1e, 0x18, 0x12), Color32::from_rgb(0x6b, 0x4f, 0x36)),
];

const TONOS: &[&str] = &[
    "Predeterminado",
    "Ninguno (silencio)",
    "Revoloteo",
    "Ritmo",
    "Ondas",
    "Expedición",
    "Percusión",
    "Susurro",
    "Pulsación",
    "Praderas",
    "Burbujas",
    "Carnaval",
];

// ---------------------------------------------------------------------------
// Navegación
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
enum Pantalla {
    Principal,
    Perfil,
    General,
    NombreUsuario,
    Cuenta,
    Seguridad,
    InformeCuenta,
    Privacidad,
    PrivUltVez,
    PrivFoto,
    PrivInfo,
    PrivEstado,
    PrivTemporales,
    PrivGrupos,
    PrivLlamadas,
    PrivBloqueados,
    PrivBloquearNuevo,
    PrivBloqueoApp,
    PrivRestringidos,
    Chats,
    ChatsEstilo,
    ChatsEstilos,
    ChatsBurbuja,
    ChatsFondo,
    ChatsSubida,
    ChatsDescarga,
    ChatsDescargaAuto,
    /// Ajustes → Personalización (temas, acento, fondo del chat, tamaños).
    Personalizacion,
    Notificaciones,
    NotifMensajes,
    NotifGrupos,
    NotifEstados,
    NotifLlamadas,
    Ayuda,
}

impl Pantalla {
    fn padre(self) -> Pantalla {
        use Pantalla::*;
        match self {
            Principal | Perfil | General | Cuenta | Privacidad | Chats | Personalizacion | Notificaciones | Ayuda => Principal,
            NombreUsuario => Perfil,
            Seguridad | InformeCuenta => Cuenta,
            PrivBloquearNuevo => PrivBloqueados,
            PrivUltVez | PrivFoto | PrivInfo | PrivEstado | PrivTemporales | PrivGrupos | PrivLlamadas | PrivBloqueados | PrivBloqueoApp
            | PrivRestringidos => Privacidad,
            ChatsEstilos | ChatsBurbuja | ChatsFondo => ChatsEstilo,
            ChatsEstilo | ChatsSubida | ChatsDescarga | ChatsDescargaAuto => Chats,
            NotifMensajes | NotifGrupos | NotifEstados | NotifLlamadas => Notificaciones,
        }
    }

    /// Sección de primer nivel a la que pertenece.
    fn raiz(self) -> Pantalla {
        let mut p = self;
        while p.padre() != Pantalla::Principal {
            p = p.padre();
        }
        p
    }

    fn titulo(self) -> &'static str {
        use Pantalla::*;
        match self {
            Principal => "Ajustes",
            Perfil => "Perfil",
            General => "General",
            NombreUsuario => "Nombre de usuario",
            Cuenta => "Cuenta",
            Seguridad => "Seguridad",
            InformeCuenta => "Solicita información de la cuenta",
            Privacidad => "Privacidad",
            PrivUltVez => "Hora de últ. vez y En línea",
            PrivFoto => "Foto del perfil",
            PrivInfo => "Info.",
            PrivEstado => "Privacidad de estados",
            PrivTemporales => "Duración predeterminada de los mensajes",
            PrivGrupos => "Grupos",
            PrivLlamadas => "Llamadas",
            PrivBloqueados => "Contactos bloqueados",
            PrivBloquearNuevo => "Añadir contacto bloqueado",
            PrivBloqueoApp => "Bloqueo de aplicación",
            PrivRestringidos => "Chats restringidos",
            Chats => "Chats",
            ChatsEstilo => "Estilo del chat",
            ChatsEstilos => "Estilos",
            ChatsBurbuja => "Burbuja de chat",
            ChatsFondo => "Fondo",
            ChatsSubida => "Calidad de subida de los archivos multimedia",
            ChatsDescarga => "Calidad de descarga automática",
            ChatsDescargaAuto => "Descarga automática de archivos multimedia",
            Personalizacion => "Personalización",
            Notificaciones => "Notificaciones",
            NotifMensajes => "Mensajes",
            NotifGrupos => "Grupos",
            NotifEstados => "Estados",
            NotifLlamadas => "Llamadas",
            Ayuda => "Ayuda y comentarios",
        }
    }
}

/// Diálogos modales de Ajustes (solo uno a la vez).
#[derive(Clone, Debug, PartialEq)]
enum Modal {
    /// "Estilo" (tema) con la opción marcada provisionalmente.
    Tema(u8),
    Atajos,
    Salir,
    Bloqueo { jid: String, nombre: String, bloquear: bool },
    VerFoto,
}

/// Destino de un resultado del buscador de Ajustes.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Destino {
    Ir(Pantalla),
    Tema,
    Atajos,
    Salir,
}

fn pantalla(ctx: &egui::Context) -> Pantalla {
    leer::<Pantalla>(ctx, CLAVE_PANTALLA).unwrap_or(Pantalla::Principal)
}

/// Cambia de pantalla y pide al servidor los datos que hagan falta.
fn ir(app: &App, ctx: &egui::Context, destino: Pantalla) {
    let actual = pantalla(ctx);
    guardar(ctx, CLAVE_PANTALLA, destino);
    guardar(ctx, CLAVE_EDITANDO, None::<u8>);
    if destino.raiz() == Pantalla::Privacidad && actual.raiz() != Pantalla::Privacidad {
        app.enviar(Comando::LeerPrivacidad);
        app.enviar(Comando::LeerBloqueados);
    } else if destino == Pantalla::PrivBloqueados && actual == Pantalla::Privacidad {
        app.enviar(Comando::LeerBloqueados);
    }
}

fn modal_actual(ctx: &egui::Context) -> Option<Modal> {
    leer::<Option<Modal>>(ctx, CLAVE_MODAL).flatten()
}

fn abrir_modal(ctx: &egui::Context, m: Modal) {
    guardar(ctx, CLAVE_MODAL, Some(m));
}

fn cerrar_modal(ctx: &egui::Context) {
    guardar(ctx, CLAVE_MODAL, None::<Modal>);
}

// ---------------------------------------------------------------------------
// Utilidades
// ---------------------------------------------------------------------------

fn leer<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, clave: &str) -> Option<T> {
    ctx.memory_mut(|m| m.data.get_temp::<T>(Id::new(clave)))
}

fn guardar<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, clave: &str, v: T) {
    ctx.memory_mut(|m| m.data.insert_temp(Id::new(clave), v));
}

fn aviso(app: &App, texto: &str) {
    app.estado.lock().unwrap().aviso = Some(texto.to_string());
}

fn abrir_url(app: &App, url: &str) {
    if open::that_detached(url).is_err() {
        aviso(app, "No se pudo abrir el navegador");
    }
}

fn aclarar(c: Color32) -> Color32 {
    Color32::from_rgb(c.r().saturating_add(20), c.g().saturating_add(20), c.b().saturating_add(20))
}

fn ancho_texto(p: &Painter, texto: &str, f: FontId) -> f32 {
    p.layout_no_wrap(texto.to_string(), f, TEXTO()).size().x
}

/// Minúsculas y sin tildes (para el buscador).
fn normalizar(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'ï' => 'i',
            'ó' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'ü' => 'u',
            _ => c,
        })
        .collect()
}

/// "+57 300…" a partir de mi jid (quita "@…" y ":dispositivo").
fn numero_de(jid: &str) -> String {
    let u = jid.split('@').next().unwrap_or("");
    let u = u.split(':').next().unwrap_or("");
    if u.is_empty() { String::new() } else { format!("+{u}") }
}

/// Mi jid sin dispositivo ("573…@s.whatsapp.net").
fn mi_jid(yo: &str) -> String {
    let u = yo.split('@').next().unwrap_or("");
    let u = u.split(':').next().unwrap_or("");
    if u.is_empty() { String::new() } else { format!("{u}@s.whatsapp.net") }
}

/// (mi nombre, mi jid tal cual, mi "Info.")
fn datos_perfil(app: &App) -> (String, String, String) {
    let e = app.estado.lock().unwrap();
    let yo = e.datos.yo.clone();
    let info = e.info_contactos.get(&mi_jid(&yo)).map(|i| i.info.clone()).unwrap_or_default();
    (e.datos.mi_nombre.clone(), yo, info)
}

/// Pide mi "Info." una vez por sesión.
fn pedir_mi_info(app: &App, ctx: &egui::Context) {
    if leer::<bool>(ctx, CLAVE_INFO_PEDIDA).unwrap_or(false) {
        return;
    }
    let (jid, falta, conectado) = {
        let e = app.estado.lock().unwrap();
        let j = mi_jid(&e.datos.yo);
        let falta = !e.info_contactos.contains_key(&j);
        (j, falta, e.fase == crate::estado::Fase::Conectado)
    };
    if jid.is_empty() || !conectado {
        return;
    }
    guardar(ctx, CLAVE_INFO_PEDIDA, true);
    if falta {
        app.enviar(Comando::InfoContacto { jid });
    }
}

fn etiqueta_privacidad(v: &str) -> &'static str {
    match v {
        "all" => "Todos",
        "contacts" => "Mis contactos",
        "contact_blacklist" => "Mis contactos, excepto…",
        "none" => "Nadie",
        "match_last_seen" => "Igual que la hora de últ. vez",
        "known" => "Contactos conocidos",
        _ => "",
    }
}

fn etiqueta_audiencia(a: u8) -> &'static str {
    match a {
        0 => "Mis contactos",
        1 => "Mis contactos, excepto…",
        2 => "Solo compartir con…",
        _ => "Mejores amigos",
    }
}

fn etiqueta_temporal(s: u32) -> &'static str {
    match s {
        0 => "No",
        86_400 => "24 horas",
        604_800 => "7 días",
        _ => "90 días",
    }
}

fn etiqueta_tema(t: u8) -> &'static str {
    match t {
        0 => "Claro",
        1 => "Oscuro",
        _ => "Predeterminado del sistema",
    }
}

/// Cambia un ajuste de privacidad (optimista en local + comando al servidor).
fn cambiar_privacidad(app: &App, ajuste: &str, valor: &str) {
    app.estado.lock().unwrap().privacidad.insert(ajuste.to_string(), valor.to_string());
    app.enviar(Comando::CambiarPrivacidad { ajuste: ajuste.to_string(), valor: valor.to_string() });
    if valor == "contact_blacklist" {
        aviso(app, "La lista de contactos excluidos se edita en tu teléfono");
    }
}

fn llamadas_activadas(l: &AjustesLocales) -> bool {
    l.llamadas_silencio_hasta == 0 || (l.llamadas_silencio_hasta != i64::MAX && l.llamadas_silencio_hasta < chrono::Utc::now().timestamp())
}

// ---------------------------------------------------------------------------
// Widgets
// ---------------------------------------------------------------------------

/// Qué va a la izquierda de una fila.
#[derive(Clone, Copy)]
enum Izq {
    Nada,
    Icono(Icono),
    Radio(bool),
}

/// Qué va a la derecha de una fila.
#[derive(Clone, Copy, PartialEq)]
enum Derecha {
    Nada,
    Chevron,
    /// (encendido, habilitado)
    Interruptor(bool, bool),
}

/// Chevron izquierda (-1) o derecha (+1).
fn chevron(p: &Painter, c: Pos2, dir: f32, tam: f32, color: Color32) {
    let h = tam * 0.28;
    let st = Stroke::new(2.0, color);
    p.line_segment([c + vec2(-h * 0.5 * dir, -h), c + vec2(h * 0.5 * dir, 0.0)], st);
    p.line_segment([c + vec2(h * 0.5 * dir, 0.0), c + vec2(-h * 0.5 * dir, h)], st);
}

/// Interruptor al estilo WhatsApp 2025.
fn dibujar_interruptor(p: &Painter, centro: Pos2, on: bool, activo: bool) {
    let r = Rect::from_center_size(centro, vec2(38.0, 22.0));
    if on {
        let fondo = if activo { VERDE() } else { VERDE().gamma_multiply(0.35) };
        p.rect_filled(r, 11.0, fondo);
        p.circle_filled(pos2(r.right() - 11.0, r.center().y), 7.5, FONDO());
    } else {
        let col = if activo { GRIS() } else { GRIS().gamma_multiply(0.45) };
        p.rect_stroke(r, 11.0, Stroke::new(1.5, col), egui::StrokeKind::Inside);
        p.circle_filled(pos2(r.left() + 11.0, r.center().y), 6.0, col);
    }
}

fn dibujar_radio(p: &Painter, c: Pos2, sel: bool) {
    if sel {
        p.circle_stroke(c, 9.0, Stroke::new(2.0, VERDE()));
        p.circle_filled(c, 5.0, VERDE());
    } else {
        p.circle_stroke(c, 9.0, Stroke::new(2.0, GRIS()));
    }
}

/// Fila de ajuste genérica: izquierda (icono/radio), título, subtítulo multilínea y control a la derecha.
fn fila_ajuste(ui: &mut Ui, izq: Izq, titulo: &str, sub: Option<&str>, derecha: Derecha, color_titulo: Color32) -> Response {
    let ancho = ui.available_width();
    let x_txt = match izq {
        Izq::Nada => 30.0,
        _ => 72.0,
    };
    let reserva = match derecha {
        Derecha::Nada => 24.0,
        Derecha::Chevron => 52.0,
        Derecha::Interruptor(..) => 76.0,
    };
    let w_txt = (ancho - x_txt - reserva).max(60.0);
    let g_tit = ui.painter().layout(titulo.to_string(), fuente(16.0), color_titulo, w_txt);
    let g_sub = sub.filter(|s| !s.is_empty()).map(|s| ui.painter().layout(s.to_string(), fuente(14.0), GRIS(), w_txt));
    let h_tit = g_tit.size().y;
    let alto_txt = h_tit + g_sub.as_ref().map(|g| g.size().y + 3.0).unwrap_or(0.0);
    let alto = (alto_txt + 28.0).max(if matches!(izq, Izq::Icono(_)) { 66.0 } else { 56.0 });
    let activo = !matches!(derecha, Derecha::Interruptor(_, false));
    let (ext, resp) = ui.allocate_exact_size(vec2(ancho, alto), if activo { Sense::click() } else { Sense::hover() });
    let int = ext.shrink2(vec2(10.0, 0.0));
    let p = ui.painter();
    if activo && resp.hovered() {
        p.rect_filled(int, 10.0, HOVER());
    }
    match izq {
        Izq::Icono(ic) => ic(p, pos2(ext.left() + 37.0, ext.center().y), 22.0, if color_titulo == ROJO() { ROJO() } else { GRIS_ICONO() }),
        Izq::Radio(sel) => dibujar_radio(p, pos2(ext.left() + 37.0, ext.center().y), sel),
        Izq::Nada => {}
    }
    let y0 = ext.center().y - alto_txt / 2.0;
    p.galley(pos2(ext.left() + x_txt, y0), g_tit, color_titulo);
    if let Some(g) = g_sub {
        p.galley(pos2(ext.left() + x_txt, y0 + h_tit + 3.0), g, GRIS());
    }
    match derecha {
        Derecha::Chevron => chevron(p, pos2(ext.right() - 32.0, ext.center().y), 1.0, 22.0, GRIS_ICONO()),
        Derecha::Interruptor(on, hab) => dibujar_interruptor(p, pos2(ext.right() - 46.0, ext.center().y), on, hab),
        Derecha::Nada => {}
    }
    if activo { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

/// Fila con interruptor. Devuelve true si cambió.
fn fila_interruptor(ui: &mut Ui, titulo: &str, sub: Option<&str>, valor: &mut bool, habilitado: bool) -> bool {
    let r = fila_ajuste(ui, Izq::Nada, titulo, sub, Derecha::Interruptor(*valor, habilitado), if habilitado { TEXTO() } else { GRIS() });
    if habilitado && r.clicked() {
        *valor = !*valor;
        true
    } else {
        false
    }
}

/// Fila con opción redonda. Devuelve true si se pulsó.
fn fila_radio(ui: &mut Ui, titulo: &str, sub: Option<&str>, sel: bool) -> bool {
    fila_ajuste(ui, Izq::Radio(sel), titulo, sub, Derecha::Nada, TEXTO()).clicked()
}

/// Fila de navegación (título + valor gris debajo + ›).
fn fila_nav(ui: &mut Ui, icono: Option<Icono>, titulo: &str, sub: Option<&str>) -> bool {
    let izq = icono.map(Izq::Icono).unwrap_or(Izq::Nada);
    fila_ajuste(ui, izq, titulo, sub, Derecha::Chevron, TEXTO()).clicked()
}

/// Encabezado de grupo ("Quién puede ver mi información personal").
fn grupo(ui: &mut Ui, texto: &str, color: Color32) {
    let w = ui.available_width() - 60.0;
    let g = ui.painter().layout(texto.to_string(), fuente(14.5), color, w.max(60.0));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 26.0), Sense::hover());
    ui.painter().galley(pos2(r.left() + 30.0, r.bottom() - 8.0 - g.size().y), g, color);
}

/// Nota gris (con enlace verde "Más información" opcional al final).
fn nota(app: &App, ui: &mut Ui, texto: &str, enlace: Option<&str>) {
    let w = (ui.available_width() - 60.0).max(60.0);
    let mut job = LayoutJob::default();
    job.append(texto, 0.0, TextFormat { font_id: fuente(13.5), color: GRIS(), ..Default::default() });
    if enlace.is_some() {
        job.append(" Más información", 0.0, TextFormat { font_id: fuente(13.5), color: VERDE(), ..Default::default() });
    }
    job.wrap.max_width = w;
    let g = ui.painter().layout_job(job);
    let sentido = if enlace.is_some() { Sense::click() } else { Sense::hover() };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 18.0), sentido);
    ui.painter().galley(pos2(r.left() + 30.0, r.top() + 9.0), g, GRIS());
    if let Some(url) = enlace {
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            abrir_url(app, url);
        }
    }
}

fn separador(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 13.0), Sense::hover());
    ui.painter().hline((r.left() + 30.0)..=(r.right() - 20.0), r.center().y, Stroke::new(1.0, DIVISOR()));
}

/// Párrafo de texto centrado (ilustraciones de Seguridad, etc.).
fn parrafo_centrado(ui: &mut Ui, texto: &str, f: FontId, color: Color32) {
    let w = (ui.available_width() - 60.0).max(60.0);
    let mut job = LayoutJob::simple(texto.to_string(), f, color, w);
    job.halign = egui::Align::Center;
    let g = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 10.0), Sense::hover());
    ui.painter().galley(pos2(r.center().x, r.top() + 5.0), g, color);
}

/// Píldora clicable con texto centrado.
fn pildora(ui: &mut Ui, rect: Rect, id: impl Hash + std::fmt::Debug, fondo: Color32, texto: &str, f: FontId, color: Color32, borde: Option<Color32>) -> Response {
    let r = ui.interact(rect, ui.id().with(id), Sense::click());
    ui.painter().rect_filled(rect, rect.height() / 2.0, if r.hovered() { aclarar(fondo) } else { fondo });
    if let Some(b) = borde {
        ui.painter().rect_stroke(rect, rect.height() / 2.0, Stroke::new(1.0, b), egui::StrokeKind::Inside);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, texto, f, color);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Cabecera de sub-pantalla "← Título". Devuelve su rectángulo (para iconos extra a la derecha).
fn cabecera_atras(app: &App, ui: &mut Ui, ctx: &egui::Context, p: Pantalla) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    if boton_icono(ui, pos2(rect.left() + 32.0, rect.center().y), 18.0, ("aj2-atras", p), |pt, c, col| iconos::atras(pt, c, 22.0, col))
        .on_hover_text("Atrás")
        .clicked()
    {
        ir(app, ctx, p.padre());
    }
    pintar_linea(ui, pos2(rect.left() + 66.0, rect.center().y - 12.0), p.titulo(), negrita(19.0), TEXTO(), rect.width() - 120.0);
    rect
}

/// Contenido desplazable de una pantalla.
fn desplazable(ui: &mut Ui, id: Pantalla, f: impl FnOnce(&mut Ui)) {
    egui::ScrollArea::vertical().id_salt(("aj2", id)).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        f(ui);
        ui.add_space(24.0);
    });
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
            .id_salt(("aj2-buscador", id))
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
        && boton_icono(ui, pos2(pil.right() - 22.0, pil.center().y), 14.0, ("aj2-limpiar", id), |p, c, col| iconos::cerrar(p, c, 16.0, col))
            .clicked()
    {
        texto.clear();
    }
}

/// Campo de texto con subrayado (verde con foco).
fn campo_texto(ui: &mut Ui, id: &str, buf: &mut String, hint: &str, clave: bool) -> Response {
    let (fila, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let r = Rect::from_min_max(pos2(fila.left() + 30.0, fila.top() + 10.0), pos2(fila.right() - 30.0, fila.bottom() - 8.0));
    let resp = ui.put(
        r,
        egui::TextEdit::singleline(buf)
            .id_salt(("aj2-campo", id))
            .frame(egui::Frame::NONE)
            .hint_text(egui::RichText::new(hint).color(GRIS()))
            .font(fuente(15.5))
            .text_color(TEXTO())
            .password(clave)
            .desired_width(r.width()),
    );
    let (grosor, color) = if resp.has_focus() { (2.0, VERDE()) } else { (1.0, super::BORDE()) };
    ui.painter().hline(r.x_range(), r.bottom() + 3.0, Stroke::new(grosor, color));
    resp
}

// ---------------------------------------------------------------------------
// Iconos propios (los que no están en iconos.rs)
// ---------------------------------------------------------------------------

fn rejilla(c: Pos2, tam: f32) -> impl Fn(f32, f32) -> Pos2 {
    move |x, y| c + vec2((x - 12.0) * tam / 24.0, (y - 12.0) * tam / 24.0)
}

fn trazo(tam: f32, color: Color32) -> Stroke {
    Stroke::new((tam * 0.08).max(1.2), color)
}

fn ic_escudo(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let m = rejilla(c, tam);
    let pts = [(12.0, 2.5), (19.5, 5.5), (19.5, 11.5), (17.5, 16.5), (12.0, 21.0), (6.5, 16.5), (4.5, 11.5), (4.5, 5.5)];
    p.add(Shape::closed_line(pts.iter().map(|&(x, y)| m(x, y)).collect(), trazo(tam, color)));
    p.add(Shape::line(vec![m(8.5, 12.0), m(11.0, 14.5), m(15.5, 9.5)], trazo(tam, color)));
}

fn ic_bandera(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let m = rejilla(c, tam);
    p.line_segment([m(6.0, 3.0), m(6.0, 21.0)], trazo(tam, color));
    let pts = [(6.0, 4.0), (18.5, 4.0), (16.0, 8.5), (18.5, 13.0), (6.0, 13.0)];
    p.add(Shape::closed_line(pts.iter().map(|&(x, y)| m(x, y)).collect(), trazo(tam, color)));
}

fn ic_bicho(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let m = rejilla(c, tam);
    let s = tam / 24.0;
    let st = trazo(tam, color);
    p.circle_stroke(m(12.0, 14.0), 5.0 * s, st);
    p.circle_stroke(m(12.0, 7.0), 2.5 * s, st);
    p.line_segment([m(12.0, 9.5), m(12.0, 19.0)], st);
    for (a, b) in [((7.0, 12.0), (3.5, 10.5)), ((17.0, 12.0), (20.5, 10.5)), ((7.0, 15.0), (3.5, 15.0)), ((17.0, 15.0), (20.5, 15.0)), ((7.5, 17.5), (4.5, 20.0)), ((16.5, 17.5), (19.5, 20.0))] {
        p.line_segment([m(a.0, a.1), m(b.0, b.1)], st);
    }
}

fn ic_copiar(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let m = rejilla(c, tam);
    let st = trazo(tam, color);
    p.rect_stroke(Rect::from_min_max(m(8.0, 8.0), m(19.0, 20.0)), 2.0, st, egui::StrokeKind::Middle);
    p.add(Shape::line(vec![m(5.0, 16.0), m(5.0, 4.0), m(15.0, 4.0)], st));
}

fn ic_restablecer(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let s = tam / 24.0;
    let st = trazo(tam, color);
    let r = 7.0 * s;
    let n = 24;
    let (a0, a1) = (-0.6_f32, 4.6_f32);
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    let fin = c + vec2(a0.cos(), a0.sin()) * r;
    p.add(Shape::line(pts, st));
    p.line_segment([fin, fin + vec2(-4.0 * s, -1.0 * s)], st);
    p.line_segment([fin, fin + vec2(0.5 * s, -4.5 * s)], st);
}

fn ic_reloj_temporal(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    iconos::reloj(p, c, tam, color);
}

// ---------------------------------------------------------------------------
// Panel izquierdo
// ---------------------------------------------------------------------------

pub fn ajustes_lista(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    // Pruebas: WHATSAPP_AJUSTES=personalizacion abre esa pantalla al iniciar.
    static PRUEBA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if std::env::var("WHATSAPP_AJUSTES").as_deref() == Ok("personalizacion") && !PRUEBA.swap(true, std::sync::atomic::Ordering::SeqCst) {
        ir(app, &ctx, Pantalla::Personalizacion);
    }
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let mut l = ajustes_locales(&ctx);
    let antes = l.clone();
    let actual = pantalla(&ctx);
    pedir_mi_info(app, &ctx);

    // Escape vuelve atrás (si no hay diálogo ni campo de texto con foco).
    let hay_modal = modal_actual(&ctx).is_some();
    let foco = ctx.memory(|m| m.focused().is_some());
    if actual != Pantalla::Principal && capas::esc(&ctx, capas::PANEL) && !hay_modal && !foco {
        ir(app, &ctx, actual.padre());
    }

    use Pantalla::*;
    match actual {
        Principal => pant_principal(app, ui, &ctx, &mut l),
        Perfil => pant_perfil(app, ui, &ctx),
        General => pant_general(app, ui, &ctx, &mut l),
        NombreUsuario => pant_nombre_usuario(app, ui, &ctx),
        Cuenta => pant_cuenta(app, ui, &ctx),
        Seguridad => pant_seguridad(app, ui, &ctx, &mut l),
        InformeCuenta => pant_informe(app, ui, &ctx),
        Privacidad => pant_privacidad(app, ui, &ctx, &mut l),
        PrivUltVez | PrivFoto | PrivInfo | PrivGrupos => pant_priv_radios(app, ui, &ctx, actual),
        PrivEstado => pant_priv_estado(app, ui, &ctx, &mut l),
        PrivTemporales => pant_priv_temporales(app, ui, &ctx, &mut l),
        PrivLlamadas => pant_priv_llamadas(app, ui, &ctx),
        PrivBloqueados => pant_bloqueados(app, ui, &ctx),
        PrivBloquearNuevo => pant_bloquear_nuevo(app, ui, &ctx),
        PrivBloqueoApp => pant_bloqueo_app(app, ui, &ctx, &mut l),
        PrivRestringidos => pant_restringidos(app, ui, &ctx),
        Chats => pant_chats(app, ui, &ctx, &mut l),
        ChatsEstilo => pant_estilo_chat(app, ui, &ctx, &mut l),
        ChatsEstilos => pant_estilos(app, ui, &ctx, &mut l),
        ChatsBurbuja => pant_burbuja(app, ui, &ctx, &mut l),
        ChatsFondo => pant_fondo(app, ui, &ctx, &mut l),
        ChatsSubida => pant_calidad(app, ui, &ctx, &mut l, true),
        ChatsDescarga => pant_calidad(app, ui, &ctx, &mut l, false),
        ChatsDescargaAuto => pant_descarga_auto(app, ui, &ctx, &mut l),
        Personalizacion => pant_personalizacion(app, ui, &ctx),
        Notificaciones => pant_notificaciones(app, ui, &ctx, &mut l),
        NotifMensajes => pant_notif_tipo(app, ui, &ctx, &mut l, 0),
        NotifGrupos => pant_notif_tipo(app, ui, &ctx, &mut l, 1),
        NotifEstados => pant_notif_tipo(app, ui, &ctx, &mut l, 2),
        NotifLlamadas => pant_notif_llamadas(app, ui, &ctx, &mut l),
        Ayuda => pant_ayuda(app, ui, &ctx, &mut l),
    }

    modales(app, &ctx, &mut l);
    guardar_tema_pendiente(&ctx);

    if l != antes {
        guardar_locales(&ctx, &l);
    }
}

// ---- 10.0 Pantalla principal y 10.9 buscador --------------------------------

/// (título, subtítulo, icono, destino) de las secciones principales.
fn secciones_principales() -> [(&'static str, &'static str, Icono, Destino); 9] {
    [
        ("Perfil", "Nombre, foto del perfil, nombre de usuario", iconos::persona as Icono, Destino::Ir(Pantalla::Perfil)),
        ("General", "Inicio, bandeja del sistema y cierre", ic_engranaje, Destino::Ir(Pantalla::General)),
        ("Cuenta", "Notificaciones de seguridad, información de la cuenta", iconos::llave, Destino::Ir(Pantalla::Cuenta)),
        ("Privacidad", "Contactos bloqueados, mensajes temporales", iconos::candado, Destino::Ir(Pantalla::Privacidad)),
        ("Chats", "Estilo, fondo, ajustes del chat", iconos::chats, Destino::Ir(Pantalla::Chats)),
        ("Personalización", "Temas, colores, fondo del chat, tamaño", ic_paleta, Destino::Ir(Pantalla::Personalizacion)),
        ("Notificaciones", "Mensajes, grupos, llamadas, sonidos", iconos::campana, Destino::Ir(Pantalla::Notificaciones)),
        ("Atajos del teclado", "Acciones rápidas", iconos::teclado, Destino::Atajos),
        ("Ayuda y comentarios", "Centro de ayuda, contáctanos, política de privacidad", iconos::ayuda, Destino::Ir(Pantalla::Ayuda)),
    ]
}

/// Índice del buscador: (nombre del ajuste, sección, icono, destino).
fn indice_busqueda() -> Vec<(&'static str, &'static str, Icono, Destino)> {
    use Pantalla::*;
    let ir = Destino::Ir;
    vec![
        ("Perfil", "Ajustes", iconos::persona as Icono, ir(Perfil)),
        ("Nombre", "Perfil", iconos::persona, ir(Perfil)),
        ("Info.", "Perfil", iconos::persona, ir(Perfil)),
        ("Foto del perfil", "Perfil", iconos::foto, ir(Perfil)),
        ("Nombre de usuario", "Perfil", iconos::persona, ir(NombreUsuario)),
        ("Teléfono", "Perfil", iconos::llamada, ir(Perfil)),
        ("General", "Ajustes", ic_engranaje, ir(General)),
        ("Seguir en la bandeja del sistema al cerrar", "General", ic_engranaje, ir(General)),
        ("Iniciar WhatsApp al encender el equipo", "General", ic_engranaje, ir(General)),
        ("Packs de emojis", "Personalización", iconos::emoji, ir(Personalizacion)),
        ("Cuenta", "Ajustes", iconos::llave, ir(Cuenta)),
        ("Notificaciones de seguridad", "Cuenta", ic_escudo, ir(Seguridad)),
        ("Solicitar info. de mi cuenta", "Cuenta", iconos::documento, ir(InformeCuenta)),
        ("Cómo eliminar mi cuenta", "Cuenta", iconos::info, ir(Cuenta)),
        ("Privacidad", "Ajustes", iconos::candado, ir(Privacidad)),
        ("Hora de últ. vez y En línea", "Privacidad", iconos::candado, ir(PrivUltVez)),
        ("Foto del perfil", "Privacidad", iconos::candado, ir(PrivFoto)),
        ("Info.", "Privacidad", iconos::candado, ir(PrivInfo)),
        ("Estado", "Privacidad", iconos::estados, ir(PrivEstado)),
        ("Privacidad de estados", "Privacidad", iconos::estados, ir(PrivEstado)),
        ("Confirmaciones de lectura", "Privacidad", iconos::doble_check, ir(Privacidad)),
        ("Mensajes temporales", "Privacidad", ic_reloj_temporal, ir(PrivTemporales)),
        ("Duración predeterminada de los mensajes", "Privacidad", ic_reloj_temporal, ir(PrivTemporales)),
        ("Grupos", "Privacidad", iconos::grupo, ir(PrivGrupos)),
        ("Llamadas", "Privacidad", iconos::llamada, ir(PrivLlamadas)),
        ("Silenciar llamadas de números desconocidos", "Privacidad", iconos::llamada, ir(PrivLlamadas)),
        ("Contactos bloqueados", "Privacidad", iconos::agregar_contacto, ir(PrivBloqueados)),
        ("Bloqueo de aplicación", "Privacidad", iconos::candado, ir(PrivBloqueoApp)),
        ("Chats restringidos", "Privacidad", iconos::candado, ir(PrivRestringidos)),
        ("Bloquear mensajes de cuentas desconocidas", "Privacidad", iconos::candado, ir(Privacidad)),
        ("Proteger dirección IP en las llamadas", "Privacidad", iconos::candado, ir(Privacidad)),
        ("Desactivar vistas previas de enlaces", "Privacidad", iconos::enlace, ir(Privacidad)),
        ("Chats", "Ajustes", iconos::chats, ir(Chats)),
        ("Estilo", "Chats", iconos::chats, Destino::Tema),
        ("Tema", "Chats", iconos::chats, Destino::Tema),
        ("Estilo predeterminado del chat", "Chats", iconos::chats, ir(ChatsEstilo)),
        ("Fondo", "Chats", iconos::foto, ir(ChatsFondo)),
        ("Burbuja de chat", "Chats", iconos::chats, ir(ChatsBurbuja)),
        ("Calidad de subida de los archivos multimedia", "Chats", iconos::foto, ir(ChatsSubida)),
        ("Calidad de descarga automática", "Chats", iconos::descarga, ir(ChatsDescarga)),
        ("Descarga automática de archivos multimedia", "Chats", iconos::descarga, ir(ChatsDescargaAuto)),
        ("Corrección ortográfica", "Chats", iconos::chats, ir(Chats)),
        ("Reemplaza texto con emojis", "Chats", iconos::emoji, ir(Chats)),
        ("Enter para enviar", "Chats", iconos::enviar, ir(Chats)),
        ("Personalización", "Ajustes", ic_paleta, ir(Personalizacion)),
        ("Temas", "Personalización", ic_paleta, ir(Personalizacion)),
        ("Color de acento", "Personalización", ic_paleta, ir(Personalizacion)),
        ("Colores avanzados", "Personalización", ic_paleta, ir(Personalizacion)),
        ("Fondo del chat", "Personalización", iconos::foto, ir(Personalizacion)),
        ("Tamaño de la interfaz", "Personalización", ic_paleta, ir(Personalizacion)),
        ("Redondez de las burbujas", "Personalización", ic_paleta, ir(Personalizacion)),
        ("Modo compacto", "Personalización", iconos::chats, ir(Personalizacion)),
        ("Animaciones", "Personalización", ic_paleta, ir(Personalizacion)),
        ("Ancho de la lista de chats", "Personalización", iconos::chats, ir(Personalizacion)),
        ("Restablecer tema predeterminado", "Personalización", ic_restablecer, ir(Personalizacion)),
        ("Notificaciones", "Ajustes", iconos::campana, ir(Notificaciones)),
        ("Mensajes", "Notificaciones", iconos::chats, ir(NotifMensajes)),
        ("Grupos", "Notificaciones", iconos::grupo, ir(NotifGrupos)),
        ("Estados", "Notificaciones", iconos::estados, ir(NotifEstados)),
        ("Llamadas", "Notificaciones", iconos::llamada, ir(NotifLlamadas)),
        ("Tono", "Notificaciones", iconos::campana, ir(NotifLlamadas)),
        ("Mostrar vista previa", "Notificaciones", iconos::campana, ir(Notificaciones)),
        ("Reproduce un sonido cuando hay mensajes salientes", "Notificaciones", iconos::campana, ir(Notificaciones)),
        ("Sincronización en segundo plano", "Notificaciones", iconos::campana, ir(Notificaciones)),
        ("Enviar notificación de prueba", "Notificaciones", iconos::campana, ir(Notificaciones)),
        ("Atajos del teclado", "Ajustes", iconos::teclado, Destino::Atajos),
        ("Ayuda y comentarios", "Ajustes", iconos::ayuda, ir(Ayuda)),
        ("Centro de ayuda", "Ayuda y comentarios", iconos::ayuda, ir(Ayuda)),
        ("Contáctanos", "Ayuda y comentarios", iconos::contacto, ir(Ayuda)),
        ("Enviar comentarios", "Ayuda y comentarios", ic_bicho, ir(Ayuda)),
        ("Condiciones y Política de privacidad", "Ayuda y comentarios", iconos::documento, ir(Ayuda)),
        ("Reportes de canales", "Ayuda y comentarios", ic_bandera, ir(Ayuda)),
        ("Unirse a la versión beta", "Ayuda y comentarios", iconos::ayuda, ir(Ayuda)),
        ("Versión", "Ayuda y comentarios", iconos::info, ir(Ayuda)),
        ("Cerrar sesión", "Ajustes", iconos::salir, Destino::Salir),
    ]
}

fn activar(app: &mut App, ctx: &egui::Context, l: &AjustesLocales, d: Destino) {
    app.busqueda_seccion.clear();
    match d {
        Destino::Ir(p) => ir(app, ctx, p),
        Destino::Tema => abrir_modal(ctx, Modal::Tema(l.tema)),
        Destino::Atajos => abrir_modal(ctx, Modal::Atajos),
        Destino::Salir => abrir_modal(ctx, Modal::Salir),
    }
}

fn pant_principal(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    let (mi_nombre, yo, mi_info) = datos_perfil(app);
    // Título = mi nombre en grande.
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    let titulo = if mi_nombre.is_empty() { "Ajustes" } else { mi_nombre.as_str() };
    pintar_linea(ui, pos2(rect.left() + 20.0, rect.top() + 17.0), titulo, negrita(22.0), TEXTO(), rect.width() - 40.0);
    buscador(ui, &mut app.busqueda_seccion, "Buscar", "ajustes");
    let filtro = normalizar(app.busqueda_seccion.trim());

    if !filtro.is_empty() {
        resultados_busqueda(app, ui, ctx, l, &filtro);
        return;
    }

    desplazable(ui, Pantalla::Principal, |ui| {
        // Tarjeta "Elige las notificaciones".
        if !l.sugerencia_cerrada {
            let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
            let r = Rect::from_min_max(pos2(f.left() + 20.0, f.top() + 4.0), pos2(f.right() - 20.0, f.bottom() - 6.0));
            let p = ui.painter().clone();
            p.rect_stroke(r, 12.0, Stroke::new(1.0, super::BORDE()), egui::StrokeKind::Inside);
            iconos::bombilla(&p, pos2(r.left() + 34.0, r.center().y), 26.0, GRIS_ICONO());
            p.text(pos2(r.left() + 68.0, r.top() + 22.0), Align2::LEFT_CENTER, "Elige las notificaciones", negrita(15.5), TEXTO());
            let mut job = LayoutJob::default();
            job.append("Recibe notificaciones de mensajes, grupos o tu estado. ", 0.0, TextFormat { font_id: fuente(14.0), color: TEXTO(), ..Default::default() });
            job.append("Elegir ahora", 0.0, TextFormat { font_id: negrita(14.0), color: VERDE(), ..Default::default() });
            job.wrap.max_width = r.width() - 84.0;
            let g = p.layout_job(job);
            p.galley(pos2(r.left() + 68.0, r.top() + 38.0), g, TEXTO());
            let rt = Rect::from_min_max(pos2(r.left() + 68.0, r.top() + 36.0), pos2(r.right() - 16.0, r.bottom() - 6.0));
            if ui.interact(rt, ui.id().with("aj2-notif-elegir"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                ir(app, ctx, Pantalla::Notificaciones);
            }
            if boton_icono(ui, pos2(r.right() - 26.0, r.top() + 22.0), 15.0, "aj2-notif-x", |p, c, _| iconos::cerrar(p, c, 20.0, TEXTO()))
                .on_hover_text("Cerrar")
                .clicked()
            {
                l.sugerencia_cerrada = true;
            }
        }

        // Burbuja de "Info." sobre el avatar grande.
        let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), 230.0), Sense::hover());
        let p = ui.painter().clone();
        let cf = pos2(f.center().x, f.top() + 140.0);
        let rf = ui
            .interact(Rect::from_center_size(cf, Vec2::splat(120.0)), ui.id().with("aj2-foto"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Ver perfil");
        app.dibujar_avatar(ui, cf, 60.0, &yo);
        if rf.clicked() {
            ir(app, ctx, Pantalla::Perfil);
        }
        let tg = if mi_info.is_empty() { "Info.".to_string() } else { mi_info.clone() };
        let max_w = f.width() - 60.0;
        let g = super::una_linea(ui, &tg, fuente(15.0), Color32::from_rgb(0xc4, 0xc6, 0xc6), max_w - 34.0);
        let wg = g.size().x + 34.0;
        let globo = Rect::from_center_size(pos2(f.center().x - 20.0, f.top() + 40.0), vec2(wg, 40.0));
        p.add(Shape::convex_polygon(
            vec![globo.center_bottom() + vec2(-7.0, -1.0), globo.center_bottom() + vec2(7.0, -1.0), globo.center_bottom() + vec2(0.0, 9.0)],
            FONDO_RIEL(),
            Stroke::NONE,
        ));
        p.rect_filled(globo, 20.0, FONDO_RIEL());
        p.rect_stroke(globo, 20.0, Stroke::new(1.0, super::BORDE()), egui::StrokeKind::Inside);
        let gs = g.size();
        p.galley(globo.center() - gs / 2.0, g, TEXTO());
        if ui
            .interact(globo, ui.id().with("aj2-globo"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Ver Info.")
            .clicked()
        {
            ir(app, ctx, Pantalla::Perfil);
        }
        ui.add_space(14.0);

        // Secciones.
        for (titulo, sub, icono, destino) in secciones_principales() {
            if fila_ajuste(ui, Izq::Icono(icono), titulo, Some(sub), Derecha::Nada, TEXTO()).clicked() {
                activar(app, ctx, l, destino);
            }
        }
        if fila_ajuste(ui, Izq::Icono(iconos::salir), "Cerrar sesión", None, Derecha::Nada, ROJO()).clicked() {
            abrir_modal(ctx, Modal::Salir);
        }
    });
}

fn resultados_busqueda(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &AjustesLocales, filtro: &str) {
    let resultados: Vec<_> = indice_busqueda()
        .into_iter()
        .filter(|(n, s, _, _)| normalizar(n).contains(filtro) || normalizar(s).contains(filtro))
        .collect();
    let mut elegido = None;
    desplazable(ui, Pantalla::Principal, |ui| {
        if resultados.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new("No hay resultados").color(GRIS()).font(fuente(15.0))));
            return;
        }
        for (nombre, seccion, icono, destino) in &resultados {
            let color = if *destino == Destino::Salir { ROJO() } else { TEXTO() };
            if fila_ajuste(ui, Izq::Icono(*icono), nombre, Some(seccion), Derecha::Nada, color).clicked() {
                elegido = Some(*destino);
            }
        }
    });
    if let Some(d) = elegido {
        activar(app, ctx, l, d);
    }
}

// ---- 10.1 Perfil ----------------------------------------------------------

/// Campo de perfil editable en línea (0 = nombre, 1 = Info.). Devuelve el texto si se guardó.
fn campo_perfil(ui: &mut Ui, ctx: &egui::Context, cual: u8, valor: &str, prefijo: &str, limite: usize, tooltip: &str) -> Option<String> {
    let editando = leer::<Option<u8>>(ctx, CLAVE_EDITANDO).flatten() == Some(cual);
    let (fila, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let x = fila.left() + 30.0;
    let mut guardado = None;
    if editando {
        let mut buf = leer::<String>(ctx, CLAVE_BUFFER).unwrap_or_default();
        let campo = Rect::from_min_max(pos2(x, fila.top() + 8.0), pos2(fila.right() - 96.0, fila.bottom() - 8.0));
        let r = ui.put(
            campo,
            egui::TextEdit::singleline(&mut buf)
                .id_salt(("aj2-perfil-campo", cual))
                .frame(egui::Frame::NONE)
                .font(fuente(16.5))
                .text_color(TEXTO())
                .char_limit(limite)
                .desired_width(campo.width()),
        );
        if leer::<bool>(ctx, CLAVE_ENFOCAR).unwrap_or(false) {
            r.request_focus();
            guardar(ctx, CLAVE_ENFOCAR, false);
        }
        ui.painter().hline(x..=(fila.right() - 30.0), fila.bottom() - 4.0, Stroke::new(2.0, VERDE()));
        let restantes = limite.saturating_sub(buf.chars().count());
        ui.painter().text(pos2(fila.right() - 70.0, fila.center().y), Align2::RIGHT_CENTER, restantes.to_string(), fuente(13.5), GRIS());
        let ok = boton_icono(ui, pos2(fila.right() - 46.0, fila.center().y), 15.0, ("aj2-perfil-ok", cual), |p, c, _| iconos::check(p, c, 20.0, VERDE()))
            .on_hover_text("Guardar")
            .clicked();
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        // Un nivel más que el panel: Esc deja de editar, pero no sale de la pantalla.
        let escape = capas::esc(ctx, capas::PANEL + 1);
        if ok || enter {
            let t = buf.trim().to_string();
            if !t.is_empty() || cual == 1 {
                guardado = Some(t);
            }
            guardar(ctx, CLAVE_EDITANDO, None::<u8>);
        } else if escape {
            guardar(ctx, CLAVE_EDITANDO, None::<u8>);
        }
        guardar(ctx, CLAVE_BUFFER, buf);
    } else {
        let texto = if valor.is_empty() { "—".to_string() } else { format!("{prefijo}{valor}") };
        pintar_linea(ui, pos2(x, fila.center().y - 11.0), &texto, fuente(16.5), TEXTO(), fila.width() - 110.0);
        if boton_icono(ui, pos2(fila.right() - 46.0, fila.center().y), 16.0, ("aj2-perfil-lapiz", cual), |p, c, col| iconos::lapiz(p, c, 18.0, col))
            .on_hover_text(tooltip)
            .clicked()
        {
            guardar(ctx, CLAVE_EDITANDO, Some(cual));
            guardar(ctx, CLAVE_BUFFER, valor.to_string());
            guardar(ctx, CLAVE_ENFOCAR, true);
        }
    }
    guardado
}

fn etiqueta_campo(ui: &mut Ui, texto: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 30.0, r.bottom() - 4.0), Align2::LEFT_BOTTOM, texto, fuente(14.0), GRIS());
}

/// Expande "~/" al directorio personal.
fn expandir_ruta(t: &str) -> PathBuf {
    let t = t.trim().trim_matches('"').trim_matches('\'');
    if let Some(resto) = t.strip_prefix("~/") {
        if let Some(h) = dirs::home_dir() {
            return h.join(resto);
        }
    }
    let t = t.strip_prefix("file://").unwrap_or(t);
    PathBuf::from(t)
}

fn pant_perfil(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    cabecera_atras(app, ui, ctx, Pantalla::Perfil);
    let (mi_nombre, yo, mi_info) = datos_perfil(app);
    desplazable(ui, Pantalla::Perfil, |ui| {
        // Foto grande con menú.
        let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), 250.0), Sense::hover());
        let c = pos2(f.center().x, f.top() + 122.0);
        let rf = ui
            .interact(Rect::from_center_size(c, Vec2::splat(200.0)), ui.id().with("aj2-perfil-foto"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        app.dibujar_avatar(ui, c, 100.0, &yo);
        if rf.hovered() {
            let p = ui.painter();
            p.circle_filled(c, 100.0, Color32::from_black_alpha(140));
            iconos::camara(p, c - vec2(0.0, 14.0), 30.0, TEXTO());
            p.text(c + vec2(0.0, 18.0), Align2::CENTER_CENTER, "Cambiar foto", fuente(13.5), TEXTO());
        }
        let mut opcion = None;
        let _ = egui::Popup::menu(&rf).show(|ui| {
            ui.set_min_width(170.0);
            for (i, t) in ["Ver foto", "Tomar foto", "Subir foto"].iter().enumerate() {
                if ui.button(*t).clicked() {
                    opcion = Some(i);
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Quitar foto").clicked() {
                opcion = Some(3);
                ui.close();
            }
        });
        match opcion {
            Some(0) => abrir_modal(ctx, Modal::VerFoto),
            Some(1) => aviso(app, "La cámara no está disponible en este cliente"),
            Some(2) => guardar(ctx, CLAVE_SUBIR_FOTO, true),
            Some(3) => aviso(app, "Quita la foto del perfil desde tu teléfono"),
            _ => {}
        }

        // "Subir foto": ruta de la imagen (no hay selector de archivos para el perfil).
        if leer::<bool>(ctx, CLAVE_SUBIR_FOTO).unwrap_or(false) {
            etiqueta_campo(ui, "Ruta de la imagen (JPG o PNG)");
            let mut ruta = leer::<String>(ctx, CLAVE_RUTA_FOTO).unwrap_or_default();
            let r = campo_texto(ui, "ruta-foto", &mut ruta, "~/Imágenes/foto.jpg", false);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let (fb, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
            let b_subir = Rect::from_min_size(pos2(fb.right() - 30.0 - 96.0, fb.top() + 8.0), vec2(96.0, 36.0));
            let b_cancelar = Rect::from_min_size(pos2(b_subir.left() - 10.0 - 104.0, fb.top() + 8.0), vec2(104.0, 36.0));
            let cancelar = pildora(ui, b_cancelar, "aj2-foto-cancelar", FONDO(), "Cancelar", negrita(14.0), VERDE(), Some(super::BORDE())).clicked();
            let subir = pildora(ui, b_subir, "aj2-foto-subir", VERDE(), "Subir", negrita(14.0), FONDO(), None).clicked() || enter;
            if subir {
                let p = expandir_ruta(&ruta);
                let ext = p.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).unwrap_or_default();
                if !p.is_file() {
                    aviso(app, "No se encontró ese archivo");
                } else if !["jpg", "jpeg", "png", "webp"].contains(&ext.as_str()) {
                    aviso(app, "Elige una imagen JPG, PNG o WEBP");
                } else {
                    app.enviar(Comando::CambiarFotoPerfil { ruta: p });
                    aviso(app, "Actualizando la foto del perfil…");
                    guardar(ctx, CLAVE_SUBIR_FOTO, false);
                    ruta.clear();
                }
            } else if cancelar {
                guardar(ctx, CLAVE_SUBIR_FOTO, false);
            }
            guardar(ctx, CLAVE_RUTA_FOTO, ruta);
        }

        // About (así, en inglés, como en WhatsApp Web).
        etiqueta_campo(ui, "About");
        if let Some(t) = campo_perfil(ui, ctx, 1, &mi_info, "😊  ", 139, "Botón de editar para la creación de estados de texto") {
            {
                let mut e = app.estado.lock().unwrap();
                let j = mi_jid(&e.datos.yo);
                if !j.is_empty() {
                    e.info_contactos.entry(j).or_default().info = t.clone();
                }
            }
            app.enviar(Comando::CambiarInfo { texto: t });
        }
        ui.add_space(8.0);

        etiqueta_campo(ui, "Nombre");
        if let Some(n) = campo_perfil(ui, ctx, 0, &mi_nombre, "", 25, "Editar Nombre") {
            {
                let mut e = app.estado.lock().unwrap();
                e.datos.mi_nombre = n.clone();
                e.sucio = true;
            }
            app.enviar(Comando::CambiarNombre { nombre: n });
        }
        ui.add_space(8.0);

        etiqueta_campo(ui, "Username");
        if fila_ajuste(ui, Izq::Nada, "@ Configúralo en tu teléfono", None, Derecha::Chevron, TEXTO()).clicked() {
            ir(app, ctx, Pantalla::NombreUsuario);
        }
        ui.add_space(4.0);

        etiqueta_campo(ui, "Teléfono");
        let numero = numero_de(&yo);
        let (fila, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
        iconos::llamada(ui.painter(), pos2(fila.left() + 40.0, fila.center().y), 18.0, GRIS_ICONO());
        pintar_linea(
            ui,
            pos2(fila.left() + 60.0, fila.center().y - 11.0),
            if numero.is_empty() { "Desconocido" } else { numero.as_str() },
            fuente(16.5),
            TEXTO(),
            fila.width() - 120.0,
        );
        if !numero.is_empty()
            && boton_icono(ui, pos2(fila.right() - 46.0, fila.center().y), 16.0, "aj2-copiar-tel", |p, c, col| ic_copiar(p, c, 18.0, col))
                .on_hover_text("Copiar")
                .clicked()
        {
            ctx.copy_text(numero.clone());
            aviso(app, "Número copiado");
        }
    });
}

fn pant_nombre_usuario(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    cabecera_atras(app, ui, ctx, Pantalla::NombreUsuario);
    desplazable(ui, Pantalla::NombreUsuario, |ui| {
        // Aviso con bombilla.
        let w = ui.available_width();
        let g = ui.painter().layout(
            "Puedes editar tu nombre de usuario y clave en tu teléfono principal.".into(),
            fuente(14.0),
            TEXTO(),
            (w - 120.0).max(60.0),
        );
        let (f, _) = ui.allocate_exact_size(vec2(w, g.size().y + 40.0), Sense::hover());
        let r = Rect::from_min_max(pos2(f.left() + 20.0, f.top() + 6.0), pos2(f.right() - 20.0, f.bottom() - 6.0));
        let p = ui.painter();
        p.rect_filled(r, 12.0, FONDO_RIEL());
        iconos::bombilla(p, pos2(r.left() + 28.0, r.center().y), 22.0, GRIS_ICONO());
        p.galley(pos2(r.left() + 56.0, r.center().y - g.size().y / 2.0), g, TEXTO());

        // "@" grande verde.
        let (f, _) = ui.allocate_exact_size(vec2(w, 120.0), Sense::hover());
        let c = pos2(f.center().x, f.top() + 58.0);
        ui.painter().circle_filled(c, 40.0, CHIP_SEL());
        ui.painter().text(c, Align2::CENTER_CENTER, "@", negrita(40.0), VERDE());
        parrafo_centrado(ui, "Tu nombre de usuario se administra en tu teléfono", fuente(17.0), TEXTO());
        ui.add_space(6.0);
        nota(app, ui, "Las personas que no tengan tu número guardado verán tu nombre de usuario.", Some(MAS_INFO_URL));
        separador(ui);
        fila_ajuste(ui, Izq::Nada, "Contactarme con mi nombre de usuario", Some("Todos"), Derecha::Nada, TEXTO());
    });
}

// ---- 10.2 Cuenta ------------------------------------------------------------

fn pant_cuenta(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    cabecera_atras(app, ui, ctx, Pantalla::Cuenta);
    desplazable(ui, Pantalla::Cuenta, |ui| {
        if fila_nav(ui, Some(ic_escudo), "Notificaciones de seguridad", None) {
            ir(app, ctx, Pantalla::Seguridad);
        }
        if fila_nav(ui, Some(iconos::documento), "Solicitar info. de mi cuenta", None) {
            ir(app, ctx, Pantalla::InformeCuenta);
        }
        if fila_ajuste(ui, Izq::Icono(iconos::info), "Cómo eliminar mi cuenta", None, Derecha::Nada, TEXTO()).clicked() {
            abrir_url(app, MAS_INFO_URL);
        }
    });
}

fn pant_seguridad(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    cabecera_atras(app, ui, ctx, Pantalla::Seguridad);
    desplazable(ui, Pantalla::Seguridad, |ui| {
        // Ilustración: candado en un círculo verde.
        let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
        let c = pos2(f.center().x, f.top() + 75.0);
        let p = ui.painter();
        p.circle_filled(c, 56.0, CHIP_SEL());
        p.circle_filled(c, 38.0, VERDE_OSCURO);
        iconos::candado(p, c, 40.0, VERDE_CLARO);

        parrafo_centrado(ui, "Tus llamadas y chats son privados", negrita(18.0), TEXTO());
        ui.add_space(6.0);
        nota(
            app,
            ui,
            "El cifrado de extremo a extremo conserva los mensajes personales y las llamadas entre tú y las personas con quienes decidas compartirlos. Nadie fuera del chat, ni siquiera WhatsApp, puede leerlos, escucharlos ni compartirlos. Esto incluye lo siguiente:",
            None,
        );
        let items: [(&str, Icono); 5] = [
            ("Mensajes de texto y de voz", iconos::chats),
            ("Llamadas y videollamadas", iconos::llamada),
            ("Fotos, videos y documentos", iconos::documento),
            ("Ubicaciones compartidas", iconos::ubicacion),
            ("Estados", iconos::estados),
        ];
        for (t, ic) in items {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
            ic(ui.painter(), pos2(r.left() + 42.0, r.center().y), 20.0, GRIS_ICONO());
            ui.painter().text(pos2(r.left() + 72.0, r.center().y), Align2::LEFT_CENTER, t, fuente(15.0), TEXTO());
        }
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
        ui.painter().text(pos2(r.left() + 30.0, r.center().y), Align2::LEFT_CENTER, "Más información", fuente(14.5), VERDE());
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            abrir_url(app, MAS_INFO_URL);
        }
        separador(ui);
        fila_interruptor(
            ui,
            "Mostrar notificaciones de seguridad en esta computadora",
            Some("Recibe una notificación cuando cambie el código de seguridad del teléfono de alguno de tus contactos. Si tienes varios dispositivos, debes activar este ajuste en cada dispositivo en el que quieras ver las notificaciones. Más información"),
            &mut l.notif_seguridad,
            true,
        );
    });
}

fn pant_informe(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    cabecera_atras(app, ui, ctx, Pantalla::InformeCuenta);
    desplazable(ui, Pantalla::InformeCuenta, |ui| {
        grupo(ui, "Información de la cuenta", GRIS());
        if fila_ajuste(ui, Izq::Icono(iconos::documento), "Solicitar informe", None, Derecha::Nada, TEXTO()).clicked() {
            aviso(app, "Solicita el informe desde la aplicación de tu teléfono principal");
        }
        nota(
            app,
            ui,
            "Crea un informe de los ajustes y la información de tu cuenta de WhatsApp. De esta manera, podrás acceder al informe o transferirlo a otra aplicación. El informe no incluye tus mensajes.",
            Some(MAS_INFO_URL),
        );
        grupo(ui, "Actividad de canales", GRIS());
        if fila_ajuste(ui, Izq::Icono(iconos::documento), "Solicitar informe de tu canal", None, Derecha::Nada, TEXTO()).clicked() {
            aviso(app, "Solicita el informe desde la aplicación de tu teléfono principal");
        }
        nota(
            app,
            ui,
            "Crea un informe de las actualizaciones y la información de los canales con los que interactúas o administras. De esta manera, podrás acceder al informe o transferirlo a otra aplicación.",
            Some(MAS_INFO_URL),
        );
    });
}

// ---- 10.3 Privacidad --------------------------------------------------------

const VISIBILIDAD: [(&str, &str); 4] = [("Todos", "all"), ("Mis contactos", "contacts"), ("Mis contactos, excepto…", "contact_blacklist"), ("Nadie", "none")];

fn pant_privacidad(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    cabecera_atras(app, ui, ctx, Pantalla::Privacidad);
    let (pv, n_bloq, hay_codigo) = {
        let e = app.estado.lock().unwrap();
        (e.privacidad.clone(), e.bloqueados.len(), !e.datos.codigo_restringidos.is_empty())
    };
    let val = |k: &str| pv.get(k).map(|v| etiqueta_privacidad(v)).unwrap_or("");
    desplazable(ui, Pantalla::Privacidad, |ui| {
        grupo(ui, "Quién puede ver mi información personal", GRIS());
        if fila_nav(ui, None, "Hora de últ. vez y En línea", Some(val("last"))) {
            ir(app, ctx, Pantalla::PrivUltVez);
        }
        if fila_nav(ui, None, "Foto del perfil", Some(val("profile"))) {
            ir(app, ctx, Pantalla::PrivFoto);
        }
        if fila_nav(ui, None, "Info.", Some(val("status"))) {
            ir(app, ctx, Pantalla::PrivInfo);
        }
        if fila_nav(ui, None, "Estado", Some(etiqueta_audiencia(l.estado_audiencia))) {
            ir(app, ctx, Pantalla::PrivEstado);
        }
        let mut lectura = pv.get("readreceipts").map(|v| v != "none").unwrap_or(true);
        if fila_interruptor(
            ui,
            "Confirmaciones de lectura",
            Some("Si desactivas las confirmaciones de lectura, no podrás enviarlas ni recibirlas. Las confirmaciones de lectura se enviarán siempre en los chats en grupo."),
            &mut lectura,
            true,
        ) {
            cambiar_privacidad(app, "readreceipts", if lectura { "all" } else { "none" });
        }

        grupo(ui, "Mensajes temporales", GRIS());
        if fila_nav(ui, None, "Duración predeterminada de los mensajes", Some(etiqueta_temporal(l.temporales_predeterminado))) {
            ir(app, ctx, Pantalla::PrivTemporales);
        }
        if fila_nav(ui, None, "Grupos", Some(val("groupadd"))) {
            ir(app, ctx, Pantalla::PrivGrupos);
        }
        if fila_nav(ui, None, "Llamadas", None) {
            ir(app, ctx, Pantalla::PrivLlamadas);
        }
        let n = n_bloq.to_string();
        if fila_nav(ui, None, "Contactos bloqueados", Some(n.as_str())) {
            ir(app, ctx, Pantalla::PrivBloqueados);
        }
        if fila_nav(ui, None, "Bloqueo de aplicación", Some("Requerir contraseña para desbloquear WhatsApp")) {
            ir(app, ctx, Pantalla::PrivBloqueoApp);
        }
        // No existe en WhatsApp Web (§12), pero aquí el código secreto es local.
        let sub = if hay_codigo { "Código secreto configurado" } else { "Configura tu código secreto" };
        if fila_nav(ui, None, "Chats restringidos", Some(sub)) {
            ir(app, ctx, Pantalla::PrivRestringidos);
        }

        grupo(ui, "Opciones avanzadas", GRIS());
        fila_interruptor(
            ui,
            "Bloquear mensajes de cuentas desconocidas",
            Some("A fin de proteger tu cuenta y mejorar el rendimiento del dispositivo, WhatsApp bloqueará los mensajes de cuentas desconocidas si superan un determinado volumen. Más información"),
            &mut l.bloquear_desconocidos,
            true,
        );
        fila_interruptor(
            ui,
            "Proteger dirección IP en las llamadas",
            Some("Para dificultar que las personas deduzcan tu ubicación, se transmitirán las llamadas desde este dispositivo de forma segura a través de los servidores de WhatsApp. Esto reducirá la calidad de las llamadas. Más información"),
            &mut l.proteger_ip,
            true,
        );
        fila_interruptor(
            ui,
            "Desactivar vistas previas de enlaces",
            Some("Para ayudar a evitar que sitios web de terceros puedan deducir tu dirección IP, ya no se generarán vistas previas de los enlaces que compartas en los chats. Más información"),
            &mut l.sin_vistas_previas,
            true,
        );
    });
}

/// Lista de opciones redondas de un ajuste de privacidad del servidor.
fn radios_privacidad(app: &App, ui: &mut Ui, ajuste: &str, opciones: &[(&str, &str)], actual: Option<&str>) {
    for (t, v) in opciones {
        let sel = actual == Some(*v);
        if fila_radio(ui, t, None, sel) && !sel {
            cambiar_privacidad(app, ajuste, v);
        }
    }
}

/// Hora de últ. vez / Foto del perfil / Info. / Grupos.
fn pant_priv_radios(app: &mut App, ui: &mut Ui, ctx: &egui::Context, p: Pantalla) {
    cabecera_atras(app, ui, ctx, p);
    let pv = app.estado.lock().unwrap().privacidad.clone();
    let actual = |k: &str| pv.get(k).cloned();
    desplazable(ui, p, |ui| match p {
        Pantalla::PrivUltVez => {
            grupo(ui, "Quién puede ver mi hora de últ. vez", GRIS());
            radios_privacidad(app, ui, "last", &VISIBILIDAD, actual("last").as_deref());
            grupo(ui, "Quién puede ver cuándo estoy en línea", GRIS());
            radios_privacidad(app, ui, "online", &[("Todos", "all"), ("Igual que la hora de últ. vez", "match_last_seen")], actual("online").as_deref());
            nota(
                app,
                ui,
                "Si no compartes tu hora de hora de últ. vez o estado estado en línea, no podrás ver esta información de otras personas.",
                None,
            );
        }
        Pantalla::PrivFoto => {
            grupo(ui, "Quién puede ver mi foto del perfil", GRIS());
            radios_privacidad(app, ui, "profile", &VISIBILIDAD, actual("profile").as_deref());
        }
        Pantalla::PrivInfo => {
            grupo(ui, "Quién puede ver mi Info.", GRIS());
            radios_privacidad(app, ui, "status", &VISIBILIDAD, actual("status").as_deref());
        }
        _ => {
            grupo(ui, "Quién puede añadirme a los grupos", GRIS());
            radios_privacidad(app, ui, "groupadd", &VISIBILIDAD[..3], actual("groupadd").as_deref());
            nota(app, ui, "Los admin. que no puedan añadirte a un grupo tendrán la opción de invitarte por mensaje privado.", None);
            nota(
                app,
                ui,
                "No se aplica este ajuste a los grupos de avisos de las comunidades, ya que, si te añaden a una comunidad, siempre se te añadirá a su grupo de avisos.",
                None,
            );
        }
    });
}

fn pant_priv_estado(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    cabecera_atras(app, ui, ctx, Pantalla::PrivEstado);
    desplazable(ui, Pantalla::PrivEstado, |ui| {
        grupo(ui, "Quién puede ver mis estados en WhatsApp", GRIS());
        let opciones: [(&str, &str); 4] = [
            ("Mis contactos", "Se comparte con todos tus contactos."),
            ("Mis contactos, excepto…", "Los contactos excluidos se eligen en tu teléfono."),
            ("Solo compartir con…", "Solo comparte con los contactos seleccionados."),
            ("💜 Mejores amigos", "Comparte con una lista de personas que elijas."),
        ];
        for (i, (t, s)) in opciones.iter().enumerate() {
            if fila_radio(ui, t, Some(s), l.estado_audiencia == i as u8) {
                l.estado_audiencia = i as u8;
                if i > 0 {
                    aviso(app, "La lista de contactos se edita en tu teléfono");
                }
            }
        }
        separador(ui);
        fila_interruptor(ui, "Historia de Facebook", None, &mut l.historia_facebook, true);
        fila_interruptor(ui, "Historia de Instagram", None, &mut l.historia_instagram, true);
        nota(
            app,
            ui,
            "Comparte automáticamente tus estados en tus historias de Facebook o Instagram. Para administrar los perfiles con los que compartes, en tu teléfono, ve a Ajustes > Cuenta de Meta.",
            None,
        );
    });
}

fn pant_priv_temporales(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    cabecera_atras(app, ui, ctx, Pantalla::PrivTemporales);
    desplazable(ui, Pantalla::PrivTemporales, |ui| {
        let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
        let c = pos2(f.center().x, f.top() + 60.0);
        ui.painter().circle_filled(c, 44.0, CHIP_SEL());
        iconos::reloj(ui.painter(), c, 44.0, VERDE());
        grupo(ui, "Inicia chats nuevos con mensajes temporales", VERDE());
        let opciones: [(&str, u32); 4] = [("Desactivados", 0), ("24 horas", 86_400), ("7 días", 604_800), ("90 días", 7_776_000)];
        for (t, s) in opciones {
            if fila_radio(ui, t, None, l.temporales_predeterminado == s) {
                l.temporales_predeterminado = s;
            }
        }
        nota(
            app,
            ui,
            "Cuando se activa esta opción, todos los chats individuales nuevos comienzan con mensajes temporales que desaparecen después de la duración que seleccionas. Esto no afectará tus chats existentes.",
            Some(MAS_INFO_URL),
        );
    });
}

fn pant_priv_llamadas(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    cabecera_atras(app, ui, ctx, Pantalla::PrivLlamadas);
    let mut silenciar = app.estado.lock().unwrap().privacidad.get("calladd").map(|v| v == "known").unwrap_or(false);
    desplazable(ui, Pantalla::PrivLlamadas, |ui| {
        if fila_interruptor(
            ui,
            "Silenciar llamadas de números desconocidos",
            Some("Se silenciarán las llamadas de números desconocidos, pero se seguirán mostrando en la pestaña Llamadas y en tus notificaciones. Más información"),
            &mut silenciar,
            true,
        ) {
            cambiar_privacidad(app, "calladd", if silenciar { "known" } else { "all" });
        }
    });
}

fn pant_bloqueados(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    cabecera_atras(app, ui, ctx, Pantalla::PrivBloqueados);
    let lista: Vec<(String, String, String)> = {
        let e = app.estado.lock().unwrap();
        e.bloqueados
            .iter()
            .map(|j| (j.clone(), e.nombre_de(j), e.info_contactos.get(j).map(|i| i.info.clone()).unwrap_or_default()))
            .collect()
    };
    desplazable(ui, Pantalla::PrivBloqueados, |ui| {
        if fila_ajuste(ui, Izq::Icono(iconos::agregar_contacto), "Añadir contacto bloqueado", None, Derecha::Nada, TEXTO()).clicked() {
            guardar(ctx, CLAVE_BUSCAR_CONTACTO, String::new());
            ir(app, ctx, Pantalla::PrivBloquearNuevo);
        }
        for (jid, nombre, info) in &lista {
            let (ext, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
            let c = pos2(ext.left() + 44.0, ext.center().y);
            app.dibujar_avatar(ui, c, 24.0, jid);
            let w = ext.width() - 84.0 - 60.0;
            if info.is_empty() {
                pintar_linea(ui, pos2(ext.left() + 84.0, ext.center().y - 11.0), nombre, fuente(16.5), TEXTO(), w);
            } else {
                pintar_linea(ui, pos2(ext.left() + 84.0, ext.center().y - 21.0), nombre, fuente(16.5), TEXTO(), w);
                pintar_linea(ui, pos2(ext.left() + 84.0, ext.center().y + 2.0), info, fuente(14.0), GRIS(), w);
            }
            ui.painter().hline((ext.left() + 84.0)..=(ext.right() - 20.0), ext.bottom() - 0.5, Stroke::new(1.0, DIVISOR()));
            if boton_icono(ui, pos2(ext.right() - 36.0, ext.center().y), 15.0, ("aj2-desbloquear", jid), |p, c, col| iconos::cerrar(p, c, 18.0, col))
                .on_hover_text("Quitar miembro")
                .clicked()
            {
                abrir_modal(ctx, Modal::Bloqueo { jid: jid.clone(), nombre: nombre.clone(), bloquear: false });
            }
        }
        nota(app, ui, "Los contactos bloqueados ya no podrán llamarte ni enviarte mensajes.", None);
    });
}

fn pant_bloquear_nuevo(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    cabecera_atras(app, ui, ctx, Pantalla::PrivBloquearNuevo);
    let mut busqueda = leer::<String>(ctx, CLAVE_BUSCAR_CONTACTO).unwrap_or_default();
    buscador(ui, &mut busqueda, "Buscar un nombre o número", "bloquear");
    let filtro = normalizar(busqueda.trim());
    guardar(ctx, CLAVE_BUSCAR_CONTACTO, busqueda);
    let contactos: Vec<(String, String)> = {
        let e = app.estado.lock().unwrap();
        let mut v: Vec<(String, String)> = e
            .datos
            .chats
            .keys()
            .chain(e.datos.nombres.keys())
            .filter(|j| j.ends_with("@s.whatsapp.net") && !e.bloqueados.contains(j))
            .map(|j| (j.clone(), e.nombre_de(j)))
            .collect();
        v.sort_by(|a, b| normalizar(&a.1).cmp(&normalizar(&b.1)));
        v.dedup_by(|a, b| a.0 == b.0);
        v
    };
    let mut elegido = None;
    desplazable(ui, Pantalla::PrivBloquearNuevo, |ui| {
        let mut n = 0;
        for (jid, nombre) in &contactos {
            if !filtro.is_empty() && !normalizar(nombre).contains(&filtro) && !jid.contains(&filtro) {
                continue;
            }
            n += 1;
            if n > 300 {
                break;
            }
            let (ext, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 68.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(ext.shrink2(vec2(10.0, 0.0)), 10.0, HOVER());
            }
            app.dibujar_avatar(ui, pos2(ext.left() + 44.0, ext.center().y), 24.0, jid);
            pintar_linea(ui, pos2(ext.left() + 84.0, ext.center().y - 11.0), nombre, fuente(16.5), TEXTO(), ext.width() - 110.0);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                elegido = Some((jid.clone(), nombre.clone()));
            }
        }
        if n == 0 {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new("No se encontraron contactos").color(GRIS()).font(fuente(15.0))));
        }
    });
    if let Some((jid, nombre)) = elegido {
        abrir_modal(ctx, Modal::Bloqueo { jid, nombre, bloquear: true });
    }
}

fn pant_bloqueo_app(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    cabecera_atras(app, ui, ctx, Pantalla::PrivBloqueoApp);
    desplazable(ui, Pantalla::PrivBloqueoApp, |ui| {
        // Ilustración: logo + candado.
        let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
        let c = pos2(f.center().x, f.top() + 75.0);
        let p = ui.painter();
        p.circle_filled(c, 52.0, CHIP_SEL());
        p.circle_stroke(c - vec2(10.0, 6.0), 28.0, Stroke::new(4.0, VERDE()));
        iconos::llamada(p, c - vec2(10.0, 6.0), 26.0, VERDE());
        p.circle_filled(c + vec2(26.0, 22.0), 18.0, VERDE_OSCURO);
        iconos::candado(p, c + vec2(26.0, 22.0), 22.0, VERDE_CLARO);

        parrafo_centrado(ui, "Bloquea con una contraseña", negrita(18.0), TEXTO());
        nota(
            app,
            ui,
            "Puedes bloquear WhatsApp Web en lugar de cerrar sesión, para que sea más fácil volver a acceder más tarde.",
            Some(MAS_INFO_URL),
        );
        separador(ui);
        let _ = &l;
        let mut on = app.estado.lock().unwrap().datos.bloqueo_app.is_some();
        if fila_interruptor(ui, "Activar bloqueo de aplicación", None, &mut on, true) {
            // Crear o quitar la contraseña se hace en la pantalla de la sección Chats.
            app.seccion = super::Seccion::Chats;
            super::chats::abrir_vista(ctx, super::chats::Vista::BloqueoApp);
        }
        nota(app, ui, "Cuando el bloqueo de la aplicación está activado, puedes bloquear WhatsApp Web desde el menú Chats.", None);
        nota(
            app,
            ui,
            "No recibirás notificaciones cuando WhatsApp Web esté bloqueado. El bloqueo de la aplicación se restablecerá si cierras sesión.",
            None,
        );
    });
}

fn pant_restringidos(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    cabecera_atras(app, ui, ctx, Pantalla::PrivRestringidos);
    let (hay_codigo, n_restringidos) = {
        let e = app.estado.lock().unwrap();
        (!e.datos.codigo_restringidos.is_empty(), e.restringidos().len())
    };
    desplazable(ui, Pantalla::PrivRestringidos, |ui| {
        let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
        let c = pos2(f.center().x, f.top() + 65.0);
        ui.painter().circle_filled(c, 46.0, CHIP_SEL());
        iconos::candado(ui.painter(), c, 46.0, VERDE());
        parrafo_centrado(
            ui,
            if hay_codigo { "Tu código secreto está configurado" } else { "Configura tu código secreto" },
            negrita(18.0),
            TEXTO(),
        );
        nota(
            app,
            ui,
            "Para abrir los chats restringidos en este dispositivo, escribe tu código secreto en el buscador de chats. El código se guarda solo en esta computadora.",
            None,
        );
        let sub = match n_restringidos {
            0 => "No tienes chats restringidos".to_string(),
            1 => "1 chat restringido".to_string(),
            n => format!("{n} chats restringidos"),
        };
        nota(app, ui, &sub, None);

        etiqueta_campo(ui, if hay_codigo { "Nuevo código secreto" } else { "Código secreto" });
        let mut c1 = leer::<String>(ctx, CLAVE_CODIGO1).unwrap_or_default();
        let mut c2 = leer::<String>(ctx, CLAVE_CODIGO2).unwrap_or_default();
        campo_texto(ui, "codigo1", &mut c1, "Ingresa tu código secreto", true);
        etiqueta_campo(ui, "Confirma el código secreto");
        let r2 = campo_texto(ui, "codigo2", &mut c2, "Vuelve a escribirlo", true);
        let enter = r2.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.add_space(8.0);
        let (fb, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
        let b = Rect::from_min_size(pos2(fb.right() - 30.0 - 160.0, fb.top() + 8.0), vec2(160.0, 36.0));
        if pildora(ui, b, "aj2-guardar-codigo", VERDE(), "Guardar código", negrita(14.0), FONDO(), None).clicked() || enter {
            let codigo = c1.trim().to_string();
            if codigo.chars().count() < 4 {
                aviso(app, "El código secreto debe tener al menos 4 caracteres");
            } else if codigo != c2.trim() {
                aviso(app, "Los códigos no coinciden");
            } else {
                {
                    let mut e = app.estado.lock().unwrap();
                    e.datos.codigo_restringidos = codigo;
                    e.sucio = true;
                }
                c1.clear();
                c2.clear();
                aviso(app, "Se guardó tu código secreto");
            }
        }
        guardar(ctx, CLAVE_CODIGO1, c1);
        guardar(ctx, CLAVE_CODIGO2, c2);
        if hay_codigo {
            ui.add_space(8.0);
            if fila_ajuste(ui, Izq::Icono(iconos::papelera), "Quitar código secreto", None, Derecha::Nada, ROJO()).clicked() {
                {
                    let mut e = app.estado.lock().unwrap();
                    e.datos.codigo_restringidos.clear();
                    e.sucio = true;
                }
                aviso(app, "Se quitó el código secreto");
            }
        }
    });
}

// ---- 10.4 Chats -------------------------------------------------------------

fn ic_engranaje(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    super::info_chat::ico_engranaje(p, c, tam, color);
}

/// Cómo se comporta la app en este equipo: bandeja, inicio y cierre.
fn pant_general(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    cabecera_atras(app, ui, ctx, Pantalla::General);
    desplazable(ui, Pantalla::General, |ui| {
        grupo(ui, "Ventana", GRIS());
        let bandeja = crate::escritorio::bandeja_activa();
        let sub = if bandeja {
            "Sigues recibiendo mensajes y notificaciones. Para salir del todo, clic derecho en el ícono de la bandeja > Salir."
        } else {
            "Tu escritorio no tiene bandeja del sistema: al cerrar la ventana se cierra WhatsApp."
        };
        fila_interruptor(ui, "Seguir en la bandeja del sistema al cerrar", Some(sub), &mut l.cerrar_a_bandeja, bandeja);
        grupo(ui, "Inicio", GRIS());
        let mut al_inicio = crate::sistema::inicia_con_el_equipo();
        if fila_interruptor(ui, "Iniciar WhatsApp al encender el equipo", Some("Arranca oculto en la bandeja, listo para avisarte."), &mut al_inicio, cfg!(target_os = "linux")) {
            if let Err(e) = crate::sistema::iniciar_con_el_equipo(al_inicio) {
                aviso(app, &format!("No se pudo cambiar: {e}"));
            }
        }
        grupo(ui, "Sesión", GRIS());
        fila_interruptor(
            ui,
            "Mantener la sesión iniciada",
            Some("Si lo desactivas, al salir de WhatsApp se cierra la sesión y se borran los chats de este equipo. Útil en un computador compartido."),
            &mut l.mantener_sesion,
            true,
        );
    });
}

fn pant_chats(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    cabecera_atras(app, ui, ctx, Pantalla::Chats);
    desplazable(ui, Pantalla::Chats, |ui| {
        grupo(ui, "Pantalla", GRIS());
        if fila_nav(ui, None, "Estilo", Some(etiqueta_tema(l.tema))) {
            abrir_modal(ctx, Modal::Tema(l.tema));
        }
        if fila_nav(ui, None, "Estilo predeterminado del chat", None) {
            ir(app, ctx, Pantalla::ChatsEstilo);
        }
        grupo(ui, "Ajustes de chats", GRIS());
        if fila_nav(ui, None, "Calidad de subida de los archivos multimedia", Some(if l.subida_hd { "Calidad HD" } else { "Calidad estándar" })) {
            ir(app, ctx, Pantalla::ChatsSubida);
        }
        if fila_nav(ui, None, "Calidad de descarga automática", Some(if l.descarga_hd { "Calidad HD" } else { "Calidad estándar" })) {
            ir(app, ctx, Pantalla::ChatsDescarga);
        }
        if fila_nav(ui, None, "Descarga automática de archivos multimedia", None) {
            ir(app, ctx, Pantalla::ChatsDescargaAuto);
        }
        fila_interruptor(ui, "Corrección ortográfica", Some("Revisa la ortografía mientras escribes"), &mut l.ortografia, true);
        fila_interruptor(ui, "Reemplaza texto con emojis", Some("El emoji reemplazará el texto específico mientras escribes"), &mut l.emojis_texto, true);
        fila_interruptor(ui, "Enter para enviar", Some("Se enviará tu mensaje cuando presiones la tecla Enter."), &mut l.enter_envia, true);
    });
}

// ---- Personalización (temas, colores, fondo del chat, tamaños) ---------------------------------
//
// Todo cambio pasa por `cambiar_tema`: aplica el tema al momento (vista previa en vivo) y lo
// guarda en disco cuando se suelta el ratón (`guardar_tema_pendiente`, al final de cada cuadro).

const CLAVE_TEMA_SUCIO: &str = "aj2_tema_sucio";
const CLAVE_TEMA_HISTORIAL: &str = "aj2_tema_historial";
const CLAVE_AVANZADOS: &str = "aj2_tema_avanzados";
const CLAVE_EXPLORADOR: &str = "aj2_tema_explorador";
const CLAVE_RUTA_FONDO: &str = "aj2_tema_ruta_fondo";
const CLAVE_BORRADOR_ESCALA: &str = "aj2_tema_borrador_escala";
const CLAVE_BORRADOR_ANCHO: &str = "aj2_tema_borrador_ancho";
const CLAVE_ACENTO_LIBRE: &str = "aj2_tema_acento_libre";

/// Modifica el tema activo. Guarda un paso de "Deshacer" por gesto (no uno por cuadro al arrastrar).
/// Imagen elegida en el explorador del sistema (la deja el hilo de zenity).
static SELECCION_SISTEMA: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Abre el explorador de archivos del sistema para elegir una imagen. `false` si no se pudo.
fn abrir_selector_sistema(inicio: Option<PathBuf>) -> bool {
    // Diálogo nativo del sistema (zenity en Linux, el de Windows/macOS con rfd) en un hilo.
    std::thread::spawn(move || {
        let filtros: &[crate::sistema::Filtro] = &[
            ("Imágenes y fondos animados", &["jpg", "jpeg", "png", "webp", "avif", "heic", "gif", "bmp", "mp4", "webm", "mkv", "mov", "m4v"]),
            ("Imágenes", &["jpg", "jpeg", "png", "webp", "avif", "heic", "bmp"]),
            ("Fondos animados (video o GIF)", &["mp4", "webm", "mkv", "mov", "m4v", "gif"]),
        ];
        if let Ok(Some(r)) = crate::sistema::elegir_archivo("Elegir imagen de fondo", filtros, inicio.as_deref()) {
            let ruta = convertir_si_hace_falta(r);
            if let Ok(mut s) = SELECCION_SISTEMA.lock() {
                *s = Some(ruta);
            }
            crate::estado::redibujar();
        }
    });
    true
}

/// AVIF/HEIC (u otro formato que no lee `image`): se convierte a PNG en la caché con
/// GdkPixbuf del sistema (python3-gi) y se usa esa copia.
fn convertir_si_hace_falta(ruta: PathBuf) -> PathBuf {
    if super::fondo_video::es_video(&ruta) || image::open(&ruta).is_ok() {
        return ruta;
    }
    let dir = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("whatsapp-rust-nativo").join("fondos");
    let _ = std::fs::create_dir_all(&dir);
    let nombre = ruta.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "fondo".into());
    let destino = dir.join(format!("{nombre}.png"));
    let script = "import sys, gi\ngi.require_version('GdkPixbuf', '2.0')\nfrom gi.repository import GdkPixbuf\nGdkPixbuf.Pixbuf.new_from_file(sys.argv[1]).savev(sys.argv[2], 'png', [], [])\n";
    let ok = cfg!(target_os = "linux") && std::process::Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(&ruta)
        .arg(&destino)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok && destino.is_file() { destino } else { ruta }
}

/// Guarda el tema enseguida (para cambios que no vienen de arrastrar un deslizador).
fn guardar_tema_ya() {
    tema::guardar();
}

fn cambiar_tema(ctx: &egui::Context, f: impl FnOnce(&mut Tema)) {
    let antes = tema::actual();
    let mut t = antes.clone();
    f(&mut t);
    if t == antes {
        return;
    }
    if !leer::<bool>(ctx, CLAVE_TEMA_SUCIO).unwrap_or(false) {
        let mut h: Vec<Tema> = leer(ctx, CLAVE_TEMA_HISTORIAL).unwrap_or_default();
        h.push(antes);
        if h.len() > 20 {
            h.remove(0);
        }
        guardar(ctx, CLAVE_TEMA_HISTORIAL, h);
    }
    tema::aplicar(t);
    guardar(ctx, CLAVE_TEMA_SUCIO, true);
}

/// Escribe el tema en disco cuando ya no se está arrastrando nada.
fn guardar_tema_pendiente(ctx: &egui::Context) {
    if leer::<bool>(ctx, CLAVE_TEMA_SUCIO).unwrap_or(false) && !ctx.input(|i| i.pointer.any_down()) {
        tema::guardar();
        guardar(ctx, CLAVE_TEMA_SUCIO, false);
    }
}

/// Un tema predefinido conservando las preferencias que no son colores (tamaños, compacto…).
fn con_preferencias(mut nuevo: Tema, de: &Tema) -> Tema {
    nuevo.escala_letra = de.escala_letra;
    nuevo.radio_burbuja = de.radio_burbuja;
    nuevo.compacto = de.compacto;
    nuevo.emoji_grande = de.emoji_grande;
    nuevo.animaciones = de.animaciones;
    nuevo.ancho_lista = de.ancho_lista;
    nuevo
}

fn aplicar_preset(ctx: &egui::Context, nuevo: Tema) {
    cambiar_tema(ctx, |t| *t = con_preferencias(nuevo, t));
}

/// Número pseudoaleatorio barato (para "Tema aleatorio").
fn azar() -> u64 {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    n ^ (n >> 17).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

/// Archivo para exportar/importar el tema.
fn ruta_tema_exportado() -> PathBuf {
    dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from(".")).join("tema-whatsapp.json")
}

/// Color "de fondo" representativo del chat (para las miniaturas).
fn color_fondo_chat(t: &Tema) -> Color32 {
    match &t.fondo_chat {
        FondoChat::Solido(c) => c.color(),
        FondoChat::Degradado(a, _) => a.color(),
        FondoChat::Garabatos | FondoChat::Imagen { .. } => t.fondo.color(),
    }
}

/// Pinta el fondo del chat del tema `t` en `rect` (vistas previas).
fn pintar_fondo_chat(app: &mut App, ctx: &egui::Context, p: &Painter, rect: Rect, t: &Tema) {
    match &t.fondo_chat {
        FondoChat::Garabatos => {
            p.rect_filled(rect, 0.0, t.fondo.color());
            let col = t.garabatos.color();
            if t.garabatos.3 > 0 {
                // Trazos sencillos que imitan los garabatos de WhatsApp.
                let st = Stroke::new(1.3, col);
                let mut y = rect.top() + 18.0;
                let mut fila = 0;
                while y < rect.bottom() {
                    let mut x = rect.left() + if fila % 2 == 0 { 18.0 } else { 48.0 };
                    let mut k = fila;
                    while x < rect.right() {
                        match k % 3 {
                            0 => {
                                p.circle_stroke(pos2(x, y), 6.0, st);
                            }
                            1 => {
                                p.rect_stroke(Rect::from_center_size(pos2(x, y), vec2(11.0, 8.0)), 2.0, st, egui::StrokeKind::Middle);
                            }
                            _ => {
                                p.line_segment([pos2(x - 6.0, y + 4.0), pos2(x, y - 5.0)], st);
                                p.line_segment([pos2(x, y - 5.0), pos2(x + 6.0, y + 4.0)], st);
                            }
                        }
                        x += 60.0;
                        k += 1;
                    }
                    y += 38.0;
                    fila += 1;
                }
            }
        }
        FondoChat::Solido(c) => {
            p.rect_filled(rect, 0.0, c.color());
        }
        FondoChat::Degradado(a, b) => {
            let mut m = egui::Mesh::default();
            m.colored_vertex(rect.left_top(), a.color());
            m.colored_vertex(rect.right_top(), a.color());
            m.colored_vertex(rect.left_bottom(), b.color());
            m.colored_vertex(rect.right_bottom(), b.color());
            m.add_triangle(0, 1, 2);
            m.add_triangle(1, 3, 2);
            p.add(Shape::mesh(m));
        }
        FondoChat::Imagen { ruta, oscurecer } => {
            p.rect_filled(rect, 0.0, t.fondo.color());
            let clave = format!("fondo-chat:{}", ruta.display());
            let tx = if super::fondo_video::es_video(ruta) {
                super::fondo_video::textura(ctx, ruta)
            } else {
                app.tex_archivo(ctx, &clave, ruta, 1600)
            };
            if let Some(tx) = tx {
                let [w, h] = tx.size();
                let (w, h) = (w.max(1) as f32, h.max(1) as f32);
                let (ar_t, ar_r) = (w / h, rect.width() / rect.height().max(1.0));
                let uv = if ar_t > ar_r {
                    let f = ar_r / ar_t;
                    Rect::from_min_max(pos2(0.5 - f / 2.0, 0.0), pos2(0.5 + f / 2.0, 1.0))
                } else {
                    let f = ar_t / ar_r;
                    Rect::from_min_max(pos2(0.0, 0.5 - f / 2.0), pos2(1.0, 0.5 + f / 2.0))
                };
                p.image(tx.id(), rect, uv, Color32::WHITE);
            }
            p.rect_filled(rect, 0.0, Color32::from_black_alpha(*oscurecer));
        }
    }
}

/// Paleta de pintor (icono de la fila "Personalización").
fn ic_paleta(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let s = tam / 24.0;
    let st = trazo(tam, color);
    // Contorno de la paleta con el hueco del pulgar.
    let pts: Vec<Pos2> = (0..=40)
        .map(|i| {
            let a = 0.35 + i as f32 / 40.0 * (std::f32::consts::TAU - 0.7);
            c + vec2(a.cos() * 9.0 * s, a.sin() * 8.0 * s)
        })
        .collect();
    p.add(Shape::line(pts, st));
    p.circle_stroke(c + vec2(5.5 * s, 0.0), 2.2 * s, st);
    for (dx, dy) in [(-4.5, -3.5), (0.0, -5.0), (-5.0, 2.0), (-1.0, 4.5)] {
        p.circle_filled(c + vec2(dx * s, dy * s), 1.5 * s, color);
    }
}

/// Miniatura de un tema: mini lista de chats + mini burbujas con sus colores. Nombre debajo.
fn tarjeta_tema(ui: &mut Ui, rect: Rect, i: usize, t: &Tema, sel: bool) -> Response {
    let r = ui.interact(rect, ui.id().with(("aj2-tema-preset", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let prev = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - 24.0));
    p.rect_filled(prev, 8.0, color_fondo_chat(t));
    // Lista de chats a la izquierda.
    let lista = Rect::from_min_max(prev.min, pos2(prev.left() + prev.width() * 0.4, prev.bottom()));
    p.rect_filled(lista, 8.0, t.fondo.color());
    p.rect_filled(Rect::from_min_max(pos2(lista.right() - 8.0, lista.top()), lista.max), 0.0, t.fondo.color());
    for k in 0..3 {
        let y = lista.top() + 12.0 + k as f32 * 15.0;
        p.circle_filled(pos2(lista.left() + 9.0, y), 4.5, t.avatar_fondo.color());
        p.rect_filled(Rect::from_min_size(pos2(lista.left() + 17.0, y - 4.0), vec2(lista.width() - 24.0, 3.0)), 1.5, t.texto.color().gamma_multiply(0.8));
        p.rect_filled(Rect::from_min_size(pos2(lista.left() + 17.0, y + 1.5), vec2(lista.width() * 0.45, 2.5)), 1.0, t.gris.color().gamma_multiply(0.7));
    }
    p.circle_filled(pos2(lista.right() - 9.0, lista.bottom() - 9.0), 5.0, t.acento.color());
    // Burbujas.
    let chat = Rect::from_min_max(pos2(lista.right(), prev.top()), prev.max);
    let rad = (t.radio_burbuja * 0.4).clamp(0.0, 6.0);
    p.rect_filled(Rect::from_min_size(chat.min + vec2(6.0, 10.0), vec2(chat.width() * 0.55, 11.0)), rad, t.burbuja_otro.color());
    p.rect_filled(Rect::from_min_size(pos2(chat.right() - 6.0 - chat.width() * 0.6, chat.top() + 27.0), vec2(chat.width() * 0.6, 11.0)), rad, t.burbuja_mia.color());
    p.rect_filled(Rect::from_min_size(chat.min + vec2(6.0, 44.0), vec2(chat.width() * 0.4, 11.0)), rad, t.burbuja_otro.color());
    if sel {
        p.rect_stroke(prev.expand(2.0), 10.0, Stroke::new(2.5, VERDE()), egui::StrokeKind::Outside);
    } else if r.hovered() {
        p.rect_stroke(prev.expand(1.0), 9.0, Stroke::new(1.5, GRIS()), egui::StrokeKind::Outside);
    }
    let g = super::una_linea(ui, &t.nombre, fuente(12.5), if sel { VERDE() } else { TEXTO() }, rect.width());
    let gs = g.size();
    ui.painter().galley(pos2(rect.center().x - gs.x / 2.0, rect.bottom() - 18.0), g, TEXTO());
    r.on_hover_text(format!("Aplicar el tema {}", t.nombre))
}

/// Fila "título — muestra de color" con selector al hacer clic. Devuelve el color si cambió.
fn fila_color(ui: &mut Ui, id: &str, titulo: &str, color: Rgba) -> Option<Rgba> {
    let ancho = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(ancho, 44.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 30.0, r.center().y), Align2::LEFT_CENTER, titulo, fuente(15.0), TEXTO());
    let mut c = color.color();
    let zona = Rect::from_center_size(pos2(r.right() - 52.0, r.center().y), vec2(44.0, 26.0));
    let resp = ui.push_id(("aj2-color", id), |ui| ui.put(zona, |ui: &mut Ui| egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque))).inner;
    if resp.changed() { Some(Rgba::desde(c)) } else { None }
}

/// Título + valor a la derecha + deslizador a lo ancho. Devuelve la respuesta del deslizador.
fn fila_deslizador(ui: &mut Ui, titulo: &str, valor: &str, v: &mut f32, rango: std::ops::RangeInclusive<f32>, paso: f64) -> Response {
    let ancho = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(ancho, 30.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 30.0, r.center().y + 4.0), Align2::LEFT_CENTER, titulo, fuente(15.0), TEXTO());
    ui.painter().text(pos2(r.right() - 30.0, r.center().y + 4.0), Align2::RIGHT_CENTER, valor, fuente(13.5), GRIS());
    let (fila, _) = ui.allocate_exact_size(vec2(ancho, 34.0), Sense::hover());
    let zona = Rect::from_min_max(pos2(fila.left() + 30.0, fila.top() + 5.0), pos2(fila.right() - 30.0, fila.bottom() - 5.0));
    let w = zona.width();
    ui.put(zona, |ui: &mut Ui| {
        ui.spacing_mut().slider_width = w;
        ui.add(egui::Slider::new(v, rango).show_value(false).step_by(paso))
    })
}

/// Botón con texto (píldora con borde) en su propia fila. Devuelve true si se pulsó.
fn boton_fila(ui: &mut Ui, id: &str, texto: &str, color: Color32) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let w = ancho_texto(ui.painter(), texto, negrita(14.0)) + 36.0;
    let b = Rect::from_min_size(pos2(r.left() + 30.0, r.top() + 5.0), vec2(w, 36.0));
    pildora(ui, b, ("aj2-boton", id), FONDO_RIEL(), texto, negrita(14.0), color, Some(super::BORDE())).clicked()
}

/// Imágenes y carpetas de `dir` (carpetas primero, sin ocultos).
fn listar_imagenes(dir: &std::path::Path) -> Vec<(PathBuf, bool)> {
    let ext_ok = |p: &std::path::Path| {
        p.extension().and_then(|e| e.to_str()).map(|e| matches!(e.to_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp")).unwrap_or(false)
    };
    let mut v: Vec<(PathBuf, bool)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .filter_map(|e| {
                    let p = e.path();
                    let es_dir = e.metadata().ok()?.is_dir();
                    (es_dir || ext_ok(&p)).then_some((p, es_dir))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.file_name().map(|n| n.to_string_lossy().to_lowercase()).cmp(&b.0.file_name().map(|n| n.to_string_lossy().to_lowercase()))));
    v
}

/// Explorador de imágenes dentro del panel ("Elegir imagen…"). Devuelve la imagen elegida.
fn explorador_imagenes(ui: &mut Ui, ctx: &egui::Context) -> Option<PathBuf> {
    let dir: PathBuf = leer::<Option<PathBuf>>(ctx, CLAVE_EXPLORADOR).flatten()?;
    let mut elegido = None;
    let mut nuevo_dir: Option<Option<PathBuf>> = None;
    let (cab, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    if boton_icono(ui, pos2(cab.left() + 42.0, cab.center().y), 15.0, "aj2-exp-arriba", |p, c, col| iconos::atras(p, c, 18.0, col))
        .on_hover_text("Carpeta superior")
        .clicked()
    {
        nuevo_dir = Some(dir.parent().map(|p| p.to_path_buf()));
    }
    pintar_linea(ui, pos2(cab.left() + 64.0, cab.center().y - 9.0), &dir.display().to_string(), fuente(13.0), GRIS(), cab.width() - 120.0);
    if boton_icono(ui, pos2(cab.right() - 40.0, cab.center().y), 15.0, "aj2-exp-cerrar", |p, c, col| iconos::cerrar(p, c, 18.0, col))
        .on_hover_text("Cerrar")
        .clicked()
    {
        nuevo_dir = Some(None);
    }
    let entradas = listar_imagenes(&dir);
    egui::ScrollArea::vertical().id_salt("aj2-exp-lista").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if entradas.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            ui.painter().text(pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, "No hay imágenes en esta carpeta", fuente(13.5), GRIS());
        }
        for (ruta, es_dir) in &entradas {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
            if !ui.is_rect_visible(r) {
                continue;
            }
            let int = Rect::from_min_max(pos2(r.left() + 24.0, r.top()), pos2(r.right() - 20.0, r.bottom()));
            if resp.hovered() {
                ui.painter().rect_filled(int, 8.0, HOVER());
            }
            let c = pos2(int.left() + 18.0, r.center().y);
            if *es_dir {
                let rc = Rect::from_center_size(c, vec2(18.0, 13.0));
                ui.painter().rect_filled(rc, 2.0, GRIS_ICONO());
                ui.painter().rect_filled(Rect::from_min_size(rc.min - vec2(0.0, 3.0), vec2(8.0, 4.0)), 1.0, GRIS_ICONO());
            } else {
                iconos::foto(ui.painter(), c, 18.0, GRIS_ICONO());
            }
            let nombre = ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            pintar_linea(ui, pos2(int.left() + 40.0, r.center().y - 9.0), &nombre, fuente(14.0), TEXTO(), int.width() - 50.0);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                if *es_dir {
                    nuevo_dir = Some(Some(ruta.clone()));
                } else {
                    elegido = Some(ruta.clone());
                }
            }
        }
    });
    if elegido.is_some() {
        nuevo_dir = Some(None);
    }
    if let Some(d) = nuevo_dir {
        guardar(ctx, CLAVE_EXPLORADOR, d.filter(|p| p.is_dir()));
    }
    elegido
}

/// Panel izquierdo de Ajustes → Personalización.
/// Packs de emojis: el del sistema y los libres que se descargan al elegirlos.
fn seccion_emojis(app: &App, ui: &mut Ui, ctx: &egui::Context, t: &Tema) {
    use super::fuentes;
    grupo(ui, "Emojis", GRIS());
    let ancho = ui.available_width();
    for p in fuentes::PACKS {
        let (rect, resp) = ui.allocate_exact_size(vec2(ancho, 66.0), Sense::click());
        let listo = fuentes::disponible(p.id);
        let bajando = fuentes::progreso(p.id);
        let sel = t.pack_emojis == p.id && listo;
        if resp.hovered() {
            ui.painter().rect_filled(rect.shrink2(vec2(10.0, 2.0)), 10.0, HOVER());
        }
        dibujar_radio(ui.painter(), pos2(rect.left() + 40.0, rect.center().y), sel);
        let x = rect.left() + 66.0;
        // Con el pack ya puesto hay una muestra a la derecha; si no, solo el botón de descarga.
        let familia = fuentes::familia(p.id);
        let derecha = rect.right() - if familia.is_some() { 150.0 } else { 62.0 };
        pintar_linea(ui, pos2(x, rect.top() + 12.0), p.nombre, fuente(15.5), TEXTO(), derecha - x);
        let sub = match bajando {
            Some(v) if v >= 0.0 => format!("Descargando… {:.0} %", v * 100.0),
            Some(_) => "No se pudo descargar. Pulsa para reintentar.".to_string(),
            None if !listo => format!("{} · {:.0} MB", p.detalle, p.megas.max(1.0)),
            None => p.detalle.to_string(),
        };
        let r_sub = Rect::from_min_size(pos2(x, rect.top() + 34.0), vec2(derecha - x, 18.0));
        pintar_linea(ui, r_sub.min, &sub, fuente(12.5), if bajando.is_some_and(|v| v < 0.0) { ROJO() } else { GRIS() }, r_sub.width());
        if let Some(v) = bajando.filter(|v| *v >= 0.0) {
            let b = Rect::from_min_size(pos2(x, rect.bottom() - 8.0), vec2(derecha - x, 3.0));
            ui.painter().rect_filled(b, 1.5, CAMPO());
            ui.painter().rect_filled(Rect::from_min_size(b.min, vec2(b.width() * v, 3.0)), 1.5, VERDE());
        }
        // Muestra con el propio pack, o el botón de descarga.
        let c = pos2(rect.right() - 86.0, rect.center().y);
        let mut borrar = false;
        match familia {
            Some(f) => {
                ui.painter().text(c, Align2::CENTER_CENTER, "😀❤👍🎉", FontId::new(21.0, f), Color32::WHITE);
                if p.url.is_some() && !sel {
                    let cb = pos2(rect.right() - 24.0, rect.center().y);
                    let rb = ui.interact(Rect::from_center_size(cb, Vec2::splat(28.0)), ui.id().with(("aj2-pack-borrar", p.id)), Sense::click());
                    iconos::papelera(ui.painter(), cb, 17.0, if rb.hovered() { ROJO() } else { GRIS_ICONO() });
                    borrar = rb.on_hover_text("Borrar este pack del equipo").clicked();
                }
            }
            None if bajando.is_none_or(|v| v < 0.0) => iconos::descarga(ui.painter(), pos2(rect.right() - 40.0, rect.center().y), 22.0, GRIS_ICONO()),
            None => {}
        }
        let resp = if p.licencia.is_empty() { resp } else { resp.on_hover_text(format!("Licencia: {}", p.licencia)) };
        if borrar {
            fuentes::borrar(p.id);
        } else if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && bajando.is_none_or(|v| v < 0.0) {
            if !listo {
                fuentes::descargar(p.id);
            }
            // Se elige ya; mientras baja se ven los del sistema y cambia solo al terminar.
            cambiar_tema(ctx, |t| t.pack_emojis = p.id.to_string());
            tema::guardar();
        }
    }
    nota(app, ui, "Los emojis de WhatsApp y de Apple tienen derechos de autor y no se pueden incluir. Estos packs son libres.", None);
}

fn pant_personalizacion(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    cabecera_atras(app, ui, ctx, Pantalla::Personalizacion);
    let t = tema::actual();
    desplazable(ui, Pantalla::Personalizacion, |ui| {
        // --- Temas -----------------------------------------------------------------------
        grupo(ui, "Temas", GRIS());
        let columnas = 3usize;
        let hueco = 12.0;
        let ancho = ui.available_width();
        let w = ((ancho - 60.0 - hueco * (columnas - 1) as f32) / columnas as f32).max(60.0);
        let h = 74.0 + 24.0;
        let filas = tema::PRESETS.len().div_ceil(columnas);
        let (zona, _) = ui.allocate_exact_size(vec2(ancho, filas as f32 * (h + hueco)), Sense::hover());
        for (i, (_, constructor)) in tema::PRESETS.iter().enumerate() {
            let preset = constructor();
            let (fi, co) = (i / columnas, i % columnas);
            let rect = Rect::from_min_size(pos2(zona.left() + 30.0 + co as f32 * (w + hueco), zona.top() + fi as f32 * (h + hueco)), vec2(w, h));
            let sel = preset.nombre == t.nombre;
            if tarjeta_tema(ui, rect, i, &preset, sel).clicked() {
                aplicar_preset(ctx, preset);
            }
        }
        let (fila, _) = ui.allocate_exact_size(vec2(ancho, 48.0), Sense::hover());
        let w1 = ancho_texto(ui.painter(), "Tema aleatorio", negrita(14.0)) + 36.0;
        let b1 = Rect::from_min_size(pos2(fila.left() + 30.0, fila.top() + 6.0), vec2(w1, 36.0));
        if pildora(ui, b1, "aj2-tema-azar", FONDO_RIEL(), "Tema aleatorio", negrita(14.0), VERDE(), Some(super::BORDE())).on_hover_text("Elige un tema y un acento al azar").clicked() {
            let n = azar();
            let mut nuevo = (tema::PRESETS[(n % tema::PRESETS.len() as u64) as usize].1)();
            if (n >> 8) % 2 == 0 {
                nuevo = nuevo.con_acento(tema::ACENTOS[((n >> 16) % tema::ACENTOS.len() as u64) as usize]);
            }
            aplicar_preset(ctx, nuevo);
        }
        let historial: Vec<Tema> = leer(ctx, CLAVE_TEMA_HISTORIAL).unwrap_or_default();
        if !historial.is_empty() {
            let w2 = ancho_texto(ui.painter(), "Deshacer", negrita(14.0)) + 36.0;
            let b2 = Rect::from_min_size(pos2(b1.right() + 10.0, b1.top()), vec2(w2, 36.0));
            if pildora(ui, b2, "aj2-tema-deshacer", FONDO_RIEL(), "Deshacer", negrita(14.0), VERDE(), Some(super::BORDE())).on_hover_text("Volver al tema anterior").clicked() {
                let mut h = historial.clone();
                if let Some(previo) = h.pop() {
                    tema::aplicar(previo);
                    tema::guardar();
                    guardar(ctx, CLAVE_TEMA_HISTORIAL, h);
                }
            }
        }
        separador(ui);

        // --- Color de acento -------------------------------------------------------------
        grupo(ui, "Color de acento", GRIS());
        let por_fila = (((ancho - 60.0) / 40.0).floor() as usize).max(1);
        let total = tema::ACENTOS.len() + 1;
        let (zona, _) = ui.allocate_exact_size(vec2(ancho, total.div_ceil(por_fila) as f32 * 40.0 + 4.0), Sense::hover());
        let libre: bool = leer(ctx, CLAVE_ACENTO_LIBRE).unwrap_or(false);
        for (i, a) in tema::ACENTOS.iter().enumerate() {
            let c = pos2(zona.left() + 30.0 + 17.0 + (i % por_fila) as f32 * 40.0, zona.top() + 20.0 + (i / por_fila) as f32 * 40.0);
            let r = ui.interact(Rect::from_center_size(c, Vec2::splat(36.0)), ui.id().with(("aj2-acento", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            ui.painter().circle_filled(c, if r.hovered() { 15.0 } else { 14.0 }, a.color());
            if t.acento == *a {
                ui.painter().circle_stroke(c, 18.0, Stroke::new(2.0, TEXTO()));
            }
            if r.clicked() {
                let a = *a;
                cambiar_tema(ctx, |t| *t = t.clone().con_acento(a));
                guardar(ctx, CLAVE_ACENTO_LIBRE, false);
            }
        }
        // "Personalizado": círculo con "+" que abre el selector.
        let i = tema::ACENTOS.len();
        let c = pos2(zona.left() + 30.0 + 17.0 + (i % por_fila) as f32 * 40.0, zona.top() + 20.0 + (i / por_fila) as f32 * 40.0);
        let r = ui.interact(Rect::from_center_size(c, Vec2::splat(36.0)), ui.id().with("aj2-acento-libre"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Personalizado");
        let propio = !tema::ACENTOS.contains(&t.acento);
        ui.painter().circle_stroke(c, 14.0, Stroke::new(1.5, GRIS()));
        if propio {
            ui.painter().circle_filled(c, 10.0, t.acento.color());
            ui.painter().circle_stroke(c, 18.0, Stroke::new(2.0, TEXTO()));
        } else {
            iconos::mas(ui.painter(), c, 16.0, GRIS_ICONO());
        }
        if r.clicked() {
            guardar(ctx, CLAVE_ACENTO_LIBRE, !libre);
        }
        if libre || propio {
            if let Some(c) = fila_color(ui, "acento", "Personalizado", t.acento) {
                cambiar_tema(ctx, |t| *t = t.clone().con_acento(c));
            }
        }

        // --- Colores avanzados (desplegable) ---------------------------------------------
        let abierto: bool = leer(ctx, CLAVE_AVANZADOS).unwrap_or(false);
        let (fila, resp) = ui.allocate_exact_size(vec2(ancho, 48.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(fila.shrink2(vec2(10.0, 0.0)), 10.0, HOVER());
        }
        ui.painter().text(pos2(fila.left() + 30.0, fila.center().y), Align2::LEFT_CENTER, "Colores avanzados", fuente(16.0), TEXTO());
        let cc = pos2(fila.right() - 32.0, fila.center().y);
        if abierto {
            iconos::chevron_abajo(ui.painter(), cc, 20.0, GRIS_ICONO());
        } else {
            chevron(ui.painter(), cc, 1.0, 22.0, GRIS_ICONO());
        }
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            guardar(ctx, CLAVE_AVANZADOS, !abierto);
        }
        if abierto {
            let campos: [(&str, fn(&mut Tema) -> &mut Rgba); 8] = [
                ("Burbuja propia", |t| &mut t.burbuja_mia),
                ("Burbuja ajena", |t| &mut t.burbuja_otro),
                ("Fondo", |t| &mut t.fondo),
                ("Fondo de la barra lateral", |t| &mut t.fondo_riel),
                ("Texto", |t| &mut t.texto),
                ("Texto secundario", |t| &mut t.gris),
                ("Vistos azules", |t| &mut t.azul_visto),
                ("Botones de peligro", |t| &mut t.rojo),
            ];
            for (nombre, campo) in campos {
                let mut copia = t.clone();
                let actual = *campo(&mut copia);
                if let Some(c) = fila_color(ui, nombre, nombre, actual) {
                    cambiar_tema(ctx, |t| *campo(t) = c);
                }
            }
        }
        separador(ui);

        seccion_emojis(app, ui, ctx, &t);
        separador(ui);

        // --- Fondo del chat --------------------------------------------------------------
        grupo(ui, "Fondo del chat", GRIS());
        let tipo = match &t.fondo_chat {
            FondoChat::Garabatos => 0,
            FondoChat::Solido(_) => 1,
            FondoChat::Degradado(..) => 2,
            FondoChat::Imagen { .. } => 3,
        };
        if fila_radio(ui, "Garabatos de WhatsApp", None, tipo == 0) && tipo != 0 {
            cambiar_tema(ctx, |t| t.fondo_chat = FondoChat::Garabatos);
        }
        if tipo == 0 {
            let mut on = t.garabatos.3 > 0;
            if fila_interruptor(ui, "Mostrar trazos", None, &mut on, true) {
                let a = if on { if t.claro { 18 } else { 9 } } else { 0 };
                cambiar_tema(ctx, |t| t.garabatos = Rgba(a, a, a, a));
            }
            if on {
                let mut v = t.garabatos.3 as f32;
                let txt = format!("{}", v as u8);
                if fila_deslizador(ui, "Opacidad de los trazos", &txt, &mut v, 1.0..=40.0, 1.0).changed() {
                    let a = v.round().clamp(1.0, 40.0) as u8;
                    cambiar_tema(ctx, |t| t.garabatos = Rgba(a, a, a, a));
                }
            }
        }
        if fila_radio(ui, "Color sólido", None, tipo == 1) && tipo != 1 {
            let base = Rgba::desde(color_fondo_chat(&t));
            cambiar_tema(ctx, |t| t.fondo_chat = FondoChat::Solido(base));
        }
        if let FondoChat::Solido(c) = &t.fondo_chat {
            if let Some(n) = fila_color(ui, "solido", "Color", *c) {
                cambiar_tema(ctx, |t| t.fondo_chat = FondoChat::Solido(n));
            }
        }
        if fila_radio(ui, "Degradado", None, tipo == 2) && tipo != 2 {
            let (a, b) = (t.fondo, t.burbuja_mia);
            cambiar_tema(ctx, |t| t.fondo_chat = FondoChat::Degradado(a, b));
        }
        if let FondoChat::Degradado(a, b) = &t.fondo_chat {
            let (a, b) = (*a, *b);
            if let Some(n) = fila_color(ui, "degradado-a", "Color de arriba", a) {
                cambiar_tema(ctx, |t| t.fondo_chat = FondoChat::Degradado(n, b));
            }
            if let Some(n) = fila_color(ui, "degradado-b", "Color de abajo", b) {
                cambiar_tema(ctx, |t| t.fondo_chat = FondoChat::Degradado(a, n));
            }
        }
        if fila_radio(ui, "Imagen o fondo animado", Some("Foto, GIF o video (MP4, WebM…), como los de Hidamari"), tipo == 3) && tipo != 3 {
            let inicio = dirs::picture_dir().or_else(dirs::home_dir);
            guardar(ctx, CLAVE_EXPLORADOR, inicio);
        }
        if tipo == 3 || leer::<Option<PathBuf>>(ctx, CLAVE_EXPLORADOR).flatten().is_some() {
            let oscurecer_actual = match &t.fondo_chat {
                FondoChat::Imagen { oscurecer, .. } => *oscurecer,
                _ => 80,
            };
            if boton_fila(ui, "elegir-imagen", "Elegir imagen…", VERDE()) {
                let inicio = match &t.fondo_chat {
                    FondoChat::Imagen { ruta, .. } => ruta.parent().map(|p| p.to_path_buf()),
                    _ => None,
                }
                .or_else(dirs::picture_dir)
                .or_else(dirs::home_dir);
                // Explorador de archivos del sistema (zenity); si no está, el explorador interno.
                if !abrir_selector_sistema(inicio.clone()) {
                    guardar(ctx, CLAVE_EXPLORADOR, inicio);
                }
            }
            if let Some(ruta) = SELECCION_SISTEMA.lock().ok().and_then(|mut s| s.take()) {
                cambiar_tema(ctx, |t| t.fondo_chat = FondoChat::Imagen { ruta, oscurecer: oscurecer_actual });
                guardar_tema_ya();
            }
            if let Some(ruta) = explorador_imagenes(ui, ctx) {
                cambiar_tema(ctx, |t| t.fondo_chat = FondoChat::Imagen { ruta, oscurecer: oscurecer_actual });
            }
            // También se puede escribir o pegar la ruta.
            let mut buf: String = leer(ctx, CLAVE_RUTA_FONDO).unwrap_or_else(|| match &t.fondo_chat {
                FondoChat::Imagen { ruta, .. } => ruta.display().to_string(),
                _ => String::new(),
            });
            let r = campo_texto(ui, "ruta-fondo", &mut buf, "Ruta de la imagen (Enter para aplicar)", false);
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                let ruta = expandir_ruta(&buf);
                if ruta.is_file() {
                    cambiar_tema(ctx, |t| t.fondo_chat = FondoChat::Imagen { ruta, oscurecer: oscurecer_actual });
                } else {
                    aviso(app, "No se encontró esa imagen");
                }
            }
            if r.has_focus() || r.changed() {
                guardar(ctx, CLAVE_RUTA_FONDO, buf);
            } else {
                ctx.memory_mut(|m| m.data.remove::<String>(Id::new(CLAVE_RUTA_FONDO)));
            }
            if let FondoChat::Imagen { .. } = &t.fondo_chat {
                let mut amb = t.modo_ambiente;
                if fila_interruptor(ui, "Modo ambiente", Some("Los menús y paneles toman los colores de la imagen, como en YouTube"), &mut amb, true) {
                    cambiar_tema(ctx, |t| t.modo_ambiente = amb);
                    guardar_tema_ya();
                }
            }
            if let FondoChat::Imagen { ruta, oscurecer } = &t.fondo_chat {
                let ruta = ruta.clone();
                let mut v = *oscurecer as f32;
                let txt = format!("{} %", (v / 255.0 * 100.0).round());
                if fila_deslizador(ui, "Oscurecer", &txt, &mut v, 0.0..=230.0, 1.0).changed() {
                    let o = v.round().clamp(0.0, 230.0) as u8;
                    cambiar_tema(ctx, |t| t.fondo_chat = FondoChat::Imagen { ruta, oscurecer: o });
                }
            }
        }
        // Vista previa del fondo con dos burbujas de ejemplo.
        let (fila, _) = ui.allocate_exact_size(vec2(ancho, 150.0), Sense::hover());
        let caja = Rect::from_min_max(pos2(fila.left() + 30.0, fila.top() + 8.0), pos2(fila.right() - 30.0, fila.bottom() - 8.0));
        let p = ui.painter().with_clip_rect(caja);
        let t_ahora = tema::actual();
        pintar_fondo_chat(app, ctx, &p, caja, &t_ahora);
        let rad = t_ahora.radio_burbuja;
        let b1 = Rect::from_min_size(caja.min + vec2(14.0, 22.0), vec2(caja.width() * 0.55, 34.0));
        p.rect_filled(b1, rad, t_ahora.burbuja_otro.color());
        p.text(pos2(b1.left() + 10.0, b1.center().y), Align2::LEFT_CENTER, "¡Hola! ¿Qué tal?", fuente(13.5), t_ahora.texto.color());
        let b2 = Rect::from_min_size(pos2(caja.right() - 14.0 - caja.width() * 0.5, caja.top() + 72.0), vec2(caja.width() * 0.5, 34.0));
        p.rect_filled(b2, rad, t_ahora.burbuja_mia.color());
        p.text(pos2(b2.left() + 10.0, b2.center().y), Align2::LEFT_CENTER, "¡Muy bien! 😄", fuente(13.5), t_ahora.texto.color());
        iconos::doble_check(&p, pos2(b2.right() - 14.0, b2.bottom() - 9.0), 14.0, t_ahora.azul_visto.color());
        ui.painter().rect_stroke(caja, 8.0, Stroke::new(1.0, DIVISOR()), egui::StrokeKind::Outside);
        separador(ui);

        // --- Texto y burbujas ------------------------------------------------------------
        grupo(ui, "Texto y burbujas", GRIS());
        // Escala: se aplica al soltar (si no, el deslizador se movería bajo el ratón).
        let mut v: f32 = leer(ctx, CLAVE_BORRADOR_ESCALA).unwrap_or(t.escala_letra);
        let txt = format!("{:.0} %", v * 100.0);
        let r = fila_deslizador(ui, "Tamaño de la interfaz", &txt, &mut v, 0.8..=1.4, 0.05);
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            cambiar_tema(ctx, |t| t.escala_letra = v);
            ctx.memory_mut(|m| m.data.remove::<f32>(Id::new(CLAVE_BORRADOR_ESCALA)));
        } else if r.dragged() {
            guardar(ctx, CLAVE_BORRADOR_ESCALA, v);
        }
        let mut v = t.radio_burbuja;
        let txt = format!("{:.0} px", v);
        if fila_deslizador(ui, "Redondez de las burbujas", &txt, &mut v, 0.0..=18.0, 1.0).changed() {
            cambiar_tema(ctx, |t| t.radio_burbuja = v);
        }
        let mut v = t.emoji_grande;
        let txt = format!("{:.0} px", v);
        if fila_deslizador(ui, "Tamaño de los emojis grandes", &txt, &mut v, 28.0..=64.0, 1.0).changed() {
            cambiar_tema(ctx, |t| t.emoji_grande = v);
        }
        separador(ui);

        // --- Lista de chats --------------------------------------------------------------
        grupo(ui, "Lista de chats", GRIS());
        let mut compacto = t.compacto;
        if fila_interruptor(ui, "Modo compacto", Some("Filas más bajas y avatares más pequeños"), &mut compacto, true) {
            cambiar_tema(ctx, |t| t.compacto = compacto);
        }
        let mut anim = t.animaciones;
        if fila_interruptor(ui, "Animaciones", Some("Desplazamientos y transiciones suaves"), &mut anim, true) {
            cambiar_tema(ctx, |t| t.animaciones = anim);
        }
        // Ancho de la lista (0 = automático). Se aplica al soltar.
        let borrador: Option<f32> = leer(ctx, CLAVE_BORRADOR_ANCHO);
        let mut v: f32 = borrador.unwrap_or(if t.ancho_lista <= 0.0 { 400.0 } else { t.ancho_lista.clamp(280.0, 600.0) });
        let txt = if borrador.is_none() && t.ancho_lista <= 0.0 { "Automático".to_string() } else { format!("{:.0} px", v) };
        let r = fila_deslizador(ui, "Ancho de la lista de chats", &txt, &mut v, 280.0..=600.0, 10.0);
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            cambiar_tema(ctx, |t| t.ancho_lista = v);
            ctx.memory_mut(|m| m.data.remove::<f32>(Id::new(CLAVE_BORRADOR_ANCHO)));
        } else if r.dragged() {
            guardar(ctx, CLAVE_BORRADOR_ANCHO, v);
        }
        if t.ancho_lista > 0.0 && boton_fila(ui, "ancho-auto", "Automático", VERDE()) {
            cambiar_tema(ctx, |t| t.ancho_lista = 0.0);
        }
        separador(ui);

        // --- Copia de seguridad del tema y restablecer -------------------------------------
        grupo(ui, "Compartir tema", GRIS());
        let ruta = ruta_tema_exportado();
        if boton_fila(ui, "exportar", "Exportar tema", VERDE()) {
            match serde_json::to_vec_pretty(&tema::actual()) {
                Ok(b) if std::fs::write(&ruta, &b).is_ok() => aviso(app, &format!("Tema guardado en {}", ruta.display())),
                _ => aviso(app, "No se pudo exportar el tema"),
            }
        }
        if boton_fila(ui, "importar", "Importar tema", VERDE()) {
            match std::fs::read(&ruta).ok().and_then(|b| serde_json::from_slice::<Tema>(&b).ok()) {
                Some(nuevo) => {
                    cambiar_tema(ctx, |t| *t = nuevo);
                    aviso(app, "Tema importado");
                }
                None => aviso(app, &format!("No se encontró un tema válido en {}", ruta.display())),
            }
        }
        nota(app, ui, &format!("El tema se exporta e importa desde {}.", ruta.display()), None);
        separador(ui);
        if fila_ajuste(ui, Izq::Icono(ic_restablecer), "Restablecer tema predeterminado", None, Derecha::Nada, ROJO()).clicked() {
            cambiar_tema(ctx, |t| *t = Tema::default());
            guardar(ctx, CLAVE_ACENTO_LIBRE, false);
        }
    });
}

/// Panel derecho de Personalización: vista previa en vivo de la app con el tema activo.
fn vista_previa_tema(app: &mut App, ui: &mut Ui, ctx: &egui::Context) {
    let t = tema::pintado();
    let r = ui.max_rect();
    let p = ui.painter().clone();
    let cab = Rect::from_min_size(r.min, vec2(r.width(), 60.0));
    p.rect_filled(cab, 0.0, t.fondo_riel.color());
    p.text(pos2(cab.left() + 24.0, cab.center().y), Align2::LEFT_CENTER, "Vista previa del tema", negrita(17.0), t.texto.color());
    p.text(pos2(cab.right() - 24.0, cab.center().y), Align2::RIGHT_CENTER, &t.nombre, fuente(13.5), t.gris.color());
    let zona = Rect::from_min_max(pos2(r.left(), cab.bottom()), r.max);

    // Mini lista de chats.
    let w_lista = (zona.width() * 0.38).clamp(200.0, 360.0);
    let lista = Rect::from_min_max(zona.min, pos2(zona.left() + w_lista, zona.bottom()));
    p.rect_filled(lista, 0.0, t.fondo.color());
    p.vline(lista.right(), lista.y_range(), Stroke::new(1.0, t.divisor.color()));
    let (alto, radio) = if t.compacto { (56.0, 18.0) } else { (72.0, 22.0) };
    let ejemplos = [("Ana", "¡Nos vemos mañana! 👋", "10:42", 2u32), ("Familia", "Papá: Ya llegué", "9:15", 0), ("Trabajo", "Reunión a las 4", "ayer", 5), ("Luis", "Jajaja 😂", "ayer", 0)];
    for (k, (nombre, ultimo, hora, nl)) in ejemplos.iter().enumerate() {
        let fila = Rect::from_min_size(pos2(lista.left(), lista.top() + 8.0 + k as f32 * alto), vec2(lista.width(), alto));
        if k == 0 {
            p.rect_filled(fila.shrink2(vec2(8.0, 2.0)), 10.0, t.campo.color());
        }
        p.circle_filled(pos2(fila.left() + 16.0 + radio, fila.center().y), radio, t.avatar_fondo.color());
        let x = fila.left() + 28.0 + radio * 2.0;
        let dy = if t.compacto { 9.0 } else { 13.0 };
        p.text(pos2(x, fila.center().y - dy), Align2::LEFT_CENTER, *nombre, fuente(15.0), t.texto.color());
        p.text(pos2(x, fila.center().y + dy), Align2::LEFT_CENTER, *ultimo, fuente(13.0), t.gris.color());
        let col_hora = if *nl > 0 { t.acento.color() } else { t.gris.color() };
        p.text(pos2(fila.right() - 14.0, fila.center().y - dy), Align2::RIGHT_CENTER, *hora, fuente(11.5), col_hora);
        if *nl > 0 {
            let c = pos2(fila.right() - 24.0, fila.center().y + dy);
            p.circle_filled(c, 10.0, t.acento.color());
            p.text(c, Align2::CENTER_CENTER, nl.to_string(), negrita(11.0), t.texto_sobre_acento.color());
        }
    }

    // Conversación.
    let chat = Rect::from_min_max(pos2(lista.right() + 1.0, zona.top()), zona.max);
    let cab_chat = Rect::from_min_size(chat.min, vec2(chat.width(), 56.0));
    let cuerpo = Rect::from_min_max(pos2(chat.left(), cab_chat.bottom()), pos2(chat.right(), chat.bottom() - 62.0));
    let pc = p.with_clip_rect(cuerpo);
    pintar_fondo_chat(app, ctx, &pc, cuerpo, &t);
    p.rect_filled(cab_chat, 0.0, t.fondo_riel.color());
    p.circle_filled(pos2(cab_chat.left() + 34.0, cab_chat.center().y), 18.0, t.avatar_fondo.color());
    p.text(pos2(cab_chat.left() + 62.0, cab_chat.center().y - 8.0), Align2::LEFT_CENTER, "Ana", negrita(15.0), t.texto.color());
    p.text(pos2(cab_chat.left() + 62.0, cab_chat.center().y + 10.0), Align2::LEFT_CENTER, "en línea", fuente(12.5), t.gris.color());
    let mut y = cuerpo.top() + 24.0;
    let mensajes: [(&str, bool); 4] = [("¡Hola! ¿Cómo va todo?", false), ("Todo genial, probando el tema nuevo 🎨", true), ("¡Queda muy bien!", false), ("¿Verdad? 😄", true)];
    for (texto, mia) in mensajes {
        let g = pc.layout(texto.to_string(), fuente(14.0), t.texto.color(), (cuerpo.width() * 0.6).max(80.0));
        let w = g.size().x + 72.0;
        let h = g.size().y + 14.0;
        let x = if mia { cuerpo.right() - 40.0 - w } else { cuerpo.left() + 40.0 };
        let b = Rect::from_min_size(pos2(x, y), vec2(w, h));
        pc.rect_filled(b, t.radio_burbuja, if mia { t.burbuja_mia.color() } else { t.burbuja_otro.color() });
        pc.galley(pos2(b.left() + 9.0, b.top() + 7.0), g, t.texto.color());
        pc.text(pos2(b.right() - (if mia { 28.0 } else { 9.0 }), b.bottom() - 5.0), Align2::RIGHT_BOTTOM, "10:42", fuente(10.5), t.hora_burbuja.color());
        if mia {
            iconos::doble_check(&pc, pos2(b.right() - 16.0, b.bottom() - 10.0), 14.0, t.azul_visto.color());
        }
        y = b.bottom() + 8.0;
    }
    // Emoji grande suelto.
    pc.text(pos2(cuerpo.right() - 60.0, y + 4.0), Align2::RIGHT_TOP, "👍", fuente(t.emoji_grande), Color32::WHITE);

    // Barra de escribir.
    let barra = Rect::from_min_max(pos2(chat.left(), chat.bottom() - 62.0), chat.max);
    p.rect_filled(barra, 0.0, t.fondo.color());
    let pil = Rect::from_min_max(pos2(barra.left() + 16.0, barra.top() + 10.0), pos2(barra.right() - 16.0, barra.bottom() - 10.0));
    p.rect_filled(pil, pil.height() / 2.0, t.campo.color());
    p.text(pos2(pil.left() + 46.0, pil.center().y), Align2::LEFT_CENTER, "Escribe un mensaje", fuente(14.5), t.gris.color());
    iconos::emoji(&p, pos2(pil.left() + 22.0, pil.center().y), 20.0, t.gris_icono.color());
    let ce = pos2(pil.right() - 22.0, pil.center().y);
    p.circle_filled(ce, 16.0, t.acento.color());
    iconos::microfono(&p, ce, 16.0, t.texto_sobre_acento.color());
}

/// Tarjeta de vista previa de un estilo (fondo + dos burbujas).
fn tarjeta_estilo(ui: &mut Ui, rect: Rect, id: impl Hash + std::fmt::Debug, fondo: Color32, burbuja: Color32, sel: bool, nombre: &str) -> Response {
    let r = ui.interact(rect, ui.id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("Estilo de chat: {nombre}"));
    let p = ui.painter();
    p.rect_filled(rect, 10.0, fondo);
    let h = rect.height();
    let b1 = Rect::from_min_size(rect.min + vec2(8.0, h * 0.18), vec2(rect.width() * 0.5, h * 0.22));
    let b2 = Rect::from_min_size(pos2(rect.right() - 8.0 - rect.width() * 0.55, rect.top() + h * 0.55), vec2(rect.width() * 0.55, h * 0.22));
    p.rect_filled(b1, 5.0, BURBUJA_OTRO());
    p.rect_filled(b2, 5.0, burbuja);
    if sel {
        p.rect_stroke(rect, 10.0, Stroke::new(2.0, VERDE()), egui::StrokeKind::Inside);
        let c = pos2(rect.right() - 12.0, rect.top() + 12.0);
        p.circle_filled(c, 8.0, VERDE());
        iconos::check(p, c, 13.0, FONDO());
    } else if r.hovered() {
        p.rect_stroke(rect, 10.0, Stroke::new(1.0, GRIS()), egui::StrokeKind::Inside);
    }
    r
}

/// Cuadrícula de tarjetas de estilo. Devuelve el índice pulsado.
fn rejilla_estilos(ui: &mut Ui, l: &AjustesLocales, columnas: usize, max: usize) -> Option<usize> {
    let mut pulsado = None;
    let ancho = ui.available_width() - 40.0;
    let hueco = 10.0;
    let w = (ancho - hueco * (columnas as f32 - 1.0)) / columnas as f32;
    let h = (w * 0.75).min(120.0);
    let n = ESTILOS.len().min(max);
    for fila in 0..n.div_ceil(columnas) {
        let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + hueco), Sense::hover());
        for col in 0..columnas {
            let i = fila * columnas + col;
            if i >= n {
                break;
            }
            let (nombre, fondo, burbuja) = ESTILOS[i];
            let rect = Rect::from_min_size(pos2(f.left() + 20.0 + col as f32 * (w + hueco), f.top()), vec2(w, h));
            let sel = l.estilo_chat == i && l.color_burbuja.is_none() && l.color_fondo.is_none();
            if tarjeta_estilo(ui, rect, ("aj2-estilo", i), fondo, burbuja, sel, nombre).clicked() {
                pulsado = Some(i);
            }
        }
    }
    pulsado
}

fn elegir_estilo(l: &mut AjustesLocales, i: usize) {
    l.estilo_chat = i;
    l.color_burbuja = None;
    l.color_fondo = None;
}

fn pant_estilo_chat(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    let cab = cabecera_atras(app, ui, ctx, Pantalla::ChatsEstilo);
    if boton_icono(ui, pos2(cab.right() - 32.0, cab.center().y), 18.0, "aj2-restablecer-estilo", |p, c, col| ic_restablecer(p, c, 22.0, col))
        .on_hover_text("Restablecer estilo")
        .clicked()
    {
        elegir_estilo(l, 0);
        l.dibujos = true;
    }
    desplazable(ui, Pantalla::ChatsEstilo, |ui| {
        // "Estilos" + "Ver todos".
        let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        ui.painter().text(pos2(f.left() + 30.0, f.top() + 18.0), Align2::LEFT_CENTER, "Estilos", fuente(16.0), TEXTO());
        pintar_linea(ui, pos2(f.left() + 30.0, f.top() + 32.0), "El color del chat y el fondo cambiarán.", fuente(13.5), GRIS(), f.width() - 30.0 - 132.0);
        let b = Rect::from_min_size(pos2(f.right() - 30.0 - 92.0, f.top() + 12.0), vec2(92.0, 32.0));
        if pildora(ui, b, "aj2-ver-todos", FONDO(), "Ver todos", negrita(13.5), VERDE(), Some(super::BORDE())).clicked() {
            ir(app, ctx, Pantalla::ChatsEstilos);
        }
        if let Some(i) = rejilla_estilos(ui, l, 4, 8) {
            elegir_estilo(l, i);
        }
        separador(ui);
        fila_interruptor(ui, "Dibujos de WhatsApp", None, &mut l.dibujos, true);
        grupo(ui, "Personalizar", GRIS());
        let (fondo, burbuja, _) = colores_de(l);
        let r = fila_ajuste(ui, Izq::Nada, "Burbuja de chat", None, Derecha::Chevron, TEXTO());
        ui.painter().circle_filled(pos2(r.rect.right() - 64.0, r.rect.center().y), 11.0, burbuja);
        if r.clicked() {
            ir(app, ctx, Pantalla::ChatsBurbuja);
        }
        let r = fila_ajuste(ui, Izq::Nada, "Fondo", None, Derecha::Chevron, TEXTO());
        let mini = Rect::from_center_size(pos2(r.rect.right() - 66.0, r.rect.center().y), vec2(30.0, 30.0));
        ui.painter().rect_filled(mini, 6.0, fondo);
        ui.painter().rect_stroke(mini, 6.0, Stroke::new(1.0, super::BORDE()), egui::StrokeKind::Inside);
        if r.clicked() {
            ir(app, ctx, Pantalla::ChatsFondo);
        }
    });
}

fn pant_estilos(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    cabecera_atras(app, ui, ctx, Pantalla::ChatsEstilos);
    desplazable(ui, Pantalla::ChatsEstilos, |ui| {
        if let Some(i) = rejilla_estilos(ui, l, 2, usize::MAX) {
            elegir_estilo(l, i);
        }
    });
}

fn pant_burbuja(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    let cab = cabecera_atras(app, ui, ctx, Pantalla::ChatsBurbuja);
    if boton_icono(ui, pos2(cab.right() - 32.0, cab.center().y), 18.0, "aj2-restablecer-burbuja", |p, c, col| ic_restablecer(p, c, 22.0, col))
        .on_hover_text("Restablecer color del chat")
        .clicked()
    {
        l.color_burbuja = None;
    }
    let (_, actual, _) = colores_de(l);
    desplazable(ui, Pantalla::ChatsBurbuja, |ui| {
        ui.add_space(8.0);
        let columnas = 4;
        let ancho = ui.available_width() - 40.0;
        let paso = ancho / columnas as f32;
        for fila in 0..ESTILOS.len().div_ceil(columnas) {
            let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), paso.min(90.0)), Sense::hover());
            for col in 0..columnas {
                let i = fila * columnas + col;
                let Some((nombre, _, color)) = ESTILOS.get(i) else { break };
                let c = pos2(f.left() + 20.0 + paso * (col as f32 + 0.5), f.center().y);
                let radio = (paso * 0.32).min(28.0);
                let r = ui
                    .interact(Rect::from_center_size(c, Vec2::splat(radio * 2.0)), ui.id().with(("aj2-burbuja", i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(*nombre);
                let p = ui.painter();
                p.circle_filled(c, radio, *color);
                if r.hovered() {
                    p.circle_stroke(c, radio + 3.0, Stroke::new(1.5, GRIS()));
                }
                if *color == actual {
                    iconos::check(p, c, radio, TEXTO());
                }
                if r.clicked() {
                    l.color_burbuja = Some(i);
                }
            }
        }
    });
}

fn pant_fondo(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    let cab = cabecera_atras(app, ui, ctx, Pantalla::ChatsFondo);
    if boton_icono(ui, pos2(cab.right() - 32.0, cab.center().y), 18.0, "aj2-restablecer-fondo", |p, c, col| ic_restablecer(p, c, 22.0, col))
        .on_hover_text("Restablecer fondo")
        .clicked()
    {
        l.color_fondo = None;
    }
    let (actual, _, _) = colores_de(l);
    desplazable(ui, Pantalla::ChatsFondo, |ui| {
        fila_ajuste(ui, Izq::Icono(iconos::lapiz), "Color sólido", None, Derecha::Nada, TEXTO());
        let columnas = 2;
        let hueco = 10.0;
        let w = (ui.available_width() - 40.0 - hueco) / columnas as f32;
        let h = (w * 0.7).min(140.0);
        for fila in 0..ESTILOS.len().div_ceil(columnas) {
            let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + hueco), Sense::hover());
            for col in 0..columnas {
                let i = fila * columnas + col;
                let Some((nombre, color, _)) = ESTILOS.get(i) else { break };
                let rect = Rect::from_min_size(pos2(f.left() + 20.0 + col as f32 * (w + hueco), f.top()), vec2(w, h));
                let r = ui
                    .interact(rect, ui.id().with(("aj2-fondo", i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(*nombre);
                let p = ui.painter();
                p.rect_filled(rect, 10.0, *color);
                p.rect_stroke(rect, 10.0, Stroke::new(1.0, super::BORDE()), egui::StrokeKind::Inside);
                if *color == actual {
                    p.rect_stroke(rect, 10.0, Stroke::new(2.0, VERDE()), egui::StrokeKind::Inside);
                    let c = pos2(rect.right() - 14.0, rect.top() + 14.0);
                    p.circle_filled(c, 9.0, VERDE());
                    iconos::check(p, c, 14.0, FONDO());
                } else if r.hovered() {
                    p.rect_stroke(rect, 10.0, Stroke::new(1.5, GRIS()), egui::StrokeKind::Inside);
                }
                if r.clicked() {
                    l.color_fondo = Some(i);
                }
            }
        }
    });
}

fn pant_calidad(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales, subida: bool) {
    let p = if subida { Pantalla::ChatsSubida } else { Pantalla::ChatsDescarga };
    cabecera_atras(app, ui, ctx, p);
    desplazable(ui, p, |ui| {
        let (sub_std, sub_hd) = if subida {
            (
                "Los archivos multimedia estándar ocupan menos espacio de almacenamiento y se envían más rápido.",
                "El envío de los archivos multimedia HD es más lento, pero los archivos pueden ser 6 veces más grandes.",
            )
        } else {
            ("Puedes elegir qué fotos descargar en calidad HD.", "Las fotos se descargarán automáticamente en calidad HD.")
        };
        let valor = if subida { &mut l.subida_hd } else { &mut l.descarga_hd };
        if fila_radio(ui, "Calidad estándar", Some(sub_std), !*valor) {
            *valor = false;
        }
        if fila_radio(ui, "Calidad HD", Some(sub_hd), *valor) {
            *valor = true;
        }
    });
}

fn pant_descarga_auto(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    cabecera_atras(app, ui, ctx, Pantalla::ChatsDescargaAuto);
    desplazable(ui, Pantalla::ChatsDescargaAuto, |ui| {
        fila_interruptor(ui, "Fotos", None, &mut l.descarga_fotos, true);
        fila_interruptor(ui, "Audio", None, &mut l.descarga_audio, true);
        fila_interruptor(ui, "Videos", None, &mut l.descarga_videos, true);
        fila_interruptor(ui, "Documentos", None, &mut l.descarga_documentos, true);
        nota(app, ui, "Para lograr una mejor experiencia de comunicación, los mensajes de voz siempre se descargan automáticamente.", None);
        let d = AjustesLocales::default();
        let por_defecto = l.descarga_fotos == d.descarga_fotos
            && l.descarga_audio == d.descarga_audio
            && l.descarga_videos == d.descarga_videos
            && l.descarga_documentos == d.descarga_documentos;
        let color = if por_defecto { GRIS() } else { TEXTO() };
        let (ext, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), if por_defecto { Sense::hover() } else { Sense::click() });
        if !por_defecto && resp.hovered() {
            ui.painter().rect_filled(ext.shrink2(vec2(10.0, 0.0)), 10.0, HOVER());
        }
        ic_restablecer(ui.painter(), pos2(ext.left() + 40.0, ext.center().y), 20.0, color);
        ui.painter().text(pos2(ext.left() + 64.0, ext.center().y), Align2::LEFT_CENTER, "Restablecer ajustes de descarga", fuente(15.5), color);
        if !por_defecto && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            l.descarga_fotos = d.descarga_fotos;
            l.descarga_audio = d.descarga_audio;
            l.descarga_videos = d.descarga_videos;
            l.descarga_documentos = d.descarga_documentos;
        }
    });
}

// ---- 10.5 Notificaciones ----------------------------------------------------

fn pant_notificaciones(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    cabecera_atras(app, ui, ctx, Pantalla::Notificaciones);
    desplazable(ui, Pantalla::Notificaciones, |ui| {
        let estado = |on: bool| if on { "Activadas" } else { "Desactivadas" };
        let tipos: [(&str, Icono, Pantalla); 3] = [
            ("Mensajes", iconos::chats, Pantalla::NotifMensajes),
            ("Grupos", iconos::grupo, Pantalla::NotifGrupos),
            ("Estados", iconos::estados, Pantalla::NotifEstados),
        ];
        for (i, (t, ic, dest)) in tipos.iter().enumerate() {
            if fila_nav(ui, Some(*ic), t, Some(estado(l.notif_mostrar[i]))) {
                ir(app, ctx, *dest);
            }
        }
        if fila_nav(ui, Some(iconos::llamada), "Llamadas", Some(estado(llamadas_activadas(l)))) {
            ir(app, ctx, Pantalla::NotifLlamadas);
        }
        separador(ui);
        fila_interruptor(ui, "Mostrar vista previa", Some("Muestra una vista previa del texto en las notificaciones de mensajes."), &mut l.vista_previa, true);
        fila_interruptor(ui, "Reproduce un sonido cuando hay mensajes salientes", None, &mut l.sonido_salientes, true);
        fila_interruptor(
            ui,
            "Sincronización en segundo plano",
            Some("Sincroniza los mensajes en segundo plano para obtener un rendimiento más rápido."),
            &mut l.sincronizacion,
            true,
        );
        separador(ui);
        // "Enviar notificación de prueba" + botón "Enviar".
        let (ext, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
        ui.painter().text(pos2(ext.left() + 30.0, ext.center().y), Align2::LEFT_CENTER, "Enviar notificación de prueba", fuente(16.0), TEXTO());
        let b = Rect::from_min_size(pos2(ext.right() - 30.0 - 84.0, ext.center().y - 18.0), vec2(84.0, 36.0));
        if pildora(ui, b, "aj2-notif-prueba", FONDO(), "Enviar", negrita(14.0), VERDE(), Some(super::BORDE())).clicked() {
            crate::notificaciones::prueba();
        }
        nota(
            app,
            ui,
            "Para recibir notificaciones, asegúrate de que estén permitidas en tu navegador y en los ajustes de tu dispositivo.",
            None,
        );
    });
}

fn pant_notif_tipo(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales, i: usize) {
    let p = match i {
        0 => Pantalla::NotifMensajes,
        1 => Pantalla::NotifGrupos,
        _ => Pantalla::NotifEstados,
    };
    cabecera_atras(app, ui, ctx, p);
    desplazable(ui, p, |ui| {
        fila_interruptor(ui, "Mostrar notificaciones", None, &mut l.notif_mostrar[i], true);
        let hab = l.notif_mostrar[i];
        fila_interruptor(ui, "Mostrar notificaciones de reacciones", None, &mut l.notif_reacciones[i], hab);
        separador(ui);
        fila_interruptor(ui, "Reproducir sonido", None, &mut l.notif_sonido[i], true);
    });
}

/// Botón desplegable verde ("Activadas ▾").
fn boton_desplegable(ui: &mut Ui, x: f32, y: f32, id: &str, texto: &str) -> Response {
    let w = ancho_texto(ui.painter(), texto, negrita(14.0)) + 48.0;
    let rect = Rect::from_min_size(pos2(x, y), vec2(w, 36.0));
    let r = ui.interact(rect, ui.id().with(("aj2-desp", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    p.rect_filled(rect, 18.0, if r.hovered() { aclarar(CHIP_SEL()) } else { CHIP_SEL() });
    p.text(pos2(rect.left() + 16.0, rect.center().y), Align2::LEFT_CENTER, texto, negrita(14.0), CHIP_SEL_TEXTO());
    iconos::chevron_abajo(p, pos2(rect.right() - 18.0, rect.center().y), 18.0, CHIP_SEL_TEXTO());
    r
}

fn pant_notif_llamadas(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    cabecera_atras(app, ui, ctx, Pantalla::NotifLlamadas);
    desplazable(ui, Pantalla::NotifLlamadas, |ui| {
        let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let g = super::una_linea(ui, "Muestra notificaciones para las llamadas entrantes", fuente(15.0), TEXTO(), f.width() - 60.0);
        ui.painter().galley(pos2(f.left() + 30.0, f.center().y - g.size().y / 2.0), g, TEXTO());
        let texto = if llamadas_activadas(l) {
            "Activadas".to_string()
        } else if l.llamadas_silencio_hasta == i64::MAX {
            "Desactivadas".to_string()
        } else {
            format!("Desactivadas hasta las {}", hora_corta(l.llamadas_silencio_hasta))
        };
        let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
        let r = boton_desplegable(ui, f.left() + 30.0, f.top() + 6.0, "llamadas", &texto);
        let mut elegido: Option<i64> = None;
        let _ = egui::Popup::menu(&r).show(|ui| {
            ui.set_min_width(190.0);
            ui.label(egui::RichText::new("Desactivar por").color(GRIS()).font(fuente(13.5)));
            let opciones: [(&str, i64); 6] = [
                ("30 minutos", 1800),
                ("1 hora", 3600),
                ("8 horas", 8 * 3600),
                ("24 horas", 24 * 3600),
                ("7 días", 7 * 24 * 3600),
                ("Siempre", -1),
            ];
            for (t, s) in opciones {
                if ui.button(t).clicked() {
                    elegido = Some(if s < 0 { i64::MAX } else { chrono::Utc::now().timestamp() + s });
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Activar").clicked() {
                elegido = Some(0);
                ui.close();
            }
        });
        if let Some(v) = elegido {
            l.llamadas_silencio_hasta = v;
        }

        ui.add_space(10.0);
        let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        ui.painter().text(pos2(f.left() + 30.0, f.center().y), Align2::LEFT_CENTER, "Tono", fuente(15.0), TEXTO());
        let tono = TONOS.get(l.tono_llamadas).copied().unwrap_or(TONOS[0]);
        let (f, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
        let r = boton_desplegable(ui, f.left() + 30.0, f.top() + 6.0, "tono", &format!("♪ {tono}"));
        let mut tono_elegido = None;
        let _ = egui::Popup::menu(&r).show(|ui| {
            ui.set_min_width(190.0);
            for (i, t) in TONOS.iter().enumerate() {
                let marca = if i == l.tono_llamadas { format!("✓ {t}") } else { format!("    {t}") };
                if ui.button(marca).clicked() {
                    tono_elegido = Some(i);
                    ui.close();
                }
            }
        });
        if let Some(i) = tono_elegido {
            l.tono_llamadas = i;
        }
    });
}

// ---- 10.7 Ayuda y comentarios -----------------------------------------------

fn pant_ayuda(app: &mut App, ui: &mut Ui, ctx: &egui::Context, l: &mut AjustesLocales) {
    cabecera_atras(app, ui, ctx, Pantalla::Ayuda);
    desplazable(ui, Pantalla::Ayuda, |ui| {
        let filas: [(&str, Option<&str>, Icono, &str); 5] = [
            ("Centro de ayuda", Some("Preguntas frecuentes"), iconos::ayuda, "https://faq.whatsapp.com/"),
            ("Contáctanos", Some("Chatea con atención al cliente para obtener respuestas."), iconos::contacto, "https://www.whatsapp.com/contact/"),
            ("Enviar comentarios", Some("Problemas técnicos, sugerencias"), ic_bicho, "https://www.whatsapp.com/contact/"),
            ("Condiciones y Política de privacidad", None, iconos::documento, "https://www.whatsapp.com/legal/"),
            ("Reportes de canales", None, ic_bandera, "https://www.whatsapp.com/legal/channels-guidelines"),
        ];
        for (t, s, ic, url) in filas {
            if fila_ajuste(ui, Izq::Icono(ic), t, s, Derecha::Nada, TEXTO()).clicked() {
                abrir_url(app, url);
            }
        }
        separador(ui);
        fila_interruptor(
            ui,
            "Unirse a la versión beta",
            Some("Accede a nuevas funciones antes de su lanzamiento. Utiliza el formulario Contáctanos que se encuentra más arriba para reportar errores."),
            &mut l.beta,
            true,
        );
        ui.add_space(20.0);
        parrafo_centrado(ui, VERSION, fuente(13.5), GRIS());
    });
}

// ---------------------------------------------------------------------------
// Diálogos modales (10.4 Estilo, 10.6 Atajos, 10.8 Cerrar sesión, bloqueo, ver foto)
// ---------------------------------------------------------------------------

/// Velo oscuro + caja centrada. Devuelve (resultado del contenido, clic fuera o Escape).
fn caja_modal<R>(ctx: &egui::Context, id: &str, ancho: f32, contenido: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let pantalla = ctx.content_rect();
    let mut fuera = capas::esc(ctx, capas::DIALOGO);
    egui::Area::new(Id::new((id, "velo"))).order(egui::Order::Foreground).fixed_pos(pantalla.min).show(ctx, |ui| {
        let (rect, resp) = ui.allocate_exact_size(pantalla.size(), Sense::click());
        ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(150));
        if resp.clicked() {
            fuera = true;
        }
    });
    let r = egui::Area::new(Id::new((id, "caja")))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .movable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(FONDO_RIEL())
                .corner_radius(16)
                .inner_margin(egui::Margin::same(24))
                .show(ui, |ui| {
                    ui.set_width(ancho);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    contenido(ui)
                })
                .inner
        });
    (r.inner, fuera)
}

/// Fila de dos botones a la derecha (secundario con texto verde, principal relleno).
fn botones_modal(ui: &mut Ui, id: &str, secundario: &str, principal: &str, color_principal: Color32) -> (bool, bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let wp = ancho_texto(ui.painter(), principal, negrita(14.5)) + 40.0;
    let ws = ancho_texto(ui.painter(), secundario, negrita(14.5)) + 36.0;
    let b_p = Rect::from_min_size(pos2(r.right() - wp, r.top()), vec2(wp, 40.0));
    let b_s = Rect::from_min_size(pos2(b_p.left() - 12.0 - ws, r.top()), vec2(ws, 40.0));
    let s = pildora(ui, b_s, (id, "sec"), FONDO_RIEL(), secundario, negrita(14.5), VERDE(), Some(super::BORDE())).clicked();
    let p = pildora(ui, b_p, (id, "pri"), color_principal, principal, negrita(14.5), FONDO(), None).clicked();
    (s, p)
}

fn titulo_modal(ui: &mut Ui, texto: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    ui.painter().text(pos2(r.left(), r.top() + 14.0), Align2::LEFT_CENTER, texto, fuente(20.0), TEXTO());
}

fn texto_modal(ui: &mut Ui, texto: &str) {
    let g = ui.painter().layout(texto.to_string(), fuente(14.5), GRIS(), ui.available_width());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 24.0), Sense::hover());
    ui.painter().galley(pos2(r.left(), r.top() + 6.0), g, GRIS());
}

fn modales(app: &mut App, ctx: &egui::Context, l: &mut AjustesLocales) {
    let Some(m) = modal_actual(ctx) else { return };
    match m {
        Modal::Tema(sel) => modal_tema(app, ctx, l, sel),
        Modal::Atajos => modal_atajos(ctx),
        Modal::Salir => modal_salir(app, ctx),
        Modal::Bloqueo { jid, nombre, bloquear } => modal_bloqueo(app, ctx, jid, nombre, bloquear),
        Modal::VerFoto => modal_ver_foto(app, ctx),
    }
}

fn modal_tema(_app: &App, ctx: &egui::Context, l: &mut AjustesLocales, sel: u8) {
    let mut sel = sel;
    let ((cancelar, ok), fuera) = caja_modal(ctx, "aj2-tema", 340.0, |ui| {
        titulo_modal(ui, "Estilo");
        ui.add_space(6.0);
        for (i, t) in ["Claro", "Oscuro", "Predeterminado del sistema"].iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
            dibujar_radio(ui.painter(), pos2(r.left() + 10.0, r.center().y), sel == i as u8);
            ui.painter().text(pos2(r.left() + 36.0, r.center().y), Align2::LEFT_CENTER, *t, fuente(15.5), TEXTO());
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                sel = i as u8;
            }
        }
        ui.add_space(18.0);
        botones_modal(ui, "aj2-tema-botones", "Cancelar", "OK", VERDE())
    });
    if ok {
        l.tema = sel;
        cerrar_modal(ctx);
        // Claro / Oscuro aplican el tema de WhatsApp (conservando tamaños y preferencias);
        // "Predeterminado del sistema" sigue el tema del escritorio si se conoce.
        let claro = match sel {
            0 => true,
            1 => false,
            _ => ctx.system_theme() == Some(egui::Theme::Light),
        };
        aplicar_preset(ctx, if claro { Tema::whatsapp_claro() } else { Tema::whatsapp_oscuro() });
    } else if cancelar || fuera {
        cerrar_modal(ctx);
    } else {
        guardar(ctx, CLAVE_MODAL, Some(Modal::Tema(sel)));
    }
}

/// Un atajo: qué hace y sus teclas a la derecha.
fn celda_atajo(p: &Painter, rect: Rect, accion: &str, teclas: &[String]) {
    let f = fuente(13.0);
    let mut x = rect.right();
    for t in teclas.iter().rev() {
        let w = ancho_texto(p, t, f.clone()) + 16.0;
        let chip = Rect::from_min_size(pos2(x - w, rect.center().y - 13.0), vec2(w, 26.0));
        p.rect_filled(chip, 6.0, CAMPO());
        p.text(chip.center(), Align2::CENTER_CENTER, t, f.clone(), TEXTO());
        x -= w + 6.0;
    }
    let ancho_txt = (x - rect.left() - 10.0).max(40.0);
    let g = p.layout(accion.to_string(), fuente(14.0), TEXTO(), ancho_txt);
    let h = g.size().y;
    p.galley(pos2(rect.left(), rect.center().y - h / 2.0), g, TEXTO());
}

fn rejilla_atajos(ui: &mut Ui, lista: &[(&str, Vec<String>)]) {
    let ancho = ui.available_width();
    let hueco = 32.0;
    let col_w = (ancho - hueco) / 2.0;
    for par in lista.chunks(2) {
        let (r, _) = ui.allocate_exact_size(vec2(ancho, 50.0), Sense::hover());
        let p = ui.painter();
        for (k, (accion, teclas)) in par.iter().enumerate() {
            let celda = Rect::from_min_size(pos2(r.left() + k as f32 * (col_w + hueco), r.top()), vec2(col_w, r.height()));
            celda_atajo(p, celda, accion, teclas);
        }
    }
}

fn modal_atajos(ctx: &egui::Context) {
    let pantalla = ctx.content_rect();
    let ancho = (pantalla.width() - 120.0).clamp(300.0, 860.0);
    let alto = (pantalla.height() - 220.0).max(160.0);
    let (ok, fuera) = caja_modal(ctx, "aj2-atajos", ancho, |ui| {
        titulo_modal(ui, "Atajos del teclado");
        ui.add_space(8.0);
        egui::ScrollArea::vertical().id_salt("aj2-atajos-scroll").max_height(alto).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            // Sitio para la barra de desplazamiento (si no, tapa las teclas de la derecha).
            ui.set_max_width(ui.available_width() - 14.0);
            rejilla_atajos(ui, &super::atajos::lista(false));
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
            ui.painter().text(pos2(r.left(), r.bottom() - 12.0), Align2::LEFT_BOTTOM, "Llamadas", negrita(15.5), TEXTO());
            rejilla_atajos(ui, &super::atajos::lista(true));
        });
        ui.add_space(18.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let b = Rect::from_min_size(pos2(r.right() - 80.0, r.top()), vec2(80.0, 40.0));
        pildora(ui, b, "aj2-atajos-ok", VERDE(), "OK", negrita(14.5), FONDO(), None).clicked()
    });
    if ok || fuera {
        cerrar_modal(ctx);
    }
}

fn modal_salir(app: &mut App, ctx: &egui::Context) {
    let ((cancelar, salir), fuera) = caja_modal(ctx, "aj2-salir", 420.0, |ui| {
        titulo_modal(ui, "¿Cerrar sesión?");
        texto_modal(ui, "Tendrás que volver a escanear el código QR para usar WhatsApp en este equipo. Los chats se borrarán de este equipo; en tu teléfono siguen igual.");
        botones_modal(ui, "aj2-salir-botones", "Cancelar", "Cerrar sesión", ROJO())
    });
    if salir {
        cerrar_modal(ctx);
        guardar(ctx, CLAVE_PANTALLA, Pantalla::Principal);
        app.enviar(Comando::CerrarSesion);
        app.seccion = Seccion::Chats;
    } else if cancelar || fuera {
        cerrar_modal(ctx);
    }
}

fn modal_bloqueo(app: &mut App, ctx: &egui::Context, jid: String, nombre: String, bloquear: bool) {
    let (titulo, texto, boton, color) = if bloquear {
        (format!("¿Bloquear a {nombre}?"), "Los contactos bloqueados ya no podrán llamarte ni enviarte mensajes.", "Bloquear", ROJO())
    } else {
        (format!("¿Desbloquear a {nombre}?"), "Podrá volver a llamarte y enviarte mensajes.", "Desbloquear", VERDE())
    };
    let ((cancelar, ok), fuera) = caja_modal(ctx, "aj2-bloqueo", 420.0, |ui| {
        titulo_modal(ui, &titulo);
        texto_modal(ui, texto);
        botones_modal(ui, "aj2-bloqueo-botones", "Cancelar", boton, color)
    });
    if ok {
        cerrar_modal(ctx);
        {
            let mut e = app.estado.lock().unwrap();
            if bloquear {
                if !e.bloqueados.contains(&jid) {
                    e.bloqueados.push(jid.clone());
                }
            } else {
                e.bloqueados.retain(|j| *j != jid);
            }
        }
        app.enviar(Comando::Bloquear { jid, bloquear });
        if bloquear {
            ir(app, ctx, Pantalla::PrivBloqueados);
        }
    } else if cancelar || fuera {
        cerrar_modal(ctx);
    }
}

fn modal_ver_foto(app: &mut App, ctx: &egui::Context) {
    let (_, yo, _) = datos_perfil(app);
    let (cerrar, fuera) = caja_modal(ctx, "aj2-ver-foto", 400.0, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "Foto del perfil", fuente(17.0), TEXTO());
        let x = boton_icono(ui, pos2(r.right() - 14.0, r.center().y), 15.0, "aj2-ver-foto-x", |p, c, col| iconos::cerrar(p, c, 18.0, col))
            .on_hover_text("Cerrar")
            .clicked();
        ui.add_space(12.0);
        let (zona, _) = ui.allocate_exact_size(vec2(ui.available_width(), 400.0), Sense::hover());
        if let Some(t) = app.tex_avatar(ui.ctx(), &yo) {
            egui::Image::new((t.id(), zona.size())).corner_radius(12).paint_at(ui, zona);
        } else {
            app.dibujar_avatar(ui, zona.center(), 150.0, &yo);
        }
        x
    });
    if cerrar || fuera {
        cerrar_modal(ctx);
    }
}

// ---------------------------------------------------------------------------
// Panel derecho
// ---------------------------------------------------------------------------

pub fn ajustes_derecha(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    match pantalla(&ctx) {
        Pantalla::Principal => tarjeta_por_defecto(app, ui),
        Pantalla::ChatsEstilo | Pantalla::ChatsEstilos | Pantalla::ChatsBurbuja | Pantalla::ChatsFondo => vista_previa_estilo(ui, &ctx),
        Pantalla::Personalizacion => vista_previa_tema(app, ui, &ctx),
        // Al abrir sub-ajustes el panel principal queda vacío en gris oscuro.
        _ => {
            ui.painter().rect_filled(ui.max_rect(), 0.0, FONDO_RIEL());
        }
    }
}

/// Portátil con ventana de llamada (copiada de secciones.rs).
fn ilustracion_portatil(p: &Painter, c: Pos2) {
    let st = Stroke::new(1.6, TRAZO);
    let caja = |min: Pos2, max: Pos2, fill: Color32, radio: f32| {
        let r = Rect::from_min_max(min, max);
        p.rect_filled(r, radio, fill);
        p.rect_stroke(r, radio, st, egui::StrokeKind::Middle);
    };
    caja(c + vec2(-54.0, -40.0), c + vec2(64.0, 30.0), VERDE_CLARO, 4.0);
    caja(c + vec2(-66.0, 30.0), c + vec2(66.0, 40.0), VERDE_CLARO, 3.0);
    p.line_segment([c + vec2(-14.0, 35.0), c + vec2(14.0, 35.0)], st);
    caja(c + vec2(-8.0, -40.0), c + vec2(64.0, 22.0), CREMA, 3.0);
    iconos::llamada(p, c + vec2(30.0, -10.0), 30.0, VERDE_OSCURO);
    caja(c + vec2(-42.0, -44.0), c + vec2(-8.0, 26.0), VERDE(), 3.0);
    for k in 0..3 {
        let y = c.y - 14.0 + k as f32 * 9.0;
        p.line_segment([pos2(c.x - 34.0, y), pos2(c.x - 16.0, y)], Stroke::new(1.4, TRAZO));
    }
    let x = c + vec2(-36.0, -38.0);
    p.line_segment([x + vec2(-2.5, -2.5), x + vec2(2.5, 2.5)], Stroke::new(1.2, TRAZO));
    p.line_segment([x + vec2(-2.5, 2.5), x + vec2(2.5, -2.5)], Stroke::new(1.2, TRAZO));
}

/// Texto multilínea centrado en `cx`. Devuelve la `y` final.
fn texto_centrado(p: &Painter, cx: f32, y: f32, texto: &str, f: FontId, color: Color32, ancho: f32) -> f32 {
    let mut job = LayoutJob::simple(texto.to_string(), f, color, ancho);
    job.halign = egui::Align::Center;
    let g = p.layout_job(job);
    let h = g.size().y;
    p.galley(pos2(cx, y), g, color);
    y + h
}

/// Tarjeta por defecto del panel derecho (como la de la sección Ajustes original).
fn tarjeta_por_defecto(app: &mut App, ui: &mut Ui) {
    let r = ui.max_rect();
    let p = ui.painter().clone();
    let cx = r.center().x;
    let tarjeta_h = 364.0;
    let top = (r.center().y - (tarjeta_h + 120.0) / 2.0).max(r.top() + 20.0);
    let tarjeta = Rect::from_min_size(pos2(cx - 176.0, top), vec2(352.0, tarjeta_h));
    p.rect_filled(tarjeta, 24.0, FONDO_RIEL());
    ilustracion_portatil(&p, pos2(cx, tarjeta.top() + 90.0));
    let y = texto_centrado(&p, cx, tarjeta.top() + 178.0, "WhatsApp Rust · By Cris", fuente(21.0), TEXTO(), 300.0);
    texto_centrado(
        &p,
        cx,
        y + 6.0,
        "Cliente nativo hecho con Rust y egui: sin navegador ni Electron. Tus chats se guardan en este equipo.",
        fuente(14.0),
        GRIS(),
        290.0,
    );
    let b = Rect::from_center_size(pos2(cx, tarjeta.bottom() - 40.0), vec2(118.0, 34.0));
    if pildora(ui, b, "aj2-ir-chats", CHIP_SEL(), "Ir a Chats", negrita(14.0), CHIP_SEL_TEXTO(), None).clicked() {
        app.seccion = Seccion::Chats;
    }

    let yb = tarjeta.bottom() + 64.0;
    let botones: [(&str, Icono); 4] = [
        ("Enviar documento", iconos::documento),
        ("Añadir contacto", iconos::agregar_contacto),
        ("Invitar a un amigo", iconos::correo),
        ("Nueva llamada", iconos::videollamada),
    ];
    // En ventanas angostas los botones se juntan para no salirse del panel.
    let paso = ((ui.clip_rect().width() - 16.0) / 4.0).min(122.0);
    let x0 = cx - paso * 1.5;
    for (i, (t, ic)) in botones.iter().enumerate() {
        let centro = pos2(x0 + i as f32 * paso, yb);
        let resp = ui
            .interact(Rect::from_center_size(centro, Vec2::splat(60.0)), ui.id().with(("aj2-acc", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let p = ui.painter();
        p.circle_filled(centro, 30.0, if resp.hovered() { aclarar(CAMPO()) } else { CAMPO() });
        ic(p, centro, 22.0, TEXTO());
        let g = super::una_linea(ui, t, fuente(12.5), TEXTO(), paso - 6.0);
        ui.painter().galley(centro + vec2(-g.size().x / 2.0, 48.0 - g.size().y / 2.0), g, TEXTO());
        if resp.clicked() {
            match i {
                0 => app.seccion = Seccion::Chats,
                3 => app.seccion = Seccion::Llamadas,
                _ => aviso(app, "Esta función no está disponible en este cliente"),
            }
        }
    }
}

/// Burbuja de ejemplo para la vista previa. Devuelve la `y` siguiente.
fn burbuja_demo(p: &Painter, zona: Rect, y: f32, texto: &str, hora: &str, mia: bool, color: Color32, vistos: u8) -> f32 {
    let maxw = (zona.width() * 0.62).min(440.0);
    let g = p.layout(texto.to_string(), fuente(14.5), TEXTO(), maxw - 20.0);
    let ancho_hora = ancho_texto(p, hora, fuente(11.0)) + if mia { 20.0 } else { 0.0 };
    let (w, h) = if g.rows.len() == 1 && g.size().x + ancho_hora + 30.0 <= maxw {
        (g.size().x + ancho_hora + 30.0, g.size().y + 14.0)
    } else {
        ((g.size().x + 18.0).max(ancho_hora + 18.0), g.size().y + 30.0)
    };
    let x = if mia { zona.right() - 60.0 - w } else { zona.left() + 60.0 };
    let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
    p.rect_filled(r, tema::con(|t| t.radio_burbuja), color);
    p.galley(pos2(r.left() + 9.0, r.top() + 6.0), g, TEXTO());
    let x_hora = r.right() - 9.0 - if mia { 20.0 } else { 0.0 };
    p.text(pos2(x_hora, r.bottom() - 5.0), Align2::RIGHT_BOTTOM, hora, fuente(11.0), HORA_BURBUJA());
    match vistos {
        1 => iconos::check(p, pos2(r.right() - 17.0, r.bottom() - 11.0), 15.0, HORA_BURBUJA()),
        2 => iconos::doble_check(p, pos2(r.right() - 17.0, r.bottom() - 11.0), 16.0, AZUL_VISTO()),
        _ => {}
    }
    y + h + 8.0
}

/// "Vista previa del estilo" con un chat de ejemplo.
fn vista_previa_estilo(ui: &mut Ui, ctx: &egui::Context) {
    let l = ajustes_locales(ctx);
    let (fondo, burbuja, dibujos) = colores_de(&l);
    let r = ui.max_rect();
    let p = ui.painter().clone();
    let cab = Rect::from_min_size(r.min, vec2(r.width(), 60.0));
    p.rect_filled(cab, 0.0, FONDO_RIEL());
    p.text(pos2(cab.left() + 24.0, cab.center().y), Align2::LEFT_CENTER, "Vista previa del estilo", negrita(17.0), TEXTO());
    let zona = Rect::from_min_max(pos2(r.left(), cab.bottom()), r.max);
    p.rect_filled(zona, 0.0, fondo);
    if dibujos {
        // Trazos suaves en lugar de los dibujos de WhatsApp.
        let tenue = Color32::from_rgba_unmultiplied(255, 255, 255, 6);
        let mut y = zona.top() + 20.0;
        let mut fila = 0;
        while y < zona.bottom() {
            let mut x = zona.left() + if fila % 2 == 0 { 20.0 } else { 50.0 };
            while x < zona.right() {
                p.circle_stroke(pos2(x, y), 6.0, Stroke::new(1.2, tenue));
                x += 60.0;
            }
            y += 40.0;
            fila += 1;
        }
    }
    let mut y = zona.top() + 30.0;
    y = burbuja_demo(&p, zona, y, "Prueba los estilos. Selecciona uno para obtener una vista previa y aplicarlo. 🎨✨", "11:30 a.m.", false, BURBUJA_OTRO(), 0);
    y = burbuja_demo(&p, zona, y, "Así se verán tus chats con este estilo", "11:31 a.m.", true, burbuja, 1);
    y = burbuja_demo(&p, zona, y, "Si seleccionas un estilo, se reemplazará el estilo predeterminado de los chats.", "11:32 a.m.", false, BURBUJA_OTRO(), 0);
    burbuja_demo(&p, zona, y, "Solo tú verás los estilos de los chats.", "11:33 a.m.", true, burbuja, 2);
}
