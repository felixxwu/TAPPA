#!/usr/bin/env bash
# Builds the Rust wasm viewer and serves it on http://localhost:<port> (cross-origin isolated, as threads need).
# Works on macOS, Linux and Windows (Git Bash). Needs cargo (rustup) and python3; with no build/neutral it fetches the
# game's data from CI (tools/fetch_viewer_data.sh, needs gh signed in).
#   ./web_start.sh              build, then serve on 8080 and open the playable game (?replay=1&full=1 plays the benchmark replay)
#   ./web_start.sh 9000         custom port
#   ./web_start.sh --no-build   serve the existing build/viewer
#   ./web_start.sh --no-watch   don't rebuild when the code changes
# While serving, a change rebuilds in the background, labs first, and the game tab's title shows "Rebuilding" or "Build failed".
# Open labs reload themselves; the game tab does too, unless only config/game.toml or config/catalogue/sounds.json changed.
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

# Two hashes of the watched files' paths, sizes and mtimes: without the tuning files, then with them.
source_stamp() {
  "$PY" - crates third_party config web/game fonts Cargo.toml Cargo.lock tools/build_viewer_web.sh tools/levels <<'PY'
import hashlib, os, sys
tuning = {os.path.normpath(p) for p in ("config/game.toml", "config/catalogue/sounds.json")}
code, every = hashlib.md5(), hashlib.md5()
for root in sys.argv[1:]:
    paths = [root] if os.path.isfile(root) else sorted(os.path.join(d, f) for d, _, fs in os.walk(root) for f in fs)
    for p in paths:
        try: st = os.stat(p)
        except OSError: continue
        line = f"{p} {st.st_size} {st.st_mtime_ns}\n".encode()
        every.update(line)
        if os.path.normpath(p) not in tuning: code.update(line)
print(code.hexdigest(), every.hexdigest())
PY
}

# A bad sound catalogue still compiles, then panics when the game or a lab reads it.
check_sounds() {
  "$PY" - config/catalogue/sounds.json <<'PY'
import json, sys
try: json.load(open(sys.argv[1], encoding="utf-8"))
except ValueError as e: sys.exit(f"{sys.argv[1]}: {e}")
PY
  [ $? = 0 ] && cargo run -q -p synth --example check_sounds
}

run() {
  local log
  log="$("$@" 2>&1)" || { printf '%s\n' "$log" | grep -v '^ *Compiling ' >&2; return 1; }
}

# Taken before each build, so an edit saved while one runs starts another.
BUILT="$(source_stamp)"
if [ "$BUILD" = 1 ]; then
  check_sounds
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
  [ "${1:-}" = same-id ] || BUILD_ID="$(date +%s)-$RANDOM"
  echo "$BUILD_ID" > "$ID"
}
stage

if [ "$WATCH" = 1 ]; then
  SHIPPED="${BUILT%% *}"
  # Job control gives the watcher its own process group, so quitting can stop a build in progress too.
  set -m
  (
    while sleep 2; do
      [ "$(source_stamp)" = "$BUILT" ] && continue
      sleep 1
      BUILT="$(source_stamp)"
      echo "[watch] change saved, rebuilding..."
      echo building > "$ID"
      start=$SECONDS
      if run check_sounds && run tools/build_labs.sh; then
        echo "[watch] labs rebuilt in $((SECONDS - start))s; rebuilding the game..."
        start=$SECONDS
        if run tools/build_viewer_web.sh; then
          if [ "${BUILT%% *}" = "$SHIPPED" ]; then
            stage same-id
            echo "[watch] game rebuilt in $((SECONDS - start))s; reload its tab when you're ready."
          else
            stage
            SHIPPED="${BUILT%% *}"
            echo "[watch] game rebuilt in $((SECONDS - start))s."
          fi
          continue
        fi
      fi
      echo failed > "$ID"
      echo "[watch] rebuild FAILED; still serving the last good build."
    done
  ) </dev/null &
  WATCHER=$!
  set +m
  trap 'kill -- -"$WATCHER" 2>/dev/null' EXIT
fi

URL="http://localhost:$PORT/"
echo "serving $OUT at $URL"
echo "labs index: ${URL}labs"
echo "sound lab: ${URL}sound"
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
