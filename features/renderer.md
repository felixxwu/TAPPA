# Renderer (`crates/render`)

The wgpu renderer: a GPU-culled, batched core for the level (terrain, ground cover, trees,
buildings), plus separate passes for the sky, props and crowds, the car, driving effects, the
post-process and the UI. `crates/app/src/viewer.rs` feeds it from the game each frame.

**Tests:** `crates/render/tests/renderer.rs` (on a GPU: per-batch counts equal
`cull_cpu` at several cameras, GL counts too, `the_rear_mirror_draws_a_second_view_and_insets_it_top_centre`; slot pool and stream budget run everywhere),
`tests/wgsl_valid.rs` (naga validates every `.wgsl`, both variants, and translates the GL ones
to GLSL ES 3.00), `tests/gl.rs`, `tests/probe.rs`, `tests/colour_space.rs`, `tests/ui_pass.rs`
(needs a GPU), and `#[cfg(test)]`
modules in `car.rs`, `post.rs`, `props.rs`, `emitters.rs`, `mirror.rs`.

## Core: batches, culling, streaming

| File | Role |
|---|---|
| `src/batches.rs` | `Assets` (meshes with LOD index lists, terrain levels, textures) and `Batches::build`: one batch per mesh LOD / terrain level, merged vertex and index data, the indirect-args template; it rejects a mesh whose LOD or coarse index, or a terrain level's index, points past its vertices. `mesh_id(mesh)` / `terrain_id(level)` give the `Instance::mesh_id` to use. |
| `src/buffers.rs` | Long-lived buffers (camera, instances, visible list, indirect args, per-batch base uniform, static vertices, indices) and one terrain storage buffer plus `SlotPool` per terrain level. Each batch gets a run of the visible list sized by `Batches::visible_bases`: the whole instance capacity unless `Assets::instance_limits` (or a terrain level's slot count) bounds it, so one-off meshes don't reserve 262k slots; a limit below what is really placed would overrun the next batch. `cull.wgsl` reads the run starts from binding 4. Errors if instances or the visible list exceed the 128 MiB binding limit. |
| `src/stream.rs` | `InstanceChange` (`Set`, `Clear`, `TerrainVertices`) and `Stream`: a FIFO released per frame under a byte budget (the first item always goes). Push a chunk's `TerrainVertices` before the `Set` that shows it. |
| `src/frame.rs` | `Renderer::new` / `with_config`: builds the pipelines and warms each with one offscreen draw. `frame(&Camera, &[InstanceChange], &mut Encoder)`: uploads, cull dispatch, optional rear-view mirror pass, main pass, post, mirror inset composite. `set_mirror(&mut self, Option<Camera>, mirror::Config)` arms/disarms the second view. `read_counts()` / `poll_stats()` read visible-per-batch back. |
| `src/mirror.rs`, `shaders/mirror.wgsl` | Rear-view mirror second camera pass support: `Config` (inset fractions/camera geometry from `mirror_*` config keys), `inset` rect/`Pass` target + top-centre composite quad. The mirror scene pass runs in its own command buffer before the main pass so both cameras can reuse the same uploaded buffers. |
| `src/cull.rs`, `shaders/cull.wgsl` | Frustum + draw-distance test per instance, LOD pick, `atomicAdd` into the batch's args. `cull_cpu` is its exact CPU twin; `batch_of` is the shared test. |
| `src/texture.rs` | `upload_rgba8`: an assets `Texture` (with mips if the byte count matches) to `Rgba8Unorm`. It, `material.rs` `write_layer` (per mip level or layer) and the prop vertex upload submit the queue after writing: without it Chrome piles every boot upload into staging memory it then keeps (223 MB vs 135 MB on a Pixel 8). |
| `src/material.rs`, `src/params.rs` | `Materials` (group 2): the params table, seven 2D slots, the tree-sheet array (only the current season's sheets, rewritten by `World::show_season` in `crates/app/src/viewer.rs` when snow toggles), one sampler. `params::table` / `set_time` / `set_weather` fill the vec4 table the level shaders read. |
| `src/stats.rs` | The numbers behind the P overlay. |

Rules: `Instance::mesh_id` low 24 bits = finest-LOD batch, high 8 bits = number of coarser
batches after it, stepped every `lod_range` metres (`lod_range <= 0`: no LOD);
`draw_distance <= 0` = unused record (`Clear` writes zeros). Every args record has
`firstInstance = 0`; the vertex shader reads `visible[batch_base + instance_index]` with
`batch_base` a dynamic-offset uniform (256 B stride). Camera `info.x/y/z` are overwritten by
the renderer (capacity, batch count, height of the target being drawn).

Level shaders: `terrain.wgsl` (4-layer splat, road frame, snow, ground AO), `cover.wgsl`
(ground-cover tufts, sway, near/far via `custom`; grass standing inside a car, see below), `tree.wgsl` (star-card trees, tint and sheet
scale from the params table, distance fade; [trees.md](trees.md)), `prop.wgsl` (buildings and
other atlas meshes), `mesh.wgsl` (plain normal-shaded meshes).

**Grass and cars.** Grass under a car would stand up through an open truck bed or a bonnet. So `cover.wgsl`
drops every tuft vertex inside a car's body box to the ground. The box is the one that keeps dust out
(`BodyBox` in `src/car.rs`, from the wheel tops up; [dust-puffs.md](dust-puffs.md)), so it fits every car
model, ghosts and other players included. `Renderer::upload_scene` passes the four nearest the camera. It adds no
draws. Bushes (`tree.wgsl`) are not cut. Test: `grass_under_a_car_stays_below_its_body_whichever_car_it_is`
in `tests/renderer.rs`.

## Frame order and conventions

`Renderer::frame` draws, in one main pass: sky, the culled batches, props and crowds, world
labels, the car, the driving effects, ghost and other players' cars, the blended effects nearer than
the nearest of those (`Effects::split_blend_at_ghost`), the cockpit, the lamp
flares, the debug view; then `Post::run`. Effects leave no depth, so anything solid drawn after
them would paint over them.

- **Depth is reversed everywhere** (`frame.rs` `DEPTH`): the projection has near and far
  swapped (`viewer.rs` `camera_at`, `preview.rs`), depth clears to 0 and pipelines compare
  `Greater` / `GreaterEqual`. A normal float depth buffer z-fought the 2 cm building decals
  beyond ~60 m. Any new pipeline or pass must use the same convention.
- **Rear-view mirror** (`mirror.rs`): `Renderer::frame` renders the reference scene a second time into its
  own colour/depth target from the rear camera, then composites the mirror texture top-centre over
  `color_view` after post; the main pass is unchanged. The mirror pass omits the cockpit and debug draws,
  shares all instance/terrain/car/effect buffers, picks levels of detail for its own
  height (`Camera::px_per_m`), and is counted as the P overlay "mirror" row (its
  draws are the duplicate scene draws plus the composite). See [camera.md](camera.md) › Rear-view mirror.
- **No shader decodes or encodes sRGB**: the whole pipeline works in gamma space (textures,
  constants, vertex colour and fog used as they are; targets `Rgba8Unorm`, surface
  non-sRGB). The one exception is fence vertex colour in `props.wgsl` (kinds 0 and 1).
  `tests/colour_space.rs` pins the rule.
- Fog is `pow(d / end, curve) × density` with density 1.0 (`params.rs`); weather shortens the
  fog end instead ([weather.md](weather.md)).

## GL path (WebGL2 fallback)

When WebGPU gives no adapter the web build runs on wgpu's `webgl` backend, which has no
compute shaders, storage buffers or indirect draws. `Gpu::gl` (`gpu.rs`) is true on the GL
backend, or on any backend when `TAPPA_GL=1` (to check the path on Metal or Vulkan, where it
renders the same). `WGPU_BACKEND=gl` picks desktop OpenGL natively. On wasm `Gpu::create` uses
`new_instance_with_webgpu_detection` over `BROWSER_WEBGPU | GL` (a canvas holds one context
type, so the choice is made before the surface exists) and on GL asks for
`Limits::downlevel_webgl2_defaults()`. Some WebGL2 devices (Firefox on Steam Deck) require
every uniform to be a multiple of 16 bytes, hence the padded `Batch` struct. Rust panics are
printed to the browser console (`app/src/web.rs` `start`).

- Culling: `gl::Culled::run` tests on the CPU with `cull::batch_of` and packs each batch's
  visible instances into one run of `Buffers::gl_instances`, written once a frame. Draw records
  stay on the CPU (`Renderer::words`, which `read_counts` and the stats read).
- Drawing: one `draw_indexed` per batch with the batch's run bound as an instance-step vertex
  buffer, so draws per batch match the indirect path. WebGL2 has no base vertex or first
  instance, so `Batches::build(assets, true)` bakes each mesh's first vertex into its indices.
- Shaders: one WGSL file each; lines between `//#if storage` / `//#else` / `//#endif` pick the
  storage-buffer or GL variant (`gl::variant`, `gl::level_source`, which also prepends
  `headlight.wgsl` and, for GL, `gl_in.wgsl`). In GL terrain chunk vertices live in an
  `Rgba32Float` texture (`gl::terrain_texture`, `TERRAIN_TEX_W` wide, `gl::write_texels`)
  read with `textureLoad`. `tree.wgsl` cannot call `textureNumLevels` on GL, so it uses
  `SHEET_LEVELS`.
- Not available there: the cull compute pass and `Probe`. GL clip depth is -1..1, so
  reversed-Z keeps less precision; far decals may z-fight.

The native render doesn't prove the web build works: browsers reject some shaders native
accepts (e.g. `textureSample` inside a per-pixel branch).

## Terrain in the batches

Every chunk of a terrain level shares one index list, so holes are not cut: in a mid or far
chunk partly under near tiles, vertices whose cells are all covered (`viewer/instances.rs`
`covered_vertices`, from `Streamer::holes`) collapse to one point 30 m below the chunk, so the
triangles between them shade nothing; a chunk wholly under near tiles is not drawn. Horizon
blocks (level 3) sink the same way where mid or far chunks cover them (`sunk_vertices`, from
`Streamer::horizon_cut`) and carry an extra cull radius (`terrain_reach`). Levels draw nearest
first, with a small per-level drop (`TERRAIN_DROP_M`), so coarse ground under near tiles fails
the depth test before shading. The hole and cut hashes are in the live-set key
(`ground_key`), so a recut chunk re-uploads. Streaming itself: [level-streamer.md](level-streamer.md).

`crates/app/src/stream.rs` `Live` maps keys to instance slots up to
`Renderer::instance_capacity`; when full it admits ground first, then buildings, trees and
tufts last, and counts the rest in `dropped`.

## Sky, post-process and presenting

- `sky.rs` (`Sky`, `sky.wgsl`): an equirect panorama drawn first at the far depth; the view
  direction comes from `ray_matrix` (rotation and projection only, f64), so a camera far from
  the origin does not jitter the sky. `set_sky`, `set_night_sky`, `set_sky_look(night_mix, fog)`. The pipeline alpha-blends: the day panorama is drawn opaque and the night panorama over it with `night_mix` (0..1, `Look::night_sky`) as its alpha, so day and night crossfade over the weather fade; the second sky draw only happens while the mix is between 0 and 1 (the P overlay "sky" entry counts 1 or 2 draws).
- `post.rs` (`Post`, `Grade`, `ps1_post_process.wgsl`): the scene renders into `Post::view()`,
  then motion blur ([rendering.md](rendering.md), "Motion blur"; it also reads the scene's depth), grade (desaturate, contrast, split-tone, vignette) and a 4×4 dither plus 5-bit quantise
  on the `virtual_resolution` grid. `Grade::default()` equals the authored config
  (`default_grade_is_the_authored_config`). `Renderer::set_post`.
- The frame is `render_height` tall and as wide as the window's stretch allows
  (`viewer.rs` `World::fit_window` → `Renderer::resize`, `Present::set_source`);
  `present.rs` / `blit.wgsl` scale it to the window nearest-neighbour; with bloom on, `bloom.rs` /
  `bloom.wgsl` do that step and add the glow ([rendering.md](rendering.md), "Bloom").
- The surface's present mode and frame latency come from `present_mode` / `present_frame_latency` in `config/game.toml` (`render::present::Mode`, read once; a mode the display lacks falls back to Fifo). A stall in the `--spikes` "acquire" figure is the window waiting for a swap-chain image; `mailbox` avoids that wait, but wgpu offers only `fifo` and `immediate` on macOS. `present_frame_latency` is 2 because at 1 a Mac has no spare image: any small compositor delay (such as a menu bar redraw) stalled the game for 25-40 ms, though it draws a frame in about 4 ms.
- `Renderer::draw_over(enc, |pass| ..)` opens a pass over the finished frame for the UI.
  `target.rs` `TextureTarget` is an offscreen colour texture (map, minimap).

## Car

`car.rs` (`Car`, `CarSource::from_scene`, `Shadow::drape`, `ps1_models_lit.wgsl`,
`car_shadow.wgsl`): per-vertex Gouraud body and wheels, parts merged by (texture, colour,
wheel) for few draws. Each wheel is baked around its hub, sized and placed by a `WheelSpec`
(track, wheelbase, radius, widths, hub drop; `viewer/load.rs` `wheel_spec`) and drawn through a
per-part matrix (`Car::wheels`, posed by `World::pose_wheels` from
`game::car_visual::wheel_poses`). The shadow is a blended SDF quad laid as an 8×16 grid over
the drawn ground (`Shadow::drape`), so a crowned road doesn't crop it and a bank doesn't lift
it through the body. `cockpit.rs` builds the cockpit camera's interior. Ghost and other
players' cars are more `Car`s (`set_ghost`, `set_player_ghost`). `viewer/load.rs` `load_car` picks
the body node from `car.tscn.tapn`.

Lamps and the headlight cone: [car-lamps.md](car-lamps.md). The light the headlights cast is
`headlight.wgsl`, prepended to the level, prop and car shaders and added to each surface's
light before fog (`Car::headlights`, `Materials::set_headlights`), so it costs no draw.

## Driving effects

`emitters.rs` is GPU-free: `Dust`, `Marks`, `WheelDebris`, `EngineSmoke`, `Flames` +
`flame_frame`, each reading `Params` (from `config/game.toml`) and drawing seeded random numbers
from `gdcompat::streams::make_stream`. They take `WheelIn` (hub, contact velocity, tread
direction, omega, grip usage, force, driven, front, surface) and `CarIn` (pose, velocity,
misfire and limiter counts, nitrous). `effects.rs` `Effects::tick` runs them and rebuilds two
vertex lists: opaque (dust blobs, debris, with a Bayer dither on age) and premultiplied blend
(marks, rain / snow / sand, smoke, flames). Two draws in all, three while a ghost or another player's car is in view: these cars
are see-through but write depth, so blended effects behind the nearest one are drawn before it and those
in front after it. `viewer/effects.rs`
`game_effect_inputs` / `run_game_effects` feed them from the car. Wet roads (`Params::wet`) are on while the shown weather is `storm`. Weather particles
(`Weather::spawn`) are a hashed, wrapping field in the blended draw. Pages:
[dust-puffs.md](dust-puffs.md), [tire-marks.md](tire-marks.md), [wheel-dust.md](wheel-dust.md),
[engine-smoke.md](engine-smoke.md), [exhaust-flames.md](exhaust-flames.md).

Weather looks (`game::world_systems::weather::Look`: fog, sky, world light, sway) reach the
renderer through `viewer/effects.rs` `apply_weather`.

## Props and crowds

The CPU side of props (`PropVertex`, `PropMesh`, `Surface`, `fences`, `FenceLine`, `LogPile`, `Bush`, leaf and net
pixels) lives in the wgpu-free `crates/props`, shared with the labs. `props.rs` + `props.wgsl`
draw fences and hedges (merged per 250 m), netting, roadside log piles, the sat-nav route arrow and finish beam, the
racing line, tapes and coins, and the crowds. One pipeline, world-space vertices plus a
per-instance 3×4; each mesh carries a bounding sphere and `range_end`, culled on the CPU in
`Props::upload`. The viewer builds the `PropsSource` in `viewer/load.rs` `load_car_as` and `build_props`.

Crowds: `PropsSource::crowd` holds the 40 spectator figures (`viewer/load.rs` `spectator_meshes`,
from the spectator entries of the buildings bin; normals loaded, colours darkened toward the feet); each is one instanced `Surface::Crowd`
draw (up to `CROWD_CAPACITY` people per model), its rows set each frame by
`Renderer::set_crowd` (`viewer.rs` `crowd_rows`). See [spectators.md](spectators.md).

## Draw-call budget

Web is draw-call bound: each draw costs main-thread time and WebGL issues them only from the main
thread, so draw count, not game logic, sets the web frame rate. In November 2026 the Hafren replay hit
3,100 draws and 70 ms frames from parts that each looked harmless (shops of 300 meshes, a 3-mesh
sat-nav beam, one batch per crowd group). So: merge static parts into one mesh with one material
(vertex colours for colour, the shared atlas for textures); draw repeats as instances of one batch; give
far things a draw distance; turn shadows off for anything flat, floating, tiny or self-shadowing. Never
ship a draw-per-instance or mesh-per-part design for something that repeats. Check peak-draw changes
with the web replay benchmark ([benchmark.md](benchmark.md)).

## Level of detail

A level is used once its error covers under a pixel (`props::level_for`, `Camera::px_per_m`,
`crates/props/src/lod.rs`). Every world object has levels except cars, which are exempt.
Generated objects get their levels from the same
generator, with the same seed so silhouette and colours match.

Switch distances come from maths. At vertical FOV `f`, a 720 px tall frame and distance `d`, something
`s` metres big covers `s × 360 / (d × tan(f/2))` px; at 65° that is `565 × s / d`. A mesh level whose
largest error against full detail is `e` metres (the biggest part dropped or surface moved) may be used
once `d ≥ 565 × e`: 5 cm → 28 m, 25 cm → 141 m, 1 m → 565 m. Image LOD for trees is in
[trees.md](trees.md), "Sheet swapping by distance".

No level adds a draw call:
- Buildings, shops, start lines: `MeshSource::coarse` index ranges share the mesh's batch;
  `Renderer::set_places` says where each stands and the frame rewrites that batch's index range
  (`rewrite_mesh`). Levels drop parts thinner than `PART_ERRORS_M` (`big_parts`).
- `PropMesh::lods` is a list of `(error in metres against full detail, triangles)`, finest first.
- Fences and hedges: one far level without posts and with a coarser hedge
  (`FENCE_COARSE_ERROR_M` is the size of the dropped hedge bulges and posts).
- Log piles: levels from `LogPile::mesh`'s `detail` (`LOG_DETAIL`: fewer sides and segments; each
  level's error is the flat side's sag plus the lost bow along the log).
- Spectators: `big_parts` levels; a model's one draw follows its nearest person.
- None: cars (exempt), grass tufts (bushes have a far mesh); trees and
  terrain have their own schemes.

## UI pass

`ui.rs` + `ui.wgsl`: `UiPass::prepare(.., &[ui::Quad], logical_size)` and `draw` inside
`Renderer::draw_over`. The whole UI is one instanced 4-vertex-strip draw: solid quads, glyph
quads from the Jersey 10 atlas (18 and 36 px rows, then card icons; 512 wide), the minimap
image (`UiPass::set_image`, drawn 1:1 by `DrawList::image`), the car preview strip
(`preview.rs`) and the ticket photo sheet (`UiPass::set_photos`, `DrawList::photo`).

## Ticket photos

`Renderer::take_photo` (`photos.rs`) asks for one extra scene pass on the next frame, from a given camera, into one cell of a 5×2 texture that keeps the others. The player's car is drawn even when the view hides it. It costs a whole scene's draws for that one frame (P overlay row "ticket photo"). Who asks and when: [rally-runs.md](rally-runs.md), "Speed cameras on the road".

## Checking a render

`viewer --game-shot=<tick> [--eye=ex,ez,tx,tz,h,fov[,ty]] [--ui=hud|pause|loading|ready|tickets] --out=dir`
(a seventh `--eye` value aims at height `ty` and leaves the replayed car where it is; without it the
car is parked behind the camera for crowd shots; `--ui=ready` and `--ui=tickets` draw those screens over the frame), `--state=<state.json>`, and
`--game-shot=0 --drive=lock_brake --cam=side|front|rear|three_quarter|cockpit|bonnet [--car=<id>]`
render to PNG ([debug-tools.md](debug-tools.md)). A mistyped number in `--game-shot`, `--eye` or
`--wheel-rig` (`viewer::number_list`), `--size`, `--ticks`, `--frames` or `--pads` (`crates/app/src/args.rs`) is an error. The web replay benchmark
([benchmark.md](benchmark.md)) measures draw calls and frame time.
