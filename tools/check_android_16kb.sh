#!/usr/bin/env bash
# Fails unless every native library in an .apk/.aab has 16 KB ELF segment alignment (Google Play requires it for new uploads).
# Usage: tools/check_android_16kb.sh <file.apk|file.aab>   (needs llvm-readelf from the NDK on ANDROID_NDK_HOME, or on PATH)
set -euo pipefail
pkg="$1"
RE="$(command -v llvm-readelf || ls "${ANDROID_NDK_HOME:-/nonexistent}"/toolchains/llvm/prebuilt/*/bin/llvm-readelf | head -1)"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
unzip -q "$pkg" '*.so' -d "$tmp" || true
bad=0; n=0
while IFS= read -r so; do
  n=$((n+1))
  while read -r align; do
    if (( align < 16384 )); then echo "FAIL ${so#$tmp/}: LOAD align $align < 16384"; bad=1; fi
  done < <("$RE" -lW "$so" | awk '$1=="LOAD" {print $NF}')
done < <(find "$tmp" -name '*.so')
(( n > 0 )) || { echo "FAIL: no .so found in $pkg"; exit 1; }
if [[ "$pkg" == *.apk ]]; then
  ZA="$(ls "${ANDROID_HOME:-/nonexistent}"/build-tools/*/zipalign | sort -V | tail -1)"
  "$ZA" -c -P 16 4 "$pkg" || { echo "FAIL: $pkg is not 16 KB zip-aligned"; bad=1; }
fi
(( bad == 0 )) && echo "OK: $n native libraries, all 16 KB aligned"
exit $bad
