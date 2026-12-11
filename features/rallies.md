# Rallies

A level save's `rallies` list holds named point-to-point rallies on Hafren. Each one has a `start` and a `finish`, written as `{x, z, yaw}`, and a rally end's yaw turns its −z to the way the cars leave the line.

- **Finding spots:** the Hafren rallies were picked by a Godot-era script (git history: `tools/rally_spots.gd`) that looked for straight, level road at least 6 m wide, with under 3 m of ground rise across the start area and no junctions, buildings or shops nearby, paired the spots into rallies 5–7 km long and named each after its nearest teleport point (e.g. "Pen Rhiw Stages"). There is no Rust port; edit `rallies` in the level JSON by hand.
- **Ground:** no ground is built for rally ends or start lines; the old levelled gravel pads are removed. Rallies are left out of the bake key.
- **In game:** `Game::set_rally` (`crates/game/src/world.rs`) shows only the active rally, persisted as the `level_rally` setting and cleared by a wipe. It rebuilds a start line at both ends, a baked variant chosen by `variant_for` (`crates/game/src/world_systems/rallies.rs`: a hash of the rally name and end over the start-line seeds), and `crowd_groups` places crowds beside each line, kept out of `CONTROL_ZONE` at the start-control end. Lines, crowds and labels: `features/rust-game.md` (world section).
- **Lines on the ground:** nothing is baked. `world::dress_line` calls `start_lines::build_on` (`crates/models/src/start_lines.rs`, 7 m road, 50 m zone, seeds `start_lines::SEEDS`) with the ground under each point, when a line is shown. Every object stands on its own ground: single posts, cones, flags and stakes move whole (tape runs stake to stake); things with several feet stand level on the highest one with legs, posts or blocks reaching down; the inflatable arch tilts. A slope never adds vertices, which is what the renderer's two rewritable meshes rely on.
- **Dev:** the Settings → Dev "Rally: …" button cycles through None and each rally.
- **Tests:** `crates/game/tests/world_systems.rs`, `pages.rs`, `persist.rs`.

Rust: shop signs reuse `rallies::line_labels` through `world::shop_labels`; see `features/rust-game.md` (Start lines).
