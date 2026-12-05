#!/usr/bin/env bash
# Runs the native game (release build). Works on macOS, Linux and Windows (Git Bash); needs cargo (rustup).
# With no build/neutral it fetches the game's data from CI first (tools/fetch_viewer_data.sh, needs gh signed in).
set -euo pipefail
cd "$(dirname "$0")"
. tools/host_cc.sh
export PATH="$HOME/.cargo/bin:$PATH"
tools/fetch_viewer_data.sh
# The car data is a committed snapshot (web/game/data); a fresh local Godot export (build/parity) wins, as in the web build.
D=web/game/data; [ -f build/parity/car_setup.json ] && D=build/parity
exec cargo run --release -p app --bin viewer -- --play --car-setup="$D/car_setup.json" "$@"
