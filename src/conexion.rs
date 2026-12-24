//! Conexión con los servidores de WhatsApp usando el protocolo multi-dispositivo
//! (whatsapp-rust). Corre en su propio hilo con un runtime de tokio.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::sync::mpsc;
use whatsapp_rust::prelude::*;

use crate::estado::{self, AudioListo, Avatar, Cita, Compartido, Fase, Llamada, Media, Mensaje, TipoMedia};
use crate::envios::{self, Contenido};
use crate::llamadas;
use crate::media;

pub enum Comando {
    Enviar { chat: String, texto: String, cita: Option<Cita> },
    /// Volver a enviar un mensaje que falló (mismo id: si en realidad sí había llegado, no se duplica).
    Reintentar { chat: String, id: String },
    NuevoQr,
    /// Iniciar sesión con número de teléfono: pide un código de vinculación (número con indicativo).
    CodigoTelefono(String),
    /// Descargar y decodificar una imagen/sticker para mostrarla.
    CargarImagen { id: String, media: Media, clave: String, max: u32 },
    /// Descargar y decodificar una nota de voz.
    Reproducir { id: String, media: Media },
    /// Descargar y abrir con el programa del sistema (videos, documentos).
    Abrir { id: String, media: Media },
    Avatar { jid: String },
    /// Enviar confirmación de lectura: (id del mensaje, jid del autor en grupos).
    MarcarLeido { chat: String, mensajes: Vec<(String, String)> },
    /// Enviar una foto o un documento desde el disco.
    EnviarArchivo { chat: String, ruta: PathBuf, como_documento: bool, texto: String },
    /// Menú de adjuntar: video, audio, sticker (de una imagen), contacto, encuesta y evento.
    EnviarVideo { chat: String, ruta: PathBuf, texto: String },
    EnviarAudio { chat: String, ruta: PathBuf },
    /// Nota de voz grabada con el micrófono (grabadora.rs): ogg Opus, duración y forma de onda.
    EnviarNotaVoz { chat: String, ruta: PathBuf, segundos: u32, ondas: Vec<u8>, cita: Option<Cita> },
    CrearSticker { chat: String, ruta: PathBuf },
    EnviarContacto { chat: String, nombre: String, numero: String },
    CrearEncuesta { chat: String, pregunta: String, opciones: Vec<String>, multiple: bool },
    /// Votar en una encuesta (`opciones` vacío = quitar mi voto).
    VotarEncuesta { chat: String, id: String, opciones: Vec<String> },
    CrearEvento { chat: String, params: crate::eventos::Parametros },
    /// Responder a un evento: "going" / "not_going" / "maybe".
    ResponderEvento { chat: String, id: String, tipo: String },
    EditarEvento { chat: String, id: String, params: crate::eventos::Parametros },
    CancelarEvento { chat: String, id: String },
    CerrarSesion,
    /// Pedir al teléfono el historial de un chat (`anteriores` = mensajes más viejos que los que tengo;
    /// si es false, re-pide los últimos para completar fotos/audios de mensajes viejos).
    Historial { chat: String, anteriores: bool },
    /// Archivar / fijar / silenciar / restringir en el servidor (se sincroniza con el teléfono).
    AccionChat { chat: String, accion: AccionChat },
    /// Cargar los mensajes de un canal.
    CanalMensajes { jid: String },
    SeguirCanal { jid: String, seguir: bool },
    CrearCanal { nombre: String, descripcion: String },
    /// Recargar el directorio de canales recomendados.
    Directorio,

    // ---- Mensajes (contrato para agentes; implementados en `atender`) ----
    /// Reaccionar a un mensaje (emoji vacío = quitar la reacción).
    Reaccionar { chat: String, id: String, autor_jid: String, de_mi: bool, emoji: String },
    /// Eliminar un mensaje: para mí o para todos.
    EliminarMensaje { chat: String, id: String, autor_jid: String, de_mi: bool, para_todos: bool },
    EditarMensaje { chat: String, id: String, texto: String },
    /// Reenviar un mensaje (texto o media ya guardada) a otros chats.
    Reenviar { chat: String, id: String, destinos: Vec<String> },
    /// Solo descarga el archivo a la caché (visor de documentos). Si falla, `clave` va a
    /// `imagenes_fallidas` para que la interfaz muestre el error.
    Descargar { id: String, media: Media, clave: String },
    /// "Descargar" del visor: lo baja si hace falta y deja una copia en la carpeta Descargas.
    GuardarCopia { id: String, media: Media, nombre: String },
    /// Envía un sticker ya subido al CDN (recientes/favoritos del panel de stickers).
    EnviarSticker { chat: String, media: Media, origen: String },
    Destacar { chat: String, id: String, autor_jid: String, de_mi: bool, destacar: bool },
    // ---- Chats y contactos ----
    Bloquear { jid: String, bloquear: bool },
    VaciarChat { chat: String },
    EliminarChat { chat: String },
    /// Pide "Info." de un contacto (frase de estado/about) → estado.info_contactos.
    InfoContacto { jid: String },
    /// Pide metadatos del grupo (asunto, descripción, participantes) → estado.info_grupos.
    InfoGrupo { jid: String },
    SalirGrupo { jid: String },
    /// Editar un grupo: asunto, descripción, foto, miembros, administradores o enlace.
    Grupo { jid: String, cambio: crate::grupos::Cambio },
    CrearComunidad { nombre: String, descripcion: String },
    /// Crear, cambiar o borrar una lista de chats.
    Lista(crate::listas::Accion),
    /// Silenciar un canal (se sincroniza con el teléfono).
    SilenciarCanal { jid: String, silenciar: bool },
    /// Crea un enlace de llamada de WhatsApp y lo copia al portapapeles.
    EnlaceLlamada { video: bool },
    /// Fijar un mensaje para todos (`segundos` 0 = desfijar).
    FijarMensaje { chat: String, id: String, autor_jid: String, de_mi: bool, segundos: i64 },
    CrearGrupo { nombre: String, participantes: Vec<String> },
    /// "Escribiendo…" en el chat abierto.
    Escribiendo { chat: String, escribiendo: bool },
    /// Suscribirse a "en línea / últ. vez" de un contacto → estado.presencias.
    SuscribirPresencia { jid: String },
    MensajesTemporales { chat: String, segundos: u32 },
    // ---- Perfil y privacidad ----
    CambiarNombre { nombre: String },
    CambiarInfo { texto: String },
    CambiarFotoPerfil { ruta: PathBuf },
    /// Lee los ajustes de privacidad → estado.privacidad.
    LeerPrivacidad,
    /// ajuste: "last"|"online"|"profile"|"status"|"readreceipts"|"groupadd"|"calladd";
    /// valor: "all"|"contacts"|"contact_blacklist"|"none"|"match_last_seen".
    CambiarPrivacidad { ajuste: String, valor: String },
    /// Lista de bloqueados → estado.bloqueados.
    LeerBloqueados,
    /// Publicar un estado de texto.
    EstadoTexto { texto: String, color_argb: u32 },
    /// Llamadas de voz (ver llamadas.rs).
    Llamar { jid: String, video: bool },
    Contestar,
    Rechazar,
    Colgar,
    SilenciarLlamada(bool),
    /// Encender / apagar la cámara en la llamada.
    CamaraLlamada(bool),
    /// Compartir mi pantalla en la llamada (true) o dejar de compartir (false).
    CompartirPantalla(bool),
    /// Silenciar o volver a mostrar los estados de un contacto.
    SilenciarEstados { jid: String, silenciar: bool },
    /// Publica un estado con foto o video del disco (pie opcional).
    EstadoMedia { ruta: PathBuf, texto: String },
}

#[derive(Clone, Copy, Debug)]
pub enum AccionChat {
    Archivar(bool),
    Fijar(bool),
    /// Hasta cuándo, en segundos: 0 = quitar el silencio, -1 = siempre.
    Silenciar(i64),
    Restringir(bool),
    MarcarLeido(bool),
}

pub fn iniciar(estado: Compartido) -> mpsc::UnboundedSender<Comando> {
    let (tx, rx) = mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("whatsapp".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("no se pudo crear el runtime de tokio");
            rt.block_on(bucle(estado, rx));
        })
        .expect("no se pudo crear el hilo de red");
    tx
}

fn fase(estado: &Compartido, f: Fase) {
    estado.lock().unwrap().fase = f;
    estado::redibujar();
}

fn ahora() -> i64 {
    chrono::Utc::now().timestamp()
}

fn borrar_sesion(db: &std::path::Path) {
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", db.display()));
    }
}

