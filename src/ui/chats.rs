//! Panel izquierdo de la sección Chats, como WhatsApp Web (inventario §2, §11 y §12):
//! lista de chats con filtros, menú ⋮, desplegable "Más listas", modo selección, vista Archivados,
//! chats restringidos, "Mensajes destacados", "Bloqueo de aplicación", menú de fila y diálogos de
//! confirmación. Los paneles de "Nuevo chat" viven en `nuevo_chat.rs`.
//!
//! El estado extra de la interfaz se guarda en la memoria de egui (no hay campos nuevos en `App`).

use std::collections::HashSet;

use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, Context, CursorIcon, FontId, Id, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};

use super::capas;
use super::{
    App, AZUL_VISTO, BURBUJA_MIA, BURBUJA_OTRO, CAMPO, CHIP_SEL, CHIP_SEL_TEXTO, DIVISOR, FONDO, FONDO_RIEL, Filtro, GRIS,
    GRIS_ICONO, HOVER, ROJO, TEXTO, VERDE, boton_icono, fecha_local, fuente, hora_corta, hora_lista, iconos, negrita,
    pintar_linea,
};
use crate::conexion::{AccionChat, Comando};
use crate::estado::{ClaveApp, Mensaje, TipoMedia};

// ---------------------------------------------------------------------------
// Vistas del panel izquierdo y memoria de egui
// ---------------------------------------------------------------------------

/// Pantalla que ocupa el panel izquierdo de Chats (los sub-paneles reemplazan la lista).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Vista {
    Lista,
    /// "Nuevo chat" (§2.4).
    NuevoChat,
    /// "Número de teléfono" con teclado (§2.4.1).
    Telefono,
    /// "Añade miembros al grupo" (§2.4.2, paso 1).
    NuevoGrupo,
    /// Nombre del grupo (§2.4.2, paso 2).
    NombreGrupo,
    /// "Nuevo contacto" (§2.4.3).
    NuevoContacto,
    /// "Nueva comunidad" (§2.4.4).
    NuevaComunidad,
    /// "Mensajes destacados" (§2.5).
    Destacados,
    /// "Bloqueo de aplicación" (§2.7).
    BloqueoApp,
    /// Selector "Añadir a Favoritos" (enlace del estado vacío de Favoritos, §11).
    ElegirFavoritos,
}

/// Lee un valor de la memoria temporal de egui.
pub(crate) fn leer<T: Clone + Send + Sync + 'static>(ctx: &Context, clave: &str) -> Option<T> {
    ctx.data(|d| d.get_temp(Id::new(clave)))
}

/// Guarda un valor en la memoria temporal de egui.
pub(crate) fn guardar<T: Clone + Send + Sync + 'static>(ctx: &Context, clave: &str, v: T) {
    ctx.data_mut(|d| d.insert_temp(Id::new(clave), v));
}

pub(crate) fn vista(ctx: &Context) -> Vista {
    leer(ctx, "chats-vista").unwrap_or(Vista::Lista)
}

/// Cambia la pantalla del panel izquierdo de Chats (lo pueden usar otros módulos, p. ej. la
/// pantalla de bienvenida para "Añadir contacto" → `Vista::NuevoContacto`).
pub fn abrir_vista(ctx: &Context, v: Vista) {
    guardar(ctx, "chats-vista", v);
}

/// Chats marcados como Favoritos.
pub(crate) fn favoritos(app: &App) -> HashSet<String> {
    let e = app.estado.lock().unwrap();
    e.datos.chats.values().filter(|c| c.favorito).map(|c| c.id.clone()).collect()
}

pub(crate) fn poner_favorito(app: &App, id: &str, si: bool) {
    app.estado.lock().unwrap().chat_mut(id).favorito = si;
}

pub(crate) fn aviso(app: &App, t: &str) {
    app.estado.lock().unwrap().aviso = Some(t.to_string());
}

// ---------------------------------------------------------------------------
// Datos de una fila
// ---------------------------------------------------------------------------

/// Datos de una fila (copiados para soltar el candado antes de dibujar).
struct Fila {
    id: String,
    nombre: String,
    /// Prefijo "~Autor: " en grupos.
    autor: String,
    texto: String,
    media: Option<TipoMedia>,
    de_mi: bool,
    envio: u8,
    ts: i64,
    no_leidos: u32,
    fijado: bool,
    silenciado: bool,
    silencio_hasta: i64,
    archivado: bool,
    es_grupo: bool,
    /// Contacto guardado (tiene nombre en la agenda).
    guardado: bool,
    favorito: bool,
    /// Contacto bloqueado.
    bloqueado: bool,
    /// Chat restringido.
    restringido: bool,
    /// El último mensaje no se pudo enviar.
    fallido: bool,
    /// Texto sin enviar.
    borrador: String,
    /// "escribiendo…" / "grabando audio…".
    actividad: String,
}

/// Lo que muestra la lista, calculado solo cuando cambia algo (hay más de mil chats).
pub(super) struct DatosLista {
    filas: Vec<Fila>,
    contactos: Vec<(String, String)>,
    /// Chats con no leídos: (todos, grupos, favoritos, la lista elegida).
    cuentas: (usize, usize, usize, usize),
    /// Las listas del usuario: (id, nombre).
    listas: Vec<(String, String)>,
    archivados: usize,
    archivados_no_leidos: usize,
    hay_restringidos: bool,
    /// (coincide con lo escrito, hay código configurado).
    codigo: (bool, bool),
}

#[derive(Clone, PartialEq)]
pub(super) struct ClaveLista {
    cambios: u64,
    busqueda: String,
    filtro: FiltroEf,
    archivados: bool,
    restringidos: bool,
    seleccion: bool,
}

/// Acción del menú de una fila o de la barra de selección.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Acc {
    Archivar(bool),
    Fijar(bool),
    /// Hasta cuándo, en segundos (0 = quitar, -1 = siempre).
    Silenciar(i64),
    Leido(bool),
    Restringir(bool),
    Favorito(bool),
    Bloquear(bool),
    Vaciar,
    Eliminar,
    Salir,
    AnadirContacto,
    NuevaLista,
    /// Meter o sacar de una lista (su posición entre las visibles).
    EnLista(usize, bool),
    CerrarSesion,
    NoDestacar,
}

