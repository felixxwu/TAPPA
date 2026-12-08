# Rallies

A level save's `rallies` list holds named point-to-point rallies on Hafren. Each one has a `start` and a `finish`, written as `{x, z, yaw}`, and a rally end's yaw turns its −z to the way the cars leave the line.

- **Finding spots:** `tools/rally_spots.gd` / `.tscn` scans the level for straight, level road at least 6 m wide, with under 3 m of ground rise across the start area and no junctions, buildings or shops nearby. It pairs the spots into rallies 5–7 km long and names each rally after its nearest teleport point (e.g. "Pen Rhiw Stages").
- **Ground:** no ground is built for rally ends or start lines; the old levelled gravel pads are removed. Rallies are left out of the bake key.
- **In game:** `scripts/level_rallies.gd` (`LevelRallies`) shows only the active rally (`LevelRallies.active`; "" means none). `show_active` rebuilds a start line at both ends, a baked variant chosen by `variant_for` (a hash of the rally name and end over `LevelBuildings.start_lines`' seeds). `crowd_groups` hands `LevelSpectators.set_extra` crowds beside each line, kept out of `CONTROL_ZONE` at the start-control end.
- **Lines on the ground:** nothing is baked. `world::dress_line` calls `start_lines::build_on` (`crates/models/src/start_lines.rs`, 7 m road, 50 m zone, seeds `start_lines::SEEDS`) with the ground under each point, when a line is shown. Every object stands on its own ground: single posts, cones, flags and stakes move whole (tape runs stake to stake); things with several feet stand level on the highest one with legs, posts or blocks reaching down; the inflatable arch tilts. A slope never adds vertices, which is what the renderer's two rewritable meshes rely on.
- **Dev:** the Settings → Dev "Rally: …" button cycles through None and each rally.
- **Tests:** `tests/headless/test_level_rallies.gd`.
- **Rust port:** `Game::set_rally` (`crates/game/src/world.rs`) is `LevelRallies.active` + `show_active`, persisted as the `level_rally` setting (unlike Godot, where `active` is lost on restart) and cleared by a wipe; lines, crowds and labels are in `features/rust-game.md` (world section). Tests: `crates/game/tests/world_systems.rs`, `pages.rs`, `persist.rs`.

Rust: shop signs reuse `rallies::line_labels` through `world::shop_labels`; see `features/rust-game.md` (Start lines).
