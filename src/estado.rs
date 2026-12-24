//! Estado compartido entre la interfaz y la conexión con WhatsApp.
//! Los chats se guardan en disco (ver `almacen.rs`) para tenerlos al volver a abrir la app.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::almacen::{self, Almacen};
pub use crate::compartido::{Candado, Guarda, Mensajes};

/// Mensajes que se guardan por chat (memoria y disco acotados). Pedir mensajes anteriores amplía el
/// límite de ese chat (`Chat::limite`).
const MAX_MENSAJES: usize = 1000;
/// Tope absoluto al ir pidiendo mensajes anteriores.
const TOPE_MENSAJES: usize = 20_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Fase {
    Conectando,
    Qr(String),
    Conectado,
    Desconectado(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TipoMedia {
    Imagen,
    Sticker,
    Audio,
    NotaVoz,
    Video,
    Documento,
}

/// Lo necesario para descargar y descifrar un archivo del CDN de WhatsApp.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Media {
    pub tipo: TipoMedia,
    pub direct_path: String,
    /// Claves en hexadecimal.
    pub media_key: String,
    pub file_enc_sha256: String,
    pub file_sha256: String,
    pub file_length: u64,
    #[serde(default)]
    pub mimetype: String,
    #[serde(default)]
    pub ancho: u32,
    #[serde(default)]
    pub alto: u32,
    #[serde(default)]
    pub segundos: u32,
    #[serde(default)]
    pub nombre: String,
    /// Hay miniatura guardada en caché (`miniaturas/<id>.jpg`).
    #[serde(default)]
    pub miniatura: bool,
    /// Sticker animado (WebP con varios cuadros).
    #[serde(default)]
    pub animado: bool,
    /// Sticker con sonido: el audio que lo acompaña.
    #[serde(default)]
    pub sonido: Option<Box<Media>>,
    /// Miniatura grande de un enlace (se descifra con las claves "Link Thumbnail").
    #[serde(default)]
    pub miniatura_enlace: bool,
    /// Forma de onda de una nota de voz (64 valores de 0 a 100).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ondas: Vec<u8>,
    /// Ya no se puede descargar (el servidor lo borró y el teléfono no pudo reponerlo): no se
    /// vuelve a intentar solo.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_disponible: bool,
}

impl Media {
    /// Un archivo de ese tipo sin ningún dato todavía.
    pub fn vacia(tipo: TipoMedia) -> Self {
        Media {
            tipo,
            direct_path: String::new(),
            media_key: String::new(),
            file_enc_sha256: String::new(),
            file_sha256: String::new(),
            file_length: 0,
            mimetype: String::new(),
            ancho: 0,
            alto: 0,
            segundos: 0,
            nombre: String::new(),
            miniatura: false,
            animado: false,
            sonido: None,
            miniatura_enlace: false,
            ondas: Vec::new(),
            no_disponible: false,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Mensaje {
    pub id: String,
    pub de_mi: bool,
    /// Nombre de quien lo envía (solo en grupos).
    pub autor: String,
    /// jid del autor (para colorear su nombre en grupos).
    #[serde(default)]
    pub autor_jid: String,
    /// Texto o pie de foto. Vacío si es solo media.
    pub texto: String,
    pub ts: i64,
    #[serde(default)]
    pub fallido: bool,
    #[serde(default)]
    pub media: Option<Media>,
    /// Estado de envío de mis mensajes: 0 pendiente, 1 enviado, 2 entregado, 3 leído.
    #[serde(default)]
    pub envio: u8,
    /// Mensaje al que responde.
    #[serde(default)]
    pub cita: Option<Cita>,
    /// Reacciones: (emoji, jid de quien reaccionó; "" = yo).
    #[serde(default)]
    pub reacciones: Vec<(String, String)>,
    #[serde(default)]
    pub destacado: bool,
    #[serde(default)]
    pub editado: bool,
    /// "Se eliminó este mensaje".
    #[serde(default)]
    pub eliminado: bool,
    /// 0 = normal, 1 = "Reenviado", 2 = "Reenviado muchas veces".
    #[serde(default)]
    pub reenviado: u8,
    /// Vista previa del enlace (título, descripción, miniatura).
    #[serde(default)]
    pub enlace: Option<Enlace>,
    /// Encuesta (pregunta, opciones, votos y resultados).
    #[serde(default)]
    pub encuesta: Option<crate::encuestas::Encuesta>,
    /// Evento (nombre, fecha, lugar y quién asiste).
    #[serde(default)]
    pub evento: Option<crate::eventos::Evento>,
    /// Mensaje temporal: cuándo desaparece (segundos Unix; 0 = nunca).
    #[serde(default, skip_serializing_if = "es_cero")]
    pub expira: i64,
    /// Llegó pero todavía no se pudo descifrar ("Esperando el mensaje…").
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub esperando: bool,
}

fn es_cero(n: &i64) -> bool {
    *n == 0
}

/// Vista previa de un enlace dentro de un mensaje.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Enlace {
    pub url: String,
    pub titulo: String,
    pub descripcion: String,
    /// El enlace es un video (TikTok, YouTube…): se pinta el botón ▶ sobre la imagen.
    pub video: bool,
    /// Hay miniatura guardada en `miniaturas/<id>.jpg`.
    pub miniatura: bool,
    pub ancho: u32,
    pub alto: u32,
    /// Miniatura grande cifrada en el CDN (la de `miniatura` es pequeñita).
    #[serde(default)]
    pub hq: Option<Media>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cita {
    pub id: String,
    pub autor_jid: String,
    pub de_mi: bool,
    pub texto: String,
    #[serde(default)]
    pub media: Option<TipoMedia>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Llamada {
    pub jid: String,
    pub ts: i64,
    pub entrante: bool,
    pub video: bool,
    pub perdida: bool,
    #[serde(default)]
    pub duracion: i64,
}

impl Mensaje {
    /// Texto corto para la lista de chats.
    pub fn resumen(&self) -> String {
        let etiqueta = match self.media.as_ref().map(|m| m.tipo) {
            Some(TipoMedia::Imagen) => "📷 Foto",
            Some(TipoMedia::Sticker) => "Sticker",
            Some(TipoMedia::NotaVoz) => "🎤 Nota de voz",
            Some(TipoMedia::Audio) => "🎵 Audio",
            Some(TipoMedia::Video) => "🎥 Video",
            Some(TipoMedia::Documento) => "📄 Documento",
            None => return self.texto.clone(),
        };
        if self.texto.is_empty() {
            etiqueta.to_string()
        } else {
            format!("{etiqueta}: {}", self.texto)
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    pub nombre: Option<String>,
    pub mensajes: Mensajes,
    pub ultimo_ts: i64,
    pub no_leidos: u32,
    #[serde(default)]
    pub archivado: bool,
    #[serde(default)]
    pub fijado: bool,
    #[serde(default)]
    pub silenciado: bool,
    /// Hasta cuándo está silenciado, en segundos (0 = siempre). Ver [`Chat::silenciar`].
    #[serde(default)]
    pub silencio_hasta: i64,
    /// Las llamadas de este chat no suenan ni avisan (solo en este equipo).
    #[serde(default)]
    pub sin_llamadas: bool,
    /// Chat restringido (bloqueado con código secreto).
    #[serde(default)]
    pub bloqueado: bool,
    /// Canales: verificado, seguidores, descripción y ruta de la foto.
    #[serde(default)]
    pub verificado: bool,
    #[serde(default)]
    pub seguidores: u64,
    #[serde(default)]
    pub descripcion: String,
    #[serde(default)]
    pub foto: String,
    /// Canales: enlace para compartirlo.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub enlace: String,
    /// Texto sin enviar ("Borrador: …" en la lista de chats).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub borrador: String,
    /// Límite propio de mensajes guardados (0 = el normal). Crece al pedir mensajes anteriores.
    #[serde(default)]
    pub limite: usize,
    /// Está en la lista de Favoritos.
    #[serde(default)]
    pub favorito: bool,
    /// Mensajes temporales: duración en segundos (0 = desactivados).
    #[serde(default)]
    pub temporal: u32,
    /// Estilo propio de este chat (fondo y color de burbuja).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estilo: Option<EstiloGuardado>,
    /// Mensajes fijados arriba del chat (el más nuevo al final).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mensajes_fijados: Vec<Fijado>,
}

/// Una comunidad y sus grupos.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Comunidad {
    pub jid: String,
    pub nombre: String,
    pub grupos: Vec<GrupoComunidad>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GrupoComunidad {
    pub jid: String,
    pub nombre: String,
    pub miembros: u32,
    /// El grupo de "Avisos" (solo escriben los administradores).
    pub avisos: bool,
}

/// Un mensaje fijado y hasta cuándo (segundos Unix).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Fijado {
    pub id: String,
    pub hasta: i64,
}

/// "Estilo del chat" elegido por el usuario (colores RGBA).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EstiloGuardado {
    pub fondo: [u8; 4],
    pub burbuja: [u8; 4],
    pub dibujos: bool,
    pub indice: Option<usize>,
}

/// Info. de un contacto (panel "Info. del contacto").
#[derive(Clone, Debug, Default)]
pub struct InfoContacto {
    /// Frase de "Info." (about).
    pub info: String,
    pub bloqueado: bool,
    pub empresa: bool,
}

/// Info. de un grupo (panel "Info. del grupo").
#[derive(Clone, Debug, Default)]
pub struct InfoGrupo {
    pub asunto: String,
    pub descripcion: String,
    /// (jid, es_admin)
    pub participantes: Vec<(String, bool)>,
    pub creado: i64,
    pub creador: String,
    /// Solo admins pueden enviar / editar info.
    pub solo_admins_envian: bool,
    pub solo_admins_editan: bool,
    /// Los miembros (y no solo los admins) pueden añadir a otros, ver el enlace de invitación y mandar el
    /// historial a quien entra.
    pub miembros_anaden: bool,
    pub miembros_enlace: bool,
    pub miembros_historial: bool,
    /// Un admin tiene que aprobar a quien quiera entrar.
    pub aprobar: bool,
}

/// Canal del directorio ("Busca canales para seguir").
#[derive(Clone, Debug)]
pub struct CanalDirectorio {
    pub jid: String,
    pub nombre: String,
    pub seguidores: u64,
    pub verificado: bool,
    pub foto: String,
}

/// Sticker marcado como favorito (sincronizado con el teléfono).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StickerFav {
    /// filehash de WhatsApp (SHA-256 en base64 del archivo).
    pub hash: String,
    pub media: Media,
    pub ts: i64,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Datos {
    /// Versión de los datos guardados (0 = antes de que existiera la cola de envíos).
    #[serde(default)]
    pub version: u32,
    /// Stickers favoritos (más recientes primero).
    #[serde(default)]
    pub stickers_favoritos: Vec<StickerFav>,
    #[serde(default)]
    pub chats: HashMap<String, Chat>,
    /// jid -> nombre (agenda, push names).
    #[serde(default)]
    pub nombres: HashMap<String, String>,
    /// Contactos guardados en la agenda del teléfono (jid @s.whatsapp.net).
    #[serde(default)]
    pub contactos: std::collections::HashSet<String>,
    /// jid@lid -> jid@s.whatsapp.net
    #[serde(default)]
    pub lid_a_pn: HashMap<String, String>,
    /// LID que el servidor no supo resolver -> cuándo se preguntó (no se insiste en cada conexión).
    #[serde(default)]
    pub lid_sin_resolver: HashMap<String, i64>,
    #[serde(default)]
    pub llamadas: Vec<Llamada>,
    /// Mi número (jid) y mi nombre.
    #[serde(default)]
    pub yo: String,
    #[serde(default)]
    pub mi_nombre: String,
    /// Código secreto local para ver los chats restringidos (vacío = sin configurar).
    #[serde(default)]
    pub codigo_restringidos: String,
    /// Código secreto del TELÉFONO (llega por app state, ya transformado con PBKDF2). Si está, manda
    /// sobre el local: el usuario escribe el mismo código que en su teléfono.
    #[serde(default)]
    pub codigo_telefono: Option<CodigoTelefono>,
    /// Comunidades de las que formo parte.
    #[serde(default)]
    pub comunidades: Vec<Comunidad>,
    /// Último estado visto de cada contacto (jid → id): los demás salen como "Reciente".
    #[serde(default)]
    pub estados_vistos: HashMap<String, String>,
    /// Listas de chats hechas por el usuario (ver `listas.rs`).
    #[serde(default)]
    pub listas: Vec<crate::listas::Lista>,
    /// El número de lista más alto que se ha visto (también de las borradas y las del sistema).
    #[serde(default)]
    pub ultima_lista: i64,
    /// Contactos cuyos estados están silenciados.
    #[serde(default)]
    pub estados_silenciados: HashSet<String>,
    /// Contraseña del "Bloqueo de aplicación" (solo su hash). La app arranca bloqueada si existe.
    #[serde(default)]
    pub bloqueo_app: Option<ClaveApp>,
    /// Bloquear sola tras estos minutos sin usarla (0 = nunca).
    #[serde(default)]
    pub bloqueo_minutos: u32,
    /// Última vez que se pidió al servidor la copia completa de archivados, fijados, etc.
    #[serde(default)]
    pub ultima_sincronizacion: i64,
}

/// Contraseña del bloqueo de la app: PBKDF2-HMAC-SHA512 con sal propia (nunca se guarda en claro).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ClaveApp {
    sal: Vec<u8>,
    iteraciones: u32,
    hash: Vec<u8>,
}

impl ClaveApp {
    pub fn nueva(clave: &str) -> Result<Self, String> {
        let mut sal = vec![0u8; 16];
        getrandom::fill(&mut sal).map_err(|e| format!("no se pudo proteger la contraseña: {e}"))?;
        let iteraciones = 210_000;
        let hash = Self::derivar(clave, &sal, iteraciones);
        Ok(ClaveApp { sal, iteraciones, hash })
    }

    fn derivar(clave: &str, sal: &[u8], iteraciones: u32) -> Vec<u8> {
        let mut h = vec![0u8; 64];
        pbkdf2::pbkdf2_hmac::<sha2::Sha512>(clave.as_bytes(), sal, iteraciones, &mut h);
        h
    }

    pub fn coincide(&self, clave: &str) -> bool {
        let h = Self::derivar(clave, &self.sal, self.iteraciones);
        // Comparación en tiempo constante.
        h.len() == self.hash.len() && h.iter().zip(&self.hash).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0
    }
}

/// Código secreto de chats restringidos del teléfono: PBKDF2(código, sal, iteraciones) = `datos`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct CodigoTelefono {
    /// 1 = PBKDF2-HMAC-SHA512, 2 = PBKDF2-HMAC-SHA384.
    pub transformador: i32,
    pub sal: Vec<u8>,
    pub iteraciones: u32,
    pub datos: Vec<u8>,
}

impl CodigoTelefono {
    /// Lee el ajuste de la librería (parche) si llegó.
    pub fn desde_libreria() -> Option<Self> {
        use whatsapp_rust::waproto::whatsapp::user_password::transformer_arg::value::Value;
        let ajustes = whatsapp_rust::CHAT_LOCK_SETTINGS.lock().ok()?.clone()?;
        let up = ajustes.secret_code.as_option()?;
        let transformador = up.transformer.map(|t| t as i32).unwrap_or(0);
        let datos = up.transformed_data.clone()?;
        let mut sal = Vec::new();
        let mut iteraciones = 0;
        let mut claves = Vec::new();
        for arg in &up.transformer_arg {
            let clave = arg.key.clone().unwrap_or_default();
            match arg.value.as_option().and_then(|v| v.value.as_ref()) {
                Some(Value::AsBlob(b)) => {
                    claves.push(format!("{clave}=blob[{}]", b.len()));
                    if clave.to_lowercase().contains("salt") || sal.is_empty() {
                        sal = b.clone();
                    }
                }
                Some(Value::AsUnsignedInteger(n)) => {
                    claves.push(format!("{clave}={n}"));
                    iteraciones = *n;
                }
                _ => claves.push(format!("{clave}=?")),
            }
        }
        log::info!(
            "código de chats restringidos del teléfono: transformador={transformador} codificación={:?} args=[{}] datos={} bytes",
            up.encoding,
            claves.join(", "),
            datos.len()
        );
        (transformador != 0 && iteraciones > 0 && !sal.is_empty()).then_some(Self { transformador, sal, iteraciones, datos })
    }

    /// Como `desde_libreria`, pero solo la primera vez que llega cada ajuste (para no repetir el log).
    pub fn desde_libreria_si_cambio() -> Option<Self> {
        static VISTO: Mutex<Option<Vec<u8>>> = Mutex::new(None);
        let datos = whatsapp_rust::CHAT_LOCK_SETTINGS
            .lock()
            .ok()?
            .as_ref()?
            .secret_code
            .as_option()?
            .transformed_data
            .clone()?;
        let mut v = VISTO.lock().unwrap();
        if v.as_ref() == Some(&datos) {
            return None;
        }
        *v = Some(datos);
        drop(v);
        Self::desde_libreria()
    }

    /// ¿El código escrito coincide? (se guarda el último resultado: PBKDF2 es lento a propósito).
    pub fn coincide(&self, codigo: &str) -> bool {
        static CACHE: Mutex<Option<(String, Vec<u8>, bool)>> = Mutex::new(None);
        if codigo.is_empty() {
            return false;
        }
        if let Some((c, d, r)) = CACHE.lock().unwrap().as_ref() {
            if c == codigo && *d == self.datos {
                return *r;
            }
        }
        let mut salida = vec![0u8; self.datos.len()];
        match self.transformador {
            1 => pbkdf2::pbkdf2_hmac::<sha2::Sha512>(codigo.as_bytes(), &self.sal, self.iteraciones, &mut salida),
            2 => pbkdf2::pbkdf2_hmac::<sha2::Sha384>(codigo.as_bytes(), &self.sal, self.iteraciones, &mut salida),
            _ => return false,
        }
        let r = salida == self.datos;
        *CACHE.lock().unwrap() = Some((codigo.to_string(), self.datos.clone(), r));
        r
    }
}

#[derive(Clone, Debug)]
pub enum Avatar {
    Pedido,
    Listo,
    Ninguno,
    Error(Instant),
}

/// Audio decodificado listo para reproducir.
pub struct AudioListo {
    pub id: String,
    pub muestras: Vec<f32>,
    pub canales: u16,
    pub frecuencia: u32,
}

/// Llamada en curso o sonando (para la ventana de llamada).
#[derive(Clone, Debug, Default)]
pub struct EstadoLlamada {
    pub jid: String,
    pub entrante: bool,
    pub video: bool,
    /// "Llamando…", "Sonando…", "Conectando…", "Llamada entrante" o "" (en curso).
    pub fase: String,
    /// Momento en que se conectó (para el cronómetro).
    pub inicio: Option<Instant>,
    pub silenciado: bool,
    /// Mi cámara está encendida (mando video).
    pub camara: bool,
    /// El otro está mandando video.
    pub video_remoto: bool,
    /// El otro pidió pasar a videollamada (esperando que yo encienda la cámara).
    pub peticion_video: bool,
    /// Estoy compartiendo mi pantalla (el video que mando es la pantalla).
    pub compartiendo: bool,
}

pub struct Estado {
    /// Llamada en curso (ventana de llamada).
    pub llamada: Option<EstadoLlamada>,
    /// Inicio de sesión con número: código de 8 letras para escribir en el teléfono
    /// (`Some("")` = pidiéndolo).
    pub codigo_vinculacion: Option<String>,
    pub fase: Fase,
    pub datos: Datos,
    pub abierto: Option<String>,
    pub sucio: bool,
    /// Imágenes ya decodificadas esperando subir a la GPU: (clave, imagen).
    pub imagenes_listas: Vec<(String, egui::ColorImage)>,
    /// Imágenes animadas listas: (clave, cuadros con su duración en ms).
    pub animaciones_listas: Vec<(String, Vec<(egui::ColorImage, u32)>)>,
    /// Claves de imagen que fallaron (no reintentar en esta sesión).
    pub imagenes_fallidas: HashSet<String>,
    pub audio_listo: Option<AudioListo>,
    /// ids de mensajes que se están descargando.
    pub descargando: HashSet<String>,
    pub avatares: HashMap<String, Avatar>,
    pub aviso: Option<String>,
    /// Directorio de canales recomendados.
    pub directorio: Vec<CanalDirectorio>,
    /// Chats a los que ya se pidió historial en esta sesión.
    pub historial_pedido: HashSet<String>,
    /// Chats de los que se espera la respuesta a "obtener mensajes anteriores".
    pub anteriores_pedidos: HashSet<String>,
    pub info_contactos: HashMap<String, InfoContacto>,
    pub info_grupos: HashMap<String, InfoGrupo>,
    /// jid -> "en línea" | "escribiendo…" | "grabando audio…" | "últ. vez hoy a la(s) 3:25 p.m."
    pub presencias: HashMap<String, String>,
    /// Ajustes de privacidad: ajuste -> valor (ver Comando::CambiarPrivacidad).
    pub privacidad: HashMap<String, String>,
    pub bloqueados: Vec<String>,
    /// Enlaces de invitación ya pedidos (grupo → enlace).
    pub enlaces_grupo: HashMap<String, String>,
    /// La ventana tiene el foco (lo actualiza la interfaz): con la ventana detrás, los mensajes del
    /// chat abierto también cuentan como no leídos.
    pub enfocada: bool,
    /// "Bloqueo de aplicación": se está mostrando la pantalla de contraseña.
    pub bloqueada: bool,
}

pub type Compartido = Arc<Candado<Estado>>;

/// Versión actual de `Datos::version`.
const VERSION_DATOS: u32 = 1;

static CTX: OnceLock<egui::Context> = OnceLock::new();
/// El estado compartido, para hilos sueltos que solo necesitan dejar un aviso.
static GLOBAL: OnceLock<Compartido> = OnceLock::new();

pub fn registrar_global(e: &Compartido) {
    let _ = GLOBAL.set(e.clone());
}

/// Aviso flotante desde cualquier hilo.
pub fn avisar_global(texto: String) {
    if let Some(e) = GLOBAL.get() {
        e.lock().unwrap().aviso = Some(texto);
        redibujar();
    }
}

pub fn registrar_ctx(ctx: egui::Context) {
    let _ = CTX.set(ctx);
}

/// Copia un texto al portapapeles desde cualquier hilo.
pub fn copiar(texto: String) {
    if let Some(c) = CTX.get() {
        c.copy_text(texto);
        c.request_repaint();
    }
}

/// Pide a la interfaz que se redibuje (llamado desde el hilo de red).
pub fn redibujar() {
    if let Some(c) = CTX.get() {
        c.request_repaint();
    }
}

/// Carpeta común de la app (tema, lista de cuentas). La cuenta 1 guarda aquí sus datos.
pub fn dir_base() -> PathBuf {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let d = if crate::demo::activo() {
            crate::demo::dir()
        } else {
            dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("whatsapp-rust-nativo")
        };
        let _ = std::fs::create_dir_all(&d);
        almacen::proteger_carpeta(&d);
        d
    })
    .clone()
}

/// Carpeta de datos de la cuenta activa (sesion.db, chats.json).
/// Cuenta 1 = `dir_base()` (compatibilidad); las demás en `dir_base()/cuentas/<n>/`.
pub fn dir_datos() -> PathBuf {
    static DATOS: OnceLock<PathBuf> = OnceLock::new();
    DATOS
        .get_or_init(|| {
            let n = cuenta_activa();
            let d = if n <= 1 { dir_base() } else { dir_base().join("cuentas").join(n.to_string()) };
            let _ = std::fs::create_dir_all(&d);
            d
        })
        .clone()
}

// ---------------------------------------------------------------------------
// Varias cuentas (como Karere): una activa a la vez; cambiar reinicia la app.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CuentaInfo {
    pub id: u32,
    #[serde(default)]
    pub nombre: String,
    /// jid propio (vacío si aún no se escaneó el QR).
    #[serde(default)]
    pub jid: String,
}

