//! Eventos (como WhatsApp Web): modelo guardado en cada `Mensaje`, respuestas
//! ("Asistiré" / "No asistiré") que llegan cifradas por la red o ya descifradas en el
//! historial, crear, responder, editar y cancelar.
//!
//! Cifrado (igual que las encuestas): cada evento lleva un `message_secret` (en
//! `message_context_info`). Cada respuesta es un `enc_event_response_message` cifrado con
//! una clave derivada de: secreto + id del evento + creador + quien responde. Las
//! ediciones (y la cancelación, que es una edición con `is_canceled = true`) viajan como
//! `secret_encrypted_message` de tipo EVENT_EDIT, cifradas con el mismo secreto.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use whatsapp_rust::SecretEncKind;
use whatsapp_rust::features::message_edit::{decrypt_secret_encrypted, extract_secret_encrypted};
use whatsapp_rust::prelude::*;
use whatsapp_rust::wacore::event::decrypt_event_response_with_secret;

use crate::estado::{self, Compartido, Estado};
use crate::media::hex;

use wa::message::event_response_message::EventResponseType;

/// Tipos de respuesta guardados (texto para que el JSON sea legible).
pub const ASISTIRE: &str = "going";
pub const NO_ASISTIRE: &str = "not_going";
pub const QUIZAS: &str = "maybe";

/// Una respuesta tal como llegó (cifrada) o como vino del historial (ya descifrada).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RespuestaGuardada {
    /// Id del mensaje de la respuesta (para no contarla dos veces). Puede estar vacío.
    #[serde(default)]
    pub id: String,
    /// jid de quien responde tal como llegó (puede ser @lid): hace falta para descifrar.
    pub votante_jid: String,
    /// La respuesta es mía (desde este dispositivo o desde el teléfono).
    #[serde(default)]
    pub mio: bool,
    /// Respuesta cifrada (hex). Vacíos si vino ya descifrada.
    #[serde(default)]
    pub enc_payload: String,
    #[serde(default)]
    pub enc_iv: String,
    /// Milisegundos.
    #[serde(default)]
    pub ts: i64,
    /// "going" / "not_going" / "maybe". `None` = aún no se pudo descifrar.
    #[serde(default)]
    pub tipo: Option<String>,
}

/// Respuesta vigente de una persona (la última que mandó).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Respondio {
    /// jid normalizado a número; "" = yo.
    pub quien: String,
    pub tipo: String,
    /// Milisegundos.
    pub ts: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Evento {
    pub nombre: String,
    #[serde(default)]
    pub descripcion: String,
    /// Segundos (Unix). 0 = sin fecha.
    #[serde(default)]
    pub inicio: i64,
    #[serde(default)]
    pub fin: Option<i64>,
    #[serde(default)]
    pub ubicacion: Option<String>,
    #[serde(default)]
    pub enlace_llamada: Option<String>,
    #[serde(default)]
    pub cancelado: bool,
    /// `message_secret` en hex (vacío = no se puede responder ni descifrar).
    #[serde(default)]
    pub secreto: String,
    /// jid del creador tal como llegó (puede ser @lid; el mío si lo creé yo).
    #[serde(default)]
    pub creador_jid: String,
    #[serde(default)]
    pub respuestas: Vec<RespuestaGuardada>,
    /// Mi respuesta vigente ("going" / "not_going" / "maybe").
    #[serde(default)]
    pub mi_respuesta: Option<String>,
    /// Creador normalizado ("" = yo). Lo pone `recalcular`.
    #[serde(default)]
    pub creador: String,
    /// Última respuesta de cada persona. Lo pone `recalcular`.
    #[serde(default)]
    pub resultados: Vec<Respondio>,
}

impl Evento {
    /// Personas que asistirán: (quien, ms de la respuesta, es el creador). El creador
    /// cuenta como asistente (como en WhatsApp) salvo que haya respondido otra cosa;
    /// su `ts` es `None` (usar la hora del mensaje del evento).
    pub fn asistiran(&self) -> Vec<(String, Option<i64>, bool)> {
        let mut v = Vec::new();
        let creador_respondio = self.resultados.iter().find(|r| r.quien == self.creador);
        match creador_respondio {
            Some(r) if r.tipo == ASISTIRE => v.push((r.quien.clone(), Some(r.ts), true)),
            Some(_) => {}
            None => v.push((self.creador.clone(), None, true)),
        }
        for r in &self.resultados {
            if r.tipo == ASISTIRE && r.quien != self.creador {
                v.push((r.quien.clone(), Some(r.ts), false));
            }
        }
        v
    }

    /// Personas que no asistirán: (quien, ms).
    pub fn no_asistiran(&self) -> Vec<(String, i64)> {
        self.resultados.iter().filter(|r| r.tipo == NO_ASISTIRE).map(|r| (r.quien.clone(), r.ts)).collect()
    }

