//! Envíos del menú de adjuntar que no son foto ni documento: video, audio, sticker, contacto,
//! encuesta y evento. (Foto y documento siguen en `media::enviar_archivo`.)

use std::path::Path;
use std::sync::Arc;

use whatsapp_rust::UploadOptions;
use whatsapp_rust::download::MediaType;
use whatsapp_rust::prelude::*;

use crate::estado::{self, Media, TipoMedia};
use crate::media::{hex, ruta_cache};

fn jid_de(chat: &str) -> Result<Jid, String> {
    chat.parse().map_err(|_| "chat inválido".to_string())
}

/// `Media` para mostrar en el chat lo que acabo de enviar.
fn media_subida(tipo: TipoMedia, s: &whatsapp_rust::upload::UploadResponse, mime: &str, nombre: &str) -> Media {
    Media {
        tipo,
        direct_path: s.direct_path.clone(),
        media_key: hex(&s.media_key),
        file_enc_sha256: hex(&s.file_enc_sha256),
        file_sha256: hex(&s.file_sha256),
        file_length: s.file_length,
        mimetype: mime.to_string(),
        ancho: 0,
        alto: 0,
        segundos: 0,
        nombre: nombre.to_string(),
        miniatura: false,
        animado: false,
        sonido: None,
        miniatura_enlace: false,
    }
}

fn mime_video(ruta: &Path) -> &'static str {
    match ruta.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("mkv") => "video/x-matroska",
        Some("3gp") => "video/3gpp",
        _ => "video/mp4",
    }
}

fn mime_audio(ruta: &Path) -> &'static str {
    match ruta.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("mp3") => "audio/mpeg",
        Some("ogg") | Some("opus") => "audio/ogg; codecs=opus",
        Some("wav") => "audio/wav",
        Some("aac") => "audio/aac",
        Some("flac") => "audio/flac",
        _ => "audio/mp4",
    }
}

pub fn es_video(ruta: &Path) -> bool {
    matches!(
        ruta.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("mp4" | "mov" | "m4v" | "3gp" | "webm" | "mkv")
    )
}