/// Cuenta activa: variable WHATSAPP_CUENTA, o el archivo `cuenta_activa`, o 1.
pub fn cuenta_activa() -> u32 {
    static ACTIVA: OnceLock<u32> = OnceLock::new();
    *ACTIVA.get_or_init(|| {
        std::env::var("WHATSAPP_CUENTA")
            .ok()
            .and_then(|v| v.parse().ok())
            .or_else(|| std::fs::read_to_string(dir_base().join("cuenta_activa")).ok().and_then(|t| t.trim().parse().ok()))
            .unwrap_or(1)
            .max(1)
    })
}

fn ruta_cuentas() -> PathBuf {
    dir_base().join("cuentas.json")
}

pub fn listar_cuentas() -> Vec<CuentaInfo> {
    let mut v: Vec<CuentaInfo> = std::fs::read(ruta_cuentas()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if !v.iter().any(|c| c.id == 1) {
        v.insert(0, CuentaInfo { id: 1, nombre: String::new(), jid: String::new() });
    }
    v.sort_by_key(|c| c.id);
    v
}

fn guardar_cuentas(v: &[CuentaInfo]) {
    if let Ok(b) = serde_json::to_vec_pretty(v) {
        let _ = std::fs::write(ruta_cuentas(), b);
    }
}

/// Número de teléfono de un jid (sin @servidor ni :dispositivo), para comparar cuentas.
fn numero_de(jid: &str) -> &str {
    jid.split('@').next().unwrap_or("").split(':').next().unwrap_or("")
}

/// Si otra cuenta de este equipo ya es ese mismo número, devuelve su id (para no duplicarla).
pub fn cuenta_duplicada(jid: &str) -> Option<u32> {
    let n = numero_de(jid);
    if n.is_empty() {
        return None;
    }
    let activa = cuenta_activa();
    listar_cuentas().into_iter().find(|c| c.id != activa && numero_de(&c.jid) == n).map(|c| c.id)
}

/// Al arrancar: borra cuentas marcadas para borrar (no se pueden borrar mientras están abiertas,
/// sobre todo en Windows) y cuentas vacías que no están en uso (se añadieron y nunca se escaneó el QR).
pub fn limpiar_cuentas() {
    let activa = cuenta_activa();
    let mut borrar: Vec<u32> = std::fs::read_to_string(dir_base().join("cuentas_borrar"))
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    let _ = std::fs::remove_file(dir_base().join("cuentas_borrar"));
    for c in listar_cuentas() {
        if c.id > 1 && c.id != activa && c.jid.is_empty() {
            borrar.push(c.id);
        }
    }
    borrar.retain(|&id| id > 1 && id != activa);
    if borrar.is_empty() {
        return;
    }
    for id in &borrar {
        let _ = std::fs::remove_dir_all(dir_base().join("cuentas").join(id.to_string()));
    }
    let mut v = listar_cuentas();
    v.retain(|c| !borrar.contains(&c.id));
    guardar_cuentas(&v);
}

/// Marca una cuenta para borrarla en el próximo arranque.
pub fn marcar_para_borrar(id: u32) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir_base().join("cuentas_borrar")) {
        let _ = writeln!(f, "{id}");
    }
}