async fn bucle(estado: Compartido, mut rx: mpsc::UnboundedReceiver<Comando>) {
    let db = estado::dir_datos().join("sesion.db");
    loop {
        fase(&estado, Fase::Conectando);
        let sesion_cerrada = Arc::new(AtomicBool::new(false));
        let qr_agotado = Arc::new(AtomicBool::new(false));

        let store = match SqliteStore::open(&db.to_string_lossy()).await {
            Ok(s) => s,
            Err(e) => {
                fase(&estado, Fase::Desconectado(format!("Error abriendo la sesión: {e}")));
                tokio::time::sleep(Duration::from_secs(10)).await;
                continue;
            }
        };

        let e_ev = estado.clone();
        let (sc, qa) = (sesion_cerrada.clone(), qr_agotado.clone());
        let e_msg = estado.clone();
        let bot = Bot::builder()
            .with_backend(store)
            .on_event(move |ev, client| {
                manejar_evento(&e_ev, &ev, &client, &sc, &qa);
                async {}
            })
            .on_message(move |ctx| {
                manejar_mensaje(&e_msg, &ctx);
                async {}
            })
            .build()
            .await;

        let bot = match bot {
            Ok(b) => b,
            Err(e) => {
                fase(&estado, Fase::Desconectado(format!("No se pudo iniciar: {e}")));
                tokio::time::sleep(Duration::from_secs(10)).await;
                continue;
            }
        };

        let client = bot.client();
        let mut handle = bot.spawn();
        let limite_avatares = Arc::new(tokio::sync::Semaphore::new(2));

        // Atendemos los comandos de la interfaz mientras el bot corre.
        loop {
            tokio::select! {
                _ = &mut handle => break,
                cmd = rx.recv() => match cmd {
                    Some(Comando::NuevoQr) => {}
                    Some(Comando::CerrarSesion) => {
                        let _ = client.logout().await;
                        sesion_cerrada.store(true, Ordering::SeqCst);
                        let archivos = estado.lock().unwrap().olvidar_cuenta();
                        estado::borrar_restos_de_cuenta(archivos);
                        handle.abort();
                        break;
                    }
                    Some(otro) => atender(otro, &client, &estado, &limite_avatares),
                    None => return,
                }
            }
        }
        drop(client);

        if sesion_cerrada.load(Ordering::SeqCst) {
            // Dispositivo desvinculado: borramos la sesión para pedir un QR nuevo.
            borrar_sesion(&db);
            tokio::time::sleep(Duration::from_secs(2)).await;
        } else if qr_agotado.load(Ordering::SeqCst) {
            fase(&estado, Fase::Desconectado("El código QR caducó.".into()));
            loop {
                match rx.recv().await {
                    Some(Comando::NuevoQr) => break,
                    Some(Comando::CodigoTelefono(n)) => {
                        *TEL_PENDIENTE.lock().unwrap() = Some(n);
                        break;
                    }
                    Some(_) => {}
                    None => return,
                }
            }
        } else {
            fase(&estado, Fase::Desconectado("Sin conexión. Reintentando…".into()));
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }
}

fn mensaje_propio(id: String, texto: String, media: Option<Media>, cita: Option<Cita>, enviado: bool) -> Mensaje {
    Mensaje {
        id,
        de_mi: true,
        autor: String::new(),
        autor_jid: String::new(),
        texto,
        ts: ahora(),
        fallido: !enviado,
        media,
        envio: if enviado { 1 } else { 0 },
        cita,
        ..Default::default()
    }
}

fn nivel_envio(s: Option<wa::web_message_info::Status>) -> u8 {
    use wa::web_message_info::Status;
    match s {
        Some(Status::READ) | Some(Status::PLAYED) => 3,
        Some(Status::DELIVERY_ACK) => 2,
        Some(Status::SERVER_ACK) => 1,
        Some(Status::PENDING) => 1,
        _ => 1,
    }
}

/// Mensaje citado (respuesta) de un mensaje.
/// ¿Mensaje reenviado? 1 = reenviado, 2 = reenviado muchas veces (5 o más), 0 = no.
fn nivel_reenvio(msg: &wa::Message) -> u8 {
    let Some(ctx) = msg.context_info() else { return 0 };
    let veces = ctx.forwarding_score.unwrap_or(0);
    if veces >= 5 {
        2
    } else if ctx.is_forwarded.unwrap_or(false) || veces > 0 {
        1
    } else {
        0
    }
}

/// Cuándo desaparece un mensaje temporal (0 = nunca).
fn expira(msg: &wa::Message, ts: i64) -> i64 {
    msg.context_info().and_then(|c| c.expiration).filter(|s| *s > 0).map(|s| ts + s as i64).unwrap_or(0)
}

fn extraer_cita(e: &estado::Estado, msg: &wa::Message, yo: &str) -> Option<Cita> {
    let ctx = msg.context_info()?;
    let id = ctx.stanza_id.clone()?;
    let citado = ctx.quoted_message.as_option()?;
    let (texto, media) = media::extraer("", citado)?;
    let autor_jid = ctx.participant.as_deref().map(|p| e.normalizar(p)).unwrap_or_default();
    let de_mi = !yo.is_empty() && autor_jid.split('@').next() == yo.split('@').next();
    Some(Cita { id, autor_jid, de_mi, texto, media: media.map(|m| m.tipo) })
}

fn manejar_evento(estado: &Compartido, ev: &Event, client: &Arc<Client>, sesion_cerrada: &AtomicBool, qr_agotado: &AtomicBool) {
    match ev {
        Event::PairingQrCode(qr) => {
            fase(estado, Fase::Qr(qr.code.clone()));
            // Se había pedido código por número mientras el QR estaba caducado: pedirlo ya.
            if let Some(n) = TEL_PENDIENTE.lock().unwrap().take() {
                pedir_codigo(client.clone(), estado.clone(), n);
            }
        }
        Event::PairingQrCodesExhausted(_) => qr_agotado.store(true, Ordering::SeqCst),
        Event::PairSuccess(_) => fase(estado, Fase::Conectando),
        Event::Connected(_) => {
            let mut e = estado.lock().unwrap();
            e.fase = Fase::Conectado;
            e.codigo_vinculacion = None;
            if let Some(pn) = client.pn() {
                e.datos.yo = pn.to_non_ad_string();
                // Mi propio LID también soy yo (aparece como autor de citas y en grupos).
                if let Some(lid) = client.lid() {
                    let yo = e.datos.yo.clone();
                    e.registrar_lid(&lid.to_non_ad_string(), &yo);
                }
            }
            let nombre = client.push_name();
            if !nombre.is_empty() {
                e.datos.mi_nombre = nombre;
            }
            // ¿Se volvió a vincular un número que ya está en otra cuenta de este equipo? Entonces esta
            // copia sobra: se desvincula (para que no quede un dispositivo de más en el teléfono),
            // se borra y se vuelve a la cuenta que ya existía.
            if estado::cuenta_activa() > 1 {
                if let Some(otra) = estado::cuenta_duplicada(&e.datos.yo) {
                    log::warn!("cuenta duplicada: este número ya es la cuenta {otra}; se descarta la nueva");
                    e.aviso = Some("Esa cuenta ya estaba añadida. Volviendo a ella…".into());
                    drop(e);
                    estado::redibujar();
                    let c = client.clone();
                    tokio::spawn(async move {
                        let _ = tokio::time::timeout(std::time::Duration::from_secs(8), c.logout()).await;
                        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                        estado::cambiar_a_cuenta(otra);
                    });
                    return;
                }
            }
            // Lista de cuentas (selector de cuentas): nombre y número de esta.
            estado::registrar_cuenta(&e.datos.mi_nombre, &e.datos.yo);
            e.sucio = true;
            drop(e);
            estado::redibujar();
            envios::reanudar(client, estado);
            let (c, est) = (client.clone(), estado.clone());
            tokio::spawn(async move { sincronizar(c, est).await });
        }
        Event::Disconnected(_) => {
            let mut e = estado.lock().unwrap();
            if e.fase == Fase::Conectado {
                e.fase = Fase::Desconectado("Reconectando…".into());
            }
            drop(e);
            estado::redibujar();
        }
        Event::LoggedOut(_) => {
            sesion_cerrada.store(true, Ordering::SeqCst);
            let mut e = estado.lock().unwrap();
            let archivos = e.olvidar_cuenta();
            e.fase = Fase::Desconectado("Se cerró la sesión desde el teléfono.".into());
            drop(e);
            estado::redibujar();
            std::thread::spawn(move || estado::borrar_restos_de_cuenta(archivos));
        }
        Event::TemporaryBan(b) => fase(
            estado,
            Fase::Desconectado(format!("WhatsApp bloqueó temporalmente la cuenta: {:?}", b.code)),
        ),
        Event::HistorySync(h) => {
            if let Some(hs) = h.get() {
                procesar_historial(estado, hs);
            }
        }
        Event::Receipt(r) => {
            use whatsapp_rust::wacore::types::presence::ReceiptType;
            let nivel = match r.r#type {
                ReceiptType::Delivered => 2,
                ReceiptType::Read | ReceiptType::Played => 3,
                ReceiptType::ReadSelf | ReceiptType::PlayedSelf => {
                    // Lo leí desde otro dispositivo: ya no está "no leído".
                    let mut e = estado.lock().unwrap();
                    let chat = e.normalizar(&r.source.chat.to_non_ad_string());
                    if let Some(c) = e.datos.chats.get_mut(&chat) {
                        c.no_leidos = 0;
                    }
                    e.sucio = true;
                    drop(e);
                    estado::redibujar();
                    return;
                }
                _ => return,
            };
            let ids: Vec<String> = r.message_ids.iter().map(|i| i.to_string()).collect();
            estado.lock().unwrap().subir_envio(&r.source.chat.to_non_ad_string(), &ids, nivel);
            estado::redibujar();
        }
        // El servidor aceptó (o rechazó) algo que envié.
        Event::ServerAck(a) if a.class.as_deref().is_none_or(|c| c == "message") => {
            envios::acuse(estado, &a.id, a.error.as_deref(), a.class.is_some());
        }
        Event::ArchiveUpdate(u) => {
            let mut e = estado.lock().unwrap();
            e.chat_mut(&u.jid.to_non_ad_string()).archivado = u.action.archived.unwrap_or(false);
            drop(e);
            estado::redibujar();
        }
        Event::PinUpdate(u) => {
            let mut e = estado.lock().unwrap();
            e.chat_mut(&u.jid.to_non_ad_string()).fijado = u.action.pinned.unwrap_or(false);
            drop(e);
            estado::redibujar();
        }
        Event::MuteUpdate(u) => {
            let mut e = estado.lock().unwrap();
            let hasta = if u.action.muted.unwrap_or(false) { en_segundos(u.action.mute_end_timestamp.unwrap_or(-1)) } else { 0 };
            e.chat_mut(&u.jid.to_non_ad_string()).silenciar(hasta);
            drop(e);
            estado::redibujar();
        }
        Event::LockChatUpdate(u) => {
            let mut e = estado.lock().unwrap();
            e.chat_mut(&u.jid.to_non_ad_string()).bloqueado = u.action.locked.unwrap_or(false);
            drop(e);
            estado::redibujar();
        }
        // Favoritos del teléfono: llega siempre la lista completa.
        Event::FavoritesUpdate(u) => {
            let mut e = estado.lock().unwrap();
            let ids: HashSet<String> = u.action.favorites.iter().filter_map(|f| f.id.as_deref()).map(|j| e.normalizar(j)).collect();
            for c in e.datos.chats.values_mut() {
                c.favorito = ids.contains(&c.id);
            }
            e.sucio = true;
            drop(e);
            estado::redibujar();
        }
        // Marcado como leído / no leído desde otro dispositivo.
        Event::MarkChatAsReadUpdate(u) => {
            let hasta = limite_rango(u.action.message_range.as_option(), u.action_timestamp.unwrap_or(u.timestamp).as_secs());
            estado.lock().unwrap().leido_en_otro(&u.jid.to_non_ad_string(), hasta, u.action.read.unwrap_or(true), u.from_full_sync);
            estado::redibujar();
        }
        // Listas de chats creadas, cambiadas o borradas en el teléfono.
        Event::LabelEditUpdate(u) => {
            crate::listas::recibir(&mut estado.lock().unwrap(), &u.label_id, &u.action);
            estado::redibujar();
        }
        Event::LabelAssociationUpdate(u) => {
            let dentro = u.action.labeled.unwrap_or(false);
            crate::listas::recibir_miembro(&mut estado.lock().unwrap(), &u.label_id, &u.chat_jid.to_non_ad_string(), dentro);
            estado::redibujar();
        }
        Event::UserStatusMuteUpdate(u) => {
            let mut e = estado.lock().unwrap();
            let j = e.normalizar(&u.jid.to_non_ad_string());
            if u.muted { e.datos.estados_silenciados.insert(j) } else { e.datos.estados_silenciados.remove(&j) };
            e.sucio = true;
            drop(e);
            estado::redibujar();
        }
        // Llegó pero no se pudo descifrar todavía: se muestra el hueco (la librería pide que lo repitan).
        Event::UndecryptableMessage(u) => mensaje_sin_descifrar(estado, u),
        Event::SelfPushNameUpdated(_) => {
            let nombre = client.push_name();
            if !nombre.is_empty() {
                let mut e = estado.lock().unwrap();
                e.datos.mi_nombre = nombre;
                e.sucio = true;
            }
        }
        Event::ContactRemoved(c) => {
            let mut e = estado.lock().unwrap();
            let j = e.normalizar(&c.jid.to_non_ad_string());
            if e.datos.contactos.remove(&j) {
                e.sucio = true;
            }
        }
        Event::ContactUpdate(c) => {
            let a = &c.action;
            let nombre = a.full_name.as_deref().or(a.first_name.as_deref());
            let jid = c.jid.to_non_ad_string();
            let mut e = estado.lock().unwrap();
            // El contacto llega indexado por número (jid) con su LID, o al revés.
            let pn = a.pn_jid.clone().or_else(|| jid.ends_with("@s.whatsapp.net").then(|| jid.clone()));
            let lid = a.lid_jid.clone().or_else(|| jid.ends_with("@lid").then(|| jid.clone()));
            if let (Some(lid), Some(pn)) = (lid.as_deref(), pn.as_deref()) {
                e.registrar_lid(lid, pn);
            }
            if nombre.is_some() {
                e.marcar_contacto(pn.as_deref().unwrap_or(&jid));
            }
            if let Some(n) = nombre {
                e.poner_nombre(&jid, n, true);
                if let Some(pn) = a.pn_jid.as_deref() {
                    e.poner_nombre(pn, n, true);
                }
                if let Some(lid) = a.lid_jid.as_deref() {
                    e.poner_nombre(lid, n, true);
                }
            }
            drop(e);
            estado::redibujar();
        }
        Event::ChatPresence(u) => {
            use whatsapp_rust::wacore::types::presence::ChatActivity;
            let mut e = estado.lock().unwrap();
            let chat = e.normalizar(&u.source.chat.to_non_ad_string());
            let es_grupo = u.source.is_group || chat.ends_with("@g.us");
            let accion = match u.state {
                ChatActivity::Typing => Some("escribiendo…"),
                ChatActivity::RecordingAudio => Some("grabando audio…"),
                _ => None,
            };
            match (accion, es_grupo) {
                (Some(a), true) => {
                    let quien = e.nombre_de(&u.source.sender.to_non_ad_string());
                    e.presencias.insert(chat, format!("{quien} está {a}"));
                }
                (Some(a), false) => {
                    e.presencias.insert(chat, a.to_string());
                }
                (None, true) => {
                    e.presencias.remove(&chat);
                }
                (None, false) => {
                    // Dejó de escribir: sigue en línea.
                    if e.presencias.get(&chat).is_some_and(|p| es_actividad(p)) {
                        e.presencias.insert(chat, "en línea".into());
                    }
                }
            }
            drop(e);
            estado::redibujar();
        }
        Event::Presence(p) => {
            use whatsapp_rust::wacore::types::presence::PresenceStatus;
            let mut e = estado.lock().unwrap();
            let jid = e.normalizar(&p.from.to_non_ad_string());
            match p.status {
                PresenceStatus::Available => {
                    // Si está escribiendo, eso tiene prioridad sobre "en línea".
                    if !e.presencias.get(&jid).is_some_and(|x| es_actividad(x)) {
                        e.presencias.insert(jid, "en línea".into());
                    }
                }
                _ => match p.last_seen {
                    Some(ts) => {
                        e.presencias.insert(jid, texto_ultima_vez(ts.as_secs()));
                    }
                    // Oculta su última vez: no mostramos nada.
                    None => {
                        e.presencias.remove(&jid);
                    }
                },
            }
            drop(e);
            estado::redibujar();
        }
        Event::FavoriteStickerUpdate(u) => {
            let a = &u.action;
            let mut e = estado.lock().unwrap();
            e.datos.stickers_favoritos.retain(|s| s.hash != u.filehash);
            if a.is_favorite.unwrap_or(false) {
                let md = Media {
                    direct_path: a.direct_path.clone().unwrap_or_default(),
                    media_key: a.media_key.as_deref().map(media::hex).unwrap_or_default(),
                    file_enc_sha256: a.file_enc_sha256.as_deref().map(media::hex).unwrap_or_default(),
                    file_sha256: base64_a_hex(&u.filehash),
                    file_length: a.file_length.unwrap_or(0),
                    mimetype: a.mimetype.clone().unwrap_or_else(|| "image/webp".into()),
                    ancho: a.width.unwrap_or(0),
                    alto: a.height.unwrap_or(0),
                    ..Media::vacia(TipoMedia::Sticker)
                };
                let ts = u.timestamp.as_secs();
                e.datos.stickers_favoritos.push(estado::StickerFav { hash: u.filehash.clone(), media: md, ts });
                e.datos.stickers_favoritos.sort_by(|x, y| y.ts.cmp(&x.ts));
            }
            e.sucio = true;
            drop(e);
            estado::redibujar();
        }
        Event::StarUpdate(u) => {
            let destacado = u.action.starred.unwrap_or(false);
            estado
                .lock()
                .unwrap()
                .poner_destacado(&u.chat_jid.to_non_ad_string(), &u.message_id, destacado);
            estado::redibujar();
        }
        Event::DeleteChatUpdate(u) => {
            let hasta = limite_rango(u.action.message_range.as_option(), u.action_timestamp.unwrap_or(u.timestamp).as_secs());
            estado.lock().unwrap().borrar_chat_hasta(&u.jid.to_non_ad_string(), hasta);
            estado::redibujar();
        }
        Event::ClearChatUpdate(u) => {
            let hasta = limite_rango(u.action.message_range.as_option(), u.action_timestamp.unwrap_or(u.timestamp).as_secs());
            estado
                .lock()
                .unwrap()
                .vaciar_hasta(&u.jid.to_non_ad_string(), hasta, !u.delete_starred);
            estado::redibujar();
        }
        Event::DeleteMessageForMeUpdate(u) => {
            estado.lock().unwrap().quitar_mensaje(&u.chat_jid.to_non_ad_string(), &u.message_id);
            estado::redibujar();
        }
        Event::GroupUpdate(u) => {
            aplicar_cambio_grupo(estado, u);
            estado::redibujar();
        }
        Event::PictureUpdate(u) => {
            let crudo = u.jid.to_non_ad_string();
            let mut e = estado.lock().unwrap();
            let normal = e.normalizar(&crudo);
            for j in [crudo, normal] {
                let _ = std::fs::remove_file(estado::ruta_avatar(&j));
                e.avatares.remove(&j);
            }
            drop(e);
            estado::redibujar();
        }
        Event::UserAboutUpdate(u) => {
            let mut e = estado.lock().unwrap();
            let jid = e.normalizar(&u.jid.to_non_ad_string());
            e.info_contactos.entry(jid).or_default().info = u.status.clone();
            drop(e);
            estado::redibujar();
        }
        Event::IncomingCall(c) => {
            // Ofertas 1:1 → ventana de llamada entrante; el resto se registra como antes.
            llamadas::al_recibir(estado, c);
            registrar_llamada(estado, c);
        }
        Event::MissedCall(m) => {
            let ts = m.timestamp.as_secs();
            let mut e = estado.lock().unwrap();
            let jid = e.normalizar(&m.from.to_non_ad_string());
            let existe = match e.llamada_reciente_mut(&jid, ts, 120) {
                Some(l) => {
                    l.perdida = true;
                    true
                }
                None => false,
            };
            if !existe {
                e.agregar_llamada(Llamada { jid, ts, entrante: true, video: false, perdida: true, duracion: 0 });
            }
            drop(e);
            estado::redibujar();
        }
        _ => {}
    }
}

/// Hueco de un mensaje que no se pudo descifrar: "Esperando el mensaje…", o el aviso de que solo se
/// puede ver en el teléfono (fotos de una sola vez). Si luego llega bien, ocupa este sitio.
fn mensaje_sin_descifrar(estado: &Compartido, u: &whatsapp_rust::wacore::types::events::UndecryptableMessage) {
    use whatsapp_rust::wacore::types::events::UnavailableType;
    let src = &u.info.source;
    let chat = src.chat.to_non_ad_string();
    if chat == "status@broadcast" || chat.ends_with("@newsletter") {
        return;
    }
    let una_vez = matches!(u.unavailable_type, UnavailableType::ViewOnce);
    let texto = if una_vez {
        "📵 Recibiste un mensaje de una sola visualización. Por privacidad, solo puedes abrirlo en tu teléfono."
    } else {
        "⏳ Esperando el mensaje. Esto puede tomar un momento."
    };
    let mut e = estado.lock().unwrap();
    let remitente = src.sender.to_non_ad_string();
    let autor = if src.is_group && !src.is_from_me { e.nombre_de(&remitente) } else { String::new() };
    let m = Mensaje {
        id: u.info.id.to_string(),
        de_mi: src.is_from_me,
        autor,
        autor_jid: e.normalizar(&remitente),
        texto: texto.into(),
        ts: u.info.timestamp.as_secs(),
        envio: if src.is_from_me { 1 } else { 0 },
        esperando: !una_vez,
        ..Default::default()
    };
    if una_vez {
        crate::notificaciones::mensaje_entrante(&e, &chat, &m);
    }
    e.agregar(&chat, m, true);
    drop(e);
    estado::redibujar();
}

