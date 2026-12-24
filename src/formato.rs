//! Formato de los mensajes, igual que WhatsApp: `*negrita*`, `_cursiva_`, `~tachado~`,
//! `` `código` ``, bloques ```` ```mono``` ````, citas `> `, listas `- ` / `1. `, enlaces, correos,
//! teléfonos y menciones `@número`.
//!
//! Aquí solo se analiza el texto (sin nada de interfaz); `ui/conversacion.rs` lo pinta.

/// Cómo se pinta un tramo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Estilo {
    pub negrita: bool,
    pub cursiva: bool,
    pub tachado: bool,
    /// Letra de ancho fijo (código).
    pub mono: bool,
    /// Texto secundario: líneas de cita, viñetas y números de lista.
    pub tenue: bool,
}

/// Qué pasa al pulsar un tramo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Enlace {
    /// Dirección completa, lista para abrir (`https://…` o `mailto:…`).
    Web(String),
    /// jid de la persona (mención o número de teléfono).
    Persona(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tramo {
    pub texto: String,
    pub estilo: Estilo,
    pub enlace: Option<Enlace>,
}

/// Resuelve el número de una mención ("573001234567") a (jid, nombre).
pub type Nombres<'a> = &'a dyn Fn(&str) -> Option<(String, String)>;

/// Analiza el texto completo de un mensaje.
pub fn analizar(texto: &str, nombres: Nombres) -> Vec<Tramo> {
    let mut out = Vec::new();
    let mut resto = texto;
    // Los bloques ``` pueden ocupar varias líneas y dentro no se interpreta nada.
    while let Some(a) = resto.find("```") {
        let dentro = &resto[a + 3..];
        let Some(b) = dentro.find("```") else { break };
        if dentro[..b].trim().is_empty() {
            break;
        }
        lineas(&resto[..a], nombres, &mut out);
        poner(&mut out, dentro[..b].trim_matches('\n'), Estilo { mono: true, ..Default::default() }, None);
        resto = &dentro[b + 3..];
    }
    lineas(resto, nombres, &mut out);
    out
}

/// El texto sin marcas de formato y con los nombres de las menciones, en una sola línea
/// (lista de chats, citas y notificaciones).
pub fn plano(texto: &str, nombres: Nombres) -> String {
    // Atajo para lo más común: sin marcas no hay nada que analizar.
    let t: String = if texto.contains(['*', '_', '~', '`', '@', '>']) {
        analizar(texto, nombres).into_iter().map(|t| t.texto).collect()
    } else {
        texto.to_string()
    };
    t.replace('\n', " ")
}

fn poner(out: &mut Vec<Tramo>, t: &str, estilo: Estilo, enlace: Option<Enlace>) {
    if t.is_empty() {
        return;
    }
    if let Some(u) = out.last_mut().filter(|u| u.estilo == estilo && u.enlace.is_none() && enlace.is_none()) {
        u.texto.push_str(t);
        return;
    }
    out.push(Tramo { texto: t.to_string(), estilo, enlace });
}

fn lineas(t: &str, nombres: Nombres, out: &mut Vec<Tramo>) {
    let tenue = Estilo { tenue: true, ..Default::default() };
    for (i, linea) in t.split('\n').enumerate() {
        if i > 0 {
            poner(out, "\n", Estilo::default(), None);
        }
        // Las marcas de línea solo valen al principio de una línea del mensaje.
        let al_inicio = i > 0 || out.last().is_none_or(|u| u.texto.ends_with('\n'));
        if al_inicio {
            if let Some(r) = linea.strip_prefix("> ").filter(|r| !r.trim().is_empty()) {
                poner(out, "▎", tenue, None);
                enlinea(r, tenue, nombres, out);
                continue;
            }
            if let Some(r) = linea.strip_prefix("- ").or_else(|| linea.strip_prefix("* ")).filter(|r| !r.trim().is_empty()) {
                poner(out, "  •  ", tenue, None);
                enlinea(r, Estilo::default(), nombres, out);
                continue;
            }
            let digitos = linea.bytes().take_while(u8::is_ascii_digit).count();
            if (1..=3).contains(&digitos) {
                if let Some(r) = linea[digitos..].strip_prefix(". ").filter(|r| !r.trim().is_empty()) {
                    poner(out, &format!("  {}.  ", &linea[..digitos]), tenue, None);
                    enlinea(r, Estilo::default(), nombres, out);
                    continue;
                }
            }
        }
        enlinea(linea, Estilo::default(), nombres, out);
    }
}

/// Marcas dentro de una línea, con anidamiento (`*_así_*`).
fn enlinea(t: &str, estilo: Estilo, nombres: Nombres, out: &mut Vec<Tramo>) {
    let mut inicio = 0;
    let mut i = 0;
    while i < t.len() {
        let Some(c) = t[i..].chars().next() else { break };
        let nuevo = match c {
            '*' if !estilo.negrita => Estilo { negrita: true, ..estilo },
            '_' if !estilo.cursiva => Estilo { cursiva: true, ..estilo },
            '~' if !estilo.tachado => Estilo { tachado: true, ..estilo },
            '`' => Estilo { mono: true, ..estilo },
            _ => {
                i += c.len_utf8();
                continue;
            }
        };
        let Some(fin) = cierre(t, i, c) else {
            i += 1;
            continue;
        };
        palabras(&t[inicio..i], estilo, nombres, out);
        let dentro = &t[i + 1..fin];
        if c == '`' {
            poner(out, dentro, nuevo, None);
        } else {
            enlinea(dentro, nuevo, nombres, out);
        }
        i = fin + 1;
        inicio = i;
    }
    palabras(&t[inicio..], estilo, nombres, out);
}

/// Posición de la marca que cierra la abierta en `a`, con las reglas de WhatsApp: la marca va
/// pegada al texto por dentro y separada de otras letras por fuera ("2*3*4" no es negrita).
fn cierre(t: &str, a: usize, marca: char) -> Option<usize> {
    let antes = t[..a].chars().next_back();
    if antes.is_some_and(char::is_alphanumeric) {
        return None;
    }
    let cuerpo = &t[a + 1..];
    if cuerpo.chars().next().is_none_or(|c| c.is_whitespace() || c == marca) {
        return None;
    }
    // Dentro de una dirección web las marcas no cuentan (https://…/una_ruta_larga).
    let mut previo = ' ';
    for (i, c) in cuerpo.char_indices() {
        if c == marca && i > 0 && !previo.is_whitespace() {
            let despues = cuerpo[i + 1..].chars().next();
            if despues.is_none_or(|d| !d.is_alphanumeric()) {
                return Some(a + 1 + i);
            }
        }
        previo = c;
    }
    None
}

/// Separa enlaces, correos, teléfonos y menciones del texto normal.
fn palabras(t: &str, estilo: Estilo, nombres: Nombres, out: &mut Vec<Tramo>) {
    let mut pos = 0;
    while pos < t.len() {
        // Teléfono: puede llevar espacios, así que se mira antes de partir por palabras.
        if let Some((largo, jid)) = telefono(&t[pos..]).filter(|_| pos == 0 || t[..pos].ends_with(|c: char| !c.is_alphanumeric())) {
            poner(out, &t[pos..pos + largo], estilo, Some(Enlace::Persona(jid)));
            pos += largo;
            continue;
        }
        let palabra = t[pos..].split(char::is_whitespace).next().unwrap_or("");
        if palabra.is_empty() {
            let c = t[pos..].chars().next().map(char::len_utf8).unwrap_or(1);
            poner(out, &t[pos..pos + c], estilo, None);
            pos += c;
            continue;
        }
        una_palabra(palabra, estilo, nombres, out);
        pos += palabra.len();
    }
}

fn una_palabra(p: &str, estilo: Estilo, nombres: Nombres, out: &mut Vec<Tramo>) {
    let ini = p.len() - p.trim_start_matches(['(', '[', '{', '"', '\'', '«', '“', '¿', '¡', '<']).len();
    let mut cuerpo = &p[ini..];
    if let Some(m) = cuerpo.strip_prefix('@') {
        let n = m.bytes().take_while(u8::is_ascii_digit).count();
        if n >= 5 {
            if let Some((jid, nombre)) = nombres(&m[..n]) {
                poner(out, &p[..ini], estilo, None);
                poner(out, &format!("@{nombre}"), estilo, Some(Enlace::Persona(jid)));
                poner(out, &m[n..], estilo, None);
                return;
            }
        }
    }
    // Signos del final de la frase que no son parte de la dirección; un ")" solo si está de más.
    loop {
        let Some(c) = cuerpo.chars().next_back() else { break };
        let sobra = match c {
            '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\'' | '»' | '”' | '…' | '>' => true,
            ')' => cuerpo.matches(')').count() > cuerpo.matches('(').count(),
            ']' => cuerpo.matches(']').count() > cuerpo.matches('[').count(),
            _ => false,
        };
        if !sobra {
            break;
        }
        cuerpo = &cuerpo[..cuerpo.len() - c.len_utf8()];
    }
    match direccion(cuerpo) {
        Some(url) => {
            poner(out, &p[..ini], estilo, None);
            poner(out, cuerpo, estilo, Some(Enlace::Web(url)));
            poner(out, &p[ini + cuerpo.len()..], estilo, None);
        }
        None => poner(out, p, estilo, None),
    }
}

/// Dominios que se reconocen sin `http://` ni `www.` delante.
const DOMINIOS: &[&str] = &[
    "com", "net", "org", "io", "co", "es", "mx", "ar", "cl", "pe", "ec", "ve", "uy", "py", "bo", "cr", "pa", "gt", "do", "br", "us", "uk", "ca", "de", "fr",
    "it", "pt", "eu", "app", "dev", "gov", "edu", "info", "biz", "me", "tv", "ai", "gg", "ly", "be", "gl", "to", "sh", "rs", "xyz", "online", "site", "store",
    "shop", "blog", "cloud", "live", "news", "link", "page", "tech", "world", "club", "lat",
];

/// Si la palabra es una dirección web o un correo, la devuelve lista para abrir.
fn direccion(p: &str) -> Option<String> {
    let bajo = p.to_ascii_lowercase();
    for esquema in ["https://", "http://"] {
        if bajo.starts_with(esquema) {
            let resto = &p[esquema.len()..];
            return resto.chars().next().filter(|c| c.is_alphanumeric() || *c == '[').map(|_| p.to_string());
        }
    }
    if let Some((usuario, dominio)) = p.split_once('@') {
        let ok = !usuario.is_empty() && usuario.chars().all(|c| c.is_ascii_alphanumeric() || "._%+-".contains(c)) && es_dominio(dominio, true);
        return ok.then(|| format!("mailto:{p}"));
    }
    let host = bajo.split(['/', '?', '#', ':']).next().unwrap_or("");
    es_dominio(host, !host.starts_with("www.")).then(|| format!("https://{p}"))
}

fn es_dominio(h: &str, exigir_conocido: bool) -> bool {
    let partes: Vec<&str> = h.split('.').collect();
    if partes.len() < 2 || partes.iter().any(|x| x.is_empty() || x.starts_with('-') || !x.chars().all(|c| c.is_alphanumeric() || c == '-')) {
        return false;
    }
    let ultimo = partes[partes.len() - 1].to_ascii_lowercase();
    if exigir_conocido { DOMINIOS.contains(&ultimo.as_str()) } else { ultimo.len() >= 2 && ultimo.chars().all(char::is_alphabetic) }
}

/// Teléfono internacional al principio de `t` ("+57 300 123 4567"): (bytes que ocupa, jid).
fn telefono(t: &str) -> Option<(usize, String)> {
    let resto = t.strip_prefix('+')?;
    let mut digitos = String::new();
    let mut fin = 0;
    for (i, c) in resto.char_indices() {
        if c.is_ascii_digit() {
            digitos.push(c);
            fin = i + 1;
        } else if !matches!(c, ' ' | '-' | '(' | ')' | '\u{a0}') || i > fin + 1 {
            break;
        }
    }
    (8..=15).contains(&digitos.len()).then(|| (fin + 1, format!("{digitos}@s.whatsapp.net")))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn nadie(_: &str) -> Option<(String, String)> {
        None
    }

    /// Representación corta: [b]negrita, [i]cursiva, [s]tachado, [m]mono, <enlace>.
    fn ver(t: &str) -> String {
        analizar(t, &|n| (n == "573001112233").then(|| ("573001112233@s.whatsapp.net".into(), "Ana".into())))
            .iter()
            .map(|t| {
                let e = t.estilo;
                let marcas: String = [(e.negrita, 'b'), (e.cursiva, 'i'), (e.tachado, 's'), (e.mono, 'm')].iter().filter(|x| x.0).map(|x| x.1).collect();
                let cuerpo = match &t.enlace {
                    Some(Enlace::Web(u)) => format!("<{}|{u}>", t.texto),
                    Some(Enlace::Persona(j)) => format!("<{}|{j}>", t.texto),
                    None => t.texto.clone(),
                };
                if marcas.is_empty() { cuerpo } else { format!("[{marcas}:{cuerpo}]") }
            })
            .collect()
    }

    #[test]
    fn formato_basico_y_anidado() {
        assert_eq!(ver("hola *mundo*"), "hola [b:mundo]");
        assert_eq!(ver("_a_ ~b~ `c`"), "[i:a] [s:b] [m:c]");
        assert_eq!(ver("*negrita _y cursiva_*"), "[b:negrita ][bi:y cursiva]");
        assert_eq!(ver("```let x = *1*;```"), "[m:let x = *1*;]");
    }

    #[test]
    fn lo_que_no_es_formato_se_queda_igual() {
        for t in ["2*3*4", "a * b * c", "**", "*", "nombre_de_variable_larga", "~", "``` ```", "*sin cerrar", "3 * 4 = 12*"] {
            assert_eq!(ver(t), t, "{t}");
        }
    }

    #[test]
    fn enlaces() {
        assert_eq!(ver("mira https://a.com/x_y_z?q=1."), "mira <https://a.com/x_y_z?q=1|https://a.com/x_y_z?q=1>.");
        assert_eq!(ver("(www.ejemplo.org)"), "(<www.ejemplo.org|https://www.ejemplo.org>)");
        assert_eq!(ver("github.com/emilk/egui, ok"), "<github.com/emilk/egui|https://github.com/emilk/egui>, ok");
        assert_eq!(ver("https://es.wikipedia.org/wiki/Rust_(lenguaje)"), "<https://es.wikipedia.org/wiki/Rust_(lenguaje)|https://es.wikipedia.org/wiki/Rust_(lenguaje)>");
        assert_eq!(ver("escribe a yo@correo.co!"), "escribe a <yo@correo.co|mailto:yo@correo.co>!");
        for t in ["archivo.rs.bak", "hola.como.estas", "3.14", "a.b", "fin.Otra", "https://", "javascript:alert(1)", "file:///etc/passwd"] {
            assert_eq!(ver(t), t, "{t}");
        }
    }

    #[test]
    fn menciones_y_telefonos() {
        assert_eq!(ver("hola @573001112233, ven"), "hola <@Ana|573001112233@s.whatsapp.net>, ven");
        assert_eq!(ver("@999999999 quién"), "@999999999 quién");
        assert_eq!(ver("llama al +57 300 111 2233 hoy"), "llama al <+57 300 111 2233|573001112233@s.whatsapp.net> hoy");
        assert_eq!(ver("2 + 2 = 4 y +5"), "2 + 2 = 4 y +5");
    }

    #[test]
    fn citas_y_listas() {
        assert_eq!(ver("> hola\n- uno\n2. dos"), "▎hola\n  •  uno\n  2.  dos");
        assert_eq!(ver("* con asterisco"), "  •  con asterisco");
        assert_eq!(ver("5 - 3"), "5 - 3");
    }

    #[test]
    fn texto_plano() {
        assert_eq!(plano("*hola*\n_mundo_", &nadie), "hola mundo");
        assert_eq!(plano("sin marcas", &nadie), "sin marcas");
    }

    /// Entradas raras: ni pánicos ni texto perdido.
    #[test]
    fn nunca_falla_con_texto_raro() {
        let piezas = ["*", "_", "~", "`", "```", "@", "+", "> ", "- ", "1. ", "\n", " ", "ñ", "👨‍👩‍👧", "https://", "a.com", ")", "(", "57300", "\u{200f}", "é*"];
        let mut s = 12345u64;
        for _ in 0..20_000 {
            let mut t = String::new();
            for _ in 0..(s % 9 + 1) {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                t.push_str(piezas[(s >> 33) as usize % piezas.len()]);
            }
            let r: String = analizar(&t, &nadie).into_iter().map(|x| x.texto).collect();
            let letras = |x: &str| x.chars().filter(|c| c.is_alphanumeric()).count();
            assert_eq!(letras(&r), letras(&t), "{t:?} → {r:?}");
        }
    }
}
