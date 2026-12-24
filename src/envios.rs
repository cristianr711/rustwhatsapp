//! Envío de mensajes propios: al instante en pantalla, en orden y sin perderse.
//!
//! - El mensaje aparece en el chat (con el reloj) antes de tocar la red y queda guardado en disco.
//! - Cada chat tiene dos colas, texto y archivos: los mensajes salen en el orden en que se
//!   escribieron, y un video pesado no frena los textos.
//! - Sin conexión se queda en cola: sale solo al volver la red, aunque se haya cerrado la app.
//! - El reloj no pasa a ✓ hasta que el servidor confirma. Si lo rechaza, se marca "No se envió".
//! - El id se genera aquí y no cambia al reintentar, así el servidor descarta los repetidos.
//! - Los archivos se preparan una vez y se copian a la caché: reintentar no necesita el original.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use whatsapp_rust::download::MediaType;
use whatsapp_rust::prelude::*;
use whatsapp_rust::upload::UploadResponse;
use whatsapp_rust::wacore::upload::{EncryptedMediaInfo, UploadSource, encrypt_media_streaming};
use whatsapp_rust::{SendOptions, SendRequest, UploadOptions};

use crate::conexion::Comando;
use crate::estado::{self, Cita, Compartido, Estado, Fase, Media, Mensaje, TipoMedia};
use crate::media::{self, hex};

/// Un mensaje que lleva más de esto en cola ya no se manda solo: se marca como fallido.
const CADUCA: i64 = 24 * 3600;
/// Esperas entre intentos cuando falla estando conectado.
const ESPERAS: [u64; 3] = [2, 8, 25];
/// Lo que se espera la confirmación del servidor (suele tardar una décima de segundo).
const ACUSE: Duration = Duration::from_secs(20);
/// Lo mismo mientras no haya llegado ninguna: si dejaran de llegar, los mensajes no deben ir a cuentagotas.
const ACUSE_PRUEBA: Duration = Duration::from_secs(4);
/// Tamaño máximo de un archivo en WhatsApp.
const MAXIMO: u64 = 2_000_000_000;
/// Desde aquí se cifra a un archivo temporal y se sube por partes, sin tenerlo entero en memoria.
const GRANDE: u64 = 16 * 1024 * 1024;
/// Una foto más pesada que esto se manda como documento: abrirla para convertirla llenaría la memoria.
const FOTO_MAXIMA: u64 = 100 * 1024 * 1024;

struct Trabajo {
    client: Arc<Client>,
    id: String,
}

/// Cola de cada chat: (chat, es archivo) → quien la atiende.
static COLAS: Mutex<Option<HashMap<(String, bool), mpsc::UnboundedSender<Trabajo>>>> = Mutex::new(None);
/// Mensajes que ya están en una cola (para no meterlos dos veces al reconectar).
static EN_COLA: Mutex<Option<HashSet<String>>> = Mutex::new(None);
/// Mensajes escritos en la red que esperan la confirmación: id → a quién se le pasa la respuesta.
static ESPERAN: Mutex<Option<HashMap<String, oneshot::Sender<Option<String>>>>> = Mutex::new(None);
/// Rechazos que llegaron antes de que el mensaje estuviera en su chat: (id, código).
static RECHAZOS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
/// Las confirmaciones están llegando.
static HAY_ACUSES: AtomicBool = AtomicBool::new(false);
/// Cuántas veces se ha conectado: si cambia, la confirmación que se esperaba se perdió por el camino.
static CONEXIONES: AtomicU64 = AtomicU64::new(0);

fn bloquear<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Qué se quiere enviar.
pub enum Contenido {
    Texto(String),
    /// Foto (se recomprime y se le quitan los metadatos, como la ubicación) o documento tal cual.
    Archivo { ruta: PathBuf, como_documento: bool, texto: String },
    Video { ruta: PathBuf, texto: String },
    Audio { ruta: PathBuf },
    NotaVoz { ruta: PathBuf, segundos: u32, ondas: Vec<u8> },
    Sticker { ruta: PathBuf },
}

/// Pone el mensaje en el chat y lo manda. Hay que llamarla en el orden en que el usuario envía.
pub fn enviar(client: &Arc<Client>, estado: &Compartido, chat: String, contenido: Contenido, cita: Option<Cita>) {
    let id = client.generate_message_id().to_string();
    match contenido {
        Contenido::Texto(texto) => {
            poner_en_chat(estado, &chat, &id, texto, None, cita);
            encolar(client, estado, &chat, &id, false);
        }
        otro => {
            // Leer y convertir el archivo puede tardar: se hace aparte y luego entra a la cola.
            let (client, estado, destino) = (client.clone(), estado.clone(), chat.clone());
            let tarea = move || match preparar(&id, otro) {
                Ok((media, texto)) => {
                    poner_en_chat(&estado, &destino, &id, texto, Some(media), cita);
                    encolar(&client, &estado, &destino, &id, true);
                }
                Err(e) => avisar(&estado, e),
            };
            en_orden(&chat, Box::new(tarea));
        }
    }
}