/// ¿Es un texto de actividad ("escribiendo…", "grabando audio…")?
fn es_actividad(p: &str) -> bool {
    p.ends_with("escribiendo…") || p.ends_with("grabando audio…")
}

/// Fecha límite (en segundos) de un borrado/vaciado sincronizado: el último mensaje del rango
/// o, si no viene, el momento de la acción. Así no se borran mensajes que llegaron después.
fn limite_rango(rango: Option<&wa::sync_action_value::SyncActionMessageRange>, accion: i64) -> i64 {
    let ts = rango.and_then(|r| r.last_message_timestamp).filter(|t| *t > 0).unwrap_or(accion);
    if ts > 10_000_000_000 { ts / 1000 } else { ts }
}

/// Una fecha que unas veces viene en segundos y otras en milisegundos (los negativos significan "siempre").
fn en_segundos(t: i64) -> i64 {
    if t > 10_000_000_000 { t / 1000 } else { t }
}

/// Cambios de un grupo (asunto, descripción, participantes, ajustes).
fn aplicar_cambio_grupo(estado: &Compartido, u: &whatsapp_rust::wacore::types::events::GroupUpdate) {
    use whatsapp_rust::wacore::stanza::groups::GroupNotificationAction as A;
    let gid = u.group_jid.to_non_ad_string();
    let mut guardia = estado.lock().unwrap();
    let e = &mut *guardia;
    // jid de cada participante (preferimos el número de teléfono) y aprendemos lid ↔ número.
    let mut jids = |lista: &[whatsapp_rust::wacore::stanza::groups::GroupParticipantInfo]| -> Vec<String> {
        lista
            .iter()
            .map(|p| {
                if let Some(pn) = &p.phone_number {
                    let lid = p.lid.as_ref().unwrap_or(&p.jid);
                    e.registrar_lid(&lid.to_non_ad_string(), &pn.to_non_ad_string());
                }
                e.normalizar(&p.phone_number.as_ref().unwrap_or(&p.jid).to_non_ad_string())
            })
            .collect()
    };
    match &*u.action {
        A::Subject { subject, .. } => {
            e.chat_mut(&gid).nombre = Some(subject.clone());
            if let Some(g) = e.info_grupos.get_mut(&gid) {
                g.asunto = subject.clone();
            }
        }
        A::Description { description, .. } => {
            if let Some(g) = e.info_grupos.get_mut(&gid) {
                g.descripcion = description.clone().unwrap_or_default();
            }
        }
        A::Add { participants, .. } => {
            let nuevos = jids(participants.as_slice());
            if let Some(g) = e.info_grupos.get_mut(&gid) {
                for j in nuevos {
                    if !g.participantes.iter().any(|(x, _)| *x == j) {
                        g.participantes.push((j, false));
                    }
                }
            }
        }
        A::Remove { participants, .. } => {
            let fuera = jids(participants.as_slice());
            if let Some(g) = e.info_grupos.get_mut(&gid) {
                g.participantes.retain(|(x, _)| !fuera.contains(x));
            }
        }
        A::Promote { participants, .. } | A::Demote { participants, .. } => {
            let admin = matches!(&*u.action, A::Promote { .. });
            let cambiados = jids(participants.as_slice());
            if let Some(g) = e.info_grupos.get_mut(&gid) {
                for (x, a) in g.participantes.iter_mut() {
                    if cambiados.contains(x) {
                        *a = admin;
                    }
                }
            }
        }
        A::Announce | A::NotAnnounce => {
            let solo = matches!(&*u.action, A::Announce);
            if let Some(g) = e.info_grupos.get_mut(&gid) {
                g.solo_admins_envian = solo;
            }
        }
        A::Ephemeral { expiration, .. } => e.chat_mut(&gid).temporal = *expiration,
        A::MemberAddMode { mode, .. } => {
            if let Some(g) = e.info_grupos.get_mut(&gid) {
                g.miembros_anaden = mode == "all_member_add";
            }
        }
        A::MembershipApprovalMode { enabled, .. } => {
            if let Some(g) = e.info_grupos.get_mut(&gid) {
                g.aprobar = *enabled;
            }
        }
        A::Locked { .. } | A::Unlocked => {
            let solo = matches!(&*u.action, A::Locked { .. });
            if let Some(g) = e.info_grupos.get_mut(&gid) {
                g.solo_admins_editan = solo;
            }
        }
        _ => {}
    }
}

/// Llamada entrante (oferta) o fin de una llamada.
fn registrar_llamada(estado: &Compartido, c: &whatsapp_rust::wacore::types::call::IncomingCall) {
    use whatsapp_rust::wacore::types::call::CallAction;
    let ts = c.timestamp.map(|t| t.as_secs()).unwrap_or_else(ahora);
    let mut e = estado.lock().unwrap();
    match &c.action {
        CallAction::Offer { call_creator, is_video, group_jid, .. } => {
            let jid = group_jid.as_ref().unwrap_or(call_creator).to_non_ad_string();
            let jid = e.normalizar(&jid);
            crate::notificaciones::llamada_entrante(&e, &jid, *is_video, ts);
            e.agregar_llamada(Llamada { jid, ts, entrante: true, video: *is_video, perdida: false, duracion: 0 });
        }
        CallAction::Terminate { call_creator, reason, duration, .. } => {
            let jid = e.normalizar(&call_creator.to_non_ad_string());
            let atendida_en_otro = matches!(reason.as_deref(), Some("accepted_elsewhere") | Some("rejected_elsewhere"));
            if let Some(l) = e.llamada_reciente_mut(&jid, ts, 3600) {
                match duration {
                    Some(d) if *d > 0 => {
                        l.duracion = *d as i64;
                        l.perdida = false;
                    }
                    _ => l.perdida = l.entrante && !atendida_en_otro,
                }
            }
        }
        _ => return,
    }
    drop(e);
    estado::redibujar();
}

/// "últ. vez hoy a la(s) 3:25 p.m.", "últ. vez ayer a la(s) …", "últ. vez el lunes a la(s) …",
/// "últ. vez el 3/12/2026 a la(s) …".
fn texto_ultima_vez(ts: i64) -> String {
    use chrono::{Datelike, TimeZone, Timelike};
    let Some(t) = chrono::Local.timestamp_opt(ts, 0).single() else { return String::new() };
    let (pm, h) = t.hour12();
    let hora = format!("{}:{:02} {}", h, t.minute(), if pm { "p.m." } else { "a.m." });
    let dias = (chrono::Local::now().date_naive() - t.date_naive()).num_days();
    let dia = match dias {
        i64::MIN..=0 => "hoy".to_string(),
        1 => "ayer".to_string(),
        2..=6 => {
            let nombre = match t.weekday().num_days_from_monday() {
                0 => "lunes",
                1 => "martes",
                2 => "miércoles",
                3 => "jueves",
                4 => "viernes",
                5 => "sábado",
                _ => "domingo",
            };
            format!("el {nombre}")
        }
        _ => format!("el {}", t.format("%-d/%-m/%Y")),
    };
    format!("últ. vez {dia} a la(s) {hora}")
}

/// Convierte un mensaje del historial en nuestro `Mensaje`.
fn desde_historial(e: &mut estado::Estado, wmi: &wa::WebMessageInfo, grupo_o_estado: bool) -> Option<Mensaje> {
    let key = wmi.key.as_option();
    let id = key.and_then(|k| k.id.clone()).unwrap_or_default();
    // Un mensaje eliminado para todos llega sin contenido y con stub REVOKE.
    let (texto, media, eliminado) = match wmi.message.as_option() {
        Some(msg) => {
            let (t, m) = media::extraer(&id, msg)?;
            (t, m, false)
        }
        None if !id.is_empty()
            && matches!(wmi.message_stub_type, Some(wa::web_message_info::StubType::REVOKE)) =>
        {
            (String::new(), None, true)
        }
        None => return None,
    };
    let de_mi = key.and_then(|k| k.from_me).unwrap_or(false);
    let mut autor_jid = String::new();
    let mut autor = String::new();
    if grupo_o_estado && !de_mi {
        let p = wmi
            .participant
            .clone()
            .or_else(|| key.and_then(|k| k.participant.clone()))
            .unwrap_or_default();
        if let Some(pn) = wmi.push_name.as_deref() {
            e.poner_nombre(&p, pn, false);
        }
        autor_jid = e.normalizar(&p);
        autor = e.nombre_de(&p);
    } else if !de_mi && !grupo_o_estado {
        // Chat individual: el push name del historial sirve de nombre si no está guardado.
        if let (Some(pn), Some(chat)) = (wmi.push_name.as_deref(), key.and_then(|k| k.remote_jid.clone())) {
            e.poner_nombre(&chat, pn, false);
        }
    }
    let yo = e.datos.yo.clone();
    let cita = wmi.message.as_option().and_then(|msg| extraer_cita(e, msg, &yo));
    // Reacciones guardadas en el historial: la clave es la del mensaje de reacción
    // (quién reaccionó), no la del mensaje reaccionado.
    let reacciones: Vec<(String, String)> = wmi
        .reactions
        .iter()
        .filter_map(|r| {
            let emoji = r.text.clone().filter(|t| !t.is_empty())?;
            let k = r.key.as_option()?;
            let quien = if k.from_me.unwrap_or(false) {
                String::new()
            } else {
                e.normalizar(k.participant.as_deref().or(k.remote_jid.as_deref())?)
            };
            Some((emoji, quien))
        })
        .collect();
    let id_enlace = id.clone();
    Some(Mensaje {
        id,
        de_mi,
        autor,
        autor_jid,
        texto,
        ts: wmi.message_timestamp.unwrap_or(0) as i64,
        fallido: false,
        media,
        envio: if de_mi { nivel_envio(wmi.status) } else { 0 },
        cita,
        reacciones,
        eliminado,
        reenviado: wmi.message.as_option().map(nivel_reenvio).unwrap_or(0),
        enlace: wmi.message.as_option().and_then(|m| media::extraer_enlace(&id_enlace, m)),
        encuesta: crate::encuestas::desde_historial(e, wmi),
        evento: crate::eventos::desde_historial(e, wmi),
        expira: wmi.message.as_option().map(|m| expira(m, wmi.message_timestamp.unwrap_or(0) as i64)).unwrap_or(0),
        ..Default::default()
    })
}

fn procesar_historial(estado: &Compartido, hs: &wa::HistorySync) {
    // Historial pedido al abrir un chat o al subir: solo interesan los mensajes. Lo demás (no leídos,
    // archivado…) es una foto del teléfono que puede ser más vieja que lo que ya sabemos.
    let bajo_demanda = matches!(hs.sync_type as i32, 6 | 9);
    let mut e = estado.lock().unwrap();
    for m in &hs.phone_number_to_lid_mappings {
        if let (Some(pn), Some(lid)) = (m.pn_jid.as_deref(), m.lid_jid.as_deref()) {
            e.registrar_lid(lid, pn);
        }
    }
    for p in &hs.pushnames {
        if let (Some(id), Some(n)) = (p.id.as_deref(), p.pushname.as_deref()) {
            e.poner_nombre(id, n, false);
        }
    }
    for conv in &hs.conversations {
        if let Some(pn) = conv.pn_jid.as_deref() {
            e.registrar_lid(&conv.id, pn);
        }
        if let Some(lid) = conv.lid_jid.as_deref() {
            e.registrar_lid(lid, &conv.id);
        }
        // Nombres de respaldo cuando no hay nombre guardado: el que muestra WhatsApp
        // (display_name) o el nombre de usuario.
        for n in [conv.display_name.as_deref(), conv.username.as_deref()].into_iter().flatten() {
            let n = n.trim();
            if !n.is_empty() {
                let n = if conv.username.as_deref() == Some(n) && !n.starts_with('@') { format!("@{n}") } else { n.to_string() };
                e.poner_nombre(&conv.id, &n, false);
            }
        }
        let es_grupo = conv.id.ends_with("@g.us");
        let antes = e.datos.chats.get(&e.normalizar(&conv.id)).map(|c| c.mensajes.len()).unwrap_or(0);
        if !bajo_demanda {
            let chat = e.chat_mut(&conv.id);
            if let Some(n) = conv.name.as_deref().filter(|n| !n.is_empty()) {
                chat.nombre = Some(n.to_string());
            }
            if let Some(n) = conv.unread_count {
                chat.no_leidos = n;
            }
            if let Some(ts) = conv.conversation_timestamp {
                chat.ultimo_ts = chat.ultimo_ts.max(ts as i64);
            }
            if let Some(a) = conv.archived {
                chat.archivado = a;
            }
            if let Some(p) = conv.pinned {
                chat.fijado = p > 0;
            }
            if let Some(t) = conv.ephemeral_expiration {
                chat.temporal = t;
            }
            if let Some(m) = conv.mute_end_time {
                // "Siempre" viene como el número más grande posible (-1).
                chat.silenciar(en_segundos(m as i64));
            }
        }
        for hm in &conv.messages {
            let Some(wmi) = hm.message.as_option() else { continue };
            if let Some(m) = desde_historial(&mut e, wmi, es_grupo) {
                e.agregar(&conv.id, m, false);
            }
        }
        let jid = e.normalizar(&conv.id);
        if bajo_demanda && e.anteriores_pedidos.remove(&jid) {
            let nuevos = e.datos.chats.get(&jid).map(|c| c.mensajes.len()).unwrap_or(0).saturating_sub(antes);
            e.aviso = Some(match nuevos {
                0 => "No hay mensajes más antiguos en tu teléfono".into(),
                1 => "Se cargó 1 mensaje anterior".into(),
                n => format!("Se cargaron {n} mensajes anteriores"),
            });
        }
    }
    // Estados (stories).
    for wmi in &hs.status_v3_messages {
        if let Some(m) = desde_historial(&mut e, wmi, true) {
            e.agregar("status@broadcast", m, false);
        }
    }
    // Registro de llamadas.
    for c in &hs.call_log_records {
        use wa::call_log_record::CallResult;
        let jid = c
            .group_jid
            .clone()
            .or_else(|| c.call_creator_jid.clone())
            .or_else(|| c.participants.first().and_then(|p| p.user_jid.clone()))
            .unwrap_or_default();
        if jid.is_empty() {
            continue;
        }
        let jid = e.normalizar(&jid);
        let ts = c.start_time.unwrap_or(0);
        let ts = if ts > 10_000_000_000 { ts / 1000 } else { ts };
        e.agregar_llamada(Llamada {
            jid,
            ts,
            entrante: c.is_incoming.unwrap_or(false),
            video: c.is_video.unwrap_or(false),
            perdida: matches!(c.call_result, Some(CallResult::MISSED) | Some(CallResult::REJECTED)),
            duracion: c.duration.unwrap_or(0),
        });
    }
    drop(e);
    estado::redibujar();
}