/// Actualiza nombre y número de la cuenta activa (al conectar).
pub fn registrar_cuenta(nombre: &str, jid: &str) {
    let mut v = listar_cuentas();
    let id = cuenta_activa();
    match v.iter_mut().find(|c| c.id == id) {
        Some(c) => {
            c.nombre = nombre.to_string();
            c.jid = jid.to_string();
        }
        None => v.push(CuentaInfo { id, nombre: nombre.to_string(), jid: jid.to_string() }),
    }
    guardar_cuentas(&v);
}

/// Crea una cuenta nueva (vacía, pedirá QR) y devuelve su número.
/// Si ya hay una cuenta vacía (sin escanear), se reutiliza en vez de crear otra.
pub fn nueva_cuenta() -> u32 {
    let mut v = listar_cuentas();
    if let Some(c) = v.iter().find(|c| c.id > 1 && c.jid.is_empty()) {
        return c.id;
    }
    let id = v.iter().map(|c| c.id).max().unwrap_or(1) + 1;
    v.push(CuentaInfo { id, nombre: String::new(), jid: String::new() });
    guardar_cuentas(&v);
    id
}

/// Cambia a otra cuenta: la deja como activa y reinicia la app.
pub fn cambiar_a_cuenta(id: u32) {
    // Si se sale de una cuenta que nunca se vinculó (se dio "Añadir" por error), se descarta.
    let activa = cuenta_activa();
    if activa > 1 && listar_cuentas().iter().any(|c| c.id == activa && c.jid.is_empty()) {
        marcar_para_borrar(activa);
    }
    let _ = std::fs::write(dir_base().join("cuenta_activa"), id.to_string());
    if let Ok(exe) = std::env::current_exe() {
        let mut cmd = std::process::Command::new(exe);
        cmd.env_remove("WHATSAPP_CUENTA");
        let _ = cmd.spawn();
    }
    std::process::exit(0);
}

