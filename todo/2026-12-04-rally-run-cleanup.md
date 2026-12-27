# Rally runs: clean-up

**Status:** 2026-12-04. The unreachable free-roam code (shops, garage, parts, tune, deliveries, map page, cargo, NPC talk, teleports, `profile.parts`) is deleted; what is left is below.

## 1. Free-roam leftovers
- Done 2026-12-27: the for-sale cars on shop forecourts and their code, `teleports`, `plots`, `farmSites`, `farmCameras` and the shops' `stock` in `hafren_5km.json`, the level editor's tools for them, `tools/geo/add_plots.py`, the portrait binding in the UI shader, and the `features/` text about them. The crop generator (`crates/models/src/crops.rs`) stays for the building lab.

## 2. Check what couldn't be checked here
- Look at the run in the viewer: main screen over the orbit, stage start, countdown, delta HUD, tape and crowds at a junction, draft cards, result. Check the web build too (shader rules in `CLAUDE.md`).
- P overlay: confirm the "stage tape + coins" row shows and counts one draw.

## 3. Small fixes
- `crates/bake/examples/stage_check.rs` adds `game` as a dev-dependency of `bake`, as does `run_balance.rs`: it does no harm, so move them only if the cycle ever matters.
- `config/game.toml` `run_*` keys are placeholders (pay, speeds, class pay); tune after the AI-driver targets (plan phase 7).

## 4. Docs
- **`docs/`** checked 2026-12-27: `sign-in.html` is right. `privacy-policy.html` calls the game single-player and leaves out multiplayer: a player who isn't signed in gets an anonymous Firebase account, joining stores a room code and connection details (which include IP addresses) in Firestore for a short time, and players connect to each other directly, found through Google's public STUN server. Needs wording the developer agrees with.
- The store listing's outside-the-repo checklist (itch.io, Google Play, GitHub About) still has to be walked by hand.
