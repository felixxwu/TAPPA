# Car Lamps

**Source:** `crates/game/src/car_visual.rs` (`lamp_locals`, `lamp_levels`, `headlight_amount`, `LampWear`,
`Game::lamp_levels`), `crates/render/src/car.rs` (`Lamps`, `LampLook`, the `car flare`
pipeline), `crates/render/shaders/car_lamps.wgsl` (`flare_vs`, `flare_fs`),
`crates/app/src/viewer/cars.rs` (`set_lamps`, `ghost_lamps`, `pose_ghost`, `pose_players`).

**Tests:** `crates/game/src/car_visual.rs` (`tail_lamps_follow_the_brake_or_run_dim_at_night`,
`headlight_amount_reads_the_rows_named_field`), `crates/render/src/car.rs`
(`only_glowing_lamps_are_drawn_and_tail_lamps_face_backwards`,
`braking_at_night_glows_red_between_the_working_tail_lamps`), `crates/render/tests/renderer.rs`
(`an_exhaust_flash_and_the_brake_lamps_light_the_cars_at_night_but_not_by_day`).

Glowing head and tail lamps on the player's car. Each lamp is a **generic point of light**:
one camera-facing quad at the lamp's centre, drawing a hot core, a soft halo and a thin
horizontal lens streak. Matching every car's real lamp shape isn't attempted: the flare
hides that it is only a point.

## When they break

A lamp pushed `lamp_breaks_at_m` or further by a dent breaks; a lighter dent only moves it. A broken
lamp flickers out over `lamp_fade_s`: each `lamp_flicker_step_s` it is fully on or off, and the chance
of off climbs steadily from 0 to 1 (`LampBreaking::glow`). A repair resets it.

`LampWear::show` keeps when each lamp of one car broke and returns `ShownLamps`: each lamp's authored place
(`on_body` in `viewer/cars.rs` then moves it with the drawn body) and glow, plus `beam_sides`, the average glow of the headlights on each side, which `Cone::sides` passes to
`headlight.wgsl` so that half of the beam flickers too. `World` holds one `LampWear` for the player's
car, timed by `Game::tick_no` so a pause holds it, and one per remote player. A lamp already broken
when a car is first seen is dead at once; `Game::car_swaps` starts the player's car afresh, so a
resumed run or a stage replay doesn't fade old damage again. Tests: `a_crushed_lamp_flickers_off_more_and_more_until_it_is_dead_and_so_does_its_side_of_the_beam`,
`a_lamp_already_broken_when_first_seen_is_dead_at_once`.

## When they glow

`lamp_levels(night, brake, tail_running)` gives the two brightnesses:

- **Headlights** = `headlight_amount`: the current weather row's `headlights` field, which
  names a `config/game.toml` key holding 0..1 (0 when the row has none). The same amount
  switches on the night headlight cone (`render::Cone`). `headlight_color` sets how bright that beam is on the
  ground; it does not change the lamps' own glow or the glare.
- **Tail lamps** = the larger of `lamp_tail_running` × the headlight amount and the brake
  signal, so they light under the foot brake **day or night**.
- The brake signal is `physics::car::Car::brake_lamp`, set in the car's input step: the
  brake pedal, but **not** the automatic hold that parks a stopped car with no pedal
  pressed (nobody's foot is on the pedal). The stage replay records it per frame.

## The glow around the brake lamps

Braking in the dark throws a subtle red light on the ground, plants and bodywork around the tail
(`Lamps::brake_glow`, `brake_glow` in `headlight.wgsl`). It is one light stretched between the outermost
working tail lamps, `lamp_brake_glow_range_m` far and `lamp_brake_glow_strength` strong, scaled by the
pedal, by the share of tail lamps still working and by one minus the weather's world light (none in full
day). The dim running lamps cast nothing. Bodywork takes it only on faces turned towards the lamps (`body_glow`), so the
car doesn't redden itself. Only the player's own car casts it, and it adds no draw call.

## Where the lamps are

Authored per car in `config/game.toml` `lamp_offsets`, a `{ car_id = { head = [...], tail = [...] } }`
table in car-local metres, **+Z rearward**, the same axes as `exhaust_offsets`.
`lamp_locals(config, id)` reads it into `Game::lamps` when the car loads or is swapped
(`crates/game/src/load.rs`). A car with **no entry gets no lamps**: there is no guessed
fallback, since a flare floating off the body looks worse than none. The Beast has four
lamps per end (its housings come in pairs).