    /// Personas que respondieron algo (el creador cuenta siempre).
    pub fn total_respondieron(&self) -> usize {
        let mut n = self.resultados.len();
        if !self.resultados.iter().any(|r| r.quien == self.creador) {
            n += 1;
        }
        n
    }
}

/// Parámetros del diálogo "Crea un evento" / "Edita el evento".
#[derive(Clone, Debug, Default)]
pub struct Parametros {
    pub nombre: String,
    pub descripcion: String,
    /// Segundos (Unix).
    pub inicio: i64,
    pub fin: Option<i64>,
    pub ubicacion: String,
    /// "Enlace de llamada de WhatsApp".
    pub llamada: bool,
}

impl Parametros {
    /// Los datos actuales de un evento (para cancelarlo sin cambiar nada más).
    pub fn de(ev: &Evento) -> Self {
        Self {
            nombre: ev.nombre.clone(),
            descripcion: ev.descripcion.clone(),
            inicio: ev.inicio,
            fin: ev.fin,
            ubicacion: ev.ubicacion.clone().unwrap_or_default(),
            llamada: ev.enlace_llamada.is_some(),
        }
    }
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .filter_map(|i| s.get(i * 2..i * 2 + 2).and_then(|x| u8::from_str_radix(x, 16).ok()))
        .collect()
}

fn ahora_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn tipo_de(r: Option<EventResponseType>) -> Option<String> {
    match r {
        Some(EventResponseType::GOING) => Some(ASISTIRE.into()),
        Some(EventResponseType::NOT_GOING) => Some(NO_ASISTIRE.into()),
        Some(EventResponseType::MAYBE) => Some(QUIZAS.into()),
        _ => None,
    }
}

fn tipo_a_proto(tipo: &str) -> EventResponseType {
    match tipo {
        NO_ASISTIRE => EventResponseType::NOT_GOING,
        QUIZAS => EventResponseType::MAYBE,
        _ => EventResponseType::GOING,
    }
}

/// Texto del mensaje (lista de chats, búsqueda, citas). Igual al de `media::extraer`.
pub fn texto(ev: &Evento) -> String {
    crate::media::texto_evento(&ev.nombre, Some(&ev.descripcion), (ev.inicio > 0).then_some(ev.inicio), ev.ubicacion.as_deref())
}

// ---------------------------------------------------------------------------
// Lectura de los mensajes de creación
// ---------------------------------------------------------------------------

fn aplicar_mensaje(ev: &mut Evento, em: &wa::message::EventMessage) {
    ev.nombre = em.name.clone().unwrap_or_default();
    ev.descripcion = em.description.clone().unwrap_or_default();
    ev.inicio = em.start_time.unwrap_or(0);
    ev.fin = em.end_time.filter(|f| *f > 0);
    ev.ubicacion = em
        .location
        .as_option()
        .and_then(|l| {
            l.name.clone().filter(|n| !n.trim().is_empty()).or_else(|| l.address.clone().filter(|a| !a.trim().is_empty())).or_else(|| {
                match (l.degrees_latitude, l.degrees_longitude) {
                    (Some(la), Some(lo)) if la != 0.0 || lo != 0.0 => Some(format!("{la:.5}, {lo:.5}")),
                    _ => None,
                }
            })
        });
    ev.enlace_llamada = em.join_link.clone().filter(|l| !l.trim().is_empty());
    ev.cancelado = em.is_canceled.unwrap_or(false);
}

/// Arma el `Evento` de un mensaje de creación. `None` si no es un evento.
pub fn desde_mensaje(msg: &wa::Message, creador_jid: &str) -> Option<Evento> {
    let base = msg.get_base_message();
    let em = base.event_message.as_option()?;
    let secreto = msg
        .message_context_info
        .as_option()
        .and_then(|c| c.message_secret.clone())
        .or_else(|| base.message_context_info.as_option().and_then(|c| c.message_secret.clone()))
        .map(|s| hex(&s))
        .unwrap_or_default();
    let mut ev = Evento { secreto, creador_jid: creador_jid.to_string(), ..Default::default() };
    aplicar_mensaje(&mut ev, em);
    Some(ev)
}

/// Evento de un mensaje recibido en vivo (llamar en `manejar_mensaje`).
pub fn desde_recibido(e: &Estado, ctx: &MessageContext) -> Option<Evento> {
    let src = &ctx.info.source;
    let creador = if src.is_from_me && src.sender.user.is_empty() {
        e.datos.yo.clone()
    } else {
        src.sender.to_non_ad_string()
    };
    let mut ev = desde_mensaje(&ctx.message, &creador)?;
    recalcular(e, &mut ev);
    Some(ev)
}