type Tarea = Box<dyn FnOnce() + Send>;
/// Preparación de archivos de cada chat (ver [`en_orden`]).
static PREPARAR: Mutex<Option<HashMap<String, mpsc::UnboundedSender<Tarea>>>> = Mutex::new(None);
/// Cuántos archivos se están preparando: todavía no están en su chat ni guardados.
static PREPARANDO: AtomicUsize = AtomicUsize::new(0);

/// Hace los trabajos lentos de cada chat uno detrás de otro: si se manda un video y luego una foto, la foto
/// espera su turno aunque se prepare antes.
fn en_orden(chat: &str, tarea: Tarea) {
    PREPARANDO.fetch_add(1, Ordering::SeqCst);
    let mut m = bloquear(&PREPARAR);
    let tx = m.get_or_insert_with(HashMap::new).entry(chat.to_string()).or_insert_with(|| {
        let (tx, mut rx) = mpsc::unbounded_channel::<Tarea>();
        tokio::spawn(async move {
            while let Some(t) = rx.recv().await {
                if let Err(e) = tokio::task::spawn_blocking(t).await {
                    log::error!("falló la preparación de un archivo: {e}");
                }
                PREPARANDO.fetch_sub(1, Ordering::SeqCst);
            }
        });
        tx
    });
    if tx.send(tarea).is_err() {
        PREPARANDO.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Al cerrar la app: da tiempo a que lo que se estaba preparando quede en su chat. Una vez ahí ya no se
/// pierde: se manda al volver a abrir.
pub fn terminar_de_preparar() {
    for _ in 0..200 {
        if PREPARANDO.load(Ordering::SeqCst) == 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    log::warn!("se cerró la app con archivos sin terminar de preparar");
}

fn poner_en_chat(estado: &Compartido, chat: &str, id: &str, texto: String, media: Option<Media>, cita: Option<Cita>) {
    let mut e = estado.lock().unwrap();
    let autor_jid = e.datos.yo.clone();
    let ts = chrono::Utc::now().timestamp();
    let expira = vencimiento(&e, chat, ts);
    e.agregar(chat, Mensaje { id: id.into(), de_mi: true, autor_jid, texto, ts, media, cita, expira, ..Default::default() }, false);
    drop(e);
    estado::redibujar();
}

/// Cuándo desaparece un mensaje mío si el chat tiene mensajes temporales (0 = nunca).
fn vencimiento(e: &Estado, chat: &str, ts: i64) -> i64 {
    let chat = e.normalizar(chat);
    e.datos.chats.get(&chat).filter(|c| c.temporal > 0).map(|c| ts + c.temporal as i64).unwrap_or(0)
}

fn avisar(estado: &Compartido, texto: String) {
    log::warn!("envío: {texto}");
    estado.lock().unwrap().aviso = Some(texto);
    estado::redibujar();
}

/// Mete un mensaje (ya guardado en el chat) en su cola.
fn encolar(client: &Arc<Client>, estado: &Compartido, chat: &str, id: &str, archivo: bool) {
    if !bloquear(&EN_COLA).get_or_insert_with(HashSet::new).insert(id.to_string()) {
        return;
    }
    let mut colas = bloquear(&COLAS);
    let tx = colas.get_or_insert_with(HashMap::new).entry((chat.to_string(), archivo)).or_insert_with(|| {
        let (tx, mut rx) = mpsc::unbounded_channel::<Trabajo>();
        let (estado, chat) = (estado.clone(), chat.to_string());
        tokio::spawn(async move {
            while let Some(t) = rx.recv().await {
                let hay_red = atender(&t, &estado, &chat).await;
                soltar(&t.id);
                if !hay_red {
                    // Los que venían detrás tampoco van a salir: `reanudar` los pone otra vez, en orden.
                    while let Ok(t) = rx.try_recv() {
                        soltar(&t.id);
                    }
                }
            }
        });
        tx
    });
    let _ = tx.send(Trabajo { client: client.clone(), id: id.to_string() });
}

fn soltar(id: &str) {
    if let Some(c) = bloquear(&EN_COLA).as_mut() {
        c.remove(id);
    }
}

/// El servidor contestó a un mensaje mío: lo aceptó, o lo rechazó con un código. La librería da por bueno
/// un envío en cuanto lo escribe en la red; sin mirar esto, un rechazo se vería como enviado.
/// `es_mensaje`: la respuesta dice que es de un mensaje (si no lo dice, solo cuenta si el id es conocido).
pub fn acuse(estado: &Compartido, id: &str, error: Option<&str>, es_mensaje: bool) {
    let espera = bloquear(&ESPERAN).as_mut().and_then(|m| m.remove(id));
    if let Some(tx) = espera {
        HAY_ACUSES.store(true, Ordering::Relaxed);
        let _ = tx.send(error.map(str::to_string));
        return;
    }
    let Some(codigo) = error else { return };
    // Lo que no pasa por la cola: encuestas, eventos, contactos, reenvíos, reacciones…
    log::warn!("el servidor rechazó {id}: {codigo}");
    let mut e = estado.lock().unwrap();
    let chat = e.datos.chats.values().find(|c| c.mensajes.iter().rev().take(300).any(|m| m.de_mi && m.id == id)).map(|c| c.id.clone());
    match chat {
        Some(c) => {
            if let Some(m) = e.mensaje_mut(&c, id) {
                m.fallido = true;
            }
        }
        None if !es_mensaje => return,
        None => {
            let mut r = bloquear(&RECHAZOS);
            r.push((id.to_string(), codigo.to_string()));
            let sobran = r.len().saturating_sub(50);
            r.drain(..sobran);
        }
    }
    drop(e);
    avisar(estado, explicar(codigo));
}

/// ¿El servidor ya había rechazado este mensaje? (el rechazo puede ganarle al propio mensaje).
pub fn rechazado(id: &str) -> bool {
    bloquear(&RECHAZOS).iter().any(|(i, _)| i == id)
}

/// Qué significa un código de rechazo, para el usuario.
fn explicar(codigo: &str) -> String {
    match codigo {
        "463" => "WhatsApp no te deja escribirle a esta persona por ahora (límite para quien no te tiene guardado)".into(),
        "404" => "Ese número o grupo ya no existe en WhatsApp".into(),
        "401" | "403" => "No tienes permiso para escribir en este chat".into(),
        c => format!("WhatsApp no aceptó el mensaje (código {c})"),
    }
}

/// "Reintentar" en un mensaje fallido. Las encuestas y los eventos llevan su propia clave y no se pueden
/// mandar dos veces: se quita el que falló y se devuelve el comando para crearlo de nuevo.
pub fn reintentar(client: &Arc<Client>, estado: &Compartido, chat: &str, id: &str) -> Option<Comando> {
    let mut e = estado.lock().unwrap();
    let otra = e.mensaje(chat, id).and_then(|m| rehacer(chat, m));
    if otra.is_some() {
        e.quitar_mensaje(chat, id);
        return otra;
    }
    let m = e.mensaje_mut(chat, id)?;
    m.fallido = false;
    m.envio = 0;
    // Versiones viejas guardaban los fallidos con un id inventado que el servidor no acepta.
    if m.id.starts_with("local-") {
        m.id = client.generate_message_id().to_string();
    }
    let (id, archivo) = (m.id.clone(), m.media.is_some());
    drop(e);
    estado::redibujar();
    encolar(client, estado, chat, &id, archivo);
    None
}

fn rehacer(chat: &str, m: &Mensaje) -> Option<Comando> {
    if let Some(x) = &m.encuesta {
        return Some(Comando::CrearEncuesta { chat: chat.into(), pregunta: x.pregunta.clone(), opciones: x.opciones.clone(), multiple: x.seleccion_multiple });
    }
    m.evento.as_ref().map(|x| Comando::CrearEvento { chat: chat.into(), params: crate::eventos::Parametros::de(x) })
}

/// Al conectar: manda lo que quedó en cola, del más viejo al más nuevo.
pub fn reanudar(client: &Arc<Client>, estado: &Compartido) {
    CONEXIONES.fetch_add(1, Ordering::Relaxed);
    let (pendientes, caducados) = {
        let mut e = estado.lock().unwrap();
        let (pendientes, caducados) = pendientes(&e, chrono::Utc::now().timestamp());
        for (chat, id) in &caducados {
            if let Some(m) = e.mensaje_mut(chat, id) {
                m.fallido = true;
            }
        }
        (pendientes, caducados.len())
    };
    if caducados > 0 {
        log::info!("envíos que llevaban más de un día en cola: {caducados}");
    }
    if !pendientes.is_empty() {
        log::info!("envíos en cola: {}", pendientes.len());
    }
    for (_, chat, id, archivo) in pendientes {
        encolar(client, estado, &chat, &id, archivo);
    }
}

/// (fecha, chat, id, ¿es archivo?) de un mensaje por enviar.
type Pendiente = (i64, String, String, bool);

/// Lo que falta por enviar, del más viejo al más nuevo, y lo que lleva demasiado esperando: (chat, id).
fn pendientes(e: &Estado, ahora: i64) -> (Vec<Pendiente>, Vec<(String, String)>) {
    let (mut v, mut caducados) = (Vec::new(), Vec::new());
    // En canales y estados no se escribe por la cola: nada de ahí puede estar pendiente.
    for c in e.datos.chats.values().filter(|c| !c.id.ends_with("@newsletter") && c.id != "status@broadcast") {
        // Lo pendiente está siempre entre lo último del chat.
        for m in c.mensajes.iter().rev().take(200).filter(|m| en_cola(m)) {
            if ahora - m.ts > CADUCA {
                caducados.push((c.id.clone(), m.id.clone()));
            } else {
                v.push((m.ts, c.id.clone(), m.id.clone(), m.media.is_some()));
            }
        }
    }
    v.sort();
    (v, caducados)
}

/// ¿Es un mensaje mío que falta por enviar?
fn en_cola(m: &Mensaje) -> bool {
    m.de_mi && m.envio == 0 && !m.fallido && !m.eliminado && !m.id.is_empty() && !m.id.starts_with("local-")
}

enum Fallo {
    /// Sin red: se queda en cola hasta volver a conectar.
    SinRed,
    /// Puede salir bien si se repite.
    Pasajero(String),
    /// Repetir no sirve.
    Definitivo(String),
}

/// Manda un mensaje, repitiendo si hace falta. `false` si no hay conexión (el mensaje sigue pendiente).
async fn atender(t: &Trabajo, estado: &Compartido, chat: &str) -> bool {
    for intento in 0..=ESPERAS.len() {
        match enviar_uno(t, estado, chat).await {
            Ok(()) => return true,
            Err(Fallo::SinRed) => {
                // A veces la red vuelve justo mientras falla: entonces se sigue aquí mismo.
                tokio::time::sleep(Duration::from_secs(2)).await;
                if intento == ESPERAS.len() || estado.lock().unwrap().fase != Fase::Conectado {
                    log::info!("envío {}: sin conexión, queda en cola", t.id);
                    return false;
                }
            }
            Err(Fallo::Pasajero(e)) if intento < ESPERAS.len() => {
                log::warn!("envío {} (intento {}): {e}", t.id, intento + 1);
                tokio::time::sleep(Duration::from_secs(ESPERAS[intento])).await;
            }
            Err(Fallo::Pasajero(e) | Fallo::Definitivo(e)) => {
                let mut g = estado.lock().unwrap();
                if let Some(m) = g.mensaje_mut(chat, &t.id) {
                    m.fallido = true;
                }
                drop(g);
                avisar(estado, format!("No se pudo enviar: {e}"));
                return true;
            }
        }
    }
    true
}

fn clasificar(estado: &Compartido, e: String) -> Fallo {
    let bajo = e.to_lowercase();
    if estado.lock().unwrap().fase != Fase::Conectado || bajo.contains("not connected") || bajo.contains("not logged in") {
        Fallo::SinRed
    } else if bajo.contains("invalid") || bajo.contains("not-authorized") || bajo.contains("forbidden") {
        Fallo::Definitivo(e)
    } else {
        Fallo::Pasajero(e)
    }
}

async fn enviar_uno(t: &Trabajo, estado: &Compartido, chat: &str) -> Result<(), Fallo> {
    let (m, temporal) = {
        let e = estado.lock().unwrap();
        // Pudo borrarse, o el chat pasar de LID a número, mientras esperaba.
        let Some(m) = e.mensaje(chat, &t.id).filter(|m| en_cola(m)) else { return Ok(()) };
        (m.clone(), e.datos.chats.get(&e.normalizar(chat)).map(|c| c.temporal).unwrap_or(0))
    };
    let mut m = m;
    if let Some(md) = m.media.as_mut().filter(|md| md.direct_path.is_empty()) {
        subir(&t.client, &t.id, md).await.map_err(|e| clasificar(estado, e))?;
        // Subido queda subido: si luego falla el envío, no se vuelve a subir.
        if let Some(x) = estado.lock().unwrap().mensaje_mut(chat, &t.id) {
            x.media = m.media.clone();
        }
    }
    let msg = construir(estado, chat, &m).map_err(Fallo::Definitivo)?;
    let jid: Jid = chat.parse().map_err(|_| Fallo::Definitivo(format!("identificador no válido: {chat}")))?;
    let id = MessageId::new(t.id.as_str()).map_err(|e| Fallo::Definitivo(e.to_string()))?;
    let mut op = SendOptions::default().with_message_id(id);
    if temporal > 0 {
        op = op.with_ephemeral_expiration(temporal);
    }
    let pedido = SendRequest::new(&jid, msg).with_options(op);
    let (tx, rx) = oneshot::channel();
    bloquear(&ESPERAN).get_or_insert_with(HashMap::new).insert(t.id.clone(), tx);
    let conexion = CONEXIONES.load(Ordering::Relaxed);
    let paciencia = if HAY_ACUSES.load(Ordering::Relaxed) { ACUSE } else { ACUSE_PRUEBA };
    let r = match tokio::time::timeout(Duration::from_secs(60), t.client.send(pedido)).await {
        Ok(Ok(_)) => match tokio::time::timeout(paciencia, rx).await {
            Ok(Ok(Some(codigo))) => Err(rechazo(&codigo)),
            Ok(_) => Ok(()),
            // No contestó. Si la conexión es la misma, se da por enviado; si se cayó, quizá no llegó.
            Err(_) if estado.lock().unwrap().fase == Fase::Conectado && CONEXIONES.load(Ordering::Relaxed) == conexion => {
                HAY_ACUSES.store(false, Ordering::Relaxed);
                Ok(())
            }
            Err(_) => Err(Fallo::SinRed),
        },
        Ok(Err(e)) => Err(clasificar(estado, e.to_string())),
        Err(_) => Err(clasificar(estado, "WhatsApp no respondió a tiempo".into())),
    };
    if let Some(m) = bloquear(&ESPERAN).as_mut() {
        m.remove(&t.id);
    }
    if r.is_ok() {
        estado.lock().unwrap().subir_envio(chat, std::slice::from_ref(&t.id), 1);
        estado::redibujar();
    }
    r
}

/// Qué hacer con un mensaje que el servidor rechazó.
fn rechazo(codigo: &str) -> Fallo {
    match codigo {
        // Problemas del propio servidor: puede salir a la siguiente.
        "500" | "503" => Fallo::Pasajero(explicar(codigo)),
        _ => Fallo::Definitivo(explicar(codigo)),
    }
}

pub fn tipo_subida(t: TipoMedia) -> MediaType {
    match t {
        TipoMedia::Imagen => MediaType::Image,
        TipoMedia::Sticker => MediaType::Sticker,
        TipoMedia::Audio | TipoMedia::NotaVoz => MediaType::Audio,
        TipoMedia::Video => MediaType::Video,
        TipoMedia::Documento => MediaType::Document,
    }
}

/// Archivo ya cifrado, en el disco, que la librería sube leyéndolo por partes. Se borra al terminar.
struct Cifrado {
    ruta: PathBuf,
    largo: u64,
}

impl UploadSource for Cifrado {
    fn len(&self) -> u64 {
        self.largo
    }

    fn reader_from(&self, desde: u64) -> std::io::Result<Box<dyn std::io::Read + Send>> {
        let mut f = std::fs::File::open(&self.ruta)?;
        std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(desde))?;
        Ok(Box::new(f))
    }
}

impl Drop for Cifrado {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.ruta);
    }
}

