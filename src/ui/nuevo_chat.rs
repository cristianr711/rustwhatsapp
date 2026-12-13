//! Sub-paneles de "Nuevo chat" (inventario §2.4): lista de contactos, "Número de teléfono" con teclado,
//! "Añade miembros al grupo" → nombre del grupo, "Nuevo contacto" y "Nueva comunidad".
//! Reemplazan la lista de chats en el panel izquierdo, como en WhatsApp Web.

use std::collections::HashSet;

use egui::{Align2, Color32, Context, CursorIcon, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};

use super::chats::{
    Vista, abrir_vista, aviso, boton_ok, buscador, cabecera, casilla, clave_orden, guardar, interruptor, leer, pildora, sin_tilde,
};
use super::{App, CHIP_SEL, CAMPO, DIVISOR, FONDO, GRIS, GRIS_ICONO, HOVER, TEXTO, VERDE, boton_icono, fuente, iconos, negrita, pintar_linea};
use crate::conexion::Comando;

/// Entrada desde `chats::lista` para las vistas de este módulo.
pub fn panel(app: &mut App, ui: &mut Ui, vista: Vista) {
    match vista {
        Vista::NuevoChat => nuevo_chat(app, ui),
        Vista::Telefono => telefono(app, ui),
        Vista::NuevoGrupo => miembros(app, ui),
        Vista::NombreGrupo => nombre_grupo(app, ui),
        Vista::NuevoContacto => nuevo_contacto(app, ui),
        Vista::NuevaComunidad => nueva_comunidad(app, ui),
        _ => abrir_vista(ui.ctx(), Vista::Lista),
    }
}

// ---------------------------------------------------------------------------
// Contactos
// ---------------------------------------------------------------------------

struct Contacto {
    jid: String,
    nombre: String,
    /// Info./frase de estado o número.
    sub: String,
    /// Letra de sección ("A", "B"… o "#").
    letra: char,
    clave: String,
}

/// Letra de sección de un nombre ("#" si no empieza por letra).
fn letra(nombre: &str) -> char {
    match nombre.chars().next().map(sin_tilde) {
        Some(c) if c.is_alphabetic() => c.to_uppercase().next().unwrap_or('#'),
        _ => '#',
    }
}

/// Contactos (agenda + chats individuales) ordenados alfabéticamente; también devuelve mi jid y mi nombre.
fn contactos(app: &App, filtro: &str) -> (Vec<Contacto>, String, String) {
    let e = app.estado.lock().unwrap();
    let usuario_yo = e.datos.yo.split('@').next().unwrap_or("").split(':').next().unwrap_or("").to_string();
    let yo = if usuario_yo.is_empty() { String::new() } else { format!("{usuario_yo}@s.whatsapp.net") };
    // Solo los contactos guardados en tu agenda (como en WhatsApp Web).
    let mut jids: HashSet<String> = e.lista_contactos().into_iter().collect();
    jids.remove(&yo);
    let f = clave_orden(filtro.trim());
    let f_digitos: String = filtro.chars().filter(|c| c.is_ascii_digit()).collect();
    let mut v: Vec<Contacto> = jids
        .into_iter()
        .filter_map(|j| {
            let nombre = e.nombre_de(&j);
            let numero = crate::estado::formatear_numero(j.split('@').next().unwrap_or(""));
            let clave = clave_orden(&nombre);
            if !f.is_empty() && !clave.contains(&f) && (f_digitos.is_empty() || !j.contains(&f_digitos)) {
                return None;
            }
            let sub = e
                .info_contactos
                .get(&j)
                .map(|i| i.info.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| if nombre == numero { String::new() } else { numero.clone() });
            Some(Contacto { letra: letra(&nombre), jid: j, nombre, sub, clave })
        })
        .collect();
    // Letras primero (A-Z), luego los que no empiezan por letra ("#").
    v.sort_by(|a, b| (a.letra == '#').cmp(&(b.letra == '#')).then(a.clave.cmp(&b.clave)));
    (v, yo, e.datos.mi_nombre.clone())
}

/// Abre (o crea) el chat y vuelve a la lista.
fn abrir(app: &mut App, ctx: &Context, jid: &str) {
    app.estado.lock().unwrap().chat_mut(jid);
    app.abrir_chat(jid);
    guardar(ctx, "nc-busqueda", String::new());
    guardar(ctx, "tel-numero", String::new());
    abrir_vista(ctx, Vista::Lista);
}