/// Evento de un mensaje del historial, con las respuestas que el teléfono ya descifró
/// (`wmi.event_responses`). Llamar en `desde_historial`.
pub fn desde_historial(e: &Estado, wmi: &wa::WebMessageInfo) -> Option<Evento> {
    let msg = wmi.message.as_option()?;
    let key = wmi.key.as_option();
    let de_mi = key.and_then(|k| k.from_me).unwrap_or(false);
    let creador = if de_mi {
        e.datos.yo.clone()
    } else {
        wmi.participant
            .clone()
            .or_else(|| key.and_then(|k| k.participant.clone()))
            .or_else(|| key.and_then(|k| k.remote_jid.clone()))
            .unwrap_or_default()
    };
    let mut ev = desde_mensaje(msg, &creador)?;
    for r in &wmi.event_responses {
        let Some(k) = r.event_response_message_key.as_option() else { continue };
        let Some(m) = r.event_response_message.as_option() else { continue };
        let mio = k.from_me.unwrap_or(false);
        let votante = if mio {
            e.datos.yo.clone()
        } else {
            k.participant.clone().or_else(|| k.remote_jid.clone()).unwrap_or_default()
        };
        ev.respuestas.push(RespuestaGuardada {
            id: k.id.clone().unwrap_or_default(),
            votante_jid: votante,
            mio,
            enc_payload: String::new(),
            enc_iv: String::new(),
            ts: m.timestamp_ms.or(r.timestamp_ms).unwrap_or(0),
            tipo: tipo_de(m.response),
        });
    }
    recalcular(e, &mut ev);
    Some(ev)
}

// ---------------------------------------------------------------------------
// Resultados
// ---------------------------------------------------------------------------

/// "" si el jid soy yo; si no, el jid normalizado a número.
fn quien(e: &Estado, jid: &str, mio: bool) -> String {
    let n = e.normalizar(jid);
    if mio || (!e.datos.yo.is_empty() && n == e.datos.yo) { String::new() } else { n }
}

/// Recalcula `creador`, `resultados` y `mi_respuesta` con las respuestas ya descifradas.
pub fn recalcular(e: &Estado, ev: &mut Evento) {
    ev.creador = quien(e, &ev.creador_jid, false);
    let mut rs: Vec<&RespuestaGuardada> = ev.respuestas.iter().filter(|r| r.tipo.is_some()).collect();
    rs.sort_by_key(|r| r.ts);
    let mut res: Vec<Respondio> = Vec::new();
    for r in rs {
        let Some(tipo) = r.tipo.clone() else { continue };
        let q = quien(e, &r.votante_jid, r.mio);
        res.retain(|x| x.quien != q);
        res.push(Respondio { quien: q, tipo, ts: r.ts });
    }
    ev.mi_respuesta = res.iter().find(|r| r.quien.is_empty()).map(|r| r.tipo.clone());
    ev.resultados = res;
}

/// Chat (clave real) donde está el evento `id`: primero en `chat`, si no en todos.
/// OJO: usa el campo `Mensaje.evento`.
fn buscar_chat(e: &Estado, chat: &str, id: &str) -> Option<String> {
    if e.mensaje(chat, id).is_some_and(|m| m.evento.is_some()) {
        return Some(e.normalizar(chat));
    }
    e.datos
        .chats
        .iter()
        .find(|(_, c)| c.mensajes.iter().rev().any(|m| m.id == id && m.evento.is_some()))
        .map(|(k, _)| k.clone())
}

/// Aplica `cambio` al evento y recalcula. `false` si no existe.
fn con_evento(e: &mut Estado, chat: &str, id: &str, cambio: impl FnOnce(&mut Evento)) -> bool {
    let Some(mut ev) = e.mensaje_mut(chat, id).and_then(|m| m.evento.take()) else { return false };
    cambio(&mut ev);
    recalcular(e, &mut ev);
    let t = texto(&ev);
    if let Some(m) = e.mensaje_mut(chat, id) {
        m.texto = t;
        m.evento = Some(ev);
    }
    true
}

/// Pone el evento a un mensaje que ya está en el estado (p. ej. el que acabo de crear).
pub fn poner_evento(estado: &Compartido, chat: &str, id: &str, mut ev: Evento) {
    let mut e = estado.lock().unwrap();
    recalcular(&e, &mut ev);
    if let Some(m) = e.mensaje_mut(chat, id) {
        m.evento = Some(ev);
    }
    drop(e);
    estado::redibujar();
}

// ---------------------------------------------------------------------------
// Alias LID / número para descifrar
// ---------------------------------------------------------------------------