The points were found by rendering orthographic front and back views of each car at a known
scale, reading each housing's centre off the image, and ray-casting onto the body for depth.
Adjust an entry, render the car (`viewer --state` or `--game-shot`, see
[debug-tools.md](debug-tools.md)) and check the flare sits on the housing.

## The flare shader

`car_lamps.wgsl` is drawn **additive** (light adds to what is behind it), depth-tested but
with no depth write, one instance per glowing lamp (at most 16, `MAX_LAMPS`) in one draw.
Two tricks in `flare_vs`:

- **Billboard + depth bias by hand.** The quad is centred on the lamp, then pulled
  `lamp_depth_bias_m` toward the camera, so the bodywork around the lamp doesn't slice the
  flare in half, while a hill or another car still hides it.
- **Facing fade.** Headlights face −Z, tail lamps +Z; the flare fades as that direction
  turns away from the camera, so headlights don't glow through the car seen from behind.

The flare shape is procedural (no texture). `LampLook::from_config` reads `lamp_size_m`,
`lamp_head_color`, `lamp_tail_color`, `lamp_core_radius`, `lamp_halo`, `lamp_streak` and
`lamp_depth_bias_m`; defaults are deliberately subtle.

## Glare into the camera

At night a headlight aimed at the camera dazzles it: a white-hot core, a warm halo, a wide glow and a thin haze over the
whole screen. `crates/render/src/glare.rs` (`dazzles`) picks the lamps each frame, from the player's car, the pace ghost
and the other players' cars. A lamp's strength is its own glow times the headlight level, less the weather's world light
(none in full day), and falls off:

- **with aim**: full within `lamp_glare_full_deg` of the beam's middle, none beyond `lamp_glare_gone_deg`;
- **with distance**: half at `lamp_glare_range_m` (further when the camera is zoomed in);
- **behind things**: the post-process looks at 24 depth pixels around the lamp and dims it by the share that is covered, so
  it fades out behind a tree or a crest instead of popping.

The look is `lamp_glare_sizes`, `lamp_glare_strengths` and `lamp_glare_full_size_m`. Wide glow and haze are
set per car, so a four-lamp car whites out the screen no more than a two-lamp one. The glare is painted inside the
post-process pass (`dazzled` in `ps1_post_process.wgsl`), so it adds **no draw call**; at most the `MAX_GLARES` strongest
lamps count. The P overlay row is "headlight glare" (the number of dazzling lamps). The rear mirror is drawn after
the post-process, so it shows only the plain flares.

Tests: `crates/render/src/glare.rs`, and `a_headlight_aimed_at_the_camera_glares_unless_something_stands_in_front_of_it` in
`crates/render/tests/renderer.rs`. To look at it: `viewer --game-shot=0 --wheel-scene=lights` (the `oncoming` views).

## Wiring

Each frame `viewer/cars.rs` `set_lamps` copies `Game::lamps`, `Game::lamp_levels` and the
`LampLook` onto the renderer's `Car::lamps`, and sets the headlight `Cone` from the drawn (blended) `Car::pose`,
so the beam doesn't step ahead of the car between physics steps (`crates/app/tests/headlight_beam.rs`). `Car` writes the
instances in its per-frame update and skips the draw when none glow. The P overlay row is
"lamp flares".

Ghost cars have lamps too: the pace ghost and every remote/local player ghost use per-model
lamp offsets (`car_visual::lamp_locals`) with `lamp_levels` at the current night/brightness
and the ghost's brake level (poses carry `brake`; the pace ghost derives it from its target
acceleration). `pose_ghost`/`pose_players` set `Car::lamps` and `Frame` calls `draw_flares`
for the pace ghost and each player ghost as well as the player's car — each ghost's flare
pass adds one draw call. The pace ghost's flares count under "lamp flares" in the P overlay; each
player ghost's flares count inside its "player ghosts" row. The
headlight cone stays player-only (the material/prop passes bind one cone), but it lights the pace ghost and
the other players' cars like the rest of the scene. It never lights the car casting it (`Car::upload` turns the beam off
for the car with a `cone`): the beam starts inside a long bonnet, which would show as pale patches on it
(`crates/render/tests/renderer.rs`,
`the_headlight_beam_lights_the_pace_ghost_and_the_other_players_cars_but_not_the_car_casting_it`).