/// Fila de contacto: avatar + nombre + subtítulo (y casilla opcional).
fn fila_contacto(app: &mut App, ui: &mut Ui, jid: &str, nombre: &str, sub: &str, marcada: Option<bool>) -> Response {
    let ancho = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(ancho, 72.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    if resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(vec2(10.0, 2.0)), 10.0, HOVER());
    }
    let dx = if let Some(m) = marcada {
        casilla(ui.painter(), pos2(rect.left() + 32.0, rect.center().y), m);
        36.0
    } else {
        0.0
    };
    app.dibujar_avatar(ui, pos2(rect.left() + 47.0 + dx, rect.center().y), 24.5, jid);
    let x = rect.left() + 86.0 + dx;
    let ancho_txt = rect.right() - 30.0 - x;
    if sub.is_empty() {
        pintar_linea(ui, pos2(x, rect.center().y - 11.0), nombre, fuente(16.5), TEXTO(), ancho_txt);
    } else {
        pintar_linea(ui, pos2(x, rect.top() + 14.0), nombre, fuente(16.5), TEXTO(), ancho_txt);
        pintar_linea(ui, pos2(x, rect.top() + 39.0), sub, fuente(14.0), GRIS(), ancho_txt);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Encabezado de letra ("A", "B"…).
fn encabezado_letra(ui: &mut Ui, l: char) {
    let ancho = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(ancho, 44.0), Sense::hover());
    ui.painter().text(pos2(rect.left() + 30.0, rect.center().y + 4.0), Align2::LEFT_CENTER, l.to_string(), fuente(15.0), GRIS());
}

/// Fila de acción con icono negro en círculo verde ("Nuevo grupo", "Nuevo contacto"…).
fn fila_accion(ui: &mut Ui, icono: fn(&egui::Painter, Pos2, f32, Color32), texto: &str) -> Response {
    let ancho = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(ancho, 68.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(vec2(10.0, 2.0)), 10.0, HOVER());
    }
    let c = pos2(rect.left() + 47.0, rect.center().y);
    ui.painter().circle_filled(c, 24.5, VERDE());
    icono(ui.painter(), c, 24.0, Color32::BLACK);
    ui.painter().text(pos2(rect.left() + 86.0, rect.center().y), Align2::LEFT_CENTER, texto, fuente(16.5), TEXTO());
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Campo de texto subrayado (verde con foco).
fn campo_subrayado(ui: &mut Ui, texto: &mut String, pista: &str, id: &str, ancho: f32) -> Response {
    let r = ui.add(
        egui::TextEdit::singleline(texto)
            .id_salt(id)
            .hint_text(egui::RichText::new(pista).color(GRIS()))
            .frame(egui::Frame::NONE)
            .font(fuente(16.0))
            .desired_width(ancho),
    );
    let foco = r.has_focus();
    let y = r.rect.bottom() + 4.0;
    ui.painter().hline(
        r.rect.left()..=(r.rect.left() + ancho),
        y,
        Stroke::new(if foco { 2.0 } else { 1.0 }, if foco { VERDE() } else { GRIS_ICONO() }),
    );
    ui.add_space(14.0);
    r
}

// ---------------------------------------------------------------------------
// "Nuevo chat" (§2.4)
// ---------------------------------------------------------------------------