/// Diálogo de confirmación pendiente.
#[derive(Clone, Debug)]
struct Confirmar {
    ids: Vec<String>,
    acc: Acc,
    titulo: String,
    cuerpo: String,
    boton: String,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum FiltroEf {
    Todos,
    NoLeidos,
    Grupos,
    Favoritos,
    /// Una lista del usuario (su posición entre las visibles).
    Lista(usize),
}

// ---------------------------------------------------------------------------
// Entrada
// ---------------------------------------------------------------------------

pub fn lista(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    match vista(&ctx) {
        Vista::Lista => lista_principal(app, ui),
        Vista::Destacados => destacados(app, ui),
        Vista::BloqueoApp => bloqueo_app(app, ui),
        Vista::ElegirFavoritos => elegir_favoritos(app, ui),
        otra => super::nuevo_chat::panel(app, ui, otra),
    }
    popup_codigo(app, ui);
    modal_confirmar(app, &ctx);
}

// ---------------------------------------------------------------------------
// Lista principal
// ---------------------------------------------------------------------------

/// Recorre los chats y prepara las filas según el filtro y la búsqueda.
fn calcular_lista(app: &App, k: &ClaveLista) -> DatosLista {
    let filtro = super::sin_tildes(&k.busqueda);
    let e = app.estado.lock().unwrap();
    let hay_restringidos = !e.restringidos().is_empty();
    // Código secreto: el del teléfono (si llegó) o el local de antes.
    let codigo = match &e.datos.codigo_telefono {
        Some(ct) => (ct.coincide(&k.busqueda), true),
        None => {
            let local = &e.datos.codigo_restringidos;
            (!local.is_empty() && k.busqueda == *local, !local.is_empty())
        }
    };
    let todos = if k.restringidos { e.restringidos() } else { e.chats_ordenados() };
    // Contadores de los chips: chats no archivados con mensajes sin leer.
    let mut cuentas = (0usize, 0usize, 0usize, 0usize);
    let lista = if let FiltroEf::Lista(i) = k.filtro { crate::listas::visibles(&e).nth(i) } else { None };
    let en_lista = |c: &crate::estado::Chat| lista.is_some_and(|l| l.chats.contains(&c.id));
    for c in todos.iter().filter(|c| !c.archivado && c.no_leidos > 0) {
        cuentas.0 += 1;
        cuentas.1 += c.id.ends_with("@g.us") as usize;
        cuentas.2 += c.favorito as usize;
        cuentas.3 += en_lista(c) as usize;
    }
    let listas = crate::listas::visibles(&e).map(|l| (l.id.clone(), l.nombre.clone())).collect();
    let archivados = todos.iter().filter(|c| c.archivado).count();
    let archivados_no_leidos = todos.iter().filter(|c| c.archivado && c.no_leidos > 0).count();
    let filas = todos
        .iter()
        // Al buscar también salen los archivados.
        .filter(|c| k.restringidos || c.archivado == k.archivados || (!filtro.is_empty() && !k.archivados))
        .filter(|c| match k.filtro {
            _ if k.archivados || k.restringidos || k.seleccion => true,
            FiltroEf::Todos => true,
            FiltroEf::NoLeidos => c.no_leidos > 0,
            FiltroEf::Grupos => c.id.ends_with("@g.us"),
            FiltroEf::Favoritos => c.favorito,
            FiltroEf::Lista(_) => en_lista(c),
        })
        .filter_map(|c| {
            let nombre = e.nombre_de(&c.id);
            if !filtro.is_empty() && !super::sin_tildes(&nombre).contains(&filtro) && !c.id.contains(&filtro) {
                return None;
            }
            let es_grupo = c.id.ends_with("@g.us");
            let u = c.mensajes.last();
            let texto = u.map(|m| if m.eliminado { "Se eliminó este mensaje".to_string() } else { vista_previa(&e, &m.texto) }).unwrap_or_default();
            Some(Fila {
                nombre,
                autor: u
                    .filter(|m| !m.de_mi && !m.autor.is_empty() && es_grupo)
                    .map(|m| if m.autor.starts_with('+') { m.autor.clone() } else { format!("~{}", m.autor) })
                    .unwrap_or_default(),
                texto,
                media: u.and_then(|m| m.media.as_ref().map(|x| x.tipo)),
                de_mi: u.is_some_and(|m| m.de_mi),
                envio: u.map(|m| m.envio).unwrap_or(0),
                fallido: u.is_some_and(|m| m.fallido),
                ts: c.ultimo_ts,
                no_leidos: c.no_leidos,
                fijado: c.fijado,
                silenciado: c.silenciado,
                silencio_hasta: c.silencio_hasta,
                archivado: c.archivado,
                es_grupo,
                guardado: c.nombre.is_some() || e.datos.nombres.contains_key(&c.id),
                favorito: c.favorito,
                bloqueado: e.bloqueados.contains(&c.id),
                restringido: c.bloqueado,
                borrador: vista_previa(&e, &c.borrador),
                actividad: e.presencias.get(&c.id).filter(|p| p.ends_with("escribiendo…") || p.ends_with("audio…")).cloned().unwrap_or_default(),
                id: c.id.clone(),
            })
        })
        .collect();
    // Contactos que coinciden con la búsqueda y no tienen chat en la lista (los restringidos no se delatan).
    let mut contactos: Vec<(String, String)> = Vec::new();
    if !filtro.is_empty() && !k.archivados && !k.restringidos && k.filtro == FiltroEf::Todos {
        contactos = e
            .datos
            .nombres
            .iter()
            .filter(|(j, _)| j.ends_with("@s.whatsapp.net") && !e.datos.chats.get(*j).is_some_and(|c| c.bloqueado || !c.mensajes.is_empty() || c.nombre.is_some()))
            .filter(|(j, n)| super::sin_tildes(n).contains(&filtro) || j.contains(&filtro))
            .map(|(j, n)| (j.clone(), n.clone()))
            .collect();
        contactos.sort_by_cached_key(|a| clave_orden(&a.1));
        contactos.truncate(40);
    }
    DatosLista { filas, contactos, cuentas, listas, archivados, archivados_no_leidos, hay_restringidos, codigo }
}

/// Primera parte de un mensaje en una línea, sin marcas de formato y con los nombres de las menciones.
fn vista_previa(e: &crate::estado::Estado, texto: &str) -> String {
    // Con las primeras letras sobra para una línea.
    let corto: String = texto.chars().take(200).collect();
    let mut menciones = std::collections::HashMap::new();
    if corto.contains('@') {
        super::conversacion::buscar_menciones(e, &corto, &mut menciones);
    }
    crate::formato::plano(&corto, &|n| menciones.get(n).cloned())
}

fn lista_principal(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    let modo_sel = leer::<bool>(&ctx, "chats-modo-seleccion").unwrap_or(false) && !app.ver_archivados && !app.ver_restringidos;
    let mut seleccion: HashSet<String> = if modo_sel { leer(&ctx, "chats-seleccionados").unwrap_or_default() } else { HashSet::new() };
    let fav_activo = leer::<bool>(&ctx, "filtro-favoritos").unwrap_or(false);
    let lista_activa = super::listas::activa(&ctx);
    // Si la lista elegida se borró (aquí o en el teléfono), se vuelve a "Todos".
    let n_lista = if lista_activa.is_empty() { None } else { crate::listas::visibles(&app.estado.lock().unwrap()).position(|l| l.id == lista_activa) };
    let filtro_ef = if let Some(i) = n_lista {
        FiltroEf::Lista(i)
    } else if fav_activo {
        FiltroEf::Favoritos
    } else {
        match app.filtro {
            Filtro::Todos => FiltroEf::Todos,
            Filtro::NoLeidos => FiltroEf::NoLeidos,
            Filtro::Grupos => FiltroEf::Grupos,
        }
    };
    // ----- Cabecera -----
    let y_cab = r.top() + 32.0;
    if app.ver_archivados || app.ver_restringidos {
        let atras = boton_icono(ui, pos2(r.left() + 32.0, y_cab), 18.0, "atras-arch", |p, c, col| iconos::atras(p, c, 22.0, col));
        if atras.on_hover_text("Atrás").clicked() || capas::esc(&ctx, capas::PANEL) {
            // Al salir de "Chats restringidos" se cierra el que esté abierto.
            if app.ver_restringidos {
                let mut e = app.estado.lock().unwrap();
                if e.abierto.as_ref().and_then(|a| e.datos.chats.get(a)).is_some_and(|c| c.bloqueado) {
                    e.abierto = None;
                }
            }
            app.ver_archivados = false;
            app.ver_restringidos = false;
            app.busqueda.clear();
        }
        let t = if app.ver_restringidos { "Chats restringidos" } else { "Archivados" };
        ui.painter().text(pos2(r.left() + 62.0, y_cab), Align2::LEFT_CENTER, t, negrita(19.0), TEXTO());
        if app.ver_restringidos {
            let rm = boton_icono(ui, pos2(r.right() - 32.0, y_cab), 18.0, "menu-restringidos", |p, c, col| iconos::menu(p, c, 22.0, col));
            egui::Popup::menu(&rm).show(|ui| {
                if item(ui, iconos::candado, "Cambiar código secreto", TEXTO()).clicked() {
                    guardar(&ctx, "popup-codigo", 2u8);
                    ui.close();
                }
            });
        }
    } else {
        ui.painter().text(pos2(r.left() + 20.0, y_cab), Align2::LEFT_CENTER, "WhatsApp", negrita(22.0), TEXTO());
        // Botón verde "Nuevo chat".
        let c_nuevo = pos2(r.right() - 40.0, y_cab);
        let rn = ui.interact(Rect::from_center_size(c_nuevo, Vec2::splat(40.0)), ui.id().with("nuevo-chat"), Sense::click());
        ui.painter().circle_filled(c_nuevo, 20.0, if rn.hovered() { Color32::from_rgb(0x00, 0xb8, 0x58) } else { VERDE() });
        iconos::nuevo_chat(ui.painter(), c_nuevo, 20.0, Color32::BLACK);
        if rn.on_hover_text("Nuevo chat").on_hover_cursor(CursorIcon::PointingHand).clicked() {
            guardar(&ctx, "nc-foco", true);
            abrir_vista(&ctx, Vista::NuevoChat);
        }
        // Menú ⋮ (§2.2).
        let rm = boton_icono(ui, pos2(r.right() - 88.0, y_cab), 18.0, "menu-chats", |p, c, col| iconos::menu(p, c, 22.0, col));
        let rm = rm.on_hover_text("Menú");
        let con_clave = app.estado.lock().unwrap().datos.bloqueo_app.is_some();
        egui::Popup::menu(&rm).show(|ui| {
            if item(ui, iconos::agregar_contacto, "Nuevo grupo", TEXTO()).clicked() {
                guardar(&ctx, "grupo-miembros", Vec::<String>::new());
                abrir_vista(&ctx, Vista::NuevoGrupo);
                ui.close();
            }
            if item(ui, estrella, "Mensajes destacados", TEXTO()).clicked() {
                abrir_vista(&ctx, Vista::Destacados);
                ui.close();
            }
            if item(ui, iconos::seleccionar, "Seleccionar chats", TEXTO()).clicked() {
                app.ver_archivados = false;
                app.ver_restringidos = false;
                guardar(&ctx, "chats-modo-seleccion", true);
                guardar(&ctx, "chats-seleccionados", HashSet::<String>::new());
                ui.close();
            }
            ui.separator();
            if con_clave && item(ui, iconos::candado, "Bloquear aplicación", TEXTO()).clicked() {
                app.estado.lock().unwrap().bloqueada = true;
                ui.close();
            }
            if item(ui, iconos::candado, "Bloqueo de aplicación", TEXTO()).clicked() {
                abrir_vista(&ctx, Vista::BloqueoApp);
                ui.close();
            }
            if item(ui, iconos::salir, "Cerrar sesión", TEXTO()).clicked() {
                pedir_confirmacion(app, &ctx, Vec::new(), Acc::CerrarSesion);
                ui.close();
            }
        });
    }

    // ----- Filas (copiadas) -----
    let busq_texto = if modo_sel || app.ver_archivados { String::new() } else { app.busqueda.trim().to_string() };
    let clave = ClaveLista {
        cambios: app.estado.cambios(),
        busqueda: busq_texto.clone(),
        filtro: filtro_ef,
        archivados: app.ver_archivados,
        restringidos: app.ver_restringidos,
        seleccion: modo_sel,
    };
    let datos = match &app.cache_lista {
        Some((k, d)) if *k == clave => d.clone(),
        _ => {
            let d = std::rc::Rc::new(calcular_lista(app, &clave));
            app.cache_lista = Some((clave, d.clone()));
            d
        }
    };
    let DatosLista { cuentas, archivados, archivados_no_leidos, hay_restringidos, codigo, .. } = *datos;
    let listas = &datos.listas;
    let abierto = app.estado.lock().unwrap().abierto.clone();
    if busq_texto.is_empty() {
        super::buscar::olvidar();
    }

    // "Chats restringidos" aparece al escribir el código secreto en el buscador (como WhatsApp Web).
    // Sin código configurado, aparece al buscar si hay chats restringidos (para configurarlo).
    let mostrar_restringidos = !app.ver_restringidos
        && !app.ver_archivados
        && !modo_sel
        && !busq_texto.is_empty()
        && (codigo.0 || (!codigo.1 && hay_restringidos));
    let nada = mostrar_restringidos && codigo.0;
    let filas: &[Fila] = if nada { &[] } else { &datos.filas };
    let contactos: &[(String, String)] = if nada { &[] } else { &datos.contactos };
    // Mensajes que contienen lo buscado (en todos los chats).
    let buscar_mensajes = !busq_texto.is_empty() && !nada && !app.ver_archivados && !app.ver_restringidos && !modo_sel && filtro_ef == FiltroEf::Todos;
    let hallados = if buscar_mensajes { super::buscar::mensajes(&app.estado, &busq_texto) } else { Some(Vec::new()) };

    let mut y = r.top() + 66.0;

    // ----- Barra de selección (§2.6) o buscador -----
    let mut accion: Option<(Vec<String>, Acc)> = None;
    if modo_sel {
        let yb = y + 20.0;
        let cerrar = boton_icono(ui, pos2(r.left() + 32.0, yb), 18.0, "cancelar-seleccion", |p, c, col| iconos::cerrar(p, c, 20.0, col));
        if cerrar.on_hover_text("Cancelar selección").clicked() || capas::esc(&ctx, capas::PANEL + 1) {
            guardar(&ctx, "chats-modo-seleccion", false);
        }
        let n = seleccion.len();
        let t = if n == 1 { "1 seleccionado".to_string() } else { format!("{n} seleccionados") };
        ui.painter().text(pos2(r.left() + 62.0, yb), Align2::LEFT_CENTER, t, fuente(16.0), TEXTO());
        if n > 0 {
            let rm = boton_icono(ui, pos2(r.right() - 32.0, yb), 18.0, "menu-seleccion", |p, c, col| iconos::menu(p, c, 22.0, col));
            let rm = rm.on_hover_text("Menú");
            let (alguno_no_leido, todos_silenciados) = {
                let e = app.estado.lock().unwrap();
                let sel = seleccion.iter().filter_map(|id| e.datos.chats.get(id));
                let v: Vec<(bool, bool)> = sel.map(|c| (c.no_leidos > 0, c.silenciado)).collect();
                (v.iter().any(|x| x.0), !v.is_empty() && v.iter().all(|x| x.1))
            };
            let ids: Vec<String> = seleccion.iter().cloned().collect();
            egui::Popup::menu(&rm).show(|ui| {
                let mut a = None;
                if alguno_no_leido {
                    if item(ui, iconos::chats, "Marcar como leído", TEXTO()).clicked() {
                        a = Some(Acc::Leido(true));
                    }
                } else if item(ui, iconos::chats, "Marcar como no leído", TEXTO()).clicked() {
                    a = Some(Acc::Leido(false));
                }
                if todos_silenciados {
                    if item(ui, iconos::campana, "Desactivar silencio de notificaciones", TEXTO()).clicked() {
                        a = Some(Acc::Silenciar(0));
                    }
                } else if item(ui, iconos::silenciado, "Silenciar notificaciones", TEXTO()).clicked() {
                    a = Some(Acc::Silenciar(-1));
                }
                if item(ui, iconos::archivar, "Archivar chat", TEXTO()).clicked() {
                    a = Some(Acc::Archivar(true));
                }
                if item(ui, menos_circulo, "Vaciar los chats seleccionados", TEXTO()).clicked() {
                    a = Some(Acc::Vaciar);
                }
                if item(ui, iconos::papelera, "Eliminar los chats seleccionados", TEXTO()).clicked() {
                    a = Some(Acc::Eliminar);
                }
                if let Some(a) = a {
                    accion = Some((ids.clone(), a));
                    ui.close();
                }
            });
        }
        y += 44.0;
    } else if !app.ver_archivados {
        let pista = match filtro_ef {
            _ if app.ver_restringidos => "Busca chats restringidos",
            FiltroEf::Todos => "Buscar un chat o iniciar uno nuevo",
            FiltroEf::NoLeidos => "Buscar en chats no leídos",
            FiltroEf::Grupos => "Buscar en chats en grupo",
            FiltroEf::Favoritos => "Buscar en chats favoritos",
            FiltroEf::Lista(_) => "Buscar en esta lista",
        };
        let busc = Rect::from_min_size(pos2(r.left() + 20.0, y), vec2(r.width() - 40.0, 40.0));
        buscador(ui, busc, &mut app.busqueda, pista, "busqueda-chats");
        y += 51.0;
    }

    // ----- Filtros (chips, §2.1 y §11) -----
    if !app.ver_archivados && !app.ver_restringidos && !modo_sel {
        let mut x = r.left() + 20.0;
        let (n_no_leidos, n_grupos, n_favs, n_en_lista) = cuentas;
        let con_cuenta = |t: &str, n: usize| if n > 0 { format!("{t} {n}") } else { t.to_string() };
        let armar = |contar: bool| -> Vec<(FiltroEf, String)> {
            let con_cuenta = |t: &str, n: usize| if contar { con_cuenta(t, n) } else { t.to_string() };
            if let FiltroEf::Lista(i) = filtro_ef {
                let nombre = listas.get(i).map(|l| l.1.as_str()).unwrap_or_default();
                let corto: String = nombre.chars().take(20).collect();
                let corto = if corto.len() < nombre.len() { format!("{}…", corto.trim_end()) } else { corto };
                vec![(FiltroEf::Todos, "Todos".into()), (filtro_ef, con_cuenta(&corto, n_en_lista))]
            } else if fav_activo {
                vec![(FiltroEf::Todos, "Todos".into()), (FiltroEf::Favoritos, con_cuenta("Favoritos", n_favs))]
            } else {
                vec![
                    (FiltroEf::Todos, "Todos".into()),
                    (FiltroEf::NoLeidos, con_cuenta("No leídos", n_no_leidos)),
                    (FiltroEf::Grupos, con_cuenta("Grupos", n_grupos)),
                ]
            }
        };
        // En una ventana estrecha los contadores no caben: el botón de las listas tiene que quedar a la vista.
        let ancho_de = |v: &[(FiltroEf, String)]| v.iter().map(|(_, t)| ancho_chip(ui, t) + 8.0).sum::<f32>() + 40.0;
        let completos = armar(true);
        let chips = if ancho_de(&completos) > r.width() - 30.0 { armar(false) } else { completos };
        for (i, (f, t)) in chips.into_iter().enumerate() {
            let sel = filtro_ef == f;
            let resp = chip(ui, pos2(x, y), &t, sel, ("chip", i));
            if resp.clicked() {
                guardar(&ctx, "filtro-favoritos", f == FiltroEf::Favoritos);
                if !matches!(f, FiltroEf::Lista(_)) {
                    super::listas::activar(&ctx, "");
                }
                app.filtro = match f {
                    FiltroEf::NoLeidos => Filtro::NoLeidos,
                    FiltroEf::Grupos => Filtro::Grupos,
                    _ => Filtro::Todos,
                };
            }
            x = resp.rect.right() + 8.0;
        }
        // Desplegable ▾ "Más listas" (§2.3).
        let rect = Rect::from_min_size(pos2(x, y), vec2(40.0, 32.0));
        let rl = ui.interact(rect, ui.id().with("mas-listas"), Sense::click()).on_hover_text("Más listas");
        if rl.hovered() {
            ui.painter().rect_filled(rect, 16.0, HOVER());
        }
        ui.painter().rect_stroke(rect, 16.0, Stroke::new(1.0, super::BORDE()), egui::StrokeKind::Inside);
        iconos::chevron_abajo(ui.painter(), rect.center(), 16.0, GRIS_ICONO());
        egui::Popup::menu(&rl).show(|ui| {
            if item_texto(ui, "Favoritos", if filtro_ef == FiltroEf::Favoritos { VERDE() } else { TEXTO() }).clicked() {
                guardar(&ctx, "filtro-favoritos", true);
                super::listas::activar(&ctx, "");
                app.filtro = Filtro::Todos;
                ui.close();
            }
            for (i, (id, nombre)) in listas.iter().enumerate() {
                if item_texto(ui, nombre, if filtro_ef == FiltroEf::Lista(i) { VERDE() } else { TEXTO() }).clicked() {
                    super::listas::activar(&ctx, id);
                    app.filtro = Filtro::Todos;
                    ui.close();
                }
            }
            ui.separator();
            if let FiltroEf::Lista(i) = filtro_ef {
                if item(ui, iconos::lapiz, "Editar lista", TEXTO()).clicked() {
                    if let Some((id, _)) = listas.get(i) {
                        super::listas::editar(app, id);
                    }
                    ui.close();
                }
            }
            if item(ui, iconos::mas, "Nueva lista", TEXTO()).clicked() {
                accion = Some((Vec::new(), Acc::NuevaLista));
                ui.close();
            }
        });
        y += 46.0;
    } else {
        y += 2.0;
    }

    // ----- Lista -----
    let lista_rect = Rect::from_min_max(pos2(r.left(), y), r.max);
    let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(lista_rect));
    let mut abrir: Option<String> = None;
    let mut entrar_restringidos = false;
    let mut ver_todos = false;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut hija, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let ancho = ui.available_width();

