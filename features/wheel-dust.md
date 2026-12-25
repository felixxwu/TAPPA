# Wheel particles (grass debris)

`WheelDebris` (`crates/render/src/emitters.rs`) flings slim green blades backwards from
the **driven** wheels when they break traction off the road: a standing burnout, a
wheelspin launch or a locked wheel on the grass. On the road (gravel or tarmac) it throws
nothing; the road's dust is the separate [dust puffs](dust-puffs.md) pool (`Dust`).

**Source:** `crates/render/src/emitters.rs` (`WheelDebris::tick`, `advance`, `spray`,
`Debris`), `crates/render/src/effects.rs` (`Effects::tick`, `build_debris`),
`crates/app/src/viewer/effects.rs` (`game_effect_inputs`, which fills a `WheelIn` per wheel from
the drivetrain and the surface under it).

**Tests:** `crates/render/src/effects.rs` (`engine_smoke_and_flung_grass_darken_with_the_world_light`),
`crates/render/src/emitters.rs` (`a_wheel_spinning_on_grass_throws_as_many_blades_a_second_at_any_frame_rate`).

## Pool and drawing

A fixed-size `Ring<Debris>` of `wheel_particle_max` slots: a new blade overwrites the
oldest slot, so cost is hard-capped however long the wheels spin. Every live blade is
written each frame by `Effects::build_debris` as a camera-facing quad (two triangles)
into the effects' solid vertex list, so the debris shares one draw call with the other
solid effects (P overlay row "fx solid", `EffectsPass::stats`).

Each blade's colour, half-extents (`wheel_particle_grass_width_m` ×
`wheel_particle_grass_length_m`) and roll are picked at emit time and frozen for its
life; only its position moves. The colour is `wheel_particle_grass_color`, its
brightness varied by ±`wheel_particle_color_jitter` per blade so a burst reads as many
bits rather than one smear; `build_debris` dims it by the weather's world light (`Light::world`)
as it is drawn.

## Per-tick logic

`WheelDebris::tick` (skipped when `wheel_particles_enabled` is off):

- **Advance** every live blade: `wheel_particle_gravity_mps2` downward, a linear drag of
  `wheel_particle_air_resistance`, then age it out at `wheel_particle_lifetime_s`. This
  runs every tick so airborne blades finish their arc after the wheels stop.
- **Emit** from each wheel that is (1) driven (`Drivetrain::is_wheel_driven`, per the
  drive mode), (2) in contact, (3) past its longitudinal grip limit:
  `Drivetrain::wheel_long_grip_usage >= wheel_particle_min_long_grip`, and (4) off the
  road: the surface's `road_weight` under `ROAD_WEIGHT_MIN`.
  - Longitudinal grip usage is the slip ratio over the slip ratio the tyre peaks at, so
    above 1 the tread is tearing material loose. A fixed slip speed can't make that
    call: the slip a tyre tolerates scales with speed and surface (see
    [drivetrain-and-tires.md](drivetrain-and-tires.md)).
  - The reading is unsigned, so a locked wheel counts as well as a spinning one, and it
    is fore/aft only: a sideways slide neither triggers nor suppresses the spray.

## Throw direction and speed

The tread at the contact patch slides over the ground at
`scrub = vel − forward × surface_speed` (`surface_speed = omega × radius`), and
blades are thrown along `scrub` (straight back, `−forward`, when it is near zero). A
standing burnout throws straight back; a spinning slide tilts the spray sideways.

Speed is `|surface_speed| × wheel_particle_speed_scale`, tipped up by
`wheel_particle_up_speed_mps` and scattered by `wheel_particle_spread` × that speed, so a
locked wheel (little tread speed) throws a short spray near the contact patch rather than
a rooster tail. `wheel_particle_spawn_count` blades are emitted per wheel per game tick, from
the rng stream `"wheel_particles"`. The effects tick once per drawn frame, so a frame that covers
several game ticks throws that many times the blades, spread along the wheel's path (`contact_earlier`).

## Configuration

`config/game.toml`, read by `Params::from_config`: `wheel_particles_enabled`,
`wheel_particle_grass_color`, `wheel_particle_grass_width_m`,
`wheel_particle_grass_length_m`, `wheel_particle_color_jitter`, `wheel_particle_max`,
`wheel_particle_min_long_grip`, `wheel_particle_lifetime_s`,
`wheel_particle_speed_scale`, `wheel_particle_up_speed_mps`,
`wheel_particle_gravity_mps2`, `wheel_particle_air_resistance`,
`wheel_particle_spawn_count`, `wheel_particle_spread`.