fn nuevo_chat(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    if cabecera(ui, "Nuevo chat") {
        guardar(&ctx, "nc-busqueda", String::new());
        abrir_vista(&ctx, Vista::Lista);
        return;
    }
    let rt = boton_icono(ui, pos2(r.right() - 32.0, r.top() + 32.0), 18.0, "nc-teclado", |p, c, col| iconos::teclado_numerico(p, c, 22.0, col));
    if rt.on_hover_text("Número de teléfono").clicked() {
        guardar(&ctx, "tel-foco", true);
        abrir_vista(&ctx, Vista::Telefono);
        return;
    }
    let mut q: String = leer(&ctx, "nc-busqueda").unwrap_or_default();
    let busc = Rect::from_min_size(pos2(r.left() + 20.0, r.top() + 66.0), vec2(r.width() - 40.0, 40.0));
    let resp = buscador(ui, busc, &mut q, "Buscar nombre, núm. o @nombre de usuario", "busqueda-nuevo-chat");
    if leer::<bool>(&ctx, "nc-foco").unwrap_or(false) {
        resp.request_focus();
        guardar(&ctx, "nc-foco", false);
    }
    let (lista, yo, mi_nombre) = contactos(app, &q);
    let vacia = q.trim().is_empty();
    let digitos: String = q.chars().filter(|c| c.is_ascii_digit()).collect();

    let cuerpo = Rect::from_min_max(pos2(r.left(), r.top() + 118.0), r.max);
    let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(cuerpo));
    let mut abrir_jid: Option<String> = None;
    let mut ir: Option<Vista> = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut hija, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if vacia {
            if fila_accion(ui, iconos::grupo, "Nuevo grupo").clicked() {
                ir = Some(Vista::NuevoGrupo);
            }
            if fila_accion(ui, iconos::agregar_contacto, "Nuevo contacto").clicked() {
                ir = Some(Vista::NuevoContacto);
            }
            if fila_accion(ui, iconos::comunidades, "Nueva comunidad").clicked() {
                ir = Some(Vista::NuevaComunidad);
            }
            // Fila propia.
            if !yo.is_empty() {
                let numero = format!("+{}", yo.split('@').next().unwrap_or(""));
                let nombre = format!("{} (Tú)", if mi_nombre.is_empty() { numero.as_str() } else { mi_nombre.as_str() });
                if fila_contacto(app, ui, &yo, &nombre, "Envía mensajes a este mismo número.", None).clicked() {
                    abrir_jid = Some(yo.clone());
                }
            }
        }
        if lista.is_empty() && !vacia {
            if digitos.len() >= 8 {
                let jid = format!("{digitos}@s.whatsapp.net");
                if fila_contacto(app, ui, &jid, &format!("+{digitos}"), "Número de teléfono", None).clicked() {
                    abrir_jid = Some(jid);
                }
            } else {
                ui.add_space(40.0);
                let ancho = ui.available_width();
                let t = format!("No se encontraron resultados para “{}”", q.trim());
                let g = ui.painter().layout(t, fuente(14.5), GRIS(), ancho - 60.0);
                let (rect, _) = ui.allocate_exact_size(vec2(ancho, g.size().y), Sense::hover());
                ui.painter().galley(pos2(rect.center().x - g.size().x / 2.0, rect.top()), g, GRIS());
            }
        }
        let mut letra_actual: Option<char> = None;
        for c in &lista {
            if letra_actual != Some(c.letra) {
                letra_actual = Some(c.letra);
                encabezado_letra(ui, c.letra);
            }
            if fila_contacto(app, ui, &c.jid, &c.nombre, &c.sub, None).clicked() {
                abrir_jid = Some(c.jid.clone());
            }
        }
        ui.add_space(12.0);
    });
    guardar(&ctx, "nc-busqueda", q);
    if let Some(v) = ir {
        match v {
            Vista::NuevoGrupo => {
                guardar(&ctx, "grupo-miembros", Vec::<String>::new());
                guardar(&ctx, "grupo-origen", Vista::NuevoChat);
            }
            Vista::NuevoContacto => {
                limpiar_contacto(&ctx);
                guardar(&ctx, "contacto-origen", Vista::NuevoChat);
            }
            _ => {}
        }
        abrir_vista(&ctx, v);
    }
    if let Some(j) = abrir_jid {
        abrir(app, &ctx, &j);
    }
}

// ---------------------------------------------------------------------------
// "Número de teléfono" con teclado (§2.4.1)
// ---------------------------------------------------------------------------

