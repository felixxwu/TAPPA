# TAPPA

A PS1-style rally roguelike driven on one hand-built level: **Hafren Forest**, a few
kilometres of Welsh forestry roads rebuilt from real map data. Pick a car, drive a run of
point-to-point stages against a target time, take a card between stages (repair or a
boost), and spend what you earn in the car shop and the Workshop. Lose a run, keep the
money.

The game is written in Rust (`crates/`) and runs natively and on the web (WASM). The Godot
project at the repository root (`scripts/`, `scenes/`, `project.godot`) is the old
implementation, kept only as a reference while the port is finished.

**Describing the game anywhere?** [`docs/store-listing.md`](docs/store-listing.md) is the
single source of truth for the pitch and the checklist of every surface that has to be
kept in sync.

## Running

```bash
./rust_start.sh              # native, release build
./web_start.sh               # web build, served locally
```

Both work on macOS, Linux and Windows (Git Bash) and need [rustup](https://rustup.rs) and
python3. With no `build/neutral` they first download the game's data from CI's
`viewer-data` artifact (`tools/fetch_viewer_data.sh`; needs the GitHub CLI signed in:
`gh auth login`). `web_start.sh` downloads a prebuilt `wasm-bindgen` (`tools/wasm_bindgen.sh`).
Building needs a C compiler/linker for the host's build scripts (Xcode tools, gcc or clang, or
MSVC). On a Linux host with no `cc` but with distrobox (SteamOS, other immutable distros) both
scripts re-run themselves inside a `tappa-build` Arch distrobox, creating it and installing the
build and runtime packages the first time (`tools/host_cc.sh`).

## Tests

```bash
cargo test -p game -p ui -p config -p render -p app
TAPPA_PARITY_REQUIRED=1 cargo test --no-fail-fast -p game -p render -p app   # fail instead of skip when reference files are missing
```

See [`features/testing.md`](features/testing.md).

## Where to go next

- [`features/README.md`](features/README.md): the map of how the codebase works.
- [`features/rally-runs.md`](features/rally-runs.md): the run mode (stages, cards, perks, target time).
- [`CLAUDE.md`](CLAUDE.md): project rules for working in this repo.