/// Borra una cuenta que no esté activa (su sesión y sus chats en este equipo).
pub fn eliminar_cuenta(id: u32) -> Result<(), String> {
    if id == cuenta_activa() {
        return Err("No puedes eliminar la cuenta que estás usando; cambia a otra primero".into());
    }
    if id <= 1 {
        return Err("La cuenta principal no se puede eliminar desde aquí".into());
    }
    let _ = std::fs::remove_dir_all(dir_base().join("cuentas").join(id.to_string()));
    let mut v = listar_cuentas();
    v.retain(|c| c.id != id);
    guardar_cuentas(&v);
    Ok(())
}

/// Al cerrar sesión: las copias de versiones anteriores, los archivos apartados o a medio escribir y la
/// caché de la cuenta que se va (`archivos`, los que dio [`Estado::olvidar_cuenta`]).
pub fn borrar_restos_de_cuenta(archivos: Vec<PathBuf>) {
    registrar_cuenta("", "");
    let dir = dir_datos();
    for d in [dir.clone(), dir.join("chats")] {
        for f in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let n = f.file_name().to_string_lossy().to_string();
            if n == "chats.json.anterior" || n.contains(".danado-") || n.ends_with(".tmp") {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
    for a in archivos {
        let _ = std::fs::remove_file(a);
    }
    // La caché es común a todas las cuentas de este equipo: solo se vacía entera si no hay otra.
    if listar_cuentas().iter().any(|c| !c.jid.is_empty()) {
        return;
    }
    for sub in ["media", "miniaturas", "avatares", "paginas", "pegadas", "grabaciones", "enviar"] {
        for f in std::fs::read_dir(dir_cache(sub)).into_iter().flatten().flatten() {
            let r = f.path();
            let _ = if r.is_dir() { std::fs::remove_dir_all(r) } else { std::fs::remove_file(r) };
        }
    }
}

/// Subcarpeta de caché (`media`, `miniaturas`, `avatares`).
pub fn dir_cache(sub: &str) -> PathBuf {
    static RAIZ: OnceLock<PathBuf> = OnceLock::new();
    // Se llama muchas veces por cuadro: cada subcarpeta se crea una sola vez por ejecución.
    static CREADAS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let raiz = RAIZ.get_or_init(|| {
        let r = if crate::demo::activo() {
            crate::demo::dir().join("cache")
        } else {
            dirs::cache_dir().unwrap_or_else(|| PathBuf::from(".")).join("whatsapp-rust-nativo")
        };
        let _ = std::fs::create_dir_all(&r);
        almacen::proteger_carpeta(&r);
        r
    });
    let d = raiz.join(sub);
    let mut c = CREADAS.lock().unwrap_or_else(|e| e.into_inner());
    if !c.iter().any(|x| x == sub) {
        let _ = std::fs::create_dir_all(&d);
        c.push(sub.to_string());
    }
    d
}

/// Nombre de archivo seguro a partir de un id o jid.
pub fn seguro(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect()
}

pub fn ruta_miniatura(id: &str) -> PathBuf {
    dir_cache("miniaturas").join(format!("{}.jpg", seguro(id)))
}

pub fn ruta_avatar(jid: &str) -> PathBuf {
    dir_cache("avatares").join(format!("{}.jpg", seguro(jid)))
}

/// Quien escribe los chats en disco. Orden de candados: primero este y luego el del estado.
static ALMACEN: Mutex<Option<Almacen>> = Mutex::new(None);

/// Guarda en disco lo que haya cambiado (los archivos se escriben sin bloquear la interfaz).
pub fn guardar(estado: &Compartido) {
    let mut a = ALMACEN.lock().unwrap_or_else(|e| e.into_inner());
    let Some(a) = a.as_mut() else { return };
    let pendiente = {
        let mut e = estado.lock().unwrap();
        if !e.sucio {
            return;
        }
        e.sucio = false;
        a.preparar(&mut e.datos)
    };
    if let Err(err) = a.escribir(pendiente) {
        log::error!("no se pudieron guardar los chats: {err}");
        estado.lock().unwrap().sucio = true;
    }
}

/// Hilo que guarda los cambios cada pocos segundos.
pub fn iniciar_guardado(estado: Compartido) {
    let r = std::thread::Builder::new().name("guardado".into()).spawn(move || {
        let mut vueltas = 0u64;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3));
            // Código secreto de chats restringidos del teléfono (llega por app state).
            if let Some(c) = CodigoTelefono::desde_libreria_si_cambio() {
                let mut e = estado.lock().unwrap();
                if e.datos.codigo_telefono.as_ref() != Some(&c) {
                    log::info!("guardado el código de chats restringidos del teléfono");
                    e.datos.codigo_telefono = Some(c);
                    e.sucio = true;
                }
            }
            // Silencios con fecha: se mira sin pedir los datos para modificar (casi nunca hay nada).
            {
                let ahora = chrono::Utc::now().timestamp();
                let mut e = estado.lock().unwrap();
                if e.datos.chats.values().any(|c| c.silencio_vencido(ahora)) && e.quitar_silencios_vencidos(ahora) {
                    redibujar();
                }
            }
            // Mensajes temporales vencidos: se revisa una vez por minuto.
            vueltas += 1;
            if vueltas % 20 == 1 {
                let ahora = chrono::Utc::now().timestamp();
                let hay = |e: &Estado| e.datos.chats.values().any(|c| c.mensajes.iter().any(|m| m.expira > 0 && m.expira <= ahora && !m.destacado));
                let mut e = estado.lock().unwrap();
                if hay(&e) {
                    e.quitar_vencidos(ahora);
                    redibujar();
                }
            }
            guardar(&estado);
        }
    });
    if let Err(e) = r {
        log::error!("no se pudo crear el hilo de guardado: {e}");
    }
}

impl Estado {
    pub fn cargar() -> Compartido {
        let (almacen, mut datos, aviso) = Almacen::abrir(&dir_datos());
        *ALMACEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(almacen);
        if crate::demo::activo() && !crate::demo::con_carpeta() {
            datos = crate::demo::datos();
        }
        let version = datos.version;
        migrar(&mut datos);
        let mut e = Estado::nuevo(datos);
        e.sucio = version != e.datos.version;
        e.aviso = aviso;
        // Con contraseña puesta la app siempre arranca bloqueada.
        e.bloqueada = e.datos.bloqueo_app.is_some();
        Arc::new(Candado::new(e))
    }

