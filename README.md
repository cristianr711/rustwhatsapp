<p align="center">
  <img src="docs/banner.svg" alt="WhatsApp Rust" width="100%">
</p>

<p align="center">
  <a href="https://github.com/cristianr711/rustwhatsapp/actions/workflows/compilar.yml"><img alt="Compilación" src="https://github.com/cristianr711/rustwhatsapp/actions/workflows/compilar.yml/badge.svg"></a>
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2024-f74c00?logo=rust&logoColor=white">
  <img alt="egui" src="https://img.shields.io/badge/UI-egui%200.38-25d366">
  <img alt="Plataformas" src="https://img.shields.io/badge/Linux%20%7C%20Windows%20%7C%20macOS-nativo-00a884">
  <img alt="Sin Electron" src="https://img.shields.io/badge/sin-navegador%20ni%20Electron-111b21">
  <a href="https://github.com/cristianr711/rustwhatsapp/releases"><img alt="Descargas" src="https://img.shields.io/github/v/release/cristianr711/rustwhatsapp?label=descargar&color=25d366"></a>
</p>

<p align="center">
  <b>Un WhatsApp de escritorio escrito desde cero en Rust.</b><br>
  Se ve como WhatsApp Web (tema oscuro 2025), pero es una app nativa: escaneas el QR y listo.<br>
  Pesa poco, abre al instante y usa ~150 MB de RAM.
</p>

---

## 📸 Capturas

<table>
  <tr>
    <td><img src="docs/capturas/tema-whatsapp-oscuro.png" alt="Tema WhatsApp oscuro"></td>
    <td><img src="docs/capturas/tema-morado.png" alt="Tema morado"></td>
  </tr>
  <tr>
    <td align="center"><sub>Tema <b>WhatsApp oscuro</b></sub></td>
    <td align="center"><sub>Tema <b>Morado</b></sub></td>
  </tr>
  <tr>
    <td><img src="docs/capturas/tema-whatsapp-claro.png" alt="Tema WhatsApp claro"></td>
    <td><img src="docs/capturas/tema-azul-noche.png" alt="Tema azul noche"></td>
  </tr>
  <tr>
    <td align="center"><sub>Tema <b>WhatsApp claro</b></sub></td>
    <td align="center"><sub>Tema <b>Azul noche</b></sub></td>
  </tr>
</table>

<sub>Las capturas usan chats de ejemplo de la pantalla de Personalización.</sub>

## ✨ Funciones

| | |
|---|---|
| 💬 **Chats** | Lista igual a WhatsApp Web, filtros, archivados, fijados, silenciados (8 horas, 1 semana o siempre), favoritos, **listas propias** sincronizadas con el teléfono, borradores, selección múltiple y chats restringidos con el código secreto del teléfono |
| 🔎 **Búsqueda** | Chats, contactos y **dentro de todos los mensajes**, sin importar tildes; dentro de un chat resalta lo encontrado |
| ✍️ **Mensajes** | Escritura en varias líneas, **negrita, cursiva, tachado, código, citas y listas**, enlaces y teléfonos que se pulsan, menciones con `@`, seleccionar y copiar texto, responder (doble clic), reaccionar, reenviar, editar, eliminar, destacar, fijar, temporales |
| 📤 **Envío fiable** | El mensaje aparece al instante; sin conexión queda en cola y **sale solo al volver la red**, aunque hayas cerrado la app. Los que fallan se reintentan sin duplicarse, y el ✓ solo sale cuando el servidor lo confirma |
| 🖼️ **Multimedia** | Pegar imágenes con <kbd>Ctrl</kbd>+<kbd>V</kbd> y **arrastrar archivos**, visor con zoom y miniaturas, **videos dentro de la app**, stickers animados y con sonido. Archivos de **hasta 2 GB** sin llenar la memoria. Las fotos y los estados salen **sin metadatos** (ni la ubicación donde se tomaron) |
| 🎤 **Notas de voz** | Grabar, forma de onda real, velocidad 1× / 1,5× / 2× sin cambiar el tono, saltar a cualquier punto y reproducción seguida |
| 📄 **Documentos** | **PDF, Word, PowerPoint y Excel se ven dentro de la app**, página por página |
| 📊 **Encuestas y eventos** | Crear, votar, ver resultados, responder si asistes, editar, cancelar y añadir al calendario |
| 👨‍👩‍👧 **Grupos** | Crear, añadir y quitar miembros, administradores, permisos, asunto, descripción, foto y enlace de invitación |
| 📞 **Llamadas** | Llamadas de voz y **videollamadas** 1 a 1, compartir pantalla, timbre, silenciar y registro de llamadas |
| 🟢 **Estados** | Ver estados que avanzan solos, silenciar contactos, publicar estados de texto, foto y video |
| 📢 **Canales** | Canales que sigues, buscar y seguir canales, crear los tuyos |
| 🔔 **Notificaciones y bandeja** | Una por chat, con "Marcar como leído"; **sigue recibiendo mensajes en la bandeja del sistema** al cerrar la ventana, y puede arrancar con el equipo |
| 🔒 **Privacidad** | Bloqueo con contraseña (y automático por inactividad), datos legibles solo para tu usuario, los archivos que pueden ejecutar programas nunca se abren solos, y al cerrar sesión no queda nada en el equipo |
| 🎨 **Personalización** | 9 temas, color de acento, colores avanzados, **packs de emojis**, fondo del chat (color, degradado, imagen o **animado**), **modo ambiente** como YouTube |
| ⌨️ **Atajos** | 25 atajos de teclado (<kbd>Ctrl</kbd>+<kbd>N</kbd> nuevo chat, <kbd>Ctrl</kbd>+<kbd>Tab</kbd> siguiente, <kbd>Ctrl</kbd>+<kbd>1</kbd>…<kbd>9</kbd>…) |
| 👥 **Varias cuentas** | Cambia entre cuentas como en Karere |
| 🤖 **Control con IA (MCP)** | Servidor MCP para que Claude lea, busque y envíe mensajes cuando tú se lo pidas |
| ⚙️ **Ajustes** | Perfil, privacidad, notificaciones, atajos de teclado y más, con los mismos textos que el original |

