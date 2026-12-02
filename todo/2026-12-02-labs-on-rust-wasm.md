# Labs on Rust WASM: one copy of each level algorithm

**Status (2026-12-02):** all four phases are implemented; nothing is committed. Every Hafren building, shop, start
line and spectator matches the old JS output within one rounding step.

**Remaining**
- Open the editor and the ground cover, building, shop, start line and spectator labs and `npc_portrait.html` in a
  browser; drag a node in the editor.
- `bake --compare` of a fresh `hafren_5km` bake (running when this was written).
- `tests/headless/lab_parity.js` (Godot) reads JS that is now deleted.
- The road-height differences from the old editor are ties (a point equally far from two junctions, or exactly on a
  patch edge) that f32 and f64 break differently; nothing to fix.

**Goal:** the level editor and the ground cover lab call the game's own Rust code for geometry and ground
maths, so each algorithm is written once. The HTML/JS stays as the editing interface, and three.js stays as
the preview renderer.

**Depends on:** nothing. Phase 1 stands alone; phases 2 and 3 reuse its WASM crate.

## What is duplicated today

| Algorithm | JS copy | Rust copy (the one to keep) |
|---|---|---|
| Road curves, smoothing | `tools/level_editor_lab.html` `tangent`, `roadSamples`, `rebuildRoads` | `crates/bake/src/ground.rs` `tangent`, `Ground::build` |
| Junctions | `junctions`, the junction part of `rebuildRoads` | `find_junctions`, `Ground::junction_levels` |
| Hairpin flattening | `flattenBends` | `Samples::flatten_bends` |
| Gravel patch levels | `patchAt`, the patch part of `rebuildRoads` | `Ground::level_patches`, `level::Roads::patch_at` |
| Ground height | `natural`, `rebuildGrid` | `Terrain::natural`, `Ground::ground` |
| Nearest road | `nearestRoad` | `level::Roads::nearest` |
| Polygon distance | `polygonDistance` | `level::polygon_distance` |
| Constants | `ROAD_FLAT_M`, `FALLOFF`, `JUNC_BLEND_M`, `PATCH_*`, `BEND_*` | `FLAT_MARGIN` (from `config/game.toml` `level_road_flat_margin`) and the constants at the top of `ground.rs` |
| Grass and bush tufts | `tools/groundcover_tufts.js` `buildTuft` and its `add*` functions | `crates/terrain/src/placement.rs` `build_tuft`, `build_far_bush` |
| Fences and hedges | `rebuild3DFences`, `spaced`, `fenceHash` | `crates/render/src/props.rs` `fences` |
| Log piles | `rebuild3DLogPiles` | `crates/render/src/props.rs` `log_pile` |

**Single JS copy, moved to Rust in phase 4:** `tools/buildings.js`, `shops.js`, `start_lines.js`, `spectators.js`
(shared by labs and Node bake scripts; the game loads their baked output). **Out of scope:** `tree_lab.html`
(exports star-card images) and `cargo_lab.html` (layouts already shared in `models/car_cargo.json`).

**Not solved by this spec:** shaders. The editor's `GRAVEL_GLSL` and the game's `terrain.wgsl` stay separate
unless the preview is drawn by `crates/render` on a wgpu canvas, which is a much bigger job.

## Phase 1: the level editor's ground

1. **Make the ground code callable.** `crates/bake` has only a binary today. Add a `lib.rs` that exports
   `ground`, and use it from `main.rs`. `ground.rs` uses `level`, `config` and `serde_json` and does no file
   access. Keep `FLAT_MARGIN` and `key.rs` as they are: a pure move must not change the bake key or bytes.
2. **Add `crates/labs`**, a `cdylib` with `wasm-bindgen = "=0.2.104"` (the pinned version). It needs no
   threads, so no nightly, no `build-std` and no COOP/COEP headers. It does need
   `rustup target add wasm32-unknown-unknown --toolchain 1.91.0` (not installed on 2026-12-02).
3. **API:** one object, `LabGround`, built from road chains, patches, the height grid and the square's size.
   - `samples()`: arrays of x, z, half-width, height, tarmac, chain and segment. `level::Roads` has the first
     six as `sx, sz, sw, sh, st, sc`. Segment (`seg`, used to insert a node by clicking a road) is missing
     and must be added to what `Ground::build` records, or worked out in the lab crate.
   - `junctions()` and `patch_heights()`: private fields `junctions` and `patch_h` of `Ground` today.
     Export accessors. `level_patches` fills `patch_h`.
   - `grid(x0, z0, cell, n)`: fills `heights` and `roadD` for a `(n+1)²` window in one call, as `rebuildGrid`
     does. Never call across the WASM boundary per vertex.
   - `natural(x, z)`: JS callers use it alone (biome from height, 2D shading, heights outside the window).
