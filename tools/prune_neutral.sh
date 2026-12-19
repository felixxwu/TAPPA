#!/usr/bin/env bash
# Deletes from a copy of the importer's output the files the Rust game never loads (the list is tools/neutral_unshipped.txt) and packs every texture to lossy WebP (pack_textures), so every platform ships the same slimmed data.
# Usage: tools/prune_neutral.sh <neutral dir>   (run it on a staged copy, or in CI on build/neutral after the asset check)
set -euo pipefail
DIR="$(cd "${1:?usage: tools/prune_neutral.sh <neutral dir>}" && pwd)"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
LIST="$ROOT/tools/neutral_unshipped.txt"
bytes=0; files=0
cd "$DIR"
shopt -s nullglob
while IFS= read -r pat; do
  [[ -z "$pat" || "$pat" == \#* ]] && continue
  for f in $pat; do
    [[ -f "$f" ]] || continue
    bytes=$((bytes + $(wc -c < "$f"))); files=$((files + 1)); rm -f "$f"
  done
done < "$LIST"
echo "prune_neutral: removed $files files, $((bytes / 1024)) KiB from $DIR"
cd "$ROOT"
cargo run --release -q -p import --bin pack_textures -- "$DIR"
