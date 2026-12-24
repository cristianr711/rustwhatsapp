//! Cliente D-Bus mínimo (solo Linux, solo bibliotecas estándar) para la bandeja del sistema y las
//! notificaciones de escritorio.
//!
//! Una librería completa obligaría a recompilar medio proyecto; aquí basta con conectarse al bus de
//! la sesión, llamar métodos, recibir señales y contestar llamadas.
//! Formato: <https://dbus.freedesktop.org/doc/dbus-specification.html>.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Un valor D-Bus.
#[derive(Clone, Debug, PartialEq)]
pub enum Valor {
    Byte(u8),
    Bool(bool),
    I32(i32),
    U32(u32),
    Texto(String),
    Ruta(String),
    Firma(String),
    /// Firma de los elementos y elementos.
    Lista(String, Vec<Valor>),
    Grupo(Vec<Valor>),
    /// Entrada de diccionario (dentro de una lista con firma `{..}`).
    Entrada(Box<Valor>, Box<Valor>),
    Variante(Box<Valor>),
    /// Números que no usamos (16/64 bits, decimales): se leen para poder saltarlos.
    Otro(char, u64),
}

impl Valor {
    pub fn t(s: impl Into<String>) -> Valor {
        Valor::Texto(s.into())
    }
    pub fn var(v: Valor) -> Valor {
        Valor::Variante(Box::new(v))
    }
    /// Lista de bytes (imágenes).
    pub fn bytes(b: &[u8]) -> Valor {
        Valor::Lista("y".into(), b.iter().map(|x| Valor::Byte(*x)).collect())
    }
    /// Diccionario `a{sv}`.
    pub fn dic(v: Vec<(&str, Valor)>) -> Valor {
        Valor::Lista("{sv}".into(), v.into_iter().map(|(k, v)| Valor::Entrada(Box::new(Valor::t(k)), Box::new(Valor::var(v)))).collect())
    }
    pub fn texto(&self) -> Option<&str> {
        match self {
            Valor::Texto(s) | Valor::Ruta(s) | Valor::Firma(s) => Some(s),
            Valor::Variante(v) => v.texto(),
            _ => None,
        }
    }
    pub fn u32(&self) -> Option<u32> {
        match self {
            Valor::U32(n) => Some(*n),
            Valor::I32(n) => u32::try_from(*n).ok(),
            _ => None,
        }
    }
    pub fn firma(&self) -> String {
        match self {
            Valor::Byte(_) => "y".into(),
            Valor::Bool(_) => "b".into(),
            Valor::I32(_) => "i".into(),
            Valor::U32(_) => "u".into(),
            Valor::Texto(_) => "s".into(),
            Valor::Ruta(_) => "o".into(),
            Valor::Firma(_) => "g".into(),
            Valor::Lista(f, _) => format!("a{f}"),
            Valor::Grupo(v) => format!("({})", v.iter().map(Valor::firma).collect::<String>()),
            Valor::Entrada(k, v) => format!("{{{}{}}}", k.firma(), v.firma()),
            Valor::Variante(_) => "v".into(),
            Valor::Otro(c, _) => c.to_string(),
        }
    }
}

fn alinear(b: &mut Vec<u8>, n: usize) {
    while b.len() % n != 0 {
        b.push(0);
    }
}

fn alineacion(firma: &str) -> usize {
    match firma.as_bytes().first() {
        Some(b'y' | b'g' | b'v') | None => 1,
        Some(b'n' | b'q') => 2,
        Some(b'x' | b't' | b'd' | b'(' | b'{') => 8,
        _ => 4,
    }
}

fn escribir(b: &mut Vec<u8>, v: &Valor) {
    alinear(b, alineacion(&v.firma()));
    match v {
        Valor::Byte(x) => b.push(*x),
        Valor::Bool(x) => b.extend((*x as u32).to_le_bytes()),
        Valor::I32(x) => b.extend(x.to_le_bytes()),
        Valor::U32(x) => b.extend(x.to_le_bytes()),
        Valor::Texto(s) | Valor::Ruta(s) => {
            b.extend((s.len() as u32).to_le_bytes());
            b.extend(s.as_bytes());
            b.push(0);
        }
        Valor::Firma(s) => {
            b.push(s.len() as u8);
            b.extend(s.as_bytes());
            b.push(0);
        }
        Valor::Lista(f, v) => {
            let largo = b.len();
            b.extend([0; 4]);
            // El relleno hasta el primer elemento no cuenta en el largo.
            alinear(b, alineacion(f));
            let inicio = b.len();
            v.iter().for_each(|x| escribir(b, x));
            let n = (b.len() - inicio) as u32;
            b[largo..largo + 4].copy_from_slice(&n.to_le_bytes());
        }
        Valor::Grupo(v) => v.iter().for_each(|x| escribir(b, x)),
        Valor::Entrada(k, v) => {
            escribir(b, k);
            escribir(b, v);
        }
        Valor::Variante(v) => {
            escribir(b, &Valor::Firma(v.firma()));
            escribir(b, v);
        }
        Valor::Otro(c, n) => b.extend(&n.to_le_bytes()[..if matches!(c, 'n' | 'q') { 2 } else { 8 }]),
    }
}