fn telefono(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    if cabecera(ui, "Número de teléfono") {
        guardar(&ctx, "tel-numero", String::new());
        abrir_vista(&ctx, Vista::NuevoChat);
        return;
    }
    let mut numero: String = leer(&ctx, "tel-numero").unwrap_or_default();

    // Campo.
    let campo_rect = Rect::from_min_size(pos2(r.left() + 30.0, r.top() + 84.0), vec2(r.width() - 60.0, 34.0));
    let mut campo = ui.new_child(egui::UiBuilder::new().max_rect(campo_rect));
    let resp = campo_subrayado(&mut campo, &mut numero, "Número de teléfono", "tel-campo", campo_rect.width());
    if leer::<bool>(&ctx, "tel-foco").unwrap_or(false) {
        resp.request_focus();
        guardar(&ctx, "tel-foco", false);
    }
    // Solo dígitos y un "+" inicial.
    let limpio: String = numero.chars().enumerate().filter(|(i, c)| c.is_ascii_digit() || (*i == 0 && *c == '+')).map(|(_, c)| c).collect();
    numero = limpio;
    ui.painter().text(
        pos2(r.left() + 30.0, r.top() + 146.0),
        Align2::LEFT_CENTER,
        "Ingresa un número de teléfono para iniciar un chat",
        fuente(14.0),
        GRIS(),
    );

    // Resultado (cuando el número parece completo).
    let digitos: String = numero.chars().filter(|c| c.is_ascii_digit()).collect();
    let mut abrir_jid = None;
    if digitos.len() >= 8 {
        let jid = format!("{digitos}@s.whatsapp.net");
        let nombre = app.estado.lock().unwrap().nombre_de(&jid);
        let fila = Rect::from_min_size(pos2(r.left(), r.top() + 168.0), vec2(r.width(), 72.0));
        let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(fila));
        let sub = if nombre.starts_with('+') { String::new() } else { format!("+{digitos}") };
        if fila_contacto(app, &mut hija, &jid, &nombre, &sub, None).clicked()
            || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
        {
            abrir_jid = Some(jid);
        }
    }

    // Teclado 3x4.
    const TECLAS: [(&str, &str); 12] = [
        ("1", ""),
        ("2", "ABC"),
        ("3", "DEF"),
        ("4", "GHI"),
        ("5", "JKL"),
        ("6", "MNO"),
        ("7", "PQRS"),
        ("8", "TUV"),
        ("9", "WXYZ"),
        ("+", ""),
        ("0", ""),
        ("⌫", ""),
    ];
    let paso_y = 74.0;
    let y0 = (r.bottom() - 4.0 * paso_y - 10.0).max(r.top() + 250.0);
    let paso_x = ((r.width() - 60.0) / 3.0).min(110.0);
    let x0 = r.center().x - paso_x;
    for (i, (t, letras)) in TECLAS.iter().enumerate() {
        let c = pos2(x0 + (i % 3) as f32 * paso_x, y0 + (i / 3) as f32 * paso_y + paso_y / 2.0);
        let rr = ui.interact(Rect::from_center_size(c, Vec2::splat(62.0)), ui.id().with(("tecla", i)), Sense::click());
        let p = ui.painter();
        p.circle_filled(c, 31.0, if rr.hovered() { CAMPO() } else { HOVER() });
        if *t == "⌫" {
            borrar(p, c, 26.0, TEXTO());
        } else if letras.is_empty() {
            p.text(c, Align2::CENTER_CENTER, *t, fuente(24.0), TEXTO());
        } else {
            p.text(pos2(c.x, c.y - 6.0), Align2::CENTER_CENTER, *t, fuente(24.0), TEXTO());
            p.text(pos2(c.x, c.y + 15.0), Align2::CENTER_CENTER, *letras, fuente(9.5), GRIS());
        }
        if rr.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            match *t {
                "⌫" => {
                    numero.pop();
                }
                "+" => {
                    if numero.is_empty() {
                        numero.push('+');
                    }
                }
                d => numero.push_str(d),
            }
        }
    }
    guardar(&ctx, "tel-numero", numero);
    if let Some(j) = abrir_jid {
        abrir(app, &ctx, &j);
    }
}

/// Icono de borrar (⌫).
fn borrar(p: &egui::Painter, c: Pos2, tam: f32, color: Color32) {
    let s = Stroke::new((tam * 0.07).max(1.4), color);
    let w = tam * 0.42;
    let h = tam * 0.28;
    let pts = vec![
        pos2(c.x - w, c.y),
        pos2(c.x - w * 0.45, c.y - h),
        pos2(c.x + w, c.y - h),
        pos2(c.x + w, c.y + h),
        pos2(c.x - w * 0.45, c.y + h),
    ];
    p.add(egui::Shape::closed_line(pts, s));
    let cx = c.x + w * 0.28;
    let d = h * 0.45;
    p.line_segment([pos2(cx - d, c.y - d), pos2(cx + d, c.y + d)], s);
    p.line_segment([pos2(cx - d, c.y + d), pos2(cx + d, c.y - d)], s);
}

// ---------------------------------------------------------------------------
// "Añade miembros al grupo" (§2.4.2) y nombre del grupo
// ---------------------------------------------------------------------------

