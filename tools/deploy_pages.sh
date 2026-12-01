#!/usr/bin/env bash
# Publish build/web (from ./build_web.sh) to Cloudflare Pages at https://tappa.felixwu.me.
#
#   tools/deploy_pages.sh             # stage build/pages, upload the big files to R2, deploy
#   tools/deploy_pages.sh --dry-run   # stage only, and print the upload/deploy commands
#
# Needs CLOUDFLARE_API_TOKEN and CLOUDFLARE_ACCOUNT_ID (or a `wrangler login`).
# Every engine file goes under /b/<build-id>/, so a new build never reuses a cached URL.
# Pages rejects files over 25 MiB, so those (index.wasm, index.pck, which holds the
# level bake) go to the R2 bucket instead, gzipped, since Cloudflare doesn't compress
# them on the way out; cloudflare/functions/b/[[path]].js serves them from the same
# origin. See features/release-pipeline.md.
# If build/viewer (tools/build_viewer_web.sh) and build/neutral (tools/neutral_check.sh) exist (all of neutral but the manifest: play mode loads the car, models, fonts, icons and music), the
# Rust viewer goes up too: its page at /rust/, its files and data under /b/<build-id>/rust/.
set -euo pipefail
cd "$(dirname "$0")/.."

DRY_RUN=false
case "${1:-}" in
  --dry-run) DRY_RUN=true ;;
  "") ;;
  *) echo "error: unknown flag $1 (known: --dry-run)" >&2; exit 2 ;;
esac

WEB="build/web"
OUT="build/pages"
BUCKET="tappa-builds"
LIMIT=$((25 * 1024 * 1024))
WRANGLER=(npx --yes wrangler@4)
[[ -f "$WEB/index.html" ]] || { echo "error: $WEB/index.html missing; run ./build_web.sh first" >&2; exit 1; }

BUILD_ID="$(date -u +%Y%m%d%H%M%S)-$(git rev-parse --short HEAD 2>/dev/null || echo nogit)"
run() { if $DRY_RUN; then echo "+ $*"; else "$@"; fi; }

GZ="build/pages-r2"
rm -rf "$OUT" "$GZ"
mkdir -p "$OUT/b/$BUILD_ID" "$GZ"
cp cloudflare/_headers docs/sign-in.html docs/privacy-policy.html "$OUT/"
# Without a 404.html, Pages answers unknown paths with index.html, which would be cached forever under /b/.
echo "Not found" > "$OUT/404.html"

for f in "$WEB"/index.*; do
  name="$(basename "$f")"
  case "$name" in
    *.import) ;;
    index.html|*.png) cp "$f" "$OUT/" ;;
    *)
      if (( $(wc -c < "$f") > LIMIT )); then
        gzip -9 -c "$f" > "$GZ/$name"
        run "${WRANGLER[@]}" r2 object put "$BUCKET/b/$BUILD_ID/$name" --file "$GZ/$name" \
          --content-encoding gzip --remote
      else
        cp "$f" "$OUT/b/$BUILD_ID/"
      fi ;;
  esac
done

# Copies one file under /b/<id>/<rel>, or gzips it to R2 when Pages would refuse it.
put() {
  local src="$1" rel="$2" name
  if (( $(wc -c < "$src") > LIMIT )); then
    name="$(echo "$rel" | tr / _)"
    gzip -9 -c "$src" > "$GZ/$name"
    run "${WRANGLER[@]}" r2 object put "$BUCKET/b/$BUILD_ID/$rel" --file "$GZ/$name" --content-encoding gzip --remote
  else
    mkdir -p "$OUT/b/$BUILD_ID/$(dirname "$rel")"
    cp "$src" "$OUT/b/$BUILD_ID/$rel"
  fi
}

if [[ -f build/viewer/viewer.js && -f build/neutral/level_geometry.tapn ]]; then
  python3 tools/web_manifest.py build/viewer/preload.json build/viewer build/neutral tools/levels
  while IFS= read -r f; do put "$f" "rust/${f#build/viewer/}"; done < <(find build/viewer -type f ! -name index.html ! -name hafren.rec ! -name car_setup.json ! -path "build/viewer/car_setups/*")
  while IFS= read -r f; do put "$f" "rust/neutral/${f#build/neutral/}"; done < <(find build/neutral -type f ! -name godot.manifest)
  for f in tools/levels/*.bake.bin tools/levels/*.buildings.bin tools/levels/*.json; do put "$f" "rust/levels/$(basename "$f")"; done
  mkdir -p "$OUT/rust"
  # The game fetches these relative to the page, so they sit beside it (small enough for Pages).
  for f in hafren.rec car_setup.json car_setups; do [[ -e build/viewer/$f ]] && cp -R "build/viewer/$f" "$OUT/rust/"; done
  V="/b/$BUILD_ID/rust"
  sed -e "s|from './viewer.js'|from '$V/viewer.js'|" \
      -e "s|from './loader.js'|from '$V/loader.js'|" \
      -e "s|const ROOT = './'|const ROOT = '$V/'|" \
      -e "s|query.get('assets') \|\| 'neutral'|query.get('assets') \|\| '$V/neutral'|" \
      -e "s|query.get('levels') \|\| 'levels'|query.get('levels') \|\| '$V/levels'|" \
      build/viewer/index.html > "$OUT/rust/index.html"
  for want in "from '$V/viewer.js'" "from '$V/loader.js'" "const ROOT = '$V/'" "|| '$V/neutral'" "|| '$V/levels'"; do
    grep -qF -- "$want" "$OUT/rust/index.html" || { echo "error: viewer index.html rewrite missed $want" >&2; exit 1; }
  done
else
  echo "note: no build/viewer or build/neutral, deploying without the viewer"
fi

# Point Godot's loader at /b/<id>/: it fetches <executable>.js/.wasm/.pck and the audio worklets.
P="b/$BUILD_ID"
sed -i.tmp \
  -e "s|\"executable\":\"index\"|\"executable\":\"$P/index\"|" \
  -e "s|\"index\\.pck\":|\"$P/index.pck\":|" \
  -e "s|\"index\\.wasm\":|\"$P/index.wasm\":|" \
  -e "s|src=\"index\\.js\"|src=\"$P/index.js\"|" \
  "$OUT/index.html" && rm -f "$OUT/index.html.tmp"
for want in "\"executable\":\"$P/index\"" "\"$P/index.pck\":" "\"$P/index.wasm\":" "src=\"$P/index.js\""; do
  grep -qF "$want" "$OUT/index.html" || { echo "error: index.html rewrite missed $want (Godot's shell changed?)" >&2; exit 1; }
done

echo "=== staged $OUT as build $BUILD_ID ==="
( cd cloudflare && run "${WRANGLER[@]}" pages deploy --project-name tappa --branch main --commit-dirty=true )