/// Mis jids conocidos (número y LID), sin dispositivo.
fn mis_jids(client: &Client, e: &Estado) -> Vec<String> {
    let mut v = Vec::new();
    if !e.datos.yo.is_empty() {
        v.push(e.datos.yo.clone());
    }
    if let Some(j) = client.pn() {
        v.push(j.to_non_ad_string());
    }
    if let Some(j) = client.lid() {
        v.push(j.to_non_ad_string());
    }
    v.dedup();
    v
}

/// El jid y sus equivalentes conocidos (LID ↔ número). Si es uno de los míos, todos los míos.
fn candidatos(e: &Estado, jid: &str, mios: &[String]) -> Vec<String> {
    let mut v = vec![jid.to_string()];
    if jid.ends_with("@lid") {
        if let Some(pn) = e.datos.lid_a_pn.get(jid) {
            v.push(pn.clone());
        }
    } else if let Some((lid, _)) = e.datos.lid_a_pn.iter().find(|(_, pn)| pn.as_str() == jid) {
        v.push(lid.clone());
    }
    if v.iter().any(|x| mios.contains(x)) {
        for m in mios {
            if !v.contains(m) {
                v.push(m.clone());
            }
        }
    }
    v
}

/// Descifra una respuesta probando todas las combinaciones de alias. Devuelve (tipo, ms).
fn descifrar_respuesta(r: &RespuestaGuardada, secreto: &[u8], id: &str, creadores: &[String], votantes: &[String]) -> Option<(Option<String>, Option<i64>)> {
    let payload = unhex(&r.enc_payload);
    let iv = unhex(&r.enc_iv);
    if secreto.is_empty() || payload.is_empty() || iv.is_empty() {
        return None;
    }
    for c in creadores {
        for v in votantes {
            if let Ok(m) = decrypt_event_response_with_secret(&payload, &iv, secreto, id, c, v) {
                return Some((tipo_de(m.response), m.timestamp_ms));
            }
        }
    }
    log::warn!("evento {id}: no se pudo descifrar la respuesta de {}", r.votante_jid);
    None
}

// ---------------------------------------------------------------------------
// Respuestas y ediciones en vivo
// ---------------------------------------------------------------------------

/// Si el mensaje es una respuesta a un evento (`enc_event_response_message`), la guarda y
/// la descifra. Devuelve `true` si era una respuesta (no hay que mostrarla como mensaje).
pub fn manejar_respuesta(estado: &Compartido, ctx: &MessageContext) -> bool {
    let base = ctx.message.get_base_message();
    let Some(enc) = base.enc_event_response_message.as_option() else { return false };
    let Some(id_evento) = enc.event_creation_message_key.as_option().and_then(|k| k.id.clone()) else { return true };
    let src = &ctx.info.source;
    let mut r = RespuestaGuardada {
        id: ctx.info.id.to_string(),
        votante_jid: src.sender.to_non_ad_string(),
        mio: src.is_from_me,
        enc_payload: enc.enc_payload.as_deref().map(hex).unwrap_or_default(),
        enc_iv: enc.enc_iv.as_deref().map(hex).unwrap_or_default(),
        ts: ctx.info.timestamp.as_secs() * 1000,
        tipo: None,
    };
    let chat = src.chat.to_non_ad_string();
    let mut e = estado.lock().unwrap();
    let datos = buscar_chat(&e, &chat, &id_evento).and_then(|c| {
        let ev = e.mensaje(&c, &id_evento)?.evento.as_ref()?;
        Some((c, ev.secreto.clone(), ev.creador_jid.clone()))
    });
    let Some((chat_real, secreto, creador)) = datos else {
        log::debug!("Respuesta para un evento que no tengo: {id_evento}");
        return true;
    };
    let mios = mis_jids(&ctx.client, &e);
    let creadores = candidatos(&e, &creador, &mios);
    let votantes = candidatos(&e, &r.votante_jid, &mios);
    if let Some((tipo, ts)) = descifrar_respuesta(&r, &unhex(&secreto), &id_evento, &creadores, &votantes) {
        r.tipo = tipo;
        if let Some(ts) = ts.filter(|t| *t > 0) {
            r.ts = ts;
        }
    }
    con_evento(&mut e, &chat_real, &id_evento, |ev| {
        if !r.id.is_empty() && ev.respuestas.iter().any(|x| x.id == r.id) {
            return;
        }
        // Mi respuesta llegó por el eco del servidor: quita la provisional ("local-…").
        if r.mio {
            ev.respuestas.retain(|x| !x.id.starts_with("local-"));
        }
        ev.respuestas.push(r);
    });
    drop(e);
    estado::redibujar();
    true
}