fn miembros(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    if cabecera(ui, "Añade miembros al grupo") {
        let origen: Vista = leer(&ctx, "grupo-origen").unwrap_or(Vista::Lista);
        guardar(&ctx, "grupo-miembros", Vec::<String>::new());
        guardar(&ctx, "grupo-busqueda", String::new());
        abrir_vista(&ctx, origen);
        return;
    }
    let mut sel: Vec<String> = leer(&ctx, "grupo-miembros").unwrap_or_default();
    let mut q: String = leer(&ctx, "grupo-busqueda").unwrap_or_default();

    // Chips de seleccionados (envuelven en varias filas).
    let mut x = r.left() + 30.0;
    let mut y = r.top() + 72.0;
    let mut quitar: Option<usize> = None;
    let nombres: Vec<String> = {
        let e = app.estado.lock().unwrap();
        sel.iter().map(|j| e.nombre_de(j)).collect()
    };
    for (i, (jid, nombre)) in sel.iter().zip(nombres.iter()).enumerate() {
        let g = super::una_linea(ui, nombre, fuente(14.0), TEXTO(), 130.0);
        let ancho = 28.0 + 6.0 + g.size().x + 26.0;
        if x + ancho > r.right() - 30.0 && x > r.left() + 30.0 {
            x = r.left() + 30.0;
            y += 34.0;
        }
        let chip = Rect::from_min_size(pos2(x, y), vec2(ancho, 28.0));
        let rc = ui.interact(chip, ui.id().with(("chip-miembro", i)), Sense::click());
        ui.painter().rect_filled(chip, 14.0, if rc.hovered() { HOVER() } else { CAMPO() });
        app.dibujar_avatar(ui, pos2(chip.left() + 14.0, chip.center().y), 14.0, jid);
        let gy = chip.center().y - g.size().y / 2.0;
        ui.painter().galley(pos2(chip.left() + 34.0, gy), g, TEXTO());
        iconos::cerrar(ui.painter(), pos2(chip.right() - 13.0, chip.center().y), 12.0, GRIS_ICONO());
        if rc.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            quitar = Some(i);
        }
        x = chip.right() + 8.0;
    }
    if !sel.is_empty() {
        y += 40.0;
    }
    if let Some(i) = quitar {
        sel.remove(i);
    }

    // Buscador subrayado.
    let campo_rect = Rect::from_min_size(pos2(r.left() + 30.0, y), vec2(r.width() - 60.0, 34.0));
    let mut campo = ui.new_child(egui::UiBuilder::new().max_rect(campo_rect));
    campo_subrayado(&mut campo, &mut q, "Buscar nombre, núm. o @nombre de usuario", "grupo-campo", campo_rect.width());

    // Lista (sin los ya elegidos).
    let (lista, _, _) = contactos(app, &q);
    let elegidos: HashSet<&String> = sel.iter().collect();
    let abajo = if sel.is_empty() { r.bottom() } else { r.bottom() - 80.0 };
    let cuerpo = Rect::from_min_max(pos2(r.left(), y + 48.0), pos2(r.right(), abajo));
    let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(cuerpo));
    let mut agregar: Option<String> = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut hija, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut letra_actual: Option<char> = None;
        let mut hubo = false;
        for c in lista.iter().filter(|c| !elegidos.contains(&c.jid)) {
            hubo = true;
            if letra_actual != Some(c.letra) {
                letra_actual = Some(c.letra);
                encabezado_letra(ui, c.letra);
            }
            if fila_contacto(app, ui, &c.jid, &c.nombre, &c.sub, None).clicked() {
                agregar = Some(c.jid.clone());
            }
        }
        if !hubo {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new("No se encontraron resultados").color(GRIS()).font(fuente(14.5))));
        }
        ui.add_space(12.0);
    });
    if let Some(j) = agregar {
        sel.push(j);
        q.clear();
    }

    // Botón verde ancho "Siguiente".
    let mut siguiente = false;
    if !sel.is_empty() {
        let b = Rect::from_min_size(pos2(r.left() + 20.0, r.bottom() - 64.0), vec2(r.width() - 40.0, 44.0));
        siguiente = pildora(ui, b, "grupo-siguiente", VERDE(), "Siguiente", FONDO(), None).clicked();
    }
    guardar(&ctx, "grupo-miembros", sel);
    guardar(&ctx, "grupo-busqueda", q);
    if siguiente {
        guardar(&ctx, "grupo-nombre", String::new());
        abrir_vista(&ctx, Vista::NombreGrupo);
    }
}

