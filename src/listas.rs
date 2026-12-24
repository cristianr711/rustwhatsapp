//! Listas de chats ("Familia", "Trabajo"…): las mismas que en el teléfono.
//!
//! En el protocolo son etiquetas: `label_edit` (la lista) y `label_jid` (qué chats tiene) viajan por app
//! state a todos los dispositivos. Por el mismo camino llegan las del sistema ("No leídos", "Grupos"…),
//! que aquí no cuentan porque la app ya las tiene como filtros.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use whatsapp_rust::prelude::*;
use whatsapp_rust::schemas;

use crate::estado::{self, Compartido, Estado};

type Edicion = wa::sync_action_value::LabelEditAction;
use wa::sync_action_value::label_edit_action::ListType;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lista {
    pub id: String,
    /// Vacío mientras solo han llegado sus chats y no la propia lista.
    pub nombre: String,
    #[serde(default)]
    pub color: i32,
    #[serde(default)]
    pub orden: i32,
    /// jids normalizados.
    #[serde(default)]
    pub chats: BTreeSet<String>,
}

#[derive(Clone, Debug)]
pub enum Accion {
    /// Crear (con el `id` vacío) o cambiar una lista entera.
    Guardar { id: String, nombre: String, chats: BTreeSet<String> },
    Borrar { id: String },
    /// Meter o sacar un chat.
    Miembro { id: String, chat: String, dentro: bool },
}

/// ¿Es una lista hecha por el usuario?
fn propia(id: &str, a: &Edicion) -> bool {
    let tipo = match a.r#type {
        Some(ListType::CUSTOM) => true,
        None | Some(ListType::NONE) => a.predefined_id.is_none(),
        _ => false,
    };
    tipo && id != "__meta_ai_list__" && a.is_active != Some(false)
}

/// Llegó una lista nueva, cambiada o borrada desde otro dispositivo.
pub fn recibir(e: &mut Estado, id: &str, a: &Edicion) {
    if let Ok(n) = id.parse::<i64>() {
        e.datos.ultima_lista = e.datos.ultima_lista.max(n);
    }
    if a.deleted.unwrap_or(false) || !propia(id, a) {
        e.datos.listas.retain(|l| l.id != id);
    } else {
        let l = obtener(e, id);
        if let Some(n) = a.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            l.nombre = n.to_string();
        }
        l.color = a.color.unwrap_or(l.color);
        l.orden = a.order_index.unwrap_or(l.orden);
        ordenar(e);
    }
    e.sucio = true;
}

/// Un chat entró o salió de una lista desde otro dispositivo.
pub fn recibir_miembro(e: &mut Estado, id: &str, jid: &str, dentro: bool) {
    let jid = e.normalizar(jid);
    if dentro {
        obtener(e, id).chats.insert(jid);
    } else if let Some(l) = e.datos.listas.iter_mut().find(|l| l.id == id) {
        l.chats.remove(&jid);
    }
    e.sucio = true;
}

fn obtener<'a>(e: &'a mut Estado, id: &str) -> &'a mut Lista {
    let v = &mut e.datos.listas;
    let i = v.iter().position(|l| l.id == id).unwrap_or_else(|| {
        v.push(Lista { id: id.into(), orden: i32::MAX, ..Default::default() });
        v.len() - 1
    });
    &mut v[i]
}

fn ordenar(e: &mut Estado) {
    e.datos.listas.sort_by(|a, b| a.orden.cmp(&b.orden).then_with(|| a.nombre.cmp(&b.nombre)));
}

/// Las que se pueden mostrar.
pub fn visibles(e: &Estado) -> impl Iterator<Item = &Lista> {
    e.datos.listas.iter().filter(|l| !l.nombre.is_empty())
}

/// Aplica el cambio en este equipo y devuelve el id de la lista.
pub fn en_local(e: &mut Estado, a: &Accion) -> String {
    e.sucio = true;
    match a {
        Accion::Guardar { id, nombre, chats } => {
            // El número se saca de la hora: aunque todavía no se conozcan las listas del teléfono, no se
            // pisa ninguna. (Cabe en 32 bits, por si algún dispositivo los guarda así.)
            let id = if id.is_empty() { (e.datos.ultima_lista + 1).max(chrono::Utc::now().timestamp()).to_string() } else { id.clone() };
            e.datos.ultima_lista = e.datos.ultima_lista.max(id.parse().unwrap_or(0));
            let ultima = e.datos.listas.iter().map(|l| l.orden).filter(|o| *o < i32::MAX).max().unwrap_or(0);
            let l = obtener(e, &id);
            l.nombre = nombre.trim().to_string();
            l.chats = chats.clone();
            if l.orden == i32::MAX {
                l.orden = ultima.saturating_add(1);
            }
            ordenar(e);
            id
        }
        Accion::Borrar { id } => {
            e.datos.listas.retain(|l| l.id != *id);
            id.clone()
        }
        Accion::Miembro { id, chat, dentro } => {
            recibir_miembro(e, id, chat, *dentro);
            id.clone()
        }
    }
}

/// Aplica el cambio aquí y lo manda a los demás dispositivos. Si falla, deja todo como estaba.
pub async fn cambiar(client: Arc<Client>, estado: Compartido, a: Accion) -> Result<(), String> {
    let (id, antes) = {
        let mut e = estado.lock().unwrap();
        let antes = e.datos.listas.clone();
        (en_local(&mut e, &a), antes)
    };
    estado::redibujar();
    let r = mandar(&client, &estado, &a, &id, &antes).await;
    if r.is_err() {
        let mut e = estado.lock().unwrap();
        e.datos.listas = antes;
        e.sucio = true;
    }
    r
}

