# Rendering & PS1 Look

The game targets a PlayStation-1 aesthetic: low internal resolution, flat unshaded
surfaces with baked or per-vertex light, nearest-neighbour textures, a colour grade, 5-bit
colour with ordered dither, and fog. This page is about the look; how the renderer
batches, culls and streams is [renderer.md](renderer.md).

## The frame

1. The level, props, car and effects draw into an offscreen colour target at the
   **logical size** (`render::frame`, `Renderer`).
2. `render::post` (`Post`, `ps1_post_process.wgsl`) grades, dithers and quantises it.
   The rear-view mirror's second scene pass (`render::mirror`, [camera.md](camera.md)) is composited
   top-centre over the graded frame here, before present.
3. `render::present` (`blit.wgsl`) scales it to the window nearest-neighbour.
4. The UI draws over the finished frame in one pass (`Renderer::draw_over`,
   `render::ui`), so it is never graded or dithered.
5. `render::bloom` adds a glow round everything bright, UI included (below).

### Bloom

`Present::soft` shows a blurred copy of the frame behind menus ([ui-design-system.md](ui-design-system.md)): one more
draw, into a half-size texture (`Bloom::softened`) that is then stretched over the window. Blurring at the window's own
size looks the same and costs far more, about 0.38 ms against 0.04 ms at 2400x1080 on an M5 Pro.

`Present` owns it, so the window, the split-screen panes and `--ui-shot` have it;
`--game-shot` and `--state` pictures drawn natively do not. The frame and the UI are drawn again
at half size, the parts brighter than `bloom_threshold` are kept, blurred down to a sixteenth and
back up to a quarter, and added over the finished picture (`bloom.wgsl`): eight draws, only one at
full size. `bloom_strength = 0` turns all of it off, the curve included. The glow only adds light,
so `bloom_darken` pulls down the midtones of the 3D frame to keep the average brightness of a day
scene where it was; black and white stay put and the UI's colours are left alone.
All three are in `config/game.toml`. The cost on a phone's GPU has not been measured
(`todo/2026-12-23-hot-phone-slowdown.md`).

There are no light nodes and no lighting pass: ground light is baked
([level-ao.md](level-ao.md)), the car and crowd get cheap per-vertex light, and the
headlights are arithmetic in the shaders (below). No shadow maps; the car has a soft blob
shadow (`car_shadow.wgsl`). The colour-space rule (no shader decodes or encodes sRGB,
everything is gamma space) is in [renderer.md](renderer.md).

## Logical size and horizontal stretch

- The frame is `render_height` (720, `config/game.toml`) tall. Its width follows the
  window's aspect, narrowed by `horizontal_stretch` (1.15):
  `render::post::logical_size(window, stretch, design_height)`, applied on every resize
  by `World::fit_window` (`crates/app/src/viewer.rs`). Scaling that back out to the window
  draws everything, UI included, a little wider than reality: a purely stylistic
  anamorphic stretch. Vertical is never distorted, and wider screens still show more world.
- The dither grid, `virtual_resolution` (480×360), is a separate look value in UV space,
  not a render size: changing `render_height` does not change it.
- The UI lays out at its own logical size and draws at a whole number of device pixels per
  UI pixel (`ui::stretch`, see [ui-design-system.md](ui-design-system.md)).
- **Safe area** (notch, rounded corners, home indicator): the window reports it
  (`platform::window` → `safe_area`), `Shell` converts it to insets with
  `ui::stretch::safe_insets`, and the UI lays out inside it. The 3D frame still fills the
  whole screen. On web the insets are CSS `env(safe-area-inset-*)` and apply to menus only (the HUD and
  touch driving controls stay edge to edge), read by
  `platform::window::current_safe_areas` through a hidden probe element; iOS only reports them
  because `web/game/index.html` sets `viewport-fit=cover`. Guarded by
  `crates/app/tests/home_bar.rs`. Separately, on every platform, full-screen menu pages keep
  their bottom buttons `ui::theme::PAGE_BOTTOM_MARGIN` off the bottom edge (touch driving
  controls are not affected).

## Texture filtering

Level materials sample nearest with mips (`render::material`, the shared sampler), as do
the car parts (`render::car`). The panorama sky samples linearly (`render::sky`), a smooth
gradient where filtering is wanted, and so does the props sampler (`render::props`).

## `ps1_post_process.wgsl` and the colour grade

