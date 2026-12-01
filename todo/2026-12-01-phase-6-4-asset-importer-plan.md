# Phase 6.4 — A Rust asset importer: implementation plan

**Depends on:** Phase 2 (done 2026-11-30: `tools/neutral_check.sh` gives identical Godot and Rust manifests) and
Phase 5's exit (done). It must land before 6.6 (switch over and delete Godot), which deletes the thing it replaces.
It plans step 6.4 of `todo/2026-11-27-rust-native-migration.md` ("Phase 6", item 4); tick it there when it lands.
Implemented 2026-12-01 (see `features/asset-importer.md`); this file is the design record.

## Decisions (2026-12-01)

Answers to §7, given by the user before implementation. Where they conflict with a recommendation in §7, this wins.

1. Lossy / GPU textures: store the source's own decoded pixels (no WebP / S3TC / ETC2 re-encode round trip). Stop
   writing the unused `blocks.*` sections (`crates/assets` must still read files without them). Match is measured
   (PSNR), not bit-exact.
2. `car.tscn`: replaced by a small JSON of GLBs + transforms that the importer assembles.
3. Font: re-rasterise in Rust (no frozen atlas), within tolerance.
4. The `.import` files stay as the settings source.
5. `theme/ui_theme.tres.json` and `materials/wheel_tire.tres.json` are committed as hand-edited sources.
6. LODs: same LOD count, index counts within ~5 %, geometric error within `edge_length` (as §5 proposes).
7. Not the freeze version: the importer is the permanent path. `tools/import_check.sh` (Godot comparison) runs in CI
   until Godot is deleted in 6.6. `deploy.yml` is not switched off Godot here; only the comparison job is added.

## Step 0 findings (Godot 4.6.3 sources read)

- Thirdparty: meshoptimizer 1.0, libwebp 1.6.0, FreeType 2.14.3, etcpak 2.0, mikktspace in `thirdparty/misc`.
- Scene import: glTF importer compacts used vertices and swaps triangle winding; tangents via `SurfaceTool`
  (mikktspace); then `ImporterMesh::generate_lods` (normal_merge_angle 20 degrees); then the attribute compression
  round trip in `RenderingServer::_surface_set_data` (positions u16 relative to the AABB, octahedral normal/tangent,
  UV u16). The importer must reproduce the dequantised values, since that is what Godot's export reads back.

## 0. What exists today (read from the code, 2026-12-01)

- **Godot is still the importer.** `.github/workflows/deploy.yml` installs Godot 4.6.3 "only to export the
  neutral asset files the Rust game reads", runs `godot --import`, then `tools/neutral_check.sh`, which runs
  `res://tools/neutral_export.tscn -- --assets=build/neutral` (→ `NeutralAssets.export_all` in
  `tools/neutral_assets.gd`), and uploads `build/neutral` to Pages / the iOS job. Format:
  `features/neutral-format.md`.
- **The Rust game reads `.tapn` files from `build/neutral`**: `crates/app/src/viewer.rs` (`CAR_SCENE =
  "car.tscn.tapn"`, `SPECTATORS_SCENE`, sky / atlas / ground / tree textures), `crates/app/src/shell.rs`
  (`FONT = "fonts/Jersey10.ttf.tapn"`, card icons, `textures/npc/*.webp.tapn`), `crates/game/src/spectators.rs`.
  Readers: `crates/assets/src/{texture,scene,font,neutral,container}.rs`.
