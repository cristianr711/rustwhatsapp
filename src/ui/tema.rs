//! Temas y personalización de la interfaz.
//!
//! Todos los colores de la app salen de aquí: `super::FONDO()`, `super::VERDE()`… leen la
//! paleta del tema activo (guardada en un `thread_local`, la interfaz es de un solo hilo).
//! El tema se guarda en `~/.local/share/whatsapp-rust-nativo/tema.json`.
//!
//! API para la pantalla de Ajustes → Personalización:
//! - `actual()` → copia del tema activo; `aplicar(t)` lo activa (y redibuja) y `guardar()` lo escribe.
//! - `PRESETS` → temas predefinidos (nombre, constructor).
//! - `Tema::con_acento(color)` recalcula los colores derivados del acento (chips, burbuja propia…).

use std::cell::RefCell;
use std::path::PathBuf;

use egui::Color32;
use serde::{Deserialize, Serialize};

/// Color serializable (RGBA).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Rgba(r, g, b, 255)
    }
    pub fn color(self) -> Color32 {
        Color32::from_rgba_premultiplied(self.0, self.1, self.2, self.3)
    }
    pub fn desde(c: Color32) -> Self {
        let [r, g, b, a] = c.to_array();
        Rgba(r, g, b, a)
    }
}

/// Fondo del área de conversación.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FondoChat {
    /// Color del tema con los garabatos de WhatsApp.
    Garabatos,
    /// Color sólido sin dibujos.
    Solido(Rgba),
    /// Degradado vertical (arriba, abajo).
    Degradado(Rgba, Rgba),
    /// Imagen propia (ruta en disco), oscurecida con `oscurecer` (0-255).
    Imagen { ruta: PathBuf, oscurecer: u8 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tema {
    pub nombre: String,
    /// Tema claro (cambia los visuales de egui y el texto de los campos).
    pub claro: bool,
    pub fondo: Rgba,
    pub fondo_riel: Rgba,
    pub riel_sel: Rgba,
    pub campo: Rgba,
    pub hover: Rgba,
    pub burbuja_mia: Rgba,
    pub burbuja_otro: Rgba,
    pub cita_fondo: Rgba,
    pub cita_fondo_mia: Rgba,
    /// Color de acento: botones, badges, interruptores, enlaces.
    pub acento: Rgba,
    /// Texto sobre los botones de acento (negro en verde, blanco en morado…).
    pub texto_sobre_acento: Rgba,
    pub chip_sel: Rgba,
    pub chip_sel_texto: Rgba,
    pub texto: Rgba,
    pub gris: Rgba,
    pub gris_icono: Rgba,
    pub divisor: Rgba,
    pub azul_visto: Rgba,
    pub hora_burbuja: Rgba,
    pub avatar_fondo: Rgba,
    pub rojo: Rgba,
    /// Trazos de los garabatos del fondo del chat.
    pub garabatos: Rgba,
    pub fondo_chat: FondoChat,
    /// Escala de la letra (1.0 = normal).
    pub escala_letra: f32,
    /// Radio de las esquinas de las burbujas (8 = como WhatsApp).
    pub radio_burbuja: f32,
    /// Filas de la lista de chats más bajitas.
    pub compacto: bool,
    /// Tamaño de los emojis sueltos (mensajes de solo emojis), en puntos.
    pub emoji_grande: f32,
    /// Animaciones (desplazamientos suaves, transiciones).
    pub animaciones: bool,
    /// Ancho de la lista de chats en píxeles.
    pub ancho_lista: f32,
    /// Modo ambiente (como YouTube): con una imagen de fondo, menús y paneles toman sus colores.
    pub modo_ambiente: bool,
    /// Pack de emojis (`fuentes::PACKS`): "sistema", "twemoji", "openmoji"…
    pub pack_emojis: String,
}

impl Default for Tema {
    fn default() -> Self {
        Tema::whatsapp_oscuro()
    }
}

impl Tema {
    /// El de WhatsApp Web oscuro 2025 (medido de capturas).
    pub fn whatsapp_oscuro() -> Self {
        Tema {
            nombre: "WhatsApp oscuro".into(),
            claro: false,
            fondo: Rgba::rgb(0x16, 0x17, 0x17),
            fondo_riel: Rgba::rgb(0x1d, 0x1f, 0x1f),
            riel_sel: Rgba::rgb(0x34, 0x36, 0x36),
            campo: Rgba::rgb(0x2e, 0x2f, 0x2f),
            hover: Rgba::rgb(0x24, 0x26, 0x26),
            burbuja_mia: Rgba::rgb(0x14, 0x4d, 0x37),
            burbuja_otro: Rgba::rgb(0x24, 0x26, 0x26),
            cita_fondo: Rgba::rgb(0x1d, 0x1e, 0x1e),
            cita_fondo_mia: Rgba::rgb(0x0f, 0x3d, 0x2c),
            acento: Rgba::rgb(0x00, 0xd3, 0x65),
            texto_sobre_acento: Rgba::rgb(0, 0, 0),
            chip_sel: Rgba::rgb(0x06, 0x39, 0x2a),
            chip_sel_texto: Rgba::rgb(0xd1, 0xff, 0xd3),
            texto: Rgba::rgb(0xfa, 0xfa, 0xfa),
            gris: Rgba::rgb(0xa5, 0xa5, 0xa5),
            gris_icono: Rgba::rgb(0xa7, 0xa8, 0xa8),
            divisor: Rgba::rgb(0x26, 0x28, 0x28),
            azul_visto: Rgba::rgb(0x53, 0xbd, 0xeb),
            hora_burbuja: Rgba(0xa0, 0xa8, 0xa8, 0xd0),
            avatar_fondo: Rgba::rgb(0x3b, 0x3d, 0x3d),
            rojo: Rgba::rgb(0xf1, 0x5c, 0x6d),
            garabatos: Rgba(9, 9, 9, 9),
            fondo_chat: FondoChat::Garabatos,
            escala_letra: 1.0,
            radio_burbuja: 8.0,
            compacto: false,
            emoji_grande: 40.0,
            animaciones: true,
            ancho_lista: 0.0,
            modo_ambiente: true,
            pack_emojis: "sistema".into(),
        }
    }

    /// WhatsApp claro.
    pub fn whatsapp_claro() -> Self {
        Tema {
            nombre: "WhatsApp claro".into(),
            claro: true,
            fondo: Rgba::rgb(0xff, 0xff, 0xff),
            fondo_riel: Rgba::rgb(0xf7, 0xf5, 0xf3),
            riel_sel: Rgba::rgb(0xe3, 0xe1, 0xde),
            campo: Rgba::rgb(0xf0, 0xf2, 0xf5),
            hover: Rgba::rgb(0xf5, 0xf6, 0xf6),
            burbuja_mia: Rgba::rgb(0xd9, 0xfd, 0xd3),
            burbuja_otro: Rgba::rgb(0xff, 0xff, 0xff),
            cita_fondo: Rgba::rgb(0xf5, 0xf6, 0xf6),
            cita_fondo_mia: Rgba::rgb(0xd1, 0xf4, 0xcc),
            acento: Rgba::rgb(0x1d, 0xaa, 0x61),
            texto_sobre_acento: Rgba::rgb(0xff, 0xff, 0xff),
            chip_sel: Rgba::rgb(0xd9, 0xfd, 0xd3),
            chip_sel_texto: Rgba::rgb(0x15, 0x60, 0x3e),
            texto: Rgba::rgb(0x11, 0x1b, 0x21),
            gris: Rgba::rgb(0x66, 0x78, 0x81),
            gris_icono: Rgba::rgb(0x54, 0x65, 0x6f),
            divisor: Rgba::rgb(0xe9, 0xed, 0xef),
            azul_visto: Rgba::rgb(0x53, 0xbd, 0xeb),
            hora_burbuja: Rgba(0x66, 0x78, 0x81, 0xff),
            avatar_fondo: Rgba::rgb(0xdf, 0xe5, 0xe7),
            rojo: Rgba::rgb(0xea, 0x00, 0x38),
            garabatos: Rgba(18, 18, 18, 18),
            fondo_chat: FondoChat::Solido(Rgba::rgb(0xef, 0xea, 0xe2)),
            ..Tema::whatsapp_oscuro()
        }
    }

    /// Negro puro (pantallas AMOLED).
    pub fn amoled() -> Self {
        Tema {
            nombre: "Negro AMOLED".into(),
            fondo: Rgba::rgb(0, 0, 0),
            fondo_riel: Rgba::rgb(0x0b, 0x0b, 0x0b),
            riel_sel: Rgba::rgb(0x26, 0x26, 0x26),
            campo: Rgba::rgb(0x1a, 0x1a, 0x1a),
            hover: Rgba::rgb(0x14, 0x14, 0x14),
            burbuja_otro: Rgba::rgb(0x17, 0x17, 0x17),
            cita_fondo: Rgba::rgb(0x0e, 0x0e, 0x0e),
            divisor: Rgba::rgb(0x1a, 0x1a, 0x1a),
            garabatos: Rgba(6, 6, 6, 6),
            ..Tema::whatsapp_oscuro()
        }
    }

    /// Tema oscuro con base azulada y otro acento.
    fn oscuro_tintado(nombre: &str, base: (u8, u8, u8), acento: Rgba) -> Self {
        let (r, g, b) = base;
        let tono = |d: i16| Rgba::rgb((r as i16 + d).clamp(0, 255) as u8, (g as i16 + d).clamp(0, 255) as u8, (b as i16 + d).clamp(0, 255) as u8);
        Tema {
            nombre: nombre.into(),
            fondo: tono(0),
            fondo_riel: tono(7),
            riel_sel: tono(30),
            campo: tono(24),
            hover: tono(14),
            burbuja_otro: tono(14),
            cita_fondo: tono(6),
            divisor: tono(16),
            avatar_fondo: tono(38),
            ..Tema::whatsapp_oscuro()
        }
        .con_acento(acento)
    }

    pub fn azul_noche() -> Self {
        Tema::oscuro_tintado("Azul noche", (0x0f, 0x17, 0x22), Rgba::rgb(0x3d, 0x9b, 0xff))
    }
    pub fn morado() -> Self {
        Tema::oscuro_tintado("Morado", (0x18, 0x12, 0x22), Rgba::rgb(0xa8, 0x6b, 0xff))
    }
    pub fn rosa() -> Self {
        Tema::oscuro_tintado("Rosa", (0x1f, 0x13, 0x19), Rgba::rgb(0xff, 0x5c, 0xa8))
    }
    pub fn bosque() -> Self {
        Tema::oscuro_tintado("Bosque", (0x10, 0x1a, 0x14), Rgba::rgb(0x6c, 0xd4, 0x6b))
    }
    pub fn cafe() -> Self {
        Tema::oscuro_tintado("Café", (0x1c, 0x16, 0x12), Rgba::rgb(0xe0, 0x9a, 0x4f))
    }
    pub fn atardecer() -> Self {
        Tema::oscuro_tintado("Atardecer", (0x1e, 0x13, 0x10), Rgba::rgb(0xff, 0x7a, 0x45))
    }

    /// Cambia el acento y recalcula sus derivados (chips, burbuja propia, citas…).
    pub fn con_acento(mut self, acento: Rgba) -> Self {
        let a = acento;
        let mezcla = |base: Rgba, k: f32| {
            Rgba::rgb(
                (base.0 as f32 * (1.0 - k) + a.0 as f32 * k) as u8,
                (base.1 as f32 * (1.0 - k) + a.1 as f32 * k) as u8,
                (base.2 as f32 * (1.0 - k) + a.2 as f32 * k) as u8,
            )
        };
        self.acento = a;
        let luminancia = 0.299 * a.0 as f32 + 0.587 * a.1 as f32 + 0.114 * a.2 as f32;
        self.texto_sobre_acento = if luminancia > 150.0 { Rgba::rgb(0, 0, 0) } else { Rgba::rgb(0xff, 0xff, 0xff) };
        if self.claro {
            self.burbuja_mia = mezcla(Rgba::rgb(0xff, 0xff, 0xff), 0.22);
            self.cita_fondo_mia = mezcla(Rgba::rgb(0xff, 0xff, 0xff), 0.32);
            self.chip_sel = mezcla(Rgba::rgb(0xff, 0xff, 0xff), 0.2);
            self.chip_sel_texto = mezcla(Rgba::rgb(0, 0, 0), 0.6);
        } else {
            self.burbuja_mia = mezcla(self.fondo, 0.30);
            self.cita_fondo_mia = mezcla(self.fondo, 0.20);
            self.chip_sel = mezcla(self.fondo, 0.22);
            self.chip_sel_texto = mezcla(Rgba::rgb(0xff, 0xff, 0xff), 0.25);
        }
        self
    }
}

impl Tema {
    /// Versión "ambiente" del tema: la base de la interfaz se tiñe con el color medio de la
    /// imagen de fondo y el acento toma su color más vivo (como el modo ambiente de YouTube).
    pub fn con_ambiente(&self, medio: Rgba, vivo: Rgba) -> Tema {
        let mezcla = |a: Rgba, b: Rgba, k: f32| {
            Rgba::rgb(
                (a.0 as f32 * (1.0 - k) + b.0 as f32 * k) as u8,
                (a.1 as f32 * (1.0 - k) + b.1 as f32 * k) as u8,
                (a.2 as f32 * (1.0 - k) + b.2 as f32 * k) as u8,
            )
        };
        let mut t = self.clone();
        // Base oscura (o clara) con un toque del color de la imagen.
        let base = if t.claro { mezcla(Rgba::rgb(0xff, 0xff, 0xff), medio, 0.10) } else { mezcla(Rgba::rgb(0x0c, 0x0c, 0x0c), medio, 0.17) };
        let claro = t.claro;
        let tono = |d: i16| {
            let d = if claro { -d } else { d };
            Rgba::rgb((base.0 as i16 + d).clamp(0, 255) as u8, (base.1 as i16 + d).clamp(0, 255) as u8, (base.2 as i16 + d).clamp(0, 255) as u8)
        };
        t.fondo = tono(0);
        t.fondo_riel = tono(7);
        t.riel_sel = tono(30);
        t.campo = tono(22);
        t.hover = tono(13);
        t.burbuja_otro = tono(16);
        t.cita_fondo = tono(6);
        t.divisor = tono(16);
        t.avatar_fondo = tono(38);
        // Imagen casi sin color (blanco y negro): se conserva el acento del tema.
        let (mx, mn) = (vivo.0.max(vivo.1).max(vivo.2) as f32, vivo.0.min(vivo.1).min(vivo.2) as f32);
        if mx < 1.0 || (mx - mn) / mx < 0.18 {
            let acento = t.acento;
            return t.con_acento(acento);
        }
        t.con_acento(acento_legible(vivo, claro))
    }
}

/// Ajusta un color para que sirva de acento (ni muy oscuro ni muy apagado).
fn acento_legible(c: Rgba, claro: bool) -> Rgba {
    let (r, g, b) = (c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let mut h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    if h < 0.0 {
        h += 360.0;
    }
    let s = if max == 0.0 { 0.0 } else { d / max };
    // Saturación mínima para que se note; brillo según el tema.
    let s = s.max(0.45).min(0.9);
    let v = if claro { 0.62 } else { 0.85 };
    let cc = v * s;
    let x = cc * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - cc;
    let (r1, g1, b1) = match (h / 60.0) as u32 {
        0 => (cc, x, 0.0),
        1 => (x, cc, 0.0),
        2 => (0.0, cc, x),
        3 => (0.0, x, cc),
        4 => (x, 0.0, cc),
        _ => (cc, 0.0, x),
    };
    Rgba::rgb(((r1 + m) * 255.0) as u8, ((g1 + m) * 255.0) as u8, ((b1 + m) * 255.0) as u8)
}

/// Color medio y color más vivo de una imagen (reducida a 48×48). Se cachea por ruta.
fn colores_imagen(ruta: &std::path::Path) -> Option<(Rgba, Rgba)> {
    thread_local! {
        static CACHE: RefCell<std::collections::HashMap<PathBuf, Option<(Rgba, Rgba)>>> = RefCell::new(Default::default());
    }
    if let Some(c) = CACHE.with(|c| c.borrow().get(ruta).cloned()) {
        return c;
    }
    let calc = (|| {
        let img = image::open(ruta).ok()?.thumbnail(48, 48).to_rgb8();
        let (mut sr, mut sg, mut sb, mut n) = (0u64, 0u64, 0u64, 0u64);
        let mut mejor = (0.0f32, Rgba::rgb(0, 0xd3, 0x65));
        for p in img.pixels() {
            let [r, g, b] = p.0;
            sr += r as u64;
            sg += g as u64;
            sb += b as u64;
            n += 1;
            let max = r.max(g).max(b) as f32;
            let min = r.min(g).min(b) as f32;
            // Puntaje "vivo": saturación × brillo, evitando casi negros y casi blancos.
            let puntaje = if max < 40.0 || min > 230.0 { 0.0 } else { (max - min) / max.max(1.0) * (max / 255.0) };
            if puntaje > mejor.0 {
                mejor = (puntaje, Rgba::rgb(r, g, b));
            }
        }
        if n == 0 {
            return None;
        }
        Some((Rgba::rgb((sr / n) as u8, (sg / n) as u8, (sb / n) as u8), mejor.1))
    })();
    CACHE.with(|c| c.borrow_mut().insert(ruta.to_path_buf(), calc));
    calc
}

/// Lo que se pinta: el tema del usuario, teñido por la imagen si el modo ambiente está activo.
fn efectivo(t: &Tema) -> Tema {
    if let (true, FondoChat::Imagen { ruta, .. }) = (t.modo_ambiente, &t.fondo_chat) {
        // Fondo animado: los colores salen de una miniatura de su primer cuadro.
        let fuente = if super::fondo_video::es_video(ruta) { super::fondo_video::miniatura(ruta) } else { Some(ruta.clone()) };
        if let Some((medio, vivo)) = fuente.as_deref().and_then(colores_imagen) {
            return t.con_ambiente(medio, vivo);
        }
    }
    t.clone()
}

/// Temas predefinidos para la pantalla de personalización.
pub const PRESETS: &[(&str, fn() -> Tema)] = &[
    ("WhatsApp oscuro", Tema::whatsapp_oscuro),
    ("WhatsApp claro", Tema::whatsapp_claro),
    ("Negro AMOLED", Tema::amoled),
    ("Azul noche", Tema::azul_noche),
    ("Morado", Tema::morado),
    ("Rosa", Tema::rosa),
    ("Bosque", Tema::bosque),
    ("Café", Tema::cafe),
    ("Atardecer", Tema::atardecer),
];

/// Colores de acento sugeridos.
pub const ACENTOS: &[Rgba] = &[
    Rgba::rgb(0x00, 0xd3, 0x65),
    Rgba::rgb(0x3d, 0x9b, 0xff),
    Rgba::rgb(0xa8, 0x6b, 0xff),
    Rgba::rgb(0xff, 0x5c, 0xa8),
    Rgba::rgb(0xff, 0x7a, 0x45),
    Rgba::rgb(0xff, 0xc1, 0x07),
    Rgba::rgb(0x00, 0xbc, 0xd4),
    Rgba::rgb(0xf1, 0x5c, 0x6d),
    Rgba::rgb(0x6c, 0xd4, 0x6b),
    Rgba::rgb(0xe0, 0xe0, 0xe0),
];

thread_local! {
    /// El tema tal como lo configuró el usuario (lo que se edita y se guarda).
    static ACTUAL: RefCell<Tema> = RefCell::new(cargar());
    /// El tema que se pinta (con el modo ambiente aplicado).
    static EFECTIVO: RefCell<Tema> = RefCell::new(ACTUAL.with(|a| efectivo(&a.borrow())));
    static VERSION: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

/// Cambia cada vez que se aplica un tema (la App re-aplica los visuales de egui).
pub fn version() -> u64 {
    VERSION.with(|v| v.get())
}

fn ruta() -> PathBuf {
    crate::estado::dir_base().join("tema.json")
}

fn cargar() -> Tema {
    std::fs::read(ruta()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Copia del tema activo.
pub fn actual() -> Tema {
    ACTUAL.with(|t| t.borrow().clone())
}

/// Copia del tema que se pinta (con el modo ambiente aplicado), para vistas previas.
pub fn pintado() -> Tema {
    EFECTIVO.with(|t| t.borrow().clone())
}

/// Lee un campo del tema que se pinta (con modo ambiente) sin clonarlo entero.
pub fn con<R>(f: impl FnOnce(&Tema) -> R) -> R {
    EFECTIVO.with(|t| f(&t.borrow()))
}

/// Activa un tema (se ve en el siguiente cuadro). Llama a `guardar()` para que persista.
pub fn aplicar(t: Tema) {
    let e = efectivo(&t);
    ACTUAL.with(|a| *a.borrow_mut() = t);
    EFECTIVO.with(|a| *a.borrow_mut() = e);
    VERSION.with(|v| v.set(v.get() + 1));
    crate::estado::redibujar();
}

/// Guarda el tema activo en disco.
pub fn guardar() {
    let t = actual();
    if let Ok(json) = serde_json::to_vec_pretty(&t) {
        let _ = std::fs::create_dir_all(ruta().parent().unwrap_or(std::path::Path::new(".")));
        let _ = std::fs::write(ruta(), json);
    }
}
