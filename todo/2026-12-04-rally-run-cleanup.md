# Rally runs: clean-up

**Status:** 2026-12-04. Follows `todo/2026-12-04-rally-run-mode.md`. The unreachable free-roam code (shops, garage, parts, tune, deliveries, map page, cargo, NPC talk, teleports, `profile.parts`) is deleted; what is left is below.

## 1. Free-roam leftovers
- Level data and tools: `teleports`, `shops` stock, `farmSites`, `plots`, `farmCameras` in `hafren_5km.json` and the level editor, and the `tools/levels` readers. Kept because the yard (for-sale cars on shop forecourts, scenery) and `plots` still read them; drop the yard first, then the data.
- Shader portrait binding in `render` (NPC portraits are gone).
- `features/` pages still describing removed features in their Godot-era text: `level-editor.md` (teleports, shops, deliveries, career sim, map and minimap paragraphs), `rust-game.md` (shop, delivery, cargo, map and talk paragraphs), `menus.md` (part pages), `card-carousel.md` (rest stop), `engine-swap.md`, `benchmark.md`, `renderer.md`, `rendering.md`, `shop-lab.md`. Delete the sections, don't leave stubs.
- `docs/superpowers/` stays until `features/music.md` and `features/snow-region.md` stop linking to its specs.

## 2. Check what couldn't be checked here
- Look at the run in the viewer: main screen over the orbit, stage start, countdown, delta HUD, tape and crowds at a junction, draft cards, result. Check the web build too (shader rules in `CLAUDE.md`).
- P overlay: confirm the "junction tape" row shows and counts one draw.

## 3. Small fixes
- `crates/bake/examples/stage_check.rs` adds `game` as a dev-dependency of `bake`: move it to `crates/game/examples` with `bake` as the dev-dependency if the cycle ever matters, or turn it into a test on a small synthetic road set.
- `config/game.toml` `run_*` keys are placeholders (pay, speeds, class pay); tune after the AI-driver targets (plan phase 7).

## 4. Docs and old ports
- **`CLAUDE.md`**: the Godot-only rules (`./run_tests.sh`, GUT, `scripts/game_config.gd`, the Godot binary paths, "Model posture", the subagent testing rules) are written for the Godot project. Cut them down to the Rust rules once the Godot files are deleted: `config/game.toml` for tuning, `cargo test -p ...`, features docs, no tunable-value tests, menus navigable, draw calls, LODs, P overlay, labs in Rust, WebP. Fix "Todo / specs folder" and "Feature documentation" for `rally-runs.md`.
- **`todo/` migration plans** (`2026-11-27-rust-native-migration.md`, `2026-11-28-parity-checklist.md`, `phase-1-1`, `phase-1-rest`, `phase-2` to `phase-5` plans, `2026-12-01-phase-6-4-asset-importer-plan.md`, `2026-12-02-labs-on-rust-wasm.md`): the Godot to Rust port. Ask the user which items are done, then remove the finished points or the file.
- **`features/` pages about the port itself:** `rust-spike.md`, `rust-sim.md`, `determinism.md`, `rust-game.md`, `architecture.md`, `configuration.md`, `testing.md`, `menus.md`, `modals.md`, `card-carousel.md`, `settings.md`, `world-session.md`, `rallies.md`, `save-persistence.md`, `shop-lab.md`, `start-lab.md`: rewrite the `**Source:**` / `**Tests:**` headers to Rust files once the Godot project is deleted, and put the run mode in the `rust-game.md` overview.
- **Godot project itself** (`scripts/`, `scenes/`, `project.godot`, `tests/headless/`, `addons/gut`, `run_tests.sh`, `build_*.sh`, `export_presets.cfg`, `tools/*.gd`): needs the user's go-ahead. Delete `tests/headless/test_features_docs.gd`'s checks with it (move to a Rust test or drop).
- **`evals/small-model/`** and `.claude/skills/small-model-readiness*`: records of a Godot-era experiment. Ask whether to keep.
- **`docs/`**: `sign-in.html` and `privacy-policy.html` should be checked against what the game stores; the store listing's outside-the-repo checklist (itch.io, Google Play, GitHub About) still has to be walked by hand.
