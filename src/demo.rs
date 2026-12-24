//! Modo demo (`WHATSAPP_DEMO=1`): chats inventados, sin red y sin tocar la sesión real.
//!
//! Sirve para probar la interfaz, medir el rendimiento y hacer capturas para la documentación sin
//! mostrar conversaciones de nadie. Los datos viven en una carpeta temporal propia; la "red" es un
//! hilo que responde a los comandos como lo haría el servidor (enviado → entregado → leído).

use std::path::PathBuf;
use std::time::Duration;

use tokio::sync::mpsc;

use crate::conexion::Comando;
use crate::envios::Contenido;
use crate::estado::{self, Chat, Cita, Compartido, Datos, Enlace, Fase, InfoGrupo, Llamada, Media, Mensaje, TipoMedia};

/// ¿Está activo el modo demo?
pub fn activo() -> bool {
    static ACTIVO: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ACTIVO.get_or_init(|| std::env::var_os("WHATSAPP_DEMO").is_some())
}

/// `WHATSAPP_DEMO=carpeta`: en vez de los chats inventados, usa los que haya en `WHATSAPP_DEMO_DIR`
/// (para probar que todo se guarda y se vuelve a leer).
pub fn con_carpeta() -> bool {
    std::env::var("WHATSAPP_DEMO").is_ok_and(|v| v == "carpeta")
}

/// Carpeta de datos del modo demo (nunca la real).
pub fn dir() -> PathBuf {
    std::env::var_os("WHATSAPP_DEMO_DIR").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("whatsapp-rust-demo"))
}

pub const YO: &str = "573000000000@s.whatsapp.net";
const ANA: &str = "573001112233@s.whatsapp.net";
const LUIS: &str = "573004445566@s.whatsapp.net";
const MARTA: &str = "573007778899@s.whatsapp.net";
const GRUPO: &str = "120363000000000001@g.us";
const FAMILIA: &str = "120363000000000002@g.us";
const CANAL: &str = "120363000000000003@newsletter";

struct Fabrica {
    ts: i64,
    n: u32,
}

impl Fabrica {
    fn id(&mut self) -> String {
        self.n += 1;
        format!("DEMO{:08}", self.n)
    }
    fn msj(&mut self, de: &str, texto: &str, paso: i64) -> Mensaje {
        self.ts += paso;
        let de_mi = de == YO;
        Mensaje {
            id: self.id(),
            de_mi,
            autor: if de_mi { String::new() } else { nombre(de).to_string() },
            autor_jid: de.to_string(),
            texto: texto.to_string(),
            ts: self.ts,
            envio: if de_mi { 3 } else { 0 },
            ..Default::default()
        }
    }
}

fn nombre(jid: &str) -> &'static str {
    match jid {
        ANA => "Ana Restrepo",
        LUIS => "Luis Cárdenas",
        MARTA => "Marta Gómez",
        GRUPO => "Paseo a Guatapé 🏞️",
        FAMILIA => "Familia ❤️",
        CANAL => "Ciencia al día",
        _ => "Alguien",
    }
}

fn foto(ancho: u32, alto: u32) -> Media {
    Media { file_length: 184_000, mimetype: "image/jpeg".into(), ancho, alto, ..Media::vacia(TipoMedia::Imagen) }
}

/// Foto inventada (un paisaje con degradado) guardada en la caché como si se hubiera descargado.
fn pintar_foto(id: &str, m: &Media, tono: (u8, u8, u8)) {
    let (w, h) = (m.ancho.max(1), m.alto.max(1));
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let t = y as f32 / h as f32;
        let loma = (0.62 + 0.08 * ((x as f32 / w as f32) * 9.0).sin() + 0.04 * ((x as f32 / w as f32) * 23.0).cos()) as f32;
        let sol = (((x as f32 / w as f32 - 0.72) * w as f32 / h as f32).powi(2) + (t - 0.28).powi(2)).sqrt();
        if t > loma {
            image::Rgb([(tono.0 as f32 * 0.35) as u8, (tono.1 as f32 * 0.55) as u8, (tono.2 as f32 * 0.4) as u8])
        } else if sol < 0.09 {
            image::Rgb([255, 236, 180])
        } else {
            let k = 1.0 - t * 0.6;
            image::Rgb([(tono.0 as f32 * k + 60.0 * t) as u8, (tono.1 as f32 * k + 50.0 * t) as u8, (tono.2 as f32 * k + 40.0 * t) as u8])
        }
    });
    let mut jpg = std::io::Cursor::new(Vec::new());
    if image::DynamicImage::ImageRgb8(img).write_to(&mut jpg, image::ImageFormat::Jpeg).is_ok() {
        let _ = std::fs::write(crate::media::ruta_cache(id, m), jpg.into_inner());
    }
}

