//! Una sola app abierta por cuenta.
//!
//! Dos copias con la misma sesión se desconectan una a la otra sin parar y se pisan los chats en el
//! disco. La segunda le pide a la primera que se muestre y termina.

use std::fs::{File, OpenOptions, TryLockError};
use std::sync::Mutex;
use std::time::Duration;

/// El candado dura lo que dure el proceso (el sistema lo suelta aunque la app se cierre de golpe).
static CANDADO: Mutex<Option<File>> = Mutex::new(None);

#[derive(Debug, PartialEq, Eq)]
pub enum Turno {
    Mio,
    /// Ya hay otra app abierta con esta cuenta (y se le pidió que se muestre).
    Ocupado,
    /// Sigue abierta una versión antigua, que no sabe mostrarse ni avisar: hay que cerrarla a mano.
    VersionVieja,
}

fn tomar(ruta: &std::path::Path) -> Result<Option<File>, std::io::Error> {
    let f = OpenOptions::new().create(true).write(true).truncate(false).open(ruta)?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// Intenta ser la única. Espera un poco por si la anterior se está cerrando (cambio de cuenta).
pub fn reclamar() -> Turno {
    let ruta = crate::estado::dir_datos().join("instancia.lock");
    for intento in 0..10 {
        match tomar(&ruta) {
            Ok(Some(f)) => {
                if crate::ipc::hay_version_vieja() {
                    return Turno::VersionVieja;
                }
                *CANDADO.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
                return Turno::Mio;
            }
            // Si la otra contesta, está viva: no hace falta esperar más.
            Ok(None) if crate::ipc::mostrar_la_otra() => return Turno::Ocupado,
            Ok(None) if intento < 9 => std::thread::sleep(Duration::from_millis(200)),
            Ok(None) => return Turno::Ocupado,
            Err(e) => {
                // Un sistema de archivos sin candados no debe impedir usar la app.
                log::warn!("no se pudo comprobar si hay otra app abierta: {e}");
                return Turno::Mio;
            }
        }
    }
    Turno::Ocupado
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_uno_a_la_vez() {
        let ruta = std::env::temp_dir().join(format!("wa-instancia-{}", std::process::id()));
        let primero = tomar(&ruta).unwrap();
        assert!(primero.is_some());
        assert!(tomar(&ruta).unwrap().is_none());
        drop(primero);
        assert!(tomar(&ruta).unwrap().is_some());
        let _ = std::fs::remove_file(ruta);
    }
}
