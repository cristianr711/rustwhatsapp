//! Encuestas: modelo guardado en cada `Mensaje`, votos que llegan por la red
//! (cifrados) o en el historial (ya descifrados), recálculo de resultados y votar.
//!
//! Cómo funciona el cifrado de los votos (WhatsApp): cada encuesta lleva un
//! `message_secret` (en `message_context_info`). Cada voto es un
//! `poll_update_message` con la clave de la encuesta y un `vote` cifrado
//! (AES-GCM con una clave derivada de: secreto + id de la encuesta + creador + votante).
//! Lo descifrado es la lista de SHA-256 de los nombres de las opciones elegidas.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use whatsapp_rust::prelude::*;
use whatsapp_rust::wacore::poll::{PollVoteCiphertext, compute_option_hash};

use crate::estado::{self, Compartido, Estado};
use crate::media::hex;

/// Un voto tal como llegó (cifrado) o como vino del historial (ya descifrado).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct VotoGuardado {
    /// Id del mensaje del voto (para no contarlo dos veces). Puede estar vacío (historial).
    #[serde(default)]
    pub id: String,
    /// jid del votante tal como llegó (puede ser @lid): hace falta para descifrar.
    pub votante_jid: String,
    /// El voto es mío (desde este dispositivo o desde el teléfono).
    #[serde(default)]
    pub mio: bool,
    /// Voto cifrado (hex). Vacíos si el voto vino ya descifrado.
    #[serde(default)]
    pub enc_payload: String,
    #[serde(default)]
    pub enc_iv: String,
    /// SHA-256 (hex) de las opciones elegidas. `None` = aún no se pudo descifrar.
    /// Lista vacía = el votante quitó su voto.
    #[serde(default)]
    pub hashes: Option<Vec<String>>,
    /// Milisegundos (para quedarnos con el último voto de cada persona).
    #[serde(default)]
    pub ts: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Encuesta {
    pub pregunta: String,
    pub opciones: Vec<String>,
    /// `selectable_options_count != 1`.
    #[serde(default)]
    pub seleccion_multiple: bool,
    /// `message_secret` de la encuesta en hex (vacío = no se puede votar ni descifrar).
    #[serde(default)]
    pub secreto: String,
    /// jid del creador tal como llegó (puede ser @lid; el mío si la creé yo).
    #[serde(default)]
    pub creador_jid: String,
    #[serde(default)]
    pub votos: Vec<VotoGuardado>,
    /// (opción, votantes). Votante normalizado a número; "" = yo. Mismo orden que `opciones`.
    #[serde(default)]
    pub resultados: Vec<(String, Vec<String>)>,
    /// Lo que yo tengo marcado ahora.
    #[serde(default)]
    pub mi_seleccion: Vec<String>,
}

impl Encuesta {
    /// Personas distintas que votaron (al menos una opción).
    pub fn total_votantes(&self) -> usize {
        let mut v: Vec<&String> = self.resultados.iter().flat_map(|(_, q)| q.iter()).collect();
        v.sort();
        v.dedup();
        v.len()
    }

    /// Votantes de una opción (por su nombre).
    pub fn votantes_de(&self, opcion: &str) -> &[String] {
        self.resultados
            .iter()
            .find(|(o, _)| o == opcion)
            .map(|(_, v)| v.as_slice())
            .unwrap_or(&[])
    }
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .filter_map(|i| s.get(i * 2..i * 2 + 2).and_then(|x| u8::from_str_radix(x, 16).ok()))
        .collect()
}

fn hash_opcion(nombre: &str) -> String {
    hex(&compute_option_hash(nombre))
}

fn ahora_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Texto corto con que se ve la encuesta en la lista de chats ("📊 pregunta").
pub fn texto_corto(pregunta: &str) -> String {
    format!("📊 {pregunta}")
}

// ---------------------------------------------------------------------------
// Lectura de los mensajes de creación
// ---------------------------------------------------------------------------

