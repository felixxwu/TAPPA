# TAPPA

A PS1-style rally roguelike driven on one hand-built level: **Hafren Forest**, a few
kilometres of Welsh forestry roads rebuilt from real map data. Pick a car, drive a run of
point-to-point stages against a target time, take a card between stages (repair or a
boost), and spend what you earn in the car shop and the Workshop. Lose a run, keep the
money.

The game is written in Rust (`crates/`) and runs natively and on the web (WASM). It began as a
Godot project, deleted in December 2026; git history has it.

**Describing the game anywhere?** [`docs/store-listing.md`](docs/store-listing.md) is the
single source of truth for the pitch and the checklist of every surface that has to be
kept in sync.

## Install

Both platforms need Rust (through rustup, which installs the version pinned in
`rust-toolchain.toml`), Python 3, a C compiler and linker, and the GitHub CLI (`gh`). The
scripts use `gh` to download the game's data, so sign in once with `gh auth login`.

### Linux

Debian or Ubuntu:

```bash
sudo apt-get install -y build-essential python3 git curl libasound2-dev libudev-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Fedora: `sudo dnf install gcc make python3 git curl alsa-lib-devel systemd-devel`.
Arch: `sudo pacman -S --needed base-devel python git curl alsa-lib systemd-libs`.

Install the GitHub CLI from [cli.github.com](https://cli.github.com), then run `gh auth login`.
If the game window fails to open, install your GPU's Vulkan driver (for example
`mesa-vulkan-drivers` on Debian and Ubuntu).

Then get the game and start it:

```bash
git clone https://github.com/felixxwu/tappa.git
cd tappa
./rust_start.sh
```

For the web build, add the nightly toolchain it uses (the date is the `NIGHTLY` pin in
`tools/build_viewer_web.sh`) and then run `./web_start.sh`:

```bash
rustup toolchain install nightly-2026-11-10 --component rust-src --target wasm32-unknown-unknown
./web_start.sh
```

### Windows

Open PowerShell and install the tools with winget:

```powershell
winget install --id Git.Git -e
winget install --id Rustlang.Rustup -e
winget install --id Python.Python.3.12 -e
winget install --id GitHub.cli -e
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override "--wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

The Visual Studio Build Tools step provides the MSVC linker that Rust needs. Open a new
terminal, run `gh auth login`, and then do the rest in **Git Bash** (installed with Git for
Windows), since the scripts are bash:

```bash
git clone https://github.com/felixxwu/tappa.git
cd tappa
./rust_start.sh
```

For the web build, run the same `rustup toolchain install` line from the Linux section in Git
Bash, then `./web_start.sh`.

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
