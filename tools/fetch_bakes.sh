#!/bin/bash
# Downloads each shipped level's neutral bake from the `bakes` release into tools/levels/, by the key the bake crate computes (no Godot). Also fetches the recorded camera_path.tapn and level_geometry.tapn into build/neutral. Run by CI before exporting.
cd "$(dirname "$0")/.." || exit 1
for save in tools/levels/*.json; do
	name=$(basename "${save%.json}")
	[[ $name == *.* ]] && continue  # a sidecar like <level>.buildings.json, not a level
	key=$(cargo run -q -p bake --release -- --key "$save") || exit 1
	asset="$name-$key.bake.bin"
	gh release download bakes --pattern "$asset" --output "${save%.json}.bake.bin" --clobber 2>/dev/null \
		|| { echo "no bake published for $name ($asset); run: tools/bake_level.sh"; exit 1; }
done
# The replay's camera path and level geometry, recorded once from Godot; the game loads both at startup.
mkdir -p build/neutral
gh release download bakes -p camera_path.tapn -p level_geometry.tapn -D build/neutral --clobber || exit 1