Algorithm: sample the frame → **colour grade** → 4×4 ordered (Bayer) dither on the
`virtual_resolution` grid → truncate to 5 bits per channel (32 levels).

### Motion blur

The same pass blurs the scene first, so it adds no draw. Each pixel's depth gives its place in the world, the last
frame's camera gives where it was then, and six samples along that path are averaged (`scene_colour`;
`render::motion`). The player's car stays sharp: it moves with the camera, so the camera's move says
nothing about it. The car and the cockpit mark their pixels with alpha 0 in the scene (`Car::players`), which the pass leaves alone.
Every other solid thing must write alpha 1. The mirror inset is drawn later, so it stays sharp too. The UI blurs on its own (below).

- `motion_blur_shutter_s` in `config/game.toml` is how long the shutter is open; 0 turns it off. It is a time, not a share
  of the frame, so the streaks are as long at 30 fps as at 120.
- The time between frames is the game time drawn (`Smooth::drawn_s` in `crates/app/src/smooth.rs`), not the wall clock. The camera moves on
  smoothed frame times, so against the wall clock a frame arriving 1 ms after the last looks like a camera cut and loses its blur.
- Only the camera's movement counts: other cars blur as if they stood still.
- Photo mode and other fixed cameras (`World::eye`) have none.
- Cost at 1113x720 on an M5 Pro, with every pixel blurred: about 0.15 ms against 0.03 ms without (measured on an earlier version that read more depth). Not measured on a phone.
- **Tests:** `crates/render/src/motion.rs`, `crates/app/src/smooth.rs`
  (`frames_that_arrive_unevenly_all_blur_by_the_same_length`), `crates/render/tests/renderer.rs`
  (`scenery_smears_only_when_the_camera_moves`,
  `the_players_car_stays_sharp_but_dust_in_front_of_it_and_other_cars_blur`).
- **UI:** parts that slide blur along their own path for the same shutter time: the card row (gliding or dragged), spinning upgrade
  cards, a list dragged by pointer or touch, the ready screen leaving, the driving screen arriving and the versus cards. It is done
  inside the UI's one draw (`Quad::blurred`, `ui.wgsl` `fs`), so it adds no draw or pass. A jump (a cursor move in a list, a mouse
  wheel notch) stays sharp. A moving part's speed is `Node::speed`, measured after layout by `Menus::measure_speeds`, or
  `DrawList::moving` for painted parts. Frames with no time passed (`dt` 0) have none. Tests: `crates/render/tests/ui_pass.rs`
  (`a_moving_box_smears_along_its_path_but_never_out_of_its_window`), `crates/game/tests/pages.rs`
  (`a_card_row_has_speed_only_while_it_slides`, `a_turning_reel_blurs_its_cards_only_while_it_turns`), `hud/arrival.rs`.
- **Look check:** `viewer --game-shot=<tick> --blur` plays one more tick after settling and draws it with blur;
  without `--blur` the pictures are sharp.

### Colour grade

A desaturate + contrast + warm-brown **split tone** + vignette, in the same pass ahead of
the dither, after Race Driver: GRID's look (muddy warm-brown blacks against yellowed
highlights, so shadows and highlights are tinted separately, crossfaded by luma). Knobs:
`grade_amount`, `grade_saturation`, `grade_contrast`, `grade_shadow_tint`,
`grade_highlight_tint`, `grade_vignette_strength`, `grade_vignette_radius` in
`config/game.toml`. The renderer gets them as `render::post::Grade::default()`, which
`default_grade_is_the_authored_config` checks equals the config; `grade_amount = 0` turns
the grade off.

What is load-bearing:

- **It grades before the quantise**, so the 5-bit banding lands in the graded palette.
- **The tints are luma-normalised** (`luma_normalized`, with a `1e-3` guard), so a brown
  tint shifts hue without dimming the whole frame, and a near-black shadow tint can't
  divide by zero.
- **Luma is taken once from the untouched sample**, feeding both the desaturation and the
  split-tone crossfade, so retuning contrast doesn't move the shadow/highlight boundary.
- **The vignette sits inside the graded branch**, before the `grade_amount` blend, so
  amount 0 really is untouched. It is in UV space, so its ellipse follows the frame aspect.
- **The vignette radius is clamped just under the frame corner** (`uniform` in
  `crates/render/src/post.rs`), because WGSL's `smoothstep` is undefined when its two edges meet.
- **The maths is in gamma space**, like the rest of the pipeline. Don't "correct" it.

