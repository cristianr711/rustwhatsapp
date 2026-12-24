//! Control local de la app por un socket Unix (lo usa el servidor MCP `mcp/whatsapp_mcp.py`
//! para que Claude pueda leer y enviar mensajes cuando el usuario se lo pida).
//!
//! Socket: `$XDG_RUNTIME_DIR/whatsapp-rust/control.sock` (o `/tmp/whatsapp-rust-$USER.sock`),
//! permisos 0600: solo el propio usuario puede conectarse.
//!
//! Protocolo: una petición JSON por línea `{"metodo": "...", "params": {...}}` y una respuesta
//! JSON por línea: `{"ok": true, "resultado": ...}` o `{"ok": false, "error": "..."}`.

use std::io::{BufRead, BufReader, Read};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

/// Puerto local del control en Windows (no hay sockets Unix): solo escucha en 127.0.0.1 y cada
/// petición debe traer el `token` guardado en `<datos>/control.token` (legible solo por el usuario).
#[cfg(windows)]
pub const PUERTO_WINDOWS: u16 = 47_777;

/// Conexión de un cliente (socket Unix o TCP local).
trait Flujo: std::io::Read + std::io::Write + Send + Sized + 'static {
    fn clonar(&self) -> std::io::Result<Self>;
    fn tiempo_lectura(&self, d: Option<Duration>);
}
#[cfg(unix)]
impl Flujo for UnixStream {
    fn clonar(&self) -> std::io::Result<Self> {
        self.try_clone()
    }
    fn tiempo_lectura(&self, d: Option<Duration>) {
        let _ = self.set_read_timeout(d);
    }
}
impl Flujo for std::net::TcpStream {
    fn clonar(&self) -> std::io::Result<Self> {
        self.try_clone()
    }
    fn tiempo_lectura(&self, d: Option<Duration>) {
        let _ = self.set_read_timeout(d);
    }
}

/// Token del control por TCP (Windows). `None` en Linux/macOS (el socket ya es privado).
fn token_esperado() -> Option<&'static str> {
    #[cfg(windows)]
    {
        static T: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        return Some(T.get_or_init(|| {
            use std::hash::{BuildHasher, Hasher};
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
            h.write_u32(std::process::id());
            let mut h2 = std::collections::hash_map::RandomState::new().build_hasher();
            h2.write_u64(h.finish());
            let t = format!("{:016x}{:016x}", h.finish(), h2.finish());
            let _ = std::fs::write(crate::estado::dir_base().join("control.token"), &t);
            t
        }));
    }
    #[allow(unreachable_code)]
    None
}
use std::path::PathBuf;
use std::time::Duration;

use chrono::TimeZone;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use crate::conexion::{AccionChat, Comando};
use crate::estado::{self, Cita, Compartido, Estado, Fase, Guarda};

/// Tamaño máximo de una petición (una línea).
const MAX_LINEA: u64 = 1 << 20;

/// Ruta del socket de control.
pub fn ruta_socket() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        Some(d) => PathBuf::from(d).join("whatsapp-rust").join("control.sock"),
        None => {
            let usuario = std::env::var("USER").unwrap_or_else(|_| "usuario".into());
            PathBuf::from(format!("/tmp/whatsapp-rust-{}.sock", estado::seguro(&usuario)))
        }
    }
}

/// Le pide a la app que ya está abierta que muestre su ventana. `false` si no contesta nadie.
pub fn mostrar_la_otra() -> bool {
    preguntar("mostrar").is_some()
}

/// ¿La app que está abierta es la 0.1.3 o una anterior? Esas no usan el candado de `instancia`: solo se
/// las reconoce porque contestan que no conocen el método.
pub fn hay_version_vieja() -> bool {
    preguntar("version").is_some_and(|r| es_vieja(&r))
}

fn es_vieja(respuesta: &Value) -> bool {
    respuesta["error"].as_str().is_some_and(|e| e.starts_with("Método desconocido"))
}

