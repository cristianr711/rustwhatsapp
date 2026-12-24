//! Ayudas al escribir: lista de miembros al teclear "@" en un grupo y caritas (":)" → 🙂).

use egui::{Align2, Id, Key, Modifiers, Order, Rect, Sense, pos2, vec2};

use super::{App, FONDO_RIEL, HOVER, TEXTO, fuente, pintar_linea, sin_tildes};
use crate::estado::Estado;

/// Lista abierta mientras se escribe una mención.
#[derive(Clone, Debug, Default)]
pub struct Mencion {
    /// Posición (en letras) de la "@".
    desde: usize,
    hasta: usize,
    /// (jid, nombre) de quienes coinciden.
    lista: Vec<(String, String)>,
    elegido: usize,
}

const MAXIMO: usize = 7;

/// Lo que se está escribiendo tras la "@" justo antes del cursor: (posición de la "@", texto).
fn consulta(texto: &str, cursor: usize) -> Option<(usize, String)> {
    let antes: Vec<char> = texto.chars().take(cursor).collect();
    let a = antes.iter().rposition(|c| *c == '@')?;
    let previo_ok = a == 0 || antes[a - 1].is_whitespace() || "([¿¡\"".contains(antes[a - 1]);
    let q: String = antes[a + 1..].iter().collect();
    // Los nombres pueden llevar un espacio ("@Ana Re"), pero no saltos de línea ni frases enteras.
    (previo_ok && !q.contains('\n') && !q.starts_with(' ') && q.matches(' ').count() <= 2 && q.chars().count() <= 30).then_some((a, q))
}

/// Antes de dibujar el campo: con la lista abierta, las flechas, Enter, Tab y Esc son para ella.
pub fn teclas(app: &mut App, ctx: &egui::Context) {
    let Some(m) = app.mencion.as_mut().filter(|m| !m.lista.is_empty()) else { return };
    let mut elegir = false;
    let mut cerrar = false;
    ctx.input_mut(|i| {
        if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
            m.elegido = (m.elegido + 1) % m.lista.len();
        }
        if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
            m.elegido = (m.elegido + m.lista.len() - 1) % m.lista.len();
        }
        elegir = i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Tab);
        cerrar = i.consume_key(Modifiers::NONE, Key::Escape);
    });
    if elegir {
        poner(app, ctx);
    } else if cerrar {
        app.mencion = None;
    }
}

/// Después de dibujar el campo: abre, actualiza o cierra la lista según lo escrito.
pub fn actualizar(app: &mut App, ctx: &egui::Context, grupo: &str, caja: Rect) {
    let cursor = egui::text_edit::TextEditState::load(ctx, Id::new("entrada_mensaje")).and_then(|s| s.cursor.char_range()).map(|r| r.primary.index.0);
    let Some((desde, q)) = cursor.and_then(|c| consulta(&app.entrada, c)) else {
        app.mencion = None;
        return;
    };
    let lista = candidatos(&app.estado.lock().unwrap(), grupo, &q);
    // Si ya está escrito entero ("@Ana Restrepo "), no hace falta la lista.
    if lista.is_empty() || (lista.len() == 1 && q.trim_end() == lista[0].1) {
        app.mencion = None;
        return;
    }
    let elegido = app.mencion.as_ref().filter(|m| m.lista == lista).map(|m| m.elegido).unwrap_or(0);
    app.mencion = Some(Mencion { desde, hasta: desde + 1 + q.chars().count(), lista: lista.clone(), elegido });

    let alto = lista.len() as f32 * 44.0 + 12.0;
    let ancho = 320.0_f32.min(caja.width());
    let mut pulsado = None;
    egui::Area::new(Id::new("lista_menciones")).order(Order::Foreground).pivot(Align2::LEFT_BOTTOM).fixed_pos(pos2(caja.left() + 60.0, caja.top() - 6.0)).show(ctx, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ancho, alto), Sense::click());
        ui.painter().rect_filled(r.translate(vec2(0.0, 2.0)), 12.0, egui::Color32::from_black_alpha(90));
        ui.painter().rect_filled(r, 12.0, FONDO_RIEL());
        for (i, (jid, nombre)) in lista.iter().enumerate() {
            let f = Rect::from_min_size(pos2(r.left() + 6.0, r.top() + 6.0 + i as f32 * 44.0), vec2(ancho - 12.0, 44.0));
            let resp = ui.interact(f, ui.id().with(("mencion", jid)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if i == elegido || resp.hovered() {
                ui.painter().rect_filled(f, 8.0, HOVER());
            }
            app.dibujar_avatar(ui, pos2(f.left() + 24.0, f.center().y), 15.0, jid);
            pintar_linea(ui, pos2(f.left() + 50.0, f.center().y - 10.0), nombre, fuente(15.0), TEXTO(), ancho - 80.0);
            if resp.clicked() {
                pulsado = Some(i);
            }
        }
    });
    if let Some(i) = pulsado {
        if let Some(m) = &mut app.mencion {
            m.elegido = i;
        }
        poner(app, ctx);
        ctx.memory_mut(|m| m.request_focus(Id::new("entrada_mensaje")));
    }
}