/// Arma la `Encuesta` de un mensaje de creación (v1, v2, v3 o v5). `None` si no es encuesta.
/// `creador_jid`: quien la creó (raw, puede ser @lid).
pub fn desde_mensaje(msg: &wa::Message, creador_jid: &str) -> Option<Encuesta> {
    let base = msg.get_base_message();
    let p = [
        &base.poll_creation_message,
        &base.poll_creation_message_v2,
        &base.poll_creation_message_v3,
        &base.poll_creation_message_v5,
    ]
    .into_iter()
    .find_map(|p| p.as_option())?;
    let opciones: Vec<String> = p.options.iter().filter_map(|o| o.option_name.clone()).collect();
    // El secreto viaja en el mensaje externo; por si acaso miramos también el base.
    let secreto = msg
        .message_context_info
        .as_option()
        .and_then(|c| c.message_secret.clone())
        .or_else(|| base.message_context_info.as_option().and_then(|c| c.message_secret.clone()))
        .map(|s| hex(&s))
        .unwrap_or_default();
    let resultados = opciones.iter().map(|o| (o.clone(), Vec::new())).collect();
    Some(Encuesta {
        pregunta: p.name.clone().unwrap_or_default(),
        seleccion_multiple: p.selectable_options_count.unwrap_or(0) != 1,
        opciones,
        secreto,
        creador_jid: creador_jid.to_string(),
        votos: Vec::new(),
        resultados,
        mi_seleccion: Vec::new(),
    })
}

/// Encuesta de un mensaje recibido en vivo (llamar en `manejar_mensaje`).
pub fn desde_recibido(e: &Estado, ctx: &MessageContext) -> Option<Encuesta> {
    let src = &ctx.info.source;
    let creador = if src.is_from_me && src.sender.user.is_empty() {
        e.datos.yo.clone()
    } else {
        src.sender.to_non_ad_string()
    };
    desde_mensaje(&ctx.message, &creador)
}

/// Encuesta de un mensaje del historial, con los votos que el teléfono ya descifró
/// (`wmi.poll_updates`). Llamar en `desde_historial`.
pub fn desde_historial(e: &Estado, wmi: &wa::WebMessageInfo) -> Option<Encuesta> {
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
    let mut enc = desde_mensaje(msg, &creador)?;
    for pu in &wmi.poll_updates {
        let Some(k) = pu.poll_update_message_key.as_option() else { continue };
        let Some(v) = pu.vote.as_option() else { continue };
        let mio = k.from_me.unwrap_or(false);
        let votante = if mio {
            e.datos.yo.clone()
        } else {
            k.participant.clone().or_else(|| k.remote_jid.clone()).unwrap_or_default()
        };
        enc.votos.push(VotoGuardado {
            id: k.id.clone().unwrap_or_default(),
            votante_jid: votante,
            mio,
            enc_payload: String::new(),
            enc_iv: String::new(),
            hashes: Some(v.selected_options.iter().map(|h| hex(h)).collect()),
            ts: pu.sender_timestamp_ms.or(pu.server_timestamp_ms).unwrap_or(0),
        });
    }
    recalcular(e, &mut enc);
    Some(enc)
}

// ---------------------------------------------------------------------------
// Resultados
// ---------------------------------------------------------------------------

