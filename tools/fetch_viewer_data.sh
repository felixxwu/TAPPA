#!/usr/bin/env bash
# Downloads the game's data (build/neutral and the level's .bake.bin) from CI's `viewer-data` artifact, so a machine
# with no local import can run the game. Picks the artifact built from HEAD, else the newest one.
# Needs gh, signed in (artifacts are only served to a signed-in user, even on a public repo).
#   tools/fetch_viewer_data.sh          fetch if build/neutral is missing, else re-import it from the repo
#   tools/fetch_viewer_data.sh --force  replace build/neutral with CI's copy
set -euo pipefail
cd "$(dirname "$0")/.."

# Existing data is re-imported, or images added since it was made would be missing.
[ "${1:-}" = --force ] || { [ -d build/neutral ] && exec cargo run --release -q -p import --bin import -- --out build/neutral; }
command -v gh >/dev/null || { echo "fetch_viewer_data: needs the GitHub CLI (gh); or build the data with: cargo run --release -p import --bin import -- --out build/neutral && tools/fetch_bakes.sh" >&2; exit 1; }
gh auth status >/dev/null 2>&1 || { echo "fetch_viewer_data: gh is not signed in; run: gh auth login" >&2; exit 1; }

HEAD_SHA=$(git rev-parse HEAD)
RUN=$(gh api "repos/{owner}/{repo}/actions/artifacts?name=viewer-data&per_page=50" --jq \
  "[.artifacts[] | select(.expired | not)] | (map(select(.workflow_run.head_sha == \"$HEAD_SHA\")) + .)[0].workflow_run.id // empty")
[ -n "$RUN" ] || { echo "fetch_viewer_data: no unexpired viewer-data artifact on GitHub" >&2; exit 1; }

echo "fetching viewer-data from run $RUN..."
TMP=$(mktemp -d build/viewer-data.XXXXXX 2>/dev/null || { mkdir -p build && mktemp -d build/viewer-data.XXXXXX; })
trap 'rm -rf "$TMP"' EXIT
gh run download "$RUN" -n viewer-data -D "$TMP"
# The artifact keeps the repo-relative paths: build/neutral/... and tools/levels/<level>.bake.bin.
[ -d "$TMP/build/neutral" ] || { echo "fetch_viewer_data: viewer-data artifact has no build/neutral; local data left as it was" >&2; exit 1; }
rm -rf build/neutral && mv "$TMP/build/neutral" build/neutral
cp "$TMP"/tools/levels/*.bake.bin tools/levels/
echo "fetched build/neutral and $(cd "$TMP/tools/levels" && ls *.bake.bin)"
