//! Iconos vectoriales al estilo de WhatsApp Web (Material Symbols, trazo redondeado).
//!
//! Cada icono se dibuja con `egui::Painter` dentro de un cuadrado `tam`×`tam` centrado en `c`.
//! Internamente se usa la rejilla 24×24 de Material (coordenadas 0..24, centro en 12,12),
//! que se escala con `tam`. El grosor del trazo es `tam * 0.08` (mínimo 1.2 px).

use std::f32::consts::PI;

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};

// ---------------------------------------------------------------------------
// Helpers geométricos
// ---------------------------------------------------------------------------

/// Puntos de un arco de circunferencia (ángulos en radianes, eje Y hacia abajo:
/// 0 = derecha, PI/2 = abajo). Devuelve `n + 1` puntos de `desde` a `hasta`.
fn arco(c: Pos2, radio: f32, desde_rad: f32, hasta_rad: f32, n: usize) -> Vec<Pos2> {
    let n = n.max(1);
    (0..=n)
        .map(|i| {
            let a = desde_rad + (hasta_rad - desde_rad) * i as f32 / n as f32;
            pos2(c.x + radio * a.cos(), c.y + radio * a.sin())
        })
        .collect()
}

/// Curva de Bézier cuadrática muestreada en `n + 1` puntos.
fn bezier2(a: Pos2, b: Pos2, c: Pos2, n: usize) -> Vec<Pos2> {
    let n = n.max(1);
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let m = 1.0 - t;
            pos2(
                m * m * a.x + 2.0 * m * t * b.x + t * t * c.x,
                m * m * a.y + 2.0 * m * t * b.y + t * t * c.y,
            )
        })
        .collect()
}

fn mezclar(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Lienzo de un icono: traduce coordenadas de la rejilla 24×24 a píxeles.
struct L<'a> {
    p: &'a Painter,
    c: Pos2,
    u: f32,
    st: Stroke,
}

impl<'a> L<'a> {
    fn new(p: &'a Painter, c: Pos2, tam: f32, color: Color32) -> Self {
        Self { p, c, u: tam / 24.0, st: Stroke::new((tam * 0.08).max(1.2), color) }
    }

    /// Cambia el grosor del trazo (en píxeles).
    fn ancho(mut self, w: f32) -> Self {
        self.st.width = w.max(1.0);
        self
    }

    fn pt(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.c.x + (x - 12.0) * self.u, self.c.y + (y - 12.0) * self.u)
    }

    fn poli(&self, xy: &[(f32, f32)]) -> Vec<Pos2> {
        xy.iter().map(|&(x, y)| self.pt(x, y)).collect()
    }

    fn arc(&self, x: f32, y: f32, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
        let n = ((a1 - a0).abs() * r * self.u / 2.0).ceil().clamp(6.0, 96.0) as usize;
        arco(self.pt(x, y), r * self.u, a0, a1, n)
    }

    /// Remates redondos en los extremos de un trazo abierto.
    fn tapas(&self, a: Pos2, b: Pos2) {
        let r = self.st.width * 0.5;
        self.p.circle_filled(a, r, self.st.color);
        self.p.circle_filled(b, r, self.st.color);
    }

    fn seg(&self, a: (f32, f32), b: (f32, f32)) {
        let (a, b) = (self.pt(a.0, a.1), self.pt(b.0, b.1));
        self.p.line_segment([a, b], self.st);
        self.tapas(a, b);
    }

    fn abierta(&self, pts: Vec<Pos2>) {
        if pts.len() < 2 {
            return;
        }
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        self.p.add(Shape::line(pts, self.st));
        self.tapas(a, b);
    }

    fn pl(&self, xy: &[(f32, f32)]) {
        self.abierta(self.poli(xy));
    }

    fn cerrada(&self, pts: Vec<Pos2>) {
        self.p.add(Shape::closed_line(pts, self.st));
    }

    fn circ(&self, x: f32, y: f32, r: f32) {
        self.p.circle_stroke(self.pt(x, y), r * self.u, self.st);
    }

    fn punto(&self, x: f32, y: f32, r: f32) {
        self.p.circle_filled(self.pt(x, y), (r * self.u).max(0.8), self.st.color);
    }

    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(self.pt(x0, y0), self.pt(x1, y1))
    }

    fn rrect(&self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) {
        self.p.rect_stroke(self.rect(x0, y0, x1, y1), r * self.u, self.st, egui::StrokeKind::Middle);
    }

    fn rrect_lleno(&self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) {
        self.p.rect_filled(self.rect(x0, y0, x1, y1), r * self.u, self.st.color);
    }

    /// Polígono convexo relleno con el color del icono.
    fn relleno(&self, pts: Vec<Pos2>) {
        self.p.add(Shape::convex_polygon(pts, self.st.color, Stroke::NONE));
    }
}