        // Fila "Chats restringidos" (§12).
        if mostrar_restringidos {
            let (rect, resp) = ui.allocate_exact_size(vec2(ancho, 50.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect.shrink2(vec2(10.0, 2.0)), 10.0, HOVER());
            }
            iconos::candado(ui.painter(), pos2(rect.left() + 48.0, rect.center().y), 20.0, GRIS_ICONO());
            ui.painter().text(pos2(rect.left() + 86.0, rect.center().y), Align2::LEFT_CENTER, "Chats restringidos", fuente(16.0), TEXTO());
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                entrar_restringidos = true;
            }
        }
        // Texto explicativo de Archivados (§2.8).
        if app.ver_archivados {
            let mut job = LayoutJob::default();
            let normal = TextFormat::simple(fuente(14.0), GRIS());
            let gruesa = TextFormat::simple(negrita(14.0), GRIS());
            job.append("Cuando se reciben nuevos mensajes, estos chats permanecen archivados. Para cambiar esta experiencia, ve a ", 0.0, normal.clone());
            job.append("Ajustes > Chats", 0.0, gruesa);
            job.append(" en tu teléfono.", 0.0, normal);
            job.wrap.max_width = ancho - 40.0;
            let g = ui.painter().layout_job(job);
            let (rect, _) = ui.allocate_exact_size(vec2(ancho, g.size().y + 30.0), Sense::hover());
            ui.painter().galley(pos2(rect.left() + 20.0, rect.top() + 10.0), g, GRIS());
            ui.painter().hline((rect.left() + 20.0)..=(rect.right() - 20.0), rect.bottom() - 6.0, Stroke::new(1.0, DIVISOR()));
        }
        // Fila "Archivados" (§2.8): contador solo si hay no leídos archivados.
        if !app.ver_archivados && !app.ver_restringidos && !modo_sel && archivados > 0 && app.busqueda.is_empty() {
            let (rect, resp) = ui.allocate_exact_size(vec2(ancho, 50.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect.shrink2(vec2(10.0, 2.0)), 10.0, HOVER());
            }
            iconos::archivar(ui.painter(), pos2(rect.left() + 48.0, rect.center().y), 20.0, GRIS_ICONO());
            ui.painter().text(pos2(rect.left() + 86.0, rect.center().y), Align2::LEFT_CENTER, "Archivados", fuente(16.0), TEXTO());
            if archivados_no_leidos > 0 {
                ui.painter().text(pos2(rect.right() - 36.0, rect.center().y), Align2::RIGHT_CENTER, archivados_no_leidos.to_string(), fuente(12.5), VERDE());
            }
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                app.ver_archivados = true;
            }
        }

        if filas.is_empty() && contactos.is_empty() && !mostrar_restringidos && hallados.as_ref().is_some_and(|h| h.is_empty()) {
            ver_todos = estado_vacio(ui, app, filtro_ef, &busq_texto, modo_sel);
        }

        // Modo compacto (Ajustes → Personalización): filas más bajas y avatar más pequeño.
        let compacto = super::tema::con(|t| t.compacto);
        let (alto_fila, radio_avatar) = if compacto { (58.0, 20.0) } else { (76.0, 24.5) };
        // Solo se crean las filas que se ven; el resto es espacio vacío.
        let y0 = ui.cursor().min.y;
        let vista = ui.clip_rect();
        let desde = (((vista.top() - y0) / alto_fila).floor().max(0.0) as usize).min(filas.len());
        let hasta = (((vista.bottom() - y0) / alto_fila).ceil().max(0.0) as usize).clamp(desde, filas.len());
        ui.add_space(desde as f32 * alto_fila);
        for f in &filas[desde..hasta] {
            let (_, rect) = ui.allocate_space(vec2(ancho, alto_fila));
            let resp = ui.interact(rect, ui.id().with(("fila-chat", &f.id)), Sense::click());
            let dx = if modo_sel { 36.0 } else { 0.0 };
            // Flecha ▾ que aparece al pasar el ratón (abre el mismo menú que el clic derecho).
            let r_flecha = Rect::from_center_size(pos2(rect.right() - 36.0 - 9.0, rect.top() + (if compacto { 38.0 } else { 49.0 })), vec2(24.0, 24.0));
            let flecha = if modo_sel { None } else { Some(ui.interact(r_flecha, ui.id().with(("flecha", &f.id)), Sense::click())) };
            let menu_abierto = flecha.as_ref().map(|fl| egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(fl))).unwrap_or(false);
            let encima = resp.hovered() || flecha.as_ref().map(|fl| fl.hovered()).unwrap_or(false) || menu_abierto;

            let fondo = rect.shrink2(vec2(10.0, 2.0));
            let sel = abierto.as_deref() == Some(f.id.as_str());
            if sel && !modo_sel {
                ui.painter().rect_filled(fondo, 10.0, CAMPO());
            } else if encima {
                ui.painter().rect_filled(fondo, 10.0, HOVER());
            }
            if modo_sel {
                casilla(ui.painter(), pos2(rect.left() + 32.0, rect.center().y), seleccion.contains(&f.id));
            }
            app.dibujar_avatar(ui, pos2(rect.left() + 47.0 + dx, rect.center().y), radio_avatar, &f.id);
            dibujar_fila(ui, rect, f, dx, encima && !modo_sel, sel);

            if resp.clicked() {
                if modo_sel {
                    if !seleccion.remove(&f.id) {
                        seleccion.insert(f.id.clone());
                    }
                } else {
                    abrir = Some(f.id.clone());
                }
            }
            if !modo_sel {
                let restringidos_vista = app.ver_restringidos;
                resp.context_menu(|ui| {
                    if let Some(a) = menu_fila(ui, f, restringidos_vista, &super::listas::de_chat(app, &f.id)) {
                        accion = Some((vec![f.id.clone()], a));
                    }
                });
                if let Some(fl) = &flecha {
                    egui::Popup::menu(fl).show(|ui| {
                        if let Some(a) = menu_fila(ui, f, restringidos_vista, &super::listas::de_chat(app, &f.id)) {
                            accion = Some((vec![f.id.clone()], a));
                        }
                    });
                }
            }
        }

        ui.add_space((filas.len() - hasta) as f32 * alto_fila);

        // Contactos sin chat que coinciden con la búsqueda.
        if !contactos.is_empty() {
            let (rect, _) = ui.allocate_exact_size(vec2(ancho, 44.0), Sense::hover());
            ui.painter().text(pos2(rect.left() + 30.0, rect.center().y + 4.0), Align2::LEFT_CENTER, "Contactos", fuente(15.0), VERDE());
            for (jid, nombre) in contactos {
                let (rect, resp) = ui.allocate_exact_size(vec2(ancho, 64.0), Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                if resp.hovered() {
                    ui.painter().rect_filled(rect.shrink2(vec2(10.0, 2.0)), 10.0, HOVER());
                }
                app.dibujar_avatar(ui, pos2(rect.left() + 47.0, rect.center().y), 22.0, jid);
                pintar_linea(ui, pos2(rect.left() + 86.0, rect.center().y - 10.0), nombre, fuente(16.5), TEXTO(), rect.width() - 120.0);
                if resp.clicked() {
                    abrir = Some(jid.clone());
                }
            }
        }
        // Mensajes que contienen lo buscado.
        match &hallados {
            None => {
                let (rect, _) = ui.allocate_exact_size(vec2(ancho, 44.0), Sense::hover());
                super::conversacion::girador(ui, rect.center(), 9.0, GRIS());
            }
            Some(v) if !v.is_empty() => {
                let (rect, _) = ui.allocate_exact_size(vec2(ancho, 44.0), Sense::hover());
                ui.painter().text(pos2(rect.left() + 30.0, rect.center().y + 4.0), Align2::LEFT_CENTER, "Mensajes", fuente(15.0), VERDE());
                for m in v {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ancho, 66.0), Sense::click());
                    if ui.is_rect_visible(rect) {
                        dibujar_hallado(ui, rect, m, resp.hovered());
                    }
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        abrir = Some(m.chat.clone());
                        super::conversacion::ir_a_mensaje(&ctx, &m.id);
                    }
                }
            }
            _ => {}
        }
        ui.add_space(12.0);
    });

    if modo_sel {
        guardar(&ctx, "chats-seleccionados", seleccion);
    }
    if ver_todos {
        app.filtro = Filtro::Todos;
        guardar(&ctx, "filtro-favoritos", false);
        super::listas::activar(&ctx, "");
        app.busqueda.clear();
    }
    if entrar_restringidos {
        if !codigo.1 {
            guardar(&ctx, "popup-codigo", 1u8);
        } else {
            app.ver_restringidos = true;
            app.busqueda.clear();
        }
    }
    if let Some(id) = abrir {
        app.estado.lock().unwrap().chat_mut(&id);
        app.abrir_chat(&id);
    }
    if let Some((ids, a)) = accion {
        if modo_sel {
            guardar(&ctx, "chats-modo-seleccion", false);
        }
        pedir_confirmacion(app, &ctx, ids, a);
    }
}

