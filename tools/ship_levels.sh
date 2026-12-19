#!/usr/bin/env bash
# Copies the levels' game files into a folder to ship, leaving the raw heights and trees (which the bake replaces) out of each level save.
# Each shipped save is stamped with the neutral key of the full save (`neutralKey`), so the game's stale-bake check still matches the bake.
# Usage: tools/ship_levels.sh <out dir>
set -euo pipefail
OUT="${1:?usage: tools/ship_levels.sh <out dir>}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
cd "$ROOT/tools/levels"
cp ./*.bake.bin ./*.buildings.bin "$OUT/"
"$(command -v python3 || command -v python)" - "$OUT" "$ROOT" ./*.json <<'PY'
import json, os, subprocess, sys
out, root = sys.argv[1], sys.argv[2]
for save in sys.argv[3:]:
    key = subprocess.run(["cargo", "run", "-q", "-p", "bake", "--release", "--", "--key", os.path.abspath(save)], cwd=root, check=True, stdout=subprocess.PIPE, text=True).stdout.strip()
    with open(save, encoding="utf-8") as f:
        d = json.load(f)
    for k in ("heightWebp", "treesBin"):
        d.pop(k, None)
    d["neutralKey"] = key
    with open(os.path.join(out, os.path.basename(save)), "w", encoding="utf-8") as f:
        json.dump(d, f, separators=(",", ":"), ensure_ascii=False)
PY