fn candidatos(e: &Estado, grupo: &str, q: &str) -> Vec<(String, String)> {
    let q = sin_tildes(q.trim_end());
    let Some(g) = e.info_grupos.get(grupo) else { return Vec::new() };
    let mut v: Vec<(bool, String, String)> = g
        .participantes
        .iter()
        .filter(|(j, _)| *j != e.datos.yo)
        .map(|(j, _)| (j.clone(), e.nombre_de(j)))
        .filter_map(|(j, n)| {
            let p = sin_tildes(&n);
            // Primero los que empiezan así; luego los que lo contienen (o por número).
            let empieza = p.split(' ').any(|x| x.starts_with(&q)) || p.starts_with(&q);
            (q.is_empty() || p.contains(&q) || j.starts_with(&q)).then_some((!empieza, n, j))
        })
        .collect();
    v.sort_by(|a, b| (a.0, sin_tildes(&a.1)).cmp(&(b.0, sin_tildes(&b.1))));
    v.truncate(MAXIMO);
    v.into_iter().map(|(_, n, j)| (j, n)).collect()
}

/// Cambia "@an" por "@Ana Restrepo " y deja el cursor después.
fn poner(app: &mut App, ctx: &egui::Context) {
    let Some(m) = app.mencion.take() else { return };
    let Some((_, nombre)) = m.lista.get(m.elegido) else { return };
    let antes: String = app.entrada.chars().take(m.desde).collect();
    let despues: String = app.entrada.chars().skip(m.hasta).collect();
    let puesto = format!("@{nombre} ");
    let cursor = m.desde + puesto.chars().count();
    app.entrada = format!("{antes}{puesto}{}", despues.trim_start_matches(' '));
    mover_cursor(ctx, cursor);
}

fn mover_cursor(ctx: &egui::Context, c: usize) {
    let id = Id::new("entrada_mensaje");
    let mut s = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    s.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(c))));
    s.store(ctx, id);
}

/// Al enviar: "@Ana Restrepo" → "@573001112233" (así viajan las menciones).
pub fn a_numeros(e: &Estado, grupo: &str, texto: &str) -> String {
    let Some(g) = e.info_grupos.get(grupo).filter(|_| texto.contains('@')) else { return texto.to_string() };
    let mut v: Vec<(String, String)> = g.participantes.iter().map(|(j, _)| (e.nombre_de(j), j.split('@').next().unwrap_or("").to_string())).collect();
    // Los nombres largos primero: "@Ana María" antes que "@Ana".
    v.sort_by_key(|(n, _)| std::cmp::Reverse(n.chars().count()));
    let mut t = texto.to_string();
    for (nombre, numero) in v.iter().filter(|(n, x)| !n.is_empty() && !x.is_empty()) {
        t = t.replace(&format!("@{nombre}"), &format!("@{numero}"));
    }
    t
}