The UI is not graded. Its colours are the `ui_color_*` values in `config/game.toml`, drawn as
written; see [ui-design-system.md](ui-design-system.md), "The palette".

## The car: `ps1_models_lit.wgsl`

Body and wheels share one shader with cheap per-vertex (Gouraud) light, computed in world
space in the vertex stage: a hemisphere ambient (`mix(ground, sky, N.y·0.5+0.5)`) plus one
directional sun (`max(dot(N, light_dir), 0) × sun`). `car_light_amount` blends it in
(0 = flat, 1 = full), the result is multiplied by the world light, and the headlight cone
is added: `Renderer::upload_scene` gives the player's cone to every car but the player's own (`Car::upload`; the cone starts inside long bonnets), and none to the cockpit. Wheel caps take the wheel texture by the tyre's local normal y. The values come
from `render::car::Light::from_config` (`sun_direction`, `sun_color`, `sky_color`,
`ground_color`, `car_light_amount`). The crowd uses the same lighting in `props.wgsl`.

## Environment

- **Sky** (`render::sky`, `sky.wgsl`): an equirect panorama drawn first, behind everything.
  By day it is `textures/sky_overcast.png`; a weather row with a `sky_panorama` (night)
  switches to `textures/sky-night.jpg` (`app::viewer` `SKY` / `NIGHT_SKY`). The
  post-process quantises it like the rest, so it reads as native PS1.
- **Sun alignment.** The car's light (`sun_direction`) must point at the visible sun.
  Panoramas are pre-rolled with `tools/align_sky_sun.py` so the sun sits at the image
  centre; the tool prints the `sun_direction` to paste into `config/game.toml`. The roll is
  a pure yaw, so the horizon stays level.
- **Fog** is per-pixel depth fog in each level shader (`fog_amount`:
  `pow(distance / fog_end, curve) × density`), mixed toward the fog colour. The fog colour
  and end distance come from the weather's look (`Game::weather_look`, `fog_end` =
  `level_fog_end_m / fog_density_mult`) through `render::params::set_weather`.
- **World light** (`P[6]` in the level shaders' table, `world_light` in the car's frame)
  scales every lit world surface; the weather sets it, so night darkens with no re-bake.
- **Weather look** fades fog, sky tint, world light and tree sway between conditions
  (`weather::Look`, `blend`); see [weather.md](weather.md). An overcast or dusty look is
  made of fog over the same panorama (a high `*_fog_sky_affect` and a flat colour), not a
  second sky texture.
- **Weather particles** (rain, snow, sand): `render::effects::Weather::spawn`, part of the
  blended effects draw ([renderer.md](renderer.md)). Dry spawns nothing.
- **Tree wind sway** is in `tree.wgsl`'s vertex stage, driven by the table's sway strength,
  wind direction and speed ([trees.md](trees.md)).
- **Snow** on the ground: [snow-region.md](snow-region.md).

## The fake headlight cone (`headlight.wgsl`)

A dark weather re-lights a wedge in front of the player's car with no light node and no
re-bake: `headlight.wgsl` is prepended to the terrain, tree, cover, prop, props, effects
and car shaders, and each adds `headlight(...)` to its light term.

- **Which weathers have it is authored**: the weather row's `headlights` key names the
  config field with its strength (`Game::headlight_amount`); without the key the lights
  are off. Colour, range, angles, pitch and lamp spacing are shared `headlight_*` fields.
  The car renderer packs them (`render::car::Car::headlights`, `Materials::set_headlights`).
- **Two lamps, combined with `max()`, not a sum**, so the overlap reads as one widened pool
  rather than a third light. A strength of 0 returns exactly zero.
- **Falloff along the beam** (`one_lamp`): `1 / (1 + (d / headlight_half_distance_m)²)`, close to the
  inverse square of real light far out but not blinding at the bumper, times a fade that reaches zero at
  `headlight_range_m`. To make the beam die away sooner or later, change the half distance. Test:
  `the_headlight_beam_is_dimmer_past_its_half_distance_but_still_reaches_on` (`crates/render/tests/renderer.rs`).
- **It is added to the light, never multiplied.** The darkening comes from a near-zero
  world light, and a multiplied cone could not re-light it. The flip side: on a weather
  that only dims the day (storm), the same strength sums past 1 and clips to white, so
  such a row authors a lower strength.
