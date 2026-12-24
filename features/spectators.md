# Roadside spectators

Crowds of low-poly people standing trackside that react to the car: they shuffle
with simple steering preferences while upright, and are knocked flying when the
car hits them. The level authors where each group stands (see "Level spectator groups").

**Source:** `crates/game/src/crowd.rs` (`Group`, the steering forces, `combine`, `knock_launch`),
`crates/game/src/spectators.rs` (`Spectators`: which groups are alive, placement, ragdolls),
`crates/physics/src/ragdoll.rs` (`Ragdolls`, `RagdollSpec`), `crates/game/src/tick.rs`
(`step_spectators`), `crates/app/src/viewer.rs` (`crowd_rows`), `crates/app/src/viewer/load.rs` (`spectator_meshes`),
`crates/render/src/props.rs` (`set_crowd`, the crowd draws), `crates/models/src/spectators.rs` (the figures).

**Tests:** `crates/game/src/crowd.rs` (`#[cfg(test)]`: each force's direction and cutoff,
`combine`'s priorities, the speed clamp, knocking, coming to rest near a tree, the static-field cache, the launch
scaling), `crates/game/tests/world_systems.rs` (`mod spectators`: spawn/despawn
hysteresis, seeded placement off the road, edge homes, model assignment),
`crates/physics/src/ragdoll.rs`, `crates/game/tests/stunts.rs` (spectator stunt pay),
`crates/game/tests/run_level.rs` (a restarted stage has its crowd standing again, nobody's home is inside a building, the crowds follow a watched player's car),
`crates/models/src/spectators.rs` (`#[cfg(test)]`: the same seed gives the same person, root scaling, long hair),
`crates/game/src/spectators.rs` (`#[cfg(test)]`: changing the weather swaps a live group between the dry and umbrella model sets, a knocked member keeps its facing, a car flying over knocks nobody).

## How it works

### Representation: "ghost crowd + capsule ragdolls"

