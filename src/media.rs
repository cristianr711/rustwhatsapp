//! Fotos, stickers, audios, videos, documentos y fotos de perfil.
//! Descarga + descifrado con whatsapp-rust, decodificación 100% Rust
//! (`image` para JPEG/PNG/WebP, `opus-pure` para notas de voz).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use whatsapp_rust::download::{DownloadLimits, Downloadable, MediaType};
use whatsapp_rust::prelude::*;
use whatsapp_rust::{ProfilePictureLookup, ProfilePictureRequest, ProfilePictureTarget, ProfilePictureType};

use crate::estado::{self, Media, TipoMedia};

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .filter_map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok())
        .collect()
}

fn opt_hex(b: &Option<Vec<u8>>) -> String {
    b.as_deref().map(hex).unwrap_or_default()
}

fn guardar_miniatura(id: &str, bytes: &Option<Vec<u8>>) -> bool {
    if id.is_empty() {
        return false;
    }
    match bytes.as_deref() {
        Some(b) if !b.is_empty() => std::fs::write(estado::ruta_miniatura(id), b).is_ok(),
        _ => false,
    }
}

/// Vista previa del enlace de un mensaje de texto (si WhatsApp la generó).
pub fn extraer_enlace(id: &str, msg: &wa::Message) -> Option<estado::Enlace> {
    let x = msg.get_base_message().extended_text_message.as_option()?;
    let url = x.matched_text.clone().unwrap_or_default();
    let titulo = x.title.clone().unwrap_or_default();
    let descripcion = x.description.clone().unwrap_or_default();
    if url.is_empty() || (titulo.is_empty() && descripcion.is_empty() && x.jpeg_thumbnail.is_none()) {
        return None;
    }
    use wa::message::extended_text_message::PreviewType;
    let video = matches!(x.preview_type, Some(PreviewType::VIDEO));
    Some(estado::Enlace {
        url,
        titulo,
        descripcion,
        video,
        miniatura: guardar_miniatura(id, &x.jpeg_thumbnail),
        ancho: x.thumbnail_width.unwrap_or(0),
        alto: x.thumbnail_height.unwrap_or(0),
        hq: match (&x.thumbnail_direct_path, &x.media_key, &x.thumbnail_sha256, &x.thumbnail_enc_sha256) {
            (Some(dp), Some(mk), Some(sha), Some(enc)) => Some(Media {
                direct_path: dp.clone(),
                media_key: hex(mk),
                file_enc_sha256: hex(enc),
                file_sha256: hex(sha),
                mimetype: "image/jpeg".into(),
                ancho: x.thumbnail_width.unwrap_or(0),
                alto: x.thumbnail_height.unwrap_or(0),
                miniatura_enlace: true,
                ..Media::vacia(TipoMedia::Imagen)
            }),
            _ => None,
        },
    })
}