/// Manda una petición sin parámetros a la app que está abierta y espera su respuesta.
fn preguntar(metodo: &str) -> Option<Value> {
    #[cfg(unix)]
    let flujo = UnixStream::connect(ruta_socket());
    #[cfg(windows)]
    let flujo = std::net::TcpStream::connect(("127.0.0.1", PUERTO_WINDOWS));
    let mut flujo = flujo.ok()?;
    flujo.tiempo_lectura(Some(Duration::from_secs(2)));
    #[cfg(windows)]
    let token = std::fs::read_to_string(crate::estado::dir_base().join("control.token")).unwrap_or_default();
    #[cfg(unix)]
    let token = "";
    let peticion = json!({"metodo": metodo, "token": token}).to_string() + "\n";
    std::io::Write::write_all(&mut flujo, peticion.as_bytes()).ok()?;
    let mut linea = String::new();
    BufReader::new(flujo).take(MAX_LINEA).read_line(&mut linea).ok()?;
    serde_json::from_str(&linea).ok()
}

/// Arranca el servidor de control en un hilo propio. Si falla, solo lo registra en el log
/// (la app sigue funcionando sin control externo).
pub fn iniciar(estado: Compartido, tx: UnboundedSender<Comando>) {
    let ruta = ruta_socket();
    let res = std::thread::Builder::new()
        .name("ipc-control".into())
        .spawn(move || {
            if let Err(e) = servir(&ruta, estado, tx) {
                log::warn!("Control local (MCP) desactivado: {e}");
            }
        });
    if let Err(e) = res {
        log::warn!("No se pudo crear el hilo de control local: {e}");
    }
}

#[cfg(windows)]
fn servir(_ruta: &PathBuf, estado: Compartido, tx: UnboundedSender<Comando>) -> std::io::Result<()> {
    let _ = token_esperado();
    let oyente = std::net::TcpListener::bind(("127.0.0.1", PUERTO_WINDOWS))?;
    log::info!("Control local escuchando en 127.0.0.1:{PUERTO_WINDOWS}");
    for conexion in oyente.incoming() {
        let Ok(flujo) = conexion else { continue };
        let (e, t) = (estado.clone(), tx.clone());
        let _ = std::thread::Builder::new().name("ipc-cliente".into()).spawn(move || atender_cliente(flujo, e, t));
    }
    Ok(())
}

#[cfg(unix)]
fn servir(ruta: &PathBuf, estado: Compartido, tx: UnboundedSender<Comando>) -> std::io::Result<()> {
    if let Some(dir) = ruta.parent() {
        if ruta.to_string_lossy().contains("/whatsapp-rust/") {
            std::fs::create_dir_all(dir)?;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    if ruta.exists() {
        // ¿Hay otra instancia escuchando? Al cambiar de cuenta la anterior tarda un momento en
        // cerrarse: se le espera antes de rendirse.
        for intento in 0..25 {
            if UnixStream::connect(ruta).is_err() {
                break;
            }
            if intento == 24 {
                return Err(std::io::Error::other("ya hay otra instancia con el socket de control abierto"));
            }
            std::thread::sleep(Duration::from_millis(400));
        }
        let _ = std::fs::remove_file(ruta);
    }
    let oyente = UnixListener::bind(ruta)?;
    std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o600))?;
    log::info!("Control local escuchando en {}", ruta.display());

    for conexion in oyente.incoming() {
        let Ok(flujo) = conexion else { continue };
        let (e, t) = (estado.clone(), tx.clone());
        let _ = std::thread::Builder::new().name("ipc-cliente".into()).spawn(move || atender_cliente(flujo, e, t));
    }
    Ok(())
}

