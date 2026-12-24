//! Ayudas del menú de adjuntar: tipos de archivo, imagen → sticker y tarjeta de contacto.
//! (Los archivos se mandan desde `envios.rs`; encuestas en `encuestas.rs` y eventos en `eventos.rs`.)

use std::path::Path;
use std::sync::Arc;

use whatsapp_rust::prelude::*;

use crate::estado;

fn jid_de(chat: &str) -> Result<Jid, String> {
    chat.parse().map_err(|_| "chat inválido".to_string())
}

pub fn mime_video(ruta: &Path) -> &'static str {
    match ruta.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("mkv") => "video/x-matroska",
        Some("3gp") => "video/3gpp",
        _ => "video/mp4",
    }
}

pub fn mime_audio(ruta: &Path) -> &'static str {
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

/// Tarjeta de contacto (vCard). `numero` en formato internacional sin "+", p. ej. 573001234567.
pub async fn enviar_contacto(client: &Arc<Client>, chat: &str, nombre: &str, numero: &str) -> Result<String, String> {
    let jid = jid_de(chat)?;
    let numero: String = numero.chars().filter(|c| c.is_ascii_digit()).collect();
    let bonito = estado::formatear_numero(&numero);
    // Un salto de línea en el nombre rompería la tarjeta (o colaría otros campos).
    let nombre: String = nombre.chars().map(|c| if c.is_control() || c == ';' { ' ' } else { c }).collect();
    let nombre = nombre.trim();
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