## 🧱 Cómo está hecho

```mermaid
flowchart LR
    UI["🖥️ Interfaz<br/>eframe / egui"] -- comandos --> RED["🌐 Hilo de red<br/>tokio"]
    RED -- estado compartido --> UI
    RED <--> WA["📱 whatsapp-rust<br/>protocolo + cifrado"]
    WA <--> SERV(("☁️ Servidores<br/>de WhatsApp"))
    UI --> GST["🎞️ GStreamer<br/>video, audio, llamadas"]
    UI --> DOCS["📄 Poppler / LibreOffice<br/>documentos"]
    MCP["🤖 mcp/whatsapp_mcp.py"] -- socket local --> RED
```

- **[whatsapp-rust](https://crates.io/crates/whatsapp-rust)**: el protocolo de WhatsApp (multidispositivo, cifrado de extremo a extremo, llamadas).
- **[eframe/egui](https://github.com/emilk/egui)**: la interfaz, dibujada con la GPU; los iconos son vectoriales.
- **GStreamer**: videos, estados de video, fondo animado, micrófono y altavoz de las llamadas.
- **rodio + opus-pure**: notas de voz 100% en Rust.
- **Datos**: un archivo por chat en `<datos>/chats/` más un índice. Solo se reescribe lo que cambia, de forma atómica
  (un corte de luz no daña nada) y con permisos solo para tu usuario.
- **D-Bus** (Linux): bandeja y notificaciones con un cliente mínimo propio (`src/dbus.rs`), sin dependencias extra.

---

## 📥 Instalación

Descarga el paquete de tu sistema en **[Releases](https://github.com/cristianr711/rustwhatsapp/releases)**
(o en la pestaña **Actions** → última compilación → *Artifacts*).

Algunas funciones usan programas externos que se instalan una vez:

| Función | Necesita |
|---|---|
| Videos, estados de video, fondo animado, llamadas | **GStreamer** (plugins *good*, *bad*, *ugly* y *libav*) |
| Ver PDF dentro de la app | **Poppler** |
| Ver Word, PowerPoint y Excel dentro de la app | **LibreOffice** |

<details>
<summary><b>🪟 Windows</b></summary>

1. Descomprime `whatsapp-rust-windows-x86_64.zip` y abre **`WhatsApp.exe`**.
2. Instala los programas extra en PowerShell:
   ```powershell
   winget install --id GStreamer.GStreamer
   winget install --id TheDocumentFoundation.LibreOffice
   winget install --id oschwartz10612.Poppler
   ```
   Si `winget` no encuentra GStreamer, baja el instalador **MSVC 64-bit (runtime)** de
   <https://gstreamer.freedesktop.org/download/> y elige la instalación **Completa**.
3. La primera vez Windows puede mostrar "Windows protegió tu PC": **Más información → Ejecutar de todas formas**
   (la app no está firmada).
</details>

<details>
<summary><b>🍎 macOS</b></summary>

1. Descomprime `whatsapp-rust-macos-arm64.zip` (Apple Silicon: M1, M2, M3…) o `macos-x86_64` (Intel)
   y arrastra **WhatsApp.app** a **Aplicaciones**.
2. La primera vez: **clic derecho → Abrir** (la app no está firmada por Apple).
3. Instala los programas extra con [Homebrew](https://brew.sh):
   ```bash
   brew install gstreamer poppler
   brew install --cask libreoffice
   ```
4. Acepta el permiso de **micrófono** cuando lo pida (llamadas).
</details>

<details>
<summary><b>🐧 Linux</b></summary>

1. Descomprime `whatsapp-rust-linux-x86_64.tar.gz` y ejecuta `whatsapp-rust`.
2. Programas extra (Debian / Ubuntu / Linux Mint):
   ```bash
   sudo apt install gstreamer1.0-tools gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
     gstreamer1.0-plugins-ugly gstreamer1.0-libav poppler-utils libreoffice zenity
   ```
3. Para tenerla en el menú de aplicaciones, compílala desde el código y usa `./install.sh` (abajo).
</details>

### 🔐 Primer inicio

1. Abre la app: aparece un **código QR**.
2. En tu teléfono: **WhatsApp → Dispositivos vinculados → Vincular un dispositivo** y escanéalo.
3. Listo: tus chats se cargan y la sesión queda guardada en tu equipo.

---

## 🛠️ Compilar desde el código

Necesitas [Rust](https://rustup.rs) estable.

```bash
git clone https://github.com/cristianr711/rustwhatsapp.git
cd rustwhatsapp
bash parches/preparar.sh   # descarga whatsapp-rust 0.8.0 y le aplica un parche pequeño
cargo build --release
./install.sh          # Linux: copia la app a ~/.local/bin y la añade al menú
```

- En Linux, si no tienes `libasound2-dev`, la carpeta `sistema/` permite compilar el audio igual.
- La primera compilación tarda (la librería de WhatsApp es grande). Con poca RAM usa `cargo build --release -j 2`.
- `parches/preparar.sh` baja la librería `whatsapp-rust` original de crates.io (comprobando su huella) y le aplica
  `parches/whatsapp-rust-0.8.0.patch`, que deja leer el código secreto de los chats restringidos del teléfono.
- **Pruebas**: `cargo test --release`.
- **Modo demo**: `WHATSAPP_DEMO=1 cargo run --release` abre la app con chats inventados, sin conectarse a WhatsApp ni
  tocar tu sesión. Con `WHATSAPP_DEMO=5000` añade un chat de 5000 mensajes para medir el rendimiento.
- GitHub Actions compila automáticamente Linux, Windows y macOS en cada cambio (`.github/workflows/compilar.yml`).

## 🤖 Control desde Claude (MCP)

Con la app abierta, Claude puede leer tus chats y enviar mensajes **solo cuando tú se lo pidas**:

```bash
claude mcp add whatsapp -- python3 "/ruta/a/rustwhatsapp/mcp/whatsapp_mcp.py"
```

Herramientas: `whatsapp_listar_chats`, `whatsapp_leer_mensajes`, `whatsapp_buscar_mensajes`, `whatsapp_buscar_contacto`,
`whatsapp_enviar_mensaje`, `whatsapp_enviar_archivo`, `whatsapp_reaccionar`, `whatsapp_marcar_leido`
y `whatsapp_estado`. Más detalles en [`mcp/README.md`](mcp/README.md).

## ⚠️ Aviso

Este es un **cliente no oficial**. No está afiliado a WhatsApp ni a Meta. Usar clientes no oficiales
puede ir contra los términos de servicio de WhatsApp y, en casos extremos, provocar el bloqueo de la
cuenta. Úsalo para tu uso personal y **no** para enviar mensajes masivos.

Tus chats y tu sesión se guardan solo en tu equipo:
`~/.local/share/whatsapp-rust-nativo` (Linux), `%APPDATA%\whatsapp-rust-nativo` (Windows) o
`~/Library/Application Support/whatsapp-rust-nativo` (macOS).

---

<p align="center"><sub>Hecho con 🦀 y ☕ · <b>By Cris</b></sub></p>