/// ¿Puede `quien` editar (o eliminar para todos) ese mensaje? El contenido va cifrado y el servidor no lo
/// ve, así que lo tiene que comprobar cada app: si no, cualquiera de un grupo podría cambiar lo que
/// escribieron los demás.
///
/// `como_admin`: el sobre del mensaje dice "eliminar como administrador". Eso sí lo ve el servidor, que solo
/// se lo acepta a quien lo es: sirve cuando todavía no se conocen los miembros del grupo.
fn puede_cambiar(e: &estado::Estado, chat: &str, id: &str, quien: &str, soy_yo: bool, eliminar: bool, como_admin: bool) -> bool {
    let Some(m) = e.mensaje(chat, id) else { return false };
    let quien = e.normalizar(quien);
    let suyo = if soy_yo { m.de_mi } else { !m.de_mi && (!chat.ends_with("@g.us") || e.normalizar(&m.autor_jid) == quien) };
    if suyo || !eliminar || !chat.ends_with("@g.us") {
        return suyo;
    }
    // Los admins de un grupo pueden eliminar mensajes de otros.
    let yo = e.datos.yo.as_str();
    let quien = if soy_yo { yo } else { quien.as_str() };
    let numero = |j: &str| e.normalizar(j).split(['@', ':']).next().unwrap_or("").to_string();
    e.info_grupos.get(chat).map_or(como_admin, |g| g.participantes.iter().any(|(j, admin)| *admin && numero(j) == numero(quien)))
}

/// Reacciones, mensajes eliminados para todos y mensajes editados.
/// Devuelve `true` si el mensaje era de uno de esos tipos (ya quedó aplicado).
fn manejar_control(estado: &Compartido, ctx: &MessageContext) -> bool {
    let base = ctx.message.get_base_message();
    let src = &ctx.info.source;
    let chat = src.chat.to_non_ad_string();

    if let Some(r) = base.reaction_message.as_option() {
        if let Some(id) = r.key.as_option().and_then(|k| k.id.clone()) {
            let emoji = r.text.clone().unwrap_or_default();
            let mut e = estado.lock().unwrap();
            let quien = if src.is_from_me { String::new() } else { e.normalizar(&src.sender.to_non_ad_string()) };
            if !e.poner_reaccion(&chat, &id, &emoji, &quien) {
                log::debug!("Reacción a un mensaje que no tengo: {id}");
            }
            drop(e);
            estado::redibujar();
        }
        return true;
    }

    if let Some(p) = base.protocol_message.as_option() {
        use wa::message::protocol_message::Type;
        let id = p.key.as_option().and_then(|k| k.id.clone()).unwrap_or_default();
        if id.is_empty() && !matches!(p.r#type, Some(Type::EPHEMERAL_SETTING)) {
            return true;
        }
        let quien = src.sender.to_non_ad_string();
        let como_admin = matches!(ctx.info.edit, whatsapp_rust::types::message::EditAttribute::AdminRevoke);
        if matches!(p.r#type, Some(Type::REVOKE)) {
            let mut e = estado.lock().unwrap();
            if puede_cambiar(&e, &chat, &id, &quien, src.is_from_me, true, como_admin) {
                e.marcar_eliminado(&chat, &id);
            } else {
                log::warn!("se ignoró un \"eliminar para todos\" de alguien que no puede: {id}");
            }
            drop(e);
            estado::redibujar();
        } else if matches!(p.r#type, Some(Type::EPHEMERAL_SETTING)) {
            // Activaron o desactivaron los mensajes temporales en este chat.
            estado.lock().unwrap().chat_mut(&chat).temporal = p.ephemeral_expiration.unwrap_or(0);
            estado::redibujar();
        } else if matches!(p.r#type, Some(Type::MESSAGE_EDIT)) || p.edited_message.as_option().is_some() {
            if let Some((texto, _)) = p.edited_message.as_option().and_then(|m| media::extraer("", m)) {
                let mut e = estado.lock().unwrap();
                if puede_cambiar(&e, &chat, &id, &quien, src.is_from_me, false, false) {
                    e.editar_texto(&chat, &id, &texto);
                } else {
                    log::warn!("se ignoró la edición de un mensaje ajeno: {id}");
                }
                drop(e);
                estado::redibujar();
            }
        }
        // Otros mensajes de protocolo (claves, ajustes…) no se muestran.
        return true;
    }
    false
}

fn manejar_mensaje(estado: &Compartido, ctx: &MessageContext) {
    // Las ediciones de eventos viajan cifradas: van antes que el resto de mensajes de control.
    if crate::eventos::manejar_edicion(estado, ctx) || crate::eventos::manejar_respuesta(estado, ctx) {
        return;
    }
    if manejar_control(estado, ctx) {
        return;
    }
    if crate::grupos::manejar_fijado(estado, ctx) || crate::encuestas::manejar_voto(estado, ctx) {
        return;
    }
    let src = &ctx.info.source;
    let id = ctx.info.id.to_string();
    let Some((texto, media)) = media::extraer(&id, &ctx.message) else { return };
    let chat = src.chat.to_non_ad_string();
    let remitente = src.sender.to_non_ad_string();
    let es_estado = chat == "status@broadcast";

    let mut e = estado.lock().unwrap();
    // Aprendemos la equivalencia lid <-> número cuando el servidor nos la da.
    if !src.is_group && !es_estado {
        let alt = if src.is_from_me { &src.recipient_alt } else { &src.sender_alt };
        if let Some(a) = alt {
            e.registrar_lid(&chat, &a.to_non_ad_string());
        }
    } else if let Some(a) = &src.sender_alt {
        e.registrar_lid(&remitente, &a.to_non_ad_string());
    }
    if !src.is_from_me && !ctx.info.push_name.is_empty() {
        e.poner_nombre(&remitente, &ctx.info.push_name, false);
    }
    let autor = if (src.is_group || es_estado) && !src.is_from_me {
        e.nombre_de(&remitente)
    } else {
        String::new()
    };
    let yo = e.datos.yo.clone();
    let cita = extraer_cita(&e, &ctx.message, &yo);
    let id_enlace = id.clone();
    let m = Mensaje {
        id,
        de_mi: src.is_from_me,
        autor,
        autor_jid: e.normalizar(&remitente),
        texto,
        ts: ctx.info.timestamp.as_secs(),
        fallido: false,
        media,
        envio: if src.is_from_me { 1 } else { 0 },
        cita,
        reenviado: nivel_reenvio(&ctx.message),
        enlace: media::extraer_enlace(&id_enlace, &ctx.message),
        encuesta: crate::encuestas::desde_recibido(&e, ctx),
        evento: crate::eventos::desde_recibido(&e, ctx),
        expira: expira(&ctx.message, ctx.info.timestamp.as_secs()),
        ..Default::default()
    };
    crate::notificaciones::mensaje_entrante(&e, &chat, &m);
    e.agregar(&chat, m, !es_estado);
    drop(e);
    estado::redibujar();
}