/// Estado vacío de la lista según el filtro. Devuelve true si se pulsó "Ver todos los chats".
fn estado_vacio(ui: &mut Ui, app: &App, filtro: FiltroEf, busq: &str, modo_sel: bool) -> bool {
    let ctx = ui.ctx().clone();
    let ancho = ui.available_width();
    let mut ver_todos = false;
    ui.add_space(40.0);
    let centrado = |ui: &mut Ui, t: &str, f: FontId, c: Color32| {
        let g = ui.painter().layout(t.to_string(), f, c, ancho - 80.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ancho, g.size().y + 8.0), Sense::hover());
        ui.painter().galley(pos2(rect.center().x - g.size().x / 2.0, rect.top()), g, c);
    };
    if app.ver_restringidos {
        let t = if busq.is_empty() { "No tienes chats restringidos" } else { "No se encontraron chats restringidos" };
        centrado(ui, t, fuente(14.5), GRIS());
        return false;
    }
    if app.ver_archivados {
        centrado(ui, "No hay chats archivados", fuente(14.5), GRIS());
        return false;
    }
    if !busq.is_empty() {
        centrado(ui, "No se encontraron chats", fuente(14.5), GRIS());
        return false;
    }
    if modo_sel {
        centrado(ui, "Tus chats aparecerán aquí", fuente(14.5), GRIS());
        return false;
    }
    match filtro {
        FiltroEf::Favoritos => {
            // Ilustración: dos tarjetas con persona.
            let (rect, _) = ui.allocate_exact_size(vec2(ancho, 120.0), Sense::hover());
            let p = ui.painter();
            let c = rect.center();
            for (dx, dy, col) in [(-30.0, 8.0, Color32::from_rgb(0x10, 0x3d, 0x2e)), (24.0, -6.0, Color32::from_rgb(0x1f, 0x5e, 0x45))] {
                let t = Rect::from_center_size(pos2(c.x + dx, c.y + dy), vec2(70.0, 90.0));
                p.rect_filled(t, 10.0, col);
                iconos::persona(p, pos2(t.center().x, t.top() + 32.0), 34.0, CHIP_SEL_TEXTO());
                p.rect_filled(Rect::from_center_size(pos2(t.center().x, t.bottom() - 20.0), vec2(40.0, 6.0)), 3.0, CHIP_SEL_TEXTO());
            }
            corazon(p, pos2(c.x + 52.0, c.y - 44.0), 22.0, VERDE());
            ui.add_space(12.0);
            centrado(ui, "Añade chats a Favoritos", negrita(17.0), TEXTO());
            ui.add_space(4.0);
            centrado(ui, "Haz que sea fácil encontrar a las personas y los grupos más importantes en WhatsApp.", fuente(14.0), GRIS());
            ui.add_space(10.0);
            let g = ui.painter().layout_no_wrap("Añadir a Favoritos".into(), negrita(14.5), VERDE());
            let (rect, resp) = ui.allocate_exact_size(vec2(ancho, g.size().y + 8.0), Sense::hover());
            let r_txt = Rect::from_center_size(rect.center(), g.size());
            ui.painter().galley(r_txt.min, g, VERDE());
            let _ = resp;
            if ui.interact(r_txt, ui.id().with("enlace-favoritos"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                abrir_vista(&ctx, Vista::ElegirFavoritos);
            }
        }
        FiltroEf::NoLeidos | FiltroEf::Grupos | FiltroEf::Lista(_) => {
            let t = match filtro {
                FiltroEf::NoLeidos => "No hay chats no leídos",
                FiltroEf::Grupos => "No hay chats de grupo",
                _ => "Esta lista no tiene chats",
            };
            centrado(ui, t, fuente(14.5), GRIS());
            ui.add_space(6.0);
            let g = ui.painter().layout_no_wrap("Ver todos los chats".into(), negrita(14.5), VERDE());
            let (rect, _) = ui.allocate_exact_size(vec2(ancho, g.size().y + 8.0), Sense::hover());
            let r_txt = Rect::from_center_size(rect.center(), g.size());
            ui.painter().galley(r_txt.min, g, VERDE());
            if ui.interact(r_txt, ui.id().with("enlace-ver-todos"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                ver_todos = true;
            }
        }
        FiltroEf::Todos => centrado(ui, "Tus chats aparecerán aquí", fuente(14.5), GRIS()),
    }
    ver_todos
}

/// Menú de una fila de chat (§2.10), igual para el clic derecho y la flecha ▾.
/// Opciones de "Silenciar notificaciones": el texto y hasta cuándo (segundos; -1 = siempre).
pub(crate) fn opciones_silencio() -> [(&'static str, i64); 3] {
    let ahora = chrono::Utc::now().timestamp();
    [("8 horas", ahora + 8 * 3600), ("1 semana", ahora + 7 * 86_400), ("Siempre", -1)]
}

/// "Silenciadas hasta las 8:30 p.m." (`hasta` 0 = siempre).
pub(crate) fn texto_silencio(hasta: i64) -> String {
    let hora = hora_corta(hasta);
    match super::dias_atras(hasta) {
        _ if hasta <= 0 => "Silenciadas siempre".into(),
        0 => format!("Silenciadas hasta hoy a la(s) {hora}"),
        -1 => format!("Silenciadas hasta mañana a la(s) {hora}"),
        _ => format!("Silenciadas hasta el {} a la(s) {hora}", fecha_local(hasta).map(|t| t.format("%-d/%-m").to_string()).unwrap_or_default()),
    }
}

/// `listas`: (id, nombre, ¿está este chat?).
fn menu_fila(ui: &mut Ui, f: &Fila, vista_restringidos: bool, listas: &[(String, String, bool)]) -> Option<Acc> {
    ui.set_min_width(260.0);
    let mut r = None;
    let restringir = |ui: &mut Ui, r: &mut Option<Acc>| {
        let restringido = f.restringido || vista_restringidos;
        if item(ui, iconos::candado, if restringido { "Quitar restricción" } else { "Restringir chat" }, TEXTO()).clicked() {
            *r = Some(Acc::Restringir(!restringido));
        }
    };
    let leido = |ui: &mut Ui, r: &mut Option<Acc>| {
        if f.no_leidos > 0 {
            if item(ui, iconos::chats, "Marcar como leído", TEXTO()).clicked() {
                *r = Some(Acc::Leido(true));
            }
        } else if item(ui, iconos::chats, "Marcar como no leído", TEXTO()).clicked() {
            *r = Some(Acc::Leido(false));
        }
    };
    let favorito = |ui: &mut Ui, r: &mut Option<Acc>| {
        if item(ui, corazon, if f.favorito { "Eliminar de Favoritos" } else { "Añadir a Favoritos" }, TEXTO()).clicked() {
            *r = Some(Acc::Favorito(!f.favorito));
        }
    };
    let lista = |ui: &mut Ui, r: &mut Option<Acc>| {
        submenu(ui, lista_icono, "Añadir a la lista", |ui| {
            if item_texto(ui, if f.favorito { "✓ Favoritos" } else { "Favoritos" }, TEXTO()).clicked() {
                *r = Some(Acc::Favorito(!f.favorito));
                ui.close();
            }
            for (i, (_, nombre, dentro)) in listas.iter().enumerate() {
                if item_texto(ui, &if *dentro { format!("✓ {nombre}") } else { nombre.clone() }, TEXTO()).clicked() {
                    *r = Some(Acc::EnLista(i, !dentro));
                    ui.close();
                }
            }
            ui.separator();
            if item(ui, iconos::mas, "Nueva lista", TEXTO()).clicked() {
                *r = Some(Acc::NuevaLista);
                ui.close();
            }
        });
    };
    let final_ = |ui: &mut Ui, r: &mut Option<Acc>| {
        if item(ui, menos_circulo, "Vaciar chat", TEXTO()).clicked() {
            *r = Some(Acc::Vaciar);
        }
        if f.es_grupo {
            if item(ui, iconos::salir, "Salir del grupo", ROJO()).clicked() {
                *r = Some(Acc::Salir);
            }
        } else if item(ui, iconos::papelera, "Eliminar chat", ROJO()).clicked() {
            *r = Some(Acc::Eliminar);
        }
    };

    if !f.es_grupo && !f.guardado && item(ui, iconos::agregar_contacto, "Añadir a contactos", TEXTO()).clicked() {
        r = Some(Acc::AnadirContacto);
    }
    if f.archivado {
        // Chat archivado: "Añadir a contactos" · "Desarchivar chat" · "Restringir chat" · "Marcar como no leído" ·
        // "Añadir a Favoritos" · "Añadir a la lista" ▸ · "Vaciar chat" · "Eliminar chat".
        if item(ui, iconos::archivar, "Desarchivar chat", TEXTO()).clicked() {
            r = Some(Acc::Archivar(false));
        }
        restringir(ui, &mut r);
        leido(ui, &mut r);
        favorito(ui, &mut r);
        lista(ui, &mut r);
        final_(ui, &mut r);
    } else {
        if !vista_restringidos && item(ui, iconos::archivar, "Archivar chat", TEXTO()).clicked() {
            r = Some(Acc::Archivar(true));
        }
        restringir(ui, &mut r);
        if f.silenciado {
            // "Desactivar silencio de notificaciones" con subtítulo gris.
            if item_doble(ui, iconos::campana, "Desactivar silencio de notificaciones", &texto_silencio(f.silencio_hasta)).clicked() {
                r = Some(Acc::Silenciar(0));
            }
        } else {
            submenu(ui, iconos::silenciado, "Silenciar notificaciones", |ui| {
                for (t, hasta) in opciones_silencio() {
                    if item_texto(ui, t, TEXTO()).clicked() {
                        r = Some(Acc::Silenciar(hasta));
                        ui.close();
                    }
                }
            });
        }
        if item(ui, iconos::fijar, if f.fijado { "Desfijar chat" } else { "Fijar chat" }, TEXTO()).clicked() {
            r = Some(Acc::Fijar(!f.fijado));
        }
        leido(ui, &mut r);
        favorito(ui, &mut r);
        lista(ui, &mut r);
        if !f.es_grupo && item(ui, prohibido, if f.bloqueado { "Desbloquear" } else { "Bloquear" }, TEXTO()).clicked() {
            r = Some(Acc::Bloquear(!f.bloqueado));
        }
        final_(ui, &mut r);
    }
    if r.is_some() {
        ui.close();
    }
    r
}

// ---------------------------------------------------------------------------
// Acciones sobre chats
// ---------------------------------------------------------------------------

/// Pide confirmación si la acción la necesita; si no, la ejecuta ya.
pub(crate) fn pedir_confirmacion(app: &mut App, ctx: &Context, ids: Vec<String>, acc: Acc) {
    let (nombre, alguno_archivado) = {
        let e = app.estado.lock().unwrap();
        let nombre = ids.first().map(|i| e.nombre_de(i)).unwrap_or_default();
        let arch = ids.iter().any(|i| e.datos.chats.get(i).map(|c| c.archivado).unwrap_or(false));
        (nombre, arch)
    };
    let n = ids.len();
    let textos: Option<(String, String, String)> = match acc {
        Acc::Bloquear(true) => Some((
            format!("¿Bloquear a {nombre}?"),
            "Los contactos bloqueados no podrán llamarte ni enviarte mensajes.".into(),
            "Bloquear".into(),
        )),
        Acc::Bloquear(false) => Some((format!("¿Desbloquear a {nombre}?"), String::new(), "Desbloquear".into())),
        Acc::Vaciar if n == 1 => Some(("¿Vaciar este chat?".into(), "Se eliminarán todos los mensajes de este chat.".into(), "Vaciar chat".into())),
        Acc::Vaciar => Some((format!("¿Vaciar {n} chats?"), "Se eliminarán todos los mensajes de los chats seleccionados.".into(), "Vaciar chats".into())),
        Acc::Eliminar if n == 1 => Some(("¿Eliminar este chat?".into(), "Los mensajes se eliminarán de este dispositivo.".into(), "Eliminar chat".into())),
        Acc::Eliminar => Some((format!("¿Eliminar {n} chats?"), "Los mensajes se eliminarán de este dispositivo.".into(), "Eliminar chats".into())),
        Acc::Salir => Some((
            format!("¿Salir del grupo \"{nombre}\"?"),
            "Solo los admins del grupo recibirán una notificación de que saliste del grupo.".into(),
            "Salir del grupo".into(),
        )),
        Acc::Restringir(true) if alguno_archivado => Some((
            "¿Restringir este chat?".into(),
            "Este chat se desarchivará y se moverá a Chats restringidos.".into(),
            "Restringir chat".into(),
        )),
        Acc::CerrarSesion => Some((
            "¿Cerrar sesión?".into(),
            "Tendrás que volver a escanear el código QR para usar WhatsApp en este equipo. Los chats se borrarán de este equipo; en tu teléfono siguen igual.".into(),
            "Cerrar sesión".into(),
        )),
        Acc::NoDestacar => Some(("¿No destacar ningún mensaje?".into(), String::new(), "No destacar ninguno".into())),
        _ => None,
    };
    match textos {
        Some((titulo, cuerpo, boton)) => guardar(ctx, "chats-confirmar", Some(Confirmar { ids, acc, titulo, cuerpo, boton })),
        None => ejecutar(app, ctx, &ids, acc),
    }
}

/// Aplica la acción en local y la manda al servidor.
fn ejecutar(app: &mut App, ctx: &Context, ids: &[String], acc: Acc) {
    match acc {
        Acc::Favorito(si) => {
            for id in ids {
                poner_favorito(app, id, si);
            }
            return;
        }
        Acc::EnLista(i, dentro) => {
            let id = crate::listas::visibles(&app.estado.lock().unwrap()).nth(i).map(|l| l.id.clone());
            for chat in ids {
                if let Some(id) = &id {
                    super::listas::alternar(app, id, chat, dentro);
                }
            }
            return;
        }
        Acc::NuevaLista => {
            super::listas::nueva(ids);
            return;
        }
        Acc::AnadirContacto => {
            if let Some(id) = ids.first() {
                let numero: String = id.split('@').next().unwrap_or("").chars().filter(|c| c.is_ascii_digit()).collect();
                guardar(ctx, "contacto-telefono", numero);
                guardar(ctx, "contacto-pais", String::new());
                guardar(ctx, "contacto-con-telefono", true);
                abrir_vista(ctx, Vista::NuevoContacto);
            }
            return;
        }
        Acc::CerrarSesion => {
            app.enviar(Comando::CerrarSesion);
            return;
        }
        Acc::NoDestacar => {
            let mut quitar = Vec::new();
            {
                let mut e = app.estado.lock().unwrap();
                for (chat_id, c) in e.datos.chats.iter_mut() {
                    for m in c.mensajes.iter_mut().filter(|m| m.destacado) {
                        m.destacado = false;
                        quitar.push(Comando::Destacar {
                            chat: chat_id.clone(),
                            id: m.id.clone(),
                            autor_jid: m.autor_jid.clone(),
                            de_mi: m.de_mi,
                            destacar: false,
                        });
                    }
                }
                e.sucio = true;
            }
            for c in quitar {
                app.enviar(c);
            }
            return;
        }
        Acc::Leido(true) => {
            // Confirmaciones de lectura + "marcar como leído" sincronizado con el teléfono.
            let mut por_enviar = Vec::new();
            {
                let mut e = app.estado.lock().unwrap();
                for id in ids {
                    if let Some(c) = e.datos.chats.get_mut(id) {
                        let mensajes: Vec<(String, String)> = c
                            .mensajes
                            .iter()
                            .rev()
                            .filter(|m| !m.de_mi)
                            .take(c.no_leidos.min(50) as usize)
                            .map(|m| (m.id.clone(), m.autor_jid.clone()))
                            .collect();
                        c.no_leidos = 0;
                        por_enviar.push((id.clone(), mensajes));
                    }
                }
                e.sucio = true;
            }
            for (id, mensajes) in por_enviar {
                for (m, _) in &mensajes {
                    app.leidos_enviados.insert(m.clone());
                }
                if !mensajes.is_empty() {
                    app.enviar(Comando::MarcarLeido { chat: id.clone(), mensajes });
                }
                app.enviar(Comando::AccionChat { chat: id, accion: AccionChat::MarcarLeido(true) });
            }
            return;
        }
        _ => {}
    }

    // Acciones por chat que cambian el estado local y van al servidor.
    if let Acc::Fijar(true) = acc {
        let fijados = app.estado.lock().unwrap().chats_ordenados().iter().filter(|c| c.fijado && !c.archivado).count();
        if fijados >= 3 {
            aviso(app, "Solo puedes fijar hasta 3 chats");
            return;
        }
    }
    let mut comandos = Vec::new();
    {
        let mut e = app.estado.lock().unwrap();
        for id in ids {
            match acc {
                Acc::Bloquear(si) => {
                    let ya = e.bloqueados.iter().any(|b| b == id);
                    if si && !ya {
                        e.bloqueados.push(id.clone());
                    } else if !si {
                        e.bloqueados.retain(|b| b != id);
                    }
                    comandos.push(Comando::Bloquear { jid: id.clone(), bloquear: si });
                    continue;
                }
                // Vaciar / eliminar / salir: el borrado local lo hace la conexión al confirmarlo el servidor.
                Acc::Vaciar => {
                    comandos.push(Comando::VaciarChat { chat: id.clone() });
                    continue;
                }
                Acc::Eliminar => {
                    if e.abierto.as_deref() == Some(id.as_str()) {
                        e.abierto = None;
                    }
                    comandos.push(Comando::EliminarChat { chat: id.clone() });
                    continue;
                }
                Acc::Salir => {
                    comandos.push(Comando::SalirGrupo { jid: id.clone() });
                    continue;
                }
                _ => {}
            }
            let Some(c) = e.datos.chats.get_mut(id) else { continue };
            let a = match acc {
                Acc::Archivar(v) => {
                    c.archivado = v;
                    if v {
                        c.fijado = false;
                    }
                    AccionChat::Archivar(v)
                }
                Acc::Fijar(v) => {
                    c.fijado = v;
                    AccionChat::Fijar(v)
                }
                Acc::Silenciar(v) => {
                    c.silenciar(v);
                    AccionChat::Silenciar(v)
                }
                Acc::Restringir(v) => {
                    c.bloqueado = v;
                    if v {
                        c.archivado = false;
                    }
                    AccionChat::Restringir(v)
                }
                Acc::Leido(_) => {
                    c.no_leidos = c.no_leidos.max(1);
                    AccionChat::MarcarLeido(false)
                }
                _ => continue,
            };
            comandos.push(Comando::AccionChat { chat: id.clone(), accion: a });
        }
        e.sucio = true;
    }
    for c in comandos {
        app.enviar(c);
    }
}

/// Diálogo modal de confirmación (oscurece toda la ventana).
fn modal_confirmar(app: &mut App, ctx: &Context) {
    let Some(Some(c)) = leer::<Option<Confirmar>>(ctx, "chats-confirmar") else { return };
    let mut cancelar = capas::esc(ctx, capas::CONFIRMAR);
    let mut aceptar = false;
    let pantalla = ctx.content_rect();
    egui::Area::new(Id::new("chats-modal")).order(egui::Order::Tooltip).fixed_pos(pantalla.min).show(ctx, |ui| {
        let (rect, fondo) = ui.allocate_exact_size(pantalla.size(), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, Color32::from_black_alpha(150));
        let ancho = 460.0;
        let g_tit = p.layout(c.titulo.clone(), fuente(20.0), TEXTO(), ancho - 56.0);
        let g_cuerpo = (!c.cuerpo.is_empty()).then(|| p.layout(c.cuerpo.clone(), fuente(14.5), GRIS(), ancho - 56.0));
        let alto = 28.0 + g_tit.size().y + g_cuerpo.as_ref().map(|g| g.size().y + 14.0).unwrap_or(0.0) + 92.0;
        let caja = Rect::from_center_size(rect.center(), vec2(ancho, alto));
        let _bloqueo = ui.interact(caja, ui.id().with("modal-caja"), Sense::click());
        if fondo.clicked() {
            cancelar = true;
        }
        p.rect_filled(caja, 16.0, FONDO_RIEL());
        let mut yy = caja.top() + 28.0;
        let h_tit = g_tit.size().y;
        p.galley(pos2(caja.left() + 28.0, yy), g_tit, TEXTO());
        yy += h_tit + 14.0;
        if let Some(g) = g_cuerpo {
            p.galley(pos2(caja.left() + 28.0, yy), g, GRIS());
        }
        let ancho_boton = (p.layout_no_wrap(c.boton.clone(), negrita(14.5), TEXTO()).size().x + 40.0).max(110.0);
        let b_ok = Rect::from_min_size(pos2(caja.right() - 24.0 - ancho_boton, caja.bottom() - 24.0 - 40.0), vec2(ancho_boton, 40.0));
        let b_cancelar = Rect::from_min_size(pos2(b_ok.left() - 12.0 - 110.0, b_ok.top()), vec2(110.0, 40.0));
        if pildora(ui, b_cancelar, "modal-cancelar", FONDO_RIEL(), "Cancelar", VERDE(), Some(super::BORDE())).clicked() {
            cancelar = true;
        }
        let peligro = matches!(c.acc, Acc::Bloquear(true) | Acc::Vaciar | Acc::Eliminar | Acc::Salir | Acc::CerrarSesion);
        if pildora(ui, b_ok, "modal-ok", if peligro { ROJO() } else { VERDE() }, &c.boton, FONDO(), None).clicked() {
            aceptar = true;
        }
    });
    if aceptar {
        guardar(ctx, "chats-confirmar", None::<Confirmar>);
        ejecutar(app, ctx, &c.ids, c.acc);
    } else if cancelar {
        guardar(ctx, "chats-confirmar", None::<Confirmar>);
    }
}

// ---------------------------------------------------------------------------
// Chats restringidos: código secreto (§12)
// ---------------------------------------------------------------------------

/// Ventanita del código secreto. Modo 1: configurar (y entrar luego); modo 2: cambiarlo.
fn popup_codigo(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let modo = leer::<u8>(&ctx, "popup-codigo").unwrap_or(0);
    if modo == 0 {
        return;
    }
    // Si ya llegó el código del teléfono, no hay nada que configurar aquí.
    if app.estado.lock().unwrap().datos.codigo_telefono.is_some() {
        let r = ui.max_rect();
        let mut cerrar = capas::esc(&ctx, capas::DIALOGO);
        egui::Area::new(Id::new("area-codigo")).order(egui::Order::Foreground).fixed_pos(pos2(r.left() + 20.0, r.top() + 60.0)).show(&ctx, |ui| {
            egui::Frame::new().fill(FONDO_RIEL()).corner_radius(12).inner_margin(egui::Margin::same(18)).show(ui, |ui| {
                ui.set_width(r.width() - 76.0);
                ui.label(egui::RichText::new("Código secreto").font(negrita(17.0)).color(TEXTO()));
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "Usa el mismo código secreto de tu teléfono: escríbelo en el buscador de chats para ver \
                         los chats restringidos. Para cambiarlo, hazlo en WhatsApp de tu teléfono \
                         (Ajustes de chats restringidos).",
                    )
                    .font(fuente(14.0))
                    .color(GRIS()),
                );
                ui.add_space(10.0);
                if ui.add(egui::Button::new(egui::RichText::new("Entendido").color(Color32::BLACK)).fill(VERDE()).corner_radius(18)).clicked() {
                    cerrar = true;
                }
            });
        });
        if cerrar {
            guardar(&ctx, "popup-codigo", 0u8);
        }
        return;
    }
    let actual = app.estado.lock().unwrap().datos.codigo_restringidos.clone();
    let mut viejo: String = leer(&ctx, "codigo-viejo").unwrap_or_default();
    let mut nuevo: String = leer(&ctx, "codigo-nuevo").unwrap_or_default();
    let mut error: bool = leer(&ctx, "codigo-error").unwrap_or(false);
    let r = ui.max_rect();
    let mut cerrar = capas::esc(&ctx, capas::DIALOGO);
    let mut guardado = false;
    egui::Area::new(Id::new("area-codigo")).order(egui::Order::Foreground).fixed_pos(pos2(r.left() + 20.0, r.top() + 60.0)).show(&ctx, |ui| {
        egui::Frame::new().fill(FONDO_RIEL()).corner_radius(12).inner_margin(egui::Margin::same(18)).show(ui, |ui| {
            ui.set_width(r.width() - 76.0);
            if modo == 1 || actual.is_empty() {
                ui.label(egui::RichText::new("Ingresa tu código secreto").font(negrita(17.0)).color(TEXTO()));
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "Escribe el mismo código secreto que usas para los chats restringidos en tu teléfono. \
                         Este dispositivo lo recordará para abrirlos con él. Si aún no tienes uno, créalo en \
                         WhatsApp de tu teléfono: Ajustes de chats restringidos.",
                    )
                    .font(fuente(14.0))
                    .color(GRIS()),
                );
                if ui.link(egui::RichText::new("Más información").color(VERDE())).clicked() {
                    let _ = open::that_detached("https://faq.whatsapp.com/");
                }
                ui.add_space(8.0);
            } else {
                ui.label(egui::RichText::new("Cambiar código secreto").font(negrita(17.0)).color(TEXTO()));
                ui.add_space(8.0);
                campo_clave(ui, &mut viejo, "Ingresa tu código secreto");
                if error {
                    ui.label(egui::RichText::new("Ese no es el código secreto correcto. Vuelve a intentarlo.").font(fuente(13.0)).color(ROJO()));
                }
                ui.add_space(6.0);
            }
            let pista = if modo == 1 || actual.is_empty() { "Ingresa tu código secreto" } else { "Nuevo código secreto" };
            let resp = campo_clave(ui, &mut nuevo, pista);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let valido = !nuevo.trim().is_empty();
                if super::adjuntar::boton_verde(ui, "Guardar", valido) || (valido && resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    if modo == 2 && !actual.is_empty() && viejo.trim() != actual {
                        error = true;
                    } else {
                        let mut e = app.estado.lock().unwrap();
                        e.datos.codigo_restringidos = nuevo.trim().to_string();
                        e.sucio = true;
                        guardado = true;
                        cerrar = true;
                    }
                }
                if super::adjuntar::boton_plano(ui, "Cancelar").clicked() {
                    cerrar = true;
                }
            });
        });
    });
    if cerrar {
        guardar(&ctx, "popup-codigo", 0u8);
        guardar(&ctx, "codigo-viejo", String::new());
        guardar(&ctx, "codigo-nuevo", String::new());
        guardar(&ctx, "codigo-error", false);
        if guardado && modo == 1 {
            app.ver_restringidos = true;
            app.busqueda.clear();
        }
    } else {
        guardar(&ctx, "codigo-viejo", viejo);
        guardar(&ctx, "codigo-nuevo", nuevo);
        guardar(&ctx, "codigo-error", error);
    }
}