fn atender_cliente<F: Flujo>(flujo: F, estado: Compartido, tx: UnboundedSender<Comando>) {
    flujo.tiempo_lectura(Some(Duration::from_secs(300)));
    let Ok(mut escritor) = flujo.clonar() else { return };
    let mut lector = BufReader::new(flujo);
    loop {
        let mut linea = String::new();
        match lector.by_ref().take(MAX_LINEA).read_line(&mut linea) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if linea.trim().is_empty() {
            continue;
        }
        let respuesta = match serde_json::from_str::<Value>(&linea) {
            Ok(peticion) => {
                let metodo = peticion.get("metodo").and_then(Value::as_str).unwrap_or("").to_string();
                let params = peticion.get("params").cloned().unwrap_or_else(|| json!({}));
                let token_ok = token_esperado().is_none_or(|t| peticion.get("token").and_then(Value::as_str) == Some(t));
                if !token_ok {
                    let _ = std::io::Write::write_all(&mut escritor, b"{\"ok\":false,\"error\":\"token incorrecto\"}\n");
                    return;
                }
                match despachar(&metodo, &params, &estado, &tx) {
                    Ok(r) => json!({"ok": true, "resultado": r}),
                    Err(e) => json!({"ok": false, "error": e}),
                }
            }
            Err(e) => json!({"ok": false, "error": format!("JSON inválido: {e}")}),
        };
        let mut texto = respuesta.to_string();
        texto.push('\n');
        if std::io::Write::write_all(&mut escritor, texto.as_bytes()).and_then(|_| std::io::Write::flush(&mut escritor)).is_err() {
            return;
        }
    }
}

// ---------------------------------------------------------------------------
// Utilidades
// ---------------------------------------------------------------------------

fn bloquear(estado: &Compartido) -> Guarda<'_, Estado> {
    estado.lock().unwrap()
}

fn texto_param(params: &Value, clave: &str) -> Result<String, String> {
    params
        .get(clave)
        .and_then(Value::as_str)
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("Falta el parámetro '{clave}'"))
}

fn texto_opcional(params: &Value, clave: &str) -> Option<String> {
    params.get(clave).and_then(Value::as_str).map(|s| s.to_string()).filter(|s| !s.trim().is_empty())
}

fn numero_param(params: &Value, clave: &str, defecto: usize, maximo: usize) -> usize {
    params
        .get(clave)
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or(defecto)
        .clamp(1, maximo)
}

fn bool_param(params: &Value, clave: &str) -> bool {
    params.get(clave).and_then(Value::as_bool).unwrap_or(false)
}

/// Minúsculas y sin tildes para comparar nombres.
fn plano(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            otro => otro,
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn fecha_local(ts: i64) -> String {
    chrono::Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| d.to_rfc3339())
        .unwrap_or_default()
}

fn recortar(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut r: String = s.chars().take(max).collect();
        r.push('…');
        r
    }
}

fn exigir_conexion(e: &Estado) -> Result<(), String> {
    match &e.fase {
        Fase::Conectado => Ok(()),
        Fase::Conectando => Err("WhatsApp todavía se está conectando; inténtalo en unos segundos".into()),
        Fase::Qr(_) => Err("WhatsApp no tiene sesión: hay que escanear el código QR en la app".into()),
        Fase::Desconectado(m) => Err(format!("WhatsApp está desconectado: {m}")),
    }
}

fn mandar(tx: &UnboundedSender<Comando>, cmd: Comando) -> Result<(), String> {
    tx.send(cmd).map_err(|_| "El hilo de conexión de WhatsApp no está activo".to_string())
}