fn cifrar(ruta: &Path, tipo: MediaType) -> std::io::Result<(Cifrado, EncryptedMediaInfo)> {
    use std::io::{BufReader, BufWriter};
    let origen = BufReader::with_capacity(1 << 20, std::fs::File::open(ruta)?);
    let mut c = Cifrado { ruta: media::ruta_parte(ruta), largo: 0 };
    let salida = BufWriter::with_capacity(1 << 20, std::fs::File::create(&c.ruta)?);
    let datos = encrypt_media_streaming(origen, salida, tipo).map_err(std::io::Error::other)?;
    c.largo = std::fs::metadata(&c.ruta)?.len();
    Ok((c, datos))
}

/// Cifra y sube el archivo (desde la caché) y apunta sus claves.
pub async fn subir(client: &Arc<Client>, id: &str, md: &mut Media) -> Result<UploadResponse, String> {
    const PERDIDO: &str = "invalid: ya no se encuentra el archivo; adjúntalo de nuevo";
    let (ruta, tipo) = (media::ruta_cache(id, md), tipo_subida(md.tipo));
    let largo = std::fs::metadata(&ruta).map_err(|_| PERDIDO)?.len();
    let s = if largo > GRANDE {
        let (cifrado, datos) = tokio::task::spawn_blocking(move || cifrar(&ruta, tipo))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("no se pudo preparar el archivo ({e})"))?;
        client.upload_stream(cifrado, datos, tipo).await
    } else {
        let bytes = tokio::task::spawn_blocking(move || std::fs::read(ruta)).await.ok().and_then(Result::ok).ok_or(PERDIDO)?;
        client.upload(bytes, tipo, UploadOptions::default()).await
    }
    .map_err(|e| format!("no se pudo subir el archivo ({e})"))?;
    md.direct_path = s.direct_path.clone();
    md.media_key = hex(&s.media_key);
    md.file_enc_sha256 = hex(&s.file_enc_sha256);
    md.file_sha256 = hex(&s.file_sha256);
    md.file_length = s.file_length;
    Ok(s)
}