// ---------------------------------------------------------------------------
// Mensajes destacados (§2.5)
// ---------------------------------------------------------------------------

struct Destacado {
    chat: String,
    chat_nombre: String,
    remitente: String,
    m: Mensaje,
}

fn destacados(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    if cabecera(ui, "Mensajes destacados") {
        abrir_vista(&ctx, Vista::Lista);
        return;
    }
    let rm = boton_icono(ui, pos2(r.right() - 32.0, r.top() + 32.0), 18.0, "menu-destacados", |p, c, col| iconos::menu(p, c, 22.0, col));
    let rm = rm.on_hover_text("Menú");
    let mut no_destacar = false;
    egui::Popup::menu(&rm).show(|ui| {
        if item_texto(ui, "No destacar ninguno", TEXTO()).clicked() {
            no_destacar = true;
            ui.close();
        }
    });
    if no_destacar {
        pedir_confirmacion(app, &ctx, Vec::new(), Acc::NoDestacar);
    }

    let mut busqueda: String = leer(&ctx, "destacados-busqueda").unwrap_or_default();
    let busc = Rect::from_min_size(pos2(r.left() + 20.0, r.top() + 66.0), vec2(r.width() - 40.0, 40.0));
    buscador(ui, busc, &mut busqueda, "Buscar", "busqueda-destacados");
    let filtro = super::sin_tildes(&busqueda.trim());
    guardar(&ctx, "destacados-busqueda", busqueda);

    let lista: Vec<Destacado> = {
        let e = app.estado.lock().unwrap();
        let mut v: Vec<Destacado> = Vec::new();
        for (id, c) in &e.datos.chats {
            let chat_nombre = e.nombre_de(id);
            for m in c.mensajes.iter().filter(|m| m.destacado && !m.eliminado) {
                let remitente = if m.de_mi {
                    "Tú".to_string()
                } else if id.ends_with("@g.us") {
                    if !m.autor_jid.is_empty() { e.nombre_de(&m.autor_jid) } else { m.autor.clone() }
                } else {
                    chat_nombre.clone()
                };
                if !filtro.is_empty()
                    && !super::sin_tildes(&m.texto).contains(&filtro)
                    && !super::sin_tildes(&chat_nombre).contains(&filtro)
                    && !super::sin_tildes(&remitente).contains(&filtro)
                {
                    continue;
                }
                v.push(Destacado { chat: id.clone(), chat_nombre: chat_nombre.clone(), remitente, m: m.clone() });
            }
        }
        v.sort_by(|a, b| b.m.ts.cmp(&a.m.ts));
        v
    };

    let cuerpo = Rect::from_min_max(pos2(r.left(), r.top() + 118.0), r.max);
    let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(cuerpo));
    let mut abrir = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut hija, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let ancho = ui.available_width();
        if lista.is_empty() {
            ui.add_space(60.0);
            let t = if filtro.is_empty() { "No hay mensajes destacados" } else { "No se encontraron mensajes destacados" };
            let g = ui.painter().layout(t.to_string(), fuente(14.5), GRIS(), ancho - 60.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ancho, g.size().y), Sense::hover());
            ui.painter().galley(pos2(rect.center().x - g.size().x / 2.0, rect.top()), g, GRIS());
            return;
        }
        for d in &lista {
            // Burbuja: texto o etiqueta del archivo.
            let texto = match d.m.media.as_ref().map(|x| x.tipo) {
                Some(t) => {
                    let base = etiqueta_media(t);
                    if d.m.texto.is_empty() { base.to_string() } else { format!("{base}: {}", d.m.texto) }
                }
                None => d.m.texto.clone(),
            };
            let max_txt = ancho * 0.72;
            let g = ui.painter().layout(texto, fuente(14.5), TEXTO(), max_txt);
            let hora = hora_corta(d.m.ts);
            let g_hora = ui.painter().layout_no_wrap(hora, fuente(11.0), GRIS());
            let ancho_burbuja = (g.size().x.max(g_hora.size().x + 40.0) + 20.0).max(90.0);
            let alto_burbuja = g.size().y + 30.0;
            let (rect, resp) = ui.allocate_exact_size(vec2(ancho, alto_burbuja + 48.0), Sense::click());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let p = ui.painter();
            if resp.hovered() {
                p.rect_filled(rect.shrink2(vec2(6.0, 1.0)), 8.0, HOVER());
            }
            // Línea "Remitente ▸ Chat" + fecha + ">".
            let y1 = rect.top() + 18.0;
            let fecha = fecha_local(d.m.ts).map(|t| t.format("%d/%m/%Y").to_string()).unwrap_or_default();
            let g_fecha = p.layout_no_wrap(fecha, fuente(12.5), GRIS());
            let x_fecha = rect.right() - 40.0 - g_fecha.size().x;
            p.galley(pos2(x_fecha, y1 - g_fecha.size().y / 2.0), g_fecha, GRIS());
            chevron_derecha(p, pos2(rect.right() - 24.0, y1), 12.0, GRIS_ICONO());
            let cabeza = if d.remitente == d.chat_nombre { d.remitente.clone() } else { format!("{} ▸ {}", d.remitente, d.chat_nombre) };
            pintar_linea(ui, pos2(rect.left() + 20.0, y1 - 10.0), &cabeza, fuente(14.5), TEXTO(), x_fecha - rect.left() - 30.0);
            // Burbuja.
            let x_b = if d.m.de_mi { rect.right() - 20.0 - ancho_burbuja } else { rect.left() + 20.0 };
            let b = Rect::from_min_size(pos2(x_b, rect.top() + 34.0), vec2(ancho_burbuja, alto_burbuja));
            let p = ui.painter();
            p.rect_filled(b, 8.0, if d.m.de_mi { BURBUJA_MIA() } else { BURBUJA_OTRO() });
            p.galley(pos2(b.left() + 10.0, b.top() + 6.0), g, TEXTO());
            let ancho_hora = g_hora.size().x;
            let y_hora = b.bottom() - 12.0;
            let mut xh = b.right() - 8.0;
            if d.m.de_mi {
                let col = if d.m.envio >= 3 { AZUL_VISTO() } else { GRIS() };
                if d.m.envio >= 2 {
                    iconos::doble_check(p, pos2(xh - 8.0, y_hora), 15.0, col);
                } else {
                    iconos::check(p, pos2(xh - 8.0, y_hora), 14.0, col);
                }
                xh -= 20.0;
            }
            p.galley(pos2(xh - ancho_hora, y_hora - g_hora.size().y / 2.0), g_hora, GRIS());
            estrella(p, pos2(xh - ancho_hora - 9.0, y_hora), 11.0, GRIS());
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                abrir = Some(d.chat.clone());
            }
        }
        ui.add_space(12.0);
    });
    if let Some(id) = abrir {
        abrir_vista(&ctx, Vista::Lista);
        app.abrir_chat(&id);
    }
}

