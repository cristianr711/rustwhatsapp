//! Estado compartido entre la interfaz y la conexión con WhatsApp.
//! Los chats se guardan en `chats.json` para tenerlos al volver a abrir la app.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use serde::{Deserialize, Serialize};

/// Máximo de mensajes que se guardan por chat (memoria y disco acotados).
const MAX_MENSAJES: usize = 500;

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
    pub mensajes: Vec<Mensaje>,
    pub ultimo_ts: i64,
    pub no_leidos: u32,
    #[serde(default)]
    pub archivado: bool,
    #[serde(default)]
    pub fijado: bool,
    #[serde(default)]
    pub silenciado: bool,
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
    /// Stickers favoritos (más recientes primero).
    #[serde(default)]
    pub stickers_favoritos: Vec<StickerFav>,
    pub chats: HashMap<String, Chat>,
    /// jid -> nombre (agenda, push names).
    pub nombres: HashMap<String, String>,
    /// Contactos guardados en la agenda del teléfono (jid @s.whatsapp.net).
    #[serde(default)]
    pub contactos: std::collections::HashSet<String>,
    /// jid@lid -> jid@s.whatsapp.net
    pub lid_a_pn: HashMap<String, String>,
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
    pub info_contactos: HashMap<String, InfoContacto>,
    pub info_grupos: HashMap<String, InfoGrupo>,
    /// jid -> "en línea" | "escribiendo…" | "grabando audio…" | "últ. vez hoy a la(s) 3:25 p.m."
    pub presencias: HashMap<String, String>,
    /// Ajustes de privacidad: ajuste -> valor (ver Comando::CambiarPrivacidad).
    pub privacidad: HashMap<String, String>,
    pub bloqueados: Vec<String>,
}

pub type Compartido = Arc<Mutex<Estado>>;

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

/// Pide a la interfaz que se redibuje (llamado desde el hilo de red).
pub fn redibujar() {
    if let Some(c) = CTX.get() {
        c.request_repaint();
    }
}