fn atender(
    cmd: Comando,
    client: &Arc<Client>,
    estado: &Compartido,
    limite_avatares: &Arc<tokio::sync::Semaphore>,
) {
    let client = client.clone();
    let estado = estado.clone();
    match cmd {
        Comando::CodigoTelefono(numero) => pedir_codigo(client, estado, numero),
        Comando::Enviar { chat, texto, cita } => envios::enviar(&client, &estado, chat, Contenido::Texto(texto), cita),
        Comando::Reintentar { chat, id } => {
            if let Some(otra) = envios::reintentar(&client, &estado, &chat, &id) {
                atender(otra, &client, &estado, limite_avatares);
            }
        }
        Comando::CargarImagen { id, media: m, clave, max } => {
            tokio::spawn(async move {
                let _turno = media::DESCARGAS.acquire().await;
                let res = match media::obtener(&client, &estado, &id, &m).await {
                    Ok(b) => tokio::task::spawn_blocking(move || match media::decodificar_animacion(&b, max) {
                        Some(cuadros) => Some(Err(cuadros)),
                        None => media::decodificar_imagen(&b, max).map(Ok),
                    })
                    .await
                    .ok()
                    .flatten(),
                    Err(err) => {
                        log::warn!("{err}");
                        None
                    }
                };
                let mut e = estado.lock().unwrap();
                e.descargando.remove(&id);
                match res {
                    Some(Ok(img)) => e.imagenes_listas.push((clave, img)),
                    Some(Err(cuadros)) => e.animaciones_listas.push((clave, cuadros)),
                    None => {
                        e.imagenes_fallidas.insert(clave);
                    }
                }
                drop(e);
                estado::redibujar();
            });
        }
        Comando::Reproducir { id, media: m } => {
            tokio::spawn(async move {
                let res = match media::obtener(&client, &estado, &id, &m).await {
                    Ok(b) => tokio::task::spawn_blocking(move || media::decodificar_opus(&b))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string())),
                    Err(err) => Err(err),
                };
                let mut e = estado.lock().unwrap();
                e.descargando.remove(&id);
                match res {
                    Ok((muestras, canales)) => {
                        e.audio_listo = Some(AudioListo { id, muestras, canales, frecuencia: 48_000 })
                    }
                    Err(err) => {
                        log::warn!("Audio {id}: {err}");
                        // Formato que no sabemos decodificar: lo abrimos con el sistema.
                        let ruta = media::ruta_cache(&id, &m);
                        if m.tipo == TipoMedia::Audio && ruta.exists() {
                            let _ = open::that_detached(ruta);
                        } else {
                            e.aviso = Some(err);
                        }
                    }
                }
                drop(e);
                estado::redibujar();
            });
        }
        Comando::Abrir { id, media: m } => {
            tokio::spawn(async move {
                let res = match media::asegurar(&client, &estado, &id, &m).await {
                    // Los documentos van a Descargas (sin pisar nada); el resto se abre desde la caché.
                    Ok(ruta) => tokio::task::spawn_blocking(move || match m.tipo {
                        TipoMedia::Documento => crate::descargas::guardar_y_abrir(&m.nombre, &ruta),
                        _ => open::that_detached(ruta).map(|_| None).map_err(|e| format!("No se pudo abrir: {e}")),
                    })
                    .await
                    .unwrap_or_else(|e| Err(e.to_string())),
                    Err(err) => Err(err),
                };
                let mut e = estado.lock().unwrap();
                e.descargando.remove(&id);
                if let Some(aviso) = res.unwrap_or_else(Some) {
                    e.aviso = Some(aviso);
                }
                drop(e);
                estado::redibujar();
            });
        }
        Comando::Avatar { jid } => {
            let limite = limite_avatares.clone();
            tokio::spawn(async move {
                let Ok(_permiso) = limite.acquire_owned().await else { return };
                let foto_canal = jid.ends_with("@newsletter").then(|| {
                    let e = estado.lock().unwrap();
                    e.datos
                        .chats
                        .get(&jid)
                        .map(|c| c.foto.clone())
                        .filter(|f| !f.is_empty())
                        .or_else(|| e.directorio.iter().find(|d| d.jid == jid).map(|d| d.foto.clone()))
                        .unwrap_or_default()
                });
                let res = match foto_canal {
                    Some(f) if f.is_empty() => Ok(false),
                    Some(f) => media::bajar_url(&f, &jid).await,
                    None => media::bajar_avatar(&client, &jid).await,
                };
                tokio::time::sleep(Duration::from_millis(250)).await;
                let nuevo = match res {
                    Ok(true) => Avatar::Listo,
                    Ok(false) => Avatar::Ninguno,
                    Err(err) => {
                        log::warn!("Foto de perfil de {jid}: {err}");
                        Avatar::Error(std::time::Instant::now())
                    }
                };
                estado.lock().unwrap().avatares.insert(jid, nuevo);
                estado::redibujar();
            });
        }
        Comando::MarcarLeido { chat, mensajes } => {
            tokio::spawn(async move {
                let Ok(chat_jid) = chat.parse::<Jid>() else { return };
                let es_grupo = chat.ends_with("@g.us");
                // Agrupamos por autor (en grupos hay que indicar quién lo envió).
                let mut por_autor: std::collections::HashMap<String, Vec<String>> = Default::default();
                for (id, autor) in mensajes {
                    por_autor.entry(if es_grupo { autor } else { String::new() }).or_default().push(id);
                }
                for (autor, ids) in por_autor {
                    let refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
                    let remitente = autor.parse::<Jid>().ok();
                    if let Err(err) = client.mark_as_read(&chat_jid, remitente.as_ref(), &refs).await {
                        log::warn!("No se pudo marcar como leído: {err}");
                    }
                }
            });
        }
        Comando::EnviarVideo { chat, ruta, texto } => envios::enviar(&client, &estado, chat, Contenido::Video { ruta, texto }, None),
        Comando::EnviarNotaVoz { chat, ruta, segundos, ondas, cita } => {
            envios::enviar(&client, &estado, chat, Contenido::NotaVoz { ruta, segundos, ondas }, cita)
        }
        Comando::EnviarAudio { chat, ruta } => envios::enviar(&client, &estado, chat, Contenido::Audio { ruta }, None),
        Comando::CrearSticker { chat, ruta } => envios::enviar(&client, &estado, chat, Contenido::Sticker { ruta }, None),
        Comando::EnviarContacto { chat, nombre, numero } => {
            tokio::spawn(async move {
                let res = crate::adjuntos::enviar_contacto(&client, &chat, &nombre, &numero).await;
                agregar_enviado(&estado, &chat, res.map(|id| (id, format!("👤 {nombre}"), None)));
            });
        }
        Comando::CrearEncuesta { chat, pregunta, opciones, multiple } => {
            tokio::spawn(async move {
                match crate::encuestas::crear(&client, &chat, &pregunta, &opciones, multiple).await {
                    Ok((id, enc)) => {
                        agregar_enviado(&estado, &chat, Ok((id.clone(), crate::encuestas::texto_corto(&pregunta), None)));
                        crate::encuestas::poner_encuesta(&estado, &chat, &id, enc);
                    }
                    Err(err) => agregar_enviado(&estado, &chat, Err(err)),
                }
            });
        }
        Comando::VotarEncuesta { chat, id, opciones } => {
            tokio::spawn(async move { crate::encuestas::votar(&client, &estado, &chat, &id, opciones).await });
        }
        Comando::CrearEvento { chat, params } => {
            tokio::spawn(async move {
                match crate::eventos::crear(&client, &chat, &params).await {
                    Ok((id, ev)) => {
                        agregar_enviado(&estado, &chat, Ok((id.clone(), crate::eventos::texto(&ev), None)));
                        crate::eventos::poner_evento(&estado, &chat, &id, ev);
                    }
                    Err(err) => agregar_enviado(&estado, &chat, Err(err)),
                }
            });
        }
        Comando::ResponderEvento { chat, id, tipo } => {
            tokio::spawn(async move { crate::eventos::responder(&client, &estado, &chat, &id, tipo).await });
        }
        Comando::EditarEvento { chat, id, params } => {
            tokio::spawn(async move { crate::eventos::editar(&client, &estado, &chat, &id, params, false).await });
        }
        Comando::CancelarEvento { chat, id } => {
            tokio::spawn(async move { crate::eventos::cancelar(&client, &estado, &chat, &id).await });
        }
        Comando::EnviarArchivo { chat, ruta, como_documento, texto } => {
            envios::enviar(&client, &estado, chat, Contenido::Archivo { ruta, como_documento, texto }, None)
        }
        Comando::Historial { chat, anteriores } => {
            tokio::spawn(async move { pedir_historial(client, estado, chat, anteriores).await });
        }
        Comando::AccionChat { chat, accion } => {
            tokio::spawn(async move {
                let Ok(jid) = chat.parse::<Jid>() else { return };
                let a = client.chat_actions();
                let res = match accion {
                    AccionChat::Archivar(true) => a.archive_chat(&jid, None).await,
                    AccionChat::Archivar(false) => a.unarchive_chat(&jid, None).await,
                    AccionChat::Fijar(true) => a.pin_chat(&jid).await,
                    AccionChat::Fijar(false) => a.unpin_chat(&jid).await,
                    AccionChat::Silenciar(0) => a.unmute_chat(&jid).await,
                    AccionChat::Silenciar(h) if h < 0 => a.mute_chat(&jid).await,
                    AccionChat::Silenciar(h) => a.mute_chat_until(&jid, h * 1000).await,
                    AccionChat::Restringir(true) => a.lock_chat(&jid).await,
                    AccionChat::Restringir(false) => a.unlock_chat(&jid).await,
                    AccionChat::MarcarLeido(leido) => a.mark_chat_as_read(&jid, leido, None).await,
                };
                if let Err(err) = res {
                    estado.lock().unwrap().aviso = Some(format!("No se pudo aplicar el cambio: {err}"));
                    estado::redibujar();
                }
            });
        }
        Comando::CanalMensajes { jid } => {
            tokio::spawn(async move { cargar_canal(client, estado, jid).await });
        }
        Comando::SeguirCanal { jid, seguir } => {
            tokio::spawn(async move {
                let Ok(j) = jid.parse::<Jid>() else { return };
                let res = if seguir {
                    client.newsletter().join(&j).await.map(Some)
                } else {
                    client.newsletter().leave(&j).await.map(|_| None)
                };
                let mut e = estado.lock().unwrap();
                match res {
                    Ok(Some(meta)) => {
                        guardar_canal(&mut e, &meta);
                        e.directorio.retain(|d| d.jid != jid);
                        e.aviso = Some(format!("Ahora sigues {}", meta.name));
                    }
                    Ok(None) => {
                        e.datos.chats.remove(&jid);
                        e.sucio = true;
                        e.aviso = Some("Dejaste de seguir el canal".into());
                    }
                    Err(err) => e.aviso = Some(format!("No se pudo: {err}")),
                }
                drop(e);
                estado::redibujar();
            });
        }
        Comando::CrearCanal { nombre, descripcion } => {
            tokio::spawn(async move {
                let desc = (!descripcion.trim().is_empty()).then_some(descripcion.trim());
                let res = client.newsletter().create(nombre.trim(), desc).await;
                let mut e = estado.lock().unwrap();
                match res {
                    Ok(meta) => {
                        guardar_canal(&mut e, &meta);
                        e.aviso = Some(format!("Canal \"{}\" creado", meta.name));
                    }
                    Err(err) => e.aviso = Some(format!("No se pudo crear el canal: {err}")),
                }
                drop(e);
                estado::redibujar();
            });
        }
        Comando::Directorio => {
            tokio::spawn(async move { cargar_directorio(client, estado).await });
        }
        Comando::NuevoQr | Comando::CerrarSesion => {}

        // ---- Mensajes ----
        Comando::Reaccionar { chat, id, autor_jid, de_mi, emoji } => {
            // Primero en pantalla; luego al servidor.
            let autor_jid = {
                let mut e = estado.lock().unwrap();
                e.poner_reaccion(&chat, &id, &emoji, "");
                autor_guardado(&e, &chat, &id, autor_jid)
            };
            estado::redibujar();
            lanzar(estado, "No se pudo enviar la reacción", async move {
                let r = RefMensaje::nueva(&chat, &id, &autor_jid, de_mi)?;
                client.send_reaction(&r.referencia()?, &emoji).await.map_err(texto_error)?;
                Ok(())
            });
        }
        Comando::EliminarMensaje { chat, id, autor_jid, de_mi, para_todos } => {
            let (autor_jid, ts) = {
                let e = estado.lock().unwrap();
                let ts = e.mensaje(&chat, &id).map(|m| m.ts).filter(|t| *t > 0);
                (autor_guardado(&e, &chat, &id, autor_jid), ts)
            };
            if !para_todos {
                // "Eliminar para mí" se aplica al instante.
                estado.lock().unwrap().quitar_mensaje(&chat, &id);
                estado::redibujar();
            }
            let e2 = estado.clone();
            lanzar(estado, "No se pudo eliminar el mensaje", async move {
                let r = RefMensaje::nueva(&chat, &id, &autor_jid, de_mi)?;
                if para_todos {
                    client.revoke_message(&r.referencia()?).await.map_err(texto_error)?;
                    e2.lock().unwrap().marcar_eliminado(&chat, &id);
                    estado::redibujar();
                } else {
                    client
                        .chat_actions()
                        .delete_message_for_me(&r.referencia()?, true, ts)
                        .await
                        .map_err(texto_error)?;
                }
                Ok(())
            });
        }
        Comando::EditarMensaje { chat, id, texto } => {
            estado.lock().unwrap().editar_texto(&chat, &id, &texto);
            estado::redibujar();
            lanzar(estado, "No se pudo editar el mensaje", async move {
                let r = RefMensaje::nueva(&chat, &id, "", true)?;
                let pedido = EditRequest::new(r.referencia()?, wa::Message::text(texto));
                client.edit_message(pedido).await.map_err(texto_error)?;
                Ok(())
            });
        }
        Comando::GuardarCopia { id, media: md, nombre } => {
            tokio::spawn(async move {
                let res = match media::asegurar(&client, &estado, &id, &md).await {
                    Ok(ruta) => tokio::task::spawn_blocking(move || crate::descargas::a_descargas(&nombre, &ruta)).await.unwrap_or_else(|e| Err(e.to_string())),
                    Err(err) => Err(err),
                };
                let mut e = estado.lock().unwrap();
                e.descargando.remove(&id);
                e.aviso = Some(res.map(|r| format!("Guardado en {}", r.display())).unwrap_or_else(|e| e));
                drop(e);
                estado::redibujar();
            });
        }
        Comando::Descargar { id, media: md, clave } => {
            tokio::spawn(async move {
                let res = media::asegurar(&client, &estado, &id, &md).await;
                let mut e = estado.lock().unwrap();
                e.descargando.remove(&id);
                if let Err(err) = res {
                    log::warn!("Descargar {id}: {err}");
                    e.imagenes_fallidas.insert(clave);
                    e.aviso = Some(err);
                }
                drop(e);
                estado::redibujar();
            });
        }
        Comando::EnviarSticker { chat, media: md, origen } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo enviar el sticker", async move {
                let falso = Mensaje { media: Some(md.clone()), ..Default::default() };
                let msg = mensaje_para_reenviar(&falso)?;
                let j = parsear(&chat)?;
                let r = client.send_message(j, msg).await.map_err(texto_error)?;
                let nuevo = r.message_id.to_string();
                let _ = std::fs::copy(media::ruta_cache(&origen, &md), media::ruta_cache(&nuevo, &md));
                let m = mensaje_propio(nuevo, String::new(), Some(md), None, true);
                e2.lock().unwrap().agregar(&chat, m, false);
                estado::redibujar();
                Ok(())
            });
        }
        Comando::Reenviar { chat, id, destinos } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo reenviar", async move { reenviar(client, e2, chat, id, destinos).await });
        }
        Comando::Destacar { chat, id, autor_jid, de_mi, destacar } => {
            let autor_jid = {
                let mut e = estado.lock().unwrap();
                e.poner_destacado(&chat, &id, destacar);
                autor_guardado(&e, &chat, &id, autor_jid)
            };
            estado::redibujar();
            lanzar(estado, "No se pudo destacar el mensaje", async move {
                let r = RefMensaje::nueva(&chat, &id, &autor_jid, de_mi)?;
                let a = client.chat_actions();
                let res = if destacar {
                    a.star_message(&r.referencia()?).await
                } else {
                    a.unstar_message(&r.referencia()?).await
                };
                res.map_err(texto_error)
            });
        }

        // ---- Chats y contactos ----
        Comando::Bloquear { jid, bloquear } => {
            let e2 = estado.clone();
            let prefijo = if bloquear { "No se pudo bloquear" } else { "No se pudo desbloquear" };
            lanzar(estado, prefijo, async move {
                let j = parsear(&jid)?;
                let b = client.blocking();
                let res = if bloquear { b.block(&j).await } else { b.unblock(&j).await };
                res.map_err(texto_error)?;
                let mut g = e2.lock().unwrap();
                let e = &mut *g;
                let n = e.normalizar(&jid);
                e.bloqueados.retain(|x| *x != n);
                if bloquear {
                    e.bloqueados.push(n.clone());
                }
                e.info_contactos.entry(n).or_default().bloqueado = bloquear;
                drop(g);
                estado::redibujar();
                Ok(())
            });
        }
        Comando::VaciarChat { chat } => {
            // Como WhatsApp: se conservan los mensajes destacados.
            estado.lock().unwrap().vaciar_hasta(&chat, i64::MAX, true);
            estado::redibujar();
            lanzar(estado, "No se pudo vaciar el chat", async move {
                let j = parsear(&chat)?;
                client
                    .chat_actions()
                    .clear_chat_with_options(&j, whatsapp_rust::ClearChatOptions::default(), None)
                    .await
                    .map_err(texto_error)
            });
        }
        Comando::EliminarChat { chat } => {
            estado.lock().unwrap().borrar_chat_hasta(&chat, i64::MAX);
            estado::redibujar();
            lanzar(estado, "No se pudo eliminar el chat", async move {
                let j = parsear(&chat)?;
                client.chat_actions().delete_chat(&j, true, None).await.map_err(texto_error)
            });
        }
        Comando::InfoContacto { jid } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo cargar la info. del contacto", async move {
                let j = parsear(&jid)?;
                let info = client.contacts().get_user_info(std::slice::from_ref(&j)).await.map_err(texto_error)?;
                let bloqueados = client.blocking().get_blocklist().await.ok();
                let mut g = e2.lock().unwrap();
                let e = &mut *g;
                let n = e.normalizar(&jid);
                if let Some(lista) = bloqueados {
                    let lista: Vec<String> = lista.iter().map(|b| e.normalizar(&b.jid.to_non_ad_string())).collect();
                    e.bloqueados = lista;
                }
                let bloqueado = e.bloqueados.contains(&n);
                let ficha = e.info_contactos.entry(n).or_default();
                if let Some(u) = info.values().next() {
                    ficha.info = u.status.clone().unwrap_or_default();
                    ficha.empresa = u.is_business;
                }
                ficha.bloqueado = bloqueado;
                drop(g);
                estado::redibujar();
                Ok(())
            });
        }
        Comando::Lista(a) => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo guardar la lista", async move { crate::listas::cambiar(client, e2, a).await });
        }
        Comando::SilenciarCanal { jid, silenciar } => {
            lanzar(estado, "No se pudo cambiar el silencio del canal en tu teléfono", async move {
                client.newsletter().set_follower_mute(&parsear(&jid)?, silenciar).await.map_err(texto_error)
            });
        }
        Comando::InfoGrupo { jid } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo cargar la info. del grupo", async move {
                let j = parsear(&jid)?;
                let grupos = client.groups();
                let mut meta = grupos.fetch_metadata(&j).await.map_err(texto_error)?;
                grupos.resolve_participant_addresses(&mut meta).await;
                let sin_nombre: Vec<Jid> = {
                let mut g = e2.lock().unwrap();
                let e = &mut *g;
                for p in &meta.participants {
                    let lid = p.lid.as_ref().or(p.jid.is_lid().then_some(&p.jid));
                    if let (Some(lid), Some(pn)) = (lid, p.phone_number.as_ref()) {
                        e.registrar_lid(&lid.to_non_ad_string(), &pn.to_non_ad_string());
                    }
                    // Nombre de usuario como respaldo (lo que muestra WhatsApp si no está guardado).
                    if let Some(u) = p.username.as_deref().filter(|u| !u.is_empty()) {
                        e.poner_nombre(&p.jid.to_non_ad_string(), &format!("@{u}"), false);
                    }
                }
                let participantes: Vec<(String, bool)> = meta
                    .participants
                    .iter()
                    .map(|p| (e.normalizar(&p.phone_number.as_ref().unwrap_or(&p.jid).to_non_ad_string()), p.is_admin()))
                    .collect();
                let creador = meta
                    .creator_pn
                    .as_ref()
                    .or(meta.creator.as_ref())
                    .map(|c| e.normalizar(&c.to_non_ad_string()))
                    .unwrap_or_default();
                if let Some(t) = meta.ephemeral.as_ref() {
                    e.chat_mut(&jid).temporal = t.expiration.unwrap_or(0);
                }
                let info = estado::InfoGrupo {
                    asunto: meta.subject.clone().unwrap_or_default(),
                    descripcion: meta.description.clone().unwrap_or_default(),
                    participantes,
                    creado: meta.creation_time.unwrap_or(0) as i64,
                    creador,
                    solo_admins_envian: meta.is_announcement,
                    solo_admins_editan: meta.is_locked,
                    miembros_anaden: matches!(meta.member_add_mode, Some(whatsapp_rust::MemberAddMode::AllMemberAdd)),
                    miembros_enlace: matches!(meta.member_link_mode, Some(whatsapp_rust::MemberLinkMode::AllMemberLink)),
                    miembros_historial: matches!(meta.member_share_history_mode, Some(whatsapp_rust::MemberShareHistoryMode::AllMemberShare)),
                    aprobar: meta.membership_approval,
                };
                if !info.asunto.is_empty() {
                    e.chat_mut(&jid).nombre = Some(info.asunto.clone());
                }
                // Participantes que siguen siendo solo un LID sin nombre: preguntamos al servidor.
                let sin_nombre: Vec<Jid> = info
                    .participantes
                    .iter()
                    .filter(|(j, _)| j.ends_with("@lid") && !e.datos.nombres.contains_key(j))
                    .filter_map(|(j, _)| j.parse::<Jid>().ok())
                    .collect();
                e.info_grupos.insert(jid.clone(), info);
                sin_nombre
                };
                estado::redibujar();
                for lote in sin_nombre.chunks(50) {
                    if let Ok(res) = client.contacts().get_user_info(lote).await {
                        let mut e = e2.lock().unwrap();
                        for (j, u) in res {
                            let lid = j.to_non_ad_string();
                            if let Some(pn) = &u.pn_jid {
                                e.registrar_lid(&lid, &pn.to_non_ad_string());
                            }
                            if let Some(n) = u.username.as_deref() {
                                e.poner_nombre(&lid, &format!("@{n}"), false);
                            }
                        }
                        // Los participantes guardados por LID pasan a su número si ya lo sabemos.
                        let normal: Vec<(String, bool)> = e
                            .info_grupos
                            .get(&jid)
                            .map(|g| g.participantes.iter().map(|(x, a)| (e.normalizar(x), *a)).collect())
                            .unwrap_or_default();
                        if let Some(g) = e.info_grupos.get_mut(&jid) {
                            g.participantes = normal;
                        }
                        e.sucio = true;
                    }
                }
                estado::redibujar();
                Ok(())
            });
        }
        Comando::SalirGrupo { jid } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo salir del grupo", async move {
                let j = parsear(&jid)?;
                client.groups().leave(j).await.map_err(texto_error)?;
                avisar(&e2, "Saliste del grupo".into());
                Ok(())
            });
        }
        Comando::Grupo { jid, cambio } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo cambiar el grupo", async move { crate::grupos::cambiar(client, e2, jid, cambio).await });
        }
        Comando::CrearComunidad { nombre, descripcion } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo crear la comunidad", async move { crate::grupos::crear_comunidad(client, e2, nombre, descripcion).await });
        }
        Comando::EnlaceLlamada { video } => {
            use whatsapp_rust::voip::CallLinkMedia;
            let e2 = estado.clone();
            lanzar(estado, "No se pudo crear el enlace de llamada", async move {
                let l = client.voip().create_call_link(if video { CallLinkMedia::Video } else { CallLinkMedia::Audio }).await.map_err(texto_error)?;
                estado::copiar(l.url());
                avisar(&e2, "Enlace de llamada copiado. Pégalo en el chat para compartirlo.".into());
                Ok(())
            });
        }
        Comando::FijarMensaje { chat, id, autor_jid, de_mi, segundos } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo fijar el mensaje", async move { crate::grupos::fijar(client, e2, chat, id, autor_jid, de_mi, segundos).await });
        }
        Comando::CrearGrupo { nombre, participantes } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo crear el grupo", async move {
                let nombre = nombre.trim().to_string();
                let mut miembros = Vec::new();
                for p in &participantes {
                    miembros.push(whatsapp_rust::GroupParticipantOptions::new(parsear(p)?));
                }
                let opciones = whatsapp_rust::GroupCreateOptions::new(nombre.clone()).with_participants(miembros);
                let res = client.groups().create_group(opciones).await.map_err(texto_error)?;
                let gid = res.metadata.id.to_non_ad_string();
                let mut e = e2.lock().unwrap();
                let c = e.chat_mut(&gid);
                c.nombre = Some(nombre.clone());
                c.ultimo_ts = ahora();
                e.aviso = Some(format!("Se creó el grupo \"{nombre}\""));
                drop(e);
                estado::redibujar();
                Ok(())
            });
        }
        Comando::Escribiendo { chat, escribiendo } => {
            tokio::spawn(async move {
                let Ok(j) = chat.parse::<Jid>() else { return };
                let cs = client.chatstate();
                let res = if escribiendo { cs.send_composing(&j).await } else { cs.send_paused(&j).await };
                if let Err(err) = res {
                    log::debug!("No se pudo enviar \"escribiendo\": {err}");
                }
            });
        }
        Comando::SuscribirPresencia { jid } => {
            tokio::spawn(async move {
                let Ok(j) = jid.parse::<Jid>() else { return };
                if let Err(err) = client.presence().subscribe(j).await {
                    log::debug!("No se pudo suscribir a la presencia de {jid}: {err}");
                }
            });
        }
        Comando::MensajesTemporales { chat, segundos } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudieron cambiar los mensajes temporales", async move {
                let j = parsear(&chat)?;
                if chat.ends_with("@g.us") {
                    client.groups().set_ephemeral(j, segundos).await.map_err(texto_error)?;
                } else {
                    client.set_chat_disappearing_timer(j, segundos).await.map_err(texto_error)?;
                }
                let texto = if segundos == 0 {
                    "Desactivaste los mensajes temporales"
                } else {
                    "Activaste los mensajes temporales"
                };
                avisar(&e2, texto.into());
                Ok(())
            });
        }

        // ---- Perfil y privacidad ----
        Comando::CambiarNombre { nombre } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo cambiar el nombre", async move {
                let nombre = nombre.trim().to_string();
                let _ = client.profile().set_push_name(&nombre).await.map_err(texto_error)?;
                let mut e = e2.lock().unwrap();
                e.datos.mi_nombre = nombre;
                e.sucio = true;
                drop(e);
                estado::redibujar();
                Ok(())
            });
        }
        Comando::CambiarInfo { texto } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo cambiar la info.", async move {
                let texto = texto.trim().to_string();
                let p = client.profile();
                let res = if texto.is_empty() {
                    p.clear_text_status().await
                } else {
                    p.set_text_status(&texto, None, whatsapp_rust::TextStatusExpiry::Never).await
                };
                res.map_err(texto_error)?;
                let mut e = e2.lock().unwrap();
                let yo = e.datos.yo.clone();
                if !yo.is_empty() {
                    e.info_contactos.entry(yo).or_default().info = texto;
                }
                drop(e);
                estado::redibujar();
                Ok(())
            });
        }
        Comando::CambiarFotoPerfil { ruta } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo cambiar la foto de perfil", async move {
                let jpeg = tokio::task::spawn_blocking(move || media::foto_de_perfil(&ruta)).await.map_err(texto_error)??;
                client.profile().set_profile_picture(jpeg).await.map_err(texto_error)?;
                // Que la interfaz vuelva a bajar mi foto.
                let mut e = e2.lock().unwrap();
                let yo = e.datos.yo.clone();
                if !yo.is_empty() {
                    let _ = std::fs::remove_file(estado::ruta_avatar(&yo));
                    e.avatares.remove(&yo);
                }
                drop(e);
                estado::redibujar();
                Ok(())
            });
        }
        Comando::LeerPrivacidad => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudieron leer los ajustes de privacidad", async move {
                let ajustes = client.fetch_privacy_settings().await.map_err(texto_error)?;
                let mut e = e2.lock().unwrap();
                for s in &ajustes.settings {
                    e.privacidad.insert(s.category.as_str().to_string(), s.value.as_str().to_string());
                }
                drop(e);
                estado::redibujar();
                Ok(())
            });
        }
        Comando::CambiarPrivacidad { ajuste, valor } => {
            use whatsapp_rust::wacore::iq::privacy::{PrivacyCategory, PrivacyValue};
            let e2 = estado.clone();
            lanzar(estado, "No se pudo cambiar el ajuste de privacidad", async move {
                let categoria = PrivacyCategory::from(ajuste.as_str());
                let v = PrivacyValue::from(valor.as_str());
                if !categoria.is_valid_value(&v) {
                    return Err(format!("valor \"{valor}\" no válido para \"{ajuste}\""));
                }
                client.set_privacy_setting(categoria, v).await.map_err(texto_error)?;
                e2.lock().unwrap().privacidad.insert(ajuste, valor);
                estado::redibujar();
                Ok(())
            });
        }
        Comando::LeerBloqueados => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo cargar la lista de bloqueados", async move {
                let lista = client.blocking().get_blocklist().await.map_err(texto_error)?;
                let mut e = e2.lock().unwrap();
                let jids: Vec<String> = lista.iter().map(|b| e.normalizar(&b.jid.to_non_ad_string())).collect();
                for j in &jids {
                    e.info_contactos.entry(j.clone()).or_default().bloqueado = true;
                }
                e.bloqueados = jids;
                drop(e);
                estado::redibujar();
                Ok(())
            });
        }
        Comando::Llamar { jid, video } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo llamar", async move { llamadas::llamar(client, e2, jid, video).await });
        }
        Comando::Contestar => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo contestar", async move { llamadas::contestar(client, e2).await });
        }
        Comando::Rechazar => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo rechazar", async move { llamadas::rechazar(client, e2).await });
        }
        Comando::Colgar => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo colgar", async move { llamadas::colgar(client, e2).await });
        }
        Comando::SilenciarLlamada(s) => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo silenciar", async move { llamadas::silenciar(e2, s).await });
        }
        Comando::CamaraLlamada(on) => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo cambiar la cámara", async move { llamadas::camara(e2, on).await });
        }
        Comando::CompartirPantalla(on) => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo compartir la pantalla", async move { llamadas::compartir_pantalla(e2, on).await });
        }
        Comando::SilenciarEstados { jid, silenciar } => {
            {
                let mut e = estado.lock().unwrap();
                if silenciar { e.datos.estados_silenciados.insert(jid.clone()) } else { e.datos.estados_silenciados.remove(&jid) };
                e.sucio = true;
            }
            estado::redibujar();
            lanzar(estado, "No se pudo sincronizar con el teléfono", async move {
                client.chat_actions().set_user_status_mute(&parsear(&jid)?, silenciar).await.map_err(texto_error)
            });
        }
        Comando::EstadoMedia { ruta, texto } => {
            let e2 = estado.clone();
            {
                let mut e = estado.lock().unwrap();
                e.aviso = Some("Publicando estado…".into());
            }
            estado::redibujar();
            lanzar(estado, "No se pudo publicar el estado", async move {
                publicar_estado_media(client, e2.clone(), ruta, texto).await?;
                e2.lock().unwrap().aviso = Some("Estado publicado".into());
                estado::redibujar();
                Ok(())
            });
        }
        Comando::EstadoTexto { texto, color_argb } => {
            let e2 = estado.clone();
            lanzar(estado, "No se pudo publicar el estado", async move { publicar_estado(client, e2, texto, color_argb).await });
        }
        // Por si se añaden comandos nuevos al contrato antes de implementarlos aquí.
        #[allow(unreachable_patterns)]
        _ => log::warn!("Comando todavía no implementado"),
    }
}