/// Contorno del bocadillo de chat (rectángulo redondeado con cola abajo a la izquierda).
fn burbuja(l: &L) -> Vec<Pos2> {
    let mut v = l.arc(5.0, 5.0, 2.0, PI, 1.5 * PI);
    v.extend(l.arc(19.0, 5.0, 2.0, 1.5 * PI, 2.0 * PI));
    v.extend(l.arc(19.0, 15.0, 2.0, 0.0, 0.5 * PI));
    v.push(l.pt(7.0, 17.0));
    v.push(l.pt(3.0, 21.0));
    v
}

/// Campana (sin tachar).
fn dib_campana(l: &L) {
    let mut v = vec![l.pt(6.5, 17.5)];
    v.extend(l.arc(12.0, 10.5, 5.5, PI, 2.0 * PI));
    v.push(l.pt(17.5, 17.5));
    l.abierta(v);
    l.seg((4.5, 17.5), (19.5, 17.5));
    l.abierta(l.arc(12.0, 19.5, 2.0, 0.0, PI));
    l.seg((12.0, 3.2), (12.0, 5.0));
}

/// Silueta de persona en contorno (cabeza + hombros), desplazada en x.
fn dib_persona_contorno(l: &L, cx: f32) {
    l.circ(cx, 8.0, 3.8);
    let mut v = l.arc(cx, 20.0, 7.0, PI, 2.0 * PI);
    v.push(l.pt(cx - 7.0, 20.0));
    l.cerrada(v);
}

/// Cámara de video en contorno.
fn dib_video(l: &L) {
    l.rrect(2.5, 6.0, 16.0, 18.0, 2.5);
    l.cerrada(l.poli(&[(16.0, 10.3), (21.5, 7.0), (21.5, 17.0), (16.0, 13.7)]));
}

/// Micrófono en contorno.
fn dib_micro(l: &L) {
    l.rrect(9.0, 2.5, 15.0, 14.0, 3.0);
    l.abierta(l.arc(12.0, 11.0, 6.0, 0.0, PI));
    l.seg((12.0, 17.0), (12.0, 21.0));
}

// ---------------------------------------------------------------------------
// Riel lateral y navegación
// ---------------------------------------------------------------------------

/// Chats: bocadillo con líneas.
pub fn chats(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.cerrada(burbuja(&l));
    l.seg((7.5, 7.5), (16.5, 7.5));
    l.seg((7.5, 10.5), (16.5, 10.5));
    l.seg((7.5, 13.5), (13.0, 13.5));
}

/// Llamada: auricular de teléfono.
pub fn llamada(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    let mut v = l.poli(&[(4.5, 3.0), (7.6, 3.0), (8.7, 7.0), (6.5, 9.2)]);
    v.extend(bezier2(l.pt(6.5, 9.2), l.pt(8.8, 15.2), l.pt(14.8, 17.5), 12));
    v.extend(l.poli(&[(17.0, 15.3), (21.0, 16.4), (21.0, 19.5)]));
    // Borde exterior: arco de radio 17 centrado en (20, 4).
    v.extend(l.arc(20.0, 4.0, 17.0, 0.5 * PI, PI));
    l.cerrada(v);
}

/// Videollamada: cámara de video.
pub fn videollamada(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    dib_video(&L::new(p, c, tam, color));
}

/// Estados: anillo con hueco + punto central.
pub fn estados(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.abierta(l.arc(12.0, 12.0, 9.0, 1.42 * PI, 3.08 * PI));
    l.abierta(l.arc(12.0, 12.0, 9.0, 1.17 * PI, 1.27 * PI));
    l.punto(12.0, 12.0, 3.6);
}