/// Recalcula `resultados` y `mi_seleccion` con los votos ya descifrados.
/// El último voto de cada persona reemplaza a los anteriores; lista vacía = quitó su voto.
pub fn recalcular(e: &Estado, enc: &mut Encuesta) {
    let mut votos: Vec<&VotoGuardado> = enc.votos.iter().filter(|v| v.hashes.is_some()).collect();
    votos.sort_by_key(|v| v.ts);
    // Último voto de cada votante (clave: "" = yo, si no el jid normalizado a número).
    let mut ultimo: Vec<(String, &Vec<String>)> = Vec::new();
    for v in votos {
        let quien = if v.mio || (!e.datos.yo.is_empty() && e.normalizar(&v.votante_jid) == e.datos.yo) {
            String::new()
        } else {
            e.normalizar(&v.votante_jid)
        };
        let Some(h) = v.hashes.as_ref() else { continue };
        ultimo.retain(|(q, _)| *q != quien);
        ultimo.push((quien, h));
    }
    let hashes: Vec<String> = enc.opciones.iter().map(|o| hash_opcion(o)).collect();
    let mut resultados: Vec<(String, Vec<String>)> = enc.opciones.iter().map(|o| (o.clone(), Vec::new())).collect();
    let mut mia = Vec::new();
    for (quien, hs) in &ultimo {
        for h in hs.iter() {
            if let Some(i) = hashes.iter().position(|x| x.eq_ignore_ascii_case(h)) {
                if !resultados[i].1.contains(quien) {
                    resultados[i].1.push(quien.clone());
                }
                if quien.is_empty() && !mia.contains(&enc.opciones[i]) {
                    mia.push(enc.opciones[i].clone());
                }
            }
        }
    }
    enc.resultados = resultados;
    enc.mi_seleccion = mia;
}

/// Chat (clave real) donde está la encuesta `id`: primero en `chat`, si no en todos.
fn buscar_chat(e: &Estado, chat: &str, id: &str) -> Option<String> {
    if e.mensaje(chat, id).is_some_and(|m| m.encuesta.is_some()) {
        return Some(e.normalizar(chat));
    }
    e.datos
        .chats
        .iter()
        .find(|(_, c)| c.mensajes.iter().rev().any(|m| m.id == id && m.encuesta.is_some()))
        .map(|(k, _)| k.clone())
}

/// Aplica `cambio` a la encuesta y recalcula los resultados. `false` si no existe.
fn con_encuesta(e: &mut Estado, chat: &str, id: &str, cambio: impl FnOnce(&mut Encuesta)) -> bool {
    let Some(mut enc) = e.mensaje_mut(chat, id).and_then(|m| m.encuesta.take()) else { return false };
    cambio(&mut enc);
    recalcular(e, &mut enc);
    if let Some(m) = e.mensaje_mut(chat, id) {
        m.encuesta = Some(enc);
    }
    true
}

/// Pone la encuesta a un mensaje que ya está en el estado (p. ej. la que acabo de crear).
pub fn poner_encuesta(estado: &Compartido, chat: &str, id: &str, enc: Encuesta) {
    let mut e = estado.lock().unwrap();
    if let Some(m) = e.mensaje_mut(chat, id) {
        m.encuesta = Some(enc);
    }
    drop(e);
    estado::redibujar();
}

// ---------------------------------------------------------------------------
// Votos en vivo
// ---------------------------------------------------------------------------

/// Si el mensaje es un voto (`poll_update_message`), lo guarda y recalcula en segundo plano.
/// Devuelve `true` si era un voto (no hay que mostrarlo como mensaje).
pub fn manejar_voto(estado: &Compartido, ctx: &MessageContext) -> bool {
    let base = ctx.message.get_base_message();
    let Some(pu) = base.poll_update_message.as_option() else { return false };
    let Some(id_encuesta) = pu.poll_creation_message_key.as_option().and_then(|k| k.id.clone()) else { return true };
    let Some(v) = pu.vote.as_option() else { return true };
    let src = &ctx.info.source;
    let voto = VotoGuardado {
        id: ctx.info.id.to_string(),
        votante_jid: src.sender.to_non_ad_string(),
        mio: src.is_from_me,
        enc_payload: v.enc_payload.as_deref().map(hex).unwrap_or_default(),
        enc_iv: v.enc_iv.as_deref().map(hex).unwrap_or_default(),
        hashes: None,
        ts: pu.sender_timestamp_ms.unwrap_or(ctx.info.timestamp.as_secs() * 1000),
    };
    let chat = src.chat.to_non_ad_string();
    let client = ctx.client.clone();
    let estado = estado.clone();
    tokio::spawn(async move { agregar_voto(&client, &estado, &chat, &id_encuesta, voto).await });
    true
}