/// Saca texto y media de un mensaje. `None` = no se muestra (reacciones, control…).
pub fn extraer(id: &str, msg: &wa::Message) -> Option<(String, Option<Media>)> {
    let m = msg.get_base_message();
    if let Some(t) = m.text_content() {
        return Some((t.to_string(), None));
    }
    macro_rules! base {
        ($x:expr, $tipo:expr) => {
            Media {
                direct_path: $x.direct_path.clone().unwrap_or_default(),
                media_key: opt_hex(&$x.media_key),
                file_enc_sha256: opt_hex(&$x.file_enc_sha256),
                file_sha256: opt_hex(&$x.file_sha256),
                file_length: $x.file_length.unwrap_or(0),
                mimetype: $x.mimetype.clone().unwrap_or_default(),
                ..Media::vacia($tipo)
            }
        };
    }
    if let Some(x) = m.image_message.as_option() {
        let mut me = base!(x, TipoMedia::Imagen);
        me.ancho = x.width.unwrap_or(0);
        me.alto = x.height.unwrap_or(0);
        me.miniatura = guardar_miniatura(id, &x.jpeg_thumbnail);
        return Some((x.caption.clone().unwrap_or_default(), Some(me)));
    }
    if let Some(x) = m.sticker_message.as_option() {
        let mut me = base!(x, TipoMedia::Sticker);
        me.ancho = x.width.unwrap_or(0);
        me.alto = x.height.unwrap_or(0);
        me.animado = x.is_animated.unwrap_or(false);
        // Sticker con sonido: el audio viaja dentro del propio sticker.
        let audio = match &x.audio {
            Some(wa::message::sticker_message::Audio::AudioMessage(a)) => Some(&**a),
            _ => m.audio_message.as_option(),
        };
        if let Some(a) = audio {
            let mut au = base!(a, TipoMedia::Audio);
            au.segundos = a.seconds.unwrap_or(0);
            me.sonido = Some(Box::new(au));
        } else if es_sticker_con_audio(msg) {
            log::info!("Sticker con audio sin audio: {id}");
        }
        return Some((String::new(), Some(me)));
    }
    if let Some(x) = m.audio_message.as_option() {
        let tipo = if x.ptt.unwrap_or(false) { TipoMedia::NotaVoz } else { TipoMedia::Audio };
        let mut me = base!(x, tipo);
        me.segundos = x.seconds.unwrap_or(0);
        me.ondas = x.waveform.clone().unwrap_or_default();
        return Some((String::new(), Some(me)));
    }
    if let Some(x) = m.video_message.as_option() {
        let mut me = base!(x, TipoMedia::Video);
        me.ancho = x.width.unwrap_or(0);
        me.alto = x.height.unwrap_or(0);
        me.segundos = x.seconds.unwrap_or(0);
        me.miniatura = guardar_miniatura(id, &x.jpeg_thumbnail);
        return Some((x.caption.clone().unwrap_or_default(), Some(me)));
    }
    if let Some(x) = m.document_message.as_option() {
        let mut me = base!(x, TipoMedia::Documento);
        me.nombre = x
            .file_name
            .clone()
            .or_else(|| x.title.clone())
            .unwrap_or_else(|| "documento".into());
        me.miniatura = guardar_miniatura(id, &x.jpeg_thumbnail);
        return Some((x.caption.clone().unwrap_or_default(), Some(me)));
    }
    if let Some(l) = m.location_message.as_option() {
        return Some((texto_ubicacion("📍", l.name.as_deref(), l.address.as_deref(), l.degrees_latitude, l.degrees_longitude), None));
    }
    if let Some(l) = m.live_location_message.as_option() {
        return Some((texto_ubicacion("📍 Ubicación en tiempo real", l.caption.as_deref(), None, l.degrees_latitude, l.degrees_longitude), None));
    }
    if let Some(c) = m.contact_message.as_option() {
        return Some((texto_contacto(c.display_name.as_deref(), c.vcard.as_deref()), None));
    }
    if let Some(l) = m.contacts_array_message.as_option() {
        let v: Vec<String> = l.contacts.iter().map(|c| texto_contacto(c.display_name.as_deref(), c.vcard.as_deref())).collect();
        return (!v.is_empty()).then(|| (v.join("\n"), None));
    }
    // Encuestas (todas las versiones): el texto es solo el resumen "📊 pregunta" (lista de
    // chats, búsqueda, citas); la burbuja se dibuja con `Mensaje.encuesta` (ui/encuesta.rs).
    for p in [&m.poll_creation_message, &m.poll_creation_message_v2, &m.poll_creation_message_v3, &m.poll_creation_message_v5] {
        if let Some(p) = p.as_option() {
            return Some((crate::encuestas::texto_corto(p.name.as_deref().unwrap_or("")), None));
        }
    }
    // Los votos (`poll_update_message`) no son mensajes visibles: los atiende encuestas.rs.
    if m.poll_update_message.as_option().is_some() {
        return None;
    }
    if let Some(ev) = m.event_message.as_option() {
        let lugar = ev.location.as_option().and_then(|l| l.name.clone());
        return Some((texto_evento(ev.name.as_deref().unwrap_or("Evento"), ev.description.as_deref(), ev.start_time, lugar.as_deref()), None));
    }
    None
}

/// Ubicación como texto: nombre, dirección y un enlace al mapa (que se puede pulsar).
fn texto_ubicacion(icono: &str, nombre: Option<&str>, direccion: Option<&str>, lat: Option<f64>, lon: Option<f64>) -> String {
    let limpio = |t: Option<&str>| t.map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    let mut v = vec![format!("{icono} {}", limpio(nombre).unwrap_or_else(|| if icono == "📍" { "Ubicación".into() } else { String::new() })).trim().to_string()];
    v.extend(limpio(direccion));
    if let (Some(la), Some(lo)) = (lat, lon) {
        v.push(format!("https://www.google.com/maps?q={la:.6},{lo:.6}"));
    }
    v.join("\n")
}

