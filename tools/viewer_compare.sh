#!/usr/bin/env bash
# Runs the Godot level replay without the level (--off=viewer), then Godot and the Rust viewer shots of the same camera ticks, and writes side-by-side + diff images to build/compare/<tick>.png.
# Usage: tools/viewer_compare.sh [tick,tick,...]   (needs build/neutral, xvfb-run, lavapipe, Pillow)
# Godot's camera and car come from camera_path.tapn, the same 15 camera floats the viewer flies. Report-only by default: the viewer has no props, effects or UI yet. Set MAX_DIFF to make a tick's mean diff fail.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
GODOT="${GODOT:-godot}"
TICKS="${1:-0,600,1200,1800}"
OUT=build/compare
rm -rf "$OUT"; mkdir -p "$OUT/godot" "$OUT/viewer"

"$GODOT" --path . res://benchmark/level_replay.tscn -- --off=viewer || echo "godot replay failed (label level-replay-hafren-off-viewer)"

cargo build --release -p app --bin viewer
LOG="$OUT/viewer.log"
target/release/viewer --shot="$TICKS" --out="$OUT/viewer" --software | tee "$LOG"
CAP_CAMERA="build/neutral/camera_path.tapn" CAP_TICKS="$TICKS" CAP_OUT="$PWD/$OUT/godot" xvfb-run -a "$GODOT" --path . res://tools/level_view_capture.tscn

python3 - "$OUT" "$TICKS" "${MAX_DIFF:-256}" <<'PY'
import sys
from PIL import Image, ImageChops
out, ticks, limit = sys.argv[1], sys.argv[2].split(","), float(sys.argv[3])
bad = []
for i, t in enumerate(ticks):
    g = Image.open(f"{out}/godot/{i}.png").convert("RGB")
    v = Image.open(f"{out}/viewer/{t}.png").convert("RGB").resize(g.size)
    d = ImageChops.difference(g, v)
    sheet = Image.new("RGB", (g.width * 3, g.height))
    for k, im in enumerate((g, v, d.point(lambda x: min(255, x * 4)))):
        sheet.paste(im, (k * g.width, 0))
    sheet.save(f"{out}/{t}.png")
    mean = sum(sum(px) for px in d.resize((32, 32)).getdata()) / (32 * 32 * 3)
    print(f"tick {t}: mean diff {mean:.1f}/255 -> {out}/{t}.png")
    if mean > limit:
        bad.append(t)
if bad:
    sys.exit(f"viewer_compare: mean diff over {limit}/255 at ticks {','.join(bad)}")
PY
