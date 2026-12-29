#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="$ROOT/dist"
STAGE="$DIST_DIR/aida67-windows-x86_64"

echo "==> Cross-compiling AIDA67 for Windows (x86_64-pc-windows-gnu)..."
(cd "$ROOT" && cargo build --release --target x86_64-pc-windows-gnu -p aida67-linux-cli -p aida67-linux-gui)

rm -rf "$STAGE" "$DIST_DIR/aida67-windows-x86_64.zip"
mkdir -p "$STAGE"

cp "$ROOT/target/x86_64-pc-windows-gnu/release/aida67-gui.exe" "$STAGE/aida67-gui.exe"
cp "$ROOT/target/x86_64-pc-windows-gnu/release/aida67-cli.exe" "$STAGE/aida67-cli.exe"

if [ ! -f "$DIST_DIR/sing-box.exe" ]; then
  echo "==> Downloading sing-box 1.14.12 for Windows amd64..."
  TMP_SB="$(mktemp -d)"
  curl -fsSL "https://github.com/SagerNet/sing-box/releases/download/v1.14.12/sing-box-1.14.12-windows-amd64.zip" -o "$TMP_SB/sing-box-1.14.12-windows-amd64.zip"
  unzip -q "$TMP_SB/sing-box-1.14.12-windows-amd64.zip" -d "$TMP_SB"
  cp "$TMP_SB/sing-box-1.14.12-windows-amd64/sing-box.exe" "$DIST_DIR/sing-box.exe"
  rm -rf "$TMP_SB"
fi
cp "$DIST_DIR/sing-box.exe" "$STAGE/sing-box.exe"

cat > "$STAGE/README.txt" <<'EOF'
AIDA67 VPN для Windows x64

Запуск:
1. Распакуйте весь архив в любую папку.
2. Запустите aida67-gui.exe (для системного TUN-режима запускайте от имени администратора; в обычном режиме работает через системный прокси).
3. sing-box.exe уже включён в папку и подхватится автоматически.
EOF

(cd "$DIST_DIR" && zip -qr "aida67-windows-x86_64.zip" "aida67-windows-x86_64")
rm -rf "$STAGE"
ls -lh "$DIST_DIR/aida67-windows-x86_64.zip"
