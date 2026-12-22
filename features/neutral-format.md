# Neutral data format

**Source:** `crates/assets` (the readers: `container.rs`, `neutral.rs`, `texture.rs`, `scene.rs`,
`font.rs`, `camera.rs`, `bake.rs`, `buildings.rs`, `level_json.rs`; `bin/asset_check.rs`),
`crates/import` (the writer for source art: `run.rs`, `out.rs`, `bin/pack_textures.rs`),
`crates/bake/src/build.rs` (`to_neutral`, the level bake writer).

**Tests:** unit tests in `crates/assets/src/` (`container.rs`, `bake.rs`, `camera.rs`,
`buildings.rs`, `level_json.rs`, `bytes.rs`) and `crates/import/src/` (`out.rs`
`written_container_reads_back`, `texture.rs`, `font.rs`, `scene.rs`, `car.rs`,
`bin/pack_textures.rs`).

The game's data in files it can read with no engine: the importer turns source art into `.tapn`
files under `build/neutral/` ([asset-importer.md](asset-importer.md)), and the level bake writes
`.bake.bin`. `asset_check <neutral dir> [levels dir]` loads every file it knows (the neutral dir's
`index.json` and `camera_path.tapn`, the levels dir's bakes) and exits non-zero naming any it can't
read, including a levels dir that doesn't exist; CI runs it after importing (`.github/workflows/deploy.yml`).

## Container (every `.tapn` and `.bake.bin`)

```
u32 LE   header length H
H bytes  header: UTF-8 JSON
per entry of header.sections, in order:
u32 LE   raw size
...      one zstd frame of the raw bytes   (sections[i].bytes = 4 + frame size; raw size 0 = no frame; shorter than 4 bytes is refused; `bytes` must be a whole number that stays inside the file)
```

The header always has `format` (1), `kind` and `sections: [{name, bytes, ...}]`. Numbers inside a
section are little endian. No magic, no offsets: read sections in order (`container::read`).
Writer: `container::write` (zstd frames from ruzstd's `Fastest` level).

## Array layouts

- `camera_path.tapn`: `camera` is 15 floats per tick (a 3x4 transform as basis rows then origin,
  then fov, near, far); `car` is the 12 transform floats.
- Font `Glyph` rows (`assets::font`): codepoint, advance x/y, offset x/y, size x/y, uv x/y/w/h in
  atlas pixels, texture index. `Font::scale_check` lists glyphs whose 36 px bitmap isn't the 18 px
  one doubled; empty means one 18 px atlas serves both sizes (`asset_check --font-scale <dir>`,
  report only).
- Level JSON (`assets::level_json`): heights are `(r << 8 | g) - 32768` tenths of a metre;
  `treesBin` is 7-byte rows of x, z, rot, sx, sy, kind index; ground cover is the red channel of a
  WebP.
- `buildings::Foot`: centre, ridge direction, length, width and tallest point (0 when unknown). A
  farmstead has one per part; shops and start lines have none.
- Shipped textures hold only their base level as WebP; `texture::mip_chain` rebuilds the mips as
  2x2 box averages (integer shift, no rounding), largest first.

## Files

- `tools/levels/<name>.bake.bin` (kind `level_bake`, `to_neutral`): header `bake_version,
  source_key, neutral_key, size, step, n, height_base, frame_n, tree_tile_n, vis_every, tree_kinds,
  spawn_nodes` (`[x,z,...]`), `FRAME_RANGE, FRAME_CELL, PATCH_HALF, ALONG_PERIOD, TREE_TILE_M,
  VIS_KEY`. One section per `assets::bake::BLOBS` name with an `encoding`: `delta_u16_planes`
  (`z_heights`, `zip_u16_planes`), `delta_i32_planes` (`z_tree_first`, `z_vis_*`,
  `zip_i32_planes`), else `raw`. `neutral_key` is `<sha256(save minus KEY_IGNORES)[..32]>-v<bake_version>-n1`
  (`crates/bake/src/key.rs` `keys`; `cargo run -p bake -- --key <save>`), the name the bake is
  published under (`tools/fetch_bakes.sh`); `source_key` is the same hash with `/v<bake_version>`.
  `LevelBake::decoded_row` rebuilds one visibility row. `LevelBake::load` rejects a bake whose
  visibility offset tables differ in length or point past their data, so `decoded_row` can't index out of range; it also rejects a road frame that isn't `frame_n` × `frame_n` RGBA texels (`frame_n` ≥ 2), so `level::Bake::frame_texel` can't index out of range, and a `z_tree_first` that isn't `tree_tile_n`² + 1 rising offsets within the trees, so `physics::static_world::Trees` can't either. The `z_road` section must be whole 28-byte samples (seven 4-byte planes per road sample); `LevelBake::_set` rejects any other length rather than dropping the tail. The same holds for the plane sections: a `z_heights` section must be whole 2-byte values and each `z_tree_first` / `z_vis_*` / `z_trees` / `z_patches` section whole 4-byte values.
- `build/neutral/index.json`: `{files: [{path, kind, source}]}` of everything the importer wrote
  (`Out::finish`).
- **Texture** `<res path>.tapn` (kind `texture`, every `importer: "texture"` in `assets.json`):
  header `source, width, height, mipmaps` (count after the base), `stored_format`, `params`
  (`compress/mode, compress/lossy_quality, mipmaps/generate` from the asset's settings), `blocks`
  (always empty). The importer writes one `pixels` section (all mips, base first, tightly packed);
  `pack_textures` then replaces it with a `webp` section holding the base level only, which
  `Texture::load` decodes and rebuilds the mips from ([asset-pipeline.md](asset-pipeline.md)).
- **Scene** `<res path>.tapn` (kind `scene`, every `importer: "scene"` GLB, and the car, which
  `import::car` assembles from `car.json`): header `nodes: [{path, transform, mesh, materials,
  visible}]` (`transform` = 12 floats, basis then origin, relative to the root; `materials` is the
  per-surface index into `materials`, -1 none), `meshes: [{surfaces: [{primitive, arrays, lods,
  aabb, vertex_count, material}]}]` (each mesh once; `arrays` names the present sections; `lods`
  are each level's simplifier edge length; `aabb` = position then size), `materials: [dump]`.
  Sections `m<i>.s<j>.<vertex|normal|tangent|color|uv|uv2|index>` (f32 values, `vertex` xyz,
  `tangent` xyzw, `color` rgba, `uv` xy; `index` i32) and `m<i>.s<j>.lod<k>` (i32 indices).
- **Font** `fonts/Jersey10.ttf.tapn` (kind `font`, `import::font`): header `sizes: {"18":
  {ascent, descent, glyphs, textures}, "36": ...}`; `glyphs` rows as above, for U+0020-U+00FF;
  `textures` is `{width, height, format}` per atlas. Sections `ttf`, `atlas.<size>.<i>`.
- **Camera path** `camera_path.tapn` (kind `camera_path`, `assets::camera::CameraPath`): the
  Hafren replay's camera and car pose entering each physics tick. Header `hz, ticks, car,
  logical_size, horizontal_stretch, config`; sections `camera` (f32 × 15 per tick) and `car`
  (f32 × 12). Nothing in the repo writes it any more: it is a recorded file, fetched into
  `build/neutral/` by `tools/fetch_bakes.sh`, and the viewer loads it (`viewer.rs`).
- **Music** `music/*.ogg`: copied as is, kind `ogg` ([music.md](music.md)).