/// Arma el mensaje de WhatsApp a partir del guardado: contenido, cita y menciones.
fn construir(estado: &Compartido, chat: &str, m: &Mensaje) -> Result<wa::Message, String> {
    let e = estado.lock().unwrap();
    let mut ctx = wa::ContextInfo::default();
    let mut con_contexto = false;
    if let Some(c) = &m.cita {
        con_contexto = true;
        ctx.stanza_id = Some(c.id.clone());
        let autor = if c.de_mi || c.autor_jid.is_empty() { if c.de_mi { e.datos.yo.clone() } else { chat.to_string() } } else { c.autor_jid.clone() };
        ctx.participant = Some(autor);
        // Se cita el mensaje original de verdad (con su foto o su audio), no solo un texto.
        let original = e.mensaje(chat, &c.id).filter(|o| o.media.is_some()).and_then(|o| crate::conexion::mensaje_para_reenviar(o).ok());
        ctx.quoted_message = MessageField::some(original.unwrap_or_else(|| wa::Message::text(c.texto.clone())));
    }
    let menciones = menciones(&e, chat, &m.texto);
    if !menciones.is_empty() {
        con_contexto = true;
        ctx.mentioned_jid = menciones;
    }
    drop(e);
    if m.media.is_none() {
        if m.texto.is_empty() {
            return Err("el mensaje está vacío".into());
        }
        return Ok(if con_contexto { wa::Message::text_with_context(m.texto.clone(), ctx) } else { wa::Message::text(m.texto.clone()) });
    }
    let mut w = crate::conexion::mensaje_para_reenviar(m)?;
    if con_contexto {
        poner_contexto(&mut w, ctx);
    }
    Ok(w)
}

