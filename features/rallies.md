# Rallies

A level save's `rallies` list holds named point-to-point rallies on Hafren. Each one has a `start` and a `finish`, written as `{x, z, yaw}`, and a rally end's yaw turns its −z to the way the cars leave the line.

- **Finding spots:** there is no tool for it; edit `rallies` in the level JSON by hand. The Hafren rallies sit on straight, level road at least 6 m wide, with under 3 m of ground rise across the start area and no junctions, buildings or shops nearby, 5–7 km apart, each named after its nearest teleport point (e.g. "Pen Rhiw Stages").
- **Ground:** no ground is built for rally ends or start lines. Rallies are left out of the bake key (`KEY_IGNORES` in `crates/bake/src/key.rs`).
- **In game:** `Game::set_rally` (`crates/game/src/world.rs`) shows only the active rally, persisted as the `level_rally` setting (`crates/game/src/persist.rs`) and cleared by a wipe. `Game::show_lines` builds a start line at both ends, a variant chosen by `variant_for` (`crates/game/src/world_systems/rallies.rs`: a hash of the rally name and end over the start-line seeds), gives each line a collision mesh, and `crowd_groups` places crowds beside each line, kept out of `CONTROL_ZONE` at the start-control end. Lines, crowds and labels: `features/rust-game.md` (world section).
- **Lines on the ground:** nothing is baked. `world::dress_line` calls `start_lines::build_on` (`crates/models/src/start_lines.rs`, `WIDTH` 7 m road, `LEN` 50 m zone, seeds `start_lines::SEEDS`) with the ground under each point, when a line is shown. Every object stands on its own ground: single posts, cones, flags and stakes move whole (tape runs stake to stake); things with several feet stand level on the highest one with legs, posts or blocks reaching down; the inflatable arch tilts. A slope never adds vertices, which is what the renderer's two rewritable meshes rely on.
- **Picking a rally:** only through `set_rally` from a saved setting or a trace (`crates/game/src/trace.rs`, `"set_rally"`); there is no menu for it.
- **Tests:** `crates/game/tests/world_systems.rs` (`crowd_groups`, `variant_for`), `persist.rs` (the `level_rally` setting).

Shop signs reuse `rallies::line_labels` through `world::shop_labels`; see `features/rust-game.md` (Start lines).
