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