// ---------------------------------------------------------------------------
// Bloqueo de aplicación (§2.7)
// ---------------------------------------------------------------------------

fn bloqueo_app(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    if cabecera(ui, "Bloqueo de aplicación") {
        guardar(&ctx, "bloqueo-form", 0u8);
        abrir_vista(&ctx, Vista::Lista);
        return;
    }
    let (clave, mut minutos) = {
        let e = app.estado.lock().unwrap();
        (e.datos.bloqueo_app.clone(), e.datos.bloqueo_minutos)
    };
    let minutos_antes = minutos;
    let mut nueva_clave: Option<Option<ClaveApp>> = None;
    // 0 = sin formulario, 1 = crear contraseña, 2 = pedir contraseña para desactivar.
    let mut form: u8 = leer(&ctx, "bloqueo-form").unwrap_or(0);
    let mut c1: String = leer(&ctx, "bloqueo-c1").unwrap_or_default();
    let mut c2: String = leer(&ctx, "bloqueo-c2").unwrap_or_default();
    let mut error: String = leer(&ctx, "bloqueo-error").unwrap_or_default();

    let cuerpo = Rect::from_min_max(pos2(r.left(), r.top() + 64.0), r.max);
    let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(cuerpo));
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut hija, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let ancho = ui.available_width();
        // Ilustración: logo de WhatsApp con candado.
        let (rect, _) = ui.allocate_exact_size(vec2(ancho, 170.0), Sense::hover());
        let p = ui.painter();
        let c = rect.center();
        p.circle_filled(c, 62.0, Color32::from_rgb(0x10, 0x3d, 0x2e));
        p.circle_filled(c, 38.0, VERDE());
        iconos::llamada(p, c, 34.0, Color32::WHITE);
        let cc = pos2(c.x + 40.0, c.y + 36.0);
        p.circle_filled(cc, 22.0, FONDO_RIEL());
        iconos::candado(p, cc, 24.0, VERDE());

        let texto = |ui: &mut Ui, t: &str, f: FontId, col: Color32, sangria: f32| {
            let g = ui.painter().layout(t.to_string(), f, col, ancho - sangria - 30.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ancho, g.size().y + 6.0), Sense::hover());
            ui.painter().galley(pos2(rect.left() + sangria, rect.top()), g, col);
        };
        texto(ui, "Bloquea con una contraseña", negrita(17.0), TEXTO(), 30.0);
        ui.add_space(6.0);
        texto(
            ui,
            "Puedes bloquear WhatsApp Web en lugar de cerrar sesión, para que sea más fácil volver a acceder más tarde.",
            fuente(14.0),
            GRIS(),
            30.0,
        );
        let g = ui.painter().layout_no_wrap("Más información".into(), fuente(14.0), VERDE());
        let (rect, _) = ui.allocate_exact_size(vec2(ancho, g.size().y + 14.0), Sense::hover());
        let r_txt = Rect::from_min_size(pos2(rect.left() + 30.0, rect.top()), g.size());
        ui.painter().galley(r_txt.min, g, VERDE());
        if ui.interact(r_txt, ui.id().with("mas-info-bloqueo"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            let _ = open::that_detached("https://faq.whatsapp.com/");
        }
        ui.painter().hline((rect.left() + 30.0)..=(rect.right() - 30.0), rect.bottom() - 2.0, Stroke::new(1.0, DIVISOR()));

        // Interruptor.
        let (rect, resp) = ui.allocate_exact_size(vec2(ancho, 60.0), Sense::click());
        ui.painter().text(pos2(rect.left() + 30.0, rect.center().y), Align2::LEFT_CENTER, "Activar bloqueo de aplicación", fuente(15.5), TEXTO());
        let encendido = clave.is_some() || form == 1;
        let sw = interruptor(ui, pos2(rect.right() - 50.0, rect.center().y), encendido, "sw-bloqueo");
        if resp.clicked() || sw.clicked() {
            form = if clave.is_some() { 2 } else if form == 1 { 0 } else { 1 };
            c1.clear();
            c2.clear();
            error.clear();
        }

        // Formulario.
        if form != 0 {
            ui.add_space(4.0);
            let mut campos = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(ui.max_rect().left() + 30.0, ui.cursor().top()), vec2(ancho - 60.0, 260.0))));
            campos.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let mut enviar = false;
            if form == 1 {
                campos.label(egui::RichText::new("Crea una contraseña").font(negrita(15.0)).color(TEXTO()));
                campo_clave(&mut campos, &mut c1, "Contraseña");
                let r2 = campo_clave(&mut campos, &mut c2, "Confirma la contraseña");
                enviar |= r2.lost_focus() && campos.input(|i| i.key_pressed(egui::Key::Enter));
            } else {
                campos.label(egui::RichText::new("Ingresa tu contraseña para desactivar el bloqueo de aplicación").font(fuente(14.0)).color(GRIS()));
                let r1 = campo_clave(&mut campos, &mut c1, "Contraseña");
                enviar |= r1.lost_focus() && campos.input(|i| i.key_pressed(egui::Key::Enter));
            }
            if !error.is_empty() {
                campos.label(egui::RichText::new(error.as_str()).font(fuente(13.0)).color(ROJO()));
            }
            campos.horizontal(|ui| {
                let t = if form == 1 { "Aceptar" } else { "Desactivar" };
                if super::adjuntar::boton_verde(ui, t, true) {
                    enviar = true;
                }
                if super::adjuntar::boton_plano(ui, "Cancelar").clicked() {
                    form = 0;
                    error.clear();
                }
            });
            if enviar && form == 1 {
                if c1.chars().count() < 6 {
                    error = "La contraseña debe tener al menos 6 caracteres.".into();
                } else if c1 != c2 {
                    error = "Las contraseñas no coinciden.".into();
                } else {
                    match ClaveApp::nueva(&c1) {
                        Ok(c) => {
                            nueva_clave = Some(Some(c));
                            form = 0;
                            error.clear();
                        }
                        Err(e) => error = e,
                    }
                }
            } else if enviar && form == 2 {
                if clave.as_ref().is_some_and(|c| c.coincide(&c1)) {
                    nueva_clave = Some(None);
                    form = 0;
                    error.clear();
                } else {
                    error = "Contraseña incorrecta. Vuelve a intentarlo.".into();
                }
            }
            let usado = campos.min_rect().height();
            ui.add_space(usado + 12.0);
        }

        // Bloqueo automático por inactividad.
        if clave.is_some() {
            ui.add_space(6.0);
            texto(ui, "Bloquear automáticamente tras", fuente(15.0), TEXTO(), 30.0);
            // En el panel estrecho no caben todas en una fila: las que sobran pasan a la siguiente.
            let origen = pos2(ui.cursor().left() + 30.0, ui.cursor().top() + 4.0);
            let derecha = ui.cursor().left() + ancho - 30.0;
            let mut p = origen;
            for (m, t) in [(0u32, "Nunca"), (1, "1 min"), (15, "15 min"), (60, "1 hora"), (240, "4 horas")] {
                if p.x > origen.x && p.x + ancho_chip(ui, t) > derecha {
                    p = pos2(origen.x, p.y + 38.0);
                }
                let resp = chip(ui, p, t, minutos == m, ("bloqueo-min", m));
                if resp.clicked() {
                    minutos = m;
                }
                p.x = resp.rect.right() + 6.0;
            }
            ui.allocate_exact_size(vec2(ancho, p.y - origen.y + 42.0), Sense::hover());
        }

        ui.add_space(8.0);
        texto(ui, "Cuando el bloqueo de la aplicación está activado, puedes bloquear WhatsApp Web desde el menú Chats.", fuente(13.5), GRIS(), 30.0);
        ui.add_space(8.0);
        texto(
            ui,
            "No recibirás notificaciones cuando WhatsApp Web esté bloqueado. El bloqueo de la aplicación se restablecerá si cierras sesión.",
            fuente(13.5),
            GRIS(),
            30.0,
        );
    });
    if form == 0 {
        c1.clear();
        c2.clear();
    }
    if nueva_clave.is_some() || minutos != minutos_antes {
        let mut e = app.estado.lock().unwrap();
        if let Some(c) = nueva_clave {
            e.datos.bloqueo_app = c;
        }
        e.datos.bloqueo_minutos = minutos;
        e.sucio = true;
    }
    guardar(&ctx, "bloqueo-form", form);
    guardar(&ctx, "bloqueo-c1", c1);
    guardar(&ctx, "bloqueo-c2", c2);
    guardar(&ctx, "bloqueo-error", error);
}

