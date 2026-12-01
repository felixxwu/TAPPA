#!/usr/bin/env bash
# Builds libapp.a for the iOS device and simulator into ios/lib/, stages the game data into ios/data, then builds the ios/Viewer app, which plays the game full-screen (simulator, unsigned by default).
# Usage: tools/build_viewer_ios.sh [sim|device|ipa]
#   device: signed .app (needs APPLE_TEAM_ID and a signing identity)
#   ipa:    archive + export build/ios-viewer/Viewer.ipa for App Store Connect (needs APPLE_TEAM_ID and
#           VIEWER_PROFILE_UUID, the installed App Store profile for game.tappa.viewer)
set -euo pipefail
cd "$(dirname "$0")/.."
export IPHONEOS_DEPLOYMENT_TARGET=16.0
MODE="${1:-sim}"
mkdir -p ios/lib/iphoneos ios/lib/iphonesimulator
cargo rustc -p app --lib --release --target aarch64-apple-ios --crate-type staticlib
cargo rustc -p app --lib --release --target aarch64-apple-ios-sim --crate-type staticlib
cp target/aarch64-apple-ios/release/libapp.a ios/lib/iphoneos/
cp target/aarch64-apple-ios-sim/release/libapp.a ios/lib/iphonesimulator/
# The game's data goes into the .app as the folder reference ios/data (project.yml); viewer_play reads it from <bundle>/data.
rm -rf ios/data && mkdir -p ios/data/levels
rsync -a build/neutral/ ios/data/neutral/
tools/prune_neutral.sh ios/data/neutral
cp tools/levels/hafren_5km.{bake.bin,buildings.bin,json} ios/data/levels/
cp benchmark/runs/hafren.rec ios/data/
D=web/game/data; [ -f build/parity/car_setup.json ] && D=build/parity
cp "$D/car_setup.json" ios/data/
mkdir -p ios/data/car_setups && cp -R "$D/car_setups/." ios/data/car_setups/
command -v xcodegen >/dev/null || brew install xcodegen
(cd ios && xcodegen generate)
if [[ "$MODE" == sim ]]; then
  xcodebuild -project ios/Viewer.xcodeproj -scheme Viewer -sdk iphonesimulator -configuration Release \
    -destination 'generic/platform=iOS Simulator' -derivedDataPath build/ios-viewer ARCHS=arm64 ONLY_ACTIVE_ARCH=YES CODE_SIGNING_ALLOWED=NO build
elif [[ "$MODE" == ipa ]]; then
  COMMITS="$(git rev-list --count HEAD)"
  xcodebuild -project ios/Viewer.xcodeproj -scheme Viewer -sdk iphoneos -configuration Release \
    -archivePath build/ios-viewer/Viewer.xcarchive CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY="Apple Distribution" \
    DEVELOPMENT_TEAM="$APPLE_TEAM_ID" PROVISIONING_PROFILE="$VIEWER_PROFILE_UUID" \
    MARKETING_VERSION="0.${COMMITS}" CURRENT_PROJECT_VERSION="$COMMITS" archive
  cat > build/ios-viewer/ExportOptions.plist <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>method</key><string>app-store-connect</string>
<key>teamID</key><string>$APPLE_TEAM_ID</string>
<key>signingStyle</key><string>manual</string>
<key>provisioningProfiles</key><dict><key>game.tappa.viewer</key><string>$VIEWER_PROFILE_UUID</string></dict>
</dict></plist>
PLIST
  xcodebuild -exportArchive -archivePath build/ios-viewer/Viewer.xcarchive \
    -exportOptionsPlist build/ios-viewer/ExportOptions.plist -exportPath build/ios-viewer
else
  xcodebuild -project ios/Viewer.xcodeproj -scheme Viewer -sdk iphoneos -configuration Release \
    -derivedDataPath build/ios-viewer -allowProvisioningUpdates build
fi