/// Video (como en WhatsApp: se reproduce en el chat, con miniatura y duración).
pub async fn enviar_video(client: &Arc<Client>, chat: &str, ruta: &Path, texto: &str) -> Result<(String, Media), String> {
    let jid = jid_de(chat)?;
    let bytes = std::fs::read(ruta).map_err(|e| format!("No se pudo leer el video: {e}"))?;
    let mime = mime_video(ruta);
    let r2 = ruta.to_path_buf();
    let (miniatura, segundos) = tokio::task::spawn_blocking(move || crate::media::miniatura_y_duracion(&r2, true))
        .await
        .map_err(|e| e.to_string())?;
    let s = client.upload(bytes.clone(), MediaType::Video, UploadOptions::default()).await.map_err(|e| format!("No se pudo subir: {e}"))?;
    let mut x = wa::message::VideoMessage::default();
    x.url = Some(s.url.clone());
    x.direct_path = Some(s.direct_path.clone());
    x.media_key = Some(s.media_key.to_vec());
    x.file_enc_sha256 = Some(s.file_enc_sha256.to_vec());
    x.file_sha256 = Some(s.file_sha256.to_vec());
    x.file_length = Some(s.file_length);
    x.media_key_timestamp = Some(s.media_key_timestamp);
    x.mimetype = Some(mime.to_string());
    x.seconds = Some(segundos);
    if !miniatura.is_empty() {
        x.jpeg_thumbnail = Some(miniatura.clone());
    }
    if !texto.is_empty() {
        x.caption = Some(texto.to_string());
    }
    let mut msg = wa::Message::default();
    msg.video_message = MessageField::some(x);
    let r = client.send_message(jid, msg).await.map_err(|e| format!("No se pudo enviar: {e}"))?;
    let id = r.message_id.to_string();
    let mut m = media_subida(TipoMedia::Video, &s, mime, &ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    m.segundos = segundos;
    let _ = std::fs::write(ruta_cache(&id, &m), &bytes);
    if !miniatura.is_empty() {
        m.miniatura = std::fs::write(estado::ruta_miniatura(&id), &miniatura).is_ok();
    }
    Ok((id, m))
}

/// Audio (archivo de música/grabación; no es nota de voz).
pub async fn enviar_audio(client: &Arc<Client>, chat: &str, ruta: &Path) -> Result<(String, Media), String> {
    let jid = jid_de(chat)?;
    let bytes = std::fs::read(ruta).map_err(|e| format!("No se pudo leer el audio: {e}"))?;
    let mime = mime_audio(ruta);
    // Duración con gst-discoverer (si está).
    let r2 = ruta.to_path_buf();
    let (_, segundos) = tokio::task::spawn_blocking(move || crate::media::miniatura_y_duracion(&r2, true))
        .await
        .unwrap_or((Vec::new(), 0));
    let s = client.upload(bytes.clone(), MediaType::Audio, UploadOptions::default()).await.map_err(|e| format!("No se pudo subir: {e}"))?;
    let mut x = wa::message::AudioMessage::default();
    x.url = Some(s.url.clone());
    x.direct_path = Some(s.direct_path.clone());
    x.media_key = Some(s.media_key.to_vec());
    x.file_enc_sha256 = Some(s.file_enc_sha256.to_vec());
    x.file_sha256 = Some(s.file_sha256.to_vec());
    x.file_length = Some(s.file_length);
    x.media_key_timestamp = Some(s.media_key_timestamp);
    x.mimetype = Some(mime.to_string());
    x.seconds = Some(segundos);
    x.ptt = Some(false);
    let mut msg = wa::Message::default();
    msg.audio_message = MessageField::some(x);
    let r = client.send_message(jid, msg).await.map_err(|e| format!("No se pudo enviar: {e}"))?;
    let id = r.message_id.to_string();
    let mut m = media_subida(TipoMedia::Audio, &s, mime, &ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    m.segundos = segundos;
    let _ = std::fs::write(ruta_cache(&id, &m), &bytes);
    Ok((id, m))
}

/// Convierte una imagen en sticker de WhatsApp: WebP 512x512 (ajustada, fondo transparente).
pub fn imagen_a_sticker(ruta: &Path) -> Result<Vec<u8>, String> {
    let img = image::open(ruta).map_err(|e| format!("No se pudo abrir la imagen: {e}"))?;
    let chica = img.resize(512, 512, image::imageops::FilterType::Lanczos3).to_rgba8();
    let mut lienzo = image::RgbaImage::from_pixel(512, 512, image::Rgba([0, 0, 0, 0]));
    let x = (512 - chica.width()) / 2;
    let y = (512 - chica.height()) / 2;
    image::imageops::overlay(&mut lienzo, &chica, x as i64, y as i64);
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(lienzo)
        .write_to(&mut out, image::ImageFormat::WebP)
        .map_err(|e| format!("No se pudo crear el sticker: {e}"))?;
    Ok(out.into_inner())
}

/// Sticker hecho con una imagen.
pub async fn enviar_sticker(client: &Arc<Client>, chat: &str, ruta: &Path) -> Result<(String, Media), String> {
    let jid = jid_de(chat)?;
    let r2 = ruta.to_path_buf();
    let webp = tokio::task::spawn_blocking(move || imagen_a_sticker(&r2)).await.map_err(|e| e.to_string())??;
    let s = client.upload(webp.clone(), MediaType::Sticker, UploadOptions::default()).await.map_err(|e| format!("No se pudo subir: {e}"))?;
    let mut x = wa::message::StickerMessage::default();
    x.url = Some(s.url.clone());
    x.direct_path = Some(s.direct_path.clone());
    x.media_key = Some(s.media_key.to_vec());
    x.file_enc_sha256 = Some(s.file_enc_sha256.to_vec());
    x.file_sha256 = Some(s.file_sha256.to_vec());
    x.file_length = Some(s.file_length);
    x.media_key_timestamp = Some(s.media_key_timestamp);
    x.mimetype = Some("image/webp".into());
    x.width = Some(512);
    x.height = Some(512);
    let mut msg = wa::Message::default();
    msg.sticker_message = MessageField::some(x);
    let r = client.send_message(jid, msg).await.map_err(|e| format!("No se pudo enviar: {e}"))?;
    let id = r.message_id.to_string();
    let mut m = media_subida(TipoMedia::Sticker, &s, "image/webp", "sticker.webp");
    m.ancho = 512;
    m.alto = 512;
    let _ = std::fs::write(ruta_cache(&id, &m), &webp);
    Ok((id, m))
}

/// Tarjeta de contacto (vCard). `numero` en formato internacional sin "+", p. ej. 573001234567.
pub async fn enviar_contacto(client: &Arc<Client>, chat: &str, nombre: &str, numero: &str) -> Result<String, String> {
    let jid = jid_de(chat)?;
    let numero: String = numero.chars().filter(|c| c.is_ascii_digit()).collect();
    let bonito = estado::formatear_numero(&numero);
    let vcard = format!(
        "BEGIN:VCARD\nVERSION:3.0\nN:;{nombre};;;\nFN:{nombre}\nTEL;type=CELL;type=VOICE;waid={numero}:{bonito}\nEND:VCARD"
    );
    let mut x = wa::message::ContactMessage::default();
    x.display_name = Some(nombre.to_string());
    x.vcard = Some(vcard);
    let mut msg = wa::Message::default();
    msg.contact_message = MessageField::some(x);
    let r = client.send_message(jid, msg).await.map_err(|e| format!("No se pudo enviar: {e}"))?;
    Ok(r.message_id.to_string())
}

/// Encuesta. `multiple` = se pueden elegir varias opciones.
pub async fn crear_encuesta(client: &Arc<Client>, chat: &str, pregunta: &str, opciones: &[String], multiple: bool) -> Result<String, String> {
    let jid = jid_de(chat)?;
    let n = if multiple { 0 } else { 1 };
    let creada = client.polls().create(jid, pregunta, opciones, n).await.map_err(|e| format!("No se pudo crear la encuesta: {e}"))?;
    Ok(creada.send_result().message_id.to_string())
}

/// Evento (nombre, descripción opcional, inicio en segundos Unix, fin opcional).
pub async fn crear_evento(
    client: &Arc<Client>,
    chat: &str,
    nombre: &str,
    descripcion: &str,
    inicio: i64,
    fin: Option<i64>,
    lugar: &str,
) -> Result<String, String> {
    let jid = jid_de(chat)?;
    let lugar = (!lugar.trim().is_empty()).then(|| {
        let mut l = wa::message::LocationMessage::default();
        l.name = Some(lugar.trim().to_string());
        l
    });
    let params = whatsapp_rust::EventCreationParams::builder()
        .name(nombre.to_string())
        .maybe_description((!descripcion.trim().is_empty()).then(|| descripcion.trim().to_string()))
        .start_time(inicio)
        .maybe_end_time(fin)
        .maybe_location(lugar)
        // Campos que WhatsApp Web siempre manda (algunos teléfonos descartan el evento si faltan).
        .extra_guests_allowed(false)
        .is_scheduled_call(false)
        .build();
    let creado = client.events().create(jid, params).await.map_err(|e| format!("No se pudo crear el evento: {e}"))?;
    let id = creado.send_result().message_id.to_string();
    log::info!("evento enviado: id={id} chat={chat}");
    Ok(id)
}

/// Nota de voz grabada con el micrófono (`grabadora.rs`): AudioMessage con `ptt = true`,
/// duración y forma de onda, opcionalmente como respuesta a un mensaje. Agrega el mensaje
/// propio al chat (o deja el aviso del error) y guarda el .ogg en la caché de medios para
/// poder reproducirlo sin descargarlo. Borra la grabación temporal al terminar.
pub async fn enviar_nota_voz(
    client: &Arc<Client>,
    estado: &estado::Compartido,
    chat: &str,
    ruta: &Path,
    segundos: u32,
    ondas: Vec<u8>,
    cita: Option<estado::Cita>,
) {
    let res = subir_nota_voz(client, chat, ruta, segundos, ondas, cita.as_ref()).await;
    let _ = std::fs::remove_file(ruta);
    let mut e = estado.lock().unwrap();
    match res {
        Ok((id, m)) => {
            let msg = estado::Mensaje {
                id,
                de_mi: true,
                ts: chrono::Utc::now().timestamp(),
                media: Some(m),
                envio: 1,
                cita,
                ..Default::default()
            };
            e.agregar(chat, msg, false);
        }
        Err(err) => {
            log::warn!("nota de voz: {err}");
            e.aviso = Some(err);
        }
    }
    drop(e);
    estado::redibujar();
}

async fn subir_nota_voz(
    client: &Arc<Client>,
    chat: &str,
    ruta: &Path,
    segundos: u32,
    ondas: Vec<u8>,
    cita: Option<&estado::Cita>,
) -> Result<(String, Media), String> {
    const MIME: &str = "audio/ogg; codecs=opus";
    let jid = jid_de(chat)?;
    let bytes = std::fs::read(ruta).map_err(|e| format!("No se pudo leer la nota de voz: {e}"))?;
    let s = client.upload(bytes.clone(), MediaType::Audio, UploadOptions::default()).await.map_err(|e| format!("No se pudo subir la nota de voz: {e}"))?;
    let mut x = wa::message::AudioMessage::default();
    x.url = Some(s.url.clone());
    x.direct_path = Some(s.direct_path.clone());
    x.media_key = Some(s.media_key.to_vec());
    x.file_enc_sha256 = Some(s.file_enc_sha256.to_vec());
    x.file_sha256 = Some(s.file_sha256.to_vec());
    x.file_length = Some(s.file_length);
    x.media_key_timestamp = Some(s.media_key_timestamp);
    x.mimetype = Some(MIME.to_string());
    x.seconds = Some(segundos);
    x.ptt = Some(true);
    if !ondas.is_empty() {
        x.waveform = Some(ondas);
    }
    if let Some(c) = cita {
        // Respuesta citando un mensaje (igual que los mensajes de texto en conexion::enviar).
        let mut ctx = wa::ContextInfo::default();
        ctx.stanza_id = Some(c.id.clone());
        if !c.autor_jid.is_empty() {
            ctx.participant = Some(c.autor_jid.clone());
        }
        ctx.quoted_message = MessageField::some(wa::Message::text(c.texto.clone()));
        x.context_info = MessageField::some(ctx);
    }
    let mut msg = wa::Message::default();
    msg.audio_message = MessageField::some(x);
    let r = client.send_message(jid, msg).await.map_err(|e| format!("No se pudo enviar la nota de voz: {e}"))?;
    let id = r.message_id.to_string();
    let mut m = media_subida(TipoMedia::NotaVoz, &s, MIME, "nota de voz.ogg");
    m.segundos = segundos;
    let _ = std::fs::write(ruta_cache(&id, &m), &bytes);
    Ok((id, m))
}
