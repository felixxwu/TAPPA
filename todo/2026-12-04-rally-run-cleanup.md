# Rally runs: clean-up

**Status:** 2026-12-04. Follows `todo/2026-12-04-rally-run-mode.md`. The unreachable free-roam code (shops, garage, parts, tune, deliveries, map page, cargo, NPC talk, teleports, `profile.parts`) is deleted; what is left is below.

## 1. Free-roam leftovers
- Level data and tools: `teleports`, `shops` stock, `farmSites`, `plots`, `farmCameras` in `hafren_5km.json` and the level editor, and the `tools/levels` readers. Kept because the yard (for-sale cars on shop forecourts, scenery) and `plots` still read them; drop the yard first, then the data.
- Shader portrait binding in `render` (NPC portraits are gone).
- `features/` pages still describing removed features in their Godot-era text: `level-editor.md` (teleports, shops, deliveries, career sim, map and minimap paragraphs), `rust-game.md` (shop, delivery, cargo, map and talk paragraphs), `menus.md` (part pages), `card-carousel.md` (rest stop), `engine-swap.md`, `benchmark.md`, `renderer.md`, `rendering.md`, `shop-lab.md`. Delete the sections, don't leave stubs.

## 2. Check what couldn't be checked here
- Look at the run in the viewer: main screen over the orbit, stage start, countdown, delta HUD, tape and crowds at a junction, draft cards, result. Check the web build too (shader rules in `CLAUDE.md`).
- P overlay: confirm the "junction tape" row shows and counts one draw.

## 3. Small fixes
- `crates/bake/examples/stage_check.rs` adds `game` as a dev-dependency of `bake`: move it to `crates/game/examples` with `bake` as the dev-dependency if the cycle ever matters, or turn it into a test on a small synthetic road set.
- `config/game.toml` `run_*` keys are placeholders (pay, speeds, class pay); tune after the AI-driver targets (plan phase 7).

## 4. Docs
- **`docs/`**: `sign-in.html` and `privacy-policy.html` should be checked against what the game stores; the store listing's outside-the-repo checklist (itch.io, Google Play, GitHub About) still has to be walked by hand.
