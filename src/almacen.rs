//! Guardado de los chats en disco.
//!
//! Formato: `<datos>/indice.json` (nombres, agenda, llamadas…) y un archivo por chat en
//! `<datos>/chats/`. Solo se reescriben los chats que cambiaron: antes un único `chats.json` de
//! varios MB se reescribía entero cada 3 segundos, y si se dañaba se perdían TODAS las conversaciones.
//!
//! - Cada archivo se escribe aparte, se sincroniza y se cambia de nombre: un corte de luz deja la
//!   versión anterior, nunca un archivo a medias.
//! - Un archivo ilegible se aparta como `*.danado-<fecha>` (no se borra ni se pisa) y se avisa.
//! - Todo queda legible solo para el usuario (carpeta 0700, archivos 0600).

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::estado::{Chat, Datos, seguro};

/// Lo que hay que escribir (tomado con el candado puesto; se escribe después de soltarlo).
#[derive(Default)]
pub struct Pendiente {
    chats: Vec<Chat>,
    borrados: Vec<String>,
    indice: Option<Vec<u8>>,
}

pub struct Almacen {
    dir: PathBuf,
    /// Huella de cada chat tal como está en disco.
    huellas: HashMap<String, u64>,
    huella_indice: u64,
    /// Queda el `chats.json` viejo: se aparta cuando lo nuevo esté escrito.
    migrar: bool,
}

fn huella_chat(c: &Chat) -> u64 {
    let mut h = DefaultHasher::new();
    c.mensajes.rev().hash(&mut h);
    c.huella(&mut h);
    h.finish()
}

fn huella_bytes(b: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

/// Carpeta solo para el usuario (los chats y la clave de la sesión están dentro).
pub fn proteger_carpeta(_dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(_dir, std::fs::Permissions::from_mode(0o700));
    }
}

/// Escribe un archivo de forma atómica: o queda el nuevo completo, o sigue el anterior.
pub fn escribir_seguro(ruta: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = ruta.with_extension("tmp");
    let mut op = std::fs::OpenOptions::new();
    op.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        op.mode(0o600);
    }
    let mut f = op.open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, ruta)
}

/// Aparta un archivo que no se pudo leer para no pisarlo con uno vacío.
fn apartar(ruta: &Path) {
    let fecha = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let nombre = format!("{}.danado-{fecha}", ruta.file_name().unwrap_or_default().to_string_lossy());
    if let Err(e) = std::fs::rename(ruta, ruta.with_file_name(&nombre)) {
        log::error!("no se pudo apartar {}: {e}", ruta.display());
    } else {
        log::error!("{} estaba dañado: se guardó como {nombre}", ruta.display());
    }
}