/// Si el mensaje es la edición (o cancelación) de un evento (`secret_encrypted_message`
/// EVENT_EDIT), la descifra y la aplica. Devuelve `true` si lo era.
pub fn manejar_edicion(estado: &Compartido, ctx: &MessageContext) -> bool {
    let base = ctx.message.get_base_message();
    let Some(sec) = extract_secret_encrypted(base) else { return false };
    if !matches!(sec.kind, SecretEncKind::EventEdit) {
        return false;
    }
    let Some(id) = sec.target_id().map(str::to_string) else { return true };
    let payload = sec.enc_payload.to_vec();
    let iv = sec.enc_iv.to_vec();
    let src = &ctx.info.source;
    let chat = src.chat.to_non_ad_string();
    let editor = src.sender.to_non_ad_string();
    let mut e = estado.lock().unwrap();
    let datos = buscar_chat(&e, &chat, &id).and_then(|c| {
        let ev = e.mensaje(&c, &id)?.evento.as_ref()?;
        Some((c, ev.secreto.clone(), ev.creador_jid.clone()))
    });
    let Some((chat_real, secreto, creador)) = datos else {
        log::debug!("Edición de un evento que no tengo: {id}");
        return true;
    };
    let secreto = unhex(&secreto);
    let mios = mis_jids(&ctx.client, &e);
    let creadores = candidatos(&e, &creador, &mios);
    let editores = candidatos(&e, &editor, &mios);
    // Solo lo edita quien lo creó. (La clave del evento la tiene todo el grupo: que se pueda descifrar no
    // demuestra quién lo mandó.)
    if !editores.iter().any(|x| creadores.contains(x)) {
        log::warn!("evento {id}: se ignoró la edición de alguien que no lo creó");
        return true;
    }
    let mut nuevo: Option<wa::message::EventMessage> = None;
    'fuera: for c in &creadores {
        let Ok(cj) = c.parse::<Jid>() else { continue };
        for ed in &editores {
            let Ok(ej) = ed.parse::<Jid>() else { continue };
            if let Ok(m) = decrypt_secret_encrypted(&payload, &iv, &secreto, SecretEncKind::EventEdit, &id, &cj, &ej) {
                // Lo descifrado es un protocolMessage con `edited_message`; por si acaso
                // aceptamos también el evento directamente.
                let em = m
                    .protocol_message
                    .as_option()
                    .and_then(|p| p.edited_message.as_option())
                    .and_then(|x| x.get_base_message().event_message.as_option().cloned())
                    .or_else(|| m.event_message.as_option().cloned());
                nuevo = em;
                break 'fuera;
            }
        }
    }
    match nuevo {
        Some(em) => {
            con_evento(&mut e, &chat_real, &id, |ev| aplicar_mensaje(ev, &em));
        }
        None => log::warn!("evento {id}: no se pudo descifrar la edición de {editor}"),
    }
    drop(e);
    estado::redibujar();
    true
}

/// Reintenta descifrar las respuestas que quedaron sin descifrar (p. ej. cuando antes no se
/// conocía el LID de quien respondió). Se puede llamar al abrir el chat o al reconectar.
pub fn reintentar(client: &Client, estado: &Compartido, chat: &str, id: &str) {
    let mut e = estado.lock().unwrap();
    let Some(ev) = e.mensaje(chat, id).and_then(|m| m.evento.as_ref()) else { return };
    let faltan: Vec<RespuestaGuardada> = ev.respuestas.iter().filter(|r| r.tipo.is_none()).cloned().collect();
    if faltan.is_empty() {
        return;
    }
    let secreto = unhex(&ev.secreto);
    let creador = ev.creador_jid.clone();
    let mios = mis_jids(client, &e);
    let creadores = candidatos(&e, &creador, &mios);
    let mut listos = Vec::new();
    for r in &faltan {
        let votantes = candidatos(&e, &r.votante_jid, &mios);
        if let Some((tipo, ts)) = descifrar_respuesta(r, &secreto, id, &creadores, &votantes) {
            listos.push((r.id.clone(), r.ts, tipo, ts));
        }
    }
    if listos.is_empty() {
        return;
    }
    con_evento(&mut e, chat, id, |ev| {
        for (rid, ts_viejo, tipo, ts) in listos {
            if let Some(r) = ev.respuestas.iter_mut().find(|r| r.id == rid && r.ts == ts_viejo && r.tipo.is_none()) {
                r.tipo = tipo;
                if let Some(ts) = ts.filter(|t| *t > 0) {
                    r.ts = ts;
                }
            }
        }
    });
    drop(e);
    estado::redibujar();
}

// ---------------------------------------------------------------------------
// Crear, responder, editar y cancelar
// ---------------------------------------------------------------------------

