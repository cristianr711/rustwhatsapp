# Brief común para agentes — WhatsApp nativo en Rust

Proyecto: "/home/cristian/Escritorio/whatsapp en rust" (Rust 2024, eframe/egui 0.38, whatsapp-rust 0.8).
Objetivo del usuario: que el cliente tenga ABSOLUTAMENTE TODAS las pantallas, opciones y ajustes de
WhatsApp Web, con el mismo aspecto (tema oscuro 2025). Fuente de verdad: `INVENTARIO_WHATSAPP_WEB.md`
(textos exactos en español). Capturas de referencia: /tmp/claude-1000/-home-cristian-Escritorio-whatsapp-en-rust/4d865f9f-69a8-4874-be3d-f3c97bfa1f4c/images/*.png

## REGLAS DURAS
1. NO compiles: nada de `cargo`, `rustc`, `cargo check`. El equipo tiene poca RAM y hay otras compilaciones.
   El coordinador compila e integra. Escribe código con cuidado de tipos y préstamos.
2. Edita SOLO los archivos que te asignaron. Si necesitas algo de otro archivo (un campo, un comando,
   una línea en `ui/mod.rs`), NO lo edites: anótalo en tu respuesta final.
3. No ejecutes la app ni toques la cuenta de WhatsApp del usuario. No uses el navegador.
4. Código y comentarios en español, claro. Sin `unwrap` peligrosos en datos de red.

## LO QUE YA EXISTE (léelo antes de escribir)
- `CONTEXTO_PARA_CLAUDE.txt` — arquitectura y trampas de API (sección 6: egui 0.38 / whatsapp-rust).
- `src/estado.rs` — `Estado`, `Datos`, `Chat`, `Mensaje` (campos `reacciones`, `destacado`, `editado`,
  `eliminado`, `cita`, `media`, `envio`…), `InfoContacto`, `InfoGrupo`, `presencias`, `privacidad`, `bloqueados`.
- `src/conexion.rs` — `enum Comando` (los nuevos están marcados "contrato para agentes") y `AccionChat`.
  La interfaz manda comandos con `app.enviar(Comando::…)`.
- `src/ui/mod.rs` — `App` (campos pub), paleta (FONDO, FONDO_RIEL, CAMPO, HOVER, VERDE, CHIP_SEL, TEXTO,
  GRIS, GRIS_ICONO, ROJO, AZUL_VISTO, BURBUJA_MIA, BURBUJA_OTRO…), `fuente(t)`, `negrita(t)`,
  `hora_corta`, `hora_lista`, `etiqueta_dia`, `fecha_larga`, `una_linea`, `pintar_linea`, `boton_icono`,
  `app.dibujar_avatar`, `app.tex*`, `app.abrir_chat`, `app.estado_audio`, `app.pulsar_audio`.
- `src/ui/iconos.rs` — iconos vectoriales `fn(&Painter, Pos2, tam, Color32)`. Si te falta uno, dibújalo
  con una función privada en TU archivo (no edites iconos.rs).

## TRAMPAS egui 0.38 (comprobadas)
- `TextEdit::frame(egui::Frame::NONE)` (recibe Frame, no bool). `painter.rect_filled` devuelve ShapeIdx (`;` en match).
- `rect_stroke(rect, radio, stroke, egui::StrokeKind::Inside)`. `Margin` usa i8, `CornerRadius` u8.
- Paneles reciben `ui` (`Panel::left(..).show(ui, ..)`); `Area::new(..).show(ctx, ..)` recibe ctx.
- Ids con `ui.id().with(x)` requieren `x: Hash + Debug`.
- Menús: `egui::Popup::menu(&respuesta).show(|ui| …)`; contextual: `resp.context_menu(|ui| …)`; cerrar con `ui.close()`.
- Estado de UI extra: memoria de egui `ctx.data_mut(|d| d.insert_temp(Id::new("clave"), valor))` / `get_temp`.
- NO mantengas `app.estado.lock()` mientras llamas a métodos de `app` que bloquean (deadlock). Clona y suelta.
- Para ir al final de un ScrollArea: `ui.scroll_to_cursor(Some(Align::BOTTOM))` (NO `vertical_scroll_offset(f32::MAX)`).
- Textura: tamaño con `let [w,h] = t.size();`.

## ENTREGA
Al terminar responde con: archivos escritos, funciones públicas, cambios que necesitas en otros archivos
(exactos), comandos/campos que usaste del contrato, y dudas de API.