/// Resuelve `chat` (jid exacto, número de teléfono o nombre) a un jid.
/// Los chats restringidos (con código secreto) no se pueden usar desde aquí.
fn resolver_chat(e: &Estado, consulta: &str) -> Result<String, String> {
    let consulta = consulta.trim();
    // 1. jid exacto (o un @lid que conocemos por su número).
    if consulta.contains('@') {
        let jid = e.normalizar(consulta);
        if jid == "status@broadcast" {
            return Err("Los estados no se manejan desde aquí".into());
        }
        if let Some(c) = e.datos.chats.get(&jid) {
            if c.bloqueado {
                return Err("Ese chat está restringido (código secreto); no se puede usar por control remoto".into());
            }
        }
        return Ok(jid);
    }
    // 2. Número de teléfono ("+57 300 123 4567"). Pasa por la misma comprobación de restringidos.
    let digitos: String = consulta.chars().filter(|c| c.is_ascii_digit()).collect();
    let solo_numero = consulta.chars().all(|c| c.is_ascii_digit() || " +-().".contains(c));
    if solo_numero && digitos.len() >= 7 {
        return resolver_chat(e, &format!("{digitos}@s.whatsapp.net"));
    }
    // 3. Por nombre (chats y contactos).
    let buscado = plano(consulta);
    if buscado.is_empty() {
        return Err("Indica un chat (jid, número o nombre)".into());
    }
    let mut candidatos: Vec<(String, String)> = Vec::new();
    let mut vistos = std::collections::HashSet::new();
    let mut agregar = |jid: &str, candidatos: &mut Vec<(String, String)>| {
        let jid = e.normalizar(jid);
        if jid == "status@broadcast" || !vistos.insert(jid.clone()) {
            return;
        }
        if e.datos.chats.get(&jid).is_some_and(|c| c.bloqueado) {
            return;
        }
        candidatos.push((jid.clone(), e.nombre_de(&jid)));
    };
    for jid in e.datos.chats.keys() {
        agregar(jid, &mut candidatos);
    }
    for jid in e.datos.nombres.keys().chain(e.datos.contactos.iter()) {
        agregar(jid, &mut candidatos);
    }
    let exactos: Vec<&(String, String)> = candidatos.iter().filter(|(_, n)| plano(n) == buscado).collect();
    let elegidos: Vec<&(String, String)> = if exactos.is_empty() {
        candidatos.iter().filter(|(_, n)| plano(n).contains(&buscado)).collect()
    } else {
        exactos
    };
    match elegidos.len() {
        0 => Err(format!("No encontré ningún chat o contacto llamado «{consulta}»")),
        1 => Ok(elegidos[0].0.clone()),
        n => {
            let lista: Vec<String> =
                elegidos.iter().take(20).map(|(jid, nombre)| format!("{nombre} ({jid})")).collect();
            Err(format!(
                "«{consulta}» coincide con {n} chats; usa el jid exacto: {}{}",
                lista.join("; "),
                if n > 20 { "; …" } else { "" }
            ))
        }
    }
}

// ---------------------------------------------------------------------------
// Métodos
// ---------------------------------------------------------------------------

fn despachar(metodo: &str, params: &Value, estado: &Compartido, tx: &UnboundedSender<Comando>) -> Result<Value, String> {
    if metodo == "mostrar" {
        crate::escritorio::pedir(crate::escritorio::Peticion::Mostrar);
        return Ok(json!({"mostrada": true}));
    }
    if metodo == "version" {
        return Ok(json!({"version": env!("CARGO_PKG_VERSION")}));
    }
    // Con el bloqueo puesto, los chats tampoco se pueden leer ni usar desde fuera.
    if metodo != "estado" && bloquear(estado).bloqueada {
        return Err("La app está bloqueada con contraseña: desbloquéala primero en su ventana".into());
    }
    match metodo {
        "estado" => m_estado(estado),
        "listar_chats" => m_listar_chats(params, estado),
        "leer_mensajes" => m_leer_mensajes(params, estado),
        "buscar_contacto" => m_buscar_contacto(params, estado),
        "buscar_mensajes" => m_buscar_mensajes(params, estado),
        "enviar_mensaje" => m_enviar_mensaje(params, estado, tx),
        "marcar_leido" => m_marcar_leido(params, estado, tx),
        "enviar_archivo" => m_enviar_archivo(params, estado, tx),
        "reaccionar" => m_reaccionar(params, estado, tx),
        "" => Err("Falta 'metodo'".into()),
        otro => Err(format!("Método desconocido: {otro}")),
    }
}

fn m_estado(estado: &Compartido) -> Result<Value, String> {
    let e = bloquear(estado);
    let (fase, detalle) = match &e.fase {
        Fase::Conectando => ("conectando", String::new()),
        Fase::Qr(_) => ("esperando_qr", String::new()),
        Fase::Conectado => ("conectado", String::new()),
        Fase::Desconectado(m) => ("desconectado", m.clone()),
    };
    let no_leidos: u32 = e.chats_ordenados().iter().map(|c| c.no_leidos).sum();
    Ok(json!({
        "fase": fase,
        "detalle": detalle,
        "mi_numero": e.datos.yo,
        "mi_nombre": e.datos.mi_nombre,
        "chats_con_no_leidos": e.chats_ordenados().iter().filter(|c| c.no_leidos > 0).count(),
        "mensajes_no_leidos": no_leidos,
    }))
}

