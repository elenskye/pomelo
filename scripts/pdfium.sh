#!/usr/bin/env bash
# PDFium (engine-pdf's `pdfium` feature, linked statically): an APFS clone (cp -c, no extra space) of
# agent-engine's copy (local/pdf/pdfium/) into src-tauri/vendor/pdfium (not in Git). .cargo/config.toml points the build there.
set -euo pipefail
cd "$(dirname "$0")/.."
SRC=${AGENT_ENGINE_DIR:-$HOME/Documents/GitHub/agent-engine}/local/pdf/pdfium/pdfium-mac-arm64
DST=src-tauri/vendor/pdfium
if [ -f "$DST/lib/libpdfium.a" ]; then
  exit 0
fi
if [ ! -f "$SRC/lib/libpdfium.a" ]; then
  echo "没找到 agent-engine 的 PDFium（$SRC）：先照 agent-engine engines/pdf/README.md 准备好" >&2
  exit 1
fi
mkdir -p "$DST/lib"
cp -c "$SRC/lib/libpdfium.a" "$DST/lib/"
cp -c "$SRC/LICENSE" "$DST/"
echo "PDFium 已克隆到 $DST"
