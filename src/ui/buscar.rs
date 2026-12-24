//! Búsqueda dentro de los mensajes de todos los chats (sección "Mensajes" del buscador).
//!
//! Corre en un hilo aparte: toma una copia instantánea de los chats (no duplica los mensajes) y va
//! del más reciente al más antiguo. Si se sigue escribiendo, la búsqueda anterior se abandona.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use super::sin_tildes;
use crate::estado::{Compartido, Mensajes};

/// Un mensaje que contiene lo buscado.
#[derive(Clone, Debug)]
pub struct Encontrado {
    pub chat: String,
    pub nombre: String,
    pub id: String,
    pub ts: i64,
    /// Quién lo escribió ("Tú", el autor en grupos o vacío).
    pub autor: String,
    /// Trozo del mensaje alrededor de lo encontrado.
    pub antes: String,
    pub hallado: String,
    pub despues: String,
}

const MAXIMO: usize = 80;

static GENERACION: AtomicU64 = AtomicU64::new(0);
static RESULTADO: Mutex<Option<(String, Vec<Encontrado>)>> = Mutex::new(None);
static PEDIDO: Mutex<String> = Mutex::new(String::new());

/// Resultados de `consulta`; `None` mientras se busca. Lanza la búsqueda si aún no se pidió.
pub fn mensajes(estado: &Compartido, consulta: &str) -> Option<Vec<Encontrado>> {
    let q = sin_tildes(consulta.trim());
    if q.chars().count() < 2 {
        return Some(Vec::new());
    }
    if let Some((c, v)) = RESULTADO.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if *c == q {
            return Some(v.clone());
        }
    }
    let mut pedido = PEDIDO.lock().unwrap_or_else(|e| e.into_inner());
    if *pedido != q {
        *pedido = q.clone();
        let mia = GENERACION.fetch_add(1, Ordering::SeqCst) + 1;
        let chats: Vec<(String, String, Mensajes)> = {
            let e = estado.lock().unwrap();
            e.chats_ordenados().iter().map(|c| (c.id.clone(), e.nombre_de(&c.id), c.mensajes.clone())).collect()
        };
        std::thread::spawn(move || {
            if let Some(v) = buscar(&chats, &q, || GENERACION.load(Ordering::Relaxed) == mia) {
                *RESULTADO.lock().unwrap_or_else(|e| e.into_inner()) = Some((q, v));
                crate::estado::redibujar();
            }
        });
    }
    None
}

/// Olvida lo encontrado (al vaciar el buscador), para que la próxima vez se busque en lo nuevo.
pub fn olvidar() {
    let mut p = PEDIDO.lock().unwrap_or_else(|e| e.into_inner());
    if !p.is_empty() {
        p.clear();
        GENERACION.fetch_add(1, Ordering::SeqCst);
        *RESULTADO.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Búsqueda directa (sin hilo) para el control externo: el llamador ya está en un hilo propio.
pub fn ahora(estado: &Compartido, consulta: &str) -> Vec<Encontrado> {
    let q = sin_tildes(consulta.trim());
    let chats: Vec<(String, String, Mensajes)> = {
        let e = estado.lock().unwrap();
        e.chats_ordenados().iter().map(|c| (c.id.clone(), e.nombre_de(&c.id), c.mensajes.clone())).collect()
    };
    if q.is_empty() { Vec::new() } else { buscar(&chats, &q, || true).unwrap_or_default() }
}

/// `None` si se abandonó porque ya hay otra búsqueda en marcha.
fn buscar(chats: &[(String, String, Mensajes)], q: &str, sigue: impl Fn() -> bool) -> Option<Vec<Encontrado>> {
    let mut v = Vec::new();
    for (chat, nombre, mensajes) in chats {
        if !sigue() {
            return None;
        }
        let grupo = chat.ends_with("@g.us");
        for m in mensajes.iter().rev().filter(|m| !m.eliminado && !m.texto.is_empty()) {
            let plano = sin_tildes(&m.texto);
            let Some(pos) = plano.find(q) else { continue };
            let (antes, hallado, despues) = trozo(&m.texto, plano[..pos].chars().count(), q.chars().count());
            v.push(Encontrado {
                chat: chat.clone(),
                nombre: nombre.clone(),
                id: m.id.clone(),
                ts: m.ts,
                autor: if m.de_mi { "Tú".into() } else if grupo { m.autor.clone() } else { String::new() },
                antes,
                hallado,
                despues,
            });
        }
    }
    v.sort_by_key(|x| std::cmp::Reverse(x.ts));
    v.truncate(MAXIMO);
    Some(v)
}

/// Parte el texto en (antes, hallado, después), recortando lo de antes para que lo hallado se vea.
fn trozo(texto: &str, desde: usize, largo: usize) -> (String, String, String) {
    const ANTES: usize = 24;
    let limpio = |s: String| s.replace('\n', " ");
    let salta = desde.saturating_sub(ANTES);
    let antes: String = texto.chars().skip(salta).take(desde - salta).collect();
    let hallado: String = texto.chars().skip(desde).take(largo).collect();
    let despues: String = texto.chars().skip(desde + largo).take(120).collect();
    (limpio(if salta > 0 { format!("…{antes}") } else { antes }), limpio(hallado), limpio(despues))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::estado::Mensaje;

    fn chat(id: &str, textos: &[(&str, i64)]) -> (String, String, Mensajes) {
        let v: Vec<Mensaje> = textos.iter().enumerate().map(|(i, (t, ts))| Mensaje { id: format!("{id}{i}"), texto: t.to_string(), ts: *ts, ..Default::default() }).collect();
        (id.into(), id.into(), v.into())
    }

    #[test]
    fn ignora_tildes_y_ordena_por_fecha() {
        let c = [chat("a@s.whatsapp.net", &[("Mañana voy a la reunión", 5), ("otra cosa", 6)]), chat("b@s.whatsapp.net", &[("LA REUNION fue larga", 9)])];
        let r = buscar(&c, &sin_tildes("reunión"), || true).unwrap();
        assert_eq!(r.iter().map(|x| x.ts).collect::<Vec<_>>(), [9, 5]);
        assert_eq!((r[1].antes.as_str(), r[1].hallado.as_str()), ("Mañana voy a la ", "reunión"));
        assert!(buscar(&c, "nada", || true).unwrap().is_empty());
        assert!(buscar(&c, "a", || false).is_none(), "se abandona si hay otra búsqueda");
    }

    #[test]
    fn recorta_sin_partir_letras() {
        let t = "ñandú ".repeat(20) + "árbol 👨‍👩‍👧 fin";
        let plano = sin_tildes(&t);
        assert_eq!(plano.chars().count(), t.chars().count());
        let pos = plano.find("arbol").unwrap();
        let (a, h, d) = trozo(&t, plano[..pos].chars().count(), 5);
        assert!(a.starts_with('…') && h == "árbol" && d.contains("fin"));
    }
}