/// Ejecuta una tarea de red; si falla, muestra el error como aviso ("prefijo: error").
/// Número pendiente de pedir código cuando la conexión vuelva (si el QR había caducado).
static TEL_PENDIENTE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Inicio de sesión con número de teléfono: pide a WhatsApp un código de 8 letras que el usuario
/// escribe en el teléfono (Dispositivos vinculados → Vincular con el número de teléfono).
fn pedir_codigo(client: Arc<Client>, estado: Compartido, numero: String) {
    let numero: String = numero.chars().filter(|c| c.is_ascii_digit()).collect();
    estado.lock().unwrap().codigo_vinculacion = Some(String::new());
    estado::redibujar();
    tokio::spawn(async move {
        let opciones = whatsapp_rust::pair_code::PairCodeOptions {
            phone_number: numero.clone(),
            show_push_notification: true,
            ..Default::default()
        };
        // Si ya había un código pendiente (el usuario lo pide otra vez), se cancela el anterior.
        let _ = client.cancel_pair_code().await;
        match client.pair_with_code(opciones).await {
            Ok(codigo) => {
                log::info!("código de vinculación generado");
                estado.lock().unwrap().codigo_vinculacion = Some(codigo);
            }
            Err(e) => {
                log::warn!("código de vinculación para {numero}: {e:?}");
                let texto = format!("{e}");
                let motivo = if texto.contains("bad-request") || texto.contains("rate") {
                    "WhatsApp rechazó la solicitud (puede ser por muchos intentos seguidos o un número mal escrito). Espera unos minutos y vuelve a intentar.".to_string()
                } else if texto.to_lowercase().contains("not connected") {
                    "Todavía no hay conexión con WhatsApp. Espera unos segundos e inténtalo de nuevo.".to_string()
                } else {
                    format!("No se pudo obtener el código: {texto}")
                };
                let mut e = estado.lock().unwrap();
                e.codigo_vinculacion = None;
                e.aviso = Some(motivo);
            }
        }
        estado::redibujar();
    });
}

fn lanzar<F>(estado: Compartido, prefijo: &'static str, tarea: F)
where
    F: std::future::Future<Output = Result<(), String>> + Send + 'static,
{
    tokio::spawn(async move {
        if let Err(err) = tarea.await {
            log::warn!("{prefijo}: {err}");
            avisar(&estado, format!("{prefijo}: {err}"));
        }
    });
}

fn avisar(estado: &Compartido, texto: String) {
    estado.lock().unwrap().aviso = Some(texto);
    estado::redibujar();
}

fn texto_error<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn parsear(jid: &str) -> Result<Jid, String> {
    jid.parse::<Jid>().map_err(|_| format!("identificador no válido: {jid}"))
}

/// Autor de un mensaje: el que manda la interfaz o, si viene vacío, el guardado.
fn autor_guardado(e: &estado::Estado, chat: &str, id: &str, autor_jid: String) -> String {
    if !autor_jid.is_empty() {
        return autor_jid;
    }
    e.mensaje(chat, id).map(|m| m.autor_jid.clone()).unwrap_or_default()
}

/// Lo necesario para armar un `MessageRef` (que solo toma prestado).
struct RefMensaje {
    chat: Jid,
    id: MessageId,
    autor: Option<Jid>,
    de_mi: bool,
}

impl RefMensaje {
    fn nueva(chat: &str, id: &str, autor_jid: &str, de_mi: bool) -> Result<Self, String> {
        let chat = parsear(chat)?;
        let id = MessageId::new(id).map_err(texto_error)?;
        // En grupos el autor es obligatorio si el mensaje no es mío.
        let autor = if de_mi || autor_jid.is_empty() { None } else { autor_jid.parse::<Jid>().ok() };
        Ok(Self { chat, id, autor, de_mi })
    }

    fn referencia(&self) -> Result<MessageRef<'_>, String> {
        MessageRef::new(&self.chat, self.id.clone(), self.autor.as_ref(), self.de_mi).map_err(texto_error)
    }
}

/// base64 estándar → hexadecimal (para el filehash de los stickers).
fn base64_a_hex(b64: &str) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bits: u32 = 0;
    let mut n = 0;
    let mut out = String::new();
    for c in b64.bytes() {
        let Some(v) = T.iter().position(|&x| x == c).or_else(|| match c { b'-' => Some(62), b'_' => Some(63), _ => None }) else { continue };
        bits = (bits << 6) | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push_str(&format!("{:02x}", (bits >> n) & 0xff));
        }
    }
    out
}

fn desde_hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .filter_map(|i| s.get(i * 2..i * 2 + 2).and_then(|x| u8::from_str_radix(x, 16).ok()))
        .collect()
}