/// Contacto compartido como texto: nombre y teléfonos (al pulsarlos se abre su chat).
fn texto_contacto(nombre: Option<&str>, vcard: Option<&str>) -> String {
    let mut t = format!("👤 {}", nombre.map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Contacto"));
    for linea in vcard.unwrap_or("").lines() {
        let Some((clave, valor)) = linea.split_once(':') else { continue };
        if !clave.to_ascii_uppercase().contains("TEL") {
            continue;
        }
        // "waid=573001234567" es el número de WhatsApp; si no está, vale lo escrito.
        let waid = clave.split(';').find_map(|p| p.strip_prefix("waid="));
        let numero: String = waid.unwrap_or(valor).chars().filter(char::is_ascii_digit).collect();
        if numero.len() >= 7 {
            let bonito = if waid.is_some() || valor.trim().starts_with('+') { estado::formatear_numero(&numero) } else { valor.trim().to_string() };
            t.push_str(&format!("\n{bonito}"));
        }
    }
    t
}

/// Texto con que se muestra un evento en el chat.
pub fn texto_evento(nombre: &str, descripcion: Option<&str>, inicio: Option<i64>, lugar: Option<&str>) -> String {
    let mut t = format!("📅 Evento: {nombre}");
    if let Some(i) = inicio.and_then(|i| chrono::DateTime::from_timestamp(i, 0)) {
        let local = i.with_timezone(&chrono::Local);
        t.push_str(&format!("\n🕒 {}", local.format("%d/%m/%Y %H:%M")));
    }
    if let Some(l) = lugar.filter(|l| !l.trim().is_empty()) {
        t.push_str(&format!("\n📍 {l}"));
    }
    if let Some(d) = descripcion.filter(|d| !d.trim().is_empty()) {
        t.push_str(&format!("\n{d}"));
    }
    t
}

/// Extensión de archivo para guardar en caché.
fn extension(m: &Media) -> &'static str {
    match m.tipo {
        TipoMedia::Imagen => "jpg",
        TipoMedia::Sticker => "webp",
        TipoMedia::NotaVoz => "ogg",
        TipoMedia::Audio => {
            if m.mimetype.contains("ogg") { "ogg" } else if m.mimetype.contains("mpeg") { "mp3" } else { "m4a" }
        }
        TipoMedia::Video => "mp4",
        TipoMedia::Documento => "bin",
    }
}

/// Dónde está (o estará) un archivo en la caché. El mismo archivo mandado muchas veces (stickers,
/// reenviados) se guarda una sola vez, por su huella; los de versiones anteriores siguen por id.
pub fn ruta_cache(id: &str, m: &Media) -> PathBuf {
    let dir = estado::dir_cache("media");
    let por_id = dir.join(format!("{}.{}", estado::seguro(id), extension(m)));
    if m.file_sha256.len() != 64 || por_id.exists() {
        return por_id;
    }
    dir.join(format!("{}.{}", estado::seguro(&m.file_sha256), extension(m)))
}

/// Descargas de fotos a la vez (abrir un chat con muchas no debe llenar la memoria).
pub static DESCARGAS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

/// Dónde se va escribiendo un archivo mientras baja. Cada intento usa un nombre distinto: dos descargas
/// del mismo archivo a la vez no se mezclan.
pub fn ruta_parte(ruta: &Path) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    static LIMPIAR: std::sync::Once = std::sync::Once::new();
    // Lo que quedó a medias si la última vez se cerró la app durante una descarga.
    LIMPIAR.call_once(|| {
        for f in ruta.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
            if f.path().extension().is_some_and(|e| e == "parte") {
                let _ = std::fs::remove_file(f.path());
            }
        }
    });
    let mut n = ruta.file_name().unwrap_or_default().to_os_string();
    n.push(format!(".{}.parte", N.fetch_add(1, Ordering::Relaxed)));
    ruta.with_file_name(n)
}

/// Escribe con `f` en un archivo aparte y le pone su nombre solo si terminó bien: en la caché nunca queda
/// un archivo incompleto que parezca bueno.
fn al_terminar<T>(ruta: &Path, parte: &Path, r: Result<T, String>) -> Result<(), String> {
    let r = r.and_then(|_| std::fs::rename(parte, ruta).map_err(|e| format!("no se pudo guardar el archivo: {e}")));
    if r.is_err() {
        let _ = std::fs::remove_file(parte);
    }
    r
}

/// Baja y descifra un archivo directo al disco, por partes: un video puede pesar 2 GB y no tiene por qué
/// caber en la memoria.
async fn bajar(client: &Client, que: &dyn Downloadable, ruta: &Path) -> Result<(), String> {
    let parte = ruta_parte(ruta);
    let r = match std::fs::File::create(&parte) {
        Ok(f) => client.download_to_writer(que, f, DownloadLimits::default()).await.map(drop).map_err(|e| cadena_error(&e)),
        Err(e) => Err(e.to_string()),
    };
    al_terminar(ruta, &parte, r)
}

