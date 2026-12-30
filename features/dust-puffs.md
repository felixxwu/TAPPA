# Dust puffs (opaque blocky dust clouds)

`Dust` (`crates/render/src/emitters.rs`) leaves a trail of **opaque, smooth-shaded
low-poly clouds** behind every wheel while the car drives on a road: gravel-coloured on
gravel, near-white on tarmac, none on an ice patch (`WheelIn::ice_weight` above `ICE_WEIGHT_MAX`, set by `wheel_ice` in `crates/app/src/viewer/effects.rs`; [snow-region.md](snow-region.md)). `Effects` (`crates/render/src/effects.rs`) turns the live
puffs into triangles each frame. The other wheel effect, [wheel debris](wheel-dust.md),
throws grass and clods off-road.

**Tests:** `crates/render/src/effects.rs`
(`driving_on_gravel_lays_marks_and_dust_but_standing_still_does_not`,
`wet_roads_raise_no_dust`, `dust_out_of_view_is_left_out_and_dust_at_the_edge_of_the_view_is_not`, `dust_stays_out_of_the_body_it_is_under_and_keeps_its_size_clear_of_it`, `a_trail_longer_than_the_pool_dissolves_at_its_end_instead_of_popping`, `icy_ground_raises_no_dust_but_snowy_gravel_does`, `ghost_cars_keep_their_own_dust_smoke_and_flames`),
`crates/render/src/car.rs` (`dust_is_kept_out_of_the_body_from_the_wheel_tops_up`),
`crates/app/src/viewer/effects.rs` (`road_edge_dust_turns_white_when_snow_falls_and_brown_again_when_it_goes`, `another_players_wheels_raise_dust_only_near_the_ground`). **Look check:** `viewer --game-shot=<tick>,...` on a gravel
stretch of the replay, with ticks at most 8 apart: a longer jump starts the effects afresh, with no dust.

## Why opaque meshes

Big see-through puffs behind a chase camera are the classic mobile fill-rate trap: every
layer is blended over the same pixels and the pool has to be depth-sorted. Opaque,
depth-writing puffs are drawn once per pixel with no sorting, and the faceted shape
fits the low-poly look. Puffs fade with a 4×4 ordered dither, not alpha blending, so
each pixel is either drawn or skipped (`fs_dither` in `crates/render/shaders/effects.wgsl`;
the vertex alpha carries `Dust::dissolve`).
A puff is born at `dust_puff_start_opacity` and fades linearly to nothing at the end of
its life.

At driving speed the pool (`dust_puff_max`) runs out long before `dust_puff_lifetime_s`: on
four wheels it holds about 32 m of trail, a quarter of that for a ghost. So
`Dust::dissolve` takes the larger of the puff's fade and how close its slot is to being
reused. The end of a full trail thins out instead of popping away puff by puff.

`blob()` in `effects.rs` builds one 20-face icosahedron at start-up, its corners pushed
in/out a little from a fixed seed so it reads as a lump rather than a die. Each corner
carries its direction from the centre as its normal, and `push_dust` lights each corner
with it, so shading blends smoothly across the faces.

Variety and growth live in each puff's `shape` matrix:
- At emit, `Dust::puff` (drawing from its own `"dust_puffs"` random stream, see
  [determinism.md](determinism.md)) picks a random tumble (a random unit quaternion)
  times an uneven per-axis stretch times an overall size spread. Colour, jittered by
  `dust_puff_color_jitter`, is fixed at emit.
- `puff_size` eases out from `dust_puff_size_m` to `size × dust_puff_growth`, so a puff
  billows fast then hangs.

`push_dust` writes every live puff's triangles into the shared opaque vertex list; all
effects' opaque geometry goes out in one draw (`EffectsPass::draw_behind_ghosts`, the "fx solid" row in
the P overlay). Each ghost has its own `Dust` pool (a quarter of `dust_puff_max`,
`GHOST_DUST_SHARE`) in `Effects::ghosts`, emitted from the ghost's wheel mounts with no tyre-slip
input. A ghost has no physics wheels, so a wheel counts as touching while its lowest point is within
`GHOST_WHEEL_REACH_M` of the ground, and a car in a jump leaves no dust in the air. Ghosts raise gravel/snow dust by surface and
speed, and never raise tarmac dust (their wheels report no grip usage); their puffs merge into the same
opaque list and "ghost effects" P row (no extra draw call).

