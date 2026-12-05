#!/usr/bin/env bash
# Makes sure wasm-bindgen at the crate's version is on PATH (in ~/.cargo/bin): downloads the prebuilt release for this
# OS, so no C toolchain is needed; falls back to `cargo install` where there is no prebuilt binary.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

VER=$(grep -E '^wasm-bindgen = ' crates/app/Cargo.toml | grep -oE '[0-9]+\.[0-9]+\.[0-9]+')
[ "$(wasm-bindgen --version 2>/dev/null | awk '{print $2}')" = "$VER" ] && exit 0

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)           T=x86_64-unknown-linux-musl ;;
  Linux-aarch64)          T=aarch64-unknown-linux-gnu ;;
  Darwin-arm64)           T=aarch64-apple-darwin ;;
  Darwin-x86_64)          T=x86_64-apple-darwin ;;
  MINGW*-x86_64|MSYS*-x86_64|CYGWIN*-x86_64) T=x86_64-pc-windows-msvc ;;
  *) T= ;;
esac

BIN="$HOME/.cargo/bin"
mkdir -p "$BIN"
if [ -n "$T" ]; then
  NAME="wasm-bindgen-$VER-$T"
  TMP=$(mktemp -d)
  trap 'rm -rf "$TMP"' EXIT
  if curl -fsSL --retry 3 -o "$TMP/wb.tar.gz" "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$VER/$NAME.tar.gz"; then
    tar -xzf "$TMP/wb.tar.gz" -C "$TMP"
    cp "$TMP/$NAME"/wasm-bindgen* "$BIN/"
    echo "installed wasm-bindgen $VER ($T) into $BIN" >&2
    exit 0
  fi
  echo "no prebuilt wasm-bindgen $VER for $T; building it" >&2
fi
cargo install wasm-bindgen-cli@"$VER" --locked
