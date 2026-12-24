# Servidor MCP de WhatsApp (whatsapp-rust)

Permite que Claude lea y envíe mensajes en tu WhatsApp **cuando tú se lo pidas**, a través de la
app nativa abierta en tu PC. No guarda credenciales: habla con la app por un socket Unix local.

```
Claude Code ──stdio/MCP──> mcp/whatsapp_mcp.py ──socket Unix──> app whatsapp-rust (src/ipc.rs) ──> WhatsApp
```

- Socket: `$XDG_RUNTIME_DIR/whatsapp-rust/control.sock` (o `/tmp/whatsapp-rust-$USER.sock`), permisos 0600.
- Requisitos: solo Python 3 (biblioteca estándar). La app debe estar abierta y conectada.
- Los chats restringidos (con código secreto) y los estados no son accesibles por aquí, ni nada mientras la
  app esté bloqueada con contraseña.
- Enviar deja el mensaje en cola: para saber si salió, mira el campo `envio` en `whatsapp_leer_mensajes`
  (`en_cola`, `enviado`, `entregado`, `leido` o `fallido`).

## Registrar en Claude Code

```bash
claude mcp add whatsapp -- python3 "/ruta/a/rustwhatsapp/mcp/whatsapp_mcp.py"
```

Comprobar: `claude mcp list` (o `/mcp` dentro de Claude Code).

## Herramientas

| Herramienta | Qué hace | Tipo |
|---|---|---|
| `whatsapp_estado` | Fase de conexión, mi número y nombre, no leídos | lectura |
| `whatsapp_listar_chats` | `{limite?, solo_no_leidos?, buscar?}` chats por recientes | lectura |
| `whatsapp_leer_mensajes` | `{chat, limite?=30}` últimos mensajes (no marca leído) | lectura |
| `whatsapp_buscar_contacto` | `{texto}` → jid y nombre | lectura |
| `whatsapp_buscar_mensajes` | `{texto, limite?=20}` busca dentro de todos los chats | lectura |
| `whatsapp_enviar_mensaje` | `{chat, texto, responder_a_id?}` | **acción real** |
| `whatsapp_marcar_leido` | `{chat}` (manda palomitas azules) | **acción real** |
| `whatsapp_enviar_archivo` | `{chat, ruta absoluta, texto?, como_documento?}` | **acción real** |
| `whatsapp_reaccionar` | `{chat, id, emoji}` (emoji vacío = quitar) | **acción real** |

`chat` acepta el jid exacto (`573001234567@s.whatsapp.net`, `...@g.us`), un número de teléfono o un
nombre (sin importar tildes ni mayúsculas); si el nombre es ambiguo, devuelve la lista de coincidencias.

## Probar a mano

Directamente contra la app (con la app abierta):

```bash
SOCK="${XDG_RUNTIME_DIR:-/tmp}/whatsapp-rust/control.sock"   # sin XDG: /tmp/whatsapp-rust-$USER.sock
echo '{"metodo":"estado","params":{}}' | socat - UNIX-CONNECT:"$SOCK"
echo '{"metodo":"listar_chats","params":{"limite":5,"solo_no_leidos":true}}' | nc -U -q1 "$SOCK"
echo '{"metodo":"leer_mensajes","params":{"chat":"Mamá","limite":10}}' | socat - UNIX-CONNECT:"$SOCK"
```

El servidor MCP por stdio:

```bash
cd /ruta/a/rustwhatsapp/mcp
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"prueba","version":"1"}}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"whatsapp_estado","arguments":{}}}' \
  | python3 whatsapp_mcp.py
```

Variable útil para pruebas: `WHATSAPP_RUST_SOCKET=/ruta/otro.sock` hace que el script use otro socket
(por ejemplo uno falso).
