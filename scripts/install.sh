#!/usr/bin/env sh
# Build OxideCode and install it for the current user (Linux).
#
#   scripts/install.sh            # installs into ~/.local
#   PREFIX=/opt/local scripts/install.sh
#
# Layout: $PREFIX/opt/oxide-code/{oxide-code,oxide-code.svg}, a symlink in
# $PREFIX/bin, and a desktop entry so the app shows up in the launcher.
# The previous binary is kept as oxide-code.previous for a quick rollback.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
PREFIX=${PREFIX:-"$HOME/.local"}
APP_DIR="$PREFIX/opt/oxide-code"
BIN_DIR="$PREFIX/bin"
DESKTOP_DIR="$PREFIX/share/applications"
ICON_DIR="$PREFIX/share/icons/hicolor/scalable/apps"

if [ "${SKIP_BUILD:-0}" != 1 ]; then
    cargo build --release --locked --manifest-path "$ROOT/Cargo.toml"
fi

mkdir -p "$APP_DIR" "$BIN_DIR" "$DESKTOP_DIR" "$ICON_DIR"
if [ -f "$APP_DIR/oxide-code" ]; then
    cp -f "$APP_DIR/oxide-code" "$APP_DIR/oxide-code.previous"
fi
# Copy then rename, so a running instance keeps its old executable.
cp -f "$ROOT/target/release/oxide-code" "$APP_DIR/oxide-code.new"
chmod 755 "$APP_DIR/oxide-code.new"
mv -f "$APP_DIR/oxide-code.new" "$APP_DIR/oxide-code"
cp -f "$ROOT/packaging/oxide-code.svg" "$APP_DIR/oxide-code.svg"
cp -f "$ROOT/packaging/oxide-code.svg" "$ICON_DIR/oxide-code.svg"
ln -sf "$APP_DIR/oxide-code" "$BIN_DIR/oxide-code"
cp -f "$ROOT/scripts/install-language-servers.sh" "$APP_DIR/install-language-servers.sh"
chmod 755 "$APP_DIR/install-language-servers.sh"

sed -e "s|^Exec=.*|Exec=$BIN_DIR/oxide-code %F|" \
    -e "s|^Icon=.*|Icon=$APP_DIR/oxide-code.svg|" \
    "$ROOT/packaging/oxide-code.desktop" > "$DESKTOP_DIR/oxide-code.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$DESKTOP_DIR" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q "$PREFIX/share/icons/hicolor" >/dev/null 2>&1 || true
fi

echo "Installed $("$APP_DIR/oxide-code" --version) to $APP_DIR"
case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) echo "Note: add $BIN_DIR to PATH to run 'oxide-code' from a terminal." ;;
esac
echo "Language servers (IntelliSense): run $APP_DIR/install-language-servers.sh"