4. **Replace the JS.** `rebuildRoads` becomes one rebuild call plus building `samples`, `juncs`, `patchH` and
   `roadPath` in the shape the rest of the page reads; `rebuildGrid` becomes one `grid` call. Then delete the
   JS copies listed above. `randomLevel`/`scatter` call `roadSamples` on roads that are not the open level,
   so they need a samples-only call.
5. **Docs:** update `features/level-editor.md`, `features/rust-game.md` and `features/README.md`.

### Differences to settle while porting

- **Levels with no height grid.** The editor uses seeded noise (`fbm`, `relief`); Rust's `Terrain::natural`
  returns 0. Proposed: keep the noise in JS and pass it in as a height grid. It is editor-only.
- **Precision.** JS uses f64; Rust keeps samples in f32. The editor moves to match the game.
- **Road reach.** Rust's `Roads` finds roads only within its bucket reach (`FALLOFF + 14` m), as the editor's
  grid does, but `nearestRoad` searches everywhere. Callers that need that (placing spectators, splitting a
  road) must keep an unlimited search: `Roads::nearest_sample` or the existing JS loop over `samples`.
- **Trees and cover** are placed by `heightAt` over the window grid; that stays in JS.

### Done when

- The bake of `hafren_5km` is byte-identical to the one before the move (`bake --compare`), key unchanged.
- A Rust test builds a small made-up level (two roads meeting, a hairpin, one patch) and checks that the lab
  grid equals `Ground::ground` at the same points.
- Dragging a node in the editor on `hafren_5km` feels the same or better. Measure `rebuildRoads` +
  `rebuildGrid` before and after; that measurement is the go/no-go for phases 2 and 3.

## Phase 2: ground cover tufts

- Export `build_tuft` and `build_far_bush` from `crates/labs`; return positions, colours, normals, uv and
  indices. Replace `buildTuft` in `groundcover_lab.html` and the editor's `tuftKit`.
- The presets (`PRESETS`, `PRESET_BASE`) and `tuftMaterial` (three.js) stay in JS.
- Differences: the JS uses `mulberry32` and Rust uses `gdcompat::Rng`, so a seed's tuft will look different
  from today's lab and match the game instead. The JS has a `leaf` attribute and an `upNormals` option;
  Rust marks leafy triangles by negative `uv.x` and has no `upNormals`. The material must read the uv, and
  the checkbox either goes or is applied to the normals in JS.

## Phase 3: fences, hedges and log piles

- `fences` and `log_pile` are plain CPU code but sit in `crates/render/src/props.rs` beside wgpu. Move them,
  with `PropVertex` and the shared helpers, to a module or small crate without wgpu, so the lab crate doesn't
  pull in the renderer. No change to what they draw.
- Add a lab call that returns positions, colours and uvs per surface (solid, net) for the window, taking the
  height and road-clearance answers from `LabGround`. The leaf and net images (`leaf_pixels`, `net_pixels`)
  can be exported too, which removes `leafTex` and `nettingTex`.
- The editor's log piles skip the game's random jitter today; they will gain it.

## Phase 4: buildings, shops, start lines and spectators

- Port the generators to a new pure crate `crates/models` (no wgpu, no file access): one module each.
- Replace the Node bakes `tools/bake_buildings.js` and `tools/bake_spectators.js` with Rust ones that write the
  same files (`<level>.buildings.bin`, `tools/levels/buildings_atlas.png`, the spectator model). Same seed must
  give the same model: compare old and new output before deleting the JS.
- The labs and the editor draw the models through `crates/labs`. Canvas-drawn sign text stays in JS, since the
  bake doesn't include it.

## Build and serving

- `tools/build_labs.sh`: `cargo build -p labs --lib --release --target wasm32-unknown-unknown`, then
  `wasm-bindgen`, into `build/labs` (git-ignored).
- The labs aren't in `tools/deploy_pages.sh`, so CI and the shipped game don't change.

## Decided (recommended defaults, 2026-12-02)

1. The WASM is inlined as base64 in `build/labs/labs.js`, so a lab opens straight from disk.
2. `tools/build_labs.sh` is run by hand; a page shows a clear error when `labs.js` is missing.