While **upright**, a group is NOT a set of physics bodies, just parallel arrays in
`crowd::Group` (`pos`, `vel`, `home`, `upright`, `yaw`). So 50+ spectators cost almost
nothing and never touch the vehicle solver; they never block or bog the car (people
aren't trees). Hitting one is not free, though: `Game::step_spectators` applies
`physics::bushes::soft_drag(spectator_drag_strength)` to the car once per member knocked
that tick (a bit more than a bush, see [damage.md](damage.md) → "Soft contacts"). The
resulting deceleration feeds the damage rule for a light HP chip; a slowing car sheds
little more per member, so mowing a dense line doesn't wildly over-count.

When the car comes within `spectator_knock_radius_m` of a member (`Group::step`), measured from the line down its
middle (`CarSpine`: half a car's width short of each bumper, so nose, tail and doors all reach equally far), and isn't
jumping over their heads (`step_group` compares its height above the ground with
`Ragdolls::head_y`), that member flips to a **ragdoll**: one dynamic capsule (the model has no skeleton), spawned by
`Ragdolls::spawn` facing the way the member stood, with the velocity from `crowd::knock_launch`. The **whole impulse scales
with car speed**: launch speed is `speed × spectator_knock_speed_factor` (clamped between
`spectator_knock_speed_min` and `_max`), the upward kick is a fraction of that
(`spectator_knock_lift_ratio`, a fixed angle), and the tumble spin
(`spectator_knock_spin`) tapers to zero as the car slows, so a slow nudge topples a
spectator gently. Ragdolls are on their own layer (`1 << 4`, `RagdollSpec::new`) and collide only with layer 1
(terrain and trees); `GameWorld::ragdolls_ignore(car)` keeps them from ever touching the
car. Once the car is `spectator_despawn_behind_m` past a ragdoll, it is removed
(`age_ragdolls`). The capsule's size comes from the figure bounds in the buildings bin (`Models::from_bin`).

### Steering (boids on the XZ plane)

`Group::step` steers every upright member, clamped to `spectator_max_speed_mps` and
eased by `spectator_accel_mps2`. Each preference is a pure function:

| Force | Preference | Notes |
|-------|-----------|-------|
| `flee_force` | move away from the nearest point of the car's `CarSpine` within `spectator_flee_radius_m` | squared near-field falloff: the crowd parts hard as the car arrives |
| `road_force` | avoid the carriageway | 8-direction probe of the rasterised road cells, each stepped out to `road_probe_m` and **distance-graded** (nearer road, stronger push, fading to zero at the probe). The grading stops verge spectators jiggling: a full-or-nothing push meets the anchor pull at a hard switching line that a member chatters across; the gradient meets it at one resting point |
| `obstacle_force` | avoid trees and building walls | probes a grid of obstacle points (`point_grid`); the scan covers `tree_avoid_m` whatever the cell size |
| `separation_force` | keep ~`spectator_separation_m` apart | within the group only; a per-step grid (`build_separation_grid`, cell = radius) bounds it to a 3×3 neighbour scan |
| `anchor_force` | walk home when idle | nothing inside the dead zone, then easing in over `ANCHOR_EASE_M`, so a member that a tree, the road or a neighbour holds off its home rests where the pushes balance; a pull that switched straight to full made it shake on the dead zone's edge |

**Prioritised arbitration (`combine`), not a flat weighted sum.** Flee and separation
are **blended** at the top tier; road + tree avoidance gets whatever budget is left under
the max speed, and the anchor pull comes last (`add_priority`). So the crowd commits to
escaping the car before dodging static obstacles, while keeping its spacing as it flees.

Blending separation *with* flee is deliberate: if flee alone claimed the whole budget, a
fleeing crowd would pile onto the same escape point with no spacing force, collapse to
near-coincident positions and never push apart again (symmetric separation cancels).
Blended, the crowd fans out sideways as it flees. `spectator_w_flee > spectator_w_separation`
keeps escaping the dominant direction.

**Static-field cache.** The road and trees don't move, so the weighted
`road_force + obstacle_force` push is cached per member with the position it was sampled
at, and re-sampled only after the member has moved `crowd::CELL_M` (one road-raster
cell, so a cached push can't hide a road boundary). A standing member samples once.
`live_avoid_force` / `cached_avoid` / `avoid_samples` expose it for tests. Separation is
not cached: neighbours move.

**Active radius.** A group whose centre is further than `spectator_active_radius_m`
from the car does nothing: no knock check, no steering.

**Sim decimation.** Within an active group, steering runs every
`spectator_sim_interval`-th step, staggered per group by a phase from its centre so
groups don't all recompute on the same tick. The skipped time accumulates and is
integrated in one step, so motion over time is unchanged. **Knock detection runs every
step** (before the decimation), so fast cars still topple the crowd on contact.

## Level spectator groups

`spectators::defs_from_json` reads the level's top-level `spectators: [{x, z, r, n}]`
(centre m, radius m, count) into `GroupDef`s. Every `CHECK_S` (0.5 s of ticks)
`Spectators::refresh` brings a group alive within `level_spectator_spawn_m` of its centre
and drops it past `level_spectator_despawn_m` (`wants_alive`, with hysteresis). While another player in a lobby is
watched, all of this follows that player's car (`Game::spectate_crowd_pose`): crowds stand along their road, flee and
are knocked over by it. Each machine works this out for itself, so two people may see different spectators fall. The seed
comes from the group index, so a respawn looks identical. A group whose placement finds no
spot is kept as an empty entry until the car leaves, so it isn't retried every check.
`spectators` is in the bake's ignored keys (`crates/bake/src/key.rs` `KEY_IGNORES`), so
moving crowds doesn't invalidate the bake.

Hafren's groups come from `node tools/geo/place_spectators.js` (seeded; rewrites only the
level's `spectators` key): groups by buildings near a road, on the inside of sharp bends
and by junctions, each circle snapped to overlap the nearest road edge so people fill up to
the verge (`node tools/tests/place_spectators.js` checks the bends). The shipped level's groups predate the
script's bend fix, so most of its bend crowds still stand on the outside; a re-run moves every group and
drops any edited by hand.

`Spectators::spawn` builds a group:
- road cells (`road_cells_near`) from `road_weight_ignoring_gravel_pads` (the road edge from
  `Bake::road_nearest`), so the gravel pads round buildings count as ground they can stand on;
- obstacles: baked trees (`tree_points_near`) and buildings, farm parts and shops
  (`footprint_points`, from `world::building_footprints`, the list the map draws: points along the walls, and a grid inside so nobody is placed
  indoors, kept far enough in not to add to the walls' push on people outside);
- `place` scatters `n` seeded spots in the disc, off the road, clear of obstacles,
  `spectator_separation_m` apart;
- `edge_homes` sets each member's home: nearest-road members take spots
  `level_spectator_edge_gap_m` off the road edge, later ones step back toward their own
  spot in `spectator_separation_m × 1.5` steps until clear of earlier homes and of the same
  obstacles `place` avoids (a road edge can run past a wall), so they
  shuffle to the verge on spawn and stay put;
- level groups use `level_spectator_road_probe_m` as their road probe (so road avoidance
  doesn't hold them off the edge) and walk home at `level_spectator_walk_mps` (passed as
  the anchor weight, which is the anchor pull's speed in m/s);
- members face the car (`face_car`, `face_yaw`) and get a model each (`assign_models`).

Rally runs add their own groups behind the stage's start and finish tapes
(`Spectators::set_extra`, from `world_systems/run/game.rs` `set_tapes` and `world.rs`
`show_rally`); those have `on_road: true` and skip road avoidance.

Every start of a stage, a retry and a restart included, places the crowds near the car afresh (`Game::course_afresh` →
`Spectators::restart`), so nobody knocked down on the last try is still lying at the start.

`spectators_enabled = false` stops new groups spawning.

## Drawing

`viewer.rs` `crowd_rows` turns `Spectators::figures` (upright members, feet on the
ground via each model's foot offset) and `Spectators::fallen` (ragdoll poses) into one
instance list per model, and `render::props` draws each model as one instanced batch
(up to `CROWD_CAPACITY` instances), with coarse LODs from `props::big_parts`. The P
overlay row is "spectators".

## The figures

`models::spectators::figures()` makes 40 limbless people (flat normals, `COLOR_0` vertex colours, feet at y = 0, facing +Z, real metres). The first 20 are random (seeds 1..20) and the last 20 carry umbrellas (seeds 21..40, pose `umbrella`). `bake_buildings` writes each one into the level's `.buildings.bin` as a `kind: "spectator"` entry, with its bounds as `box`. Re-bake the level after changing them: `cargo run -p models --release --bin bake_buildings -- tools/levels/hafren_5km.json`.

`SharedLevel::build` (`load.rs`) reads those boxes through `Models::from_bin` (`crates/game/src/spectators.rs`) for each figure's foot offset and the ragdoll capsule, and `Spectators::new` takes them. The model count comes from the file, so the viewer sizes its rows from the loaded models, not from a constant. The spectator entries are skipped everywhere a building is read (`world::scenery`, `assets::buildings::footprints`, the viewer's ground AO and building layout); `viewer/load.rs` `spectator_meshes` builds the render meshes from them.

Which half a crowd draws from is the weather: `assign_models` (in
`crates/game/src/spectators.rs`) picks within the first half, or within the umbrella
half when `umbrella_weather` is true — only the `storm` weather (`STORM_WEATHER` in
`crates/physics/src/car.rs`, the one with rain particles in `weather.json`), in free
roam from the level weather pool and in a rally from the stage's forced weather, both
reaching `Spectators::set_weather` through `systems.shown` (`show_weather` on the
world systems, and again at the top of `step_spectators` each tick). `set_weather`
reassigns every live group when the set changes, so a crowd already standing swaps
umbrellas in or out with the weather instead of keeping the set it spawned under.

### Spectator Lab

`tools/spectator_lab.html` previews the generator through `crates/labs`
(`spectator_crowd`, `spectator_poses`; run `tools/build_labs.sh` first). It builds a
crowd from a seed (the Jacket and Hair selects fix those two choices for the whole crowd, and like the marshals tick box they leave the rest of each person as it was): each person from a handful of primitives (a cylinder for the body's
legs, a 6-sided torso, an icosahedron head, partial spheres for hair and hats, a curved
hair shell for the long and helmet styles, an icosahedron bun; no arms, hands, feet or neck), modelled at 1.75 m and scaled to a height
from the height range. Random per person: skin, hair (`hair` "random" / "short" / "long" / "helmet" / "bun";
"random" draws long 25%, helmet 15%, bun 10%, short 50%; short is the coloured dome alone; the
shell grows out of the skull and falls behind and beside the head; the bun only on a bare
head), clothes colours, body width and belly, coat, jacket (`jacket` "random" / "open" / "closed"; an
open jacket shows a shirt-coloured panel down the front of the torso, random draws open 30%),
hat, backpack (a box behind the torso, at chest height), marshal tabard with its reflective band
at waist height, and a pose (`POSE_NAMES`: stand, camera, umbrella; only
camera and umbrella change the figure). Clothes colours are muted, desaturated tones
(navy, black, grey, olive, khaki, denim, and dusty fleece), with the marshal's orange kept. No textures, colours are per-vertex, and the
crowd is one mesh with one material. "Download .glb" exports the current crowd for inspection.

## Future

- Crowd-cheer audio.
- Optional articulated ragdoll if the single capsule reads too stiff.
