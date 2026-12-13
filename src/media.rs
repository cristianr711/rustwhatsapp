//! Fotos, stickers, audios, videos, documentos y fotos de perfil.
//! Descarga + descifrado con whatsapp-rust, decodificación 100% Rust
//! (`image` para JPEG/PNG/WebP, `opus-pure` para notas de voz).

use std::path::PathBuf;
use std::sync::Arc;

use whatsapp_rust::download::{DownloadLimits, MediaType};
use whatsapp_rust::UploadOptions;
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
                tipo: TipoMedia::Imagen,
                direct_path: dp.clone(),
                media_key: hex(mk),
                file_enc_sha256: hex(enc),
                file_sha256: hex(sha),
                file_length: 0,
                mimetype: "image/jpeg".into(),
                ancho: x.thumbnail_width.unwrap_or(0),
                alto: x.thumbnail_height.unwrap_or(0),
                segundos: 0,
                nombre: String::new(),
                miniatura: false,
                animado: false,
                sonido: None,
                miniatura_enlace: true,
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
                tipo: $tipo,
                direct_path: $x.direct_path.clone().unwrap_or_default(),
                media_key: opt_hex(&$x.media_key),
                file_enc_sha256: opt_hex(&$x.file_enc_sha256),
                file_sha256: opt_hex(&$x.file_sha256),
                file_length: $x.file_length.unwrap_or(0),
                mimetype: $x.mimetype.clone().unwrap_or_default(),
                ancho: 0,
                alto: 0,
                segundos: 0,
                nombre: String::new(),
                miniatura: false,
                animado: false,
                sonido: None,
                miniatura_enlace: false,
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
    if m.location_message.as_option().is_some() {
        return Some(("📍 Ubicación".into(), None));
    }
    if let Some(c) = m.contact_message.as_option() {
        return Some((format!("👤 {}", c.display_name.clone().unwrap_or_else(|| "Contacto".into())), None));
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

/// Texto con que se muestra una encuesta en el chat.
pub fn texto_encuesta(pregunta: &str, opciones: &[String], multiple: bool) -> String {
    let mut t = format!("📊 Encuesta: {pregunta}");
    for o in opciones {
        t.push_str(&format!("\n   ○ {o}"));
    }
    t.push_str(if multiple { "\n(se pueden elegir varias)" } else { "\n(elige una)" });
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

pub fn ruta_cache(id: &str, m: &Media) -> PathBuf {
    estado::dir_cache("media").join(format!("{}.{}", estado::seguro(id), extension(m)))
}

/// Descarga y descifra (o lee de la caché) el archivo de un mensaje.
pub async fn obtener(client: &Arc<Client>, id: &str, m: &Media) -> Result<Vec<u8>, String> {
    let ruta = ruta_cache(id, m);
    if let Ok(b) = std::fs::read(&ruta) {
        return Ok(b);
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
        let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
            let mut r = ureq::get(&url).call().map_err(|e| e.to_string())?;
            r.body_mut().with_config().limit(64 * 1024 * 1024).read_to_vec().map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("No se pudo descargar: {e}"))?;
        if m.file_length > 0 && bytes.len() as u64 != m.file_length {
            return Err(format!("Descarga incompleta ({} de {} bytes)", bytes.len(), m.file_length));
        }
        let _ = std::fs::write(&ruta, &bytes);
        return Ok(bytes);
    }
    let dp = Some(m.direct_path.clone());
    let mk = Some(unhex(&m.media_key));
    let enc = Some(unhex(&m.file_enc_sha256));
    let sha = Some(unhex(&m.file_sha256));
    let len = Some(m.file_length);
    macro_rules! armar {
        ($t:ty) => {{
            let mut x = <$t>::default();
            x.direct_path = dp.clone();
            x.media_key = mk.clone();
            x.file_enc_sha256 = enc.clone();
            x.file_sha256 = sha.clone();
            x.file_length = len;
            x
        }};
    }
    let limites = DownloadLimits::default();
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
        let bytes = client.download(&params, limites).await.map_err(|e| format!("No se pudo descargar: {}", cadena_error(&e)))?;
        let _ = std::fs::write(&ruta, &bytes);
        return Ok(bytes);
    }
    let res = match m.tipo {
        TipoMedia::Imagen => client.download(&armar!(wa::message::ImageMessage), limites).await,
        TipoMedia::Sticker => client.download(&armar!(wa::message::StickerMessage), limites).await,
        TipoMedia::Audio | TipoMedia::NotaVoz => {
            client.download(&armar!(wa::message::AudioMessage), limites).await
        }
        TipoMedia::Video => client.download(&armar!(wa::message::VideoMessage), limites).await,
        TipoMedia::Documento => {
            client.download(&armar!(wa::message::DocumentMessage), limites).await
        }
    };
    // Algunos audios llegan cifrados con la clave de otro tipo de medio: si el MAC no cuadra,
    // probamos los demás tipos (el MAC garantiza que solo se acepta el descifrado correcto).
    let res = match res {
        Err(e) if matches!(m.tipo, TipoMedia::Audio | TipoMedia::NotaVoz) && cadena_error(&e).contains("MAC") => {
            let mut otra = Err(e);
            for intento in 0..3 {
                let r = match intento {
                    0 => client.download(&armar!(wa::message::DocumentMessage), limites).await,
                    1 => client.download(&armar!(wa::message::VideoMessage), limites).await,
                    _ => client.download(&armar!(wa::message::ImageMessage), limites).await,
                };
                if r.is_ok() {
                    log::info!("Audio {id} descifrado como tipo alternativo {intento}");
                    otra = r;
                    break;
                }
            }
            otra
        }
        r => r,
    };
    let bytes = res.map_err(|e| format!("No se pudo descargar: {}", cadena_error(&e)))?;
    let _ = std::fs::write(&ruta, &bytes);
    Ok(bytes)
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

/// Como `obtener`, pero si el CDN ya borró el archivo (404/410) le pide al teléfono que lo
/// vuelva a subir (igual que WhatsApp Web) y reintenta con la ruta nueva.
pub async fn obtener_o_resubir(
    client: &Arc<Client>,
    estado: &estado::Compartido,
    id: &str,
    m: &Media,
) -> Result<Vec<u8>, String> {
    let error = match obtener(client, id, m).await {
        Ok(b) => return Ok(b),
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
            return Err("El archivo ya no está disponible en el teléfono".into());
        }
        Err(e) => {
            log::warn!("Resubida {id}: error {e}");
            return Err(format!("No se pudo recuperar el archivo: {e}"));
        }
    };
    log::info!("Resubida {id}: ruta nueva recibida (igual a la vieja: {})", nueva_ruta == m.direct_path);
    // Guardamos la ruta nueva en el mensaje y reintentamos.
    let mut m2 = m.clone();
    m2.direct_path = nueva_ruta.clone();
    {
        let mut e = estado.lock().unwrap();
        for c in e.datos.chats.values_mut() {
            if let Some(x) = c.mensajes.iter_mut().find(|x| x.id == id) {
                if let Some(md) = x.media.as_mut() {
                    md.direct_path = nueva_ruta.clone();
                }
            }
        }
        e.sucio = true;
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
        match client.download(&params, DownloadLimits::default()).await {
            Ok(bytes) => {
                let _ = std::fs::write(ruta_cache(id, m), &bytes);
                return Ok(bytes);
            }
            Err(e) => ultimo = cadena_error(&e),
        }
    }
    log::warn!("Resubida {id}: tampoco se pudo descargar la copia nueva: {ultimo}");
    obtener(client, id, &m2).await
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

/// Miniatura JPEG (≤ 100 px) y duración en segundos de una foto o video del disco.
pub fn miniatura_y_duracion(ruta: &std::path::Path, es_video: bool) -> (Vec<u8>, u32) {
    let mut segundos = 0;
    let fuente: Option<image::DynamicImage> = if es_video {
        // Primer cuadro con GStreamer y duración con gst-discoverer.
        let tmp = std::env::temp_dir().join(format!("wa-estado-{}.png", std::process::id()));
        let _ = crate::sistema::programa("gst-launch-1.0")
            .args(["-q", "filesrc"])
            .arg(format!("location={}", ruta.display()))
            .args(["!", "decodebin", "!", "videoconvert", "!", "videoscale", "!", "video/x-raw,width=320,height=180", "!", "pngenc", "snapshot=true", "!", "filesink"])
            .arg(format!("location={}", tmp.display()))
            .status();
        if let Ok(o) = crate::sistema::programa("gst-discoverer-1.0").arg(ruta).output() {
            let t = String::from_utf8_lossy(&o.stdout);
            if let Some(d) = t.lines().find_map(|l| l.trim().strip_prefix("Duration: ")) {
                let p: Vec<f64> = d.split(':').filter_map(|x| x.parse().ok()).collect();
                if p.len() == 3 {
                    segundos = (p[0] * 3600.0 + p[1] * 60.0 + p[2]).round() as u32;
                }
            }
        }
        let img = image::open(&tmp).ok();
        let _ = std::fs::remove_file(&tmp);
        img
    } else {
        image::open(ruta).ok()
    };
    let mut jpg = Vec::new();
    if let Some(img) = fuente {
        let _ = img.thumbnail(100, 100).to_rgb8().write_to(&mut std::io::Cursor::new(&mut jpg), image::ImageFormat::Jpeg);
    }
    (jpg, segundos)
}

/// Decodifica una imagen y la reduce para que su lado mayor sea `max`.
pub fn decodificar_imagen(bytes: &[u8], max: u32) -> Option<egui::ColorImage> {
    let img = image::load_from_memory(bytes).ok()?;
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

fn tipo_mime(ruta: &std::path::Path) -> &'static str {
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

/// Sube un archivo y lo envía como foto o documento. Devuelve (id, media) para mostrarlo.
pub async fn enviar_archivo(
    client: &Arc<Client>,
    chat: &str,
    ruta: &std::path::Path,
    como_documento: bool,
    texto: &str,
) -> Result<(String, Media), String> {
    let jid: Jid = chat.parse().map_err(|_| "chat inválido".to_string())?;
    let bytes = std::fs::read(ruta).map_err(|e| format!("No se pudo leer el archivo: {e}"))?;
    let mime = tipo_mime(ruta);
    let nombre = ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "archivo".into());
    let es_imagen = !como_documento && mime.starts_with("image/") && mime != "image/gif";
    let decodificada = if es_imagen {
        let b = bytes.clone();
        tokio::task::spawn_blocking(move || image::load_from_memory(&b).ok()).await.ok().flatten()
    } else {
        None
    };
    let es_imagen = es_imagen && decodificada.is_some();
    let tipo_subida = if es_imagen { MediaType::Image } else { MediaType::Document };
    let subida = client
        .upload(bytes.clone(), tipo_subida, UploadOptions::default())
        .await
        .map_err(|e| format!("No se pudo subir: {e}"))?;

    let mut mensaje = wa::Message::default();
    let mut media = Media {
        tipo: if es_imagen { TipoMedia::Imagen } else { TipoMedia::Documento },
        direct_path: subida.direct_path.clone(),
        media_key: hex(&subida.media_key),
        file_enc_sha256: hex(&subida.file_enc_sha256),
        file_sha256: hex(&subida.file_sha256),
        file_length: subida.file_length,
        mimetype: mime.to_string(),
        ancho: 0,
        alto: 0,
        segundos: 0,
        nombre: nombre.clone(),
        miniatura: false,
        animado: false,
        sonido: None,
        miniatura_enlace: false,
    };
    let caption = (!texto.is_empty()).then(|| texto.to_string());
    if let (true, Some(img)) = (es_imagen, decodificada.as_ref()) {
        let mut x = wa::message::ImageMessage::default();
        x.url = Some(subida.url.clone());
        x.direct_path = Some(subida.direct_path.clone());
        x.media_key = Some(subida.media_key.to_vec());
        x.file_enc_sha256 = Some(subida.file_enc_sha256.to_vec());
        x.file_sha256 = Some(subida.file_sha256.to_vec());
        x.file_length = Some(subida.file_length);
        x.media_key_timestamp = Some(subida.media_key_timestamp);
        x.mimetype = Some(mime.to_string());
        x.width = Some(img.width());
        x.height = Some(img.height());
        x.jpeg_thumbnail = miniatura_jpeg(img);
        x.caption = caption;
        media.ancho = img.width();
        media.alto = img.height();
        mensaje.image_message = MessageField::some(x);
    } else {
        let mut x = wa::message::DocumentMessage::default();
        x.url = Some(subida.url.clone());
        x.direct_path = Some(subida.direct_path.clone());
        x.media_key = Some(subida.media_key.to_vec());
        x.file_enc_sha256 = Some(subida.file_enc_sha256.to_vec());
        x.file_sha256 = Some(subida.file_sha256.to_vec());
        x.file_length = Some(subida.file_length);
        x.media_key_timestamp = Some(subida.media_key_timestamp);
        x.mimetype = Some(mime.to_string());
        x.file_name = Some(nombre.clone());
        x.title = Some(nombre.clone());
        x.caption = caption;
        mensaje.document_message = MessageField::some(x);
    }
    let r = client.send_message(jid, mensaje).await.map_err(|e| format!("No se pudo enviar: {e}"))?;
    let id = r.message_id.to_string();
    // Guardamos el original en caché para no volver a descargarlo.
    let _ = std::fs::write(ruta_cache(&id, &media), &bytes);
    if let Some(img) = decodificada.as_ref().and_then(miniatura_jpeg) {
        media.miniatura = std::fs::write(estado::ruta_miniatura(&id), img).is_ok();
    }
    Ok((id, media))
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
