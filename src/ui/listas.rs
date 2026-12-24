//! Ventanitas de las listas de chats: crear, editar, borrar y elegir en cuáles está un chat.

use std::collections::BTreeSet;
use std::sync::Mutex;

use egui::{Align2, RichText, ScrollArea, Sense, pos2, vec2};

use super::adjuntar::{boton_plano, boton_verde, campo, ventana};
use super::chats::{casilla, guardar, leer};
use super::{App, GRIS, HOVER, ROJO, TEXTO, capas, fuente, negrita, pintar_linea};
use crate::conexion::Comando;
use crate::listas::{Accion, visibles};

/// Largo máximo del nombre de una lista en WhatsApp.
const LARGO: usize = 100;

#[derive(Clone, Debug)]
enum Dialogo {
    Editar { id: String, nombre: String, busqueda: String, sel: BTreeSet<String>, borrar: bool },
    Elegir { chat: String },
}

static DIALOGO: Mutex<Option<Dialogo>> = Mutex::new(None);

fn abrir(d: Dialogo) {
    *DIALOGO.lock().unwrap_or_else(|e| e.into_inner()) = Some(d);
}

/// "Nueva lista", con esos chats ya marcados.
pub fn nueva(chats: &[String]) {
    abrir(Dialogo::Editar { id: String::new(), nombre: String::new(), busqueda: String::new(), sel: chats.iter().cloned().collect(), borrar: false });
}

pub fn editar(app: &App, id: &str) {
    let e = app.estado.lock().unwrap();
    if let Some(l) = e.datos.listas.iter().find(|l| l.id == id) {
        abrir(Dialogo::Editar { id: id.into(), nombre: l.nombre.clone(), busqueda: String::new(), sel: l.chats.clone(), borrar: false });
    }
}

/// "Añadir a la lista": elegir en qué listas está un chat.
pub fn elegir(chat: &str) {
    abrir(Dialogo::Elegir { chat: chat.into() });
}

/// Lista elegida como filtro en el panel izquierdo (vacío = ninguna).
pub fn activa(ctx: &egui::Context) -> String {
    leer(ctx, "filtro-lista").unwrap_or_default()
}

pub fn activar(ctx: &egui::Context, id: &str) {
    guardar(ctx, "filtro-lista", id.to_string());
}

/// (id, nombre, ¿está este chat?) de cada lista, para los menús.
pub fn de_chat(app: &App, chat: &str) -> Vec<(String, String, bool)> {
    let e = app.estado.lock().unwrap();
    visibles(&e).map(|l| (l.id.clone(), l.nombre.clone(), l.chats.contains(chat))).collect()
}

pub fn alternar(app: &App, id: &str, chat: &str, dentro: bool) {
    app.enviar(Comando::Lista(Accion::Miembro { id: id.into(), chat: chat.into(), dentro }));
}

/// Dibuja la ventanita abierta, si hay alguna.
pub fn dibujar(app: &mut App, ctx: &egui::Context) {
    let actual = DIALOGO.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(mut d) = actual else { return };
    let mut cerrar = capas::esc(ctx, capas::DIALOGO);
    let mut otra = None;
    match &mut d {
        Dialogo::Editar { id, nombre, busqueda, sel, borrar } => cerrar |= editor(app, ctx, id, nombre, busqueda, sel, borrar),
        Dialogo::Elegir { chat } => cerrar |= elegir_listas(app, ctx, chat, &mut otra),
    }
    *DIALOGO.lock().unwrap_or_else(|e| e.into_inner()) = match (otra, cerrar) {
        (Some(o), _) => Some(o),
        (None, true) => None,
        (None, false) => Some(d),
    };
}

fn fila(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, alto: f32) -> (egui::Rect, egui::Response) {
    let (_, r) = ui.allocate_space(vec2(ui.available_width(), alto));
    let resp = ui.interact(r, ui.id().with(id), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().rect_filled(r, 8.0, HOVER());
    }
    (r, resp)
}

