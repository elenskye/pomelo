#!/usr/bin/env bash
# Build the release .app and install it to /Applications (replacing the old one).
# The installed app uses the real data dir; its own startup migration backs up data first.
set -euo pipefail
cd "$(dirname "$0")/.."

# Signed with the fixed self-signed certificate (tauri.conf.json bundle.macOS.signingIdentity) so macOS
# sees every update as the same app: keychain items (柚子's API keys) stay readable.
if ! security find-identity -v -p codesigning | grep -q "Pomelo Self-Signed"; then
  echo "缺少签名证书 Pomelo Self-Signed（钥匙串访问 → 证书助理 → 创建证书，见 docs/architecture.md）" >&2
  exit 1
fi
bash scripts/pdfium.sh

pnpm tauri build --bundles app

SRC="src-tauri/target/release/bundle/macos/Pomelo OS.app"
DST="/Applications/Pomelo OS.app"

# Open: it quits (what is being written is kept first, native_editor/quit.rs), and only once it is really gone is it
# replaced; opened again after. It may stay (something couldn't be saved): then nothing is touched.
# (pomelo-mcp runs from the same bundle, for other programs: not this one)
running() {
  local s=0
  pgrep -f "^$DST/Contents/MacOS/pomelo( |$)" >/dev/null || s=$?
  # (1: none; more: it couldn't look)
  if [ "$s" -gt 1 ]; then echo "看不出 Pomelo 开没开着，没有替换。新版在 $SRC" >&2; exit 1; fi
  return "$s"
}
again=
if running; then
  again=1
  osascript -e 'quit app "Pomelo OS"' >/dev/null 2>&1 || true
  for _ in $(seq 60); do running || break; sleep 0.5; done
  if running; then
    echo "Pomelo 没有退出（可能有没存好的内容），没有替换。新版在 $SRC" >&2
    exit 1
  fi
fi
# Move (not copy): leaving the build output behind makes macOS list a second, real-data-using app.
rm -rf "$DST"
mv "$SRC" "$DST"
codesign --verify --strict "$DST"
if [ -n "$again" ]; then open "$DST"; fi
echo "已安装：$DST"
bash scripts/clean-build.sh --auto
