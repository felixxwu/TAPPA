#!/bin/bash
# Bakes a level with the Rust bake crate (no Godot) and publishes it (tools/publish_bake.sh). Usage: tools/bake_level.sh [tools/levels/<name>.json], defaulting to GameConfig.level_path
cd "$(dirname "$0")/.." || exit 1
save=${1:-$(grep -o 'var level_path.*"res://[^"]*"' scripts/game_config.gd | grep -o 'res://[^"]*')}
save=${save#res://}
cargo run -q -p bake --release -- "$save" || exit 1
exec tools/publish_bake.sh "$save"