fn m_listar_chats(params: &Value, estado: &Compartido) -> Result<Value, String> {
    let limite = numero_param(params, "limite", 30, 500);
    let solo_no_leidos = bool_param(params, "solo_no_leidos");
    let buscar = texto_opcional(params, "buscar").map(|s| plano(&s));
    let e = bloquear(estado);
    let mut chats = e.chats_ordenados();
    chats.sort_by(|a, b| b.ultimo_ts.cmp(&a.ultimo_ts));
    let lista: Vec<Value> = chats
        .into_iter()
        .filter(|c| !solo_no_leidos || c.no_leidos > 0)
        .filter_map(|c| {
            let nombre = e.nombre_de(&c.id);
            if let Some(b) = &buscar {
                if !plano(&nombre).contains(b.as_str()) && !c.id.contains(b.as_str()) {
                    return None;
                }
            }
            let ultimo = c.mensajes.last().map(|m| {
                let r = if m.eliminado { "Se eliminó este mensaje".to_string() } else { m.resumen() };
                let r = recortar(&r, 200);
                if m.de_mi { format!("Tú: {r}") } else { r }
            });
            Some(json!({
                "jid": c.id,
                "nombre": nombre,
                "no_leidos": c.no_leidos,
                "ultimo_mensaje": ultimo.unwrap_or_default(),
                "ts": fecha_local(c.ultimo_ts),
                "archivado": c.archivado,
                "fijado": c.fijado,
                "silenciado": c.silenciado,
                "es_grupo": c.id.ends_with("@g.us"),
            }))
        })
        .take(limite)
        .collect();
    Ok(Value::Array(lista))
}

fn m_leer_mensajes(params: &Value, estado: &Compartido) -> Result<Value, String> {
    let consulta = texto_param(params, "chat")?;
    let limite = numero_param(params, "limite", 30, 500);
    let e = bloquear(estado);
    let jid = resolver_chat(&e, &consulta)?;
    let Some(chat) = e.datos.chats.get(&jid) else {
        return Ok(json!({"jid": jid, "nombre": e.nombre_de(&jid), "mensajes": []}));
    };
    let es_grupo = jid.ends_with("@g.us");
    let inicio = chat.mensajes.len().saturating_sub(limite);
    let mensajes: Vec<Value> = chat.mensajes[inicio..]
        .iter()
        .map(|m| {
            let autor = if m.de_mi {
                "Tú".to_string()
            } else if !m.autor_jid.is_empty() {
                e.nombre_de(&m.autor_jid)
            } else if !m.autor.is_empty() {
                m.autor.clone()
            } else if es_grupo {
                String::new()
            } else {
                e.nombre_de(&jid)
            };
            let texto = if m.eliminado { "Se eliminó este mensaje".to_string() } else { m.resumen() };
            let cita = m.cita.as_ref().map(|c| {
                json!({
                    "id": c.id,
                    "de_mi": c.de_mi,
                    "autor": if c.de_mi { "Tú".to_string() } else { e.nombre_de(&c.autor_jid) },
                    "texto": recortar(&c.texto, 300),
                })
            });
            let reacciones: Vec<Value> = m
                .reacciones
                .iter()
                .map(|(emoji, quien)| {
                    json!({"emoji": emoji, "de": if quien.is_empty() { "Tú".to_string() } else { e.nombre_de(quien) }})
                })
                .collect();
            json!({
                "id": m.id,
                "de_mi": m.de_mi,
                "autor": autor,
                "texto": texto,
                "ts": fecha_local(m.ts),
                "tipo_media": m.media.as_ref().map(|x| format!("{:?}", x.tipo)),
                "nombre_archivo": m.media.as_ref().map(|x| x.nombre.clone()).filter(|n| !n.is_empty()),
                "cita": cita,
                "reacciones": reacciones,
                "editado": m.editado,
                "envio": estado_envio(m),
                "reenviado": m.reenviado > 0,
                "enlace": m.enlace.as_ref().map(|l| l.url.clone()),
            })
        })
        .collect();
    Ok(json!({
        "jid": jid,
        "nombre": e.nombre_de(&jid),
        "no_leidos": chat.no_leidos,
        "mensajes": mensajes,
    }))
}