/// Rearma el mensaje original (texto o archivo ya subido al CDN) para reenviarlo.
pub(crate) fn mensaje_para_reenviar(m: &Mensaje) -> Result<wa::Message, String> {
    let mut w = wa::Message::default();
    let Some(me) = &m.media else {
        if m.texto.is_empty() {
            return Err("el mensaje está vacío".into());
        }
        w.conversation = Some(m.texto.clone());
        return Ok(w);
    };
    let sin_cifrar = me.media_key.is_empty() && me.tipo == TipoMedia::Sticker;
    if (me.media_key.is_empty() && !sin_cifrar) || me.direct_path.is_empty() {
        return Err("este archivo ya no está disponible".into());
    }
    let mime = if !me.mimetype.is_empty() {
        me.mimetype.clone()
    } else {
        match me.tipo {
            TipoMedia::Imagen => "image/jpeg",
            TipoMedia::Sticker => "image/webp",
            TipoMedia::NotaVoz => "audio/ogg; codecs=opus",
            TipoMedia::Audio => "audio/mpeg",
            TipoMedia::Video => "video/mp4",
            TipoMedia::Documento => "application/octet-stream",
        }
        .to_string()
    };
    let pie = (!m.texto.is_empty()).then(|| m.texto.clone());
    let miniatura = std::fs::read(estado::ruta_miniatura(&m.id)).ok();
    macro_rules! comunes {
        ($x:ident) => {
            $x.url = Some(format!("https://mmg.whatsapp.net{}", me.direct_path));
            $x.direct_path = Some(me.direct_path.clone());
            $x.media_key = (!me.media_key.is_empty()).then(|| desde_hex(&me.media_key));
            $x.file_enc_sha256 = (!me.file_enc_sha256.is_empty()).then(|| desde_hex(&me.file_enc_sha256));
            $x.file_sha256 = Some(desde_hex(&me.file_sha256));
            $x.file_length = Some(me.file_length);
            $x.mimetype = Some(mime.clone());
        };
    }
    match me.tipo {
        TipoMedia::Imagen => {
            let mut x = wa::message::ImageMessage::default();
            comunes!(x);
            x.width = (me.ancho > 0).then_some(me.ancho);
            x.height = (me.alto > 0).then_some(me.alto);
            x.caption = pie;
            x.jpeg_thumbnail = miniatura;
            w.image_message = MessageField::some(x);
        }
        TipoMedia::Sticker => {
            let mut x = wa::message::StickerMessage::default();
            comunes!(x);
            x.width = (me.ancho > 0).then_some(me.ancho);
            x.height = (me.alto > 0).then_some(me.alto);
            x.is_animated = Some(me.animado);
            if sin_cifrar {
                let mut dom = wa::MediaDomainInfo::default();
                dom.media_key_domain = Some(wa::MediaKeyDomain::MEDIA_KEY_DOMAIN_NON_E2EE);
                let mut ci = wa::ContextInfo::default();
                ci.media_domain_info = MessageField::some(dom);
                x.context_info = MessageField::some(ci);
            }
            // Sticker con sonido: el audio va dentro del sticker.
            if let Some(au) = me.sonido.as_deref() {
                let mut a = wa::message::AudioMessage::default();
                a.direct_path = Some(au.direct_path.clone());
                a.media_key = (!au.media_key.is_empty()).then(|| desde_hex(&au.media_key));
                a.file_enc_sha256 = (!au.file_enc_sha256.is_empty()).then(|| desde_hex(&au.file_enc_sha256));
                a.file_sha256 = Some(desde_hex(&au.file_sha256));
                a.file_length = Some(au.file_length);
                a.seconds = (au.segundos > 0).then_some(au.segundos);
                a.mimetype = Some(if au.mimetype.is_empty() { "audio/ogg; codecs=opus".into() } else { au.mimetype.clone() });
                x.audio = Some(wa::message::sticker_message::Audio::AudioMessage(Box::new(a)));
            }
            w.sticker_message = MessageField::some(x);
        }
        TipoMedia::Audio | TipoMedia::NotaVoz => {
            let mut x = wa::message::AudioMessage::default();
            comunes!(x);
            x.seconds = (me.segundos > 0).then_some(me.segundos);
            x.ptt = Some(me.tipo == TipoMedia::NotaVoz);
            x.waveform = (!me.ondas.is_empty()).then(|| me.ondas.clone());
            w.audio_message = MessageField::some(x);
        }
        TipoMedia::Video => {
            let mut x = wa::message::VideoMessage::default();
            comunes!(x);
            x.width = (me.ancho > 0).then_some(me.ancho);
            x.height = (me.alto > 0).then_some(me.alto);
            x.seconds = (me.segundos > 0).then_some(me.segundos);
            x.caption = pie;
            x.jpeg_thumbnail = miniatura;
            w.video_message = MessageField::some(x);
        }
        TipoMedia::Documento => {
            let mut x = wa::message::DocumentMessage::default();
            comunes!(x);
            x.file_name = Some(me.nombre.clone());
            x.title = Some(me.nombre.clone());
            x.caption = pie;
            x.jpeg_thumbnail = miniatura;
            w.document_message = MessageField::some(x);
        }
    }
    Ok(w)
}

/// Reenvía un mensaje guardado a varios chats (marcado como "Reenviado").
async fn reenviar(client: Arc<Client>, estado: Compartido, chat: String, id: String, destinos: Vec<String>) -> Result<(), String> {
    let original = estado.lock().unwrap().mensaje(&chat, &id).cloned();
    let Some(original) = original else { return Err("no se encontró el mensaje".into()) };
    if original.eliminado {
        return Err("el mensaje fue eliminado".into());
    }
    let msg = mensaje_para_reenviar(&original)?;
    let mut fallidos = 0;
    for destino in destinos {
        let Ok(j) = destino.parse::<Jid>() else {
            fallidos += 1;
            continue;
        };
        match client.forward_message(j, &msg).await {
            Ok(r) => {
                let nuevo = r.message_id.to_string();
                // Copiamos la caché para no volver a descargar el archivo ni su miniatura.
                if let Some(m) = &original.media {
                    let _ = std::fs::copy(media::ruta_cache(&id, m), media::ruta_cache(&nuevo, m));
                    let _ = std::fs::copy(estado::ruta_miniatura(&id), estado::ruta_miniatura(&nuevo));
                }
                let m = mensaje_propio(nuevo, original.texto.clone(), original.media.clone(), None, true);
                estado.lock().unwrap().agregar(&destino, m, false);
                estado::redibujar();
            }
            Err(err) => {
                log::warn!("Reenviar a {destino}: {err}");
                fallidos += 1;
            }
        }
    }
    if fallidos > 0 {
        return Err(format!("falló en {fallidos} chat(s)"));
    }
    Ok(())
}

/// Publica un estado de texto para mis contactos.
/// Destinatarios de mis estados: mis contactos guardados (como "Mis contactos" del original).
fn audiencia_estados(estado: &Compartido) -> Result<(Vec<Jid>, String), String> {
    let e = estado.lock().unwrap();
    let yo = e.datos.yo.clone();
    if e.datos.contactos.is_empty() {
        return Err("aún no se ha sincronizado tu agenda; espera un momento".into());
    }
    let mut v: Vec<String> = e.datos.contactos.iter().filter(|j| **j != yo).cloned().collect();
    v.sort();
    let jids: Vec<Jid> = v.iter().filter_map(|j| j.parse().ok()).collect();
    if jids.is_empty() {
        return Err("no hay contactos con quienes compartirlo".into());
    }
    Ok((jids, yo))
}

/// Publica un estado con foto o video. La foto se prepara igual que en un chat: con otro tamaño y sin los
/// metadatos del original (dónde se tomó, con qué teléfono…).
async fn publicar_estado_media(client: Arc<Client>, estado: Compartido, ruta: PathBuf, texto: String) -> Result<(), String> {
    let (jids, yo) = audiencia_estados(&estado)?;
    let id = client.generate_message_id();
    let texto = texto.trim().to_string();
    let es_video = crate::adjuntos::es_video(&ruta);
    let contenido = if es_video { Contenido::Video { ruta, texto } } else { Contenido::Archivo { ruta, como_documento: false, texto } };
    let id2 = id.to_string();
    let (mut md, texto) = tokio::task::spawn_blocking(move || envios::preparar(&id2, contenido)).await.map_err(|e| e.to_string())??;
    if md.tipo == TipoMedia::Documento {
        return Err("ese formato de imagen no se puede publicar; prueba con un JPG o un PNG".into());
    }
    let subida = envios::subir(&client, id.as_str(), &mut md).await?;
    let miniatura = std::fs::read(estado::ruta_miniatura(id.as_str())).unwrap_or_default();
    let pie = (!texto.is_empty()).then_some(texto.as_str());
    let mut opciones = whatsapp_rust::StatusSendOptions::default();
    opciones.message_id = Some(id.clone());
    let r = if es_video {
        client.status().send_video(subida, miniatura, md.segundos, pie, &jids, opciones).await
    } else {
        client.status().send_image(subida, miniatura, pie, &jids, opciones).await
    }
    .map_err(texto_error)?;
    let m = Mensaje { id: r.message_id.to_string(), de_mi: true, autor_jid: yo, texto, media: Some(md), ts: ahora(), envio: 1, ..Default::default() };
    estado.lock().unwrap().agregar("status@broadcast", m, false);
    estado::redibujar();
    Ok(())
}

async fn publicar_estado(client: Arc<Client>, estado: Compartido, texto: String, color_argb: u32) -> Result<(), String> {
    let (jids, yo) = audiencia_estados(&estado)?;
    let r = client
        .status()
        .send_text(
            &texto,
            color_argb,
            wa::message::extended_text_message::FontType::SYSTEM,
            &jids,
            whatsapp_rust::StatusSendOptions::default(),
        )
        .await
        .map_err(texto_error)?;
    let m = Mensaje {
        id: r.message_id.to_string(),
        de_mi: true,
        autor_jid: yo,
        texto,
        ts: ahora(),
        envio: 1,
        ..Default::default()
    };
    estado.lock().unwrap().agregar("status@broadcast", m, false);
    estado::redibujar();
    Ok(())
}

/// Entre una sincronización completa y la siguiente (el servidor ya avisa de cada cambio suelto).
const CADA_SINCRONIZACION: i64 = 24 * 3600;
/// Reconectar (wifi que se cae, suspender el equipo) no repite las consultas del arranque.
const CADA_CONEXION: Duration = Duration::from_secs(20 * 60);

/// Al conectar: re-sincroniza archivados/fijados/silenciados/restringidos y carga los canales.
/// Va con cuentagotas: hacer todo esto en cada reconexión acaba en límites del servidor (429).
async fn sincronizar(client: Arc<Client>, estado: Compartido) {
    use whatsapp_rust::{AppStateResyncMode, WAPatchName};
    static ANTERIOR: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    {
        let mut a = ANTERIOR.lock().unwrap_or_else(|e| e.into_inner());
        if a.is_some_and(|t| t.elapsed() < CADA_CONEXION) {
            return;
        }
        *a = Some(std::time::Instant::now());
    }
    let completa = ahora() - estado.lock().unwrap().datos.ultima_sincronizacion > CADA_SINCRONIZACION;
    if completa {
        let colecciones = [
            WAPatchName::Regular,
            WAPatchName::RegularLow,
            WAPatchName::RegularHigh,
            WAPatchName::CriticalBlock,
            WAPatchName::CriticalUnblockLow,
        ];
        match client.resync_app_state(colecciones, AppStateResyncMode::Snapshot).await {
            Ok(_) => {
                let mut e = estado.lock().unwrap();
                e.datos.ultima_sincronizacion = ahora();
                e.sucio = true;
            }
            Err(e) => log::warn!("No se pudo re-sincronizar el estado: {e}"),
        }
    }
    reintentar_descifrado(&client, &estado).await;
    resolver_lids(&client, &estado).await;
    match client.newsletter().list_subscribed().await {
        Ok(lista) => {
            {
                let mut e = estado.lock().unwrap();
                for meta in &lista {
                    guardar_canal(&mut e, meta);
                }
            }
            estado::redibujar();
            // Últimos mensajes de cada canal (vista previa y orden como WhatsApp).
            for meta in &lista {
                cargar_canal(client.clone(), estado.clone(), meta.jid.to_non_ad_string()).await;
            }
        }
        Err(err) => log::warn!("No se pudieron cargar los canales: {err}"),
    }
    crate::grupos::cargar_comunidades(&client, &estado).await;
    cargar_directorio(client, estado).await;
}

fn guardar_canal(e: &mut estado::Estado, meta: &whatsapp_rust::NewsletterMetadata) {
    use whatsapp_rust::NewsletterVerification;
    let jid = meta.jid.to_non_ad_string();
    let c = e.chat_mut(&jid);
    if !meta.name.is_empty() {
        c.nombre = Some(meta.name.clone());
    }
    c.verificado = matches!(meta.verification, NewsletterVerification::Verified);
    c.seguidores = meta.subscriber_count;
    c.descripcion = meta.description.clone().unwrap_or_default();
    if let Some(p) = meta.picture_url.clone().or_else(|| meta.preview_url.clone()) {
        c.foto = p;
    }
    if let Some(m) = meta.muted {
        c.silenciar(if m { -1 } else { 0 });
    }
    if let Some(i) = meta.invite_code.as_deref().filter(|i| !i.is_empty()) {
        c.enlace = format!("https://whatsapp.com/channel/{i}");
    }
    if c.ultimo_ts == 0 {
        c.ultimo_ts = meta.creation_time.unwrap_or(0) as i64;
    }
    // Ya conocemos la foto: que la interfaz vuelva a pedirla.
    e.avatares.remove(&jid);
}

