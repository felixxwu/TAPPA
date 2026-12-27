# Level streamer

The Hafren level's ground is streamed around the car in three layers:

- **`terrain::Terrain`** (`crates/terrain/src/lib.rs`) builds one piece of ground from the
  level's bake: heights (`Terrain::heights`, read from `level::Bake`, no terrain maths of
  its own), vertex arrays with sun, cover tint and snow (`Terrain::build`), edge stitching
  (`Terrain::stitch`) and collision grids (`Terrain::collision_tile`). Pure, no scheduling.
- **`terrain::planner::Planner`** (`crates/terrain/src/planner.rs`) decides which chunks,
  near tiles, collision tiles and horizon blocks should exist around a focus point, and
  keeps a priority-sorted job queue. Pure state.
- **`game::streamer::Streamer`** (`crates/game/src/streamer.rs`) runs the planner, hands
  jobs out as `Work` for any thread, and keeps the finished meshes (`chunks`), collision
  (`bodies`), hole masks (`holes`) and horizon cuts (`horizon_cut`).

`Game::stream_world_at` (`crates/game/src/load.rs`) drives it every tick and turns
`Streamer::bodies` into height-map static bodies in the physics world. The car reads the
ground surface through `TerrainSurface` (`load.rs`, `Bake::surface_at`).

**Tests:** `crates/terrain/tests/planner.rs`, `crates/terrain/src/tests.rs`,
`crates/game/src/streamer.rs` (`the_snow_coming_rebuilds_every_built_chunk_snowy`,
`a_near_tile_whose_neighbours_changed_while_it_was_building_gets_its_new_edges`,
`a_driving_car_hands_out_only_builds_that_come_back_as_meshes`,
`ground_left_half_built_has_no_old_gaps_in_it_when_it_is_built_again`).

`Terrain::build` goes through `terrain::cache::ChunkCache` (`crates/terrain/src/cache.rs`); several terrains can share one cache, as split-screen seats do ([multiplayer.md](multiplayer.md)).

## Settings

`terrain::Settings` holds the sizes: `chunk_m` (96 m), `near_tile_m` (24 m),
`near_stride_m` / `mid_stride_m` / `far_stride_m` (1.5 / 6 / 12 m) and
`horizon_block_chunks`. `PlanSettings` adds the rings and policy: `mid_radius` (in
chunks), `far_radius`, `horizon_radius_m` (0 turns the horizon off), the mid band's squash
(`mid_side_frac`, `mid_back_frac`, `mid_squash_speed_mps`), `collision_rush_s`,
`far_lead_chunks`, `near_lead_s` and `full_detail`. The game uses `PlanSettings::default()` with
`near_lead_s` from the config.
`Planner::apply_rings` can change the mid and far rings live and frees what falls outside
at once, but only tests call it.

## Full detail on the car's path

`Planner::wanted_near_tiles` wants near (full-detail) tiles round the car and
along its velocity for `PlanSettings::near_lead_s` (`terrain_near_lead_s` in `config/game.toml`) of travel, each ranked by seconds until the car
reaches it (`NEAR_AHEAD_PRIORITY + eta`), above everything but collision. The strip narrows from a
tile each side to half a tile by `NARROW_AT_MPS`. A tile the path stopped wanting stays built for
`NEAR_WANT_HOLD_US` so steering doesn't churn it.

## Levels of detail

`terrain::Level` is `Near`, `Mid`, `Far` or `Horizon`:

- **near**, drawn in `near_tile_m` tiles whose closest point is within
  `PlanSettings::near_reach()`: `NEAR_REACH_M`, or the whole far ring while `full_detail`
  is on. Kept until `NEAR_REACH_M + NEAR_KEEP_MARGIN_M`, and a tile that stops being wanted
  is held for `NEAR_WANT_HOLD_US`. Tiles on the car's path for `near_lead_s` are also
  wanted (`Planner::wanted_near_tiles`), at `NEAR_AHEAD_PRIORITY`.
- **mid** within `mid_radius`, narrowing to the sides and behind with speed
  (`Planner::squashed_distance`).
- **far** out to `far_radius`.
- **horizon**: blocks of `horizon_block_chunks`² chunks out to `horizon_radius_m`. A block
  leaves out every cell whose chunk draws its own far or mid mesh (`Planner::horizon_cut`,
  recut via `horizon_due`).