/// Descifra un voto. `None` si no se pudo (secreto ausente, alias desconocido…).
async fn descifrar(client: &Arc<Client>, voto: &VotoGuardado, secreto: &str, id: &str, creador: &str) -> Option<Vec<String>> {
    let secreto = unhex(secreto);
    let payload = unhex(&voto.enc_payload);
    let iv = unhex(&voto.enc_iv);
    if secreto.is_empty() || payload.is_empty() || iv.is_empty() {
        return None;
    }
    let creador: Jid = creador.parse().ok()?;
    let votante: Jid = voto.votante_jid.parse().ok()?;
    let ct = PollVoteCiphertext { enc_payload: &payload, enc_iv: &iv };
    match client.polls().decrypt_vote_raw(ct, &secreto, id, &creador, &votante).await {
        Ok(hs) => Some(hs.iter().map(|h| hex(h)).collect()),
        Err(err) => {
            log::warn!("encuesta {id}: no se pudo descifrar el voto de {}: {err}", voto.votante_jid);
            None
        }
    }
}

async fn agregar_voto(client: &Arc<Client>, estado: &Compartido, chat: &str, id: &str, mut voto: VotoGuardado) {
    let datos = {
        let e = estado.lock().unwrap();
        buscar_chat(&e, chat, id).and_then(|c| {
            let enc = e.mensaje(&c, id)?.encuesta.as_ref()?;
            Some((c, enc.secreto.clone(), enc.creador_jid.clone()))
        })
    };
    let Some((chat_real, secreto, creador)) = datos else {
        log::debug!("Voto para una encuesta que no tengo: {id}");
        return;
    };
    voto.hashes = descifrar(client, &voto, &secreto, id, &creador).await;
    let mut e = estado.lock().unwrap();
    con_encuesta(&mut e, &chat_real, id, |enc| {
        if !voto.id.is_empty() && enc.votos.iter().any(|v| v.id == voto.id) {
            return;
        }
        enc.votos.push(voto);
    });
    drop(e);
    estado::redibujar();
}

/// Reintenta descifrar los votos que quedaron sin descifrar (p. ej. cuando antes no se
/// conocía el LID del votante). Se puede llamar al abrir el chat o al reconectar.
pub async fn reintentar(client: &Arc<Client>, estado: &Compartido, chat: &str, id: &str) {
    let datos = {
        let e = estado.lock().unwrap();
        e.mensaje(chat, id).and_then(|m| m.encuesta.as_ref()).map(|enc| {
            let faltan: Vec<VotoGuardado> = enc.votos.iter().filter(|v| v.hashes.is_none()).cloned().collect();
            (enc.secreto.clone(), enc.creador_jid.clone(), faltan)
        })
    };
    let Some((secreto, creador, faltan)) = datos else { return };
    if faltan.is_empty() {
        return;
    }
    let mut listos = Vec::new();
    for v in &faltan {
        if let Some(h) = descifrar(client, v, &secreto, id, &creador).await {
            listos.push((v.id.clone(), v.ts, h));
        }
    }
    if listos.is_empty() {
        return;
    }
    let mut e = estado.lock().unwrap();
    con_encuesta(&mut e, chat, id, |enc| {
        for (vid, ts, h) in listos {
            if let Some(v) = enc.votos.iter_mut().find(|v| v.id == vid && v.ts == ts && v.hashes.is_none()) {
                v.hashes = Some(h);
            }
        }
    });
    drop(e);
    estado::redibujar();
}

// ---------------------------------------------------------------------------
// Crear y votar
// ---------------------------------------------------------------------------

