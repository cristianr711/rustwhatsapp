# WhatsApp 100 % nativo en Rust

Sin navegador, sin Chromium, sin WebKit, sin JavaScript.

- **Protocolo:** [`whatsapp-rust`](https://crates.io/crates/whatsapp-rust) — WebSocket + cifrado Noise + Signal (multi-dispositivo), igual que un dispositivo vinculado oficial.
- **Interfaz:** [`egui`/`eframe`](https://crates.io/crates/eframe) dibujada con OpenGL.
- **RAM:** ~140 MB.

## Uso

Abre **WhatsApp** desde el menú, escanea el QR con el teléfono
(Ajustes → Dispositivos vinculados → Vincular un dispositivo) y listo.
La sesión queda guardada; las siguientes veces entra directo.

Qué hace (interfaz igual a WhatsApp Web, tema oscuro):
- Chats con filtros (Todos / No leídos / Grupos), archivados, fijados, silenciados, búsqueda.
- Mensajes con hora "2:31 p.m.", vistos ✓ / ✓✓ / ✓✓ azul, respuestas citadas, pastillas de día.
- Fotos y stickers (se descargan y descifran al verlos), notas de voz con reproductor,
  videos y documentos (se abren con el programa del sistema), fotos de perfil.
- Enviar texto, emojis a color (selector por categorías), responder, fotos y documentos.
- Llamadas (registro), Estados (visor), Canales, Comunidades, Contenido multimedia, Perfil y Ajustes
  (cerrar sesión). Las llamadas de voz/video y Meta AI no están disponibles.

Datos: `~/.local/share/whatsapp-rust-nativo/` (`sesion.db` = sesión cifrada, `chats.json` = chats).
Para cerrar sesión: desvincula el dispositivo desde el teléfono o borra esa carpeta.

> Es un cliente no oficial. Meta puede suspender cuentas que lo usen; pruébalo con precaución.

## Estructura

- `src/main.rs` — arranque y ventana.
- `src/conexion.rs` — conexión WhatsApp, eventos, historial, envío.
- `src/estado.rs` — estado compartido y persistencia.
- `src/media.rs` — descarga/descifrado/subida de fotos, audios, documentos y fotos de perfil.
- `src/ui/` — interfaz: `mod.rs` (app, paleta, riel), `chats.rs`, `conversacion.rs`, `secciones.rs`,
  `iconos.rs` (iconos vectoriales), `emojis.rs`, `archivos.rs` (selector de archivos).
- `version-web/` — versión anterior basada en WebKit (descartada).

## Compilar

Necesita Rust ≥ 1.95. El crate `waproto` trae ~14 MB de código protobuf generado y
compilarlo usa ~3 GB de RAM; en equipos con poca memoria conviene un solo hilo:

```bash
cargo build --release -j 2
./install.sh
```

El audio usa ALSA; `sistema/` y `.cargo/config.toml` permiten compilar sin `libasound2-dev`.
