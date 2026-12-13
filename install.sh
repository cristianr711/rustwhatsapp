#!/usr/bin/env bash
# Instala WhatsApp (Rust) para el usuario actual: binario, icono y entrada de menú.
set -euo pipefail
cd "$(dirname "$0")"
BIN="target/release/whatsapp"
[ -x "$BIN" ] || { echo "Compila primero: cargo build --release"; exit 1; }
install -Dm755 "$BIN" "$HOME/.local/bin/whatsapp-rust"
install -Dm644 assets/whatsapp.png "$HOME/.local/share/icons/hicolor/256x256/apps/whatsapp-rust.png"
install -Dm644 /dev/stdin "$HOME/.local/share/applications/whatsapp-rust.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=WhatsApp
Comment=WhatsApp 100% nativo en Rust (sin navegador)
Exec=$HOME/.local/bin/whatsapp-rust
Icon=whatsapp-rust
Categories=Network;InstantMessaging;Chat;
StartupWMClass=whatsapp-rust
Terminal=false
DESK
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
echo "Instalado. Búscalo como 'WhatsApp' en el menú."
