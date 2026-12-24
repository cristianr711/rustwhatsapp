//! Diálogos de grupos: añadir miembros, editar asunto o descripción, enlace de invitación, acciones
//! sobre un miembro y elegir cuánto tiempo se fija un mensaje.

use std::sync::Mutex;

use egui::{Align2, Color32, RichText, ScrollArea, Sense, pos2, vec2};

use super::adjuntar::{boton_plano, boton_verde, campo, ventana};
use super::chats::{casilla, clave_orden};
use super::{App, GRIS, HOVER, ROJO, TEXTO, fuente, negrita, pintar_linea};
use crate::conexion::Comando;
use crate::grupos::{Cambio, DURACIONES};

#[derive(Clone, Debug)]
enum Dialogo {
    Anadir { grupo: String, busqueda: String, sel: Vec<String> },
    Texto { grupo: String, asunto: bool, texto: String },
    Enlace { grupo: String },
    Miembro { grupo: String, jid: String, nombre: String, es_admin: bool, soy_admin: bool },
    Comunidad { nombre: String, descripcion: String },
    Fijar { chat: String, id: String, autor: String, de_mi: bool, dias: usize },
}

static DIALOGO: Mutex<Option<Dialogo>> = Mutex::new(None);

fn abrir(d: Dialogo) {
    *DIALOGO.lock().unwrap_or_else(|e| e.into_inner()) = Some(d);
}

pub fn anadir_miembros(grupo: &str) {
    abrir(Dialogo::Anadir { grupo: grupo.into(), busqueda: String::new(), sel: Vec::new() });
}

pub fn editar_texto(grupo: &str, asunto: bool, texto: &str) {
    abrir(Dialogo::Texto { grupo: grupo.into(), asunto, texto: texto.into() });
}

pub fn enlace(app: &App, grupo: &str) {
    if !app.estado.lock().unwrap().enlaces_grupo.contains_key(grupo) {
        app.enviar(Comando::Grupo { jid: grupo.into(), cambio: Cambio::Enlace(false) });
    }
    abrir(Dialogo::Enlace { grupo: grupo.into() });
}

pub fn miembro(app: &App, grupo: &str, jid: &str, nombre: &str) {
    let e = app.estado.lock().unwrap();
    let Some(g) = e.info_grupos.get(grupo) else { return };
    let admin = |j: &str| g.participantes.iter().any(|(x, a)| *a && super::info_chat::mismo_usuario(x, j));
    abrir(Dialogo::Miembro { grupo: grupo.into(), jid: jid.into(), nombre: nombre.into(), es_admin: admin(jid), soy_admin: admin(&e.datos.yo) });
}

pub fn nueva_comunidad() {
    abrir(Dialogo::Comunidad { nombre: String::new(), descripcion: String::new() });
}

pub fn fijar(chat: &str, m: &crate::estado::Mensaje) {
    abrir(Dialogo::Fijar { chat: chat.into(), id: m.id.clone(), autor: m.autor_jid.clone(), de_mi: m.de_mi, dias: 1 });
}