fn nombre_grupo(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    if cabecera(ui, "Nuevo grupo") {
        abrir_vista(&ctx, Vista::NuevoGrupo);
        return;
    }
    let mut nombre: String = leer(&ctx, "grupo-nombre").unwrap_or_default();
    let sel: Vec<String> = leer(&ctx, "grupo-miembros").unwrap_or_default();

    // Ícono del grupo (marcador).
    let c = pos2(r.center().x, r.top() + 64.0 + 120.0);
    let ri = ui.interact(Rect::from_center_size(c, Vec2::splat(200.0)), ui.id().with("icono-grupo"), Sense::click());
    ui.painter().circle_filled(c, 100.0, if ri.hovered() { CAMPO() } else { HOVER() });
    iconos::camara(ui.painter(), pos2(c.x, c.y - 14.0), 34.0, GRIS_ICONO());
    ui.painter().text(pos2(c.x, c.y + 22.0), Align2::CENTER_CENTER, "AÑADIR ÍCONO DEL GRUPO", fuente(11.5), GRIS());
    if ri.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        aviso(app, "Cambiar el ícono del grupo todavía no está disponible en este cliente");
    }

    // Asunto.
    let campo_rect = Rect::from_min_size(pos2(r.left() + 30.0, c.y + 130.0), vec2(r.width() - 60.0, 34.0));
    let mut campo = ui.new_child(egui::UiBuilder::new().max_rect(campo_rect));
    let resp = campo_subrayado(&mut campo, &mut nombre, "Asunto del grupo (opcional)", "grupo-asunto", campo_rect.width());
    let n = sel.len();
    let t = if n == 1 { "1 miembro".to_string() } else { format!("{n} miembros") };
    ui.painter().text(pos2(r.left() + 30.0, campo_rect.bottom() + 24.0), Align2::LEFT_CENTER, t, fuente(13.5), GRIS());

    let crear = boton_ok(ui, pos2(r.center().x, r.bottom() - 60.0), "crear-grupo").on_hover_text("Crear grupo").clicked()
        || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
    if crear {
        if sel.is_empty() {
            abrir_vista(&ctx, Vista::NuevoGrupo);
        } else if !app.conectado() {
            aviso(app, "No hay conexión. Vuelve a intentarlo cuando WhatsApp esté conectado.");
        } else {
            let asunto = if nombre.trim().is_empty() {
                let e = app.estado.lock().unwrap();
                sel.iter().take(3).map(|j| e.nombre_de(j)).collect::<Vec<_>>().join(", ")
            } else {
                nombre.trim().to_string()
            };
            app.enviar(Comando::CrearGrupo { nombre: asunto, participantes: sel.clone() });
            aviso(app, "Creando el grupo…");
            guardar(&ctx, "grupo-miembros", Vec::<String>::new());
            guardar(&ctx, "grupo-busqueda", String::new());
            nombre.clear();
            abrir_vista(&ctx, Vista::Lista);
        }
    }
    guardar(&ctx, "grupo-nombre", nombre);
}

// ---------------------------------------------------------------------------
// "Nuevo contacto" (§2.4.3)
// ---------------------------------------------------------------------------

fn limpiar_contacto(ctx: &Context) {
    for k in ["contacto-nombre", "contacto-apellido", "contacto-pais", "contacto-telefono", "contacto-usuario"] {
        guardar(ctx, k, String::new());
    }
    guardar(ctx, "contacto-con-telefono", false);
    guardar(ctx, "contacto-con-usuario", false);
    guardar(ctx, "contacto-sincronizar", true);
}