/// Primer tipo completo de una firma: ("a{sv}", resto).
fn primer_tipo(f: &str) -> Option<(&str, &str)> {
    let b = f.as_bytes();
    let mut i = 0;
    while b.get(i) == Some(&b'a') {
        i += 1;
    }
    let mut nivel = 0;
    loop {
        match b.get(i)? {
            b'(' | b'{' => nivel += 1,
            b')' | b'}' => nivel -= 1,
            _ => {}
        }
        i += 1;
        if nivel == 0 {
            return Some((&f[..i], &f[i..]));
        }
        if nivel < 0 {
            return None;
        }
    }
}

/// Lee valores comprobando siempre los límites: lo que llega por el bus no es de fiar.
struct Lector<'a> {
    b: &'a [u8],
    pos: usize,
    /// El emisor usa el orden de bytes contrario.
    be: bool,
}

impl Lector<'_> {
    fn alinear(&mut self, n: usize) {
        self.pos = self.pos.div_ceil(n) * n;
    }
    fn tomar(&mut self, n: usize) -> Option<&[u8]> {
        let r = self.b.get(self.pos..self.pos.checked_add(n)?)?;
        self.pos += n;
        Some(r)
    }
    fn u32(&mut self) -> Option<u32> {
        self.alinear(4);
        let be = self.be;
        let x: [u8; 4] = self.tomar(4)?.try_into().ok()?;
        Some(if be { u32::from_be_bytes(x) } else { u32::from_le_bytes(x) })
    }
    fn cadena(&mut self, n: usize) -> Option<String> {
        let s = String::from_utf8(self.tomar(n)?.to_vec()).ok()?;
        self.tomar(1)?;
        Some(s)
    }
    fn valor(&mut self, f: &str, nivel: u8) -> Option<Valor> {
        if nivel > 16 {
            return None;
        }
        self.alinear(alineacion(f));
        Some(match f.as_bytes().first()? {
            b'y' => Valor::Byte(self.tomar(1)?[0]),
            b'b' => Valor::Bool(self.u32()? != 0),
            b'i' => Valor::I32(self.u32()? as i32),
            b'u' | b'h' => Valor::U32(self.u32()?),
            b's' | b'o' => {
                let n = self.u32()? as usize;
                let s = self.cadena(n)?;
                if f == "o" { Valor::Ruta(s) } else { Valor::Texto(s) }
            }
            b'g' => {
                let n = self.tomar(1)?[0] as usize;
                Valor::Firma(self.cadena(n)?)
            }
            b'v' => {
                let Valor::Firma(g) = self.valor("g", nivel + 1)? else { return None };
                let (t, resto) = primer_tipo(&g)?;
                if !resto.is_empty() {
                    return None;
                }
                Valor::var(self.valor(t, nivel + 1)?)
            }
            b'a' => {
                let n = self.u32()? as usize;
                let el = &f[1..];
                self.alinear(alineacion(el));
                let fin = self.pos.checked_add(n).filter(|x| *x <= self.b.len())?;
                let mut v = Vec::new();
                while self.pos < fin {
                    v.push(self.valor(el, nivel + 1)?);
                }
                Valor::Lista(el.into(), v)
            }
            b'(' => Valor::Grupo(self.varios(&f[1..f.len() - 1], nivel + 1)?),
            b'{' => {
                let mut v = self.varios(&f[1..f.len() - 1], nivel + 1)?;
                let b = v.pop()?;
                Valor::Entrada(Box::new(v.pop()?), Box::new(b))
            }
            c @ (b'n' | b'q') => {
                let x = self.tomar(2)?;
                Valor::Otro(*c as char, x[0] as u64 | (x[1] as u64) << 8)
            }
            c @ (b'x' | b't' | b'd') => Valor::Otro(*c as char, u64::from_le_bytes(self.tomar(8)?.try_into().ok()?)),
            _ => return None,
        })
    }
    fn varios(&mut self, mut f: &str, nivel: u8) -> Option<Vec<Valor>> {
        let mut v = Vec::new();
        while !f.is_empty() {
            let (t, resto) = primer_tipo(f)?;
            v.push(self.valor(t, nivel)?);
            f = resto;
        }
        Some(v)
    }
}

