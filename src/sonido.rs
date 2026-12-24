//! Reproductor de notas de voz: velocidad sin cambiar el tono, saltar a cualquier punto y el sonido
//! de las llamadas (generado aquí, sin archivos).

use std::f32::consts::TAU;
use std::num::NonZero;
use std::sync::Arc;

/// Velocidades del botón "1×".
pub const VELOCIDADES: [f32; 3] = [1.0, 1.5, 2.0];

/// Audio decodificado que está sonando (o en pausa).
pub struct Reproductor {
    pub id: String,
    pub jugador: rodio::Player,
    /// Duración real, a velocidad normal (segundos).
    pub duracion: f32,
    pub velocidad: f32,
    muestras: Arc<Vec<f32>>,
    canales: u16,
    frecuencia: u32,
    /// Segundo del audio en que arrancó `jugador`.
    desde: f32,
}

impl Reproductor {
    pub fn nuevo(salida: &rodio::MixerDeviceSink, id: String, muestras: Vec<f32>, canales: u16, frecuencia: u32, velocidad: f32) -> Option<Self> {
        if canales == 0 || frecuencia == 0 {
            return None;
        }
        let duracion = muestras.len() as f32 / (canales as f32 * frecuencia as f32);
        let mut r = Reproductor { id, jugador: rodio::Player::connect_new(salida.mixer()), duracion, velocidad, muestras: Arc::new(muestras), canales, frecuencia, desde: 0.0 };
        r.poner(salida, 0.0, velocidad);
        Some(r)
    }

    /// Segundo del audio que está sonando.
    pub fn posicion(&self) -> f32 {
        (self.desde + self.jugador.get_pos().as_secs_f32() * self.velocidad).min(self.duracion)
    }

    /// Sigue desde `segundo` a esa velocidad (conserva la pausa).
    pub fn poner(&mut self, salida: &rodio::MixerDeviceSink, segundo: f32, velocidad: f32) {
        let pausa = self.jugador.is_paused();
        self.jugador.stop();
        let c = self.canales as usize;
        let i = ((segundo.max(0.0) * self.frecuencia as f32) as usize * c).min(self.muestras.len());
        let resto = &self.muestras[i..];
        let v = if (velocidad - 1.0).abs() < 0.01 { resto.to_vec() } else { estirar(resto, c, self.frecuencia, velocidad) };
        self.jugador = rodio::Player::connect_new(salida.mixer());
        self.desde = segundo.clamp(0.0, self.duracion);
        self.velocidad = velocidad;
        if let (Some(c), Some(f)) = (NonZero::new(self.canales), NonZero::new(self.frecuencia)) {
            self.jugador.append(rodio::buffer::SamplesBuffer::new(c, f, v));
        }
        if pausa {
            self.jugador.pause();
        }
    }
}

/// Acelera la voz sin subirle el tono (WSOLA): se encadenan trozos cortos solapados, y cada uno se
/// busca donde mejor encaja con el anterior para que no se oigan cortes.
pub fn estirar(m: &[f32], canales: usize, frecuencia: u32, velocidad: f32) -> Vec<f32> {
    let c = canales.max(1);
    let n = m.len() / c;
    let ventana = (frecuencia as usize * 30 / 1000).max(8) & !1;
    let salto = ventana / 2;
    let busca = frecuencia as usize * 8 / 1000;
    if n < ventana * 2 + busca || !(0.25..=4.0).contains(&velocidad) {
        return m.to_vec();
    }
    // Para comparar basta el primer canal.
    let mono = |i: usize| m[i * c];
    let total = (n as f32 / velocidad) as usize;
    let mut out = vec![0.0f32; (total + ventana) * c];
    let peso: Vec<f32> = (0..ventana).map(|i| 0.5 - 0.5 * (TAU * i as f32 / ventana as f32).cos()).collect();
    let mut sale = 0;
    // Dónde seguiría el audio si no se acelerara: lo que mejor empalma con lo ya puesto.
    let mut natural = 0usize;
    while sale < total {
        let ideal = (sale as f32 * velocidad) as usize;
        let (a, b) = (ideal.saturating_sub(busca), (ideal + busca).min(n.saturating_sub(ventana + 1)));
        if a >= b {
            break;
        }
        let desde = if sale == 0 || natural + salto >= n {
            a
        } else {
            let parecido = |p: usize| -> f32 {
                let (mut xy, mut yy) = (0.0f32, 1e-9f32);
                for k in (0..salto).step_by(4) {
                    let (x, y) = (mono(natural + k), mono(p + k));
                    xy += x * y;
                    yy += y * y;
                }
                xy / yy.sqrt()
            };
            // Primero a grandes pasos y luego fino alrededor del mejor.
            let mejor = |v: &mut dyn Iterator<Item = usize>| v.map(|p| (p, parecido(p))).max_by(|x, y| x.1.total_cmp(&y.1)).map(|x| x.0).unwrap_or(a);
            let g = mejor(&mut (a..b).step_by(8));
            mejor(&mut (g.saturating_sub(8).max(a)..(g + 8).min(b)))
        };
        for i in 0..ventana {
            // La primera mitad del primer trozo va entera (no hay nada antes con qué mezclar).
            let p = if sale == 0 && i < salto { 1.0 } else { peso[i] };
            for ch in 0..c {
                out[(sale + i) * c + ch] += m[(desde + i) * c + ch] * p;
            }
        }
        natural = desde + salto;
        sale += salto;
    }
    out.truncate(sale.min(total) * c);
    out
}