fn ubicacion_proto(ubicacion: &str) -> Option<wa::message::LocationMessage> {
    (!ubicacion.trim().is_empty()).then(|| {
        let mut l = wa::message::LocationMessage::default();
        l.name = Some(ubicacion.trim().to_string());
        l
    })
}

/// Crea un enlace de videollamada de WhatsApp ("https://call.whatsapp.com/video/…").
async fn crear_enlace_llamada(client: &Client) -> Option<String> {
    match client.voip().create_call_link(whatsapp_rust::voip::CallLinkMedia::Video).await {
        Ok(l) => Some(l.url()),
        Err(err) => {
            log::warn!("evento: no se pudo crear el enlace de llamada: {err}");
            estado::avisar_global("No se pudo crear el enlace de llamada de WhatsApp; el evento se envía sin él.".into());
            None
        }
    }
}

/// Crea y envía un evento. Devuelve el id del mensaje y el `Evento` (con su secreto).
pub async fn crear(client: &Arc<Client>, chat: &str, p: &Parametros) -> Result<(String, Evento), String> {
    let jid: Jid = chat.parse().map_err(|_| "chat inválido".to_string())?;
    let enlace = if p.llamada { crear_enlace_llamada(client).await } else { None };
    let descripcion = p.descripcion.trim().to_string();
    let params = whatsapp_rust::EventCreationParams::builder()
        .name(p.nombre.trim().to_string())
        .maybe_description((!descripcion.is_empty()).then(|| descripcion.clone()))
        .start_time(p.inicio)
        .maybe_end_time(p.fin)
        .maybe_location(ubicacion_proto(&p.ubicacion))
        .maybe_join_link(enlace.clone())
        // Campos que WhatsApp Web siempre manda (algunos teléfonos descartan el evento si faltan).
        .extra_guests_allowed(false)
        .is_scheduled_call(false)
        .build();
    let creado = client.events().create(jid, params).await.map_err(|e| format!("No se pudo crear el evento: {e}"))?;
    let id = creado.send_result().message_id.to_string();
    log::info!("evento enviado: id={id} chat={chat}");
    let ev = Evento {
        nombre: p.nombre.trim().to_string(),
        descripcion,
        inicio: p.inicio,
        fin: p.fin,
        ubicacion: (!p.ubicacion.trim().is_empty()).then(|| p.ubicacion.trim().to_string()),
        enlace_llamada: enlace,
        cancelado: false,
        secreto: hex(creado.secret().as_bytes()),
        creador_jid: creado.creator().to_non_ad_string(),
        ..Default::default()
    };
    Ok((id, ev))
}

/// Responde a un evento ("going" / "not_going" / "maybe"). Se ve al instante; si el envío
/// falla se deshace y se avisa.
pub async fn responder(client: &Arc<Client>, estado: &Compartido, chat: &str, id: &str, tipo: String) {
    let ts = ahora_ms();
    let id_local = format!("local-{ts}");
    let datos = {
        let mut e = estado.lock().unwrap();
        let Some(chat_real) = buscar_chat(&e, chat, id) else {
            e.aviso = Some("No se encontró el evento".into());
            drop(e);
            estado::redibujar();
            return;
        };
        let (secreto, creador) = match e.mensaje(&chat_real, id).and_then(|m| m.evento.as_ref()) {
            Some(ev) => (ev.secreto.clone(), ev.creador_jid.clone()),
            None => return,
        };
        if secreto.is_empty() {
            e.aviso = Some("No se puede responder a este evento desde este dispositivo".into());
            drop(e);
            estado::redibujar();
            return;
        }
        let yo = e.datos.yo.clone();
        let r = RespuestaGuardada { id: id_local.clone(), votante_jid: yo, mio: true, ts, tipo: Some(tipo.clone()), ..Default::default() };
        con_evento(&mut e, &chat_real, id, |ev| ev.respuestas.push(r));
        (chat_real, secreto, creador)
    };
    estado::redibujar();
    let (chat_real, secreto, creador) = datos;

    let res = async {
        let chat_jid: Jid = chat_real.parse().map_err(|_| "chat inválido".to_string())?;
        let creador_jid: Jid = creador.parse().map_err(|_| "creador inválido".to_string())?;
        client
            .events()
            .respond_raw(chat_jid, id, &creador_jid, &unhex(&secreto), tipo_a_proto(&tipo), None)
            .await
            .map(|r| r.message_id.to_string())
            .map_err(|e| format!("No se pudo responder al evento: {e}"))
    }
    .await;

    let mut e = estado.lock().unwrap();
    match res {
        Ok(id_resp) => {
            con_evento(&mut e, &chat_real, id, |ev| {
                if let Some(r) = ev.respuestas.iter_mut().find(|r| r.id == id_local) {
                    r.id = id_resp;
                }
            });
        }
        Err(err) => {
            log::warn!("evento {id}: {err}");
            con_evento(&mut e, &chat_real, id, |ev| ev.respuestas.retain(|r| r.id != id_local));
            e.aviso = Some(err);
        }
    }
    drop(e);
    estado::redibujar();
}