    /// Estado inicial (sin conexión) con unos datos.
    pub fn nuevo(datos: Datos) -> Self {
        Estado {
            fase: Fase::Conectando,
            datos,
            abierto: None,
            sucio: false,
            imagenes_listas: Vec::new(),
            animaciones_listas: Vec::new(),
            imagenes_fallidas: HashSet::new(),
            audio_listo: None,
            descargando: HashSet::new(),
            avatares: HashMap::new(),
            aviso: None,
            llamada: None,
            codigo_vinculacion: None,
            directorio: Vec::new(),
            historial_pedido: HashSet::new(),
            anteriores_pedidos: HashSet::new(),
            info_contactos: HashMap::new(),
            info_grupos: HashMap::new(),
            presencias: HashMap::new(),
            privacidad: HashMap::new(),
            bloqueados: Vec::new(),
            enlaces_grupo: HashMap::new(),
            enfocada: true,
            bloqueada: false,
        }
    }

    /// La sesión se cerró: como en WhatsApp Web, en este equipo no queda nada de la cuenta (en el teléfono
    /// sigue todo). Los chats del disco los quita el próximo guardado; lo que devuelve (sus archivos en la
    /// caché) hay que pasárselo a [`borrar_restos_de_cuenta`].
    #[must_use]
    pub fn olvidar_cuenta(&mut self) -> Vec<PathBuf> {
        let archivos = self.archivos_en_cache();
        let nuevo = Estado::nuevo(Datos { version: VERSION_DATOS, ..Default::default() });
        let viejo = std::mem::replace(self, nuevo);
        self.enfocada = viejo.enfocada;
        self.aviso = viejo.aviso;
        self.sucio = true;
        archivos
    }

    /// Dónde está (si se bajó) todo lo de esta cuenta: fotos, audios, miniaturas y fotos de perfil.
    fn archivos_en_cache(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = self.datos.contactos.iter().map(|j| ruta_avatar(j)).collect();
        for c in self.datos.chats.values() {
            v.push(ruta_avatar(&c.id));
            for m in c.mensajes.iter() {
                v.push(ruta_miniatura(&m.id));
                v.extend(m.media.as_ref().map(|md| crate::media::ruta_cache(&m.id, md)));
            }
        }
        v
    }

    /// Quita los mensajes temporales que ya vencieron (los destacados se conservan, como en WhatsApp).
    pub fn quitar_vencidos(&mut self, ahora: i64) {
        let vencido = |m: &Mensaje| m.expira > 0 && m.expira <= ahora && !m.destacado;
        for c in self.datos.chats.values_mut() {
            if c.mensajes.iter().any(vencido) {
                c.mensajes.retain(|m| !vencido(m));
                self.sucio = true;
            }
        }
    }

    /// Los silencios con fecha ("8 horas") se acaban solos. Devuelve si cambió algo.
    pub fn quitar_silencios_vencidos(&mut self, ahora: i64) -> bool {
        if !self.datos.chats.values().any(|c| c.silencio_vencido(ahora)) {
            return false;
        }
        for c in self.datos.chats.values_mut().filter(|c| c.silencio_vencido(ahora)) {
            c.silenciar(0);
        }
        self.sucio = true;
        true
    }

    /// Convierte un jid @lid en su número de teléfono si lo conocemos.
    pub fn normalizar(&self, jid: &str) -> String {
        self.datos
            .lid_a_pn
            .get(jid)
            .cloned()
            .unwrap_or_else(|| jid.to_string())
    }

    pub fn registrar_lid(&mut self, lid: &str, pn: &str) {
        if lid.ends_with("@lid") && pn.ends_with("@s.whatsapp.net") {
            if self.datos.lid_a_pn.insert(lid.into(), pn.into()).is_none() {
                // Si ya teníamos un chat bajo el lid, lo fusionamos con el del número.
                if let Some(viejo) = self.datos.chats.remove(lid) {
                    let destino = self.datos.chats.entry(pn.into()).or_insert_with(|| Chat {
                        id: pn.into(),
                        ..Default::default()
                    });
                    if destino.nombre.is_none() {
                        destino.nombre = viejo.nombre;
                    }
                    destino.no_leidos += viejo.no_leidos;
                    for m in viejo.mensajes {
                        insertar(destino, m);
                    }
                    if self.abierto.as_deref() == Some(lid) {
                        self.abierto = Some(pn.into());
                    }
                }
                if let Some(n) = self.datos.nombres.get(lid).cloned() {
                    self.datos.nombres.entry(pn.into()).or_insert(n);
                }
                for l in &mut self.datos.listas {
                    if l.chats.remove(lid) {
                        l.chats.insert(pn.into());
                    }
                }
            }
            self.sucio = true;
        }
    }

    /// Marca un jid como contacto guardado en la agenda.
    pub fn marcar_contacto(&mut self, jid: &str) {
        let j = self.normalizar(jid);
        if j.ends_with("@s.whatsapp.net") && self.datos.contactos.insert(j) {
            self.sucio = true;
        }
    }

    /// Stickers usados hace poco: primero los que yo envié y luego los recibidos, sin repetir.
    pub fn stickers_recientes(&self, max: usize) -> Vec<(String, Media)> {
        let mut todos: Vec<(i64, bool, String, Media)> = self
            .datos
            .chats
            .values()
            .flat_map(|c| c.mensajes.iter())
            .filter_map(|m| {
                let md = m.media.as_ref().filter(|x| x.tipo == TipoMedia::Sticker && !x.direct_path.is_empty() && !m.eliminado)?;
                Some((m.ts, m.de_mi, m.id.clone(), md.clone()))
            })
            .collect();
        todos.sort_by(|a, b| b.1.cmp(&a.1).then(b.0.cmp(&a.0)));
        let mut vistos = std::collections::HashSet::new();
        todos
            .into_iter()
            .filter(|(_, _, _, md)| vistos.insert(if md.file_sha256.is_empty() { md.direct_path.clone() } else { md.file_sha256.clone() }))
            .take(max)
            .map(|(_, _, id, md)| (id, md))
            .collect()
    }

    /// Lista de contactos guardados (o, si aún no llegó la agenda, todos los conocidos).
    pub fn lista_contactos(&self) -> Vec<String> {
        if !self.datos.contactos.is_empty() {
            return self.datos.contactos.iter().cloned().collect();
        }
        self.datos.nombres.keys().filter(|j| j.ends_with("@s.whatsapp.net")).cloned().collect()
    }

    pub fn poner_nombre(&mut self, jid: &str, nombre: &str, fuerte: bool) {
        let nombre = nombre.trim();
        if nombre.is_empty() || jid.is_empty() {
            return;
        }
        let jid = self.normalizar(jid);
        let actual = self.datos.nombres.get(&jid);
        if actual.is_none() || (fuerte && actual.is_some_and(|a| a != nombre)) {
            self.datos.nombres.insert(jid, nombre.to_string());
            self.sucio = true;
        }
    }

    pub fn nombre_de(&self, jid: &str) -> String {
        let jid = self.normalizar(jid);
        if let Some(c) = self.datos.chats.get(&jid) {
            if let Some(n) = &c.nombre {
                return n.clone();
            }
        }
        if let Some(n) = self.datos.nombres.get(&jid) {
            return n.clone();
        }
        let (usuario, servidor) = jid.split_once('@').unwrap_or((&jid, ""));
        match servidor {
            "s.whatsapp.net" => formatear_numero(usuario),
            "g.us" => "Grupo".into(),
            _ => usuario.to_string(),
        }
    }

    pub fn chat_mut(&mut self, jid: &str) -> &mut Chat {
        let jid = self.normalizar(jid);
        self.sucio = true;
        self.datos.chats.entry(jid.clone()).or_insert_with(|| Chat {
            id: jid,
            ..Default::default()
        })
    }

    /// Otro dispositivo marcó el chat como leído (o no leído) cuando lo último que tenía era de `hasta`. Lo
    /// que llegó después sigue sin leer: cada sincronización completa repite acciones que pueden ser de hace
    /// meses (`repetida`).
    pub fn leido_en_otro(&mut self, chat: &str, hasta: i64, leido: bool, repetida: bool) {
        let chat = self.normalizar(chat);
        let Some(c) = self.datos.chats.get(&chat) else { return };
        let despues = c.mensajes.iter().rev().take_while(|m| m.ts > hasta).filter(|m| !m.de_mi).count() as u32;
        let n = match leido {
            true => c.no_leidos.min(despues),
            false if repetida || despues > 0 => c.no_leidos,
            false => c.no_leidos.max(1),
        };
        if n != c.no_leidos {
            self.chat_mut(&chat).no_leidos = n;
        }
    }