fn chat(id: &str, mensajes: Vec<Mensaje>) -> Chat {
    let ultimo_ts = mensajes.last().map(|m| m.ts).unwrap_or(0);
    Chat { id: id.into(), nombre: Some(nombre(id).to_string()), mensajes: mensajes.into(), ultimo_ts, ..Default::default() }
}

/// Los chats inventados. `WHATSAPP_DEMO=<n>` con n > 1 añade un chat de carga con n mensajes y 1200 chats.
pub fn datos() -> Datos {
    let ahora = chrono::Utc::now().timestamp();
    let mut d = Datos { yo: YO.into(), mi_nombre: "Cris".into(), ..Default::default() };
    for j in [ANA, LUIS, MARTA] {
        d.nombres.insert(j.into(), nombre(j).into());
        d.contactos.insert(j.into());
    }

    // Chat 1: formato, enlaces, citas, emojis, foto y varias líneas.
    let mut f = Fabrica { ts: ahora - 26 * 3600, n: 0 };
    let mut v = vec![
        f.msj(ANA, "¡Hola! ¿Cómo vas con el proyecto?", 0),
        f.msj(YO, "Muy bien 😄 ya casi termino la parte de *la interfaz*", 40),
        f.msj(ANA, "Qué bueno. Te paso la documentación: https://docs.rs/egui/latest/egui/ y el repo www.github.com/emilk/egui", 70),
        f.msj(ANA, "Formato de prueba:\n*negrita*, _cursiva_, ~tachado~ y `código`\n```let x = 42;```\n> Esto es una cita\n- primer punto\n- segundo punto", 30),
        f.msj(YO, "👨‍👩‍👧‍👦", 60),
        f.msj(ANA, "🇨🇴", 20),
        f.msj(YO, "👍🏽", 20),
    ];
    let m0 = v[2].clone();
    let mut r = f.msj(YO, "Gracias, lo reviso esta noche y te cuento", 86_000);
    r.cita = Some(Cita { id: m0.id.clone(), autor_jid: ANA.into(), de_mi: false, texto: m0.texto.clone(), media: None });
    v.push(r);
    let mut fo = f.msj(ANA, "Mira el atardecer de ayer 🌅", 300);
    let md = foto(1200, 800);
    pintar_foto(&fo.id, &md, (235, 140, 90));
    fo.media = Some(md);
    fo.reacciones = vec![("❤️".into(), String::new()), ("😮".into(), ANA.into())];
    v.push(fo);
    let mut en = f.msj(ANA, "https://www.rust-lang.org/es", 120);
    en.enlace = Some(Enlace {
        url: "https://www.rust-lang.org/es".into(),
        titulo: "Lenguaje de programación Rust".into(),
        descripcion: "Un lenguaje que permite a todos crear software confiable y eficiente.".into(),
        ..Default::default()
    });
    v.push(en);
    v.push(f.msj(YO, "Este es un mensaje bastante largo para comprobar que el texto salta de línea donde debe, que la hora queda abajo a la derecha y que nada se sale de la burbuja aunque la ventana sea angosta. ¿Se ve bien? Yo creo que sí.", 90));
    v.push(f.msj(ANA, "Se ve perfecto 🙌", 45));
    d.chats.insert(ANA.into(), chat(ANA, v));

    // Chat 2: grupo con encuesta, evento y menciones.
    let mut f = Fabrica { ts: ahora - 5 * 3600, n: 1000 };
    let mut v = vec![f.msj(LUIS, "¿Quién se apunta para el sábado?", 0), f.msj(MARTA, "¡Yo! @573000000000 ¿tú vienes?", 60), f.msj(YO, "De una 🚣", 30)];
    let mut enc = f.msj(LUIS, "📊 ¿A qué hora salimos?", 200);
    enc.encuesta = Some(crate::encuestas::Encuesta {
        pregunta: "¿A qué hora salimos?".into(),
        opciones: vec!["6:00 a. m.".into(), "7:30 a. m.".into(), "9:00 a. m.".into()],
        secreto: "00".repeat(32),
        creador_jid: LUIS.into(),
        resultados: vec![("6:00 a. m.".into(), vec![MARTA.into()]), ("7:30 a. m.".into(), vec![String::new(), LUIS.into()]), ("9:00 a. m.".into(), vec![])],
        mi_seleccion: vec!["7:30 a. m.".into()],
        ..Default::default()
    });
    v.push(enc);
    let mut ev = f.msj(LUIS, "", 100);
    let evento = crate::eventos::Evento {
        nombre: "Paseo a Guatapé".into(),
        descripcion: "Llevar bloqueador y ropa cómoda.".into(),
        inicio: ahora + 40 * 3600,
        ubicacion: Some("El Peñol, Antioquia".into()),
        secreto: "00".repeat(32),
        creador_jid: LUIS.into(),
        creador: LUIS.into(),
        resultados: vec![crate::eventos::Respondio { quien: String::new(), tipo: crate::eventos::ASISTIRE.into(), ts: ahora * 1000 }],
        mi_respuesta: Some(crate::eventos::ASISTIRE.into()),
        ..Default::default()
    };
    ev.texto = crate::eventos::texto(&evento);
    ev.evento = Some(evento);
    v.push(ev);
    v.push(f.msj(MARTA, "Yo llevo las empanadas 🥟", 60));
    v.push(f.msj(LUIS, "Y yo el café ☕", 20));
    let mut c = chat(GRUPO, v);
    c.no_leidos = 2;
    c.fijado = true;
    c.mensajes_fijados = vec![crate::estado::Fijado { id: c.mensajes[0].id.clone(), hasta: ahora + 86_400 }];
    d.chats.insert(GRUPO.into(), c);

    // Más chats: documento, nota de voz, llamadas, fallido, archivado y canal.
    let mut f = Fabrica { ts: ahora - 3 * 86_400, n: 2000 };
    let mut doc = f.msj(LUIS, "", 0);
    doc.media = Some(Media { tipo: TipoMedia::Documento, nombre: "Informe final año 2026.pdf".into(), mimetype: "application/pdf".into(), ..foto(0, 0) });
    let mut voz = f.msj(LUIS, "", 500);
    voz.media = Some(Media { tipo: TipoMedia::NotaVoz, segundos: 14, mimetype: "audio/ogg; codecs=opus".into(), ..foto(0, 0) });
    let mut mal = f.msj(YO, "Este mensaje no se pudo enviar", 900);
    mal.envio = 0;
    mal.fallido = true;
    d.chats.insert(LUIS.into(), chat(LUIS, vec![doc, voz, mal]));

    let mut f = Fabrica { ts: ahora - 8 * 86_400, n: 3000 };
    let mut c = chat(FAMILIA, vec![f.msj(MARTA, "Feliz cumpleaños 🎂🎉", 0)]);
    c.silenciado = true;
    d.chats.insert(FAMILIA.into(), c);
    let mut f = Fabrica { ts: ahora - 20 * 86_400, n: 4000 };
    let mut c = chat(MARTA, vec![f.msj(MARTA, "Nos vemos el lunes", 0)]);
    c.archivado = true;
    d.chats.insert(MARTA.into(), c);
    let mut f = Fabrica { ts: ahora - 7200, n: 5000 };
    let mut c = chat(CANAL, vec![f.msj(CANAL, "🔭 Nueva imagen del telescopio: una galaxia a 40 millones de años luz.", 0)]);
    c.verificado = true;
    c.seguidores = 1_240_000;
    c.descripcion = "Noticias de ciencia explicadas fácil.".into();
    d.chats.insert(CANAL.into(), c);

    d.comunidades = vec![crate::estado::Comunidad {
        jid: "120363000000000009@g.us".into(),
        nombre: "Vecinos del barrio".into(),
        grupos: vec![
            crate::estado::GrupoComunidad { jid: "120363000000000010@g.us".into(), nombre: "Avisos".into(), miembros: 84, avisos: true },
            crate::estado::GrupoComunidad { jid: GRUPO.into(), nombre: nombre(GRUPO).into(), miembros: 3, avisos: false },
        ],
    }];
    d.llamadas = vec![
        Llamada { jid: ANA.into(), ts: ahora - 9000, entrante: true, video: false, perdida: true, duracion: 0 },
        Llamada { jid: LUIS.into(), ts: ahora - 90_000, entrante: false, video: true, perdida: false, duracion: 754 },
    ];

    let lista = |id: &str, nombre: &str, orden, chats: &[&str]| crate::listas::Lista {
        id: id.into(),
        nombre: nombre.into(),
        orden,
        chats: chats.iter().map(|c| c.to_string()).collect(),
        ..Default::default()
    };
    d.listas = vec![lista("11", "Amigos", 1, &[ANA, GRUPO]), lista("12", "Trabajo", 2, &[LUIS])];

    // Carga: muchos chats y uno con miles de mensajes (para medir el rendimiento).
    let carga: usize = std::env::var("WHATSAPP_DEMO").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    if carga > 1 {
        let mut f = Fabrica { ts: ahora - carga as i64 * 95, n: 100_000 };
        let frases = [
            "Dale, nos hablamos más tarde",
            "¿Viste el partido de anoche? Estuvo *increíble*, no me lo esperaba para nada 😱",
            "Te mando el enlace https://ejemplo.com/articulo/12345?ref=chat cuando llegue a la casa",
            "jajaja",
            "Mañana tengo reunión a las 8 así que mejor nos vemos después del almuerzo, por ahí a las 2 y media en el mismo sitio de siempre. Me confirmas si puedes.",
            "ok",
            "🔥🔥",
            "Listo, ya quedó pago. Guarda el comprobante por si acaso",
        ];
        let v: Vec<Mensaje> = (0..carga).map(|i| f.msj(if i % 3 == 0 { YO } else { LUIS }, frases[(i * 7) % frases.len()], 90)).collect();
        let id = "573009990000@s.whatsapp.net";
        d.nombres.insert(id.into(), "Chat de carga".into());
        d.chats.insert(id.into(), Chat { id: id.into(), ultimo_ts: v.last().map(|m| m.ts).unwrap_or(0), mensajes: v.into(), ..Default::default() });
        for i in 0..1200 {
            let id = format!("57310{i:07}@s.whatsapp.net");
            let mut f = Fabrica { ts: ahora - 40 * 86_400 - i as i64 * 600, n: 200_000 + i as u32 * 10 };
            d.nombres.insert(id.clone(), format!("Contacto {i}"));
            let v: Vec<Mensaje> = (0..5).map(|k| f.msj(LUIS, frases[(i + k) % frases.len()], 60)).collect();
            d.chats.insert(id.clone(), Chat { id, ultimo_ts: f.ts, mensajes: v.into(), ..Default::default() });
        }
    }
    d
}