/// Edita un evento mío (o lo cancela si `cancelar`): manda un `secret_encrypted_message`
/// EVENT_EDIT con el `EventMessage` completo, cifrado con el secreto del evento (lo mismo
/// que hace WhatsApp Web). Si sale bien, aplica el cambio en local.
pub async fn editar(client: &Arc<Client>, estado: &Compartido, chat: &str, id: &str, p: Parametros, cancelar: bool) {
    let datos = {
        let e = estado.lock().unwrap();
        buscar_chat(&e, chat, id).and_then(|c| {
            let m = e.mensaje(&c, id)?;
            let ev = m.evento.as_ref()?;
            Some((c, m.de_mi, ev.secreto.clone(), ev.enlace_llamada.clone()))
        })
    };
    let Some((chat_real, mio, secreto, enlace_viejo)) = datos else {
        estado::avisar_global("No se encontró el evento".into());
        return;
    };
    if !mio {
        estado::avisar_global("Solo quien creó el evento puede editarlo".into());
        return;
    }
    let secreto = unhex(&secreto);
    if secreto.len() != 32 {
        estado::avisar_global("No se puede editar este evento desde este dispositivo".into());
        return;
    }
    // Enlace de llamada: se conserva el que había; si se activó ahora, se crea uno.
    let enlace = match (p.llamada, enlace_viejo) {
        (true, Some(l)) => Some(l),
        (true, None) if !cancelar => crear_enlace_llamada(client).await,
        _ => None,
    };
    let descripcion = p.descripcion.trim().to_string();
    let mut em = wa::message::EventMessage::default();
    em.name = Some(p.nombre.trim().to_string());
    em.description = (!descripcion.is_empty()).then(|| descripcion.clone());
    em.location = ubicacion_proto(&p.ubicacion).into();
    em.join_link = enlace.clone();
    em.start_time = Some(p.inicio);
    em.end_time = p.fin;
    em.extra_guests_allowed = Some(false);
    em.is_schedule_call = Some(false);
    em.is_canceled = Some(cancelar);
    let mut contenido = wa::Message::default();
    contenido.event_message = Some(em.clone()).into();

    let res = async {
        let chat_jid: Jid = chat_real.parse().map_err(|_| "chat inválido".to_string())?;
        client
            .edit_message_encrypted_raw(chat_jid, id.to_string(), &secreto, contenido)
            .await
            .map_err(|e| format!("No se pudo {} el evento: {e}", if cancelar { "cancelar" } else { "editar" }))
    }
    .await;

    match res {
        Ok(_) => {
            let mut e = estado.lock().unwrap();
            con_evento(&mut e, &chat_real, id, |ev| aplicar_mensaje(ev, &em));
            drop(e);
            estado::redibujar();
        }
        Err(err) => {
            log::warn!("evento {id}: {err}");
            estado::avisar_global(err);
        }
    }
}

/// Cancela un evento mío (edición con `is_canceled = true`, mismos datos).
pub async fn cancelar(client: &Arc<Client>, estado: &Compartido, chat: &str, id: &str) {
    let p = {
        let e = estado.lock().unwrap();
        buscar_chat(&e, chat, id).and_then(|c| e.mensaje(&c, id)?.evento.as_ref().map(Parametros::de))
    };
    match p {
        Some(p) => editar(client, estado, chat, id, p, true).await,
        None => estado::avisar_global("No se encontró el evento".into()),
    }
}

// ---------------------------------------------------------------------------
// Calendario (.ics) y mapas
// ---------------------------------------------------------------------------

fn escapar_ics(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\n', "\\n")
}

fn fecha_ics(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0).map(|t| t.format("%Y%m%dT%H%M%SZ").to_string()).unwrap_or_default()
}