/// Un mensaje del bus.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mensaje {
    /// 1 = llamada, 2 = respuesta, 3 = error, 4 = señal.
    pub tipo: u8,
    pub sin_respuesta: bool,
    pub serie: u32,
    pub ruta: String,
    pub interfaz: String,
    pub miembro: String,
    pub responde_a: u32,
    pub destino: String,
    pub remitente: String,
    pub cuerpo: Vec<Valor>,
}

const LLAMADA: u8 = 1;
const RESPUESTA: u8 = 2;
const ERROR: u8 = 3;
const SENAL: u8 = 4;
/// Tope de tamaño de un mensaje (el protocolo permite 128 MB; aquí nunca hace falta tanto).
const MAXIMO: usize = 8 << 20;

fn codificar(m: &Mensaje) -> Vec<u8> {
    let mut cuerpo = Vec::new();
    m.cuerpo.iter().for_each(|v| escribir(&mut cuerpo, v));
    let mut campos = Vec::new();
    let mut campo = |n: u8, v: Valor| campos.push(Valor::Grupo(vec![Valor::Byte(n), Valor::var(v)]));
    if !m.ruta.is_empty() {
        campo(1, Valor::Ruta(m.ruta.clone()));
    }
    for (n, t) in [(2, &m.interfaz), (3, &m.miembro), (6, &m.destino)] {
        if !t.is_empty() {
            campo(n, Valor::t(t));
        }
    }
    if m.tipo == ERROR {
        campo(4, Valor::t("org.freedesktop.DBus.Error.UnknownMethod"));
    }
    if m.responde_a > 0 {
        campo(5, Valor::U32(m.responde_a));
    }
    if !m.cuerpo.is_empty() {
        campo(8, Valor::Firma(m.cuerpo.iter().map(Valor::firma).collect()));
    }
    let mut b = vec![b'l', m.tipo, m.sin_respuesta as u8, 1];
    b.extend((cuerpo.len() as u32).to_le_bytes());
    b.extend(m.serie.to_le_bytes());
    escribir(&mut b, &Valor::Lista("(yv)".into(), campos));
    alinear(&mut b, 8);
    b.extend(cuerpo);
    b
}

/// Entiende un mensaje completo. `None` si está mal formado.
fn decodificar(b: &[u8]) -> Option<Mensaje> {
    let mut l = Lector { b, pos: 4, be: b.first()? == &b'B' };
    let mut m = Mensaje { tipo: *b.get(1)?, sin_respuesta: b.get(2)? & 1 == 1, ..Default::default() };
    let largo = l.u32()? as usize;
    m.serie = l.u32()?;
    let Valor::Lista(_, campos) = l.valor("a(yv)", 0)? else { return None };
    let mut firma = String::new();
    for c in campos {
        let Valor::Grupo(g) = c else { continue };
        let (Some(Valor::Byte(n)), Some(Valor::Variante(v))) = (g.first(), g.get(1)) else { continue };
        let t = || v.texto().unwrap_or("").to_string();
        match n {
            1 => m.ruta = t(),
            2 => m.interfaz = t(),
            3 => m.miembro = t(),
            5 => m.responde_a = v.u32().unwrap_or(0),
            6 => m.destino = t(),
            7 => m.remitente = t(),
            8 => firma = t(),
            _ => {}
        }
    }
    l.alinear(8);
    if b.len() != l.pos + largo {
        return None;
    }
    // El cuerpo se alinea desde su propio principio (que ya es múltiplo de 8).
    let mut c = Lector { b: &b[l.pos..], pos: 0, be: l.be };
    m.cuerpo = c.varios(&firma, 0)?;
    Some(m)
}

fn leer_mensaje(s: &mut UnixStream) -> std::io::Result<Option<Mensaje>> {
    let mut b = vec![0u8; 16];
    s.read_exact(&mut b)?;
    let n = |x: &[u8]| {
        let x: [u8; 4] = x.try_into().unwrap_or_default();
        (if b[0] == b'B' { u32::from_be_bytes(x) } else { u32::from_le_bytes(x) }) as usize
    };
    let (cuerpo, campos) = (n(&b[4..8]), n(&b[12..16]));
    let resto = campos.div_ceil(8) * 8;
    if cuerpo > MAXIMO || campos > MAXIMO {
        return Err(std::io::Error::other("mensaje demasiado grande"));
    }
    let ya = b.len();
    b.resize(ya + resto + cuerpo, 0);
    s.read_exact(&mut b[ya..])?;
    Ok(decodificar(&b))
}

