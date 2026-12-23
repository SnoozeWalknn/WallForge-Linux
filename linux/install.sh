#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_SRC="$SCRIPT_DIR/bin"
if [[ ! -d "$BIN_SRC" ]]; then
  BIN_SRC="$SCRIPT_DIR/../target/release"
fi

echo "==> Installing WallForge binaries to ~/.local/bin ..."
install -Dm755 "$BIN_SRC/frame-daemon" "$HOME/.local/bin/frame-daemon"
if [[ -f "$BIN_SRC/wallforge" ]]; then
  install -Dm755 "$BIN_SRC/wallforge" "$HOME/.local/bin/wallforge"
  install -Dm755 "$BIN_SRC/wallforge" "$HOME/.local/bin/frame-rust"
else
  install -Dm755 "$BIN_SRC/frame-ui" "$HOME/.local/bin/wallforge"
  install -Dm755 "$BIN_SRC/frame-ui" "$HOME/.local/bin/frame-rust"
fi
install -Dm755 "$BIN_SRC/frame-tools" "$HOME/.local/bin/frame-tools"

echo "==> Installing WallForge icons ..."
ICON_SRC="$SCRIPT_DIR/icons"
[[ -d "$ICON_SRC" ]] || ICON_SRC="$SCRIPT_DIR/../assets"
install -Dm644 "$ICON_SRC/wallforge.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/wallforge.svg"
install -Dm644 "$ICON_SRC/wallforge.png" "$HOME/.local/share/icons/hicolor/512x512/apps/wallforge.png"

echo "==> Installing KDE Plasma 6 live wallpaper plugin ..."
PLASMA_SRC="$SCRIPT_DIR/plasma/io.github.wallforge.wallpaper"
mkdir -p "$HOME/.local/share/plasma/wallpapers"
rm -rf "$HOME/.local/share/plasma/wallpapers/io.github.wallforge.wallpaper"
cp -r "$PLASMA_SRC" "$HOME/.local/share/plasma/wallpapers/"

echo "==> Installing desktop entry & autostart ..."
mkdir -p "$HOME/.local/share/applications" "$HOME/.config/autostart"
cat > "$HOME/.local/share/applications/wallforge.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=WallForge
Comment=Ultra-lightweight Rust live wallpaper engine for Wayland
Exec=$HOME/.local/bin/wallforge
Icon=wallforge
Terminal=false
Categories=Utility;Graphics;DesktopSettings;
EOF

cat > "$HOME/.config/autostart/wallforge.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=WallForge
Comment=WallForge Background Wallpaper Daemon
Exec=$HOME/.local/bin/frame-daemon
Icon=wallforge
Terminal=false
X-GNOME-Autostart-enabled=true
EOF

echo "==> Done! Launch the background daemon with: ~/.local/bin/frame-daemon &"