/// Canales: bocadillo redondo con ondas de difusión.
pub fn canales(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    let mut v = l.arc(12.0, 11.5, 8.5, 0.82 * PI, 2.68 * PI);
    v.push(l.pt(3.0, 20.5));
    l.cerrada(v);
    l.punto(12.0, 11.5, 1.5);
    l.abierta(l.arc(12.0, 11.5, 4.0, -0.25 * PI, 0.25 * PI));
    l.abierta(l.arc(12.0, 11.5, 4.0, 0.75 * PI, 1.25 * PI));
}

/// Comunidades: tres personas.
pub fn comunidades(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.circ(12.0, 8.0, 2.8);
    let mut v = l.arc(12.0, 18.5, 4.5, PI, 2.0 * PI);
    v.push(l.pt(7.5, 18.5));
    l.cerrada(v);
    l.circ(5.2, 10.0, 2.0);
    l.circ(18.8, 10.0, 2.0);
    let mut iz = vec![l.pt(1.5, 18.5)];
    iz.extend(l.arc(5.0, 17.0, 3.5, PI, 1.45 * PI));
    l.abierta(iz);
    let mut de = l.arc(19.0, 17.0, 3.5, 1.55 * PI, 2.0 * PI);
    de.push(l.pt(22.5, 18.5));
    l.abierta(de);
}

/// Meta AI: anillo con degradado azul / morado / rosa (ignora `color`).
pub fn meta_ai(p: &Painter, c: Pos2, tam: f32, _color: Color32) {
    let u = tam / 24.0;
    let w = (u * 2.8).max(1.5);
    let paradas = [
        Color32::from_rgb(0x00, 0x82, 0xfb),
        Color32::from_rgb(0xa0, 0x33, 0xff),
        Color32::from_rgb(0xff, 0x52, 0x80),
        Color32::from_rgb(0x00, 0x82, 0xfb),
    ];
    let n = 60;
    let pts = arco(c, 8.5 * u, -0.5 * PI, 1.5 * PI, n);
    for i in 0..n {
        let t = i as f32 / n as f32 * (paradas.len() - 1) as f32;
        let k = (t.floor() as usize).min(paradas.len() - 2);
        let col = mezclar(paradas[k], paradas[k + 1], t - k as f32);
        p.line_segment([pts[i], pts[i + 1]], Stroke::new(w, col));
        p.circle_filled(pts[i + 1], w * 0.5, col);
    }
}

/// Contenido multimedia: galería (marco de foto con montaña y marco trasero).
pub fn multimedia(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.rrect(7.0, 3.0, 21.0, 17.0, 2.0);
    let mut v = vec![l.pt(3.0, 7.0)];
    v.extend(l.arc(5.0, 19.0, 2.0, PI, 0.5 * PI));
    v.push(l.pt(17.0, 21.0));
    l.abierta(v);
    l.pl(&[(9.8, 14.2), (12.5, 10.8), (14.7, 13.3), (16.2, 11.6), (18.2, 14.2)]);
}

/// Grupo: silueta rellena de tres personas (avatar por defecto de grupo).
pub fn grupo(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    // Laterales (detrás).
    l.punto(5.2, 9.8, 2.5);
    l.punto(18.8, 9.8, 2.5);
    l.relleno(l.arc(5.0, 19.0, 4.3, PI, 2.0 * PI));
    l.relleno(l.arc(19.0, 19.0, 4.3, PI, 2.0 * PI));
    // Central.
    l.punto(12.0, 7.8, 3.5);
    l.relleno(l.arc(12.0, 19.5, 6.3, PI, 2.0 * PI));
}

/// Persona: silueta rellena (cabeza + hombros), avatar por defecto.
pub fn persona(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.punto(12.0, 8.0, 4.2);
    l.relleno(l.arc(12.0, 21.0, 8.0, PI, 2.0 * PI));
}

// ---------------------------------------------------------------------------
// Cabeceras y acciones generales
// ---------------------------------------------------------------------------

/// Buscar: lupa.
pub fn buscar(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.circ(10.0, 10.0, 6.5);
    l.seg((14.8, 14.8), (20.5, 20.5));
}