/// Carpeta común de la app (tema, lista de cuentas). La cuenta 1 guarda aquí sus datos.
pub fn dir_base() -> PathBuf {
    let d = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("whatsapp-rust-nativo");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Carpeta de datos de la cuenta activa (sesion.db, chats.json).
/// Cuenta 1 = `dir_base()` (compatibilidad); las demás en `dir_base()/cuentas/<n>/`.
pub fn dir_datos() -> PathBuf {
    let n = cuenta_activa();
    let d = if n <= 1 { dir_base() } else { dir_base().join("cuentas").join(n.to_string()) };
    let _ = std::fs::create_dir_all(&d);
    d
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

/// Subcarpeta de caché (`media`, `miniaturas`, `avatares`).
pub fn dir_cache(sub: &str) -> PathBuf {
    let d = dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("whatsapp-rust-nativo")
        .join(sub);
    let _ = std::fs::create_dir_all(&d);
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

fn ruta_chats() -> PathBuf {
    dir_datos().join("chats.json")
}

impl Estado {
    pub fn cargar() -> Compartido {
        let mut datos: Datos = std::fs::read(ruta_chats())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        migrar(&mut datos);
        Arc::new(Mutex::new(Estado {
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
            info_contactos: HashMap::new(),
            info_grupos: HashMap::new(),
            presencias: HashMap::new(),
            privacidad: HashMap::new(),
            bloqueados: Vec::new(),
        }))
    }

    pub fn guardar_si_hace_falta(&mut self) {
        if !self.sucio {
            return;
        }
        self.sucio = false;
        match serde_json::to_vec(&self.datos) {
            Ok(b) => {
                let tmp = ruta_chats().with_extension("json.tmp");
                if std::fs::write(&tmp, b).is_ok() {
                    let _ = std::fs::rename(tmp, ruta_chats());
                }
            }
            Err(e) => log::error!("No se pudieron guardar los chats: {e}"),
        }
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
        if fuerte || !self.datos.nombres.contains_key(&jid) {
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

    /// Añade un mensaje a un chat. `contar` suma a no leídos si el chat no está abierto.
    pub fn agregar(&mut self, jid: &str, m: Mensaje, contar: bool) {
        let jid = self.normalizar(jid);
        let abierto = self.abierto.as_deref() == Some(jid.as_str());
        let de_mi = m.de_mi;
        let chat = self.chat_mut(&jid);
        if insertar(chat, m) && contar && !de_mi && !abierto {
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
        if let Some(c) = self.datos.chats.get_mut(&chat) {
            for m in c.mensajes.iter_mut().rev().take(300) {
                if m.de_mi && ids.iter().any(|i| *i == m.id) && m.envio < nivel {
                    m.envio = nivel;
                    self.sucio = true;
                }
            }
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
        if let Some(x) = chat.mensajes.iter_mut().rev().take(MAX_MENSAJES).find(|x| x.id == m.id) {
            // Ya existe: completamos lo que le falte (p. ej. mensajes viejos sin los datos de la foto).
            let trae_sonido = m.media.as_ref().is_some_and(|n| n.sonido.is_some())
                && x.media.as_ref().is_some_and(|v| v.sonido.is_none());
            if (x.media.is_none() || trae_sonido) && m.media.is_some() {
                x.media = m.media;
                x.texto = m.texto;
            }
            if x.cita.is_none() {
                x.cita = m.cita;
            }
            x.envio = x.envio.max(m.envio);
            x.reenviado = x.reenviado.max(m.reenviado);
            // Vista previa: la nueva gana si la vieja no existía o no tenía miniatura grande.
            if m.enlace.is_some() && x.enlace.as_ref().is_none_or(|v| v.hq.is_none()) {
                x.enlace = m.enlace.clone();
            }
            if x.autor.is_empty() {
                x.autor = m.autor;
                x.autor_jid = m.autor_jid;
            }
            return false;
        }
    }
    chat.ultimo_ts = chat.ultimo_ts.max(m.ts);
    let pos = chat.mensajes.partition_point(|x| x.ts <= m.ts);
    chat.mensajes.insert(pos, m);
    if chat.mensajes.len() > MAX_MENSAJES {
        let sobra = chat.mensajes.len() - MAX_MENSAJES;
        chat.mensajes.drain(..sobra);
    }
    true
}

impl Chat {
    /// ¿Tiene mensajes de media guardados sin sus datos (versión vieja)?
    pub fn tiene_media_vieja(&self) -> bool {
        const VIEJAS: [&str; 5] = ["📷 Foto", "🎥 Video", "🎤 Mensaje de voz", "📄", "Sticker"];
        self.mensajes
            .iter()
            .rev()
            .take(200)
            .any(|m| {
                (m.media.is_none() && VIEJAS.iter().any(|v| m.texto.starts_with(v)))
                    // Enlaces guardados antes de que existiera la vista previa.
                    || (m.enlace.is_none() && m.media.is_none() && m.texto.contains("https://"))
            })
    }
}

/// Arregla mensajes guardados por versiones anteriores de la app.
fn migrar(datos: &mut Datos) {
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
        for m in &mut c.mensajes {
            if m.media.is_none() {
                for (viejo, nuevo) in ETIQUETAS {
                    if let Some(resto) = m.texto.strip_prefix(viejo) {
                        m.texto = format!("{nuevo}{resto}");
                        break;
                    }
                }
            }
            // Antes no se guardaba el estado de envío: lo que está guardado ya se envió.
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
        self.sucio = true;
        self.datos.chats.get_mut(&chat)?.mensajes.iter_mut().rev().find(|m| m.id == id)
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
        let antes = c.mensajes.len();
        c.mensajes.retain(|m| m.id != id);
        self.sucio = true;
        c.mensajes.len() != antes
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

/// "+57 333 7229344" como lo muestra WhatsApp (formato colombiano; el resto, +CC número).
pub fn formatear_numero(n: &str) -> String {
    if n.len() == 12 && n.starts_with("57") {
        return format!("+57 {} {}", &n[2..5], &n[5..]);
    }
    if n.len() == 11 && n.starts_with('1') {
        return format!("+1 {} {} {}", &n[1..4], &n[4..7], &n[7..]);
    }
    format!("+{n}")
}