/// Contesta las llamadas que llegan a nuestros objetos: `Some(cuerpo)` o `None` si no existe.
pub type Atiende = Box<dyn Fn(&Mensaje) -> Option<Vec<Valor>> + Send + Sync>;
pub type Escucha = Box<dyn Fn(&Mensaje) + Send + Sync>;

type Esperando = Arc<Mutex<HashMap<u32, Sender<Result<Vec<Valor>, String>>>>>;

/// Conexión al bus de la sesión.
#[derive(Clone)]
pub struct Bus {
    escritor: Arc<Mutex<UnixStream>>,
    serie: Arc<AtomicU32>,
    esperando: Esperando,
}

fn abrir_socket() -> Result<UnixStream, String> {
    use std::os::linux::net::SocketAddrExt;
    let mut direcciones: Vec<String> = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok().map(|d| d.split(';').map(str::to_string).collect()).unwrap_or_default();
    if let Some(d) = std::env::var_os("XDG_RUNTIME_DIR") {
        direcciones.push(format!("unix:path={}/bus", d.to_string_lossy()));
    }
    for d in &direcciones {
        let Some(datos) = d.strip_prefix("unix:") else { continue };
        for par in datos.split(',') {
            let s = match par.split_once('=') {
                Some(("path", p)) => UnixStream::connect(p).ok(),
                Some(("abstract", p)) => std::os::unix::net::SocketAddr::from_abstract_name(p).ok().and_then(|a| UnixStream::connect_addr(&a).ok()),
                _ => None,
            };
            if let Some(s) = s {
                return Ok(s);
            }
        }
    }
    Err("no hay bus de sesión".into())
}