    /// Añade un mensaje a un chat. `contar` suma a no leídos si el chat no está abierto.
    pub fn agregar(&mut self, jid: &str, m: Mensaje, contar: bool) {
        let jid = self.normalizar(jid);
        let viendolo = self.enfocada && self.abierto.as_deref() == Some(jid.as_str());
        let de_mi = m.de_mi;
        let chat = self.chat_mut(&jid);
        if insertar(chat, m) && contar && !de_mi && !viendolo {
            chat.no_leidos += 1;
        }
    }

    /// Chats normales: fijados primero, luego del más reciente al más antiguo.
    pub fn chats_ordenados(&self) -> Vec<&Chat> {
        let mut v: Vec<&Chat> = self
            .datos
            .chats
            .values()
            .filter(|c| !c.mensajes.is_empty() || c.nombre.is_some())
            .filter(|c| c.id != "status@broadcast" && !c.id.ends_with("@newsletter") && !c.bloqueado)
            .collect();
        v.sort_by(|a, b| b.fijado.cmp(&a.fijado).then(b.ultimo_ts.cmp(&a.ultimo_ts)));
        v
    }

    /// Chats restringidos (bloqueados con código).
    pub fn restringidos(&self) -> Vec<&Chat> {
        let mut v: Vec<&Chat> = self.datos.chats.values().filter(|c| c.bloqueado).collect();
        v.sort_by(|a, b| b.ultimo_ts.cmp(&a.ultimo_ts));
        v
    }

    /// Canales (newsletters) que sigo.
    pub fn canales(&self) -> Vec<&Chat> {
        let mut v: Vec<&Chat> = self.datos.chats.values().filter(|c| c.id.ends_with("@newsletter")).collect();
        v.sort_by(|a, b| b.ultimo_ts.cmp(&a.ultimo_ts));
        v
    }

    /// Estados de las últimas 24 h agrupados por autor: (jid, mensajes).
    pub fn estados(&self) -> Vec<(String, Vec<Mensaje>)> {
        let limite = chrono::Utc::now().timestamp() - 24 * 3600;
        let mut por_autor: HashMap<String, Vec<Mensaje>> = HashMap::new();
        if let Some(c) = self.datos.chats.get("status@broadcast") {
            for m in c.mensajes.iter().filter(|m| m.ts >= limite && !m.autor_jid.is_empty()) {
                por_autor.entry(m.autor_jid.clone()).or_default().push(m.clone());
            }
        }
        let mut v: Vec<_> = por_autor.into_iter().collect();
        v.sort_by_key(|(_, ms)| std::cmp::Reverse(ms.last().map(|m| m.ts).unwrap_or(0)));
        v
    }

    /// Marca mis mensajes como enviados/entregados/leídos (nunca baja de nivel).
    pub fn subir_envio(&mut self, chat: &str, ids: &[String], nivel: u8) {
        let chat = self.normalizar(chat);
        let Some(c) = self.datos.chats.get_mut(&chat) else { return };
        let n = c.mensajes.len();
        // Se buscan sin pedir los mensajes para modificar: si no hay cambio, no se toca nada.
        let cuales: Vec<usize> = (n.saturating_sub(300)..n)
            .filter(|&i| {
                let m = &c.mensajes[i];
                m.de_mi && m.envio < nivel && ids.contains(&m.id)
            })
            .collect();
        for i in cuales {
            let m = &mut c.mensajes[i];
            m.envio = nivel;
            m.fallido = false;
            self.sucio = true;
        }
    }

    pub fn agregar_llamada(&mut self, l: Llamada) {
        if !self.datos.llamadas.iter().any(|x| x.ts == l.ts && x.jid == l.jid) {
            self.datos.llamadas.push(l);
            self.datos.llamadas.sort_by_key(|x| std::cmp::Reverse(x.ts));
            self.datos.llamadas.truncate(200);
            self.sucio = true;
        }
    }
}

/// Inserta en orden cronológico evitando duplicados. Devuelve si era nuevo.
fn insertar(chat: &mut Chat, m: Mensaje) -> bool {
    if !m.id.is_empty() {
        if let Some(i) = chat.mensajes.iter().rposition(|x| x.id == m.id) {
            // El mismo id de otra persona no puede ser el mismo mensaje: es alguien intentando cambiar lo
            // que escribió otro.
            if mismo_autor(&chat.mensajes[i], &m) {
                completar(chat, i, m);
            } else {
                log::warn!("se ignoró un mensaje con el id de otro: {}", m.id);
            }
            return false;
        }
    }
    let limite = chat.limite();
    // Más viejo que todo lo guardado y ya no cabe: no se guarda (se pide al subir en el chat).
    if chat.mensajes.len() >= limite && chat.mensajes.first().is_some_and(|p| m.ts < p.ts) {
        return false;
    }
    chat.ultimo_ts = chat.ultimo_ts.max(m.ts);
    let pos = chat.mensajes.partition_point(|x| x.ts <= m.ts);
    let v: &mut Vec<Mensaje> = &mut chat.mensajes;
    v.insert(pos, m);
    if v.len() > limite {
        let sobra = v.len() - limite;
        v.drain(..sobra);
    }
    true
}

/// ¿Pueden ser del mismo autor? Uno puede venir con su número y otro con su LID (o sin autor, de versiones
/// viejas): entonces no se sabe y se acepta.
fn mismo_autor(a: &Mensaje, b: &Mensaje) -> bool {
    if a.de_mi != b.de_mi {
        return false;
    }
    let servidor = |j: &str| j.split('@').nth(1).map(str::to_string);
    a.de_mi || a.autor_jid.is_empty() || b.autor_jid.is_empty() || a.autor_jid == b.autor_jid || servidor(&a.autor_jid) != servidor(&b.autor_jid)
}

/// El mensaje ya estaba: se completa lo que le falte (p. ej. mensajes viejos sin los datos de la
/// foto). Solo se modifica si de verdad aporta algo.
fn completar(chat: &mut Chat, i: usize, m: Mensaje) {
    let x = &chat.mensajes[i];
    if x.esperando && !m.esperando {
        // Por fin se pudo descifrar: ocupa el sitio del aviso "Esperando el mensaje…".
        chat.mensajes[i] = Mensaje { ts: x.ts, ..m };
        return;
    }
    let trae_sonido = m.media.as_ref().is_some_and(|n| n.sonido.is_some()) && x.media.as_ref().is_some_and(|v| v.sonido.is_none());
    // Un archivo que no se podía bajar y ahora llega con otra ruta o clave merece otro intento.
    let renovada = matches!((&x.media, &m.media), (Some(v), Some(n)) if v.no_disponible && (v.direct_path != n.direct_path || v.media_key != n.media_key));
    let poner_media = (x.media.is_none() || trae_sonido || renovada) && m.media.is_some() && !x.eliminado;
    let poner_cita = x.cita.is_none() && m.cita.is_some();
    // Vista previa: la nueva gana si la vieja no existía o no tenía miniatura grande.
    let poner_enlace = m.enlace.is_some() && x.enlace.as_ref().is_none_or(|v| v.hq.is_none());
    let poner_autor = x.autor.is_empty() && !m.autor.is_empty();
    let poner_encuesta = x.encuesta.is_none() && m.encuesta.is_some();
    let poner_evento = x.evento.is_none() && m.evento.is_some();
    let sube = m.envio > x.envio || m.reenviado > x.reenviado;
    if !(poner_media || poner_cita || poner_enlace || poner_autor || poner_encuesta || poner_evento || sube) {
        return;
    }
    let x = &mut chat.mensajes[i];
    if poner_media {
        x.media = m.media;
        x.texto = m.texto;
    }
    if poner_cita {
        x.cita = m.cita;
    }
    if m.envio > x.envio {
        x.envio = m.envio;
        x.fallido = false;
    }
    x.reenviado = x.reenviado.max(m.reenviado);
    if poner_enlace {
        x.enlace = m.enlace;
    }
    if poner_autor {
        x.autor = m.autor;
        x.autor_jid = m.autor_jid;
    }
    if poner_encuesta {
        x.encuesta = m.encuesta;
    }
    if poner_evento {
        x.evento = m.evento;
    }
}

impl Chat {
    /// Cuántos mensajes se guardan de este chat.
    pub fn limite(&self) -> usize {
        self.limite.clamp(MAX_MENSAJES, TOPE_MENSAJES)
    }

    /// Deja sitio para `n` mensajes más antiguos (el usuario los pidió).
    pub fn ampliar_limite(&mut self, n: usize) {
        self.limite = (self.mensajes.len() + n).clamp(MAX_MENSAJES, TOPE_MENSAJES);
    }