fn nuevo_contacto(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    let origen: Vista = leer(&ctx, "contacto-origen").unwrap_or(Vista::NuevoChat);
    if cabecera(ui, "Nuevo contacto") {
        limpiar_contacto(&ctx);
        abrir_vista(&ctx, origen);
        return;
    }
    let mut nombre: String = leer(&ctx, "contacto-nombre").unwrap_or_default();
    let mut apellido: String = leer(&ctx, "contacto-apellido").unwrap_or_default();
    let mut pais: String = leer(&ctx, "contacto-pais").unwrap_or_default();
    let mut tel: String = leer(&ctx, "contacto-telefono").unwrap_or_default();
    let mut usuario: String = leer(&ctx, "contacto-usuario").unwrap_or_default();
    let mut con_tel: bool = leer(&ctx, "contacto-con-telefono").unwrap_or(false);
    let mut con_usuario: bool = leer(&ctx, "contacto-con-usuario").unwrap_or(false);
    let mut sincronizar: bool = leer(&ctx, "contacto-sincronizar").unwrap_or(true);

    let cuerpo = Rect::from_min_max(pos2(r.left(), r.top() + 72.0), pos2(r.right(), r.bottom() - 90.0));
    let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(cuerpo));
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut hija, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
        let ancho = ui.available_width();
        let x_campo = 80.0;
        let ancho_campo = ancho - x_campo - 30.0;
        // Nombre (con icono de persona).
        ui.add_space(10.0);
        let fila = |ui: &mut Ui, f: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                ui.add_space(x_campo);
                ui.vertical(|ui| f(ui));
            });
        };
        let y_nombre = ui.cursor().top();
        iconos::persona(ui.painter(), pos2(ui.max_rect().left() + 42.0, y_nombre + 14.0), 26.0, GRIS_ICONO());
        fila(ui, &mut |ui| {
            campo_subrayado(ui, &mut nombre, "Nombre", "contacto-c-nombre", ancho_campo);
        });
        fila(ui, &mut |ui| {
            campo_subrayado(ui, &mut apellido, "Apellido", "contacto-c-apellido", ancho_campo);
        });
        ui.add_space(8.0);

        // Teléfono.
        if con_tel {
            let y_tel = ui.cursor().top();
            iconos::llamada(ui.painter(), pos2(ui.max_rect().left() + 42.0, y_tel + 14.0), 22.0, GRIS_ICONO());
            fila(ui, &mut |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        campo_subrayado(ui, &mut pais, "País (+57)", "contacto-c-pais", 90.0);
                    });
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        campo_subrayado(ui, &mut tel, "Teléfono", "contacto-c-telefono", (ancho_campo - 110.0).max(80.0));
                    });
                });
            });
            // Interruptor "Sincronizar contacto con el teléfono".
            let (rect, resp) = ui.allocate_exact_size(vec2(ancho, 62.0), Sense::click());
            let g = super::una_linea(ui, "Sincronizar contacto con el teléfono", fuente(15.0), TEXTO(), rect.width() - x_campo - 70.0);
            ui.painter().galley(pos2(rect.left() + x_campo, rect.top() + 18.0 - g.size().y / 2.0), g, TEXTO());
            let g = ui.painter().layout(
                "Se añadirá este contacto a la libreta de contactos de tu teléfono.".into(),
                fuente(13.0),
                GRIS(),
                ancho_campo - 60.0,
            );
            ui.painter().galley(pos2(rect.left() + x_campo, rect.top() + 30.0), g, GRIS());
            let sw = interruptor(ui, pos2(rect.right() - 50.0, rect.top() + 26.0), sincronizar, "sw-sincronizar");
            if resp.clicked() || sw.clicked() {
                sincronizar = !sincronizar;
            }
            ui.add_space(6.0);
        } else {
            let (rect, _) = ui.allocate_exact_size(vec2(ancho, 52.0), Sense::hover());
            let b = Rect::from_min_size(pos2(rect.left() + x_campo, rect.top() + 6.0), vec2(250.0, 40.0));
            if pildora(ui, b, "contacto-add-tel", FONDO(), "Añadir número de teléfono", VERDE(), Some(VERDE())).clicked() {
                con_tel = true;
            }
        }

        // Nombre de usuario.
        if con_usuario {
            fila(ui, &mut |ui| {
                campo_subrayado(ui, &mut usuario, "@nombre de usuario", "contacto-c-usuario", ancho_campo);
            });
        } else {
            let (rect, _) = ui.allocate_exact_size(vec2(ancho, 52.0), Sense::hover());
            let b = Rect::from_min_size(pos2(rect.left() + x_campo, rect.top() + 6.0), vec2(250.0, 40.0));
            if pildora(ui, b, "contacto-add-usuario", FONDO(), "Añadir nombre de usuario", VERDE(), Some(VERDE())).clicked() {
                con_usuario = true;
            }
        }
    });

    // Guardar contacto.
    let guardar_pulsado = boton_ok(ui, pos2(r.center().x, r.bottom() - 50.0), "guardar-contacto").on_hover_text("Guardar contacto").clicked();
    if guardar_pulsado {
        let digitos: String = pais.chars().chain(tel.chars()).filter(|c| c.is_ascii_digit()).collect();
        let completo = format!("{} {}", nombre.trim(), apellido.trim()).trim().to_string();
        if completo.is_empty() {
            aviso(app, "Escribe un nombre para el contacto");
        } else if digitos.len() < 8 {
            if con_usuario && !usuario.trim().is_empty() {
                aviso(app, "Añadir contactos por nombre de usuario todavía no está disponible en este cliente");
            } else {
                aviso(app, "Escribe el número de teléfono con el código de país");
            }
        } else {
            let jid = format!("{digitos}@s.whatsapp.net");
            {
                let mut e = app.estado.lock().unwrap();
                e.poner_nombre(&jid, &completo, true);
                if let Some(c) = e.datos.chats.get_mut(&jid) {
                    c.nombre = Some(completo.clone());
                }
                e.sucio = true;
            }
            // No hay API para añadir contactos a la agenda del teléfono desde un dispositivo vinculado.
            aviso(
                app,
                if sincronizar {
                    "Contacto guardado en este equipo. No se puede añadir a la libreta del teléfono desde aquí."
                } else {
                    "Contacto guardado en este equipo"
                },
            );
            limpiar_contacto(&ctx);
            abrir_vista(&ctx, origen);
            return;
        }
    }
    guardar(&ctx, "contacto-nombre", nombre);
    guardar(&ctx, "contacto-apellido", apellido);
    guardar(&ctx, "contacto-pais", pais);
    guardar(&ctx, "contacto-telefono", tel);
    guardar(&ctx, "contacto-usuario", usuario);
    guardar(&ctx, "contacto-con-telefono", con_tel);
    guardar(&ctx, "contacto-con-usuario", con_usuario);
    guardar(&ctx, "contacto-sincronizar", sincronizar);
}

