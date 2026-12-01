#!/usr/bin/env bash
# Builds the threaded wasm viewer into build/viewer/ (needs a dated nightly for build-std + atomics).
# Needs: wasm-bindgen-cli at the same version as the crate, and wasi-sdk (tools/wasi_sdk.sh).
set -euo pipefail
cd "$(dirname "$0")/.."

NIGHTLY="${NIGHTLY:-nightly-2026-11-10}" # CI reads this default (grep) so there is one pin
OUT=build/viewer
export WASI_SDK="${WASI_SDK:-$(tools/wasi_sdk.sh)}"
export RUSTFLAGS="--cfg=web_sys_unstable_apis -C target-feature=+atomics,+bulk-memory,+mutable-globals -C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--max-memory=2147483648 -C link-arg=--export=__heap_base -C link-arg=--export=__data_end -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base -C link-arg=--entry=_initialize"

cargo "+$NIGHTLY" build -p app --lib --release --target wasm32-unknown-unknown -Z build-std=std,panic_abort

rm -rf "$OUT"
mkdir -p "$OUT"
wasm-bindgen target/wasm32-unknown-unknown/release/app.wasm --out-dir "$OUT" --out-name viewer --target web
# The rayon worker imports the package root, which a plain static server doesn't resolve; point it at the module file.
W="$OUT"/snippets/wasm-bindgen-rayon-*/src/workerHelpers.js
sed -i.bak "s|import('../../..')|import('../../../viewer.js')|" $W
# Stage messages so a hung initThreadPool shows how far each worker got (index.html logs them).
sed -i.bak -e "s|const pkg = await import|postMessage({ type: 'wbr_stage', s: 'importing' }); const pkg = await import|" \
  -e "s|await pkg.default(init);|postMessage({ type: 'wbr_stage', s: 'imported' }); await pkg.default(init); postMessage({ type: 'wbr_stage', s: 'wasm ready' });|" $W
rm -f "$OUT"/snippets/wasm-bindgen-rayon-*/src/workerHelpers.js.bak
# The page carries the loading screen's font inline so it can draw before anything downloads.
python3 - web/game/index.html fonts/Jersey10.ttf "$OUT/index.html" <<'PY'
import base64, sys
page, font, out = sys.argv[1:4]
open(out, "w").write(open(page).read().replace("__JERSEY10_B64__", base64.b64encode(open(font, "rb").read()).decode()))
PY
cp web/game/loader.js "$OUT/loader.js"
# The whole-game replay reads its recording and car setup next to the page; without them it falls back to the camera path.
cp benchmark/runs/hafren.rec "$OUT/" 2>/dev/null || true
# The car data is a committed snapshot of the Godot export (web/game/data); a fresh local export (build/parity) wins.
D=web/game/data; [ -f build/parity/car_setup.json ] && D=build/parity
cp "$D/car_setup.json" "$OUT/"
mkdir -p "$OUT/car_setups" && cp -R "$D/car_setups/." "$OUT/car_setups/"
echo "built $OUT"
