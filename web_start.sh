#!/usr/bin/env bash
# Builds the Rust wasm viewer and serves it on http://localhost:<port> (cross-origin isolated, as threads need).
# Works on macOS, Linux and Windows (Git Bash). Needs cargo (rustup) and python3; with no build/neutral it fetches the
# game's data from CI (tools/fetch_viewer_data.sh, needs gh signed in).
#   ./web_start.sh              build, then serve on 8080 and open the playable game (?replay=1&full=1 plays the benchmark replay)
#   ./web_start.sh 9000         custom port
#   ./web_start.sh --no-build   serve the existing build/viewer
#   ./web_start.sh --no-watch   don't rebuild when the code changes
# While serving, a code change rebuilds in the background and the open tab's title shows "Rebuilding" (then the tab reloads itself) or "Build failed".
# Labs (tools/<name>_lab.html) are served too: http://localhost:8080/labs lists them all; /buildings, /trees, /shop, ... open one
set -euo pipefail
cd "$(dirname "$0")"
. tools/host_cc.sh
export PATH="$HOME/.cargo/bin:$PATH"
PY=$(command -v python3 || command -v python) || { echo "needs python3" >&2; exit 1; }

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
tools/fetch_viewer_data.sh

# A hash of every watched file's path, size and mtime (python, so it reads the same on every OS).
source_stamp() {
  "$PY" - crates third_party config web/game fonts Cargo.toml Cargo.lock tools/build_viewer_web.sh tools/levels <<'PY'
import hashlib, os, sys
h = hashlib.md5()
for root in sys.argv[1:]:
    paths = [root] if os.path.isfile(root) else sorted(os.path.join(d, f) for d, _, fs in os.walk(root) for f in fs)
    for p in paths:
        try: st = os.stat(p)
        except OSError: continue
        h.update(f"{p} {st.st_size} {st.st_mtime_ns}\n".encode())
print(h.hexdigest())
PY
}

# Taken before each build, so an edit saved while one runs starts another.
BUILT="$(source_stamp)"
if [ "$BUILD" = 1 ]; then
  tools/wasm_bindgen.sh
  tools/build_viewer_web.sh
  tools/build_labs.sh
  # The car meshes the aero lab shows.
  cargo run --release -q -p app --example lab_cars
fi
[ -f "$OUT/viewer.js" ] || { echo "no $OUT/viewer.js; run without --no-build" >&2; exit 1; }

ID=build/rust-web/web-build-id
mkdir -p build/rust-web

# After every build: data folders beside the page, and a poller that reloads the tab when a newer build is ready.
stage() {
  ln -sfn ../neutral "$OUT/neutral"
  ln -sfn ../../tools/levels "$OUT/levels"
  mkdir -p "$OUT/build" && ln -sfn ../../neutral "$OUT/build/neutral"
  "$PY" tools/web_manifest.py "$OUT/preload.json" "$OUT" "$OUT/neutral" "$OUT/levels"
  "$PY" - "$OUT/index.html" <<'PY'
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
stage

if [ "$WATCH" = 1 ]; then
  (
    while sleep 2; do
      [ "$(source_stamp)" = "$BUILT" ] && continue
      sleep 1
      BUILT="$(source_stamp)"
      echo "[watch] code changed, rebuilding..."
      echo building > "$ID"
      if tools/build_viewer_web.sh >/dev/null 2>&1 && tools/build_labs.sh >/dev/null 2>&1; then stage; echo "[watch] rebuilt."; else echo failed > "$ID"; echo "[watch] rebuild FAILED (run tools/build_viewer_web.sh or tools/build_labs.sh to see why)."; fi
    done
  ) &
  WATCHER=$!
  trap 'kill "$WATCHER" 2>/dev/null' EXIT
fi

URL="http://localhost:$PORT/"
echo "serving $OUT at $URL"
echo "labs index: ${URL}labs"
echo "labs: ${URL}buildings  ${URL}trees  ${URL}cargo  ${URL}shop ... (any tools/<name>_lab.html as /<name>)"
open_url() {
  case "$(uname -s)" in
    Darwin) open "$1" ;;
    MINGW*|MSYS*|CYGWIN*) start "" "$1" ;;
    *) xdg-open "$1" ;;
  esac
}
(sleep 1 && open_url "$URL" >/dev/null 2>&1 || true) &
"$PY" tools/bench_collector.py "$OUT" "$PORT" build/rust-web/bench
