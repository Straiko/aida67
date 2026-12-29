#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="$ROOT/dist"
mkdir -p "$DIST_DIR"

if [ ! -f "$DIST_DIR/sing-box.exe" ]; then
  echo "==> Downloading sing-box 1.14.12 for Windows amd64..."
  TMP_SB="$(mktemp -d)"
  curl -fsSL "https://github.com/SagerNet/sing-box/releases/download/v1.14.12/sing-box-1.14.12-windows-amd64.zip" -o "$TMP_SB/sing-box-1.14.12-windows-amd64.zip"
  unzip -q "$TMP_SB/sing-box-1.14.12-windows-amd64.zip" -d "$TMP_SB"
  cp "$TMP_SB/sing-box-1.14.12-windows-amd64/sing-box.exe" "$DIST_DIR/sing-box.exe"
  rm -rf "$TMP_SB"
fi

echo "==> Compressing sing-box.exe for single-file AIDA67.exe embedding..."
gzip -9 -c "$DIST_DIR/sing-box.exe" > "$ROOT/assets/sing-box-win64.exe.gz"
ls -lh "$ROOT/assets/sing-box-win64.exe.gz"

echo "==> Cross-compiling standalone AIDA67.exe (x86_64-pc-windows-gnu + embedded sing-box)..."
(cd "$ROOT" && cargo build --release --target x86_64-pc-windows-gnu -p aida67-linux-gui --features embed-singbox)

cp "$ROOT/target/x86_64-pc-windows-gnu/release/aida67-gui.exe" "$DIST_DIR/AIDA67.exe"
ls -lh "$DIST_DIR/AIDA67.exe"