fn m_buscar_contacto(params: &Value, estado: &Compartido) -> Result<Value, String> {
    let texto = texto_param(params, "texto")?;
    let buscado = plano(&texto);
    let digitos: String = texto.chars().filter(|c| c.is_ascii_digit()).collect();
    let e = bloquear(estado);
    let mut vistos = std::collections::HashSet::new();
    let mut res: Vec<(bool, String, String)> = Vec::new();
    let candidatos = e
        .datos
        .contactos
        .iter()
        .chain(e.datos.nombres.keys())
        .chain(e.datos.chats.keys())
        .cloned()
        .collect::<Vec<_>>();
    for jid in candidatos {
        let jid = e.normalizar(&jid);
        if jid == "status@broadcast" || jid.ends_with("@newsletter") || !vistos.insert(jid.clone()) {
            continue;
        }
        if e.datos.chats.get(&jid).is_some_and(|c| c.bloqueado) {
            continue;
        }
        let nombre = e.nombre_de(&jid);
        let coincide = plano(&nombre).contains(&buscado)
            || (digitos.len() >= 3 && jid.split('@').next().unwrap_or("").contains(&digitos));
        if coincide {
            res.push((e.datos.contactos.contains(&jid), jid, nombre));
        }
    }
    // Contactos guardados primero, luego por nombre.
    res.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.to_lowercase().cmp(&b.2.to_lowercase())));
    Ok(Value::Array(
        res.into_iter()
            .take(50)
            .map(|(guardado, jid, nombre)| {
                json!({"jid": jid, "nombre": nombre, "guardado": guardado, "es_grupo": jid.ends_with("@g.us")})
            })
            .collect(),
    ))
}

/// Busca un texto en los mensajes de todos los chats (menos los restringidos).
fn m_buscar_mensajes(params: &Value, estado: &Compartido) -> Result<Value, String> {
    let texto = texto_param(params, "texto")?;
    let limite = numero_param(params, "limite", 20, 80);
    let v = crate::ui::buscar::ahora(estado, &texto);
    Ok(Value::Array(
        v.into_iter()
            .take(limite)
            .map(|m| json!({"jid": m.chat, "chat": m.nombre, "id": m.id, "autor": m.autor, "ts": fecha_local(m.ts), "texto": format!("{}{}{}", m.antes, m.hallado, m.despues)}))
            .collect(),
    ))
}

/// Cómo va un mensaje mío, para poder comprobar un envío.
fn estado_envio(m: &estado::Mensaje) -> Option<&'static str> {
    m.de_mi.then_some(match (m.fallido, m.envio) {
        (true, _) => "fallido",
        (_, 0) => "en_cola",
        (_, 1) => "enviado",
        (_, 2) => "entregado",
        _ => "leido",
    })
}

fn m_enviar_mensaje(params: &Value, estado: &Compartido, tx: &UnboundedSender<Comando>) -> Result<Value, String> {
    let consulta = texto_param(params, "chat")?;
    let texto = texto_param(params, "texto")?;
    let responder = texto_opcional(params, "responder_a_id");
    let (jid, cita) = {
        let e = bloquear(estado);
        exigir_conexion(&e)?;
        let jid = resolver_chat(&e, &consulta)?;
        let cita = match &responder {
            Some(id) => {
                let m = e.mensaje(&jid, id).ok_or_else(|| format!("No encontré el mensaje {id} en ese chat"))?;
                Some(Cita {
                    id: m.id.clone(),
                    autor_jid: m.autor_jid.clone(),
                    de_mi: m.de_mi,
                    texto: m.texto.clone(),
                    media: m.media.as_ref().map(|x| x.tipo),
                })
            }
            None => None,
        };
        (jid, cita)
    };
    mandar(tx, Comando::Enviar { chat: jid.clone(), texto, cita })?;
    let nombre = bloquear(estado).nombre_de(&jid);
    // Todavía no ha salido: el estado real se ve en `leer_mensajes` (campo `envio`).
    Ok(json!({"en_cola": true, "jid": jid, "nombre": nombre}))
}