/// Menú: tres puntos verticales.
pub fn menu(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    for y in [5.0, 12.0, 19.0] {
        l.punto(12.0, y, 2.0);
    }
}

/// Nuevo chat: bocadillo con +.
pub fn nuevo_chat(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.cerrada(burbuja(&l));
    l.seg((12.0, 6.5), (12.0, 13.5));
    l.seg((8.5, 10.0), (15.5, 10.0));
}

/// Archivar: caja con flecha hacia abajo.
pub fn archivar(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.rrect(3.0, 3.5, 21.0, 8.0, 1.0);
    l.pl(&[(4.8, 8.0), (4.8, 20.5), (19.2, 20.5), (19.2, 8.0)]);
    l.seg((12.0, 10.8), (12.0, 17.0));
    l.pl(&[(9.0, 14.2), (12.0, 17.2), (15.0, 14.2)]);
}

/// Fijar: chincheta.
pub fn fijar(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.cerrada(l.poli(&[
        (7.0, 3.0),
        (17.0, 3.0),
        (15.5, 4.5),
        (15.5, 9.5),
        (18.5, 13.5),
        (5.5, 13.5),
        (8.5, 9.5),
        (8.5, 4.5),
    ]));
    l.seg((12.0, 13.5), (12.0, 21.0));
}

/// Silenciado: campana tachada.
pub fn silenciado(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    dib_campana(&l);
    l.seg((3.5, 3.5), (20.5, 20.5));
}

// ---------------------------------------------------------------------------
// Barra de escribir
// ---------------------------------------------------------------------------

/// Clip de adjuntar.
pub fn clip(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    let mut v = vec![l.pt(16.5, 7.0)];
    v.extend(l.arc(12.0, 16.5, 4.5, 0.0, PI));
    v.extend(l.arc(10.5, 6.0, 3.0, PI, 2.0 * PI));
    v.extend(l.arc(12.0, 15.5, 1.5, 0.0, PI));
    v.push(l.pt(10.5, 7.5));
    l.abierta(v);
}

/// Sticker: cuadrado redondeado con esquina doblada y carita.
pub fn sticker(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    let mut v = l.arc(7.0, 7.0, 4.0, PI, 1.5 * PI);
    v.extend(l.arc(17.0, 7.0, 4.0, 1.5 * PI, 2.0 * PI));
    v.push(l.pt(21.0, 14.0));
    v.push(l.pt(14.0, 21.0));
    v.extend(l.arc(7.0, 17.0, 4.0, 0.5 * PI, PI));
    l.cerrada(v);
    let mut doblez = vec![l.pt(14.0, 21.0)];
    doblez.extend(bezier2(l.pt(14.0, 17.0), l.pt(14.0, 14.0), l.pt(17.0, 14.0), 8));
    doblez.push(l.pt(21.0, 14.0));
    l.abierta(doblez);
    l.punto(9.0, 10.0, 1.2);
    l.punto(15.0, 10.0, 1.2);
    l.abierta(l.arc(12.0, 12.5, 4.0, 0.55 * PI, 0.92 * PI));
}

/// Emoji: carita sonriente.
pub fn emoji(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.circ(12.0, 12.0, 9.0);
    l.punto(9.0, 10.0, 1.3);
    l.punto(15.0, 10.0, 1.3);
    l.abierta(l.arc(12.0, 12.5, 4.0, 0.18 * PI, 0.82 * PI));
}

/// Micrófono.
pub fn microfono(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    dib_micro(&L::new(p, c, tam, color));
}

/// Enviar: avión de papel (relleno).
pub fn enviar(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.relleno(l.poli(&[(3.0, 3.5), (21.5, 12.0), (15.0, 12.0), (3.0, 10.2)]));
    l.relleno(l.poli(&[(3.0, 13.8), (15.0, 12.0), (21.5, 12.0), (3.0, 20.5)]));
}

// ---------------------------------------------------------------------------
// Flechas y símbolos básicos
// ---------------------------------------------------------------------------

/// Chevron grande (botón "ir al final").
pub fn flecha_abajo(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    L::new(p, c, tam, color).pl(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)]);
}

