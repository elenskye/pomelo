#!/usr/bin/env bash
# The native editor (native/editor, docs/architecture.md「见字如面的写字框（原生）」): this Mac has the command line tools only and SwiftPM fails there,
# so plain swiftc. One module: the lab and the tests compile Sources/ together with their own files (no `public` needed).
#   native.sh lib <dir>    libpomelo_editor.a into <dir> (src-tauri/build.rs)
#   native.sh test [name]  build and run Tests/ (non-zero exit = failed); `name`: only the checks holding it
#   native.sh long [seeds] [-steps n] [-every n]   the long test (LongTests.swift), optimised: 15 seeds of 1000 steps each; also in native/build/long.txt
#   native.sh soak [minutes] [seeds] [-reopen seconds]   the same steps for that long (45), the article closed and opened again every five minutes; each seed (1) in native/build/soak-<seed>.txt, all side by side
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
  long|soak)
    if [ ! -x "$OUT/editor-long" ] || [ -n "$(find native/editor/Sources native/editor/Tests scripts/native.sh -newer "$OUT/editor-long.began" | head -1)" ]; then
      touch "$OUT/editor-long.began"
      swiftc "${FLAGS[@]}" -O -wmo -o "$OUT/editor-long.new" "${SRC[@]}" $(find native/editor/Tests -name '*.swift' | sort)
      mv "$OUT/editor-long.new" "$OUT/editor-long" # (one that is running goes on with the old)
    fi
    # (sets in the same order every time)
    export SWIFT_DETERMINISTIC_HASHING=1
if [ "$1" = soak ]; then
      seeds=(); more=(); minutes=45
      [[ ${2:--} == -* ]] || { minutes=$2; shift; }
      for a in "${@:2}"; do if [ ${#more[@]} -eq 0 ] && [[ $a != -* ]]; then seeds+=("$a"); else more+=("$a"); fi; done
      [ ${#seeds[@]} -gt 0 ] || seeds=(1)
      rm -f "$OUT"/soak-*.txt
      pids=(); bad=0
      for s in "${seeds[@]}"; do "$OUT/editor-long" -soak "$minutes" "$s" ${more[@]+"${more[@]}"} > "$OUT/soak-$s.txt" 2>&1 & pids+=($!); done
      for p in "${pids[@]}"; do wait "$p" || bad=1; done
      for s in "${seeds[@]}"; do echo "seed $s"; grep -a "min,\|^✗\|^✓" "$OUT/soak-$s.txt"; done
      exit $bad
    fi
    # every seed a process of its own (one that crashes takes no other with it), four side by side
    seeds=(); more=()
    for a in "${@:2}"; do if [ ${#more[@]} -eq 0 ] && [[ $a != -* ]]; then seeds+=("$a"); else more+=("$a"); fi; done
    [ ${#seeds[@]} -gt 0 ] || seeds=(11 1 2 3 4 5 6 7 8 9 10 13 24 27 31)
    rm -f "$OUT"/long-*.txt
    bad=0
    printf '%s\n' "${seeds[@]}" | xargs -P 4 -I{} sh -c 's=$1; shift; "$0" -long "$s" "$@" > "'"$OUT"'/long-$s.txt" 2>&1' "$OUT/editor-long" {} ${more[@]+"${more[@]}"} || bad=1
    for s in $(printf '%s\n' "${seeds[@]}" | sort -n); do cat "$OUT/long-$s.txt"; done | tee "$OUT/long.txt"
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
  *) echo "native.sh lib <dir> | test [name] | long [seeds] | soak [minutes] | parity [texts.json] | lab | keys | latency" >&2; exit 2 ;;
esac