fn m_marcar_leido(params: &Value, estado: &Compartido, tx: &UnboundedSender<Comando>) -> Result<Value, String> {
    let consulta = texto_param(params, "chat")?;
    let (jid, mensajes) = {
        let mut e = bloquear(estado);
        exigir_conexion(&e)?;
        let jid = resolver_chat(&e, &consulta)?;
        let mut mensajes: Vec<(String, String)> = Vec::new();
        if let Some(c) = e.datos.chats.get_mut(&jid) {
            mensajes = c
                .mensajes
                .iter()
                .rev()
                .filter(|m| !m.de_mi)
                .take(c.no_leidos.min(50) as usize)
                .map(|m| (m.id.clone(), m.autor_jid.clone()))
                .collect();
            c.no_leidos = 0;
        }
        e.sucio = true;
        (jid, mensajes)
    };
    let cantidad = mensajes.len();
    if !mensajes.is_empty() {
        mandar(tx, Comando::MarcarLeido { chat: jid.clone(), mensajes })?;
    }
    mandar(tx, Comando::AccionChat { chat: jid.clone(), accion: AccionChat::MarcarLeido(true) })?;
    estado::redibujar();
    Ok(json!({"marcado": true, "jid": jid, "mensajes_confirmados": cantidad}))
}

fn m_enviar_archivo(params: &Value, estado: &Compartido, tx: &UnboundedSender<Comando>) -> Result<Value, String> {
    let consulta = texto_param(params, "chat")?;
    let ruta_texto = texto_param(params, "ruta")?;
    let texto = texto_opcional(params, "texto").unwrap_or_default();
    let como_documento = bool_param(params, "como_documento");
    let ruta = PathBuf::from(&ruta_texto);
    if !ruta.is_absolute() {
        return Err("La ruta del archivo debe ser absoluta".into());
    }
    let meta = std::fs::metadata(&ruta).map_err(|e| format!("No se puede leer {ruta_texto}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("{ruta_texto} no es un archivo"));
    }
    let jid = {
        let e = bloquear(estado);
        exigir_conexion(&e)?;
        resolver_chat(&e, &consulta)?
    };
    mandar(tx, Comando::EnviarArchivo { chat: jid.clone(), ruta, como_documento, texto })?;
    let nombre = bloquear(estado).nombre_de(&jid);
    Ok(json!({"enviando": true, "jid": jid, "nombre": nombre, "bytes": meta.len()}))
}

fn m_reaccionar(params: &Value, estado: &Compartido, tx: &UnboundedSender<Comando>) -> Result<Value, String> {
    let consulta = texto_param(params, "chat")?;
    let id = texto_param(params, "id")?;
    // Emoji vacío = quitar mi reacción.
    let emoji = params.get("emoji").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let cmd = {
        let e = bloquear(estado);
        exigir_conexion(&e)?;
        let jid = resolver_chat(&e, &consulta)?;
        let m = e.mensaje(&jid, &id).ok_or_else(|| format!("No encontré el mensaje {id} en ese chat"))?;
        Comando::Reaccionar { chat: jid, id: m.id.clone(), autor_jid: m.autor_jid.clone(), de_mi: m.de_mi, emoji: emoji.clone() }
    };
    mandar(tx, cmd)?;
    Ok(json!({"reaccion": emoji, "id": id}))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn reconoce_a_las_versiones_viejas() {
        // Lo que contesta la 0.1.3 a un método que no conoce.
        assert!(es_vieja(&json!({"ok": false, "error": "Método desconocido: version"})));
        assert!(!es_vieja(&json!({"ok": true, "resultado": {"version": "0.1.4"}})));
        assert!(!es_vieja(&json!({"ok": false, "error": "token incorrecto"})));
    }
}