/// Pantalla completa de "aplicación bloqueada" (pide la contraseña).
/// Pantalla de contraseña: tapa toda la app (la llama `App::ui`, que no dibuja nada más).
pub(crate) fn pantalla_bloqueo(app: &mut App, ctx: &Context) {
    let Some(guardada) = app.estado.lock().unwrap().datos.bloqueo_app.clone() else {
        app.estado.lock().unwrap().bloqueada = false;
        return;
    };
    let mut clave: String = leer(ctx, "bloqueo-intento").unwrap_or_default();
    let mut error: bool = leer(ctx, "bloqueo-intento-error").unwrap_or(false);
    let mut abrir = false;
    let mut salir = false;
    let pantalla = ctx.content_rect();
    egui::Area::new(Id::new("pantalla-bloqueo")).order(egui::Order::Foreground).fixed_pos(pantalla.min).show(ctx, |ui| {
        let (rect, _) = ui.allocate_exact_size(pantalla.size(), Sense::click());
        ui.painter().rect_filled(rect, 0.0, FONDO());
        let c = pos2(rect.center().x, rect.center().y - 110.0);
        ui.painter().circle_filled(c, 44.0, Color32::from_rgb(0x10, 0x3d, 0x2e));
        iconos::candado(ui.painter(), c, 40.0, VERDE());
        let caja = Rect::from_center_size(pos2(rect.center().x, rect.center().y + 40.0), vec2(360.0, 200.0));
        let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(caja));
        hija.vertical_centered(|ui| {
            ui.label(egui::RichText::new("WhatsApp está bloqueado").font(negrita(20.0)).color(TEXTO()));
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Ingresa tu contraseña para desbloquear WhatsApp Web.").font(fuente(14.0)).color(GRIS()));
            ui.add_space(12.0);
            let resp = ui.scope(|ui| {
                ui.set_max_width(300.0);
                campo_clave(ui, &mut clave, "Contraseña")
            }).inner;
            if !resp.has_focus() && !resp.lost_focus() {
                resp.request_focus();
            }
            if error {
                ui.label(egui::RichText::new("Contraseña incorrecta. Vuelve a intentarlo.").font(fuente(13.0)).color(ROJO()));
            }
            ui.add_space(10.0);
            if super::adjuntar::boton_verde(ui, "Desbloquear", !clave.is_empty()) || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                abrir = true;
            }
            ui.add_space(14.0);
            if ui.link(egui::RichText::new("¿Olvidaste la contraseña? Cerrar sesión").color(VERDE())).clicked() {
                salir = true;
            }
        });
    });
    if abrir {
        if guardada.coincide(&clave) {
            app.estado.lock().unwrap().bloqueada = false;
            clave.clear();
            error = false;
        } else {
            error = true;
            // Se vuelve a escribir desde cero, como en WhatsApp Web.
            clave.clear();
        }
    }
    if salir {
        pedir_confirmacion(app, ctx, Vec::new(), Acc::CerrarSesion);
    }
    modal_confirmar(app, ctx);
    guardar(ctx, "bloqueo-intento", clave);
    guardar(ctx, "bloqueo-intento-error", error);
}

// ---------------------------------------------------------------------------
// Selector "Añadir a Favoritos"
// ---------------------------------------------------------------------------

fn elegir_favoritos(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    if cabecera(ui, "Añadir a Favoritos") {
        abrir_vista(&ctx, Vista::Lista);
        return;
    }
    let mut busqueda: String = leer(&ctx, "favoritos-busqueda").unwrap_or_default();
    let busc = Rect::from_min_size(pos2(r.left() + 20.0, r.top() + 66.0), vec2(r.width() - 40.0, 40.0));
    buscador(ui, busc, &mut busqueda, "Buscar un chat", "busqueda-favoritos");
    let filtro = super::sin_tildes(&busqueda.trim());
    guardar(&ctx, "favoritos-busqueda", busqueda);
    let antes = favoritos(app);
    let mut favs = antes.clone();
    let chats: Vec<(String, String)> = {
        let e = app.estado.lock().unwrap();
        e.chats_ordenados()
            .iter()
            .map(|c| (c.id.clone(), e.nombre_de(&c.id)))
            .filter(|(id, n)| filtro.is_empty() || super::sin_tildes(&n).contains(&filtro) || id.contains(&filtro))
            .collect()
    };
    let cuerpo = Rect::from_min_max(pos2(r.left(), r.top() + 118.0), pos2(r.right(), r.bottom() - 80.0));
    let mut hija = ui.new_child(egui::UiBuilder::new().max_rect(cuerpo));
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut hija, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let ancho = ui.available_width();
        for (id, nombre) in &chats {
            let (rect, resp) = ui.allocate_exact_size(vec2(ancho, 64.0), Sense::click());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            if resp.hovered() {
                ui.painter().rect_filled(rect.shrink2(vec2(10.0, 2.0)), 10.0, HOVER());
            }
            casilla(ui.painter(), pos2(rect.left() + 32.0, rect.center().y), favs.contains(id));
            app.dibujar_avatar(ui, pos2(rect.left() + 82.0, rect.center().y), 22.0, id);
            pintar_linea(ui, pos2(rect.left() + 118.0, rect.center().y - 10.0), nombre, fuente(16.0), TEXTO(), rect.width() - 140.0);
            if resp.clicked() && !favs.remove(id) {
                favs.insert(id.clone());
            }
        }
    });
    for id in favs.symmetric_difference(&antes) {
        poner_favorito(app, id, favs.contains(id));
    }
    if boton_ok(ui, pos2(r.center().x, r.bottom() - 44.0), "ok-favoritos").clicked() {
        guardar(&ctx, "filtro-favoritos", true);
        abrir_vista(&ctx, Vista::Lista);
    }
}

// ---------------------------------------------------------------------------
// Dibujo de una fila
// ---------------------------------------------------------------------------

fn etiqueta_media(t: TipoMedia) -> &'static str {
    match t {
        TipoMedia::Imagen => "Foto",
        TipoMedia::Sticker => "Sticker",
        TipoMedia::Video => "Video",
        TipoMedia::NotaVoz => "Mensaje de voz",
        TipoMedia::Audio => "Audio",
        TipoMedia::Documento => "Documento",
    }
}

/// Pinta textos e indicadores de una fila de chat. `dx` desplaza todo (modo selección);
/// `flecha` dibuja la ▾ del menú al final de la línea 2.
/// Fila de un mensaje encontrado: chat, fecha y el trozo con lo buscado resaltado.
fn dibujar_hallado(ui: &Ui, rect: Rect, m: &super::buscar::Encontrado, encima: bool) {
    let p = ui.painter();
    if encima {
        p.rect_filled(rect.shrink2(vec2(10.0, 2.0)), 10.0, HOVER());
    }
    let (x, derecha) = (rect.left() + 30.0, rect.right() - 36.0);
    let g = p.layout_no_wrap(hora_lista(m.ts), fuente(12.0), GRIS());
    let ancho_hora = g.size().x;
    p.galley(pos2(derecha - ancho_hora, rect.top() + 13.0), g, GRIS());
    pintar_linea(ui, pos2(x, rect.top() + 10.0), &m.nombre, fuente(15.5), TEXTO(), derecha - x - ancho_hora - 10.0);
    let mut job = LayoutJob::default();
    let gris = TextFormat::simple(fuente(13.5), GRIS());
    if !m.autor.is_empty() {
        job.append(&format!("{}: ", m.autor), 0.0, gris.clone());
    }
    job.append(&m.antes, 0.0, gris.clone());
    job.append(&m.hallado, 0.0, TextFormat::simple(negrita(13.5), VERDE()));
    job.append(&m.despues, 0.0, gris);
    job.wrap = egui::text::TextWrapping::truncate_at_width(derecha - x);
    let g = p.layout_job(job);
    p.galley(pos2(x, rect.top() + 35.0), g, GRIS());
}

fn dibujar_fila(ui: &Ui, rect: Rect, f: &Fila, dx: f32, flecha: bool, abierta: bool) {
    // En modo compacto la fila mide 58 px (en vez de 76): se suben las dos líneas.
    let compacto = super::tema::con(|t| t.compacto);
    let (d1, d2) = if compacto { (-5.0, -11.0) } else { (0.0, 0.0) };
    let x = rect.left() + (if compacto { 80.0 } else { 86.0 }) + dx;
    let derecha = rect.right() - 36.0;
    let p = ui.painter();

    // Línea 1: nombre (negrita si hay no leídos) y hora.
    let color_hora = if f.no_leidos > 0 { VERDE() } else { GRIS() };
    let hora = hora_lista(f.ts);
    let g_hora = p.layout_no_wrap(hora, fuente(12.0), color_hora);
    let ancho_hora = g_hora.size().x;
    p.galley(pos2(derecha - ancho_hora, rect.top() + 16.0 + d1), g_hora, color_hora);
    let f_nombre = if f.no_leidos > 0 { negrita(16.5) } else { fuente(16.5) };
    pintar_linea(ui, pos2(x, rect.top() + 13.0 + d1), &f.nombre, f_nombre, TEXTO(), derecha - x - ancho_hora - 10.0);

    // Línea 2: indicadores a la derecha (flecha, badge, silenciado, fijado).
    let y2 = rect.top() + 49.0 + d2;
    let mut xd = derecha;
    if flecha {
        iconos::chevron_abajo(p, pos2(xd - 9.0, y2), 18.0, GRIS_ICONO());
        xd -= 24.0;
    }
    if f.no_leidos > 0 {
        let t = f.no_leidos.min(999).to_string();
        let ancho = (t.len() as f32 * 7.5 + 11.0).max(20.0);
        let b = Rect::from_center_size(pos2(xd - ancho / 2.0, y2), vec2(ancho, 20.0));
        p.rect_filled(b, 10.0, VERDE());
        p.text(b.center(), Align2::CENTER_CENTER, t, negrita(11.5), Color32::BLACK);
        xd = b.left() - 6.0;
    }
    if f.silenciado {
        iconos::silenciado(p, pos2(xd - 9.0, y2), 18.0, GRIS_ICONO());
        xd -= 24.0;
    }
    if f.fijado {
        iconos::fijar(p, pos2(xd - 9.0, y2), 17.0, GRIS_ICONO());
        xd -= 24.0;
    }

    // Línea 2: vista previa (vistos, autor, icono de media, texto).
    let mut xv = x;
    let y_txt = rect.top() + 40.0 + d2;
    if !f.actividad.is_empty() {
        pintar_linea(ui, pos2(xv, y_txt), &f.actividad, fuente(14.0), VERDE(), xd - xv - 4.0);
        return;
    }
    if !f.borrador.is_empty() && !abierta {
        let s = pintar_linea(ui, pos2(xv, y_txt), "Borrador: ", fuente(14.0), VERDE(), xd - xv);
        pintar_linea(ui, pos2(xv + s.x, y_txt), &f.borrador, fuente(14.0), GRIS(), xd - xv - s.x - 4.0);
        return;
    }
    if f.de_mi {
        match f.envio {
            _ if f.fallido => iconos::info(p, pos2(xv + 8.0, y2), 15.0, ROJO()),
            0 => iconos::reloj(p, pos2(xv + 8.0, y2), 15.0, GRIS()),
            1 => iconos::check(p, pos2(xv + 8.0, y2), 16.0, GRIS()),
            2 => iconos::doble_check(p, pos2(xv + 9.0, y2), 17.0, GRIS()),
            _ => iconos::doble_check(p, pos2(xv + 9.0, y2), 17.0, AZUL_VISTO()),
        }
        xv += 21.0;
    }
    if !f.autor.is_empty() {
        let s = pintar_linea(ui, pos2(xv, y_txt), &format!("{}: ", f.autor), fuente(14.0), GRIS(), (xd - xv) * 0.6);
        xv += s.x;
    }
    let etiqueta = match f.media {
        Some(t) => {
            let c = pos2(xv + 8.0, y2);
            match t {
                TipoMedia::Imagen => iconos::foto(p, c, 16.0, GRIS()),
                TipoMedia::Sticker => iconos::sticker(p, c, 16.0, GRIS()),
                TipoMedia::Video => iconos::video_peq(p, c, 16.0, GRIS()),
                TipoMedia::NotaVoz | TipoMedia::Audio => iconos::audio_peq(p, c, 16.0, GRIS()),
                TipoMedia::Documento => iconos::documento(p, c, 16.0, GRIS()),
            }
            xv += 20.0;
            if f.texto.is_empty() { etiqueta_media(t).to_string() } else { f.texto.clone() }
        }
        None => f.texto.clone(),
    };
    pintar_linea(ui, pos2(xv, y_txt), &etiqueta, fuente(14.0), GRIS(), xd - xv - 4.0);
}

