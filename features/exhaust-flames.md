# Exhaust Flames

**Source:** `crates/render/src/emitters.rs` (`Flames`, `flame_frame`, `gear_rpm`, `Params::from_config`),
`crates/render/src/effects.rs` (`Effects::build`, `push_flames`, `tick_others`),
`crates/game/src/car_visual.rs` (`exhaust_locals`), `crates/app/src/viewer/effects.rs`
(copies `Game::exhaust` into `Effects::pipes`), `crates/app/src/viewer/cars.rs` (`on_body`; builds each ghost's pipes and `CarIn`).

**Tests:** `crates/engine_sim/src/engine.rs` (`limiter_cut_count_counts_onsets_not_ticks_and_survives_reset`),
`crates/render/src/emitters.rs` (`gear_and_rpm_follow_speed_from_first_to_top`),
`crates/render/src/effects.rs` (`ghost_cars_keep_their_own_dust_smoke_and_flames`,
`a_flame_lights_the_world_from_between_its_pipes_only_as_far_as_the_weather_is_dark`,
`a_nitrous_flame_and_its_light_are_blue_and_a_backfires_are_not`), `emitters.rs`
(`the_flash_fades_after_a_backfire_and_holds_while_nitrous_flows`), `crates/render/tests/renderer.rs`
(`an_exhaust_flash_and_the_brake_lamps_light_the_cars_at_night_but_not_by_day`).

Flame drawn at each of the car's exhaust pipes: a visual companion to the
[exhaust crackle](engine-audio.md) pop, plus a continuous flame while nitrous is
delivering.

**It is not a particle system.** Each pipe gets one fixed flame shape that is shown or
hidden, its picture swapped between a handful of generated frames so a sustained flame
flickers. A backfire is one shape that appears and vanishes, not a spray of debris.

## Geometry: crossed quads, not a billboard

A flame has a **direction**: it shoots out of the pipe, rearward along the car's +Z. A
camera-facing billboard would keep the flame pointing screen-up however the car was
turned, so a car crossing the view would appear to flame sideways.

So `push_flames` gives each pipe **two perpendicular quads** sharing the flame axis (one
flat, one upright), which reads from every angle. The root sits at the pipe and the quad
runs `exhaust_flame_length_m` along the axis, `exhaust_flame_width_m` wide. The axis is the
car's +Z turned by the pipe's optional yaw (4th value of the offset, degrees). Each quad is
a 12 × 12 grid (`FLAME_GRID`) whose vertex colours are sampled from the current frame, so
no texture is bound.

The quads go into the effects' blended vertex list (one draw for all blended effects, two while a ghost car is in view,
"fx blended" in the P overlay), premultiplied with zero alpha so they add light,
with no depth write and no culling. Being lit only by their own colour, they do not dim
at night or in snow; fire emits light, so they read brighter at night, the right
direction.

## Triggers

`Flames::tick` reads `render::emitters::CarIn` (filled in `viewer/effects.rs` from the engine):

- **Rev-limiter cut: a short, retriggerable hold.** `engine_sim::engine::Engine` keeps a
  monotonic `limiter_cut_count`, incremented on each limiter cut *onset*. The flame lights
  for `exhaust_flame_pop_seconds` whenever the count has moved since last tick, and any
  further bang re-arms the hold. Bouncing off the limiter therefore reads as rapid
  flicker. Reading the counter rather than an edge-detected bool means no cut is missed
  whatever the frame timing.

  The audio crackle keys on the same limiter (`engine.limiting`, fed to the synth in
  `crates/game/src/audio/engine_feed.rs`), so flame and pop land together. A **damaged
  engine's misfire drives neither**: that is a stumble, not a bang ([damage.md](damage.md));
  misfires drive the [engine smoke](engine-smoke.md) instead.

- **Nitrous: lit continuously** while `Engine::nitrous_delivering`, the sim's latched
  delivery state (held AND charged AND combusting), never "a bottle is fitted", so an
  empty tank puts the flame out. See [nitrous.md](nitrous.md).

`exhaust_flames_enabled` is the master switch. A limiter count that drops (a new engine or a replay seek back) is read as a restart from zero, so its cut still lights the flame (`cuts_since` in `crates/render/src/emitters.rs`).

## The light it throws

A flame also lights the ground, plants, props, dust and cars around the pipes: one soft point light
midway between the pipes (`Effects::flash`), reaching `exhaust_flash_range_m`. It jumps to
`exhaust_flash_strength` on a bang, fades over `exhaust_flash_s`, and holds at full while nitrous flows.
It is scaled by one minus the weather's world light, so there is none in full day and the most at night.

