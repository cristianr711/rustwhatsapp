//! Esc cierra una sola cosa cada vez: la que está más arriba.
//!
//! Cada panel, visor o ventanita pregunta por Esc con [`esc`] en todos los cuadros mientras está abierto.
//! Así se sabe qué había encima en el cuadro anterior, y lo que queda debajo no reacciona.

use egui::{Context, Id, Key};

/// Panel izquierdo (archivados, ajustes, nuevo chat…).
pub const PANEL: u8 = 10;
/// Lo que se abre dentro de la conversación (info del chat, responder, emojis…).
pub const CONVERSACION: u8 = 20;
/// Pantallas que tapan la conversación (multimedia, estados, detalles de un evento).
pub const VISTA: u8 = 30;
/// Visor de fotos, videos y documentos.
pub const VISOR: u8 = 40;
/// Ventanitas sobre fondo oscuro.
pub const DIALOGO: u8 = 50;
/// Confirmaciones: salen encima de cualquier ventanita.
pub const CONFIRMAR: u8 = 60;

#[derive(Clone, Copy, Default)]
struct Capas {
    /// La más alta del cuadro anterior.
    arriba: u8,
    /// La más alta vista en este cuadro.
    vista: u8,
    /// Había un menú desplegado al empezar el cuadro (entonces Esc es para él).
    menu: bool,
}

fn id() -> Id {
    Id::new("capas-esc")
}

/// Llamar una vez al empezar cada cuadro.
pub fn empezar(ctx: &Context) {
    let menu = egui::Popup::is_any_open(ctx);
    ctx.data_mut(|d| {
        let c = d.get_temp_mut_or_default::<Capas>(id());
        *c = Capas { arriba: c.vista, vista: 0, menu };
    });
}

/// ¿Se pulsó Esc y esta capa es la de más arriba?
pub fn esc(ctx: &Context, nivel: u8) -> bool {
    let c = ctx.data_mut(|d| {
        let c = d.get_temp_mut_or_default::<Capas>(id());
        c.vista = c.vista.max(nivel);
        *c
    });
    nivel >= c.arriba && !c.menu && ctx.input(|i| i.key_pressed(Key::Escape))
}

/// ¿No hay nada por encima de esta capa (ni un menú desplegado)?
pub fn libre(ctx: &Context, nivel: u8) -> bool {
    let c = ctx.data(|d| d.get_temp::<Capas>(id())).unwrap_or_default();
    c.arriba <= nivel && c.vista <= nivel && !c.menu
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn tecla() -> egui::RawInput {
        let e = egui::Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        egui::RawInput { events: vec![e], ..Default::default() }
    }

    /// Dibuja un cuadro con esas capas abiertas (en ese orden) y dice cuáles reaccionaron a Esc.
    fn cuadro(ctx: &Context, entrada: egui::RawInput, capas: &[u8]) -> Vec<u8> {
        let mut r = Vec::new();
        let _ = ctx.run_ui(entrada, |ui| {
            empezar(ui.ctx());
            r = capas.iter().copied().filter(|n| esc(ui.ctx(), *n)).collect();
        });
        r
    }

    #[test]
    fn esc_cierra_solo_lo_de_arriba() {
        let ctx = Context::default();
        // El panel se dibuja antes que la ventanita que tiene encima, como en la app.
        let todas = [PANEL, CONVERSACION, DIALOGO];
        assert!(cuadro(&ctx, Default::default(), &todas).is_empty());
        assert_eq!(cuadro(&ctx, tecla(), &todas), [DIALOGO]);
        // En el cuadro siguiente la ventanita ya no está: Esc pasa a lo de debajo.
        assert!(cuadro(&ctx, Default::default(), &todas[..2]).is_empty());
        assert_eq!(cuadro(&ctx, tecla(), &todas[..2]), [CONVERSACION]);
        assert!(cuadro(&ctx, Default::default(), &todas[..1]).is_empty());
        assert_eq!(cuadro(&ctx, tecla(), &todas[..1]), [PANEL]);
    }

    #[test]
    fn libre_sabe_si_hay_algo_encima() {
        let ctx = Context::default();
        cuadro(&ctx, Default::default(), &[CONVERSACION, DIALOGO]);
        assert!(!libre(&ctx, CONVERSACION));
        assert!(libre(&ctx, DIALOGO));
        // Al cerrarse lo de arriba, tarda un cuadro en saberse.
        cuadro(&ctx, Default::default(), &[CONVERSACION]);
        cuadro(&ctx, Default::default(), &[]);
        cuadro(&ctx, Default::default(), &[]);
        assert!(libre(&ctx, CONVERSACION));
        assert!(libre(&ctx, PANEL));
    }
}
