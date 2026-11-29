# Rust renderer core (`crates/render`)

GPU-driven wgpu renderer core (Phase 3, WP9): buffers, culling, batches, streaming uploads. The per-shader pipelines (terrain, trees, props, car, sky, post) land on top of it in WP10-12. Design: `todo/2026-11-27-rust-native-migration.md` "Renderer".

| File | Role |
|---|---|
| `src/batches.rs` | `Assets` (meshes with LOD index lists, terrain levels, textures) and `Batches::build`: one batch per mesh LOD / terrain level, merged vertex+index data, the indirect-args template. `mesh_id(mesh)` / `terrain_id(level)` give the `Instance::mesh_id` to use. |
| `src/buffers.rs` | Long-lived buffers (camera, instances, visible list, indirect args, per-batch base uniform, static vertices, indices) and one terrain storage buffer plus `SlotPool` per level. Errors if instances x batches exceed the 128 MiB binding limit. |
| `src/stream.rs` | `InstanceChange` (`Set`, `Clear`, `TerrainVertices`) and `Stream`: a FIFO released per frame under a byte budget (first item always goes). Push a chunk's `TerrainVertices` before the `Set` that shows it. |
| `src/frame.rs` | `Renderer::new(device, queue, &Assets)` / `with_config`: builds pipelines, warms each with one offscreen draw. `frame(&Camera, &[InstanceChange], &mut Encoder)`: uploads, cull dispatch, main pass into `renderer.color`. `read_counts()` reads visible-per-batch back. |
| `src/texture.rs` | `upload_rgba8`: assets `Texture` pixels (with mips if the byte count matches) to `Rgba8Unorm`. Block formats come later. |
| `shaders/cull.wgsl` | Frustum + draw-distance test per instance, LOD pick, `atomicAdd` into the batch's args; `cull_cpu` (`src/cull.rs`) is its exact twin. |
| `shaders/mesh.wgsl` | Placeholder vertex-pulling mesh shader (normal shading) so the pipeline path is exercised; replaced by the real ones. |

Rules baked in: `Instance::mesh_id` low 24 bits = finest-LOD batch, high 8 bits = number of coarser batches after it, stepped every `lod_range` metres (`lod_range <= 0`: no LOD); `draw_distance <= 0` = unused record (`Clear` writes zeros). Every args record has `firstInstance = 0`; the vertex shader reads `visible[batch_base + instance_index]` with `batch_base` a dynamic-offset uniform (256 B stride). Terrain batches are counted by the cull but not drawn yet (WP10). Camera `info.x/info.y` are overwritten by the renderer (capacity, batch count).

Tests: `crates/render/tests/renderer.rs` (`TAPPA_GPU=1`: GPU per-batch counts == `cull_cpu` at 5 cameras; slot pool and stream budget run everywhere), `tests/wgsl_valid.rs` (naga validates every `.wgsl`), `tests/probe.rs`.


## Pipelines and the viewer (WP10, WP11, WP13)

| File | Role |
|---|---|
| `shaders/terrain.wgsl`, `cover.wgsl`, `tree.wgsl`, `prop.wgsl`, `blit.wgsl` | Terrain (4-layer splat, road frame, snow), ground-cover tufts (sway, near/far via `custom`), star-card trees (tint and sheet scale from the params table, distance fade), merged-atlas props (buildings), the present blit. |
| `src/material.rs` | `Materials` (group 2): params uniform, six 2D slots, tree-sheet array, nearest sampler. |
| `src/params.rs` | `Look` -> `table(&Look)` and `set_time`: the 32-vec4 uniform the shaders read. |
| `src/present.rs` | `configure` and `Present`: copies `color_view()` to a surface. |
| `crates/app/src/viewer.rs` | `load`, `assemble` (neutral files -> `Assets`), `World::draw_tick` (camera path tick -> live set of the nearest geometry sample -> `Renderer::frame`), `replay`. |
| `crates/app/src/stream.rs` | `Live`: keys -> instances, terrain slot allocation, drops counted in `dropped`. |
| `crates/app/src/perf.rs`, `shot.rs` | Report writer, PNG encoder. |

