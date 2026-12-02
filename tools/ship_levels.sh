#!/usr/bin/env bash
# Copies the levels' game files into a folder to ship, leaving the raw heights and trees (which the bake replaces) out of each level save.
# Usage: tools/ship_levels.sh <out dir>
set -euo pipefail
OUT="${1:?usage: tools/ship_levels.sh <out dir>}"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
cd "$(dirname "$0")/levels"
cp ./*.bake.bin ./*.buildings.bin "$OUT/"
"$(command -v python3 || command -v python)" - "$OUT" ./*.json <<'PY'
import json, os, sys
out = sys.argv[1]
for save in sys.argv[2:]:
    with open(save, encoding="utf-8") as f:
        d = json.load(f)
    for k in ("heightWebp", "treesBin"):
        d.pop(k, None)
    with open(os.path.join(out, os.path.basename(save)), "w", encoding="utf-8") as f:
        json.dump(d, f, separators=(",", ":"), ensure_ascii=False)
PY