fn poner_contexto(w: &mut wa::Message, ctx: wa::ContextInfo) {
    let ctx = MessageField::some(ctx);
    if let Some(x) = w.image_message.as_option_mut() {
        x.context_info = ctx;
    } else if let Some(x) = w.video_message.as_option_mut() {
        x.context_info = ctx;
    } else if let Some(x) = w.audio_message.as_option_mut() {
        x.context_info = ctx;
    } else if let Some(x) = w.document_message.as_option_mut() {
        x.context_info = ctx;
    } else if let Some(x) = w.sticker_message.as_option_mut() {
        x.context_info = ctx;
    }
}

/// jids de las menciones `@número` de un texto. Solo en grupos y solo de sus participantes.
fn menciones(e: &Estado, chat: &str, texto: &str) -> Vec<String> {
    let Some(g) = e.info_grupos.get(chat).filter(|_| texto.contains('@')) else { return Vec::new() };
    let mut v = Vec::new();
    for t in texto.split('@').skip(1) {
        let n: String = t.chars().take_while(char::is_ascii_digit).collect();
        if n.len() < 5 {
            continue;
        }
        if let Some((j, _)) = g.participantes.iter().find(|(j, _)| j.split('@').next() == Some(n.as_str())) {
            if !v.contains(j) {
                v.push(j.clone());
            }
        }
    }
    v
}