Known gaps against Godot: terrain hole cuts are replaced by a per-level y-drop (`TERRAIN_DROP_M`) and FAR chunks under a MID chunk are skipped; HORIZON is not drawn; AO and headlight terms are skipped; one draw per building (culling is centre-based); instances beyond the 262144 cap are dropped.

## render (WP12a: sky, post-process, car)

- `crates/render/src/sky.rs` (`Sky`, shader `sky.wgsl`): equirect panorama drawn first in the main pass at depth 1, rebuilt from the inverse view-projection each frame. `Renderer::set_sky(&Texture)`.
- `crates/render/src/post.rs` (`Post`, `Grade`, `ps1_post_process.wgsl`): the scene renders into `Post::view()`, then grade (desaturate, contrast, split-tone, vignette) and a 4x4 dither plus 5-bit quantise on the `virtual_resolution` grid write the final colour. `logical_size(window, stretch, design_height)` is Godot's DisplayStretch maths (1920x1080 at 1.15 gives 618x400); the renderer draws at that logical size and `Present`/`blit.wgsl` scales to any window size nearest-neighbour. `Renderer::set_post`.
- `crates/render/src/car.rs` (`Car`, `CarSource::from_scene`, `Shadow::under`, `ps1_models_lit.wgsl`, `car_shadow.wgsl`): per-vertex Gouraud body and wheels (wheel caps picked by local normal y), parts merged by (texture, colour, wheel) for few draw calls, plus a blended SDF shadow quad. Drawn last in the main pass. Set via `Renderer::set_car`, posed through `car_mut()` (`pose`, `light`, `shadow`, `visible`). There is no separate wheel shader: `ps1_models_lit.wgsl` serves both.
- UI and offscreen hooks: `Renderer::draw_over(enc, &mut |pass| ..)` opens a pass over the finished frame (after `Post::run`, load op `Load`) at the renderer's logical size, for the UI. `render::TextureTarget` (`target.rs`) is a colour texture with `pass(enc, clear)` and `read`, for the map and minimap; its GPU test is gated by `TAPPA_GPU=1` in `tests/renderer.rs`.
- `World::draw_game` (viewer.rs) feeds the renderer from `Game`: terrain keys from `streamer.chunks` (`ground_key` encodes level, coord and stitch mask, so a restitched tile is re-uploaded; `game_terrain` packs a `terrain::Chunk` like `pack_chunk` does a recorded one).
- Wired in `crates/app/src/viewer.rs`: `load` reads `textures/sky_field.png` and `car.tscn.tapn` (`load_car`: the body node is the `...Body` top-level node whose name holds the path's car id, so `beast` -> `TheBeastBody`; textures are fetched in a first pass, then `from_scene` runs again), `World::new` calls `set_sky`, `set_car` and `set_post` (dither grid from the path's `virtual_resolution`, `Grade::default()`), and `World::pose_car` sets `car_mut().pose` and the `Shadow::under` quad (ground from the bake height, footprint from the car parts' extents) each tick. The render size is the path's logical size (618x400) or `--size`, not recomputed from a window. Light is `Light::default()`. Check: `tools/viewer_compare.sh`.
- `crates/render/src/effects.rs` (`Effects`, `EffectsPass`, `effects.wgsl`; WP12c): dust blobs (`dust_puffs.gd`: 256-slot ring, lumpy icosahedron per puff, tumble and stretch, billows then dissolves with a 4x4 dither, hidden near the camera), tyre marks (`tire_marks.gd`: per-wheel ribbon of 20 points 0.5 m apart, black with the alpha carrying how hard the tyre works, cut when off the road, airborne or slow) and rain streaks (`rain_field.gd` look: world-fixed box around the camera; off unless `set_rain(n)`). All three are rebuilt on the CPU each frame into two vertex lists: one opaque dithered draw (dust) and one blended draw (marks, rain), so effects cost at most 2 draws. `Renderer::set_effects` / `effects_mut()`; drawn before the car. State input is `Wheel` records (`Effects::update(dt, &wheels, wet)`); `wheel_layout(&CarSource)` finds the four wheels from the wheel parts.
- Wired in `viewer.rs` (`run_effects`, `wheels_at`): wheels from the recorded car pose, velocity by differencing poses, road and tarmac weight from the nearest road-frame texel (`surface`), and a lateral-slip proxy for grip usage and a fixed gravel rut strength because the recording holds poses only. A jump to a tick (`--shot`) replays the 240 ticks before it so a still has its trail; `ROAD_SURFACE_LIFT_M` raises effects because the drawn road sits about 0.5 m above the baked height grid.
- Not ported (gaps): engine smoke, exhaust flames, off-road wheel debris (`wheel_particles.gd`), speed lines (off by default), headlight cone and car lamps, wind sway (belongs with the tree/prop shaders), snow and sandstorm weather, fog on effects. Smoke and flames need engine state the replay does not carry. Godot's capture draws no dynamic effects (only the baked ruts in the road texture), so there is nothing to compare against.
- Known differences from Godot at the compare ticks: the Godot capture shows a different car (its saved `level_car_id`, a Charger) and an overcast panorama where the viewer draws `sky_field.png` blue sky (Godot's weather picks the panorama; the viewer always uses the default one); the viewer's ground cover is paler.
- Compare: `tools/viewer_compare.sh` now feeds Godot all 15 camera floats and the car pose from `camera_path.tapn` (`CAP_CAMERA`, `CAP_TICKS` in `tools/level_view_capture.gd`), HUD, dialogue and spectators hidden.

## render (WP12b: props)

- `props.rs` + `shaders/props.wgsl` draw the hand-built props: fences and hedges (`fences`: posts and hedge ring quads merged per 250 m into `Surface::Leaf` meshes, netting per 40 m into `Surface::Net`, spans near a road left out via `clear_of_road`), roadside log piles (`log_pile`, a port of `LogPile.build` on `gdcompat::Rng`, `Surface::Bark`: sawn-end rings, dark foot) and teleport/shop obelisks (`Beacons`, one instanced draw per colour, spun and bobbed in `Props::upload` from the clock in `params` P[3].w).
- One pipeline, four surface bind groups (leaf noise / white / white / net texture with CPU-built mips), world-space vertices plus a per-instance 3x4. Each mesh carries a bounding sphere and `range_end`; `Props::upload` culls on those on the CPU. Wired as `Renderer::set_props(&PropsSource)`; `set_params` forwards fog and world light. The viewer builds the source in `viewer.rs` `load_props` from `hafren_5km.json` (needs `level::Bake` for height and road queries).
- Gaps: no water (the Godot level has none), no Godot-vs-Rust shot comparison yet (`viewer_compare.sh` needs xvfb, Linux only), no beacon icon quads, shadows are not cast by props, and the bark ring/grain pattern is an approximation of `log_pile.gdshader`.

## render (WP13: UI pass)

- `ui.rs` + `shaders/ui.wgsl`: `UiPass::new(device, queue, format, atlas w/h, coverage)` then per frame `prepare(.., &[ui::Quad], logical_size)` and `draw(&mut RenderPass)` inside `Renderer::draw_over` (after `Post`, at logical size). The whole UI is one instanced 4-vertex-strip draw: solid quads (`uv.x < 0`) and glyph quads that read the 18 px Jersey 10 atlas (R8 coverage, `textureLoad`, nearest) scaled by whole multiples. `tests/ui_pass.rs` is gated on `TAPPA_GPU=1`.