/// Deja el archivo de un mensaje en la caché (si no estaba ya) y dice dónde.
async fn a_disco(client: &Arc<Client>, id: &str, m: &Media) -> Result<PathBuf, String> {
    let ruta = ruta_cache(id, m);
    if std::fs::metadata(&ruta).is_ok_and(|x| x.len() > 0) {
        return Ok(ruta);
    }
    if m.no_disponible {
        return Err("Este archivo ya no está disponible. Pídele a quien lo envió que lo mande otra vez.".into());
    }
    if m.direct_path.is_empty() {
        return Err("El archivo ya no está disponible".into());
    }
    if m.media_key.is_empty() {
        // Medio sin cifrar (MEDIA_KEY_DOMAIN_NON_E2EE: stickers de la tienda, stickers con
        // sonido…): se baja tal cual del CDN.
        let url = if m.direct_path.starts_with("http") {
            m.direct_path.clone()
        } else {
            format!("https://mmg.whatsapp.net{}", m.direct_path)
        };
        let (largo, destino) = (m.file_length, ruta.clone());
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let mut r = ureq::get(&url).call().map_err(|e| e.to_string())?;
            let bytes = r.body_mut().with_config().limit(64 * 1024 * 1024).read_to_vec().map_err(|e| e.to_string())?;
            if largo > 0 && bytes.len() as u64 != largo {
                return Err(format!("descarga incompleta ({} de {largo} bytes)", bytes.len()));
            }
            let parte = ruta_parte(&destino);
            let r = std::fs::write(&parte, &bytes).map_err(|e| e.to_string());
            al_terminar(&destino, &parte, r)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("No se pudo descargar: {e}"))?;
        return Ok(ruta);
    }
    if m.miniatura_enlace {
        let params = whatsapp_rust::download::DownloadParams::encrypted(
            m.direct_path.clone(),
            &unhex(&m.media_key),
            &unhex(&m.file_sha256),
            &unhex(&m.file_enc_sha256),
            m.file_length,
            MediaType::LinkThumbnail,
        )
        .map_err(|e| format!("Miniatura no válida: {e}"))?;
        bajar(client, &params, &ruta).await.map_err(|e| format!("No se pudo descargar: {e}"))?;
        return Ok(ruta);
    }
    // Algunos audios llegan cifrados con la clave de otro tipo de medio: si el MAC no cuadra,
    // probamos los demás tipos (el MAC garantiza que solo se acepta el descifrado correcto).
    let tipos: &[TipoMedia] = match m.tipo {
        TipoMedia::Audio | TipoMedia::NotaVoz => &[TipoMedia::Audio, TipoMedia::Documento, TipoMedia::Video, TipoMedia::Imagen],
        TipoMedia::Imagen => &[TipoMedia::Imagen],
        TipoMedia::Sticker => &[TipoMedia::Sticker],
        TipoMedia::Video => &[TipoMedia::Video],
        TipoMedia::Documento => &[TipoMedia::Documento],
    };
    let mut primero = None;
    for (i, t) in tipos.iter().enumerate() {
        match bajar(client, &*descargable(m, *t), &ruta).await {
            Ok(()) => {
                if i > 0 {
                    log::info!("Audio {id} descifrado como {t:?}");
                }
                return Ok(ruta);
            }
            Err(e) => {
                let clave_mala = e.contains("MAC");
                let e = primero.get_or_insert(e);
                if !clave_mala {
                    return Err(format!("No se pudo descargar: {e}"));
                }
            }
        }
    }
    Err(format!("No se pudo descargar: {}", primero.unwrap_or_default()))
}

/// Los datos que necesita la librería para bajar el archivo, cifrado con la clave del tipo `t`.
fn descargable(m: &Media, t: TipoMedia) -> Box<dyn Downloadable> {
    macro_rules! armar {
        ($t:ty) => {{
            let mut x = <$t>::default();
            x.direct_path = Some(m.direct_path.clone());
            x.media_key = Some(unhex(&m.media_key));
            x.file_enc_sha256 = Some(unhex(&m.file_enc_sha256));
            x.file_sha256 = Some(unhex(&m.file_sha256));
            x.file_length = Some(m.file_length);
            Box::new(x)
        }};
    }
    match t {
        TipoMedia::Imagen => armar!(wa::message::ImageMessage),
        TipoMedia::Sticker => armar!(wa::message::StickerMessage),
        TipoMedia::Audio | TipoMedia::NotaVoz => armar!(wa::message::AudioMessage),
        TipoMedia::Video => armar!(wa::message::VideoMessage),
        TipoMedia::Documento => armar!(wa::message::DocumentMessage),
    }
}

/// El archivo de un mensaje, en memoria (fotos, stickers y audios: lo que hay que decodificar).
pub async fn obtener(client: &Arc<Client>, estado: &estado::Compartido, id: &str, m: &Media) -> Result<Vec<u8>, String> {
    let ruta = asegurar(client, estado, id, m).await?;
    tokio::task::spawn_blocking(move || std::fs::read(ruta)).await.map_err(|e| e.to_string())?.map_err(|e| format!("No se pudo leer el archivo: {e}"))
}