// ---------------------------------------------------------------------------
// Preparar archivos (sin red)
// ---------------------------------------------------------------------------

/// Deja el archivo listo en la caché. Devuelve sus datos (sin subir) y el comentario.
pub fn preparar(id: &str, c: Contenido) -> Result<(Media, String), String> {
    let nombre = |r: &Path| r.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "archivo".into());
    // Copia el original a la caché sin cargarlo en memoria y dice cuánto ocupa.
    let copiar = |r: &Path, md: &mut Media| -> Result<(), String> {
        medir(r)?;
        md.file_length = std::fs::copy(r, media::ruta_cache(id, md)).map_err(|e| format!("No se pudo leer {}: {e}", nombre(r)))?;
        Ok(())
    };
    match c {
        Contenido::Texto(_) => Err("no es un archivo".into()),
        Contenido::Archivo { ruta, como_documento, texto } => {
            let mime = media::tipo_mime(&ruta);
            let es_foto = !como_documento && mime.starts_with("image/") && mime != "image/gif" && medir(&ruta)? <= FOTO_MAXIMA;
            let foto = if es_foto { std::fs::read(&ruta).ok().and_then(|b| media::foto_para_enviar(&b)) } else { None };
            let md = match foto {
                Some(f) => {
                    let mut md = Media { ancho: f.ancho, alto: f.alto, ..vacia(TipoMedia::Imagen, "image/jpeg", nombre(&ruta)) };
                    guardar(id, &md, &f.jpeg)?;
                    md.miniatura = std::fs::write(estado::ruta_miniatura(id), &f.miniatura).is_ok();
                    md.file_length = f.jpeg.len() as u64;
                    md
                }
                None => {
                    let mut md = vacia(TipoMedia::Documento, mime, nombre(&ruta));
                    copiar(&ruta, &mut md)?;
                    md
                }
            };
            Ok((md, texto))
        }
        Contenido::Video { ruta, texto } => {
            medir(&ruta)?;
            let v = media::examinar_video(&ruta);
            let mut md = Media { segundos: v.segundos, ancho: v.ancho, alto: v.alto, ..vacia(TipoMedia::Video, crate::adjuntos::mime_video(&ruta), nombre(&ruta)) };
            copiar(&ruta, &mut md)?;
            if !v.miniatura.is_empty() {
                md.miniatura = std::fs::write(estado::ruta_miniatura(id), &v.miniatura).is_ok();
            }
            Ok((md, texto))
        }
        Contenido::Audio { ruta } => {
            let mut md = Media { segundos: media::duracion(&ruta), ..vacia(TipoMedia::Audio, crate::adjuntos::mime_audio(&ruta), nombre(&ruta)) };
            copiar(&ruta, &mut md)?;
            Ok((md, String::new()))
        }
        Contenido::NotaVoz { ruta, segundos, ondas } => {
            let mut md = Media { segundos, ondas, ..vacia(TipoMedia::NotaVoz, "audio/ogg; codecs=opus", "nota de voz.ogg".into()) };
            copiar(&ruta, &mut md)?;
            let _ = std::fs::remove_file(&ruta);
            Ok((md, String::new()))
        }
        Contenido::Sticker { ruta } => {
            let webp = crate::adjuntos::imagen_a_sticker(&ruta)?;
            let mut md = Media { ancho: 512, alto: 512, ..vacia(TipoMedia::Sticker, "image/webp", "sticker.webp".into()) };
            guardar(id, &md, &webp)?;
            md.file_length = webp.len() as u64;
            Ok((md, String::new()))
        }
    }
}

/// Tamaño del archivo, si WhatsApp lo admite.
fn medir(ruta: &Path) -> Result<u64, String> {
    let n = ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let m = std::fs::metadata(ruta).map_err(|e| format!("No se pudo leer {n}: {e}"))?;
    match m.len() {
        _ if m.is_dir() => Err(format!("«{n}» es una carpeta. Comprímela en un .zip para enviarla.")),
        0 => Err(format!("«{n}» está vacío")),
        t if t > MAXIMO => Err(format!("«{n}» pesa más de 2 GB, el máximo de WhatsApp")),
        t => Ok(t),
    }
}

fn vacia(tipo: TipoMedia, mime: &str, nombre: String) -> Media {
    Media { mimetype: mime.into(), nombre, ..Media::vacia(tipo) }
}

