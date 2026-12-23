#!/usr/bin/env bash
# The native editor (native/editor, docs/editor/plan.md): this Mac has the command line tools only and SwiftPM fails there,
# so plain swiftc. One module: the lab and the tests compile Sources/ together with their own files (no `public` needed).
#   native.sh lib <dir>    libpomelo_editor.a into <dir> (src-tauri/build.rs)
#   native.sh test [name]  build and run Tests/ (non-zero exit = failed); `name`: only the checks holding it
#   native.sh parity [texts.json]  what the parser finds in every corpus/*.md (or in {name: text}), as JSON (editor-parity.mjs)
#   native.sh lab          「Pomelo Editor Lab」.app into ~/Applications, signed
#   native.sh keys         「Pomelo Keys」.app (native/keys), signed: 「辅助功能」 was granted to this identity and place
#   native.sh latency      native/build/latency: from a key to the picture changing, in any window (Bear's too)
set -euo pipefail
cd "$(dirname "$0")/.."
MACOS=27.0 # the same number: tauri.conf.json minimumSystemVersion, .cargo/config.toml MACOSX_DEPLOYMENT_TARGET
OUT=native/build
SIGN="Pomelo Self-Signed"
FLAGS=(-swift-version 5 -target "arm64-apple-macosx$MACOS" -module-name PomeloEditor)
SRC=()
while IFS= read -r f; do SRC+=("$f"); done < <(find native/editor/Sources -name '*.swift' | sort)
mkdir -p "$OUT"

# app <name> <bundle id> <executable> <built file> [extra plist]
app() {
  local a="$HOME/Applications/$1.app"
  mkdir -p "$a/Contents/MacOS"
  cat > "$a/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>$2</string>
<key>CFBundleName</key><string>$1</string>
<key>CFBundleExecutable</key><string>$3</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>2.2.0</string>
<key>LSMinimumSystemVersion</key><string>$MACOS</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSPrincipalClass</key><string>NSApplication</string>
${5:-}
</dict></plist>
P
  cp "$4" "$a/Contents/MacOS/$3"
  codesign -f -s "$SIGN" "$a" 2>/dev/null
  echo "$a"
}

# the tests' program; `fresh`: not again when it is newer than every source
tests() {
  if [ "${1:-}" = fresh ] && [ -x "$OUT/editor-test" ] && [ -e "$OUT/editor-test.began" ] && [ -z "$(find native/editor/Sources native/editor/Tests scripts/native.sh -newer "$OUT/editor-test.began" | head -1)" ]; then return; fi
  rm -f "$OUT/editor-test"
  touch "$OUT/editor-test.began"
  swiftc "${FLAGS[@]}" -Onone -o "$OUT/editor-test" "${SRC[@]}" $(find native/editor/Tests -name '*.swift' | sort)
}

case "${1:-}" in
  lib)
    dir=${2:?where to}
    swiftc "${FLAGS[@]}" -O -wmo -parse-as-library -emit-library -static -o "$dir/libpomelo_editor.a" "${SRC[@]}"
    ;;
  test)
    tests
    if [ $# -gt 1 ]; then "$OUT/editor-test" "${@:2}"; exit; fi
    # four parts side by side
    pids=()
    for i in 1 2 3 4; do "$OUT/editor-test" "-$i/4" & pids+=($!); done
    bad=0
    for p in "${pids[@]}"; do wait "$p" || bad=1; done
    exit $bad
    ;;
  parity)
    tests fresh >&2
    "$OUT/editor-test" -parity "${@:2}"
    ;;
  lab)
    swiftc "${FLAGS[@]}" -O -wmo -o "$OUT/editor-lab" "${SRC[@]}" $(find native/editor/Lab -name '*.swift' | sort)
    app "Pomelo Editor Lab" com.elenskye.pomelo.editor-lab editor-lab "$OUT/editor-lab"
    ;;
  keys)
    swiftc -swift-version 5 -target "arm64-apple-macosx$MACOS" -O -o "$OUT/keys" native/keys/main.swift
    app "Pomelo Keys" com.elenskye.pomelo.keys keys "$OUT/keys" "<key>LSUIElement</key><true/>"
    ;;
  latency)
    swiftc -swift-version 5 -target "arm64-apple-macosx$MACOS" -O -o "$OUT/latency" native/keys/latency.swift
    ;;
  *) echo "native.sh lib <dir> | test [name] | parity [texts.json] | lab | keys | latency" >&2; exit 2 ;;
esac