/// Error con todas sus causas (para el registro).
fn cadena_error(e: &dyn std::error::Error) -> String {
    let mut t = e.to_string();
    let mut fuente = e.source();
    while let Some(f) = fuente {
        t.push_str(" ← ");
        t.push_str(&f.to_string());
        fuente = f.source();
    }
    t
}

/// Deja el archivo de un mensaje en la caché y dice dónde. Si el CDN ya lo borró (404/410) le pide al
/// teléfono que lo vuelva a subir (igual que WhatsApp Web) y reintenta con la ruta nueva.
pub async fn asegurar(
    client: &Arc<Client>,
    estado: &estado::Compartido,
    id: &str,
    m: &Media,
) -> Result<PathBuf, String> {
    let error = match a_disco(client, id, m).await {
        Ok(r) => return Ok(r),
        Err(e) => e,
    };
    if !(error.contains("404") || error.contains("410") || error.contains("rejected") || error.contains("MAC")) {
        return Err(error);
    }
    // Buscamos el mensaje para saber chat, autor y si es mío.
    let datos = {
        let e = estado.lock().unwrap();
        e.datos.chats.values().find_map(|c| {
            c.mensajes.iter().find(|x| x.id == id).map(|x| (c.id.clone(), x.autor_jid.clone(), x.de_mi))
        })
    };
    let Some((chat, autor, de_mi)) = datos else {
        log::warn!("Resubida {id}: mensaje no encontrado");
        return Err(error);
    };
    log::info!("Resubida {id}: pidiendo al teléfono (chat {chat}, de_mi {de_mi})");
    let clave = unhex(&m.media_key);
    let Ok(clave): Result<[u8; 32], _> = clave.try_into() else { return Err(error) };
    let Ok(chat_jid) = chat.parse::<Jid>() else { return Err(error) };
    let es_grupo = chat.ends_with("@g.us");
    let remitente: Option<Jid> = if es_grupo && !de_mi { autor.parse().ok() } else { None };
    let Ok(mid) = MessageId::new(id) else { return Err(error) };
    let Ok(destino) = MessageRef::new(&chat_jid, mid, remitente.as_ref(), de_mi) else { return Err(error) };
    let pedido = whatsapp_rust::MediaReuploadRequest { target: destino, media_key: &clave };
    let nueva_ruta = match client.media_reupload().request(&pedido).await {
        Ok(whatsapp_rust::MediaRetryResult::Success { direct_path, .. }) => direct_path,
        Ok(otro) => {
            log::warn!("Resubida {id}: {otro:?}");
            marcar_no_disponible(estado, &chat, id);
            return Err("El archivo ya no está disponible en el teléfono".into());
        }
        Err(e) => {
            log::warn!("Resubida {id}: error {e}");
            return Err(format!("No se pudo recuperar el archivo: {e}"));
        }
    };
    log::info!("Resubida {id}: ruta nueva recibida (igual a la vieja: {})", nueva_ruta == m.direct_path);
    // Guardamos la ruta nueva en el mensaje y reintentamos.
    {
        let mut e = estado.lock().unwrap();
        if let Some(md) = e.mensaje_mut(&chat, id).and_then(|x| x.media.as_mut()) {
            md.direct_path = nueva_ruta.clone();
        }
    }
    // La copia re-subida por el teléfono viene cifrada de nuevo (otro IV): su hash cifrado ya
    // no coincide, así que se descarga en modo "reupload" (valida con la clave y el hash plano).
    let tipos: &[MediaType] = match m.tipo {
        TipoMedia::Imagen => &[MediaType::Image],
        TipoMedia::Sticker => &[MediaType::Sticker],
        TipoMedia::Audio | TipoMedia::NotaVoz => &[MediaType::Audio, MediaType::Document, MediaType::Video, MediaType::Image],
        TipoMedia::Video => &[MediaType::Video],
        TipoMedia::Documento => &[MediaType::Document],
    };
    let mut ultimo = String::new();
    for t in tipos {
        let params = match whatsapp_rust::download::DownloadParams::reupload(
            nueva_ruta.clone(),
            &unhex(&m.media_key),
            &unhex(&m.file_sha256),
            m.file_length,
            *t,
        ) {
            Ok(p) => p,
            Err(e) => {
                ultimo = format!("{e}");
                continue;
            }
        };
        let ruta = ruta_cache(id, m);
        match bajar(client, &params, &ruta).await {
            Ok(()) => return Ok(ruta),
            Err(e) => ultimo = e,
        }
    }
    log::warn!("Resubida {id}: tampoco se pudo descargar la copia nueva: {ultimo}");
    if ultimo.contains("MAC") {
        // La clave guardada no abre ni el archivo original ni la copia nueva: no tiene arreglo.
        // Se apunta para no volver a bajarlo entero (varias veces) cada vez que se abra el chat.
        marcar_no_disponible(estado, &chat, id);
    }
    Err("Este archivo ya no está disponible. Pídele a quien lo envió que lo mande otra vez.".into())
}