**Holes, not overlap:** a chunk's coarse mesh leaves out the cells its near tiles cover;
`Planner::cut_holes` computes the mask, and the renderer skips a coarse chunk whose tiles
are all covered and a far chunk that has a mid mesh (`ground_keys` in
`crates/app/src/viewer/instances.rs`). A coarse mesh that has just been built always gets its mask sent
again (`Planner::complete` clears `ChunkState::hole_mid`): `Streamer::holes` can still hold the one from
the last time the camera was there. **Stitching:** a near tile edge that meets coarser ground
(`mesh::stitch_mask`) is blended onto the coarse line over `STITCH_BLEND_M`
(`Terrain::stitch`); a neighbour change on any drawn near tile
(`Change::Restitch`) gives it the new edges (`Terrain::restitch`, from the heights the tile already
holds). A tile whose neighbours changed while its job was in flight gets them when it comes back
(`Streamer::finish`).
Collision keeps the true heights. **Skirts** hang below every edge
(`Level::skirt_drop`); `terrain.wgsl` draws them flat.

## Collision

Collision covers the 2×2 chunks round the chunk corner nearest the focus
(`Planner::collision_block_of`), built per tile from the finest grid there
(`Planner::collide_tile`, `TileState::body`): mid first, rebuilt from the near grid when
that attaches. The samples are cut from the heights the drawn mesh was built with, never sampled again.

**Safety net:** every tick `Streamer::guard_collision` runs for both the focus and the
car. A tile within `CAR_REACH_M` of it, or of where it will be in `collision_rush_s`, that has
no collision is built at once (`Planner::rush_collision`), synchronously if the job is not already
done. `Planner::plan` drops collision that is far from the focus, except the tiles guarded since the
last plan: a parked car keeps the fine ground it stands on while the camera is far away (menu flyover,
spectating). Rebuilt from the coarser mid grid, that ground would lift or sink the car by up to 17 cm.

## Queue order and dropping

`Planner::plan` runs on a chunk change and every 0.25 s; lowest priority first, d in
chunks: collision tiles `d − 2000`, near tiles on the path `NEAR_AHEAD_PRIORITY + eta`,
mid meshes with collision `d − 1000`, near meshes `d − 200`, mid meshes `d − 100`, far
meshes filling a gap in the horizon `d + FAR_GAP_PRIORITY − far_lead_chunks`
(`far_priority`), other far meshes and horizon blocks `d`.

Dropping: near tiles past their keep distance, mid meshes past `mid_radius + 1.5`,
collision past `NEAR_KEEP_CHUNKS`, far jobs past `far_radius + 1.5`, whole chunks past
`far_radius + 2`. Cancelled and finished jobs leave the queue at each plan.

Each drawn mesh needs a slot in its level's GPU buffer (`TERRAIN_SLOTS` in `crates/app/src/viewer/layout.rs`);
one that finds none is not drawn. Chunks stay out to the corners of the `far_radius + 2` square after the
car turns, so the far level has a slot for every chunk in that square, not just for the ring.

## Pacing and threads

`Streamer::tick` hands out at most `JOBS_PER_TICK` (2, `load.rs`) new jobs per tick, in
queue order. Jobs that only add collision to a tile (`PlanJob::collide_only`) are never handed
out: they need no mesh, so `Streamer::build_waiting_collision` does up to as many again in the tick itself. In play (`crates/app/src/play/startup.rs` `start_play` sets `Game::stream_out`)
each `Work` runs on a worker thread (`LocalPlayer::pump_streaming`, `platform::Workers::spawn`;
rayon on web) and comes back through `Game::stream_done` into `Streamer::finish`. With no
`stream_out` (tests, the viewer) jobs build inline on the spot. A job whose inputs changed while it was in
flight (snow arriving, `Streamer::rebuild_meshes`) is marked stale and rebuilt on finish.
`Terrain::build` reads the snow switch once, so what that in-flight job leaves in the chunk
cache still matches its key. A rush can finish a job that is still on a worker; the worker's
late result is then ignored, since `Planner::complete` attaches a job only once.

The same queue carries everything else built round the car: `Work` in
`crates/game/src/build_jobs.rs` is a ground chunk, a tile of tree hitboxes, a tile of drawn ground
cover or a tile of bushes, and `Game::stream_world_at` attaches each `Done` at the start of a tick.
Nothing of these is built on the tick itself unless a worker is so late that the car is almost on
top of the gap: then `Streamer::guard_collision`, `Trees::guard` and `Bushes::guard` build just the
missing piece (late ground cover only appears late). Fence shapes are all built at load
(`Fences::new`). `Game::build_world_round`, which every teleport and respawn uses, builds
everything at the new spot before it returns, workers or not. The tests that hold this count
builds, not time: `a_fast_drive_with_late_workers_builds_no_part_of_the_world_on_the_tick`
(`load.rs`), `a_fast_drive_with_late_workers_never_builds_ground_on_the_tick` (`streamer.rs`), and
`crates/physics/tests/fences.rs` and `trees.rs`.

The planner's clock is `tick_no × TICK_US`, not the wall clock, so what is built when
depends only on the ticks.

**Boot:** `Streamer::settle` plans and builds the whole queue at once; `Game::load` calls
it at the spawn and `Game::build_world_round` at every placement, behind the loading cover.