fn guardar(id: &str, md: &Media, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(media::ruta_cache(id, md), bytes).map_err(|e| format!("No se pudo preparar el archivo: {e}"))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::estado::{Candado, Chat, Datos, InfoGrupo};

    const YO: &str = "573000000000@s.whatsapp.net";
    const GRUPO: &str = "1203@g.us";

    fn estado() -> Compartido {
        let mut d = Datos { yo: YO.into(), ..Default::default() };
        d.chats.insert(GRUPO.into(), Chat { id: GRUPO.into(), temporal: 86_400, ..Default::default() });
        let mut e = Estado::nuevo(d);
        e.info_grupos.insert(GRUPO.into(), InfoGrupo { participantes: vec![(YO.into(), true), ("573001112233@s.whatsapp.net".into(), false)], ..Default::default() });
        Arc::new(Candado::new(e))
    }

    fn carpeta(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wa-envios-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn los_grandes_se_cifran_por_partes() {
        use sha2::Digest;
        let dir = carpeta("cifrar");
        let claro: Vec<u8> = (0..3_000_001u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(dir.join("video.mp4"), &claro).unwrap();
        let (c, datos) = cifrar(&dir.join("video.mp4"), MediaType::Video).unwrap();
        let cifrado = std::fs::read(&c.ruta).unwrap();
        assert_eq!(c.len() as usize, whatsapp_rust::wacore::upload::encrypted_len(claro.len()));
        assert_eq!(datos.file_length as usize, claro.len());
        assert_eq!(datos.file_sha256[..], sha2::Sha256::digest(&claro)[..]);
        assert_eq!(datos.file_enc_sha256[..], sha2::Sha256::digest(&cifrado)[..]);
        // Retomar una subida cortada: se lee desde donde iba.
        let mut resto = Vec::new();
        std::io::Read::read_to_end(&mut c.reader_from(2_000_000).unwrap(), &mut resto).unwrap();
        assert_eq!(resto, cifrado[2_000_000..]);
        let temporal = c.ruta.clone();
        drop(c);
        assert!(!temporal.exists(), "el cifrado temporal se borra");
        assert!(dir.join("video.mp4").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn lo_que_no_se_puede_enviar_lo_dice() {
        let dir = carpeta("medir");
        std::fs::write(dir.join("vacio.txt"), b"").unwrap();
        std::fs::write(dir.join("bien.txt"), b"hola").unwrap();
        // Archivo "hueco": dice que pesa 3 GB sin ocupar el disco.
        std::fs::File::create(dir.join("enorme.iso")).unwrap().set_len(3_000_000_000).unwrap();
        assert_eq!(medir(&dir.join("bien.txt")), Ok(4));
        assert!(medir(&dir.join("vacio.txt")).unwrap_err().contains("vacío"));
        assert!(medir(&dir.join("enorme.iso")).unwrap_err().contains("2 GB"));
        assert!(medir(&dir).unwrap_err().contains(".zip"));
        assert!(medir(&dir.join("no existe")).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn solo_lo_mio_sin_enviar_esta_en_cola() {
        let m = Mensaje { id: "A".into(), de_mi: true, ..Default::default() };
        assert!(en_cola(&m));
        for no in [
            Mensaje { envio: 1, ..m.clone() },
            Mensaje { fallido: true, ..m.clone() },
            Mensaje { eliminado: true, ..m.clone() },
            Mensaje { de_mi: false, ..m.clone() },
            Mensaje { id: "local-1".into(), ..m.clone() },
        ] {
            assert!(!en_cola(&no));
        }
    }

    #[test]
    fn el_texto_lleva_cita_y_menciones() {
        let e = estado();
        poner_en_chat(&e, GRUPO, "ID1", "hola @573001112233 y @999999999".into(), None, None);
        let mut m = e.lock().unwrap().mensaje(GRUPO, "ID1").unwrap().clone();
        assert!(m.expira > m.ts, "chat temporal: el mensaje caduca");
        let w = construir(&e, GRUPO, &m).unwrap();
        let ctx = w.extended_text_message.as_option().unwrap().context_info.as_option().unwrap();
        assert_eq!(ctx.mentioned_jid, ["573001112233@s.whatsapp.net"], "solo participantes del grupo");
        m.texto = "sin nada".into();
        assert_eq!(construir(&e, GRUPO, &m).unwrap().conversation.as_deref(), Some("sin nada"));
        m.cita = Some(Cita { id: "X".into(), autor_jid: String::new(), de_mi: true, texto: "original".into(), media: None });
        let w = construir(&e, GRUPO, &m).unwrap();
        let ctx = w.extended_text_message.as_option().unwrap().context_info.as_option().unwrap();
        assert_eq!((ctx.stanza_id.as_deref(), ctx.participant.as_deref()), (Some("X"), Some(YO)));
    }

    #[test]
    fn los_archivos_de_un_chat_se_preparan_en_orden() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let hechos: Arc<Mutex<Vec<&str>>> = Default::default();
        rt.block_on(async {
            for (chat, nombre, ms) in [("prueba-1", "video", 120), ("prueba-1", "foto", 0), ("prueba-2", "otro chat", 0), ("prueba-1", "documento", 0)] {
                let h = hechos.clone();
                en_orden(chat, Box::new(move || {
                    std::thread::sleep(Duration::from_millis(ms));
                    bloquear(&h).push(nombre);
                }));
            }
        });
        // Lo mismo que hace la app al cerrarse: esperar a que acaben.
        terminar_de_preparar();
        assert_eq!(*bloquear(&hechos), ["otro chat", "video", "foto", "documento"], "cada chat en su orden y sin frenar a los demás");
    }

    #[test]
    fn al_reconectar_solo_sale_lo_que_estaba_pendiente() {
        let e = estado();
        let mut e = e.lock().unwrap();
        let ahora = 1_800_000_000;
        let mio = |id: &str, ts: i64, envio: u8| Mensaje { id: id.into(), de_mi: true, texto: id.into(), ts, envio, ..Default::default() };
        e.agregar(GRUPO, mio("segundo", ahora - 5, 0), false);
        e.agregar("1@s.whatsapp.net", mio("primero", ahora - 60, 0), false);
        e.agregar(GRUPO, mio("ya enviado", ahora - 3, 1), false);
        e.agregar(GRUPO, mio("de anteayer", ahora - 2 * CADUCA, 0), false);
        e.agregar(GRUPO, Mensaje { id: "de otro".into(), ts: ahora, ..Default::default() }, false);
        // Lo publicado en un canal o en estados no se vuelve a publicar, pase lo que pase.
        e.agregar("5@newsletter", mio("canal", ahora, 0), false);
        e.agregar("status@broadcast", mio("estado", ahora, 0), false);
        let (v, caducados) = pendientes(&e, ahora);
        assert_eq!(v.iter().map(|p| p.2.as_str()).collect::<Vec<_>>(), ["primero", "segundo"]);
        assert_eq!(caducados, [(GRUPO.to_string(), "de anteayer".to_string())]);
    }

    #[test]
    fn un_rechazo_del_servidor_se_ve() {
        let e = estado();
        poner_en_chat(&e, GRUPO, "RECH1", "hola".into(), None, None);
        // Aceptado: sin código no cambia nada.
        acuse(&e, "RECH1", None, true);
        assert!(!e.lock().unwrap().mensaje(GRUPO, "RECH1").unwrap().fallido);
        acuse(&e, "RECH1", Some("479"), true);
        assert!(e.lock().unwrap().mensaje(GRUPO, "RECH1").unwrap().fallido);
        assert!(e.lock().unwrap().aviso.as_deref().unwrap().contains("479"));
        // El rechazo llegó antes de que el mensaje estuviera en el chat.
        assert!(!rechazado("RECH2"));
        acuse(&e, "otra cosa", Some("500"), false);
        assert!(!rechazado("otra cosa"));
        acuse(&e, "RECH2", Some("400"), true);
        assert!(rechazado("RECH2"));
        // Si alguien lo espera (la cola), se le pasa a él y no se avisa dos veces.
        let (tx, mut rx) = oneshot::channel();
        bloquear(&ESPERAN).get_or_insert_with(HashMap::new).insert("RECH3".into(), tx);
        acuse(&e, "RECH3", Some("503"), true);
        assert_eq!(rx.try_recv().unwrap().as_deref(), Some("503"));
        assert!(matches!(rechazo("503"), Fallo::Pasajero(_)));
        assert!(matches!(rechazo("479"), Fallo::Definitivo(_)));
    }

    #[test]
    fn reintentar_un_evento_lo_crea_de_nuevo() {
        let ev = crate::eventos::Evento { nombre: "Paseo".into(), inicio: 1_800_000_000, ubicacion: Some("Guatapé".into()), ..Default::default() };
        let m = Mensaje { id: "E".into(), de_mi: true, evento: Some(ev), ..Default::default() };
        let Some(Comando::CrearEvento { chat, params }) = rehacer(GRUPO, &m) else { panic!("debía crear el evento") };
        assert_eq!((chat.as_str(), params.nombre.as_str(), params.inicio, params.ubicacion.as_str()), (GRUPO, "Paseo", 1_800_000_000, "Guatapé"));
        let x = crate::encuestas::Encuesta { pregunta: "¿Hora?".into(), opciones: vec!["6".into(), "7".into()], ..Default::default() };
        let m = Mensaje { encuesta: Some(x), ..Default::default() };
        assert!(matches!(rehacer(GRUPO, &m), Some(Comando::CrearEncuesta { opciones, multiple: false, .. }) if opciones.len() == 2));
        assert!(rehacer(GRUPO, &Mensaje { texto: "hola".into(), ..Default::default() }).is_none());
    }

    #[test]
    fn sin_conexion_no_se_marca_como_fallido() {
        let e = estado();
        assert!(matches!(clasificar(&e, "lo que sea".into()), Fallo::SinRed));
        e.lock().unwrap().fase = Fase::Conectado;
        assert!(matches!(clasificar(&e, "client is not connected".into()), Fallo::SinRed));
        assert!(matches!(clasificar(&e, "http 500".into()), Fallo::Pasajero(_)));
        assert!(matches!(clasificar(&e, "invalid send request".into()), Fallo::Definitivo(_)));
    }
}