/// Caritas que se cambian solas al escribir un espacio o salto de línea detrás.
const CARITAS: &[(&str, &str)] = &[
    (":)", "🙂"), (":-)", "🙂"), (":D", "😀"), (":-D", "😀"), (";)", "😉"), (";-)", "😉"), (":(", "🙁"), (":-(", "🙁"), (":'(", "😢"), (":P", "😛"), (":p", "😛"),
    (":-P", "😛"), (":O", "😮"), (":o", "😮"), ("<3", "❤️"), ("</3", "💔"), (":*", "😘"), ("xD", "😆"), ("XD", "😆"), ("B)", "😎"), (":/", "😕"), (":|", "😐"),
];

/// Si lo último escrito antes del cursor es una carita seguida de espacio, la cambia por su emoji.
pub fn caritas(app: &mut App, ctx: &egui::Context) {
    let Some(c) = egui::text_edit::TextEditState::load(ctx, Id::new("entrada_mensaje")).and_then(|s| s.cursor.char_range()).map(|r| r.primary.index.0) else { return };
    if let Some((t, c)) = cambiar_carita(&app.entrada, c) {
        app.entrada = t;
        mover_cursor(ctx, c);
    }
}

fn cambiar_carita(texto: &str, cursor: usize) -> Option<(String, usize)> {
    let antes: String = texto.chars().take(cursor).collect();
    let fin = antes.chars().next_back().filter(|c| c.is_whitespace())?;
    let base = &antes[..antes.len() - fin.len_utf8()];
    let palabra = base.rsplit(char::is_whitespace).next()?;
    let (_, emoji) = CARITAS.iter().find(|(c, _)| *c == palabra)?;
    let nuevo = format!("{}{emoji}{fin}", &base[..base.len() - palabra.len()]);
    let resto: String = texto.chars().skip(cursor).collect();
    let c = nuevo.chars().count();
    Some((nuevo + &resto, c))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::estado::{Datos, InfoGrupo};

    const G: &str = "1@g.us";

    fn estado() -> Estado {
        let mut d = Datos { yo: "1000@s.whatsapp.net".into(), ..Default::default() };
        for (j, n) in [("2000", "Ana"), ("3000", "Ana María Ruiz"), ("4000", "Tomás Peña")] {
            d.nombres.insert(format!("{j}@s.whatsapp.net"), n.into());
        }
        let mut e = Estado::nuevo(d);
        let p = ["1000", "2000", "3000", "4000"].iter().map(|n| (format!("{n}@s.whatsapp.net"), false)).collect();
        e.info_grupos.insert(G.into(), InfoGrupo { participantes: p, ..Default::default() });
        e
    }

    #[test]
    fn detecta_la_mencion_a_medias() {
        assert_eq!(consulta("hola @an", 8), Some((5, "an".into())));
        assert_eq!(consulta("@", 1), Some((0, String::new())));
        assert_eq!(consulta("hola @an y más", 8), Some((5, "an".into())));
        for no in ["correo@algo", "@ hola", "sin nada", "@a b c d e"] {
            assert_eq!(consulta(no, no.chars().count()), None, "{no}");
        }
    }

    #[test]
    fn busca_sin_tildes_y_sin_incluirme() {
        let e = estado();
        let nombres = |q: &str| candidatos(&e, G, q).into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(nombres(""), ["Ana", "Ana María Ruiz", "Tomás Peña"]);
        assert_eq!(nombres("tomas"), ["Tomás Peña"]);
        assert_eq!(nombres("ruiz"), ["Ana María Ruiz"]);
        assert!(nombres("zzz").is_empty());
    }

    #[test]
    fn al_enviar_gana_el_nombre_mas_largo() {
        assert_eq!(a_numeros(&estado(), G, "@Ana María Ruiz y @Ana, vengan. yo@correo.co"), "@3000 y @2000, vengan. yo@correo.co");
    }

    #[test]
    fn cambia_caritas_solo_completas() {
        assert_eq!(cambiar_carita("hola :) ", 8), Some(("hola 🙂 ".into(), 7)));
        assert_eq!(cambiar_carita(":D resto", 3), Some(("😀 resto".into(), 2)));
        for no in ["hola :)", "http:// ", "a:) ", "hola "] {
            assert_eq!(cambiar_carita(no, no.chars().count()), None, "{no}");
        }
    }
}
