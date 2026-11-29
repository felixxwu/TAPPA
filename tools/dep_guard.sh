#!/usr/bin/env bash
# Fails if a headless crate (assets, physics and the Phase 4 sim crates) pulls in a GPU, window, audio or browser dependency.
set -euo pipefail
cd "$(dirname "$0")/.."
tree=$(cargo tree -p assets -p physics -p gdcompat -p synth -p level -p terrain -p engine_sim -p parity -p config -p config_derive -p ui -p game -e normal --prefix none)
if bad=$(grep -E '^(wgpu|winit|cpal|web-sys) ' <<<"$tree"); then
  echo "headless crates depend on: $bad" >&2
  exit 1
fi
echo "dep_guard ok"