async fn mandar(client: &Client, estado: &Compartido, a: &Accion, id: &str, antes: &[Lista]) -> Result<(), String> {
    let error = |e: whatsapp_rust::AppStateError| e.to_string();
    let etiquetas = client.labels();
    let jid = |j: &str| j.parse::<Jid>().map_err(|_| format!("identificador no válido: {j}"));
    match a {
        Accion::Guardar { chats, .. } => {
            let (nueva, vieja) = {
                let e = estado.lock().unwrap();
                (e.datos.listas.iter().find(|l| l.id == id).cloned().unwrap_or_default(), antes.iter().find(|l| l.id == id).cloned())
            };
            if vieja.as_ref().is_none_or(|v| v.nombre != nueva.nombre) {
                let mut ed = Edicion::default();
                ed.name = Some(nueva.nombre.clone());
                ed.color = Some(nueva.color);
                ed.deleted = Some(false);
                ed.order_index = Some(nueva.orden);
                ed.is_active = Some(true);
                ed.r#type = Some(ListType::CUSTOM);
                let mut v = wa::SyncActionValue::default();
                v.label_edit_action = Some(ed).into();
                v.timestamp = Some(chrono::Utc::now().timestamp_millis());
                client.send_app_state_action(&schemas::LABEL_EDIT, &[id], &v).await.map_err(error)?;
            }
            let habia = vieja.map(|v| v.chats).unwrap_or_default();
            for j in chats.difference(&habia) {
                etiquetas.add_chat_label(id, &jid(j)?).await.map_err(error)?;
            }
            for j in habia.difference(chats) {
                etiquetas.remove_chat_label(id, &jid(j)?).await.map_err(error)?;
            }
            Ok(())
        }
        Accion::Borrar { .. } => etiquetas.delete_label(id).await.map_err(error),
        Accion::Miembro { chat, dentro: true, .. } => etiquetas.add_chat_label(id, &jid(chat)?).await.map_err(error),
        Accion::Miembro { chat, .. } => etiquetas.remove_chat_label(id, &jid(chat)?).await.map_err(error),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::estado::Datos;

    const ANA: &str = "573001112233@s.whatsapp.net";

    fn edicion(nombre: &str, tipo: Option<ListType>) -> Edicion {
        let mut a = Edicion::default();
        a.name = Some(nombre.into());
        a.r#type = tipo;
        a
    }

    fn nombres(e: &Estado) -> Vec<&str> {
        visibles(e).map(|l| l.nombre.as_str()).collect()
    }

    #[test]
    fn llegan_en_cualquier_orden_y_sin_las_del_sistema() {
        let mut e = Estado::nuevo(Datos::default());
        e.datos.lid_a_pn.insert("9@lid".into(), ANA.into());
        // Primero el chat (con su LID) y después la lista.
        recibir_miembro(&mut e, "7", "9@lid", true);
        assert!(nombres(&e).is_empty(), "sin nombre todavía no se muestra");
        recibir(&mut e, "7", &edicion("Familia", Some(ListType::CUSTOM)));
        assert_eq!(nombres(&e), ["Familia"]);
        assert!(e.datos.listas[0].chats.contains(ANA));
        for (id, tipo) in [("1", ListType::UNREAD), ("2", ListType::GROUPS), ("3", ListType::FAVORITES)] {
            recibir(&mut e, id, &edicion("del sistema", Some(tipo)));
        }
        assert_eq!(nombres(&e), ["Familia"]);
        // Renombrada y borrada desde el teléfono.
        recibir(&mut e, "7", &edicion("Mi familia", Some(ListType::CUSTOM)));
        assert_eq!(nombres(&e), ["Mi familia"]);
        assert_eq!(e.datos.listas[0].chats.len(), 1, "renombrar no quita los chats");
        let mut borrar = edicion("", None);
        borrar.deleted = Some(true);
        recibir(&mut e, "7", &borrar);
        assert!(e.datos.listas.is_empty());
    }

    #[test]
    fn crear_cambiar_y_borrar_en_local() {
        let mut e = Estado::nuevo(Datos::default());
        e.datos.ultima_lista = 3;
        let chats = BTreeSet::from([ANA.to_string()]);
        let id = en_local(&mut e, &Accion::Guardar { id: String::new(), nombre: " Trabajo ".into(), chats: chats.clone() });
        let n: i64 = id.parse().unwrap();
        assert!(n > 1_700_000_000 && n < i32::MAX as i64, "no pisa las del teléfono y cabe en 32 bits: {n}");
        let otra = en_local(&mut e, &Accion::Guardar { id: String::new(), nombre: "Amigos".into(), chats });
        assert_ne!(id, otra, "dos seguidas no comparten número");
        assert_eq!(nombres(&e), ["Trabajo", "Amigos"], "las nuevas van al final");
        en_local(&mut e, &Accion::Miembro { id: id.clone(), chat: "5@g.us".into(), dentro: true });
        en_local(&mut e, &Accion::Miembro { id: id.clone(), chat: ANA.into(), dentro: false });
        assert_eq!(e.datos.listas[0].chats, BTreeSet::from(["5@g.us".to_string()]));
        en_local(&mut e, &Accion::Borrar { id });
        assert_eq!(nombres(&e), ["Amigos"]);
    }
}