/// Chevron pequeño (filtros).
pub fn chevron_abajo(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    L::new(p, c, tam, color).pl(&[(8.0, 10.0), (12.0, 14.0), (16.0, 10.0)]);
}

/// Atrás: flecha ←.
pub fn atras(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.seg((20.0, 12.0), (4.5, 12.0));
    l.pl(&[(11.0, 5.5), (4.5, 12.0), (11.0, 18.5)]);
}

/// Cerrar: X.
pub fn cerrar(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.seg((5.5, 5.5), (18.5, 18.5));
    l.seg((18.5, 5.5), (5.5, 18.5));
}

/// Más: +.
pub fn mas(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.seg((12.0, 5.0), (12.0, 19.0));
    l.seg((5.0, 12.0), (19.0, 12.0));
}

/// + dentro de un círculo.
pub fn mas_circulo(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.circ(12.0, 12.0, 9.0);
    l.seg((12.0, 8.0), (12.0, 16.0));
    l.seg((8.0, 12.0), (16.0, 12.0));
}

/// ✓ simple (fino).
pub fn check(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    L::new(p, c, tam, color).ancho(tam * 0.065).pl(&[(4.0, 12.5), (9.0, 17.5), (20.0, 6.5)]);
}

/// ✓✓ como los vistos de WhatsApp.
pub fn doble_check(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color).ancho(tam * 0.065);
    l.pl(&[(1.5, 12.5), (6.0, 17.0), (15.5, 7.5)]);
    l.pl(&[(9.8, 15.8), (11.0, 17.0), (20.5, 7.5)]);
}

/// Reloj (mensaje pendiente de envío).
pub fn reloj(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.circ(12.0, 12.0, 9.0);
    l.pl(&[(12.0, 7.0), (12.0, 12.0), (15.5, 14.0)]);
}

// ---------------------------------------------------------------------------
// Vista previa en la lista de chats
// ---------------------------------------------------------------------------

/// Foto: imagen pequeña (marco con montañas y sol).
pub fn foto(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.rrect(3.0, 3.0, 21.0, 21.0, 2.0);
    l.relleno(l.poli(&[(6.0, 17.5), (10.0, 12.0), (14.0, 17.5)]));
    l.relleno(l.poli(&[(11.5, 17.5), (15.0, 13.0), (18.5, 17.5)]));
    l.punto(15.5, 8.0, 1.5);
}

/// Video pequeño.
pub fn video_peq(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    dib_video(&L::new(p, c, tam, color));
}

/// Audio pequeño (micrófono).
pub fn audio_peq(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    dib_micro(&L::new(p, c, tam, color));
}

// ---------------------------------------------------------------------------
// Menú de adjuntar
// ---------------------------------------------------------------------------

/// Documento: hoja con esquina doblada.
pub fn documento(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.cerrada(l.poli(&[(5.0, 2.5), (14.0, 2.5), (19.0, 7.5), (19.0, 21.5), (5.0, 21.5)]));
    l.pl(&[(14.0, 2.5), (14.0, 7.5), (19.0, 7.5)]);
    l.seg((8.5, 13.0), (15.5, 13.0));
    l.seg((8.5, 17.0), (15.5, 17.0));
}

/// Cámara de fotos.
pub fn camara(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.rrect(2.5, 6.0, 21.5, 20.0, 2.0);
    l.pl(&[(8.0, 6.0), (9.5, 3.5), (14.5, 3.5), (16.0, 6.0)]);
    l.circ(12.0, 13.0, 3.8);
}

/// Auriculares (audio).
pub fn auriculares(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.abierta(l.arc(12.0, 13.0, 8.5, PI, 2.0 * PI));
    l.rrect(3.5, 13.0, 7.5, 20.5, 1.5);
    l.rrect(16.5, 13.0, 20.5, 20.5, 1.5);
}

/// Contacto: persona en contorno.
pub fn contacto(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    dib_persona_contorno(&L::new(p, c, tam, color), 12.0);
}

/// Encuesta: barras horizontales.
pub fn encuesta(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color).ancho((tam * 0.12).max(1.5));
    l.seg((5.0, 6.0), (14.0, 6.0));
    l.seg((5.0, 12.0), (19.0, 12.0));
    l.seg((5.0, 18.0), (10.0, 18.0));
}