The opaque vertex buffer has a fixed size, `OPAQUE_CAP` in `effects.rs`, sized from `DUST_CAP`
puffs for the player plus a quarter each for `MAX_GHOSTS` ghosts. Raise `DUST_CAP` with
`dust_puff_max`, or the last puffs written (the ghosts') are cut off;
`the_opaque_buffer_holds_the_dust_of_a_full_lobby` checks it.

## Lighting and near-camera hiding

`push_dust` lights each face on the CPU: a sky/ground blend by the face normal's height
plus the sun by its angle, scaled by the weather's world light. Normals go through the
inverse-transpose of `shape` because puffs are stretched unevenly. `effects.wgsl` adds
the night headlight cone and car glow (`headlight()` and `car_glow()`, each at half strength) in both fragment entry points
(not to the black tyre marks, see [tire-marks.md](tire-marks.md));
`EffectsPass::upload` passes the headlights in.

The chase camera drives straight through the trail, and a solid polygon sliding through
the lens would black out the screen, so `push_dust` scales each puff by
`smoothstep(dust_puff_camera_hide_m, dust_puff_camera_show_m, distance to the eye)`:
puffs near the lens shrink to nothing.

A puff can also grow up through a car standing or sliding over it, which shows in an open truck
bed. So `push_dust` caps each puff at the room between its centre and the nearest car body
(`BodyBox` in `crates/render/src/car.rs`, one per visible car, ghosts included, set by
`Renderer::upload_scene`). The box spans the body model from the wheel tops up
(`CarSource::space_above_wheels`): a bed floor or cabin floor sits above that, while the dust
round the wheels is only made a little smaller. A capped puff grows to full size as the car moves off.

Most of the trail lies behind the chase camera. `push_dust` leaves out every puff that
`Camera::sees` says is out of view, so it is neither lit nor uploaded. The mirror builds its own
list from its own camera, so the trail still shows there.

## Emission

`Dust::emit` walks the wheels from `game_effect_inputs` (`crates/app/src/viewer/effects.rs`). A
wheel raises dust when it is in contact, its horizontal ground speed is at least
`dust_puff_min_speed_mps` **or the tyre is sliding**, and `Dust::colour_for` gives a
colour: nothing where the road weight is under `ROAD_WEIGHT_MIN` (grass), the tarmac
colour where the road under the wheel is mostly tarmac (`WheelIn::on_tarmac`), otherwise the gravel colour.

**Tarmac only smokes while a tyre slides.** A wheel is sliding when its grip usage (the
drivetrain's `wheel_grip_usage`, the combined figure the H overlay's tyre curves show) is at least
`dust_puff_tarmac_min_grip`. Wheelspin, a lockup and a drift all smoke on dry tarmac;
clean driving doesn't.

**Nothing in the wet.** While the shown weather is `storm` (`run_game_effects` in
`viewer/effects.rs` passes `wet`), no puffs are raised on any surface.

Emission is **by distance**: each wheel accumulates metres in `travel` and drops a puff
every `dust_puff_spacing_m`, so the trail density is the same at any speed and frame
rate. The effects tick once per drawn frame, which can cover up to 8 game ticks, so each puff
starts where the wheel was when it came due (`contact_earlier`): at a low frame rate the puffs
still spread along the path instead of landing in one clump per frame
(`a_dust_trail_has_no_clumps_or_gaps_at_a_low_frame_rate` in `emitters.rs`). The distance rate is the faster of the horizontal ground speed (counted only above
`dust_puff_min_speed_mps`) and, while sliding, the slip speed, so a standing burnout
still raises dust.

### Throw: slip vs wake

At the contact patch the tread slides over the ground at
`scrub = wheel velocity - forward × omega × radius`, with the
wheel's own `WheelIn::radius`, so a ghost on a different tyre size rolls without scrub. A puff starts at
`velocity × dust_puff_inherit + scrub × dust_puff_slip_throw`:
- **standing burnout**: scrub points straight back, so puffs shoot backwards;
- **rolling cleanly at speed**: scrub is about 0, so puffs only drift after the car;
- **locked wheel**: scrub is the car's velocity, so dust sprays ahead;
- **drift**: scrub has a sideways part, so puffs fling out to the side.

On top: `dust_puff_rise_mps` up and random `dust_puff_scatter_mps`. A new puff starts at
the contact patch lifted by its own size and scattered 25 cm, then slows under
`dust_puff_drag`. Lifetime is `dust_puff_lifetime_s` ±20%.

## Colour

Gravel dust is `dust_puff_color`, tarmac dust `dust_puff_tarmac_color` (near-white).
While the ground is snowy (`WheelIn::snowy`, read each tick from the game's live
`deep_snow_depth_m` by `snowy` in `crates/app/src/viewer/effects.rs`, so it follows the weather mid-drive), a
wheel on the road edge (road weight below 1, where the deep-snow drag bogs it,
`crates/physics/src/car.rs` `apply_deep_snow_drag`) puffs `dust_puff_snow_color` instead.

## Configuration

`config/game.toml`, read by `emitters::Params::from_config`: `dust_puffs_enabled`,
`dust_puff_color`, `dust_puff_tarmac_color`, `dust_puff_snow_color`,
`dust_puff_tarmac_min_grip`, `dust_puff_color_jitter`, `dust_puff_max`,
`dust_puff_size_m`, `dust_puff_growth`, `dust_puff_lifetime_s`, `dust_puff_spacing_m`,
`dust_puff_min_speed_mps`, `dust_puff_inherit`, `dust_puff_slip_throw`,
`dust_puff_rise_mps`, `dust_puff_scatter_mps`, `dust_puff_drag`, `dust_puff_start_opacity`,
`dust_puff_camera_hide_m`, `dust_puff_camera_show_m`. If it costs too much on a weak
device, the dials are `dust_puff_max`, `dust_puff_spacing_m` and `dust_puff_lifetime_s`.

The game rebuilds its `Effects` from the fitted car's config (`Params::from_config(&game.fitted)`,
seeded with `track_seed`) whenever `run_game_effects` resets them, e.g. after a car swap.
