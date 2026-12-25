#!/usr/bin/env bash
# Builds crates/labs into build/labs/labs.js, one script with the WASM inside, so a lab page also works opened from disk.
# A page loads it with <script src="../build/labs/labs.js"></script> and calls LABS.<export>.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=build/labs
cargo build -p labs --lib --release --target wasm32-unknown-unknown
mkdir -p "$OUT"
TMP="$(mktemp -d "$OUT/tmp.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT
wasm-bindgen target/wasm32-unknown-unknown/release/labs.wasm --out-dir "$TMP" --out-name labs --target no-modules --no-typescript
python3 - "$TMP" <<'PY'
import base64, hashlib, sys
out = sys.argv[1]
js = open(f"{out}/labs.js").read()
wasm = base64.b64encode(open(f"{out}/labs_bg.wasm", "rb").read()).decode()
js += f'\nwasm_bindgen.initSync({{ module: Uint8Array.from(atob("{wasm}"), c => c.charCodeAt(0)) }});\nconst LABS = wasm_bindgen;\n'
stamp = hashlib.md5(js.encode()).hexdigest()
open(f"{out}/labs.js", "w").write(js + f'LABS.stamp = "{stamp}";\n')
open(f"{out}/stamp.txt", "w").write(stamp)
PY
mv "$TMP/labs.js" "$OUT/labs.js"
# Open lab pages compare this with the stamp of the script they loaded, and reload when they differ.
mv "$TMP/stamp.txt" "$OUT/stamp.txt"
echo "built $OUT/labs.js"
