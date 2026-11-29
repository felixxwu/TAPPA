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
- Wired in `crates/app/src/viewer.rs`: `load` reads `textures/sky_field.png` and `car.tscn.tapn` (`load_car`: the body node is the `...Body` top-level node whose name holds the path's car id, so `beast` -> `TheBeastBody`; textures are fetched in a first pass, then `from_scene` runs again), `World::new` calls `set_sky`, `set_car` and `set_post` (dither grid from the path's `virtual_resolution`, `Grade::default()`), and `World::pose_car` sets `car_mut().pose` and the `Shadow::under` quad (ground from the bake height, footprint from the car parts' extents) each tick. The render size is the path's logical size (618x400) or `--size`, not recomputed from a window. Light is `Light::default()`. Check: `tools/viewer_compare.sh`.
- Known differences from Godot at the compare ticks: the Godot capture shows a different car (its saved `level_car_id`, a Charger) and an overcast panorama where the viewer draws `sky_field.png` blue sky (Godot's weather picks the panorama; the viewer always uses the default one); the viewer's ground cover is paler.
- Compare: `tools/viewer_compare.sh` now feeds Godot all 15 camera floats and the car pose from `camera_path.tapn` (`CAP_CAMERA`, `CAP_TICKS` in `tools/level_view_capture.gd`), HUD, dialogue and spectators hidden.