/// Dibuja el diálogo abierto, si hay alguno.
pub fn dibujar(app: &mut App, ctx: &egui::Context) {
    let actual = DIALOGO.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(mut d) = actual else { return };
    let mut cerrar = super::capas::esc(ctx, super::capas::DIALOGO);
    match &mut d {
        Dialogo::Anadir { grupo, busqueda, sel } => cerrar |= dialogo_anadir(app, ctx, grupo, busqueda, sel),
        Dialogo::Texto { grupo, asunto, texto } => {
            let mut guardar = false;
            cerrar |= ventana(ctx, "grupo-texto", 460.0, |ui| {
                ui.label(RichText::new(if *asunto { "Asunto del grupo" } else { "Descripción del grupo" }).font(negrita(18.0)).color(TEXTO()));
                let r = if *asunto {
                    campo(ui, texto, "Escribe el asunto")
                } else {
                    ui.add(egui::TextEdit::multiline(texto).hint_text("Escribe una descripción").font(fuente(15.0)).desired_rows(4).desired_width(f32::INFINITY))
                };
                if !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                let n = texto.chars().count();
                let max = if *asunto { 100 } else { 2048 };
                let vale = n <= max && (!*asunto || !texto.trim().is_empty());
                guardar |= *asunto && vale && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    guardar |= boton_verde(ui, "Guardar", vale);
                    cerrar |= boton_plano(ui, "Cancelar").clicked();
                    ui.label(RichText::new(format!("{n}/{max}")).font(fuente(12.0)).color(if n > max { ROJO() } else { GRIS() }));
                });
            });
            if guardar {
                let t = texto.trim().to_string();
                app.enviar(Comando::Grupo { jid: grupo.clone(), cambio: if *asunto { Cambio::Asunto(t) } else { Cambio::Descripcion(t) } });
                cerrar = true;
            }
        }
        Dialogo::Enlace { grupo } => {
            let enlace = app.estado.lock().unwrap().enlaces_grupo.get(grupo).cloned();
            cerrar |= ventana(ctx, "grupo-enlace", 480.0, |ui| {
                ui.label(RichText::new("Enlace de invitación al grupo").font(negrita(18.0)).color(TEXTO()));
                ui.label(RichText::new("Cualquier persona con WhatsApp puede usar este enlace para unirse al grupo. Compártelo solo con personas de confianza.").font(fuente(13.5)).color(GRIS()));
                match &enlace {
                    Some(l) => {
                        ui.add(egui::Label::new(RichText::new(l).font(fuente(14.5)).color(super::AZUL_VISTO())).selectable(true));
                        ui.horizontal(|ui| {
                            if boton_verde(ui, "Copiar enlace", true) {
                                ui.ctx().copy_text(l.clone());
                                app.estado.lock().unwrap().aviso = Some("Enlace copiado".into());
                                cerrar = true;
                            }
                            if boton_plano(ui, "Restablecer enlace").on_hover_text("El enlace actual dejará de funcionar").clicked() {
                                app.enviar(Comando::Grupo { jid: grupo.clone(), cambio: Cambio::Enlace(true) });
                            }
                            cerrar |= boton_plano(ui, "Cerrar").clicked();
                        });
                    }
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Pidiendo el enlace…").color(GRIS()));
                        });
                        cerrar |= boton_plano(ui, "Cerrar").clicked();
                    }
                }
            });
        }
        Dialogo::Miembro { grupo, jid, nombre, es_admin, soy_admin } => {
            let mut cambio = None;
            cerrar |= ventana(ctx, "grupo-miembro", 380.0, |ui| {
                ui.label(RichText::new(nombre.as_str()).font(negrita(17.0)).color(TEXTO()));
                let opcion = |ui: &mut egui::Ui, t: &str, color: Color32| ui.add(egui::Button::new(RichText::new(t).font(fuente(15.0)).color(color)).min_size(vec2(ui.available_width(), 38.0))).clicked();
                if opcion(ui, "Enviar mensaje", TEXTO()) {
                    app.estado.lock().unwrap().chat_mut(jid);
                    app.seccion = super::Seccion::Chats;
                    app.abrir_chat(jid);
                    cerrar = true;
                }
                if *soy_admin {
                    if opcion(ui, if *es_admin { "Descartar como admin. del grupo" } else { "Designar como admin. del grupo" }, TEXTO()) {
                        cambio = Some(Cambio::Admin(vec![jid.clone()], !*es_admin));
                    }
                    if opcion(ui, "Eliminar del grupo", ROJO()) {
                        cambio = Some(Cambio::Quitar(vec![jid.clone()]));
                    }
                }
            });
            if let Some(c) = cambio {
                app.enviar(Comando::Grupo { jid: grupo.clone(), cambio: c });
                cerrar = true;
            }
        }
        Dialogo::Comunidad { nombre, descripcion } => {
            let mut crear = false;
            cerrar |= ventana(ctx, "comunidad-nueva", 460.0, |ui| {
                ui.label(RichText::new("Nueva comunidad").font(negrita(18.0)).color(TEXTO()));
                ui.label(RichText::new("Se crea con un grupo de avisos y un chat general. Luego puedes añadir más grupos.").font(fuente(13.5)).color(GRIS()));
                campo(ui, nombre, "Nombre de la comunidad");
                ui.add(egui::TextEdit::multiline(descripcion).hint_text("Descripción (opcional)").font(fuente(15.0)).desired_rows(3).desired_width(f32::INFINITY));
                ui.horizontal(|ui| {
                    let n = nombre.trim().chars().count();
                    crear = boton_verde(ui, "Crear", (1..=100).contains(&n));
                    cerrar |= boton_plano(ui, "Cancelar").clicked();
                });
            });
            if crear {
                app.enviar(Comando::CrearComunidad { nombre: nombre.trim().into(), descripcion: descripcion.trim().into() });
                super::chats::abrir_vista(ctx, super::chats::Vista::Lista);
                cerrar = true;
            }
        }
        Dialogo::Fijar { chat, id, autor, de_mi, dias } => {
            let mut fijar = false;
            cerrar |= ventana(ctx, "fijar-mensaje", 420.0, |ui| {
                ui.label(RichText::new("Elige por cuánto tiempo se fijará").font(negrita(17.0)).color(TEXTO()));
                ui.label(RichText::new("Puedes desfijarlo en cualquier momento. Lo verán todas las personas del chat.").font(fuente(13.5)).color(GRIS()));
                for (i, (t, _)) in DURACIONES.iter().enumerate() {
                    ui.radio_value(dias, i, RichText::new(*t).font(fuente(15.0)));
                }
                ui.horizontal(|ui| {
                    fijar = boton_verde(ui, "Fijar", true);
                    cerrar |= boton_plano(ui, "Cancelar").clicked();
                });
            });
            if fijar {
                app.enviar(Comando::FijarMensaje { chat: chat.clone(), id: id.clone(), autor_jid: autor.clone(), de_mi: *de_mi, segundos: DURACIONES[*dias].1 });
                cerrar = true;
            }
        }
    }
    *DIALOGO.lock().unwrap_or_else(|e| e.into_inner()) = (!cerrar).then_some(d);
}