/// Tono de llamada en bucle: `entrante` = timbre; si no, el "tuu… tuu…" de quien llama.
pub fn tono(entrante: bool) -> rodio::buffer::SamplesBuffer {
    const F: u32 = 24_000;
    let mut v = Vec::new();
    let mut nota = |frecuencias: &[f32], ms: u32, volumen: f32| {
        let n = (F * ms / 1000) as usize;
        for i in 0..n {
            let t = i as f32 / F as f32;
            // Entrada y salida suaves: sin chasquidos.
            let borde = (i.min(n - i) as f32 / (F as f32 * 0.012)).min(1.0);
            let s: f32 = frecuencias.iter().map(|f| (TAU * f * t).sin()).sum();
            v.push(s * volumen * borde / frecuencias.len().max(1) as f32);
        }
    };
    if entrante {
        for _ in 0..2 {
            for f in [659.25, 783.99, 987.77, 783.99] {
                nota(&[f, f * 2.0], 170, 0.20);
            }
            nota(&[], 220, 0.0);
        }
        nota(&[], 900, 0.0);
    } else {
        nota(&[425.0], 1000, 0.10);
        nota(&[], 3000, 0.0);
    }
    rodio::buffer::SamplesBuffer::new(NonZero::new(1u16).unwrap(), NonZero::new(F).unwrap(), v)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const F: u32 = 48_000;

    fn seno(hz: f32, s: f32) -> Vec<f32> {
        (0..(F as f32 * s) as usize).map(|i| (TAU * hz * i as f32 / F as f32).sin() * 0.5).collect()
    }

    /// Frecuencia aproximada por cruces por cero.
    fn hz(m: &[f32]) -> f32 {
        let cruces = m.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        cruces as f32 / (m.len() as f32 / F as f32)
    }

    #[test]
    fn dura_menos_pero_suena_igual_de_grave() {
        let m = seno(200.0, 3.0);
        for v in [1.5, 2.0] {
            let r = estirar(&m, 1, F, v);
            let dur = r.len() as f32 / F as f32;
            assert!((dur - 3.0 / v).abs() < 0.08, "×{v}: {dur} s");
            let tono = hz(&r);
            assert!((tono - 200.0).abs() < 6.0, "×{v}: {tono} Hz");
            assert!(r.iter().all(|x| x.abs() < 0.75), "sin picos");
        }
    }

    #[test]
    fn casos_limite() {
        assert_eq!(estirar(&[], 1, F, 2.0), Vec::<f32>::new());
        assert_eq!(estirar(&[0.1; 50], 1, F, 2.0).len(), 50, "muy corto: se deja igual");
        let estereo: Vec<f32> = seno(300.0, 1.0).into_iter().flat_map(|x| [x, -x]).collect();
        let r = estirar(&estereo, 2, F, 2.0);
        assert_eq!(r.len() % 2, 0);
        assert!(r.chunks(2).all(|p| (p[0] + p[1]).abs() < 1e-4), "los canales no se mezclan");
    }
}
