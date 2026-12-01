#!/bin/bash
# Prints the UI palette run through the world's colour grade (Rust port of bake_ui_palette.gd); paste into scripts/ui_theme.gd.
cd "$(dirname "$0")/.." || exit 1
exec cargo run -q -p bake --release -- --ui-palette
