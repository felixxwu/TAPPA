#!/bin/bash
# Phase 4 parity check: Godot writes build/parity/ (one exporter per tools/parity/*.gd), then each Rust parity test must pass against it.
# Needs godot (set GODOT) and cargo. Run tools/fetch_bakes.sh first so the level bakes are present.
cd "$(dirname "$0")/.." || exit 1
GODOT=${GODOT:-godot}
OUT=build/parity
export TAPPA_PARITY_REQUIRED=1
rm -rf "$OUT" && mkdir -p "$OUT"
for f in tools/parity/*.gd; do
	[[ -e $f ]] || continue
	name=$(basename "$f" .gd)
	"$GODOT" --headless --path . res://tools/parity_export.tscn -- --only="$name" --out="$OUT" || { echo "parity_check: exporter $name failed"; exit 1; }
done
failed=()
tools/ui_pixel_check.sh capture || echo "parity_check: ui pixel capture failed, ui_pixels will skip"
for t in crates/parity/tests/*.rs; do
	[[ -e $t ]] || continue
	name=$(basename "$t" .rs)
	if set -o pipefail; cargo test -p parity --test "$name" -- --nocapture 2>&1 | tee "$OUT/$name.log"; then
		echo "parity_check: $name ok"
	else
		echo "parity_check: $name FAILED"
		failed+=("$name")
	fi
done
cargo test -p parity --lib || failed+=(lib)
if (( ${#failed[@]} )); then echo "parity_check: failed: ${failed[*]}"; exit 1; fi
echo "parity_check: all ok"