fn marcar_no_disponible(estado: &estado::Compartido, chat: &str, id: &str) {
    if let Some(md) = estado.lock().unwrap().mensaje_mut(chat, id).and_then(|x| x.media.as_mut()) {
        md.no_disponible = true;
    }
}

/// ¿El mensaje (o alguno de sus envoltorios) es un "sticker con audio"?
fn es_sticker_con_audio(msg: &wa::Message) -> bool {
    let mut actual = msg;
    for _ in 0..8 {
        if actual.audio_sticker_message.is_set() {
            return true;
        }
        let siguiente = actual
            .device_sent_message
            .as_option()
            .and_then(|w| w.message.as_option())
            .or_else(|| actual.ephemeral_message.as_option().and_then(|w| w.message.as_option()));
        match siguiente {
            Some(s) => actual = s,
            None => break,
        }
    }
    false
}

/// Si los bytes son un WebP o GIF animado, devuelve sus cuadros (reducidos a `max`)
/// con la duración de cada uno en milisegundos. `None` si es una imagen fija.
pub fn decodificar_animacion(bytes: &[u8], max: u32) -> Option<Vec<(egui::ColorImage, u32)>> {
    use image::AnimationDecoder;
    let es_webp_animado = bytes.len() > 16 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
        && bytes.windows(4).take(64).any(|w| w == b"ANIM" || w == b"VP8X") && bytes.windows(4).any(|w| w == b"ANMF");
    let es_gif = bytes.starts_with(b"GIF8");
    let cuadros: Vec<image::Frame> = if es_webp_animado {
        let dec = image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
        dec.into_frames().take(300).collect::<Result<_, _>>().ok()?
    } else if es_gif {
        let dec = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).ok()?;
        dec.into_frames().take(300).collect::<Result<_, _>>().ok()?
    } else {
        return None;
    };
    if cuadros.len() < 2 {
        return None;
    }
    let salida: Vec<(egui::ColorImage, u32)> = cuadros
        .into_iter()
        .map(|f| {
            let (num, den) = f.delay().numer_denom_ms();
            let ms = if den == 0 { 100 } else { (num / den).max(20) };
            let img = image::DynamicImage::ImageRgba8(f.into_buffer());
            let img = if img.width() > max || img.height() > max { img.thumbnail(max, max) } else { img };
            let rgba = img.to_rgba8();
            (egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()), ms)
        })
        .collect();
    Some(salida)
}

/// Lo que hay que saber de un video para enviarlo.
#[derive(Debug, Default)]
pub struct Video {
    /// JPEG de 100 px como mucho.
    pub miniatura: Vec<u8>,
    /// Tamaño con el que se ve (ya girado).
    pub ancho: u32,
    pub alto: u32,
    pub segundos: u32,
}

/// Duración en segundos de un audio o video del disco (0 si no se puede saber).
pub fn duracion(ruta: &Path) -> u32 {
    // En inglés: la salida se lee como texto.
    let Ok(o) = crate::sistema::programa("gst-discoverer-1.0").env("LC_ALL", "C.UTF-8").arg(ruta).output() else { return 0 };
    let t = String::from_utf8_lossy(&o.stdout);
    let p: Vec<f64> = t.lines().find_map(|l| l.trim().strip_prefix("Duration: ")).into_iter().flat_map(|d| d.split(':')).filter_map(|x| x.parse().ok()).collect();
    if let [h, m, s] = p[..] { (h * 3600.0 + m * 60.0 + s).round() as u32 } else { 0 }
}

pub fn examinar_video(ruta: &Path) -> Video {
    let mut v = Video { segundos: duracion(ruta), ..Default::default() };
    let tmp = ruta_parte(&estado::dir_cache("media").join("cuadro"));
    // Los videos de teléfono suelen venir "acostados" con una marca de giro: `videoflip` los endereza. Si
    // no está ese complemento de GStreamer, mejor un cuadro torcido que ninguno.
    for girar in [true, false] {
        let mut c = crate::sistema::programa("gst-launch-1.0");
        c.args(["-q", "filesrc"]).arg(format!("location={}", ruta.display())).args(["!", "decodebin", "!", "videoconvert", "!"]);
        if girar {
            c.args(["videoflip", "method=automatic", "!", "videoconvert", "!"]);
        }
        c.args(["pngenc", "snapshot=true", "compression-level=1", "!", "filesink"]).arg(format!("location={}", tmp.display()));
        let _ = c.status();
        let cuadro = std::fs::read(&tmp).ok().and_then(|b| image::load_from_memory(&b).ok());
        if let Some(img) = cuadro {
            (v.ancho, v.alto) = (img.width(), img.height());
            let _ = img.thumbnail(100, 100).to_rgb8().write_to(&mut std::io::Cursor::new(&mut v.miniatura), image::ImageFormat::Jpeg);
            break;
        }
    }
    let _ = std::fs::remove_file(&tmp);
    v
}