/// Evento: calendario.
pub fn evento(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.rrect(3.0, 5.0, 21.0, 21.0, 2.0);
    l.seg((3.0, 10.0), (21.0, 10.0));
    l.seg((8.0, 3.0), (8.0, 6.5));
    l.seg((16.0, 3.0), (16.0, 6.5));
    l.rrect_lleno(13.5, 13.5, 17.5, 17.5, 0.8);
}

/// Nuevo sticker: cuadrado redondeado con +.
pub fn nuevo_sticker(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.rrect(3.0, 3.0, 21.0, 21.0, 4.0);
    l.seg((12.0, 8.0), (12.0, 16.0));
    l.seg((8.0, 12.0), (16.0, 12.0));
}

// ---------------------------------------------------------------------------
// Ajustes
// ---------------------------------------------------------------------------

/// Candado.
pub fn candado(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.rrect(5.0, 10.0, 19.0, 21.0, 2.0);
    let mut v = vec![l.pt(8.0, 10.0)];
    v.extend(l.arc(12.0, 7.0, 4.0, PI, 2.0 * PI));
    v.push(l.pt(16.0, 10.0));
    l.abierta(v);
    l.punto(12.0, 15.5, 1.5);
}

/// Lápiz (editar).
pub fn lapiz(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.cerrada(l.poli(&[(4.0, 20.0), (4.0, 16.5), (15.5, 5.0), (19.0, 8.5), (7.5, 20.0)]));
    l.seg((13.2, 7.3), (16.7, 10.8));
}

/// Enlace: cadena.
pub fn enlace(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    let mut iz = vec![l.pt(10.5, 7.0)];
    iz.extend(l.arc(7.0, 12.0, 5.0, 1.5 * PI, 0.5 * PI));
    iz.push(l.pt(10.5, 17.0));
    l.abierta(iz);
    let mut de = vec![l.pt(13.5, 7.0)];
    de.extend(l.arc(17.0, 12.0, 5.0, -0.5 * PI, 0.5 * PI));
    de.push(l.pt(13.5, 17.0));
    l.abierta(de);
    l.seg((8.5, 12.0), (15.5, 12.0));
}

/// Teclado.
pub fn teclado(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.rrect(2.0, 5.0, 22.0, 19.0, 2.0);
    for y in [9.0, 12.0] {
        for x in [6.0, 9.0, 12.0, 15.0, 18.0] {
            l.punto(x, y, 1.0);
        }
    }
    l.seg((8.0, 15.5), (16.0, 15.5));
}

/// Llave.
pub fn llave(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.circ(7.0, 12.0, 4.0);
    l.seg((11.0, 12.0), (21.0, 12.0));
    l.seg((18.5, 12.0), (18.5, 15.5));
    l.seg((15.0, 12.0), (15.0, 14.5));
}

/// Campana (notificaciones).
pub fn campana(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    dib_campana(&L::new(p, c, tam, color));
}

/// Ayuda: ? en un círculo.
pub fn ayuda(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.circ(12.0, 12.0, 9.0);
    let mut v = l.arc(12.0, 9.5, 2.8, PI, 2.35 * PI);
    v.push(l.pt(12.0, 13.3));
    v.push(l.pt(12.0, 14.3));
    l.abierta(v);
    l.punto(12.0, 17.2, 1.3);
}

/// Salir: puerta con flecha.
pub fn salir(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.pl(&[(11.0, 4.0), (5.0, 4.0), (5.0, 20.0), (11.0, 20.0)]);
    l.seg((10.0, 12.0), (20.0, 12.0));
    l.pl(&[(16.0, 8.0), (20.0, 12.0), (16.0, 16.0)]);
}

/// Bombilla.
pub fn bombilla(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    let mut v = vec![l.pt(9.5, 16.5)];
    v.extend(l.arc(12.0, 9.5, 6.0, 0.75 * PI, 2.25 * PI));
    v.push(l.pt(14.5, 16.5));
    l.cerrada(v);
    l.seg((9.5, 19.0), (14.5, 19.0));
    l.seg((10.5, 21.5), (13.5, 21.5));
}