It travels with the headlights (`exhaust_flash` in `headlight.wgsl`, the extra rows of `LightRows`), so it
adds no draw call or light pass. Only the player's own car throws it; other cars' flames don't.

Bodywork takes it only on faces turned towards the pipes (`body_glow`), so a roof stays dark.

## Nitrous burns blue

While nitrous flows, the flame uses `exhaust_flame_nitrous_color_hot` / `_cool` and its light
`exhaust_flash_nitrous_color`. `Effects` generates both sets of frames; `Flames::nitrous` picks one, on
ghost cars too. A limiter bang with no nitrous keeps the yellow set.

## Where the pipes are

Emission is **per pipe**: `exhaust_locals(config, car_id, wheelbase)` returns car-local
points, one per exit, stored in `Game::exhaust` when the car loads or is swapped
(`crates/game/src/load.rs`).

- **Authored** positions come from `config/game.toml` `exhaust_offsets`, a
  `{ car_id = [[x, y, z, yaw_deg?], ...] }` table. Car-local metres, **+Z rearward**
  (forward is −Z), +Y up, +X right. Pipe count and layout follow the real car (side exits
  aimed outward by yaw, single or twin pipes); they are starting points, not measurements.
- **Fallback** for a car with no entry (or an empty / malformed one): a mirrored pair from
  `exhaust_offset_fallback`: its X mirrored to both sides, its Y as-is, and its **Z
  replaced** by `wheelbase × 0.5` (the rear axle), so it lands near the tail of any car.

A dent moves the pipes with the body around them (`on_body` in `crates/app/src/viewer/cars.rs`, the same bend, creases included, that the drawn body gets), on the player's car and on
other players' cars, so a crushed tail doesn't leave the flame hanging in the air behind it.
Test: `lamps_and_exhaust_pipes_stay_on_the_spot_of_the_drawn_body_they_sit_on`.

### Gotcha: a pipe inside the bodywork is invisible

The flame is fixed, depth-tested geometry, so a pipe authored even slightly inside the
body mesh has its flame hidden. When a pipe sits anywhere other than past the rear
bumper (side exits especially), place it **outside** the body surface and use the yaw to
aim it. If a car flames everywhere except one pipe, check this first.

## Frames

The frames are **generated** from config, not loaded from disk, so the shape stays
tunable. `flame_frame(params, index)` draws one `exhaust_flame_texture_px` square image,
seeded on its index (`gdcompat::fnv1a32("exhaust_flame_<i>")`), so the same config always
yields the same frames. `Effects` makes `exhaust_flame_frames` of them in each colour set on first use.

Image **top is the flame tip**, the bottom row the pipe mouth. Each row's half-width
follows a teardrop profile: a real mouth width at the root, widest about a third along,
tapering to nothing at the tip, with soft edges, a fade toward the tip, a hot→cool
gradient (`exhaust_flame_color_hot` / `_cool`), a white-hot core near the mouth
(`exhaust_flame_core_fraction`) and an overall `exhaust_flame_tint`.

Frames differ in **length**, **wobble phase** and **wobble frequency**: the flame wanders
further sideways toward its tip while the root stays on the pipe. `exhaust_flame_wobble`
is the main dial for how lively the flicker reads.

While lit, the frame changes every `exhaust_flame_frame_seconds` to a **different** random
index rather than cycling in order: a short in-order loop is recognisable as a loop,
which a long nitrous flame would expose.

## Ghost cars

Every ghost (pace ghost, remote players and local split-screen seats) has its own `Flames`
in `Effects::ghosts`, with pipes from `car_visual::exhaust_locals` for its model. Remote
poses carry `limiter_cuts` and `nitrous` (serde-defaulted); the pace ghost has no engine
sim, so the viewer derives its gear and rpm from target speed (`gear_rpm` with the
opponent car's ratios, final drive, wheel radius and redline) and advances a limiter
counter while the derived rpm sits on the redline in top gear. Ghost flames go into the
same blended vertex list as the player's (no extra draw call), accounted in the "ghost
effects" P row.

## Related

- [engine-smoke.md](engine-smoke.md), [wheel-dust.md](wheel-dust.md): the other driving effects in `emitters.rs`
- [engine-audio.md](engine-audio.md): the crackle that fires on the same signal
- [nitrous.md](nitrous.md): the delivery state the flame reads
