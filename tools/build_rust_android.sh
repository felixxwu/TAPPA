#!/usr/bin/env bash
# Builds the Rust game for Android: libapp.so with cargo-ndk, with the game data staged into android/app/src/main/assets/data (unpacked on first launch by mobile.rs), packaged by android/ (Gradle) into build/android-rust/tappa.apk (itch, io.itch.felixxwu.rally) and rally.aab (Play, tappa.game).
# Needs: cargo-ndk, rustup target aarch64-linux-android, NDK r28+ (ANDROID_NDK_HOME), a JDK 17, Gradle, and for signing ANDROID_KEYSTORE_PATH + ANDROID_KEYSTORE_PASSWORD (alias "rally").
# Usage: tools/build_rust_android.sh [apk|aab|both]
set -euo pipefail
cd "$(dirname "$0")/.."
WHAT="${1:-both}"
COMMITS="$(git rev-list --count HEAD)"
VERSION="0.${COMMITS}"
OUT=build/android-rust
rm -rf "$OUT" android/app/src/main/jniLibs && mkdir -p "$OUT"

# The game data (same files as the iOS bundle) goes in as APK assets. index.txt (version, then every path) lets the app copy them out, since AssetManager cannot list subfolders.
DATA=android/app/src/main/assets/data
rm -rf android/app/src/main/assets && mkdir -p "$DATA/levels"
rsync -a build/neutral/ "$DATA/neutral/"
tools/prune_neutral.sh "$DATA/neutral"
cp tools/levels/hafren_5km.{bake.bin,buildings.bin,json} "$DATA/levels/"
cp benchmark/runs/hafren.rec "$DATA/"
D=web/game/data; [ -f build/parity/car_setup.json ] && D=build/parity
cp "$D/car_setup.json" "$DATA/"
mkdir -p "$DATA/car_setups" && cp -R "$D/car_setups/." "$DATA/car_setups/"
(cd "$DATA" && { echo "$COMMITS"; find . -type f ! -name index.txt | sed 's|^\./||' | sort; } > index.txt)

# 16 KB page alignment: NDK r28 does it by default, the flag keeps older NDKs honest.
RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384" \
  cargo ndk -t arm64-v8a -P 28 -o android/app/src/main/jniLibs build -p app --lib --release
# libapp.so links the NDK's shared C++ runtime, which cargo-ndk doesn't copy; without it the app dies on launch.
cp "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/sysroot/usr/lib/aarch64-linux-android/libc++_shared.so android/app/src/main/jniLibs/arm64-v8a/

mkdir -p android/app/src/main/res/mipmap-xxxhdpi
cp icons/icon_192.png android/app/src/main/res/mipmap-xxxhdpi/ic_launcher.png

# versionCode is the commit count, which already sits above Godot's last release (the same count fed its versionCode).
run() { (cd android && gradle --no-daemon -PversionCode="$COMMITS" -PversionName="$VERSION" "$@"); }
if [[ "$WHAT" != aab ]]; then
  run -PappId=io.itch.felixxwu.rally assembleRelease
  cp android/app/build/outputs/apk/release/*.apk "$OUT/tappa.apk"
  tools/check_android_16kb.sh "$OUT/tappa.apk"
fi
if [[ "$WHAT" != apk ]]; then
  run -PappId=tappa.game bundleRelease
  cp android/app/build/outputs/bundle/release/*.aab "$OUT/rally.aab"
  tools/check_android_16kb.sh "$OUT/rally.aab"
fi