// ---------------------------------------------------------------------------
// Widgets compartidos (también los usa `nuevo_chat.rs`)
// ---------------------------------------------------------------------------

/// Cabecera "← Título" de los sub-paneles. Devuelve true si hay que volver (flecha o Escape).
pub(crate) fn cabecera(ui: &mut Ui, titulo: &str) -> bool {
    let r = ui.max_rect();
    let y = r.top() + 32.0;
    let atras = boton_icono(ui, pos2(r.left() + 32.0, y), 18.0, ("atras", titulo), |p, c, col| iconos::atras(p, c, 22.0, col));
    ui.painter().text(pos2(r.left() + 62.0, y), Align2::LEFT_CENTER, titulo, negrita(19.0), TEXTO());
    let escape = capas::esc(ui.ctx(), capas::PANEL);
    atras.on_hover_text("Atrás").clicked() || escape
}

/// Buscador redondeado con lupa (borde verde con foco).
pub(crate) fn buscador(ui: &mut Ui, rect: Rect, texto: &mut String, pista: &str, id: &str) -> Response {
    ui.painter().rect_filled(rect, rect.height() / 2.0, CAMPO());
    iconos::buscar(ui.painter(), pos2(rect.left() + 24.0, rect.center().y), 20.0, GRIS_ICONO());
    let mut campo = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(
        pos2(rect.left() + 46.0, rect.center().y - 11.0),
        pos2(rect.right() - 16.0, rect.bottom() - 6.0),
    )));
    let resp = campo.add(
        egui::TextEdit::singleline(texto)
            .id_salt(id)
            .hint_text(egui::RichText::new(pista).color(GRIS()))
            .frame(egui::Frame::NONE)
            .font(fuente(15.0))
            .desired_width(f32::INFINITY),
    );
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, rect.height() / 2.0, Stroke::new(1.5, VERDE()), egui::StrokeKind::Inside);
    }
    resp
}

/// Campo de contraseña del bloqueo de la app.
fn campo_clave(ui: &mut Ui, texto: &mut String, pista: &str) -> Response {
    ui.add(
        egui::TextEdit::singleline(texto)
            .password(true)
            .hint_text(pista)
            .font(fuente(15.0))
            .desired_width(f32::INFINITY)
            .margin(vec2(12.0, 9.0))
            .background_color(CAMPO()),
    )
}

/// Lo que ocupa a lo ancho un `chip` con ese texto.
fn ancho_chip(ui: &Ui, t: &str) -> f32 {
    ui.painter().layout_no_wrap(t.to_string(), negrita(14.0), GRIS()).size().x + 28.0
}

/// Chip de filtro ("Todos", "No leídos 3"…).
fn chip(ui: &mut Ui, pos: Pos2, t: &str, sel: bool, id: impl std::hash::Hash + std::fmt::Debug) -> Response {
    let g = ui.painter().layout_no_wrap(t.to_string(), negrita(14.0), if sel { CHIP_SEL_TEXTO() } else { GRIS() });
    let rect = Rect::from_min_size(pos, vec2(g.size().x + 28.0, 32.0));
    let resp = ui.interact(rect, ui.id().with(id), Sense::click());
    if sel {
        ui.painter().rect_filled(rect, 16.0, CHIP_SEL());
    } else {
        if resp.hovered() {
            ui.painter().rect_filled(rect, 16.0, HOVER());
        }
        ui.painter().rect_stroke(rect, 16.0, Stroke::new(1.0, super::BORDE()), egui::StrokeKind::Inside);
    }
    ui.painter().galley(pos2(rect.left() + 14.0, rect.center().y - g.size().y / 2.0), g, TEXTO());
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Opción de menú con icono a la izquierda (40 px de alto).
pub(crate) fn item(ui: &mut Ui, icono: fn(&egui::Painter, Pos2, f32, Color32), texto: &str, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().clamp(240.0, 320.0), 40.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, HOVER());
    }
    let col_icono = if color == ROJO() { ROJO() } else { GRIS_ICONO() };
    icono(ui.painter(), pos2(rect.left() + 22.0, rect.center().y), 18.0, col_icono);
    ui.painter().text(pos2(rect.left() + 48.0, rect.center().y), Align2::LEFT_CENTER, texto, fuente(14.5), color);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Opción de menú solo texto.
pub(crate) fn item_texto(ui: &mut Ui, texto: &str, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().clamp(160.0, 320.0), 38.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, HOVER());
    }
    ui.painter().text(pos2(rect.left() + 16.0, rect.center().y), Align2::LEFT_CENTER, texto, fuente(14.5), color);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Opción de menú con icono, título y subtítulo gris.
fn item_doble(ui: &mut Ui, icono: fn(&egui::Painter, Pos2, f32, Color32), titulo: &str, sub: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().clamp(240.0, 320.0), 52.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, HOVER());
    }
    icono(ui.painter(), pos2(rect.left() + 22.0, rect.center().y), 18.0, GRIS_ICONO());
    ui.painter().text(pos2(rect.left() + 48.0, rect.center().y - 9.0), Align2::LEFT_CENTER, titulo, fuente(14.5), TEXTO());
    ui.painter().text(pos2(rect.left() + 48.0, rect.center().y + 11.0), Align2::LEFT_CENTER, sub, fuente(12.5), GRIS());
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Submenú ▸ con icono (usa el submenú de egui y pinta el icono encima del hueco del texto).
fn submenu(ui: &mut Ui, icono: fn(&egui::Painter, Pos2, f32, Color32), texto: &str, contenido: impl FnOnce(&mut Ui)) {
    let anterior = ui.spacing().button_padding;
    ui.spacing_mut().button_padding = vec2(8.0, 11.0);
    // Espacios para dejar sitio al icono (el texto queda alineado con las demás opciones).
    let etiqueta = egui::RichText::new(format!("          {texto}")).font(fuente(14.5)).color(TEXTO());
    let r = ui.menu_button(etiqueta, |ui| {
        ui.set_min_width(160.0);
        contenido(ui);
    });
    ui.spacing_mut().button_padding = anterior;
    icono(ui.painter(), pos2(r.response.rect.left() + 22.0, r.response.rect.center().y), 18.0, GRIS_ICONO());
}

/// Casilla de verificación redonda-cuadrada (verde con ✓ cuando está marcada).
pub(crate) fn casilla(p: &egui::Painter, c: Pos2, marcada: bool) {
    let r = Rect::from_center_size(c, vec2(18.0, 18.0));
    if marcada {
        p.rect_filled(r, 4.0, VERDE());
        iconos::check(p, c, 16.0, Color32::BLACK);
    } else {
        p.rect_stroke(r, 4.0, Stroke::new(2.0, GRIS_ICONO()), egui::StrokeKind::Inside);
    }
}

/// Interruptor redondeado (verde encendido).
pub(crate) fn interruptor(ui: &mut Ui, centro: Pos2, on: bool, id: impl std::hash::Hash + std::fmt::Debug) -> Response {
    let rect = Rect::from_center_size(centro, vec2(40.0, 22.0));
    let r = ui.interact(rect.expand(4.0), ui.id().with(id), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, 11.0, if on { VERDE() } else { super::BORDE() });
    let x = if on { rect.right() - 11.0 } else { rect.left() + 11.0 };
    p.circle_filled(pos2(x, centro.y), 8.0, if on { FONDO() } else { GRIS() });
    r.on_hover_cursor(CursorIcon::PointingHand)
}

fn aclarar(c: Color32) -> Color32 {
    Color32::from_rgb(c.r().saturating_add(20), c.g().saturating_add(20), c.b().saturating_add(20))
}

/// Botón en forma de píldora.
pub(crate) fn pildora(
    ui: &mut Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    fondo: Color32,
    texto: &str,
    color: Color32,
    borde: Option<Color32>,
) -> Response {
    let r = ui.interact(rect, ui.id().with(id), Sense::click());
    ui.painter().rect_filled(rect, rect.height() / 2.0, if r.hovered() { aclarar(fondo) } else { fondo });
    if let Some(b) = borde {
        ui.painter().rect_stroke(rect, rect.height() / 2.0, Stroke::new(1.0, b), egui::StrokeKind::Inside);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, texto, negrita(14.5), color);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Botón verde redondo con ✓ (confirmar).
pub(crate) fn boton_ok(ui: &mut Ui, centro: Pos2, id: impl std::hash::Hash + std::fmt::Debug) -> Response {
    let r = ui.interact(Rect::from_center_size(centro, Vec2::splat(52.0)), ui.id().with(id), Sense::click());
    ui.painter().circle_filled(centro, 26.0, if r.hovered() { Color32::from_rgb(0x00, 0xb8, 0x58) } else { VERDE() });
    iconos::check(ui.painter(), centro, 26.0, Color32::BLACK);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Clave de orden alfabético (minúsculas, sin tildes).
pub(crate) fn clave_orden(s: &str) -> String {
    s.chars().map(sin_tilde).flat_map(|c| c.to_lowercase()).collect()
}

pub(crate) fn sin_tilde(c: char) -> char {
    match c {
        'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
        'Á' | 'À' | 'Ä' | 'Â' | 'Ã' => 'A',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'É' | 'È' | 'Ë' | 'Ê' => 'E',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'Í' | 'Ì' | 'Ï' | 'Î' => 'I',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
        'Ó' | 'Ò' | 'Ö' | 'Ô' | 'Õ' => 'O',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'Ú' | 'Ù' | 'Ü' | 'Û' => 'U',
        otro => otro,
    }
}

// ---------------------------------------------------------------------------
// Iconos que faltan en iconos.rs (privados de este módulo)
// ---------------------------------------------------------------------------

fn grosor(tam: f32) -> f32 {
    (tam * 0.08).max(1.2)
}

/// Estrella de cinco puntas (contorno).
pub(crate) fn estrella(p: &egui::Painter, c: Pos2, tam: f32, color: Color32) {
    let r_ext = tam * 0.46;
    let r_int = r_ext * 0.45;
    let pts: Vec<Pos2> = (0..10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let r = if i % 2 == 0 { r_ext } else { r_int };
            pos2(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect();
    p.add(Shape::closed_line(pts, Stroke::new(grosor(tam), color)));
}

/// Corazón (contorno).
fn corazon(p: &egui::Painter, c: Pos2, tam: f32, color: Color32) {
    let k = tam / 38.0;
    let pts: Vec<Pos2> = (0..48)
        .map(|i| {
            let t = i as f32 / 48.0 * std::f32::consts::TAU;
            let x = 16.0 * t.sin().powi(3);
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            pos2(c.x + x * k, c.y - y * k - 1.0 * k)
        })
        .collect();
    p.add(Shape::closed_line(pts, Stroke::new(grosor(tam), color)));
}

/// Lista (tres líneas con viñeta).
fn lista_icono(p: &egui::Painter, c: Pos2, tam: f32, color: Color32) {
    let s = Stroke::new(grosor(tam), color);
    for dy in [-0.25, 0.0, 0.25] {
        let y = c.y + dy * tam;
        p.circle_filled(pos2(c.x - tam * 0.3, y), grosor(tam) * 0.8, color);
        p.line_segment([pos2(c.x - tam * 0.15, y), pos2(c.x + tam * 0.35, y)], s);
    }
}

/// Círculo con barra diagonal (bloquear).
fn prohibido(p: &egui::Painter, c: Pos2, tam: f32, color: Color32) {
    let r = tam * 0.4;
    let s = Stroke::new(grosor(tam), color);
    p.circle_stroke(c, r, s);
    let d = r * std::f32::consts::FRAC_1_SQRT_2;
    p.line_segment([pos2(c.x - d, c.y - d), pos2(c.x + d, c.y + d)], s);
}

/// Círculo con un menos (vaciar chat).
fn menos_circulo(p: &egui::Painter, c: Pos2, tam: f32, color: Color32) {
    let r = tam * 0.4;
    let s = Stroke::new(grosor(tam), color);
    p.circle_stroke(c, r, s);
    p.line_segment([pos2(c.x - r * 0.5, c.y), pos2(c.x + r * 0.5, c.y)], s);
}

/// Chevron ">".
fn chevron_derecha(p: &egui::Painter, c: Pos2, tam: f32, color: Color32) {
    let s = Stroke::new(grosor(tam).max(1.5), color);
    let h = tam * 0.3;
    p.line_segment([pos2(c.x - h * 0.5, c.y - h), pos2(c.x + h * 0.5, c.y)], s);
    p.line_segment([pos2(c.x + h * 0.5, c.y), pos2(c.x - h * 0.5, c.y + h)], s);
}
