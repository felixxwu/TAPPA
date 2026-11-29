#!/usr/bin/env bash
# Builds libapp.a for the iOS device and simulator into ios/lib/, then the ios/Viewer app (simulator, unsigned by default).
# Usage: tools/build_viewer_ios.sh [sim|device]   (device needs APPLE_TEAM_ID and a signing identity)
set -euo pipefail
cd "$(dirname "$0")/.."
export IPHONEOS_DEPLOYMENT_TARGET=16.0
MODE="${1:-sim}"
mkdir -p ios/lib/iphoneos ios/lib/iphonesimulator
cargo rustc -p app --lib --release --target aarch64-apple-ios --crate-type staticlib
cargo rustc -p app --lib --release --target aarch64-apple-ios-sim --crate-type staticlib
cp target/aarch64-apple-ios/release/libapp.a ios/lib/iphoneos/
cp target/aarch64-apple-ios-sim/release/libapp.a ios/lib/iphonesimulator/
command -v xcodegen >/dev/null || brew install xcodegen
(cd ios && xcodegen generate)
if [[ "$MODE" == sim ]]; then
  xcodebuild -project ios/Viewer.xcodeproj -scheme Viewer -sdk iphonesimulator -configuration Release \
    -destination 'generic/platform=iOS Simulator' -derivedDataPath build/ios-viewer ARCHS=arm64 ONLY_ACTIVE_ARCH=YES CODE_SIGNING_ALLOWED=NO build
else
  xcodebuild -project ios/Viewer.xcodeproj -scheme Viewer -sdk iphoneos -configuration Release \
    -derivedDataPath build/ios-viewer -allowProvisioningUpdates build
fi
