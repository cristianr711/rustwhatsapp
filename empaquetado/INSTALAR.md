# Instalar WhatsApp (Rust)

La app es un solo ejecutable. Algunas funciones usan programas externos que hay que instalar
una vez. Sin ellos la app abre igual, pero esas funciones avisan que falta algo.

| Función | Programa |
|---|---|
| Ver videos, estados de video, fondo animado, llamadas (micrófono y altavoz) | **GStreamer** (con los plugins *good*, *bad*, *ugly* y *libav*) |
| Ver PDF dentro de la app | **Poppler** (`pdftoppm`, `pdfinfo`) |
| Ver Word, PowerPoint y Excel dentro de la app | **LibreOffice** (`soffice`) |

## Windows

1. Descomprime `whatsapp-rust-windows-x86_64.zip` y abre `WhatsApp.exe`.
2. Programas extra (en PowerShell):
   ```powershell
   winget install --id GStreamer.GStreamer
   winget install --id TheDocumentFoundation.LibreOffice
   winget install --id oschwartz10612.Poppler
   ```
   Si `winget` no encuentra GStreamer, descarga el instalador **MSVC 64-bit (runtime)** de
   https://gstreamer.freedesktop.org/download/ y elige la instalación **Completa**.
3. La app los busca sola en sus carpetas habituales (`C:\gstreamer\…`, `C:\Program Files\LibreOffice\…`).

## macOS

1. Descomprime `whatsapp-rust-macos-arm64.zip` (Apple Silicon) o `macos-x86_64` (Intel) y
   arrastra **WhatsApp.app** a Aplicaciones.
2. La primera vez: clic derecho → **Abrir** (la app no está firmada por Apple).
3. Programas extra con [Homebrew](https://brew.sh):
   ```bash
   brew install gstreamer poppler
   brew install --cask libreoffice
   ```
4. Acepta el permiso de **micrófono** cuando lo pida (llamadas).

## Linux

1. Descomprime `whatsapp-rust-linux-x86_64.tar.gz` y ejecuta `whatsapp-rust`
   (o usa `install.sh` si compilas desde el código).
2. Programas extra (Debian/Ubuntu/Mint):
   ```bash
   sudo apt install gstreamer1.0-tools gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
     gstreamer1.0-plugins-ugly gstreamer1.0-libav poppler-utils libreoffice zenity
   ```

## Control desde Claude (MCP)

La carpeta `mcp/` trae `whatsapp_mcp.py` (necesita Python 3). Para usarlo con Claude Code:

```bash
claude mcp add whatsapp -- python3 "/ruta/a/mcp/whatsapp_mcp.py"
```

Con la app abierta, Claude puede leer y enviar mensajes cuando se lo pidas.

## Diferencias entre sistemas

- **Imágenes AVIF/HEIC de fondo:** solo en Linux (se convierten con GdkPixbuf). En Windows y
  macOS usa JPG, PNG o WebP.
- **Pausar un video con sonido en Windows:** al reanudar puede saltar un poco hacia adelante.