/// La "red" del modo demo: contesta a los comandos sin conectarse a nada.
pub fn iniciar(estado: Compartido) -> mpsc::UnboundedSender<Comando> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    {
        let mut e = estado.lock().unwrap();
        e.fase = Fase::Conectado;
        e.presencias.insert(ANA.into(), "en línea".into());
        e.info_grupos.insert(
            GRUPO.into(),
            InfoGrupo {
                asunto: nombre(GRUPO).into(),
                descripcion: "Plan del sábado: carretera, lancha y la piedra del Peñol.".into(),
                participantes: vec![(YO.into(), true), (LUIS.into(), true), (MARTA.into(), false)],
                creado: chrono::Utc::now().timestamp() - 30 * 86_400,
                creador: LUIS.into(),
                ..Default::default()
            },
        );
    }
    // WHATSAPP_DEMO_MENSAJE=<s>: a los <s> segundos llega un mensaje (para probar notificaciones).
    if let Some(s) = std::env::var("WHATSAPP_DEMO_MENSAJE").ok().and_then(|v| v.parse::<f32>().ok()) {
        let e = estado.clone();
        std::thread::spawn(move || {
            for n in 1..=3 {
                std::thread::sleep(Duration::from_secs_f32(s));
                let m = Mensaje { id: format!("ENTRA{n}"), autor_jid: LUIS.into(), texto: format!("Mensaje *nuevo* {n} <de prueba>"), ts: chrono::Utc::now().timestamp(), ..Default::default() };
                let mut g = e.lock().unwrap();
                crate::notificaciones::mensaje_entrante(&g, LUIS, &m);
                g.agregar(LUIS, m, true);
                drop(g);
                estado::redibujar();
            }
        });
    }
    std::thread::spawn(move || {
        while let Some(c) = rx.blocking_recv() {
            atender(&estado, c);
            estado::redibujar();
        }
    });
    tx
}

