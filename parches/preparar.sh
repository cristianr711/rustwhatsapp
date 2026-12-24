#!/usr/bin/env bash
# Prepara parches/whatsapp-rust: la librería whatsapp-rust 0.8.0 original (de crates.io) con el
# parche parches/whatsapp-rust-0.8.0.patch aplicado. Cargo.toml la usa con [patch.crates-io].
# Hay que correrlo una vez antes de `cargo build` (install.sh y GitHub Actions lo hacen solos).
#
# El parche: (1) la librería recibe el ajuste de chats restringidos del teléfono (código secreto
# transformado con PBKDF2) y lo descartaba; ahora lo deja en whatsapp_rust::CHAT_LOCK_SETTINGS.
# (2) Al crear un evento manda también `isCanceled: false`, como WhatsApp Web.
set -euo pipefail
cd "$(dirname "$0")"
VERSION=0.8.0
DESTINO=whatsapp-rust
PARCHE=whatsapp-rust-$VERSION.patch
# Huella oficial de crates.io de whatsapp-rust 0.8.0, para comprobar la descarga.
# sha256sum (Linux, Git Bash en Windows) o shasum -a 256 (macOS).
if command -v sha256sum >/dev/null; then SUMA="sha256sum"; else SUMA="shasum -a 256"; fi
SHA=204a05d308aa7fc32e53ae4f0ffddce5e4c0722d6676eeb76375b066842e1dd6

marca=$($SUMA "$PARCHE" | cut -d' ' -f1)
if [ -f "$DESTINO/.parche" ] && [ "$(cat "$DESTINO/.parche")" = "$marca" ]; then
    exit 0
fi
rm -rf "$DESTINO" tmp-crate
mkdir -p tmp-crate
curl -sSfL "https://static.crates.io/crates/whatsapp-rust/whatsapp-rust-$VERSION.crate" -o tmp-crate/c.tar.gz
[ "$($SUMA tmp-crate/c.tar.gz | cut -d' ' -f1)" = "$SHA" ] || { echo "la descarga de whatsapp-rust no coincide con la huella de crates.io" >&2; exit 1; }
tar -xzf tmp-crate/c.tar.gz -C tmp-crate
mv "tmp-crate/whatsapp-rust-$VERSION" "$DESTINO"
rm -rf tmp-crate
patch -s -p1 -d "$DESTINO" < "$PARCHE"
echo "$marca" > "$DESTINO/.parche"
echo "whatsapp-rust $VERSION parcheada en parches/$DESTINO"
