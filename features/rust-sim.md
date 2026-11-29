# Rust simulation crates (Phase 4)

**Source:** `crates/gdcompat`, `crates/synth`, `crates/level`, `crates/terrain`, `crates/engine_sim`, `crates/parity`, `crates/physics`, `tools/parity_export.gd`, `tools/parity_check.sh`, `tools/godot_ref.sh`, `tools/dep_guard.sh`, `clippy.toml`
**Tests:** `test_parity_export.gd`, `test_features_docs.gd`, `test_parity_checklist.gd` (Rust: `cargo test -p parity`, run in the `neutral` CI job through `tools/parity_check.sh`)

Plain-Rust ports of the simulation core (plan: `todo/2026-11-29-phase-4-plan.md`). Each port is checked against what Godot itself computes: Godot writes `build/parity/` in CI on every run (a recording, never blessed), and the tests in `crates/parity/tests/` compare. The only blessed input is `goldens/car_step.jsonl.gz`.

## Harness

- `tools/parity_export.tscn -- --only=<name> --out=build/parity` runs `tools/parity/<name>.gd` (`static func export(dir)`); an unknown name exits 1. Each work package adds its own module and never edits the dispatcher.
- `tools/parity_check.sh` runs every exporter, then each `crates/parity/tests/*.rs` with `TAPPA_PARITY_REQUIRED=1`, and prints one `parity_check: <name> ok|FAILED` line per piece.
- `parity::reference(name)` returns `build/parity/<name>`; a missing file skips the test (`None`) unless `TAPPA_PARITY_REQUIRED` is set, in which case it panics.
- `tools/godot_ref.sh` fetches Godot 4.6.3's C++ sources into `build/godot_ref/` for line-by-line ports.
- `clippy.toml` bans `Instant::now`, `SystemTime::now` and `thread::sleep`; CI runs clippy with `-D clippy::disallowed_methods` over the sim crates. `tools/dep_guard.sh` keeps GPU, window, audio and browser crates out of them.
- CI: the `neutral` job runs `tools/parity_check.sh` and uploads `build/parity/`; `rust-web`, `rust-apple` and `rust-android` compile the sim crates only.

## gdcompat

Stub: Godot-exact RNG, math types and helpers.

## synth

Stub: the engine audio sample generator and its publish/render latch.

## level

Stub: bake queries over `assets::LevelBake`.

## terrain

Stub: pure chunk building.

## engine_sim

Stub: the engine and drivetrain.

## physics

Stub: the Jolt world, vehicle, car and damage ports.
