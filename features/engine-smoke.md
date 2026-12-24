# Engine Smoke

**Source:** `crates/render/src/emitters.rs` (`EngineSmoke`, `Smoke`), `crates/render/src/effects.rs` (`Effects::tick`, `tick_others`, `push_smoke`), `crates/game/src/car_visual.rs` (`smoke_local`).

**Tests:** `smoke_between_the_camera_and_the_car_covers_the_car` and `smoke_in_front_of_a_ghost_car_is_not_tinted_by_it_and_smoke_behind_shows_through` in `crates/render/tests/renderer.rs`, `ghost_cars_keep_their_own_dust_smoke_and_flames` and `engine_smoke_and_flung_grass_darken_with_the_world_light` in `crates/render/src/effects.rs`; the misfire counter in `crates/engine_sim/src/engine.rs` (`healthy_engine_never_cuts`, `damaged_engine_cuts_intermittently_and_counts_onsets`).

Grey smoke that puffs from the bonnet each time a **damaged engine misfires**, a
visual companion to the [damage misfire](damage.md) fuel cut. A healthy engine never
misfires (`misfire_level` is 0), so it never smokes, and the smoke thickens as damage
worsens (more cuts).

## How it works

`EngineSmoke` is a CPU particle pool: a fixed-size `Ring<Smoke>` (`engine_smoke_max`)
that recycles the oldest slot, so cost is hard-capped. It is one of the effects in
`Effects`, which merges every effect into two vertex lists (solid and blended), so the
smoke adds no draw call of its own (P overlay rows "fx solid" / "fx blended", from
`EffectsPass::stats`).

- **Trigger: a puff per cut.** `engine_sim::Engine` keeps a monotonic `misfire_count`,
  raised on each misfire cut onset in `update_misfire` (not the rev limiter, which has
  its own `limiter_cut_count`). Each tick `EngineSmoke::tick` compares it with the last
  count it saw and emits one burst (`engine_smoke_per_cut` puffs) per new cut, capped at
  `engine_smoke_max_puffs_per_tick` bursts, so a run of cuts can't flood the pool. Using
  the counter difference means no cut is missed whatever the frame timing. A count that
  drops (a new engine or a replay seek back) is read as a restart from zero, so its cuts
  still puff (`cuts_since` in `crates/render/src/emitters.rs`, shared with the flames).
  `Effects::tick` creates the pool on first use with the engine's current count, so a
  fresh pool doesn't puff a backlog.
- **Emit point.** `car_visual::smoke_local`: a car-local point where the engine sits.
  Its X/Y come from `engine_smoke_offset`; its Z from the car's `engine_pos` (1 = fully
  front, 0 = fully rear) mapped onto the wheelbase: `z = wheelbase × (0.5 − engine_pos)`.
  So a rear-engine car puffs from the tail, a front-engine car from the nose.
  `crates/game/src/load.rs` sets `Game::smoke_local` when a car is applied, and the
  viewer copies it into `Effects::smoke_local` each frame. The point is turned into
  world space by the car's basis and origin (`CarIn`).
- **Motion and look.** Each puff rises at `engine_smoke_rise_mps` plus a random
  `engine_smoke_scatter_mps` (rng stream `"engine_smoke"`), grows over its life up to
  `engine_smoke_growth` × `engine_smoke_size_m`, and fades to nothing
  (`Smoke::scale`, `Smoke::alpha`), over `engine_smoke_lifetime_s`. `push_smoke` draws
  each live puff as a small lumpy icosahedron (`blob`) in `engine_smoke_color`, dimmed
  by the weather's world light (`Light::world`), into the blended list, which is drawn after the car so
  puffs in front of it cover it. Puffs nearer than the nearest ghost car are drawn after the ghosts too
  ([renderer.md](renderer.md), "Driving effects").

Ghost cars smoke too: `Effects::tick_others` keeps one `EngineSmoke` per ghost id
(`GhostFx`, pools sized by `GHOST_SMOKE_SHARE`), with the car-local smoke point looked up
per model (`car_visual::smoke_local`). Remote/local poses carry `misfires`
(serde-defaulted) and the pace ghost is a healthy stock opponent (no misfires), so ghost
smoke comes from damaged player ghosts. The puffs join the shared blended list; the P
overlay adds a "ghost effects" row for their tris (0 draw calls).

## Config knobs (`config/game.toml`, read by `Params::from_config`)

`engine_smoke_enabled`, `engine_smoke_max`, `engine_smoke_per_cut`,
`engine_smoke_max_puffs_per_tick`, `engine_smoke_color`, `engine_smoke_size_m`,
`engine_smoke_growth`, `engine_smoke_lifetime_s`, `engine_smoke_rise_mps`,
`engine_smoke_scatter_mps`, `engine_smoke_offset`.
