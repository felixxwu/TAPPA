#!/bin/bash
# Pixel parity of the UI: Godot (windowed, 1280x720 frame) and the Rust viewer render the same pages over a flat colour, then tools/ui_pixels.py diffs them.
#   tools/ui_pixel_check.sh            capture both sides, then compare
#   tools/ui_pixel_check.sh capture    capture only        tools/ui_pixel_check.sh compare [page...]   compare only
# Needs GODOT (windowed, so a display), cargo, python3 with Pillow and numpy. Output and diffs: build/visual_diff/ui/.
cd "$(dirname "$0")/.." || exit 1
GODOT=${GODOT:-/Applications/Godot.app/Contents/MacOS/Godot}
OUT=build/visual_diff/ui
HEADLESS=""
SOFT=""
[[ $(uname) == Linux ]] && HEADLESS="xvfb-run -a" SOFT="--software"
mode=${1:-all}
if [[ $mode == all || $mode == capture ]]; then
	rm -rf "$OUT/godot" "$OUT/rust" && mkdir -p "$OUT/godot" "$OUT/rust"
	UI_SHOTS=$PWD/$OUT/godot $HEADLESS "$GODOT" --path . --fixed-fps 60 res://benchmark/menu_flow.tscn -- --golden --seed=90210 --out="$PWD/$OUT/menu_flow.jsonl" >"$OUT/godot.log" 2>&1 || { tail -40 "$OUT/godot.log"; echo "ui_pixel_check: godot capture failed"; exit 1; }
	$HEADLESS cargo run --release -q -p app --bin viewer -- $SOFT --ui-shot=all --out="$OUT/rust" || { echo "ui_pixel_check: rust capture failed"; exit 1; }
fi
[[ $mode == all || $mode == compare ]] && python3 tools/ui_pixels.py "${@:2}"