/// Guarda el evento como .ics en ~/Descargas y lo abre con el programa del sistema.
pub fn anadir_al_calendario(id: &str, ev: &Evento) -> Result<std::path::PathBuf, String> {
    let fin = ev.fin.unwrap_or(ev.inicio + 3600);
    let mut s = String::new();
    s.push_str("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//WhatsApp Rust//ES\r\nBEGIN:VEVENT\r\n");
    s.push_str(&format!("UID:{}@whatsapp-rust\r\n", estado::seguro(id)));
    s.push_str(&format!("DTSTAMP:{}\r\n", fecha_ics(chrono::Utc::now().timestamp())));
    s.push_str(&format!("DTSTART:{}\r\n", fecha_ics(ev.inicio)));
    s.push_str(&format!("DTEND:{}\r\n", fecha_ics(fin)));
    s.push_str(&format!("SUMMARY:{}\r\n", escapar_ics(&ev.nombre)));
    let mut desc = ev.descripcion.clone();
    if let Some(l) = &ev.enlace_llamada {
        if !desc.is_empty() {
            desc.push_str("\n\n");
        }
        desc.push_str(l);
    }
    if !desc.is_empty() {
        s.push_str(&format!("DESCRIPTION:{}\r\n", escapar_ics(&desc)));
    }
    if let Some(u) = &ev.ubicacion {
        s.push_str(&format!("LOCATION:{}\r\n", escapar_ics(u)));
    }
    if ev.cancelado {
        s.push_str("STATUS:CANCELLED\r\n");
    }
    s.push_str("END:VEVENT\r\nEND:VCALENDAR\r\n");
    let dir = dirs::download_dir().or_else(|| dirs::home_dir().map(|h| h.join("Descargas"))).ok_or("No se encontró la carpeta Descargas")?;
    let _ = std::fs::create_dir_all(&dir);
    let nombre: String = ev.nombre.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
    let nombre = if nombre.trim().is_empty() { "evento".to_string() } else { nombre.trim().to_string() };
    let ruta = dir.join(format!("{nombre}.ics"));
    std::fs::write(&ruta, s).map_err(|e| format!("No se pudo guardar el evento: {e}"))?;
    if let Err(e) = open::that_detached(&ruta) {
        log::warn!("no se pudo abrir {}: {e}", ruta.display());
    }
    Ok(ruta)
}

/// Codifica un texto para una URL (RFC 3986).
fn codificar_url(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Abre la ubicación en Google Maps (navegador).
pub fn ver_en_maps(ubicacion: &str) {
    let url = format!("https://www.google.com/maps/search/?api=1&query={}", codificar_url(ubicacion));
    if let Err(e) = open::that_detached(url) {
        estado::avisar_global(format!("No se pudo abrir el navegador: {e}"));
    }
}

// ---------------------------------------------------------------------------
// Fechas en español
// ---------------------------------------------------------------------------

pub const MESES: [&str; 12] = [
    "enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre",
];

pub const DIAS: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];

/// "7:30 PM".
pub fn hora_pm(t: &chrono::DateTime<chrono::Local>) -> String {
    use chrono::Timelike;
    let (pm, h) = t.hour12();
    format!("{}:{:02} {}", h, t.minute(), if pm { "PM" } else { "AM" })
}

/// "Hoy a la(s) 7:30 PM", "Mañana a la(s) 7:30 PM", "Ayer a la(s) …",
/// "lunes 15 de diciembre a la(s) 7:30 PM" (con el año si no es el actual).
pub fn fecha_relativa(ts: i64) -> String {
    use chrono::{Datelike, TimeZone};
    let Some(t) = chrono::Local.timestamp_opt(ts, 0).single() else { return String::new() };
    let hoy = chrono::Local::now().date_naive();
    let dias = (t.date_naive() - hoy).num_days();
    let hora = hora_pm(&t);
    match dias {
        0 => format!("Hoy a la(s) {hora}"),
        1 => format!("Mañana a la(s) {hora}"),
        -1 => format!("Ayer a la(s) {hora}"),
        _ => {
            let dia = DIAS[t.weekday().num_days_from_monday() as usize];
            let mes = MESES[t.month0() as usize];
            if t.year() == hoy.year() {
                format!("{dia} {} de {mes} a la(s) {hora}", t.day())
            } else {
                format!("{dia} {} de {mes} de {} a la(s) {hora}", t.day(), t.year())
            }
        }
    }
}

/// Rango completo para el panel de detalles: inicio y, si hay, fin.
pub fn rango(ev: &Evento) -> String {
    let mut s = fecha_relativa(ev.inicio);
    if let Some(f) = ev.fin {
        use chrono::TimeZone;
        let mismo_dia = match (chrono::Local.timestamp_opt(ev.inicio, 0).single(), chrono::Local.timestamp_opt(f, 0).single()) {
            (Some(a), Some(b)) => a.date_naive() == b.date_naive(),
            _ => false,
        };
        if mismo_dia {
            if let Some(b) = chrono::Local.timestamp_opt(f, 0).single() {
                s.push_str(&format!(" – {}", hora_pm(&b)));
            }
        } else {
            s.push_str(&format!(" – {}", fecha_relativa(f)));
        }
    }
    s
}

/// El evento ya empezó (o terminó): la fecha se pinta en gris en vez de verde.
pub fn ya_paso(ev: &Evento) -> bool {
    let ahora = chrono::Utc::now().timestamp();
    ev.fin.unwrap_or(ev.inicio) < ahora
}
