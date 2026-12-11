# Asset importer (`crates/import`)

Native-only crate that turns the source assets into the `.tapn` tree the game reads (`features/neutral-format.md`). `cargo run --release -p import --bin import -- --out build/neutral [--root DIR]`.

## What it reads

- `assets.json` (repo root) lists every source file, one per line, with its settings (`settings.rs`): `importer` picks the class (`texture`, `scene`, `font_data_dynamic`, `oggvorbisstr`); the other keys are its options (`compress/mode`, `mipmaps/generate`, `process/size_limit`, `process/fix_alpha_border`, `svg/scale`, `meshes/generate_lods`). A file not listed is not imported, so a new asset needs its line. The keys keep the names of the Godot import settings they were converted from in December 2026.
- `texture` (`texture.rs`, `svg.rs`): PNG, JPEG, WebP decoded to RGBA/RGB with mips; SVG rasterised by `tiny-skia` at Godot's scale. Lossy and GPU-compressed sources store the source's decoded pixels (no `blocks.*`).
- `scene` (`scene.rs`, `mesh.rs`): glTF/GLB with Godot's import steps redone: compacted vertices, flipped winding, mikktspace tangents (a zero tangent from degenerate UVs becomes (0,0,-1), what Godot's 16-bit packing yields), meshopt LODs and Godot's index/vertex reordering, sRGB base colours, missing image files become texture `null`.
- Car (`car.rs`, source `car.json`): replaces `car.tscn`. Materials, the GLB bodies (hidden) and box/cylinder primitives (Godot's generators reproduced) with their transform chains.
- Font (`font.rs`): `fonts/Jersey10.ttf` rasterised with `ab_glyph` at 18 and 36 px, 1-bit, into LA8 atlases (white luminance, alpha = ink), glyphs U+0020..U+00FF plus U+2014, one pixel margin per glyph.
- Hand-edited JSON sources copied through: `theme/ui_theme.tres.json`, `materials/wheel_tire.tres.json`, `shader_globals.json`. Ogg music is copied.

## Shipped textures (`pack_textures`)

`import` writes full decoded pixels + mips (what `asset_check` reads). The shipped form is made afterwards by `crates/import/src/bin/pack_textures.rs`, which `tools/prune_neutral.sh` runs on the staged copy (CI `export-data`, `build_rust_android.sh`, `build_viewer_ios.sh`; web and Windows take the CI artifact): each texture `.tapn` keeps its path and header but its `pixels` section becomes a `webp` section, the base level as lossy WebP (`WEBP_QUALITY` = 90, lossless alpha, `exact` so transparent pixels keep their bled colour). `assets::texture::Texture::load` decodes it and rebuilds the mips with `mip_chain`, so every reader sees the same `pixels` layout. Sources in the repo are never touched; raise quality by changing `WEBP_QUALITY` and re-running the prune/pack. Only `Texture::load`'d `.tapn` textures are packed; launcher icons and other non-neutral files are untouched. Packing is lossy, so run it only after `asset_check`.

## Checking it

`cargo run --release -p assets --bin asset_check -- build/neutral` reads back every file the importer wrote (CI `export-data` runs it). Until December 2026 the importer was also diffed against Godot's own export (`tools/import_check.sh`, deleted with Godot; see git history); its output was unchanged by the move from `.import` sidecars to `assets.json`.
