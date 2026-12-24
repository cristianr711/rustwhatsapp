//! Administrar grupos (asunto, descripción, foto, miembros, enlace de invitación) y fijar mensajes.

use std::path::PathBuf;
use std::sync::Arc;

use whatsapp_rust::prelude::*;
use whatsapp_rust::{
    GroupDescription, GroupSubject, MemberAddMode, MemberLinkMode, MemberShareHistoryMode, MembershipApprovalMode, PinDuration, PreviousDescription,
};

use crate::estado::{self, Compartido, Estado, Fijado};

/// Un cambio en un grupo.
#[derive(Clone, Debug)]
pub enum Cambio {
    Asunto(String),
    Descripcion(String),
    Foto(PathBuf),
    Anadir(Vec<String>),
    Quitar(Vec<String>),
    /// Nombrar (`true`) o quitar (`false`) administradores.
    Admin(Vec<String>, bool),
    /// Pedir el enlace de invitación (`true` = anular el actual y crear otro).
    Enlace(bool),
    /// Qué pueden hacer los miembros que no son administradores.
    Permiso(Permiso, bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permiso {
    /// Cambiar el nombre, la foto, la descripción…
    Editar,
    Enviar,
    Anadir,
    Enlace,
    Historial,
    /// Este es al revés: `true` = un admin tiene que aprobar a quien quiera entrar.
    Aprobar,
}

impl estado::InfoGrupo {
    pub fn permiso(&self, p: Permiso) -> bool {
        match p {
            Permiso::Editar => !self.solo_admins_editan,
            Permiso::Enviar => !self.solo_admins_envian,
            Permiso::Anadir => self.miembros_anaden,
            Permiso::Enlace => self.miembros_enlace,
            Permiso::Historial => self.miembros_historial,
            Permiso::Aprobar => self.aprobar,
        }
    }

    pub fn poner_permiso(&mut self, p: Permiso, si: bool) {
        match p {
            Permiso::Editar => self.solo_admins_editan = !si,
            Permiso::Enviar => self.solo_admins_envian = !si,
            Permiso::Anadir => self.miembros_anaden = si,
            Permiso::Enlace => self.miembros_enlace = si,
            Permiso::Historial => self.miembros_historial = si,
            Permiso::Aprobar => self.aprobar = si,
        }
    }
}

fn jids(v: &[String]) -> Result<Vec<Jid>, String> {
    v.iter().map(|j| j.parse::<Jid>().map_err(|_| format!("identificador no válido: {j}"))).collect()
}

pub async fn cambiar(client: Arc<Client>, estado: Compartido, grupo: String, c: Cambio) -> Result<(), String> {
    let g: Jid = grupo.parse().map_err(|_| "grupo no válido".to_string())?;
    let grupos = client.groups();
    let error = |e: whatsapp_rust::GroupError| explicar(&e.to_string());
    match c {
        Cambio::Permiso(p, si) => {
            match p {
                Permiso::Editar => grupos.set_locked(g, !si).await,
                Permiso::Enviar => grupos.set_announce(g, !si).await,
                Permiso::Anadir => grupos.set_member_add_mode(g, if si { MemberAddMode::AllMemberAdd } else { MemberAddMode::AdminAdd }).await,
                Permiso::Enlace => grupos.set_member_link_mode(&g, if si { MemberLinkMode::AllMemberLink } else { MemberLinkMode::AdminLink }).await,
                Permiso::Historial => {
                    let modo = if si { MemberShareHistoryMode::AllMemberShare } else { MemberShareHistoryMode::AdminShare };
                    grupos.set_member_share_history_mode(&g, modo).await
                }
                Permiso::Aprobar => grupos.set_membership_approval(g, if si { MembershipApprovalMode::On } else { MembershipApprovalMode::Off }).await,
            }
            .map_err(error)?;
            if let Some(i) = estado.lock().unwrap().info_grupos.get_mut(&grupo) {
                i.poner_permiso(p, si);
            }
        }
        Cambio::Asunto(t) => {
            let t = t.trim().to_string();
            grupos.set_subject(g, GroupSubject::new(t.clone()).map_err(|e| e.to_string())?).await.map_err(error)?;
            let mut e = estado.lock().unwrap();
            e.chat_mut(&grupo).nombre = Some(t.clone());
            if let Some(i) = e.info_grupos.get_mut(&grupo) {
                i.asunto = t;
            }
        }
        Cambio::Descripcion(t) => {
            let t = t.trim().to_string();
            let d = if t.is_empty() { None } else { Some(GroupDescription::new(t.clone()).map_err(|e| e.to_string())?) };
            grupos.set_description(g, d, PreviousDescription::Resolve).await.map_err(error)?;
            if let Some(i) = estado.lock().unwrap().info_grupos.get_mut(&grupo) {
                i.descripcion = t;
            }
        }
        Cambio::Foto(ruta) => {
            let jpeg = tokio::task::spawn_blocking(move || crate::media::foto_de_perfil(&ruta)).await.map_err(|e| e.to_string())??;
            grupos.set_profile_picture(g, jpeg).await.map_err(error)?;
            let _ = std::fs::remove_file(estado::ruta_avatar(&grupo));
            estado.lock().unwrap().avatares.remove(&grupo);
        }
        Cambio::Anadir(v) => {
            let r = grupos.add_participants(g, &jids(&v)?).await.map_err(error)?;
            // Quien solo deja que lo añadan sus contactos responde con error: hay que invitarlo.
            let fallaron = r.iter().filter(|x| !x.is_ok()).count();
            let entraron: Vec<String> = r.iter().filter(|x| x.is_ok()).map(|x| x.phone_number.as_ref().unwrap_or(&x.jid).to_non_ad_string()).collect();
            let mut e = estado.lock().unwrap();
            let nuevos: Vec<String> = entraron.iter().map(|j| e.normalizar(j)).collect();
            if let Some(i) = e.info_grupos.get_mut(&grupo) {
                for j in nuevos {
                    if !i.participantes.iter().any(|(x, _)| *x == j) {
                        i.participantes.push((j, false));
                    }
                }
            }
            e.aviso = Some(match (entraron.len(), fallaron) {
                (n, 0) if n == 1 => "Se añadió al grupo".into(),
                (n, 0) => format!("Se añadieron {n} personas al grupo"),
                (0, _) => "No se pudo añadir: su privacidad no lo permite. Envíale el enlace de invitación.".into(),
                (n, f) => format!("Se añadieron {n}. A {f} no se las puede añadir por su privacidad: envíales el enlace de invitación."),
            });
        }
        Cambio::Quitar(v) => {
            let r = grupos.remove_participants(g, &jids(&v)?).await.map_err(error)?;
            comprobar(&r)?;
            if let Some(i) = estado.lock().unwrap().info_grupos.get_mut(&grupo) {
                i.participantes.retain(|(x, _)| !v.contains(x));
            }
        }
        Cambio::Admin(v, si) => {
            let j = jids(&v)?;
            let r = if si { grupos.promote_participants(g, &j).await } else { grupos.demote_participants(g, &j).await }.map_err(error)?;
            comprobar(&r)?;
            if let Some(i) = estado.lock().unwrap().info_grupos.get_mut(&grupo) {
                i.participantes.iter_mut().filter(|(x, _)| v.contains(x)).for_each(|p| p.1 = si);
            }
        }
        Cambio::Enlace(renovar) => {
            let l = grupos.get_invite_link(g, renovar).await.map_err(error)?;
            let l = if l.starts_with("http") { l } else { format!("https://chat.whatsapp.com/{l}") };
            let mut e = estado.lock().unwrap();
            e.enlaces_grupo.insert(grupo, l);
            if renovar {
                e.aviso = Some("Enlace restablecido: el anterior ya no sirve".into());
            }
        }
    }
    estado::redibujar();
    Ok(())
}

fn comprobar(r: &[whatsapp_rust::ParticipantChangeResponse]) -> Result<(), String> {
    match r.iter().find(|x| !x.is_ok()) {
        Some(x) => Err(explicar(x.error.as_deref().unwrap_or("el servidor lo rechazó"))),
        None => Ok(()),
    }
}

/// Los errores del servidor, en cristiano.
fn explicar(e: &str) -> String {
    let b = e.to_lowercase();
    if b.contains("403") || b.contains("forbidden") || b.contains("not-authorized") || b.contains("401") {
        "solo los administradores pueden hacerlo".into()
    } else if b.contains("not connected") {
        "no hay conexión".into()
    } else if b.contains("429") || b.contains("rate") {
        "demasiados cambios seguidos; espera un momento".into()
    } else {
        e.to_string()
    }
}

// ---------------------------------------------------------------------------
// Comunidades
// ---------------------------------------------------------------------------

/// Lee las comunidades en las que estoy y sus grupos.
pub async fn cargar_comunidades(client: &Arc<Client>, estado: &Compartido) {
    let lista = match client.community().list_participating().await {
        Ok(l) => l,
        Err(e) => {
            log::warn!("no se pudieron cargar las comunidades: {e}");
            return;
        }
    };
    let mut comunidades = Vec::new();
    for c in lista {
        let grupos = match client.community().get_subgroups(&c.id).await {
            Ok(v) => v
                .into_iter()
                .filter(|g| !g.is_hidden_group)
                .map(|g| estado::GrupoComunidad { jid: g.id.to_non_ad_string(), nombre: g.subject, miembros: g.participant_count.unwrap_or(0), avisos: g.is_default_sub_group })
                .collect(),
            Err(e) => {
                log::warn!("grupos de la comunidad: {e}");
                Vec::new()
            }
        };
        comunidades.push(estado::Comunidad { jid: c.id.to_non_ad_string(), nombre: c.subject.unwrap_or_default(), grupos });
    }
    let mut e = estado.lock().unwrap();
    if e.datos.comunidades != comunidades {
        e.datos.comunidades = comunidades;
        e.sucio = true;
    }
    drop(e);
    estado::redibujar();
}

pub async fn crear_comunidad(client: Arc<Client>, estado: Compartido, nombre: String, descripcion: String) -> Result<(), String> {
    let mut o = whatsapp_rust::CreateCommunityOptions::new(nombre.trim()).map_err(|e| e.to_string())?;
    if !descripcion.trim().is_empty() {
        o = o.with_description(GroupDescription::new(descripcion.trim()).map_err(|e| e.to_string())?);
    }
    client.community().create(o).await.map_err(|e| explicar(&e.to_string()))?;
    estado.lock().unwrap().aviso = Some(format!("Se creó la comunidad \"{}\"", nombre.trim()));
    cargar_comunidades(&client, &estado).await;
    Ok(())
}

// ---------------------------------------------------------------------------
// Mensajes fijados
// ---------------------------------------------------------------------------

/// Duraciones que ofrece WhatsApp: (texto, segundos).
pub const DURACIONES: [(&str, i64); 3] = [("24 horas", 86_400), ("7 días", 604_800), ("30 días", 2_592_000)];

/// Fija un mensaje (`segundos > 0`) o lo desfija (0), para todos.
pub async fn fijar(client: Arc<Client>, estado: Compartido, chat: String, id: String, autor: String, de_mi: bool, segundos: i64) -> Result<(), String> {
    let j: Jid = chat.parse().map_err(|_| "chat no válido".to_string())?;
    let a: Option<Jid> = if de_mi || autor.is_empty() { None } else { autor.parse().ok() };
    let mid = MessageId::new(id.as_str()).map_err(|e| e.to_string())?;
    let r = MessageRef::new(&j, mid, a.as_ref(), de_mi).map_err(|e| e.to_string())?;
    if segundos > 0 {
        let d = match segundos {
            86_400 => PinDuration::Hours24,
            604_800 => PinDuration::Days7,
            _ => PinDuration::Days30,
        };
        client.pin_message(&r, d).await.map_err(|e| explicar(&e.to_string()))?;
    } else {
        client.unpin_message(&r).await.map_err(|e| explicar(&e.to_string()))?;
    }
    anotar_fijado(&mut estado.lock().unwrap(), &chat, &id, segundos);
    estado::redibujar();
    Ok(())
}

/// Apunta (o quita) un mensaje fijado. WhatsApp permite tres a la vez.
pub fn anotar_fijado(e: &mut Estado, chat: &str, id: &str, segundos: i64) {
    let ahora = chrono::Utc::now().timestamp();
    let c = e.chat_mut(chat);
    c.mensajes_fijados.retain(|f| f.id != id && f.hasta > ahora);
    if segundos > 0 {
        c.mensajes_fijados.push(Fijado { id: id.to_string(), hasta: ahora + segundos });
        let sobran = c.mensajes_fijados.len().saturating_sub(3);
        c.mensajes_fijados.drain(..sobran);
    }
}

/// Si el mensaje recibido fija o desfija otro, lo aplica. Devuelve `true` si lo era.
pub fn manejar_fijado(estado: &Compartido, ctx: &MessageContext) -> bool {
    use wa::message::pin_in_chat_message::Type;
    let base = ctx.message.get_base_message();
    let Some(p) = base.pin_in_chat_message.as_option() else { return false };
    let Some(id) = p.key.as_option().and_then(|k| k.id.clone()) else { return true };
    let dura = [&ctx.message.message_context_info, &base.message_context_info].iter().find_map(|c| c.as_option()?.message_add_on_duration_in_secs);
    let segundos = if matches!(p.r#type, Some(Type::UNPIN_FOR_ALL)) { 0 } else { dura.map(|d| d as i64).unwrap_or(604_800) };
    anotar_fijado(&mut estado.lock().unwrap(), &ctx.info.source.chat.to_non_ad_string(), &id, segundos);
    estado::redibujar();
    true
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::estado::Datos;

    #[test]
    fn maximo_tres_fijados_y_sin_repetir() {
        let mut e = Estado::nuevo(Datos::default());
        for id in ["a", "b", "a", "c", "d"] {
            anotar_fijado(&mut e, "1@g.us", id, 86_400);
        }
        let ids = |e: &Estado| e.datos.chats["1@g.us"].mensajes_fijados.iter().map(|f| f.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&e), ["a", "c", "d"]);
        anotar_fijado(&mut e, "1@g.us", "c", 0);
        assert_eq!(ids(&e), ["a", "d"]);
    }

    #[test]
    fn errores_entendibles() {
        assert_eq!(explicar("IQ failed: 403 forbidden"), "solo los administradores pueden hacerlo");
        assert_eq!(explicar("otra cosa"), "otra cosa");
    }
}