// ---------------------------------------------------------------------------
// Reproducción, archivos y varios
// ---------------------------------------------------------------------------

/// Play: triángulo relleno.
pub fn play(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.relleno(l.poli(&[(7.0, 4.5), (19.5, 12.0), (7.0, 19.5)]));
}

/// Pausa: dos barras rellenas.
pub fn pausa(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.rrect_lleno(6.0, 5.0, 10.0, 19.0, 1.0);
    l.rrect_lleno(14.0, 5.0, 18.0, 19.0, 1.0);
}

/// Descarga: flecha hacia abajo con base.
pub fn descarga(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.seg((12.0, 3.5), (12.0, 15.0));
    l.pl(&[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)]);
    l.seg((5.0, 20.0), (19.0, 20.0));
}

/// Ubicación: pin de mapa.
pub fn ubicacion(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    let mut v = l.arc(12.0, 9.5, 6.5, 0.8 * PI, 2.2 * PI);
    v.push(l.pt(12.0, 21.5));
    l.cerrada(v);
    l.circ(12.0, 9.5, 2.3);
}

/// Filtro: tres líneas decrecientes.
pub fn filtro(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.seg((4.0, 7.0), (20.0, 7.0));
    l.seg((7.0, 12.0), (17.0, 12.0));
    l.seg((10.0, 17.0), (14.0, 17.0));
}

/// Seleccionar: casilla con ✓.
pub fn seleccionar(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.rrect(3.0, 3.0, 21.0, 21.0, 3.0);
    l.pl(&[(7.5, 12.0), (10.5, 15.0), (16.5, 9.0)]);
}

/// Llamada entrante: flecha ↙.
pub fn llamada_entrante(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.seg((18.0, 6.0), (7.0, 17.0));
    l.pl(&[(7.0, 9.5), (7.0, 17.0), (14.5, 17.0)]);
}

/// Llamada saliente: flecha ↗.
pub fn llamada_saliente(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.seg((6.0, 18.0), (17.0, 7.0));
    l.pl(&[(9.5, 7.0), (17.0, 7.0), (17.0, 14.5)]);
}

/// Llamada perdida: flecha quebrada.
pub fn llamada_perdida(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.pl(&[(20.0, 8.0), (12.0, 16.0), (5.0, 9.0)]);
    l.pl(&[(5.0, 14.0), (5.0, 9.0), (10.0, 9.0)]);
}

/// Teclado numérico: rejilla 3×4 de puntos.
pub fn teclado_numerico(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    for y in [3.5, 9.2, 14.8, 20.5] {
        for x in [6.0, 12.0, 18.0] {
            l.punto(x, y, 1.8);
        }
    }
}

/// Agregar contacto: persona con +.
pub fn agregar_contacto(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    dib_persona_contorno(&l, 9.0);
    l.seg((19.0, 7.0), (19.0, 13.0));
    l.seg((16.0, 10.0), (22.0, 10.0));
}

/// Correo: sobre.
pub fn correo(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.rrect(2.5, 5.0, 21.5, 19.0, 2.0);
    l.pl(&[(3.5, 7.0), (12.0, 12.8), (20.5, 7.0)]);
}

/// Papelera.
pub fn papelera(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.seg((4.0, 6.0), (20.0, 6.0));
    l.pl(&[(9.0, 6.0), (9.0, 3.5), (15.0, 3.5), (15.0, 6.0)]);
    l.pl(&[(6.0, 6.0), (7.0, 21.0), (17.0, 21.0), (18.0, 6.0)]);
    l.seg((10.0, 10.0), (10.0, 17.0));
    l.seg((14.0, 10.0), (14.0, 17.0));
}

/// Info: i en un círculo.
pub fn info(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.circ(12.0, 12.0, 9.0);
    l.seg((12.0, 11.0), (12.0, 17.0));
    l.punto(12.0, 7.5, 1.3);
}

/// Anclar abajo: flecha simple hacia abajo.
pub fn anclar_abajo(p: &Painter, c: Pos2, tam: f32, color: Color32) {
    let l = L::new(p, c, tam, color);
    l.seg((12.0, 4.0), (12.0, 20.0));
    l.pl(&[(6.0, 14.0), (12.0, 20.0), (18.0, 14.0)]);
}
