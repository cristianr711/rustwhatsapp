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
| 💬 **Chats** | Lista igual a WhatsApp Web, filtros, archivados, fijados, silenciados, chats restringidos con código secreto, favoritos, selección múltiple |
| ✍️ **Mensajes** | Responder (doble clic), citar y saltar al original, reaccionar, reenviar, editar, eliminar, destacar, info del mensaje, "Reenviado", vista previa de enlaces |
| 🖼️ **Multimedia** | Visor de fotos con zoom y miniaturas, **videos dentro de la app**, notas de voz, stickers animados y con sonido, panel de stickers |
| 📄 **Documentos** | **PDF, Word, PowerPoint y Excel se ven dentro de la app**, página por página |
| 📞 **Llamadas** | Llamadas de voz entrantes y salientes, silenciar micrófono, registro de llamadas |
| 🟢 **Estados** | Ver estados que avanzan solos (los de video se reproducen automáticamente), publicar estados de texto, foto y video |
| 📢 **Canales y comunidades** | Canales que sigues, buscar canales por categoría y país, crear y seguir canales |
| 🎨 **Personalización** | 9 temas, color de acento, colores avanzados, fondo del chat (color, degradado, imagen o **fondo animado** de video/GIF), **modo ambiente** como YouTube |
| 👥 **Varias cuentas** | Cambia entre cuentas como en Karere |
| 🤖 **Control con IA (MCP)** | Servidor MCP para que Claude lea y envíe mensajes cuando tú se lo pidas |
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
- GitHub Actions compila automáticamente Linux, Windows y macOS en cada cambio (`.github/workflows/compilar.yml`).

## 🤖 Control desde Claude (MCP)

Con la app abierta, Claude puede leer tus chats y enviar mensajes **solo cuando tú se lo pidas**:

```bash
claude mcp add whatsapp -- python3 "/ruta/a/rustwhatsapp/mcp/whatsapp_mcp.py"
```

Herramientas: `whatsapp_listar_chats`, `whatsapp_leer_mensajes`, `whatsapp_buscar_contacto`,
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