impl Bus {
    /// Se conecta y deja un hilo atendiendo. `atiende` contesta llamadas y `escucha` recibe señales.
    pub fn conectar(atiende: Atiende, escucha: Escucha) -> Result<Bus, String> {
        use std::os::unix::fs::MetadataExt;
        let mut s = abrir_socket()?;
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let uid = std::fs::metadata("/proc/self").map_err(|e| e.to_string())?.uid().to_string();
        let hex: String = uid.bytes().map(|b| format!("{b:02x}")).collect();
        s.write_all(format!("\0AUTH EXTERNAL {hex}\r\n").as_bytes()).map_err(|e| e.to_string())?;
        let mut linea = Vec::new();
        while !linea.ends_with(b"\r\n") && linea.len() < 512 {
            let mut x = [0u8; 1];
            s.read_exact(&mut x).map_err(|e| e.to_string())?;
            linea.push(x[0]);
        }
        if !linea.starts_with(b"OK") {
            return Err("el bus rechazó la conexión".into());
        }
        s.write_all(b"BEGIN\r\n").map_err(|e| e.to_string())?;
        let _ = s.set_read_timeout(None);
        let mut lector = s.try_clone().map_err(|e| e.to_string())?;
        let bus = Bus { escritor: Arc::new(Mutex::new(s)), serie: Arc::new(AtomicU32::new(1)), esperando: Default::default() };
        let b2 = bus.clone();
        std::thread::Builder::new()
            .name("dbus".into())
            .spawn(move || {
                loop {
                    match leer_mensaje(&mut lector) {
                        Ok(Some(m)) => b2.recibir(m, &atiende, &escucha),
                        Ok(None) => log::debug!("dbus: mensaje no entendido"),
                        Err(e) => {
                            log::info!("dbus: conexión cerrada ({e})");
                            b2.esperando.lock().unwrap_or_else(|e| e.into_inner()).clear();
                            return;
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        bus.llamar("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "Hello", vec![])?;
        Ok(bus)
    }

    fn recibir(&self, m: Mensaje, atiende: &Atiende, escucha: &Escucha) {
        match m.tipo {
            RESPUESTA | ERROR => {
                if let Some(tx) = self.esperando.lock().unwrap_or_else(|e| e.into_inner()).remove(&m.responde_a) {
                    let texto = m.cuerpo.first().and_then(Valor::texto).unwrap_or("error de D-Bus").to_string();
                    let _ = tx.send(if m.tipo == ERROR { Err(texto) } else { Ok(m.cuerpo) });
                }
            }
            LLAMADA => {
                let r = atiende(&m);
                if !m.sin_respuesta {
                    let tipo = if r.is_some() { RESPUESTA } else { ERROR };
                    let cuerpo = r.unwrap_or_else(|| vec![Valor::t("no existe")]);
                    self.mandar(Mensaje { tipo, sin_respuesta: true, responde_a: m.serie, destino: m.remitente, cuerpo, ..Default::default() });
                }
            }
            SENAL => escucha(&m),
            _ => {}
        }
    }

    fn mandar(&self, mut m: Mensaje) -> u32 {
        m.serie = self.serie.fetch_add(1, Ordering::Relaxed);
        let b = codificar(&m);
        let _ = self.escritor.lock().unwrap_or_else(|e| e.into_inner()).write_all(&b);
        m.serie
    }

    /// Llama un método y espera la respuesta (no usar desde `atiende`/`escucha`).
    pub fn llamar(&self, destino: &str, ruta: &str, interfaz: &str, miembro: &str, cuerpo: Vec<Valor>) -> Result<Vec<Valor>, String> {
        let (tx, rx) = channel();
        let m = Mensaje { tipo: LLAMADA, ruta: ruta.into(), interfaz: interfaz.into(), miembro: miembro.into(), destino: destino.into(), cuerpo, ..Default::default() };
        // Se apunta antes de mandar: la respuesta podría llegar enseguida.
        let mut e = self.esperando.lock().unwrap_or_else(|e| e.into_inner());
        let serie = self.mandar(m);
        e.insert(serie, tx);
        drop(e);
        rx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| Err("el escritorio no respondió".into()))
    }

    pub fn senal(&self, ruta: &str, interfaz: &str, miembro: &str, cuerpo: Vec<Valor>) {
        self.mandar(Mensaje { tipo: SENAL, sin_respuesta: true, ruta: ruta.into(), interfaz: interfaz.into(), miembro: miembro.into(), cuerpo, ..Default::default() });
    }

    /// Pide recibir las señales que cumplan `regla`.
    pub fn suscribir(&self, regla: &str) {
        let _ = self.llamar("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "AddMatch", vec![Valor::t(regla)]);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn ejemplo() -> Mensaje {
        Mensaje {
            tipo: LLAMADA,
            serie: 7,
            ruta: "/a/b".into(),
            interfaz: "x.y".into(),
            miembro: "Hacer".into(),
            destino: ":1.5".into(),
            cuerpo: vec![
                Valor::t("hola ñ"),
                Valor::U32(5),
                Valor::Lista("s".into(), vec![Valor::t("a"), Valor::t("bcd")]),
                Valor::dic(vec![("uno", Valor::Bool(true)), ("img", Valor::bytes(&[1, 2, 3]))]),
                Valor::Grupo(vec![Valor::I32(-1), Valor::dic(vec![]), Valor::Lista("v".into(), vec![Valor::var(Valor::Ruta("/z".into()))])]),
                Valor::Byte(9),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn ida_y_vuelta() {
        let m = ejemplo();
        assert_eq!(decodificar(&codificar(&m)).unwrap(), m);
    }

    #[test]
    fn bytes_conocidos_del_estandar() {
        // "Hello" al bus, tal como lo manda libdbus.
        let m = Mensaje { tipo: LLAMADA, serie: 1, ruta: "/org/freedesktop/DBus".into(), interfaz: "org.freedesktop.DBus".into(), miembro: "Hello".into(), destino: "org.freedesktop.DBus".into(), ..Default::default() };
        let b = codificar(&m);
        assert_eq!(&b[..16], &[b'l', 1, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0x6d, 0, 0, 0]);
        assert_eq!(b.len() % 8, 0);
        assert_eq!(&b[16..24], &[1, 1, b'o', 0, 21, 0, 0, 0]);
    }

    #[test]
    fn firmas() {
        assert_eq!(primer_tipo("a{sv}av"), Some(("a{sv}", "av")));
        assert_eq!(primer_tipo("(ia{sv}av)u"), Some(("(ia{sv}av)", "u")));
        for mala in ["", "a", "(", "a(i", ")"] {
            assert_eq!(primer_tipo(mala), None, "{mala}");
        }
    }

    /// Un mensaje recortado o con bytes cambiados nunca hace fallar el programa.
    #[test]
    fn aguanta_basura() {
        let b = codificar(&ejemplo());
        for n in 0..b.len() {
            let _ = decodificar(&b[..n]);
            for x in [0u8, 0x7f, 0xff] {
                let mut c = b.clone();
                c[n] = x;
                let _ = decodificar(&c);
            }
        }
    }
}