/// Directorio de canales recomendados (consultas MEX de WhatsApp Web).
async fn cargar_directorio(client: Arc<Client>, estado: Compartido) {
    use whatsapp_rust::wacore::iq::mex_operations::{fetch_newsletter_directory_categories_preview as cat, fetch_newsletter_directory_list as dir};
    // País según el número (57… → CO). Si no, sin filtro.
    let pais = {
        let yo = estado.lock().unwrap().datos.yo.clone();
        if yo.starts_with("57") { Some("CO".to_string()) } else { None }
    };
    let mut datos: Option<serde_json::Value> = None;
    for vista in [Some("RECOMMENDED"), Some("TRENDING"), Some("POPULAR"), Some("NEW"), Some("FEATURED"), None] {
        for con_pais in [true, false] {
            if con_pais && pais.is_none() {
                continue;
            }
            let mut vars = dir::Variables::default();
            vars.fetch_status_metadata = Some(false);
            let mut input = dir::Input::default();
            input.limit = Some(30);
            input.view = vista.map(str::to_string);
            if con_pais {
                let mut f = dir::Filters::default();
                f.country_codes = pais.clone();
                input.filters = Some(f);
            }
            vars.input = Some(input);
            match client.mex().execute(whatsapp_rust::mex_operation!(dir).request(vars)).await {
                Ok(r) if r.data.is_some() => {
                    log::info!("Directorio de canales: vista={vista:?} país={con_pais}");
                    datos = r.data;
                    break;
                }
                Ok(_) => {}
                Err(err) => log::debug!("Directorio vista={vista:?} país={con_pais}: {err}"),
            }
        }
        if datos.is_some() {
            break;
        }
    }
    if datos.is_none() {
        // Plan B: vista previa por categorías.
        let mut vars = cat::Variables::default();
        vars.fetch_status_metadata = Some(false);
        let mut input = cat::Input::default();
        input.country_code = pais.clone();
        input.per_category_limit = Some("10".into());
        vars.input = Some(input);
        match client.mex().execute(whatsapp_rust::mex_operation!(cat).request(vars)).await {
            Ok(r) => datos = r.data,
            Err(err) => log::warn!("Directorio de canales (categorías): {err}"),
        }
    }
    let Some(datos) = datos else { return };
    // Recorremos la respuesta buscando canales (objetos con id "...@newsletter" y thread_metadata).
    fn recoger(v: &serde_json::Value, out: &mut Vec<serde_json::Value>) {
        match v {
            serde_json::Value::Object(o) => {
                if o.get("id").and_then(|i| i.as_str()).is_some_and(|i| i.ends_with("@newsletter")) && o.contains_key("thread_metadata") {
                    out.push(v.clone());
                } else {
                    o.values().for_each(|x| recoger(x, out));
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| recoger(x, out)),
            _ => {}
        }
    }
    let mut lista = Vec::new();
    recoger(&datos, &mut lista);
    let mut e = estado.lock().unwrap();
    let seguidos: HashSet<String> = e.canales().iter().map(|c| c.id.clone()).collect();
    let mut vistos = HashSet::new();
    e.directorio = lista
        .iter()
        .filter_map(|r| {
            let jid = r["id"].as_str()?.to_string();
            if seguidos.contains(&jid) || !vistos.insert(jid.clone()) {
                return None;
            }
            let t = &r["thread_metadata"];
            Some(estado::CanalDirectorio {
                jid,
                nombre: t["name"]["text"].as_str().unwrap_or("Canal").to_string(),
                seguidores: t["subscribers_count"]
                    .as_str()
                    .and_then(|x| x.parse().ok())
                    .or_else(|| t["subscribers_count"].as_u64())
                    .unwrap_or(0),
                verificado: t["verification"].as_str() == Some("VERIFIED"),
                foto: t["picture"]["direct_path"]
                    .as_str()
                    .or_else(|| t["preview"]["direct_path"].as_str())
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect();
    log::info!("Directorio: {} canales", e.directorio.len());
    drop(e);
    estado::redibujar();
}

/// Mensajes de un canal.
async fn cargar_canal(client: Arc<Client>, estado: Compartido, jid: String) {
    let Ok(j) = jid.parse::<Jid>() else { return };
    let mensajes = match client.newsletter().get_messages(j, 50, None).await {
        Ok(m) => m,
        Err(err) => {
            // Sin conexión todavía no es un error para el usuario: se reintenta al abrir el canal.
            if err.to_string().contains("not connected") {
                log::info!("Canal {jid}: sin conexión todavía");
                return;
            }
            estado.lock().unwrap().aviso = Some(format!("No se pudieron cargar los mensajes del canal: {err}"));
            estado::redibujar();
            return;
        }
    };
    let mut e = estado.lock().unwrap();
    for nm in mensajes {
        let Some(msg) = nm.message.as_ref() else { continue };
        let id = format!("{jid}-{}", nm.server_id);
        let Some((texto, media)) = media::extraer(&id, msg) else { continue };
        let m = Mensaje {
            id,
            de_mi: nm.is_sender,
            autor: String::new(),
            autor_jid: String::new(),
            texto,
            ts: nm.timestamp as i64,
            fallido: false,
            media,
            // Lo que publiqué yo en mi canal ya está publicado (0 sería "pendiente de enviar").
            envio: 1,
            cita: None,
            ..Default::default()
        };
        e.agregar(&jid, m, false);
    }
    drop(e);
    estado::redibujar();
}

/// Pide al teléfono mensajes de un chat (para recuperar fotos/audios de mensajes viejos
/// o para cargar mensajes más antiguos). La respuesta llega como un HistorySync normal.
async fn pedir_historial(client: Arc<Client>, estado: Compartido, chat: String, anteriores: bool) {
    let ancla = {
        let e = estado.lock().unwrap();
        e.datos.chats.get(&chat).and_then(|c| {
            // Pruebas: WHATSAPP_ANCLA=<id> pide los 50 mensajes anteriores a ese.
            let ancla = std::env::var("WHATSAPP_ANCLA").ok().and_then(|a| c.mensajes.iter().find(|m| m.id == a));
            let m = ancla.or(if anteriores { c.mensajes.first() } else { c.mensajes.last() });
            m.map(|m| (m.id.clone(), m.de_mi, m.ts))
        })
    };
    let Some((id, de_mi, ts)) = ancla else { return };
    let Ok(jid) = chat.parse::<Jid>() else { return };
    if anteriores {
        estado.lock().unwrap().anteriores_pedidos.insert(chat.clone());
    }
    // Sin `anteriores` pedimos los 50 anteriores al último: así llegan completos los recientes.
    if let Err(err) = client.fetch_message_history(&jid, &id, de_mi, ts * 1000, 50).await {
        log::warn!("Historial bajo demanda de {chat}: {err}");
        estado.lock().unwrap().aviso = Some("El teléfono debe estar conectado para cargar el historial".into());
        estado::redibujar();
    }
}

/// Votos y respuestas a eventos que llegaron antes de poder descifrarse (p. ej. sin conocer aún el
/// LID de quien votó): al conectar se intenta otra vez.
async fn reintentar_descifrado(client: &Arc<Client>, estado: &Compartido) {
    let (encuestas, eventos): (Vec<(String, String)>, Vec<(String, String)>) = {
        let e = estado.lock().unwrap();
        let mut r = (Vec::new(), Vec::new());
        for c in e.datos.chats.values() {
            for m in c.mensajes.iter().rev().take(300) {
                if m.encuesta.as_ref().is_some_and(|x| x.votos.iter().any(|v| v.hashes.is_none())) {
                    r.0.push((c.id.clone(), m.id.clone()));
                }
                if m.evento.as_ref().is_some_and(|x| x.respuestas.iter().any(|v| v.tipo.is_none())) {
                    r.1.push((c.id.clone(), m.id.clone()));
                }
            }
        }
        r
    };
    for (chat, id) in encuestas {
        crate::encuestas::reintentar(client, estado, &chat, &id).await;
    }
    for (chat, id) in eventos {
        crate::eventos::reintentar(client, estado, &chat, &id);
    }
}

/// Chats y autores que solo conocemos por su LID (identificador privado) salen como
/// números largos. Primero miramos la tabla LID↔teléfono que guarda la librería y, si
/// no está, preguntamos al servidor (usync); así aparece el nombre guardado o el número.
async fn resolver_lids(client: &Arc<Client>, estado: &Compartido) {
    // Los que el servidor no supo resolver no se vuelven a preguntar en una semana.
    const ESPERA: i64 = 7 * 24 * 3600;
    let hoy = ahora();
    let pendientes: Vec<String> = {
        let e = estado.lock().unwrap();
        let mut v: Vec<String> = e
            .datos
            .chats
            .keys()
            .chain(e.datos.nombres.keys())
            .chain(e.datos.chats.values().flat_map(|c| c.mensajes.iter().map(|m| &m.autor_jid)))
            .filter(|j| j.ends_with("@lid") && !e.datos.lid_a_pn.contains_key(*j))
            .filter(|j| e.datos.lid_sin_resolver.get(*j).is_none_or(|t| hoy - t > ESPERA))
            .cloned()
            .collect();
        v.sort();
        v.dedup();
        v
    };
    if pendientes.is_empty() {
        return;
    }
    let mut sin_resolver = Vec::new();
    for lid in &pendientes {
        let Ok(j) = lid.parse::<Jid>() else { continue };
        match client.get_lid_pn_entry(&j).await {
            Ok(Some(entrada)) => {
                let pn = format!("{}@s.whatsapp.net", entrada.phone_number);
                estado.lock().unwrap().registrar_lid(lid, &pn);
            }
            _ => sin_resolver.push(j),
        }
    }
    for lote in sin_resolver.chunks(50) {
        match client.contacts().get_user_info(lote).await {
            Ok(info) => {
                let mut e = estado.lock().unwrap();
                for (jid, u) in info {
                    let lid = jid.to_non_ad_string();
                    if let Some(pn) = &u.pn_jid {
                        e.registrar_lid(&lid, &pn.to_non_ad_string());
                    }
                    if let Some(v) = u.verified_name.as_ref().and_then(|v| v.name.clone()) {
                        e.poner_nombre(&lid, &v, false);
                    } else if let Some(n) = u.username.as_deref() {
                        e.poner_nombre(&lid, &format!("@{n}"), false);
                    }
                }
                e.sucio = true;
            }
            Err(err) => log::warn!("No se pudieron resolver {} LID: {err}", lote.len()),
        }
    }
    log::info!("LID pendientes: {} (consultados al servidor: {})", pendientes.len(), sin_resolver.len());
    {
        let mut e = estado.lock().unwrap();
        for j in &pendientes {
            if !e.datos.lid_a_pn.contains_key(j) {
                e.datos.lid_sin_resolver.insert(j.clone(), hoy);
            }
        }
        e.sucio = true;
    }

    // Lo contrario: contactos guardados (por número) de los que no conocemos su LID.
    // Preguntar por el número devuelve el LID, y así los chats @lid toman el nombre guardado.
    let quedan = {
        let e = estado.lock().unwrap();
        pendientes.iter().any(|j| e.datos.chats.contains_key(j) && !e.datos.lid_a_pn.contains_key(j))
    };
    if quedan {
        let numeros: Vec<Jid> = {
            let e = estado.lock().unwrap();
            let conocidos: std::collections::HashSet<&String> = e.datos.lid_a_pn.values().collect();
            e.datos
                .nombres
                .keys()
                .filter(|j| j.ends_with("@s.whatsapp.net") && !conocidos.contains(j))
                .take(1500)
                .filter_map(|j| j.parse::<Jid>().ok())
                .collect()
        };
        let mut nuevos = 0usize;
        for lote in numeros.chunks(100) {
            match client.contacts().get_user_info(lote).await {
                Ok(info) => {
                    let mut e = estado.lock().unwrap();
                    for (jid, u) in info {
                        if let Some(lid) = &u.lid {
                            e.registrar_lid(&lid.to_non_ad_string(), &jid.to_non_ad_string());
                            nuevos += 1;
                        }
                    }
                    e.sucio = true;
                }
                Err(err) => {
                    log::warn!("No se pudieron consultar contactos: {err}");
                    break;
                }
            }
        }
        log::info!("Contactos consultados: {} (LID nuevos: {nuevos})", numeros.len());
    }
    estado::redibujar();
}

/// Pone en el chat un mensaje que acabo de enviar (o el error como aviso).
fn agregar_enviado(estado: &Compartido, chat: &str, res: Result<(String, String, Option<Media>), String>) {
    let mut e = estado.lock().unwrap();
    match res {
        Ok((id, texto, m)) => {
            let bien = !envios::rechazado(&id);
            e.agregar(chat, mensaje_propio(id, texto, m, None, bien), false);
        }
        Err(err) => {
            log::warn!("envío: {err}");
            e.aviso = Some(err);
        }
    }
    drop(e);
    estado::redibujar();
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const GRUPO: &str = "1203@g.us";
    const ANA: &str = "573001112233@s.whatsapp.net";
    const LUIS: &str = "573004445566@s.whatsapp.net";
    const YO: &str = "573000000000@s.whatsapp.net";

    #[test]
    fn solo_el_autor_o_un_admin_cambian_un_mensaje() {
        let mut e = estado::Estado::nuevo(estado::Datos { yo: YO.into(), ..Default::default() });
        e.datos.lid_a_pn.insert("999@lid".into(), ANA.into());
        e.agregar(GRUPO, Mensaje { id: "A".into(), autor_jid: ANA.into(), texto: "de Ana".into(), ts: 1, ..Default::default() }, false);
        e.agregar(GRUPO, Mensaje { id: "M".into(), de_mi: true, autor_jid: YO.into(), texto: "mío".into(), ts: 2, envio: 1, ..Default::default() }, false);
        e.agregar(ANA, Mensaje { id: "D".into(), autor_jid: ANA.into(), texto: "directo".into(), ts: 3, ..Default::default() }, false);
        e.agregar(ANA, Mensaje { id: "Y".into(), de_mi: true, autor_jid: YO.into(), texto: "mío".into(), ts: 4, envio: 1, ..Default::default() }, false);
        let mut g = estado::InfoGrupo { participantes: vec![(YO.into(), false), (ANA.into(), false), (LUIS.into(), false)], ..Default::default() };
        e.info_grupos.insert(GRUPO.into(), g.clone());

        // El autor, aunque llegue con su LID.
        assert!(puede_cambiar(&e, GRUPO, "A", ANA, false, false, false));
        assert!(puede_cambiar(&e, GRUPO, "A", "999@lid", false, true, false));
        // Otro miembro cualquiera: ni editar ni eliminar, tampoco lo mío.
        for eliminar in [false, true] {
            assert!(!puede_cambiar(&e, GRUPO, "A", LUIS, false, eliminar, false));
            assert!(!puede_cambiar(&e, GRUPO, "M", LUIS, false, eliminar, false));
        }
        // Sin conocer aún a los miembros solo vale si el servidor lo dio por bueno como administrador.
        let conocidos = e.info_grupos.remove(GRUPO).unwrap();
        assert!(!puede_cambiar(&e, GRUPO, "A", LUIS, false, true, false));
        assert!(puede_cambiar(&e, GRUPO, "A", LUIS, false, true, true));
        assert!(!puede_cambiar(&e, GRUPO, "A", LUIS, false, false, true), "editar lo de otro, nunca");
        e.info_grupos.insert(GRUPO.into(), conocidos);
        // Un admin puede eliminar, pero no editar.
        g.participantes[2].1 = true;
        e.info_grupos.insert(GRUPO.into(), g);
        assert!(puede_cambiar(&e, GRUPO, "M", LUIS, false, true, false));
        assert!(!puede_cambiar(&e, GRUPO, "M", LUIS, false, false, false));
        // La lista de miembros puede traer su LID en vez del número.
        let con_lid = estado::InfoGrupo { participantes: vec![("999@lid".into(), true)], ..Default::default() };
        let antes = e.info_grupos.insert(GRUPO.into(), con_lid).unwrap();
        assert!(puede_cambiar(&e, GRUPO, "M", ANA, false, true, false));
        e.info_grupos.insert(GRUPO.into(), antes);
        // Yo, desde el teléfono: lo mío sí; lo de otro no (no soy admin).
        assert!(puede_cambiar(&e, GRUPO, "M", YO, true, true, false));
        assert!(!puede_cambiar(&e, GRUPO, "A", YO, true, true, false));
        // En un chat de dos, cada uno lo suyo.
        assert!(puede_cambiar(&e, ANA, "D", ANA, false, true, false));
        assert!(!puede_cambiar(&e, ANA, "Y", ANA, false, true, false));
        assert!(!puede_cambiar(&e, ANA, "D", YO, true, false, false));
        assert!(!puede_cambiar(&e, ANA, "no existe", ANA, false, true, false));
    }

    #[test]
    fn lo_del_historial_nunca_parece_pendiente() {
        use wa::web_message_info::Status;
        for s in [None, Some(Status::ERROR), Some(Status::PENDING), Some(Status::SERVER_ACK)] {
            assert_eq!(nivel_envio(s), 1);
        }
        assert_eq!(nivel_envio(Some(Status::READ)), 3);
    }
}
