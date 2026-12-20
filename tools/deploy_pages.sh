#!/usr/bin/env bash
# Publish the Rust game to Cloudflare Pages at https://tappa.felixwu.me.
#
#   tools/deploy_pages.sh             # stage build/pages, upload the big files to R2, deploy
#   tools/deploy_pages.sh --dry-run   # stage only, and print the upload/deploy commands
#
# Needs build/viewer (tools/build_viewer_web.sh) and build/neutral (the importer, features/asset-importer.md),
# plus CLOUDFLARE_API_TOKEN and CLOUDFLARE_ACCOUNT_ID (or a `wrangler login`).
# The page is the site root; its files and data go under /b/<build-id>/, so a new build never reuses a cached URL.
# Pages rejects files over 25 MiB, so those go to the R2 bucket instead, gzipped;
# cloudflare/functions/b/[[path]].js serves them from the same origin. See features/release-pipeline.md.
set -euo pipefail
cd "$(dirname "$0")/.."

DRY_RUN=false
case "${1:-}" in
  --dry-run) DRY_RUN=true ;;
  "") ;;
  *) echo "error: unknown flag $1 (known: --dry-run)" >&2; exit 2 ;;
esac

OUT="build/pages"
BUCKET="tappa-builds"
LIMIT=$((25 * 1024 * 1024))
WRANGLER=(npx --yes wrangler@4)
[[ -f build/viewer/viewer.js && -d build/neutral/textures ]] || { echo "error: run tools/build_viewer_web.sh and the importer (cargo run -p import --bin import -- --out build/neutral) first" >&2; exit 1; }
[[ -f build/viewer/hafren.rec ]] || { echo "error: build/viewer/hafren.rec is missing: put the recording at benchmark/runs/hafren.rec, then run tools/build_viewer_web.sh" >&2; exit 1; }

BUILD_ID="$(date -u +%Y%m%d%H%M%S)-$(git rev-parse --short HEAD 2>/dev/null || echo nogit)"
run() { if $DRY_RUN; then echo "+ $*"; else "$@"; fi; }

GZ="build/pages-r2"
LIST="build/pages-files.txt"
rm -rf "$OUT" "$GZ" "$LIST"
: > "$LIST"
mkdir -p "$OUT/b/$BUILD_ID" "$GZ"
cp cloudflare/_headers cloudflare/_redirects docs/sign-in.html docs/privacy-policy.html "$OUT/"
# Without a 404.html, Pages answers unknown paths with index.html, which would be cached forever under /b/.
echo "Not found" > "$OUT/404.html"

# Copies one file under /b/<id>/<rel>, or gzips it to R2 when Pages would refuse it.
put() {
  local src="$1" rel="$2" name
  echo "/b/$BUILD_ID/$rel" >> "$LIST"
  if (( $(wc -c < "$src") > LIMIT )); then
    name="$(echo "$rel" | tr / _)"
    gzip -9 -c "$src" > "$GZ/$name"
    run "${WRANGLER[@]}" r2 object put "$BUCKET/b/$BUILD_ID/$rel" --file "$GZ/$name" --content-encoding gzip --remote
  else
    mkdir -p "$OUT/b/$BUILD_ID/$(dirname "$rel")"
    cp "$src" "$OUT/b/$BUILD_ID/$rel"
  fi
}

rm -rf build/pages-levels && tools/ship_levels.sh build/pages-levels
python3 tools/web_manifest.py build/viewer/preload.json build/viewer build/neutral build/pages-levels
while IFS= read -r f; do put "$f" "rust/${f#build/viewer/}"; done < <(find build/viewer -type f ! -name index.html ! -name hafren.rec ! -name manifest.webmanifest ! -name icon.png ! -name icon_512.png)
while IFS= read -r f; do put "$f" "rust/neutral/${f#build/neutral/}"; done < <(find build/neutral -type f)
for f in build/pages-levels/*; do put "$f" "rust/levels/$(basename "$f")"; done
# The game fetches these relative to the page, so they sit beside it (small enough for Pages).
for f in hafren.rec; do cp -R "build/viewer/$f" "$OUT/"; done
cp web/game/manifest.webmanifest icons/icon_192.png icons/icon_512.png "$OUT/"
mv "$OUT/icon_192.png" "$OUT/icon.png"
V="/b/$BUILD_ID/rust"
sed -e "s|from './viewer.js'|from '$V/viewer.js'|" \
    -e "s|from './loader.js'|from '$V/loader.js'|" \
    -e "s|from './pwa.js'|from '$V/pwa.js'|" \
    -e "s|const ROOT = './'|const ROOT = '$V/'|" \
    -e "s|query.get('assets') \|\| 'neutral'|query.get('assets') \|\| '$V/neutral'|" \
    -e "s|query.get('levels') \|\| 'levels'|query.get('levels') \|\| '$V/levels'|" \
    build/viewer/index.html > "$OUT/index.html"
for want in "from '$V/viewer.js'" "from '$V/loader.js'" "from '$V/pwa.js'" "const ROOT = '$V/'" "|| '$V/neutral'" "|| '$V/levels'"; do
  grep -qF -- "$want" "$OUT/index.html" || { echo "error: viewer index.html rewrite missed $want" >&2; exit 1; }
done

python3 - web/game/sw.js "$OUT/sw.js" "$BUILD_ID" "$LIST" <<'PY'
import json, sys
src, out, build, listing = sys.argv[1:]
files = ["/", "/hafren.rec", "/icon.png", "/icon_512.png", "/manifest.webmanifest"] + [l.strip() for l in open(listing) if l.strip()]
open(out, "w").write(open(src).read().replace("__BUILD_ID__", build).replace("__FILES__", json.dumps(files)))
PY

echo "=== staged $OUT as build $BUILD_ID ==="
( cd cloudflare && run "${WRANGLER[@]}" pages deploy --project-name tappa --branch main --commit-dirty=true )