/// Lista de contactos que no están en el grupo, con casillas.
fn dialogo_anadir(app: &mut App, ctx: &egui::Context, grupo: &str, busqueda: &mut String, sel: &mut Vec<String>) -> bool {
    let q = super::sin_tildes(busqueda.trim());
    let mut contactos: Vec<(String, String)> = {
        let e = app.estado.lock().unwrap();
        let dentro: Vec<&String> = e.info_grupos.get(grupo).map(|g| g.participantes.iter().map(|(j, _)| j).collect()).unwrap_or_default();
        e.lista_contactos()
            .into_iter()
            .filter(|j| *j != e.datos.yo && !dentro.contains(&j))
            .map(|j| (e.nombre_de(&j), j))
            .filter(|(n, j)| q.is_empty() || super::sin_tildes(n).contains(&q) || j.contains(&q))
            .collect()
    };
    contactos.sort_by_cached_key(|c| clave_orden(&c.0));
    let mut cerrar = false;
    let mut anadir = false;
    let fuera = ventana(ctx, "grupo-anadir", 440.0, |ui| {
        ui.label(RichText::new("Añadir miembros").font(negrita(18.0)).color(TEXTO()));
        campo(ui, busqueda, "Buscar por nombre o número");
        let alto = (ctx.content_rect().height() - 260.0).clamp(160.0, 420.0);
        ui.allocate_ui(vec2(ui.available_width(), alto), |ui| {
            ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 50.0, contactos.len(), |ui, filas| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (nombre, jid) in &contactos[filas] {
                    let (_, r) = ui.allocate_space(vec2(ui.available_width(), 50.0));
                    let resp = ui.interact(r, ui.id().with(("anadir", jid)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 8.0, HOVER());
                    }
                    let marcado = sel.contains(jid);
                    casilla(ui.painter(), pos2(r.left() + 16.0, r.center().y), marcado);
                    app.dibujar_avatar(ui, pos2(r.left() + 52.0, r.center().y), 18.0, jid);
                    pintar_linea(ui, pos2(r.left() + 80.0, r.center().y - 10.0), nombre, fuente(15.0), TEXTO(), r.width() - 90.0);
                    if resp.clicked() {
                        if marcado { sel.retain(|x| x != jid) } else { sel.push(jid.clone()) }
                    }
                }
            });
            if contactos.is_empty() {
                ui.painter().text(ui.max_rect().center(), Align2::CENTER_CENTER, "No hay contactos para añadir", fuente(14.0), GRIS());
            }
        });
        ui.horizontal(|ui| {
            let t = if sel.is_empty() { "Añadir".to_string() } else { format!("Añadir ({})", sel.len()) };
            anadir = boton_verde(ui, &t, !sel.is_empty());
            cerrar = boton_plano(ui, "Cancelar").clicked();
        });
    });
    if anadir {
        app.enviar(Comando::Grupo { jid: grupo.into(), cambio: Cambio::Anadir(std::mem::take(sel)) });
        cerrar = true;
    }
    cerrar || fuera
}
