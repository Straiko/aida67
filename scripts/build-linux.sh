#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="$ROOT/dist"
STAGE="$DIST_DIR/aida67-linux-x86_64"

echo "==> Building AIDA67 Linux release binaries..."
(cd "$ROOT" && cargo build --release -p aida67-linux-cli -p aida67-linux-gui)

rm -rf "$STAGE" "$DIST_DIR/aida67-linux-x86_64.tar.gz"
mkdir -p "$STAGE"

cp "$ROOT/target/release/aida67-gui" "$STAGE/aida67-gui"
cp "$ROOT/target/release/aida67-cli" "$STAGE/aida67-cli"
cp "$ROOT/assets/aida67-256.png" "$STAGE/aida67.png"

cat > "$STAGE/aida67.desktop" <<'EOF'
[Desktop Entry]
Name=AIDA67 VPN
Comment=Быстрый VPN на Rust с автообходом Госуслуг и банков РФ
Exec=%HOME%/.local/bin/aida67-gui %u
Icon=%HOME%/.local/share/icons/hicolor/256x256/apps/aida67.png
Terminal=false
Type=Application
Categories=Network;Security;
MimeType=x-scheme-handler/aida67;
EOF

cat > "$STAGE/install.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="$HOME/.local/bin"
ICON_DIR="$HOME/.local/share/icons/hicolor/256x256/apps"
APPS_DIR="$HOME/.local/share/applications"

mkdir -p "$BIN_DIR" "$ICON_DIR" "$APPS_DIR"
install -m 755 "$SCRIPT_DIR/aida67-gui" "$BIN_DIR/aida67-gui"
install -m 755 "$SCRIPT_DIR/aida67-cli" "$BIN_DIR/aida67-cli"
install -m 644 "$SCRIPT_DIR/aida67.png" "$ICON_DIR/aida67.png"

"$BIN_DIR/aida67-cli" install-desktop --bin-dir "$BIN_DIR"

echo "AIDA67 установлен!"
echo "  GUI: $BIN_DIR/aida67-gui"
echo "  CLI: $BIN_DIR/aida67-cli"
echo "  Ссылки aida67:// зарегистрированы."
EOF
chmod +x "$STAGE/install.sh"

tar -C "$DIST_DIR" -czf "$DIST_DIR/aida67-linux-x86_64.tar.gz" "aida67-linux-x86_64"
rm -rf "$STAGE"
ls -lh "$DIST_DIR/aida67-linux-x86_64.tar.gz"