fn nuevo_id() -> String {
    format!("DEMO-{}", chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0))
}

/// Pone un mensaje mío en el chat y simula las marcas: enviado, entregado y leído.
fn mandar(estado: &Compartido, chat: String, id: String, texto: String, media: Option<Media>, cita: Option<Cita>) {
    let m = Mensaje { id: id.clone(), de_mi: true, autor_jid: YO.into(), texto, ts: chrono::Utc::now().timestamp(), media, cita, ..Default::default() };
    estado.lock().unwrap().agregar(&chat, m, false);
    let e = estado.clone();
    std::thread::spawn(move || {
        for nivel in 1..=3 {
            std::thread::sleep(Duration::from_millis(500));
            e.lock().unwrap().subir_envio(&chat, std::slice::from_ref(&id), nivel);
            estado::redibujar();
        }
    });
}

/// Prepara un archivo igual que un envío de verdad (sin subirlo a ningún sitio).
fn archivo(estado: &Compartido, chat: String, c: Contenido) {
    let id = nuevo_id();
    match crate::envios::preparar(&id, c) {
        Ok((media, texto)) => mandar(estado, chat, id, texto, Some(media), None),
        Err(e) => estado.lock().unwrap().aviso = Some(e),
    }
}

fn atender(estado: &Compartido, c: Comando) {
    match c {
        Comando::Enviar { chat, texto, cita } => mandar(estado, chat, nuevo_id(), texto, None, cita),
        Comando::EnviarArchivo { chat, ruta, como_documento, texto } => archivo(estado, chat, Contenido::Archivo { ruta, como_documento, texto }),
        Comando::EnviarVideo { chat, ruta, texto } => archivo(estado, chat, Contenido::Video { ruta, texto }),
        Comando::EnviarAudio { chat, ruta } => archivo(estado, chat, Contenido::Audio { ruta }),
        Comando::EnviarNotaVoz { chat, ruta, segundos, ondas, .. } => archivo(estado, chat, Contenido::NotaVoz { ruta, segundos, ondas }),
        Comando::CrearSticker { chat, ruta } => archivo(estado, chat, Contenido::Sticker { ruta }),
        Comando::Reintentar { chat, id } => {
            if let Some(m) = estado.lock().unwrap().mensaje_mut(&chat, &id) {
                m.fallido = false;
                m.envio = 1;
            }
        }
        Comando::FijarMensaje { chat, id, segundos, .. } => crate::grupos::anotar_fijado(&mut estado.lock().unwrap(), &chat, &id, segundos),
        Comando::Grupo { jid, cambio } => {
            use crate::grupos::Cambio;
            let mut e = estado.lock().unwrap();
            match cambio {
                Cambio::Asunto(t) => e.chat_mut(&jid).nombre = Some(t),
                Cambio::Permiso(p, si) => {
                    if let Some(g) = e.info_grupos.get_mut(&jid) {
                        g.poner_permiso(p, si);
                    }
                }
                Cambio::Enlace(_) => {
                    e.enlaces_grupo.insert(jid, "https://chat.whatsapp.com/DemoEjemplo123".into());
                }
                Cambio::Descripcion(t) => {
                    if let Some(g) = e.info_grupos.get_mut(&jid) {
                        g.descripcion = t;
                    }
                }
                Cambio::Admin(v, si) => {
                    if let Some(g) = e.info_grupos.get_mut(&jid) {
                        g.participantes.iter_mut().filter(|p| v.contains(&p.0)).for_each(|p| p.1 = si);
                    }
                }
                _ => {}
            }
        }
        Comando::Reaccionar { chat, id, emoji, .. } => {
            estado.lock().unwrap().poner_reaccion(&chat, &id, &emoji, "");
        }
        Comando::EditarMensaje { chat, id, texto } => {
            estado.lock().unwrap().editar_texto(&chat, &id, &texto);
        }
        Comando::Destacar { chat, id, destacar, .. } => {
            estado.lock().unwrap().poner_destacado(&chat, &id, destacar);
        }
        Comando::EliminarMensaje { chat, id, para_todos, .. } => {
            let mut e = estado.lock().unwrap();
            if para_todos { e.marcar_eliminado(&chat, &id) } else { e.quitar_mensaje(&chat, &id) };
        }
        Comando::CargarImagen { id, media, clave, max } => {
            let img = std::fs::read(crate::media::ruta_cache(&id, &media)).ok().and_then(|b| crate::media::decodificar_imagen(&b, max));
            let mut e = estado.lock().unwrap();
            e.descargando.remove(&id);
            match img {
                Some(i) => e.imagenes_listas.push((clave, i)),
                None => {
                    e.imagenes_fallidas.insert(clave);
                }
            }
        }
        Comando::Avatar { jid } => {
            estado.lock().unwrap().avatares.insert(jid, crate::estado::Avatar::Ninguno);
        }
        Comando::CerrarSesion => {
            let mut e = estado.lock().unwrap();
            let archivos = e.olvidar_cuenta();
            e.fase = Fase::Qr("demo".into());
            drop(e);
            estado::borrar_restos_de_cuenta(archivos);
        }
        Comando::Lista(a) => {
            crate::listas::en_local(&mut estado.lock().unwrap(), &a);
        }
        Comando::Reproducir { id, media } => {
            // Solo suena si alguien puso el .ogg a mano en la caché de la demo.
            let audio = std::fs::read(crate::media::ruta_cache(&id, &media))
                .map_err(|_| "Modo demo: no hay archivos que descargar".to_string())
                .and_then(|b| crate::media::decodificar_opus(&b));
            let mut e = estado.lock().unwrap();
            e.descargando.remove(&id);
            match audio {
                Ok((muestras, canales)) => e.audio_listo = Some(crate::estado::AudioListo { id, muestras, canales, frecuencia: 48_000 }),
                Err(err) => e.aviso = Some(err),
            }
        }
        Comando::GuardarCopia { id, media, nombre } => {
            // En la demo, "Descargas" es una carpeta suya.
            let r = crate::descargas::guardar(&dir().join("Descargas"), &nombre, &crate::media::ruta_cache(&id, &media));
            let mut e = estado.lock().unwrap();
            e.descargando.remove(&id);
            e.aviso = Some(r.map(|r| format!("Guardado en {}", r.display())).unwrap_or_else(|_| "Modo demo: no hay archivos que descargar".into()));
        }
        Comando::Descargar { id, .. } | Comando::Abrir { id, .. } => {
            let mut e = estado.lock().unwrap();
            e.descargando.remove(&id);
            e.aviso = Some("Modo demo: no hay archivos que descargar".into());
        }
        _ => {}
    }
}