    /// Todo lo que se guarda aparte de los mensajes (para saber si hay que reescribir el archivo).
    pub fn huella(&self, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        (&self.id, &self.nombre, self.ultimo_ts, self.no_leidos, self.archivado, self.fijado, self.silenciado, self.bloqueado).hash(h);
        (self.verificado, self.seguidores, &self.descripcion, &self.foto, &self.borrador, self.limite).hash(h);
        (self.favorito, self.temporal, &self.estilo, &self.mensajes_fijados).hash(h);
        (self.silencio_hasta, self.sin_llamadas, &self.enlace).hash(h);
    }

    /// Silencia el chat hasta `hasta` (segundos): 0 = quitar el silencio, negativo = para siempre.
    pub fn silenciar(&mut self, hasta: i64) {
        self.silenciado = hasta < 0 || hasta > chrono::Utc::now().timestamp();
        self.silencio_hasta = if self.silenciado { hasta.max(0) } else { 0 };
    }

    fn silencio_vencido(&self, ahora: i64) -> bool {
        self.silenciado && self.silencio_hasta > 0 && self.silencio_hasta <= ahora
    }
}

impl Chat {
    /// ¿Tiene mensajes de media guardados sin sus datos (versión vieja)?
    pub fn tiene_media_vieja(&self) -> bool {
        const VIEJAS: [&str; 5] = ["📷 Foto", "🎥 Video", "🎤 Mensaje de voz", "📄", "Sticker"];
        self.mensajes.iter().rev().take(200).any(|m| m.media.is_none() && VIEJAS.iter().any(|v| m.texto.starts_with(v)))
    }
}

/// Arregla datos guardados por versiones anteriores de la app.
fn migrar(datos: &mut Datos) {
    // La clave del mapa manda sobre el id guardado dentro del chat.
    for (k, c) in &mut datos.chats {
        if c.id != *k {
            c.id = k.clone();
        }
    }
    if datos.version >= VERSION_DATOS {
        return;
    }
    datos.version = VERSION_DATOS;
    const ETIQUETAS: [(&str, &str); 7] = [
        ("[Foto]", "📷 Foto"),
        ("[Video]", "🎥 Video"),
        ("[Nota de voz]", "🎤 Mensaje de voz"),
        ("[Documento]", "📄"),
        ("[Sticker]", "Sticker"),
        ("[Ubicación]", "📍 Ubicación"),
        ("[Contacto]", "👤 Contacto"),
    ];
    for c in datos.chats.values_mut() {
        for m in c.mensajes.iter_mut() {
            if m.media.is_none() {
                for (viejo, nuevo) in ETIQUETAS {
                    if let Some(resto) = m.texto.strip_prefix(viejo) {
                        m.texto = format!("{nuevo}{resto}");
                        break;
                    }
                }
            }
            // Antes no se guardaba el estado de envío: lo que está guardado ya se envió. (Desde la
            // versión 1, envío 0 significa "en cola": se manda al volver la conexión.)
            if m.de_mi && m.envio == 0 && !m.fallido {
                m.envio = 1;
            }
        }
    }
}

// ---- Cambios locales de mensajes, chats y llamadas (los usa conexion.rs) ----
impl Estado {
    /// Un mensaje de un chat por su id (solo lectura).
    pub fn mensaje(&self, chat: &str, id: &str) -> Option<&Mensaje> {
        let chat = self.normalizar(chat);
        self.datos.chats.get(&chat)?.mensajes.iter().rev().find(|m| m.id == id)
    }

    /// Un mensaje de un chat por su id (para modificarlo). Marca el estado como sucio.
    pub fn mensaje_mut(&mut self, chat: &str, id: &str) -> Option<&mut Mensaje> {
        let chat = self.normalizar(chat);
        let c = self.datos.chats.get_mut(&chat)?;
        let i = c.mensajes.iter().rposition(|m| m.id == id)?;
        self.sucio = true;
        c.mensajes.get_mut(i)
    }

    /// Pone (o quita, si `emoji` está vacío) la reacción de `quien` ("" = yo) a un mensaje.
    /// Cada persona tiene como mucho una reacción por mensaje.
    pub fn poner_reaccion(&mut self, chat: &str, id: &str, emoji: &str, quien: &str) -> bool {
        let Some(m) = self.mensaje_mut(chat, id) else { return false };
        m.reacciones.retain(|(_, j)| j != quien);
        if !emoji.is_empty() {
            m.reacciones.push((emoji.to_string(), quien.to_string()));
        }
        true
    }

    /// "Se eliminó este mensaje": sin texto, sin archivo, sin reacciones.
    pub fn marcar_eliminado(&mut self, chat: &str, id: &str) -> bool {
        let Some(m) = self.mensaje_mut(chat, id) else { return false };
        m.eliminado = true;
        m.editado = false;
        m.texto.clear();
        m.media = None;
        m.cita = None;
        m.enlace = None;
        m.encuesta = None;
        m.evento = None;
        m.reacciones.clear();
        true
    }

    /// Cambia el texto de un mensaje editado.
    pub fn editar_texto(&mut self, chat: &str, id: &str, texto: &str) -> bool {
        let Some(m) = self.mensaje_mut(chat, id) else { return false };
        if m.eliminado {
            return false;
        }
        m.texto = texto.to_string();
        m.editado = true;
        true
    }

    pub fn poner_destacado(&mut self, chat: &str, id: &str, destacado: bool) -> bool {
        let Some(m) = self.mensaje_mut(chat, id) else { return false };
        m.destacado = destacado;
        true
    }

    /// Quita un mensaje del chat ("Eliminar para mí").
    pub fn quitar_mensaje(&mut self, chat: &str, id: &str) -> bool {
        let chat = self.normalizar(chat);
        let Some(c) = self.datos.chats.get_mut(&chat) else { return false };
        let Some(i) = c.mensajes.iter().rposition(|m| m.id == id) else { return false };
        c.mensajes.remove(i);
        self.sucio = true;
        true
    }

    /// Vacía un chat: borra los mensajes con fecha <= `hasta` (i64::MAX = todos).
    /// Con `conservar_destacados` se quedan los mensajes destacados.
    pub fn vaciar_hasta(&mut self, chat: &str, hasta: i64, conservar_destacados: bool) {
        let chat = self.normalizar(chat);
        if let Some(c) = self.datos.chats.get_mut(&chat) {
            c.mensajes.retain(|m| m.ts > hasta || (conservar_destacados && m.destacado));
            c.no_leidos = 0;
            self.sucio = true;
        }
    }

    /// Elimina un chat: borra sus mensajes con fecha <= `hasta`; si no le queda ninguno
    /// (no llegaron mensajes nuevos después), lo quita de la lista.
    pub fn borrar_chat_hasta(&mut self, chat: &str, hasta: i64) {
        let chat = self.normalizar(chat);
        self.vaciar_hasta(&chat, hasta, false);
        let vacio = self.datos.chats.get(&chat).is_some_and(|c| c.mensajes.is_empty());
        if vacio {
            self.datos.chats.remove(&chat);
            if self.abierto.as_deref() == Some(chat.as_str()) {
                self.abierto = None;
            }
            self.sucio = true;
        }
    }

    /// La llamada más reciente con `jid` que empezó hace menos de `ventana` segundos de `ts`.
    pub fn llamada_reciente_mut(&mut self, jid: &str, ts: i64, ventana: i64) -> Option<&mut Llamada> {
        let jid = self.normalizar(jid);
        self.sucio = true;
        self.datos
            .llamadas
            .iter_mut()
            .filter(|l| l.jid == jid && (ts - l.ts).abs() <= ventana)
            .max_by_key(|l| l.ts)
    }
}

