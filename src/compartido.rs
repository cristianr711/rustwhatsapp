//! Piezas para compartir el estado entre hilos sin copiarlo entero:
//!
//! - [`Mensajes`]: la lista de mensajes de un chat. Clonarla es gratis (`Arc`); al modificarla se
//!   copia solo si alguien más la está usando (la interfaz pintando o el guardado en disco).
//! - [`Candado`]: el `Mutex` del estado con un contador de cambios. La interfaz compara el contador
//!   para saber si tiene que recalcular algo, y un pánico en otro hilo no deja el candado inservible.

use std::convert::Infallible;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::estado::Mensaje;

static REVISION: AtomicU64 = AtomicU64::new(1);

/// Mensajes de un chat, en orden cronológico.
#[derive(Clone, Debug, Default)]
pub struct Mensajes {
    v: Arc<Vec<Mensaje>>,
    rev: u64,
}

impl Mensajes {
    /// Cambia cada vez que se piden los mensajes para modificarlos (nunca se repite entre chats).
    pub fn rev(&self) -> u64 {
        self.rev
    }
}

impl Deref for Mensajes {
    type Target = Vec<Mensaje>;
    fn deref(&self) -> &Vec<Mensaje> {
        &self.v
    }
}

impl DerefMut for Mensajes {
    fn deref_mut(&mut self) -> &mut Vec<Mensaje> {
        self.rev = REVISION.fetch_add(1, Ordering::Relaxed);
        Arc::make_mut(&mut self.v)
    }
}

impl From<Vec<Mensaje>> for Mensajes {
    fn from(v: Vec<Mensaje>) -> Self {
        Mensajes { v: Arc::new(v), rev: REVISION.fetch_add(1, Ordering::Relaxed) }
    }
}

impl IntoIterator for Mensajes {
    type Item = Mensaje;
    type IntoIter = std::vec::IntoIter<Mensaje>;
    fn into_iter(self) -> Self::IntoIter {
        Arc::try_unwrap(self.v).unwrap_or_else(|a| (*a).clone()).into_iter()
    }
}

impl<'a> IntoIterator for &'a Mensajes {
    type Item = &'a Mensaje;
    type IntoIter = std::slice::Iter<'a, Mensaje>;
    fn into_iter(self) -> Self::IntoIter {
        self.v.iter()
    }
}

impl Serialize for Mensajes {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.v.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Mensajes {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Vec::<Mensaje>::deserialize(d).map(Mensajes::from)
    }
}

/// `Mutex` con contador de cambios que no se "envenena".
pub struct Candado<T> {
    dentro: Mutex<T>,
    cambios: AtomicU64,
}

impl<T> Candado<T> {
    pub fn new(t: T) -> Self {
        Candado { dentro: Mutex::new(t), cambios: AtomicU64::new(1) }
    }

    /// Nunca falla: si otro hilo entró en pánico con el candado tomado, se sigue con lo que había
    /// (perder un mensaje a medias es mejor que cerrar la app).
    pub fn lock(&self) -> Result<Guarda<'_, T>, Infallible> {
        let g = self.dentro.lock().unwrap_or_else(|e| e.into_inner());
        Ok(Guarda { g, cambios: &self.cambios, mutado: false })
    }

    /// Número de veces que se ha modificado (sin tomar el candado).
    pub fn cambios(&self) -> u64 {
        self.cambios.load(Ordering::Acquire)
    }
}

pub struct Guarda<'a, T> {
    g: MutexGuard<'a, T>,
    cambios: &'a AtomicU64,
    mutado: bool,
}

impl<T> Deref for Guarda<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.g
    }
}

impl<T> DerefMut for Guarda<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.mutado = true;
        &mut self.g
    }
}

impl<T> Drop for Guarda<'_, T> {
    fn drop(&mut self) {
        if self.mutado {
            self.cambios.fetch_add(1, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn m(id: &str) -> Mensaje {
        Mensaje { id: id.into(), ..Default::default() }
    }

    #[test]
    fn clonar_no_copia_y_modificar_no_afecta_a_la_copia() {
        let mut a: Mensajes = vec![m("1"), m("2")].into();
        let copia = a.clone();
        assert!(std::ptr::eq(a.as_ptr(), copia.as_ptr()));
        a.push(m("3"));
        assert_eq!((a.len(), copia.len()), (3, 2));
        assert_ne!(a.rev(), copia.rev());
    }

    #[test]
    fn leer_no_cuenta_como_cambio() {
        let c = Candado::new(5);
        let antes = c.cambios();
        assert_eq!(*c.lock().unwrap(), 5);
        assert_eq!(c.cambios(), antes);
        *c.lock().unwrap() = 6;
        assert_eq!(c.cambios(), antes + 1);
    }

    #[test]
    fn sobrevive_a_un_panico_en_otro_hilo() {
        let c = Arc::new(Candado::new(1));
        let c2 = c.clone();
        let _ = std::thread::spawn(move || {
            let _g = c2.lock().unwrap();
            panic!("a propósito");
        })
        .join();
        *c.lock().unwrap() += 1;
        assert_eq!(*c.lock().unwrap(), 2);
    }
}