// ---------------------------------------------------------------------------
// "Nueva comunidad" (§2.4.4)
// ---------------------------------------------------------------------------

fn nueva_comunidad(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    if cabecera(ui, "Nueva comunidad") {
        abrir_vista(&ctx, Vista::NuevoChat);
        return;
    }
    let cuerpo = Rect::from_min_max(pos2(r.left(), r.top() + 64.0), r.max);
    let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(cuerpo));
    let mut empezar = false;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut hija, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let ancho = ui.available_width();
        // Ilustración.
        let (rect, _) = ui.allocate_exact_size(vec2(ancho, 200.0), Sense::hover());
        let c = rect.center();
        ui.painter().circle_filled(c, 72.0, CHIP_SEL());
        ui.painter().rect_filled(Rect::from_center_size(c, vec2(96.0, 96.0)), 24.0, Color32::from_rgb(0x10, 0x5c, 0x45));
        iconos::comunidades(ui.painter(), c, 58.0, VERDE());

        let centrado = |ui: &mut Ui, t: &str, f: egui::FontId, col: Color32| {
            let g = ui.painter().layout(t.to_string(), f, col, ancho - 70.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ancho, g.size().y + 8.0), Sense::hover());
            ui.painter().galley(pos2(rect.center().x - g.size().x / 2.0, rect.top()), g, col);
        };
        centrado(ui, "Crea una comunidad", negrita(20.0), TEXTO());
        ui.add_space(6.0);
        centrado(
            ui,
            "Reúne a los miembros del vecindario, la escuela y mucho más en un solo lugar. Crea grupos en función de temas \
             para los miembros y envíales fácilmente avisos de los administradores.",
            fuente(14.0),
            GRIS(),
        );
        ui.add_space(8.0);
        let g = ui.painter().layout_no_wrap("Ver ejemplos de comunidades".into(), fuente(14.5), VERDE());
        let (rect, _) = ui.allocate_exact_size(vec2(ancho, g.size().y + 22.0), Sense::hover());
        let r_txt = Rect::from_center_size(pos2(rect.center().x, rect.top() + g.size().y / 2.0), g.size());
        ui.painter().galley(r_txt.min, g, VERDE());
        if ui.interact(r_txt, ui.id().with("ejemplos-comunidades"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            let _ = open::that_detached("https://www.whatsapp.com/communities/learning");
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ancho, 48.0), Sense::hover());
        let b = Rect::from_center_size(rect.center(), vec2(160.0, 40.0));
        if pildora(ui, b, "comunidad-empezar", VERDE(), "Empezar", FONDO(), None).clicked() {
            empezar = true;
        }
        ui.painter().hline((rect.left() + 30.0)..=(rect.right() - 30.0), rect.bottom() + 20.0, Stroke::new(1.0, DIVISOR()));
    });
    if empezar {
        aviso(app, "Crear comunidades todavía no está disponible en este cliente");
    }
}