/// "+57 300 1234567" como lo muestra WhatsApp (formato colombiano; el resto, +CC número).
pub fn formatear_numero(n: &str) -> String {
    if n.len() == 12 && n.starts_with("57") {
        return format!("+57 {} {}", &n[2..5], &n[5..]);
    }
    if n.len() == 11 && n.starts_with('1') {
        return format!("+1 {} {} {}", &n[1..4], &n[4..7], &n[7..]);
    }
    format!("+{n}")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const J: &str = "1@s.whatsapp.net";

    fn m(id: &str, ts: i64) -> Mensaje {
        Mensaje { id: id.into(), texto: id.into(), ts, ..Default::default() }
    }

    fn ids(e: &Estado) -> Vec<&str> {
        e.datos.chats[J].mensajes.iter().map(|m| m.id.as_str()).collect()
    }

    #[test]
    fn ordena_y_no_repite() {
        let mut e = Estado::nuevo(Datos::default());
        for (id, ts) in [("b", 2), ("a", 1), ("c", 3), ("b", 2)] {
            e.agregar(J, m(id, ts), true);
        }
        assert_eq!(ids(&e), ["a", "b", "c"]);
        assert_eq!(e.datos.chats[J].no_leidos, 3, "el repetido no suma");
    }

    #[test]
    fn nadie_cambia_el_mensaje_de_otro_usando_su_id() {
        let mut e = Estado::nuevo(Datos::default());
        const G: &str = "9@g.us";
        let de = |autor: &str, texto: &str, foto: bool| Mensaje {
            id: "A".into(),
            autor_jid: autor.into(),
            texto: texto.into(),
            ts: 5,
            media: foto.then(|| Media::vacia(TipoMedia::Imagen)),
            ..Default::default()
        };
        e.agregar(G, de("1@s.whatsapp.net", "lo que dije", false), true);
        e.agregar(G, de("2@s.whatsapp.net", "lo que nunca dijo", true), true);
        let x = e.mensaje(G, "A").unwrap();
        assert!(x.texto == "lo que dije" && x.media.is_none());
        // El propio autor sí lo completa (también si llega con su LID, que aún no se conoce).
        e.agregar(G, de("77@lid", "📷 Foto", true), true);
        assert!(e.mensaje(G, "A").unwrap().media.is_some());
        assert_eq!(e.datos.chats[G].mensajes.len(), 1);
    }

    #[test]
    fn el_silencio_con_fecha_se_acaba_solo() {
        let mut e = Estado::nuevo(Datos::default());
        let ahora = chrono::Utc::now().timestamp();
        e.chat_mut("a@g.us").silenciar(ahora + 8 * 3600);
        e.chat_mut("b@g.us").silenciar(-1);
        e.chat_mut("c@g.us").silenciar(ahora - 10);
        let s = |e: &Estado, id: &str| (e.datos.chats[id].silenciado, e.datos.chats[id].silencio_hasta);
        assert_eq!(s(&e, "a@g.us"), (true, ahora + 8 * 3600));
        assert_eq!(s(&e, "b@g.us"), (true, 0));
        assert_eq!(s(&e, "c@g.us"), (false, 0), "ya había vencido");
        assert!(!e.quitar_silencios_vencidos(ahora + 3600));
        assert!(e.quitar_silencios_vencidos(ahora + 9 * 3600));
        assert_eq!(s(&e, "a@g.us"), (false, 0));
        assert!(e.datos.chats["b@g.us"].silenciado, "\"siempre\" no se acaba");
    }

    #[test]
    fn una_accion_vieja_no_toca_los_no_leidos_nuevos() {
        let mut e = Estado::nuevo(Datos::default());
        for (id, ts) in [("a", 100), ("b", 200), ("c", 300)] {
            e.agregar(J, m(id, ts), true);
        }
        let n = |e: &Estado| e.datos.chats[J].no_leidos;
        assert_eq!(n(&e), 3);
        // Hace tiempo lo marqué como leído en el teléfono; después llegaron dos.
        e.leido_en_otro(J, 100, true, true);
        assert_eq!(n(&e), 2);
        e.leido_en_otro(J, 50, true, true);
        assert_eq!(n(&e), 2, "nunca suma");
        // Lo leo ahora en el teléfono.
        e.leido_en_otro(J, 300, true, false);
        assert_eq!(n(&e), 0);
        // Un "marcar como no leído" repetido no resucita un chat ya visto; uno de ahora sí.
        e.leido_en_otro(J, 300, false, true);
        assert_eq!(n(&e), 0);
        e.leido_en_otro(J, 300, false, false);
        assert_eq!(n(&e), 1);
    }

    #[test]
    fn cerrar_sesion_no_deja_nada() {
        let mut e = Estado::nuevo(Datos { yo: J.into(), version: VERSION_DATOS, ..Default::default() });
        e.agregar(J, m("a", 1), true);
        e.abierto = Some(J.into());
        e.presencias.insert(J.into(), "en línea".into());
        let archivos = e.olvidar_cuenta();
        assert!(archivos.contains(&ruta_avatar(J)) && archivos.contains(&ruta_miniatura("a")), "también lo suyo de la caché");
        assert!(e.datos.chats.is_empty() && e.datos.yo.is_empty() && e.abierto.is_none() && e.presencias.is_empty());
        assert_eq!(e.datos.version, VERSION_DATOS, "lo que se escriba después sin conexión sigue en cola");
        assert!(e.sucio);
    }

    #[test]
    fn no_leidos_segun_el_foco() {
        let mut e = Estado::nuevo(Datos::default());
        e.abierto = Some(J.into());
        e.agregar(J, m("a", 1), true);
        assert_eq!(e.datos.chats[J].no_leidos, 0, "lo estoy viendo");
        e.enfocada = false;
        e.agregar(J, m("b", 2), true);
        assert_eq!(e.datos.chats[J].no_leidos, 1, "la ventana está detrás");
    }

    #[test]
    fn el_limite_quita_los_viejos_y_se_puede_ampliar() {
        let mut e = Estado::nuevo(Datos::default());
        for i in 0..MAX_MENSAJES as i64 + 10 {
            e.agregar(J, m(&format!("m{i}"), 100 + i), false);
        }
        assert_eq!(e.datos.chats[J].mensajes.len(), MAX_MENSAJES);
        assert_eq!(ids(&e)[0], "m10");
        // Uno más viejo que todo no cabe…
        e.agregar(J, m("viejo", 1), false);
        assert_eq!(ids(&e)[0], "m10");
        // …hasta que se piden mensajes anteriores.
        e.chat_mut(J).ampliar_limite(50);
        e.agregar(J, m("viejo", 1), false);
        assert_eq!(ids(&e)[0], "viejo");
    }

    #[test]
    fn el_mensaje_que_faltaba_ocupa_su_sitio() {
        let mut e = Estado::nuevo(Datos::default());
        e.agregar(J, Mensaje { esperando: true, ..m("x", 5) }, true);
        e.agregar(J, m("y", 6), true);
        e.agregar(J, Mensaje { texto: "por fin".into(), ..m("x", 9) }, true);
        let c = &e.datos.chats[J];
        assert_eq!((c.mensajes[0].texto.as_str(), c.mensajes[0].esperando, c.mensajes[0].ts), ("por fin", false, 5));
        assert_eq!((c.mensajes.len(), c.no_leidos), (2, 2));
    }

    #[test]
    fn lo_repetido_no_cuenta_como_cambio() {
        let mut e = Estado::nuevo(Datos::default());
        e.agregar(J, m("a", 1), false);
        let rev = e.datos.chats[J].mensajes.rev();
        e.agregar(J, m("a", 1), false);
        e.subir_envio(J, &["a".into()], 2);
        assert_eq!(e.datos.chats[J].mensajes.rev(), rev, "no se vuelve a guardar ni a medir");
    }

    #[test]
    fn temporales_vencidos_menos_destacados() {
        let mut e = Estado::nuevo(Datos::default());
        e.agregar(J, Mensaje { expira: 10, ..m("a", 1) }, false);
        e.agregar(J, Mensaje { expira: 10, destacado: true, ..m("b", 2) }, false);
        e.agregar(J, Mensaje { expira: 99, ..m("c", 3) }, false);
        e.agregar(J, m("d", 4), false);
        e.quitar_vencidos(50);
        assert_eq!(ids(&e), ["b", "c", "d"]);
    }

    #[test]
    fn unir_lid_con_numero_conserva_todo() {
        let mut e = Estado::nuevo(Datos::default());
        e.agregar("9@lid", m("a", 1), true);
        e.agregar(J, m("b", 2), true);
        e.abierto = Some("9@lid".into());
        e.registrar_lid("9@lid", J);
        assert!(!e.datos.chats.contains_key("9@lid"));
        assert_eq!(ids(&e), ["a", "b"]);
        assert_eq!((e.datos.chats[J].no_leidos, e.abierto.as_deref()), (2, Some(J)));
    }

    #[test]
    fn clave_de_bloqueo() {
        let c = ClaveApp::nueva("secreto1").unwrap();
        assert!(c.coincide("secreto1") && !c.coincide("secreto2") && !c.coincide(""));
        assert!(!serde_json::to_string(&c).unwrap().contains("secreto1"));
        assert_ne!(c, ClaveApp::nueva("secreto1").unwrap(), "cada una con su sal");
    }

    #[test]
    fn datos_viejos_se_leen_y_se_migran() {
        let json = r#"{"chats":{"1@s.whatsapp.net":{"id":"","nombre":null,"mensajes":[{"id":"a","de_mi":true,"autor":"","texto":"[Foto] hola","ts":1}],"ultimo_ts":1,"no_leidos":0}},"nombres":{},"lid_a_pn":{}}"#;
        let mut d: Datos = serde_json::from_str(json).unwrap();
        migrar(&mut d);
        let c = &d.chats[J];
        assert_eq!((c.id.as_str(), c.mensajes[0].texto.as_str(), c.mensajes[0].envio), (J, "📷 Foto hola", 1));
        assert_eq!(d.version, VERSION_DATOS);
        // Ya migrado: un mensaje en cola (envío 0) se respeta.
        d.chats.get_mut(J).unwrap().mensajes[0].envio = 0;
        migrar(&mut d);
        assert_eq!(d.chats[J].mensajes[0].envio, 0);
    }
}