fn editor(app: &mut App, ctx: &egui::Context, id: &str, nombre: &mut String, busqueda: &mut String, sel: &mut BTreeSet<String>, borrar: &mut bool) -> bool {
    let q = super::sin_tildes(busqueda.trim());
    // Los más recientes primero; al editar, los que ya están arriba del todo.
    let mut chats: Vec<(String, String)> = {
        let e = app.estado.lock().unwrap();
        e.chats_ordenados().iter().map(|c| (c.id.clone(), e.nombre_de(&c.id))).filter(|(j, n)| q.is_empty() || super::sin_tildes(n).contains(&q) || j.contains(&q)).collect()
    };
    if !id.is_empty() {
        let e = app.estado.lock().unwrap();
        let dentro = e.datos.listas.iter().find(|l| l.id == id).map(|l| l.chats.clone()).unwrap_or_default();
        chats.sort_by_key(|(j, _)| !dentro.contains(j));
    }
    let nueva = id.is_empty();
    let mut cerrar = false;
    let mut guardar_ya = false;
    let mut borrar_ya = false;
    let fuera = ventana(ctx, "lista-editar", 440.0, |ui| {
        ui.label(RichText::new(if nueva { "Nueva lista" } else { "Editar lista" }).font(negrita(18.0)).color(TEXTO()));
        let r = campo(ui, nombre, "Nombre de la lista (Familia, Trabajo…)");
        let foco = egui::Id::new("lista-foco");
        if nueva && !ui.data(|x| x.get_temp::<bool>(foco)).unwrap_or(false) {
            r.request_focus();
            ui.data_mut(|x| x.insert_temp(foco, true));
        }
        if nombre.chars().count() > LARGO {
            *nombre = nombre.chars().take(LARGO).collect();
        }
        campo(ui, busqueda, "Buscar un chat");
        let alto = (ctx.content_rect().height() - 330.0).clamp(140.0, 400.0);
        ui.allocate_ui(vec2(ui.available_width(), alto), |ui| {
            ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 50.0, chats.len(), |ui, filas| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (jid, n) in &chats[filas] {
                    let (r, resp) = fila(ui, ("lista-chat", jid), 50.0);
                    let marcado = sel.contains(jid);
                    casilla(ui.painter(), pos2(r.left() + 16.0, r.center().y), marcado);
                    app.dibujar_avatar(ui, pos2(r.left() + 52.0, r.center().y), 18.0, jid);
                    pintar_linea(ui, pos2(r.left() + 80.0, r.center().y - 10.0), n, fuente(15.0), TEXTO(), r.width() - 90.0);
                    if resp.clicked() && !sel.remove(jid) {
                        sel.insert(jid.clone());
                    }
                }
            });
            if chats.is_empty() {
                ui.painter().text(ui.max_rect().center(), Align2::CENTER_CENTER, "No se encontraron chats", fuente(14.0), GRIS());
            }
        });
        if *borrar {
            ui.label(RichText::new("¿Eliminar la lista? Los chats no se borran.").font(fuente(14.0)).color(GRIS()));
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new("Eliminar").font(negrita(14.5)).color(egui::Color32::BLACK)).fill(ROJO()).corner_radius(18).min_size(vec2(100.0, 34.0))).clicked() {
                    borrar_ya = true;
                }
                if boton_plano(ui, "No").clicked() {
                    *borrar = false;
                }
            });
            return;
        }
        ui.horizontal(|ui| {
            let t = if sel.is_empty() { "Guardar".to_string() } else { format!("Guardar ({})", sel.len()) };
            guardar_ya = boton_verde(ui, &t, !nombre.trim().is_empty() && !sel.is_empty());
            cerrar = boton_plano(ui, "Cancelar").clicked();
            if !nueva && boton_plano(ui, "Eliminar lista").clicked() {
                *borrar = true;
            }
        });
    });
    if guardar_ya {
        app.enviar(Comando::Lista(Accion::Guardar { id: id.into(), nombre: nombre.clone(), chats: sel.clone() }));
    }
    if borrar_ya {
        app.enviar(Comando::Lista(Accion::Borrar { id: id.into() }));
        activar(ctx, "");
    }
    let fin = cerrar || fuera || guardar_ya || borrar_ya;
    if fin {
        ctx.data_mut(|x| x.remove::<bool>(egui::Id::new("lista-foco")));
    }
    fin
}

fn elegir_listas(app: &mut App, ctx: &egui::Context, chat: &str, otra: &mut Option<Dialogo>) -> bool {
    let favorito = app.estado.lock().unwrap().datos.chats.get(chat).is_some_and(|c| c.favorito);
    let listas = de_chat(app, chat);
    let mut cerrar = false;
    let mut cambiar_fav = false;
    let mut cambios = Vec::new();
    let fuera = ventana(ctx, "lista-elegir", 380.0, |ui| {
        ui.label(RichText::new("Añadir a la lista").font(negrita(18.0)).color(TEXTO()));
        let alto = (ctx.content_rect().height() - 240.0).clamp(100.0, 360.0);
        ScrollArea::vertical().max_height(alto).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let (r, resp) = fila(ui, "lista-fav", 44.0);
            casilla(ui.painter(), pos2(r.left() + 16.0, r.center().y), favorito);
            ui.painter().text(pos2(r.left() + 44.0, r.center().y), Align2::LEFT_CENTER, "Favoritos", fuente(15.0), TEXTO());
            cambiar_fav = resp.clicked();
            for (id, nombre, dentro) in &listas {
                let (r, resp) = fila(ui, ("lista-una", id), 44.0);
                casilla(ui.painter(), pos2(r.left() + 16.0, r.center().y), *dentro);
                pintar_linea(ui, pos2(r.left() + 44.0, r.center().y - 10.0), nombre, fuente(15.0), TEXTO(), r.width() - 54.0);
                if resp.clicked() {
                    cambios.push((id.clone(), !dentro));
                }
            }
        });
        ui.horizontal(|ui| {
            if boton_verde(ui, "Listo", true) {
                cerrar = true;
            }
            if boton_plano(ui, "Nueva lista").clicked() {
                *otra = Some(Dialogo::Editar { id: String::new(), nombre: String::new(), busqueda: String::new(), sel: BTreeSet::from([chat.to_string()]), borrar: false });
            }
        });
    });
    if cambiar_fav {
        super::chats::poner_favorito(app, chat, !favorito);
    }
    for (id, dentro) in cambios {
        alternar(app, &id, chat, dentro);
    }
    cerrar || fuera
}
