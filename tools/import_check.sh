#!/bin/bash
# Phase 6.4 check: the Rust importer's .tapn files must match the ones Godot exports (exact, or within the tolerances in import_compare).
# Needs godot (set GODOT) and cargo. Drop this script when Godot is deleted.
cd "$(dirname "$0")/.." || exit 1
GODOT=${GODOT:-godot}
REF=build/neutral
OUT=build/import

rm -rf "$REF" "$OUT" && mkdir -p "$REF"
"$GODOT" --headless --path . res://tools/neutral_export.tscn -- --assets="$REF" || exit 1
cargo run --release -p import --bin import -- --out "$OUT" || exit 1
cargo run --release -p import --bin import_compare -- "$REF" "$OUT" | tee "$OUT/compare.txt"
[ "${PIPESTATUS[0]}" = 0 ] || exit 1
cargo run --release -p assets --bin asset_check -- "$OUT" > /dev/null || exit 1
echo "import_check: importer output is within tolerance of Godot's"