/// Crea y envía una encuesta. Devuelve el id del mensaje y la `Encuesta` (con su secreto).
pub async fn crear(client: &Arc<Client>, chat: &str, pregunta: &str, opciones: &[String], multiple: bool) -> Result<(String, Encuesta), String> {
    let jid: Jid = chat.parse().map_err(|_| "chat inválido".to_string())?;
    // Varias respuestas = poder marcar todas las opciones (la librería no acepta 0).
    let n = if multiple { opciones.len() as u32 } else { 1 };
    let creada = client
        .polls()
        .create(jid, pregunta, opciones, n)
        .await
        .map_err(|e| format!("No se pudo crear la encuesta: {e}"))?;
    let id = creada.send_result().message_id.to_string();
    let enc = Encuesta {
        pregunta: pregunta.to_string(),
        opciones: opciones.to_vec(),
        seleccion_multiple: multiple,
        secreto: hex(creada.secret().as_bytes()),
        creador_jid: creada.creator().to_non_ad_string(),
        votos: Vec::new(),
        resultados: opciones.iter().map(|o| (o.clone(), Vec::new())).collect(),
        mi_seleccion: Vec::new(),
    };
    Ok((id, enc))
}

/// Vota (o quita el voto, si `opciones` está vacío). Se ve al instante; si el envío
/// falla se deshace y se avisa.
pub async fn votar(client: &Arc<Client>, estado: &Compartido, chat: &str, id: &str, opciones: Vec<String>) {
    let ts = ahora_ms();
    let id_local = format!("local-{ts}");
    let datos = {
        let mut e = estado.lock().unwrap();
        let Some(chat_real) = buscar_chat(&e, chat, id) else {
            e.aviso = Some("No se encontró la encuesta".into());
            drop(e);
            estado::redibujar();
            return;
        };
        let (secreto, creador) = match e.mensaje(&chat_real, id).and_then(|m| m.encuesta.as_ref()) {
            Some(enc) => (enc.secreto.clone(), enc.creador_jid.clone()),
            None => return,
        };
        if secreto.is_empty() {
            e.aviso = Some("No se puede votar en esta encuesta desde este dispositivo".into());
            drop(e);
            estado::redibujar();
            return;
        }
        // Voto optimista: se ve antes de que responda el servidor.
        let yo = e.datos.yo.clone();
        let voto = VotoGuardado {
            id: id_local.clone(),
            votante_jid: yo,
            mio: true,
            hashes: Some(opciones.iter().map(|o| hash_opcion(o)).collect()),
            ts,
            ..Default::default()
        };
        con_encuesta(&mut e, &chat_real, id, |enc| enc.votos.push(voto));
        (chat_real, secreto, creador)
    };
    estado::redibujar();
    let (chat_real, secreto, creador) = datos;

    let res = async {
        let chat_jid: Jid = chat_real.parse().map_err(|_| "chat inválido".to_string())?;
        let creador_jid: Jid = creador.parse().map_err(|_| "creador inválido".to_string())?;
        client
            .polls()
            .vote_raw(chat_jid, id, &creador_jid, &unhex(&secreto), &opciones)
            .await
            .map(|r| r.message_id.to_string())
            .map_err(|e| format!("No se pudo votar: {e}"))
    }
    .await;

    let mut e = estado.lock().unwrap();
    match res {
        Ok(id_voto) => {
            con_encuesta(&mut e, &chat_real, id, |enc| {
                if let Some(v) = enc.votos.iter_mut().find(|v| v.id == id_local) {
                    v.id = id_voto;
                }
            });
        }
        Err(err) => {
            log::warn!("encuesta {id}: {err}");
            con_encuesta(&mut e, &chat_real, id, |enc| enc.votos.retain(|v| v.id != id_local));
            e.aviso = Some(err);
        }
    }
    drop(e);
    estado::redibujar();
}