/// Decodifica una imagen y la gira según sus metadatos (las fotos de teléfono vienen "acostadas").
fn abrir_derecha(bytes: &[u8]) -> Option<image::DynamicImage> {
    use image::ImageDecoder;
    let mut dec = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let giro = dec.orientation().ok();
    let mut img = image::DynamicImage::from_decoder(dec).ok()?;
    if let Some(g) = giro {
        img.apply_orientation(g);
    }
    Some(img)
}

/// Foto de perfil (mía o de un grupo): cuadrada de 640×640 en JPEG, como la usa WhatsApp.
pub fn foto_de_perfil(ruta: &std::path::Path) -> Result<Vec<u8>, String> {
    let datos = std::fs::read(ruta).map_err(|e| format!("no se pudo leer la imagen ({e})"))?;
    let img = abrir_derecha(&datos).ok_or("la imagen no es válida")?.resize_to_fill(640, 640, image::imageops::FilterType::Triangle);
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&img.to_rgb8()).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Foto lista para enviar.
pub struct Foto {
    pub jpeg: Vec<u8>,
    pub miniatura: Vec<u8>,
    pub ancho: u32,
    pub alto: u32,
}

/// Subir en "Calidad HD" (Ajustes > Almacenamiento). Lo pone la interfaz.
pub static SUBIDA_HD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Prepara una foto como WhatsApp: derecha, en JPEG, con el tamaño de la calidad elegida y SIN los
/// metadatos del original (dónde y con qué teléfono se tomó).
pub fn foto_para_enviar(bytes: &[u8]) -> Option<Foto> {
    let hd = SUBIDA_HD.load(std::sync::atomic::Ordering::Relaxed);
    let (max, calidad) = if hd { (4096, 92) } else { (1600, 82) };
    let img = abrir_derecha(bytes)?;
    let img = if img.width() > max || img.height() > max { img.resize(max, max, image::imageops::FilterType::Triangle) } else { img };
    // El JPEG no tiene transparencia: se pone sobre blanco (si no, saldría negro).
    let rgb = if img.color().has_alpha() {
        let capa = img.to_rgba8();
        let mut fondo = image::RgbaImage::from_pixel(capa.width(), capa.height(), image::Rgba([255, 255, 255, 255]));
        image::imageops::overlay(&mut fondo, &capa, 0, 0);
        image::DynamicImage::ImageRgba8(fondo).to_rgb8()
    } else {
        img.to_rgb8()
    };
    let (ancho, alto) = rgb.dimensions();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, calidad).encode_image(&rgb).ok()?;
    let miniatura = miniatura_jpeg(&image::DynamicImage::ImageRgb8(rgb))?;
    Some(Foto { jpeg, miniatura, ancho, alto })
}

