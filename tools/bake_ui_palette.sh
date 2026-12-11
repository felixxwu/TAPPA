#!/bin/bash
# Prints the UI palette run through the world's colour grade ; paste into crates/ui/src/theme.rs.
cd "$(dirname "$0")/.." || exit 1
exec cargo run -q -p bake --release -- --ui-palette