/// Lee y entiende un JSON. `Ok(None)` = no existe; `Err` = existe pero no se puede usar.
fn leer_json<T: serde::de::DeserializeOwned>(ruta: &Path) -> Result<Option<T>, String> {
    match std::fs::read(ruta) {
        Ok(b) => serde_json::from_slice(&b).map(Some).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

impl Almacen {
    /// Carga los datos de una carpeta. Devuelve también un aviso para el usuario si algo estaba dañado.
    pub fn abrir(dir: &Path) -> (Self, Datos, Option<String>) {
        let mut a = Almacen { dir: dir.to_path_buf(), huellas: HashMap::new(), huella_indice: 0, migrar: false };
        let _ = std::fs::create_dir_all(a.dir_chats());
        proteger_carpeta(dir);
        proteger_carpeta(&a.dir_chats());
        let mut danados = 0usize;

        let indice = dir.join("indice.json");
        let viejo = dir.join("chats.json");
        let mut datos: Datos = match leer_json(&indice) {
            Ok(Some(d)) => d,
            Ok(None) => match leer_json(&viejo) {
                // Formato anterior: un solo archivo. Se reparte en el primer guardado.
                Ok(Some(d)) => {
                    a.migrar = true;
                    d
                }
                Ok(None) => Datos::default(),
                Err(e) => {
                    log::error!("chats.json ilegible: {e}");
                    apartar(&viejo);
                    danados += 1;
                    Datos::default()
                }
            },
            Err(e) => {
                log::error!("indice.json ilegible: {e}");
                apartar(&indice);
                danados += 1;
                Datos::default()
            }
        };

        if !a.migrar {
            let rutas: Vec<PathBuf> = std::fs::read_dir(a.dir_chats())
                .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect())
                .unwrap_or_default();
            // Lo que quedó a medio escribir si se fue la luz (el archivo bueno sigue en su sitio).
            for f in std::fs::read_dir(a.dir_chats()).into_iter().flatten().flatten() {
                if f.path().extension().is_some_and(|x| x == "tmp") {
                    let _ = std::fs::remove_file(f.path());
                }
            }
            for (ruta, r) in leer_en_paralelo(rutas) {
                match r {
                    Ok(c) => {
                        a.huellas.insert(c.id.clone(), huella_chat(&c));
                        datos.chats.insert(c.id.clone(), c);
                    }
                    Err(e) => {
                        log::error!("{}: {e}", ruta.display());
                        apartar(&ruta);
                        danados += 1;
                    }
                }
            }
        }
        let aviso = (danados > 0).then(|| {
            let que = if danados == 1 { "Un archivo de chats estaba dañado y se apartó".to_string() } else { format!("{danados} archivos de chats estaban dañados y se apartaron") };
            format!("{que} (no se borró nada). Tu teléfono volverá a enviar lo que falte.")
        });
        (a, datos, aviso)
    }

    fn dir_chats(&self) -> PathBuf {
        self.dir.join("chats")
    }

    fn ruta_chat(&self, id: &str) -> PathBuf {
        self.dir_chats().join(format!("{}.json", seguro(id)))
    }

    /// Con el candado puesto: toma (sin copiar los mensajes) solo lo que cambió desde el último guardado.
    pub fn preparar(&self, datos: &mut Datos) -> Pendiente {
        let mut p = Pendiente::default();
        for c in datos.chats.values() {
            if self.huellas.get(&c.id) != Some(&huella_chat(c)) {
                p.chats.push(c.clone());
            }
        }
        p.borrados = self.huellas.keys().filter(|id| !datos.chats.contains_key(*id)).cloned().collect();
        // El índice es todo menos los chats.
        let chats = std::mem::take(&mut datos.chats);
        let indice = serde_json::to_vec(&*datos);
        datos.chats = chats;
        match indice {
            Ok(b) if huella_bytes(&b) != self.huella_indice => p.indice = Some(b),
            Ok(_) => {}
            Err(e) => log::error!("no se pudo preparar el índice: {e}"),
        }
        p
    }

    /// Sin el candado: escribe lo pendiente. Si algo falla queda pendiente para el próximo intento.
    pub fn escribir(&mut self, p: Pendiente) -> std::io::Result<()> {
        let mut fallo = None;
        for c in &p.chats {
            let res = serde_json::to_vec(c).map_err(std::io::Error::other).and_then(|b| escribir_seguro(&self.ruta_chat(&c.id), &b));
            match res {
                Ok(()) => {
                    self.huellas.insert(c.id.clone(), huella_chat(c));
                }
                Err(e) => fallo = Some(e),
            }
        }
        for id in p.borrados {
            let _ = std::fs::remove_file(self.ruta_chat(&id));
            self.huellas.remove(&id);
        }
        if let (true, Some(e)) = (self.migrar, fallo.take()) {
            // Sin índice nuevo, el próximo arranque vuelve a leer el archivo viejo completo.
            return Err(e);
        }
        if let Some(b) = p.indice {
            match escribir_seguro(&self.dir.join("indice.json"), &b) {
                Ok(()) => self.huella_indice = huella_bytes(&b),
                Err(e) => fallo = Some(e),
            }
        }
        if let Some(e) = fallo {
            return Err(e);
        }
        if self.migrar {
            // Todo quedó escrito en el formato nuevo: el viejo se conserva como copia de seguridad.
            let viejo = self.dir.join("chats.json");
            if viejo.exists() {
                std::fs::rename(&viejo, self.dir.join("chats.json.anterior"))?;
                log::info!("chats pasados al formato por archivos; copia del anterior en chats.json.anterior");
            }
            self.migrar = false;
        }
        Ok(())
    }
}

/// Lee los archivos de chats repartidos en varios hilos (son más de mil).
fn leer_en_paralelo(rutas: Vec<PathBuf>) -> Vec<(PathBuf, Result<Chat, String>)> {
    let hilos = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 4);
    let trozo = rutas.len().div_ceil(hilos).max(1);
    std::thread::scope(|s| {
        let v: Vec<_> = rutas
            .chunks(trozo)
            .map(|t| s.spawn(move || t.iter().map(|r| (r.clone(), leer_json::<Chat>(r).and_then(|c| c.ok_or_else(|| "desapareció".into())))).collect::<Vec<_>>()))
            .collect();
        v.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::estado::Mensaje;

    fn carpeta(nombre: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wa-almacen-{}-{nombre}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn datos(n: usize) -> Datos {
        let mut d = Datos { yo: "1@s.whatsapp.net".into(), ..Default::default() };
        for i in 0..n {
            let id = format!("{i}@s.whatsapp.net");
            let m = Mensaje { id: format!("m{i}"), texto: format!("hola {i}"), ts: i as i64, ..Default::default() };
            d.chats.insert(id.clone(), Chat { id, mensajes: vec![m].into(), ..Default::default() });
        }
        d
    }

    fn guardar(a: &mut Almacen, d: &mut Datos) -> usize {
        let p = a.preparar(d);
        let n = p.chats.len();
        a.escribir(p).unwrap();
        n
    }

    #[test]
    fn guarda_solo_lo_que_cambia_y_se_vuelve_a_leer() {
        let dir = carpeta("ida-vuelta");
        let (mut a, _, aviso) = Almacen::abrir(&dir);
        assert!(aviso.is_none());
        let mut d = datos(5);
        assert_eq!(guardar(&mut a, &mut d), 5);
        assert_eq!(guardar(&mut a, &mut d), 0, "sin cambios no se escribe nada");
        d.chats.get_mut("3@s.whatsapp.net").unwrap().no_leidos = 7;
        assert_eq!(guardar(&mut a, &mut d), 1);
        d.chats.get_mut("4@s.whatsapp.net").unwrap().mensajes.push(Mensaje { id: "x".into(), ..Default::default() });
        d.chats.remove("0@s.whatsapp.net");
        assert_eq!(guardar(&mut a, &mut d), 1);
        let (_, otra, aviso) = Almacen::abrir(&dir);
        assert!(aviso.is_none());
        assert_eq!(otra.chats.len(), 4);
        assert_eq!(otra.yo, "1@s.whatsapp.net");
        assert_eq!(otra.chats["3@s.whatsapp.net"].no_leidos, 7);
        assert_eq!(otra.chats["4@s.whatsapp.net"].mensajes.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn migra_el_archivo_unico_y_conserva_la_copia() {
        let dir = carpeta("migrar");
        std::fs::write(dir.join("chats.json"), serde_json::to_vec(&datos(3)).unwrap()).unwrap();
        let (mut a, mut d, aviso) = Almacen::abrir(&dir);
        assert!(aviso.is_none());
        assert_eq!(d.chats.len(), 3);
        assert_eq!(guardar(&mut a, &mut d), 3);
        assert!(!dir.join("chats.json").exists());
        assert!(dir.join("chats.json.anterior").exists());
        assert_eq!(Almacen::abrir(&dir).1.chats.len(), 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn un_archivo_danado_no_borra_los_demas() {
        let dir = carpeta("danado");
        let (mut a, _, _) = Almacen::abrir(&dir);
        guardar(&mut a, &mut datos(3));
        std::fs::write(dir.join("chats").join("1_s.whatsapp.net.json"), b"{\"id\": \"1@s.what").unwrap();
        let (_, d, aviso) = Almacen::abrir(&dir);
        assert_eq!(d.chats.len(), 2);
        assert!(aviso.is_some());
        let apartados = std::fs::read_dir(dir.join("chats")).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains("danado")).count();
        assert_eq!(apartados, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn chats_json_ilegible_se_aparta_en_vez_de_pisarse() {
        let dir = carpeta("viejo-danado");
        std::fs::write(dir.join("chats.json"), b"no es json").unwrap();
        let (_, d, aviso) = Almacen::abrir(&dir);
        assert!(d.chats.is_empty() && aviso.is_some());
        assert!(std::fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("chats.json.danado")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn los_archivos_son_privados() {
        use std::os::unix::fs::PermissionsExt;
        let dir = carpeta("permisos");
        let (mut a, _, _) = Almacen::abrir(&dir);
        guardar(&mut a, &mut datos(1));
        let modo = |p: PathBuf| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(modo(dir.clone()), 0o700);
        assert_eq!(modo(dir.join("indice.json")), 0o600);
        assert_eq!(modo(dir.join("chats").join("0_s.whatsapp.net.json")), 0o600);
        let _ = std::fs::remove_dir_all(dir);
    }
}