/// Decodifica una imagen y la reduce para que su lado mayor sea `max`.
pub fn decodificar_imagen(bytes: &[u8], max: u32) -> Option<egui::ColorImage> {
    let img = abrir_derecha(bytes)?;
    let img = if img.width() > max || img.height() > max { img.thumbnail(max, max) } else { img };
    let rgba = img.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

/// Decodifica una nota de voz OGG/Opus a muestras f32 intercaladas a 48 kHz.
pub fn decodificar_opus(bytes: &[u8]) -> Result<(Vec<f32>, u16), String> {
    use opus_pure::{MAX_PACKET_SAMPLES, OggOpusReader, Trim};
    let err = |e: opus_pure::Error| format!("Audio no válido: {e}");
    let mut lector = OggOpusReader::new(std::io::Cursor::new(bytes)).map_err(err)?;
    let cabecera = lector.head().clone();
    let canales = cabecera.channel_count as usize;
    let mut dec = cabecera.decoder(48_000).map_err(err)?;
    let mut recorte = Trim::new(&cabecera, 48_000, canales).map_err(err)?;
    let mut bloque = vec![0.0f32; MAX_PACKET_SAMPLES * canales];
    let mut salida = Vec::new();
    for paquete in lector.packets() {
        let paquete = paquete.map_err(err)?;
        let n = dec.decode(&paquete.data, MAX_PACKET_SAMPLES, &mut bloque).map_err(err)?;
        salida.extend_from_slice(recorte.keep(&paquete, &bloque[..n * canales]));
    }
    Ok((salida, canales as u16))
}

/// Busca la foto de perfil (miniatura) y la guarda en caché. Ok(false) = no tiene o es privada.
pub async fn bajar_avatar(client: &Arc<Client>, jid_txt: &str) -> Result<bool, String> {
    let jid: Jid = jid_txt.parse().map_err(|_| "jid inválido".to_string())?;
    let objetivo = if jid_txt.ends_with("@g.us") {
        ProfilePictureTarget::Group(&jid)
    } else {
        ProfilePictureTarget::Contact(&jid)
    };
    let res = client
        .pictures()
        .lookup(ProfilePictureRequest::new(objetivo, ProfilePictureType::Preview))
        .await
        .map_err(|e| e.to_string())?;
    let foto = match res {
        ProfilePictureLookup::Found(f) => f,
        _ => return Ok(false),
    };
    let url = foto.url.clone();
    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let mut r = ureq::get(&url).call().map_err(|e| e.to_string())?;
        r.body_mut().read_to_vec().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    std::fs::write(estado::ruta_avatar(jid_txt), bytes).map_err(|e| e.to_string())?;
    Ok(true)
}

pub fn tipo_mime(ruta: &std::path::Path) -> &'static str {
    match ruta.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref() {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("pdf") => "application/pdf",
        Some("txt") => "text/plain",
        Some("zip") => "application/zip",
        Some("mp3") => "audio/mpeg",
        Some("ogg") | Some("opus") => "audio/ogg",
        Some("mp4") => "video/mp4",
        Some("doc") => "application/msword",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("xls") => "application/vnd.ms-excel",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("ppt") => "application/vnd.ms-powerpoint",
        Some("pptx") => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

/// Miniatura JPEG pequeña (la que WhatsApp muestra mientras descarga).
fn miniatura_jpeg(img: &image::DynamicImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.thumbnail(72, 72).to_rgb8().write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
    Some(out.into_inner())
}

/// Baja una foto (de canal) desde su ruta del CDN y la guarda como avatar.
pub async fn bajar_url(ruta: &str, jid: &str) -> Result<bool, String> {
    let url = if ruta.starts_with("http") { ruta.to_string() } else { format!("https://mmg.whatsapp.net{ruta}") };
    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let mut r = ureq::get(&url).call().map_err(|e| e.to_string())?;
        r.body_mut().read_to_vec().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    std::fs::write(estado::ruta_avatar(jid), bytes).map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_descarga_cortada_no_deja_un_archivo_a_medias() {
        let dir = std::env::temp_dir().join(format!("wa-media-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("foto.jpg");
        let (a, b) = (ruta_parte(&ruta), ruta_parte(&ruta));
        assert_ne!(a, b, "dos descargas a la vez no escriben en el mismo sitio");
        std::fs::write(&a, b"media fo").unwrap();
        assert!(al_terminar::<()>(&ruta, &a, Err("se cortó".into())).is_err());
        assert!(!a.exists() && !ruta.exists());
        std::fs::write(&b, b"foto entera").unwrap();
        al_terminar(&ruta, &b, Ok(())).unwrap();
        assert_eq!(std::fs::read(&ruta).unwrap(), b"foto entera");
        assert!(!b.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn la_foto_sale_sin_metadatos_y_con_el_tamano_justo() {
        let img = image::RgbImage::from_fn(3000, 1500, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 90]));
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 90).encode_image(&img).unwrap();
        // Bloque EXIF con orientación 6 (girar 90°) y un texto que haría de "ubicación".
        let mut tiff = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
        tiff.extend(b"GPS-SECRETO");
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend(&tiff);
        let mut con_exif = jpg[..2].to_vec();
        con_exif.extend([0xff, 0xe1]);
        con_exif.extend(((app1.len() + 2) as u16).to_be_bytes());
        con_exif.extend(&app1);
        con_exif.extend(&jpg[2..]);
        let f = foto_para_enviar(&con_exif).unwrap();
        assert_eq!((f.ancho, f.alto), (800, 1600), "girada y reducida a 1600");
        assert!(!f.jpeg.windows(11).any(|w| w == b"GPS-SECRETO"));
        assert!(f.miniatura.len() < 8000 && !f.miniatura.is_empty());
        assert!(foto_para_enviar(b"no es una imagen").is_none());
    }

    #[test]
    fn contactos_y_ubicaciones_utiles() {
        let v = "BEGIN:VCARD\nFN:Ana\nTEL;type=CELL;waid=573001112233:+57 300 1112233\nTEL:123\nEND:VCARD";
        assert_eq!(texto_contacto(Some("Ana"), Some(v)), "👤 Ana\n+57 300 1112233");
        assert_eq!(texto_contacto(None, None), "👤 Contacto");
        assert_eq!(texto_ubicacion("📍", Some("Casa"), None, Some(6.25), Some(-75.5)), "📍 Casa\nhttps://www.google.com/maps?q=6.250000,-75.500000");
    }
}