- **Aim** is pitched down about the car's own right axis, so the pool starts near the
  bumper and stays on the road over crests.
- **Where it is evaluated:** per pixel on the ground (`terrain.wgsl`, `cover.wgsl`), whose
  big triangles would snap a per-vertex edge; per vertex on trees, props and the car. The
  car multiplies in a facing term so its rear panels don't light up from behind.

Two small lights ride along in the same rows and are added the same way: the exhaust flame's flash
([exhaust-flames.md](exhaust-flames.md)) and the brake lamps' red glow ([car-lamps.md](car-lamps.md)).
Both fade out as the weather's world light rises, and both work with the headlights off.

## Performance

- **Frame cap:** the Settings → Display page offers 30 / 60 / uncapped
  (`game::shell::fps`). `play.rs` sleeps out the rest of each frame's budget natively and skips
  early animation frames on web; the default (`target_fps*` in `game.toml`) is 60 on desktop and uncapped on mobile and web.
- **Pipelines warm when they are made** (`Renderer::warm` in `render::frame`, called by each setter
  that builds a pass), so no shader compiles mid-drive. A new pass needs a `warm` that draws every
  one of its pipelines, even with nothing to show. Cars share one set (`CarPipes` in `render::car`), made
  and warmed with the renderer, so a car set mid-drive neither compiles nor warms anything.
- **Render distance:** trees and props share one draw distance (`level_tree_draw_m`, read by
  `app::viewer`, the tree fade in the level table), so things pop in at the same range.
  Fog does not shorten it: a thick-fog weather still draws everything the fog hides.

## Tests

- `crates/render/src/post.rs` → `default_grade_is_the_authored_config`,
  `stretch_narrows_the_logical_frame_by_the_factor`
- `crates/render/src/car.rs` → `default_light_is_the_authored_car_light`,
  `cone_sits_ahead_of_the_car_aimed_down_and_is_off_without_strength`
- `crates/render/src/sky.rs` → `view_direction_is_exact_for_a_camera_far_from_the_origin`
- `crates/render/tests/colour_space.rs` (no sRGB decode/encode), `wgsl_valid.rs` (every
  shader parses)

There is no pixel-diff golden test. Check a look change yourself with the viewer
(`--game-shot`, `--state`; see CLAUDE.md, "Looking at the game").

## Render interpolation (smooth motion between physics steps)

Physics steps at a fixed 60 Hz (`game_loop::Clock`, `TICK_S`) but frames come at the monitor's rate, so without blending
4-6 % of frames drew the same state twice (0 steps) or jumped two steps, a visible hitch a few times a second.
`Clock::alpha` is the leftover fraction of a tick; `run_frame` hands it to `Sim::set_alpha` and `play/driven_game.rs` copies it to
`World::alpha`. `World::draw_game` keeps the last two drawn steps' car pose, camera view, steering angle and wheel poses in `app/src/smooth.rs`
(`Smooth`) and draws the car (its headlight beam included), camera and wheels at `alpha` between them (`blend_pose`: slerp for rotation,
lerp for position; a jump over `SNAP_JUMP_M`, a turn over `SNAP_TURN_RAD`, a gap of more than `MAX_TICKS_PER_FRAME` steps or a free camera / `--eye`
draws the new state with no blend). A frame that ran several steps, as every other one does at 40 fps, blends at the same
moment inside its last step (`Smooth::share`), so the car stays one step behind at any frame rate. The cockpit moves with the blended camera and its steering wheel turns with the blended steering angle (`crates/app/tests/cockpit_wheel.rs`). The H view's hull and force arrows are built at the last step's pose, then `smooth::carry` moves them to the drawn one (`crates/app/tests/debug_shapes.rs`). Cost: the picture is one step (16.7 ms) behind the physics. Ghosts, other players, felled trees, particles and
the crowd are not blended. The replay benchmark and screenshots leave `alpha` at 1.0, so they draw exactly as before.

Frame pacing: under vsync the frame times the CPU measures repeat in uneven groups (15.7, 15.7, 19 ms) while the display
shows frames at an even refresh interval, so stepping by the raw time made the car jump about 15 % further every third
frame. `game_loop::Pacer` (`PACE_WINDOW` frames, restarted by a stall over `PACE_RESET_S`) averages the frame time inside
`Clock::advance`, so every split-screen player's game and the replay benchmark are paced alike; the average adds up to real time, so the sim does not drift. The FFB and HUD still use the raw time.
