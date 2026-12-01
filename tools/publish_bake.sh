#!/bin/bash
# Uploads a level's neutral .bake.bin to the `bakes` GitHub release as <name>-<key>.bake.bin, the key coming from the bake crate (no Godot). Usage: tools/publish_bake.sh [tools/levels/<name>.json], defaulting to GameConfig.level_path
cd "$(dirname "$0")/.." || exit 1
save=${1:-$(grep -o 'var level_path.*"res://[^"]*"' scripts/game_config.gd | grep -o 'res://[^"]*')}
save=${save#res://}
bin="${save%.json}.bake.bin"
[ -f "$bin" ] || { echo "$save: no $bin; run tools/bake_level.sh first"; exit 1; }
key=$(cargo run -q -p bake --release -- --key "$save") || exit 1
grep -aq "\"neutral_key\":\"$key\"" "$bin" || { echo "$save: $bin is stale (its key is not $key); run tools/bake_level.sh"; exit 1; }
grep -aq '"vis_every":0[,}]' "$bin" && { echo "$save: $bin has no tree visibility baked yet"; exit 1; }
asset="$(mktemp -d)/$(basename "${save%.json}")-$key.bake.bin"
cp "$bin" "$asset"
gh release view bakes >/dev/null 2>&1 || gh release create bakes --title "Level bakes" --notes "Built by tools/bake_level.sh; fetched by tools/fetch_bakes.sh"
gh release upload bakes "$asset" --clobber
echo "published $(basename "$asset")"