- **The inputs** (`git ls-files '*.import'`, excluding `addons/`): 123 `importer="texture"`, 21 `importer="scene"`
  (the car GLB/GLTFs under `blender/`, the two wheel GLBs, `blender/spectator/spectator.glb`,
  `models/spectators/spectators.glb`), 1 `font_data_dynamic` (`fonts/Jersey10.ttf`), 24 `oggvorbisstr`.
  - Textures: `compress/mode=0` (lossless) ×36, `=1` (lossy WebP, the `[importer_defaults]` in `project.godot`,
    `compress/lossy_quality=0.7`) ×75, `=2` (VRAM, `vram_texture=true`) ×12; `mipmaps/generate=true` ×46.
  - Scenes: all `meshes/generate_lods=true`, `meshes/ensure_tangents=true`, `meshes/force_disable_compression=false`
    (so Godot quantises vertex attributes), `_subresources={}` (no per-mesh overrides), no skins or animation.
  - `car.tscn` is a Godot scene (33 external resources) exported as a scene `.tapn` (`NeutralAssets.SCENES`).
- **What the renderer actually uses:** `pixels` of each texture (`assets::texture::Texture.pixels`; the
  `blocks.s3tc` / `blocks.etc2` sections are read into `Texture.blocks` but nothing in `crates/render` or
  `crates/app` uploads them), scene vertex arrays, and every LOD (`crates/render/src/batches.rs` → `lods`,
  `mesh_lods`). The font's pre-rasterised atlases, not the TTF.

## 1. The core problem: "match Phase 2" means three different things

Phase 2's data is what Godot holds **after** its import, and three steps of that import are lossy or
implementation-specific. A from-scratch Rust importer can match some bit for bit and not others:

| Output | What Godot does | Bit-exact in Rust? |
|---|---|---|
| Mode 0 texture pixels | decode PNG/JPG/WebP losslessly | Yes, if the JPEG decoder matches Godot's (`jpgd`); PNG/WebP lossless are exact |
| Mipmaps | `Image::generate_mipmaps` (2×2 box with Godot's rounding) | Yes, by porting the function |
| Mode 1 texture pixels | re-encode the source as lossy WebP at q 0.7 with libwebp, then decode | Only with Godot's exact libwebp version and settings (C bindings); pure Rust has no lossy WebP encoder |
| Mode 2 texture pixels | compress to S3TC/ETC2 (Godot's `etcpak` / betsy), then `Image.decompress()` | Only with the same block encoder; the blocks are unused by the renderer |
| Scene vertex arrays | glTF → `ImporterMesh`, vertex dedupe, mikktspace tangents, then the RenderingServer's attribute compression, read back decompressed | Compression round-trip: yes (deterministic maths, port `RenderingServer::_surface_set_data` / `mesh_create_arrays_from_surface_data`). Tangents: yes if the mikktspace port matches. Vertex order: needs Godot's exact dedupe order |
| LODs | `ImporterMesh::generate_lods`: meshoptimizer `simplify` with normal-weighted attributes, edge-length thresholds | Only with Godot 4.6.3's vendored meshoptimizer version and a line-by-line port of `generate_lods` |
| Font atlases | FreeType mono rasterisation through `TextServerAdvanced` | Only with FreeType itself |

So the plan is **two tiers**: exact match where it's achievable, a measured tolerance where it isn't, and an
explicit choice (§7 Q1) about whether the lossy round-trips are worth reproducing at all.

## 2. Format and layout

- The importer writes **the same `.tapn` files** (`features/neutral-format.md`) at the same paths, so no reader
  in `crates/assets` and no loader in `crates/app` changes. Writer: `assets::container::write`
  (already used by `crates/bake`).
- **Import settings** stay in the existing `.import` files (plain INI; only `[params]` is read), so no asset
  needs re-describing at switch-over. After Godot is gone the `[remap]` / `[deps]` blocks are dead weight, but
  the importer ignores them (§7 Q4).
- The manifest lines it prints are the same lines `NeutralAssets` prints today (it calls the existing
  `Texture::manifest`, `Scene::manifest`, ... on what it wrote), so `diff` against `godot.manifest` is the
  first check.

## 3. Crates

New `crates/import` (binary `import`, library for tests). Added to the root `Cargo.toml` `members`. Native only;
never linked into the game (`crates/app`, wasm) — `cargo tree -p app` must not show it.

| Need | Crate | Note |
|---|---|---|
| PNG | `png` (already pinned `=0.18.1` in `crates/bake`) | |
| JPEG | `jpeg-decoder` or `zune-jpeg` | Godot uses `jpgd`; pick whichever matches its output on our 3 JPGs (step 0) |
| WebP decode | `image-webp` (already pinned `=0.2.4`) | |
| WebP lossy encode (only if Q1 = reproduce) | `libwebp-sys` at Godot's libwebp version | C build; native only |
| glTF | `gltf` | GLB and `.gltf` + `.bin` |
| Tangents | `mikktspace` (or `bevy_mikktspace`) | Godot vendors mikktspace C; check output equality |
| LODs | `meshopt` (meshoptimizer bindings) pinned to Godot 4.6.3's `thirdparty/meshoptimizer` version | |
| zstd, JSON, sha2 | already in `crates/assets` | |

No `image` umbrella crate, no `clap` (args are a path list and `--out`, parsed by hand like `crates/bake/src/main.rs`).

## 4. Sequencing (work packages)

### Step 0 — Measure before building (Sonnet, a few hours)
- Record Godot 4.6.3's `thirdparty/` versions of libwebp, meshoptimizer, mikktspace, jpgd, etcpak (from the
  Godot source tag) in this file.
- Confirm from `RenderingServer` source which attributes 4.6.3 compresses (positions, normals/tangents octahedral,
  UVs) and with what bounds, and from `ResourceImporterScene` / `ImporterMesh::generate_lods` the exact
  simplify call and thresholds. Write both down here with source line references.
- Run `NeutralAssets.texture` once with mode 1 forced to 0 and diff pixels against today's: tells us how far the
  lossy round-trip moves pixels (the input to Q1).

### Wave A (parallel; disjoint files)
- **WP1 — crate skeleton + `.import` reader + textures, exact tier.** `crates/import/src/{main,ini,texture}.rs`.
  Walk the same folders as `NeutralAssets.export_all` (`blender/ models/ textures/ icons/ fonts/ tools/levels/`),
  decode mode 0, port `Image::generate_mipmaps`, write `<path>.tapn`. Copy `music/*.ogg`. Port
  `shader_globals` (reads `[shader_globals]` from `project.godot`).
- **WP2 — mesh pipeline, exact tier.** `crates/import/src/{gltf,mesh,compress}.rs`: glTF → per-surface arrays in
  Godot's order, `ensure_tangents`, the attribute compression round-trip, node transforms relative to the root,
  material dump from glTF material (only the fields `NeutralAssets.dump` emits that the renderer reads).
- **WP3 — LODs.** `crates/import/src/lod.rs`: port `ImporterMesh::generate_lods` on `meshopt`; emits
  `m<i>.s<j>.lod<k>` and `edge_length`.

### Wave B (after Q1–Q3 answered)
- **WP4 — the lossy tier** per Q1's answer: either libwebp round-trip for mode 1 / block encoder for mode 2, or
  "no round-trip" with the manifest allowlist below.
- **WP5 — `car.tscn` and the font** per Q2 / Q3.
- **WP6 — verification wiring and docs.** `tools/import_check.sh`, a CI job, `features/neutral-format.md`
  ("Importer" section), `features/asset-pipeline.md`, `features/README.md`.

### Switch (part of 6.6, not here)
`deploy.yml` replaces "Install Godot", "Import project" and `neutral_check.sh` with `cargo run -p import`.

## 5. How matching is verified

1. **Manifest diff (exact tier).** `tools/import_check.sh`: run Godot's export into `build/neutral` (as today),
   run `cargo run --release -p import -- --out build/import`, then
   `asset_check build/import > build/import/rust.manifest` and `diff` against `build/neutral/godot.manifest`.
   Every line must match except those named in `tools/import_tolerance.txt`.
2. **Tolerance report (lossy tier).** For each allowlisted line, a new `import_compare` bin in `crates/import`
   loads both `.tapn` files and checks a metric instead of a hash: textures — same size/mips, PSNR ≥ a threshold
   per mip; LODs — same LOD count, each index count within N %, and the simplified mesh's max distance to Godot's
   within the `edge_length` it was made for; vertex arrays — same count, max abs difference ≤ one quantisation
   step. Thresholds live in the allowlist file, one per line, so loosening one is a visible diff.
3. **Visual check, once.** `tools/viewer_compare.sh` (Phase 3's viewer comparison) run with `build/import` in
   place of `build/neutral`, signed off by eye.
4. **Unit tests** (`cargo test -p import`, synthetic inputs only, no real asset named — CLAUDE.md testing rules):
   mipmap port on a hand-made 4×4 image; compression round-trip on hand-made normals; a one-triangle glTF built
   in the test reads back with the right arrays; the INI reader on a pasted `.import` snippet; LOD of a
   subdivided quad returns fewer indices than the original.
5. **CI:** the `import_check` job runs on every push until 6.6, so a Godot-side import change (which still needs
   a re-export today) and the Rust importer can't drift apart. Deleted with Godot.

## 6. Out of scope

- `level_geometry.tapn` and `camera_path.tapn` (Godot-built level geometry and the replay camera): Phase 3/parity
  fixtures, not imported assets; they go with the parity harness in 6.6.
- `theme/ui_theme.tres.json`, `materials/wheel_tire.tres.json`: dumps of Godot resources. After switch-over the
  JSON itself becomes the source (commit it); no importer needed (Q5).
- Re-encoding audio.

## 7. Open questions for the user

1. **Reproduce Godot's lossy round-trips, or drop them?** 75 textures go through lossy WebP and 12 through
   S3TC/ETC2 at import, then get decoded back; the game only ever uploads decoded `pixels`. Recommendation:
   drop both round-trips (the importer stores the source's own decoded pixels — *better* quality, identical size
   on disk since `.tapn` sections are zstd'd raw pixels anyway), accept those 87 textures as "differs within
   PSNR threshold", and stop writing the unused `blocks.*` sections. The alternative is a C libwebp build pinned to
   Godot's version plus a block encoder, for pixels nobody will see differ.
2. **`car.tscn`.** It's a Godot scene composing the car bodies. Options: (a) freeze today's `car.tscn.tapn` as a
   committed/published input and only import the GLBs; (b) replace `car.tscn` with a small JSON listing GLBs and
   transforms that the importer composes. Recommendation (b), since new cars need it.
3. **The font atlas.** Matching Godot's FreeType mono rasterisation needs FreeType. The font never changes:
   freeze `fonts/Jersey10.ttf.tapn` (publish it like the bakes) and teach the importer to rasterise only when a new
   font is added (`ab_glyph`/`fontdue`, checked against the frozen one with `Font::scale_check`-style diffs)?
   Recommendation: freeze.
4. **Keep the `.import` files as the settings source after Godot is deleted**, or convert them once to a smaller
   sidecar (`<asset>.import.toml`)? Recommendation: keep them; they're INI and already right.
5. **Resource JSONs** (`ui_theme`, `wheel_tire`): commit the current dumps as hand-edited sources after 6.6?
6. **LOD match bar.** If a faithful `generate_lods` port still differs (meshoptimizer floating-point, version
   drift), is "same LOD count, index counts within ~5 %, geometric error within `edge_length`" acceptable, or must
   LODs be bit-identical (which would mean freezing the existing scenes' LODs too)?
7. **Freeze-instead-of-match?** The cheapest honest version of 6.4: publish today's `build/neutral` as a frozen
   release asset (like `bakes`), and run the importer only on assets added or changed after switch-over, verified
   by the exact-tier tests and a look in the viewer. That makes "matches Phase 2 for existing assets" a
   one-time validation (§5) rather than a permanent CI gate. Is that acceptable?
