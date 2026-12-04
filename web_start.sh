#!/usr/bin/env bash
# Builds the Rust wasm viewer and serves it on http://localhost:<port> (cross-origin isolated, as threads need).
#   ./start_web.sh              build, then serve on 8080 and open the playable game (?replay=1&full=1 plays the benchmark replay)
#   ./start_web.sh 9000         custom port
#   ./start_web.sh --no-build   serve the existing build/viewer
#   ./start_web.sh --no-watch   don't rebuild when the code changes
# While serving, a code change rebuilds in the background and the open tab's title shows "Rebuilding" (then the tab reloads itself) or "Build failed".
# Labs (tools/<name>_lab.html) are served too: http://localhost:8080/labs lists them all; /buildings, /trees, /shop, ... open one
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

PORT=8080
BUILD=1
WATCH=1
for a in "$@"; do
  case "$a" in
    --no-build) BUILD=0 ;;
    --no-watch) WATCH=0 ;;
    *) PORT="$a" ;;
  esac
done

OUT=build/viewer
if [ "$BUILD" = 1 ]; then
  command -v wasm-bindgen >/dev/null || cargo install wasm-bindgen-cli@"$(grep -E '^wasm-bindgen = ' crates/app/Cargo.toml | grep -oE '[0-9]+\.[0-9]+\.[0-9]+')" --locked
  tools/build_viewer_web.sh
  tools/build_labs.sh
fi
[ -f "$OUT/viewer.js" ] || { echo "no $OUT/viewer.js; run without --no-build" >&2; exit 1; }

ID=build/rust-web/web-build-id
mkdir -p build/rust-web

# After every build: data folders beside the page, and a poller that reloads the tab when a newer build is ready.
stage() {
  ln -sfn ../neutral "$OUT/neutral"
  ln -sfn ../../tools/levels "$OUT/levels"
  mkdir -p "$OUT/build" && ln -sfn ../../neutral "$OUT/build/neutral"
  python3 tools/web_manifest.py "$OUT/preload.json" "$OUT" "$OUT/neutral" "$OUT/levels"
  python3 - "$OUT/index.html" <<'PY'
import sys
p = sys.argv[1]
js = ("<script>(function(){var b=null;setInterval(function(){fetch('/build-id',{cache:'no-store'})"
      ".then(function(r){return r.ok?r.text():null}).then(function(t){if(t===null)return;t=t.trim();"
      "var m='';if(t==='building'||t==='failed'){m=t==='failed'?'\\u2717 Build failed | ':'\\u27f3 Rebuilding\\u2026 | ';if(b===null)b=''}else if(b===null)b=t;else if(t!==b){location.reload();return}"
      "var n=m+document.title.replace(/^[\\u27f3\\u2717] [^|]*\\| /,'');if(n!==document.title)document.title=n}).catch(function(){})},1000)})();</script>")
h = open(p, encoding="utf-8").read()
open(p, "w", encoding="utf-8").write(h.replace("</head>", js + "</head>", 1))
PY
  echo "$(date +%s)-$RANDOM" > "$ID"
}
[ -d build/neutral ] || { echo "build/neutral is missing; run tools/neutral_check.sh" >&2; exit 1; }
stage

source_stamp() {
  find crates config web/game fonts Cargo.toml Cargo.lock tools/build_viewer_web.sh tools/levels -type f -exec stat -f '%m %N' {} + 2>/dev/null | md5
}

if [ "$WATCH" = 1 ]; then
  (
    last="$(source_stamp)"
    while sleep 2; do
      [ "$(source_stamp)" = "$last" ] && continue
      sleep 1
      echo "[watch] code changed, rebuilding..."
      echo building > "$ID"
      if tools/build_viewer_web.sh >/dev/null 2>&1; then stage; echo "[watch] rebuilt."; else echo failed > "$ID"; echo "[watch] rebuild FAILED (run tools/build_viewer_web.sh to see why)."; fi
      last="$(source_stamp)"
    done
  ) &
  WATCHER=$!
  trap 'kill "$WATCHER" 2>/dev/null' EXIT
fi

URL="http://localhost:$PORT/"
echo "serving $OUT at $URL"
echo "labs index: ${URL}labs"
echo "labs: ${URL}buildings  ${URL}trees  ${URL}cargo  ${URL}shop ... (any tools/<name>_lab.html as /<name>)"
(sleep 1 && open "$URL" 2>/dev/null || true) &
python3 tools/bench_collector.py "$OUT" "$PORT" build/rust-web/bench
