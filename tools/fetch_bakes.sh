#!/bin/bash
# Downloads each shipped level's neutral bake from the `bakes` release into tools/levels/, by the key the bake crate computes. Also fetches the recorded camera_path.tapn into build/neutral. Run by CI before exporting.
cd "$(dirname "$0")/.." || exit 1
# fetch <asset> <out>: over GitHub's REST API, as `gh release download` needs GraphQL, which Claude Code cloud sessions refuse.
fetch() {
	local id
	id=$(gh api 'repos/{owner}/{repo}/releases/tags/bakes' --jq ".assets[] | select(.name == \"$1\") | .id") && [[ -n $id ]] || return 1
	gh api -H 'Accept: application/octet-stream' "repos/{owner}/{repo}/releases/assets/$id" >"$2.part" && mv "$2.part" "$2"
}
for save in tools/levels/*.json; do
	name=$(basename "${save%.json}")
	[[ $name == *.* ]] && continue  # a sidecar like <level>.buildings.json, not a level
	key=$(cargo run -q -p bake --release -- --key "$save") || exit 1
	asset="$name-$key.bake.bin"
	fetch "$asset" "${save%.json}.bake.bin" \
		|| { echo "no bake published for $name ($asset); run: tools/bake_level.sh"; exit 1; }
done
# The replay's recorded camera path; the game loads it at startup.
mkdir -p build/neutral
fetch camera_path.tapn build/neutral/camera_path.tapn || exit 1
