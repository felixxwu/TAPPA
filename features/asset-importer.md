# Asset importer (`crates/import`)

Native-only crate that turns the source assets into the `.tapn` tree the game reads (`features/neutral-format.md`). `cargo run --release -p import --bin import -- --out build/neutral [--root DIR]`. `run::run` imports every listed file, then the car, then writes `index.json`.

## What it reads

- `assets.json` (repo root) lists every source file, one per line, with its settings (`settings.rs`, `settings::manifest`): `importer` picks the class (`texture`, `scene`, `font_data_dynamic`, `oggvorbisstr`); the other keys are its options (`compress/mode`, `mipmaps/generate`, `process/size_limit`, `process/fix_alpha_border`). A file not listed is not imported, so a new asset needs its line. A listed file with a missing or unknown `importer` is reported and the import exits 1. The keys keep the names of the Godot import settings they were converted from, and output paths keep the `res://` prefix.
- `texture` (`texture.rs`): PNG, JPEG, WebP decoded to RGBA/RGB with mips, after the size limit and the alpha-border fix (`fix_alpha_edges`). Lossy and GPU-compressed sources store the source's decoded pixels (no `blocks.*`).
- `scene` (`scene.rs`, `mesh.rs`): glTF/GLB with compacted vertices and flipped winding (`drop_unused_vertices_and_flip_winding`), vertex-cache/fetch reordering (`Surface::optimize`), sRGB base colours (`srgb`); a model whose texture is not itself imported (no file, or no line in `assets.json`) is reported with both names and the import exits 1 (`Out::missing_textures`), as the game could not load that car. Only what the car is drawn from is written: positions, normals, colours, one UV set and triangles. Cars have no levels of detail (`features/renderer.md`) and their shader has no normal maps, so there are no LODs or tangents.
- Car (`car.rs`, source `car.json`): writes `car.tscn.tapn` (the name kept from Godot): materials, the GLB bodies (hidden) and box/cylinder primitives (a cylinder's optional `chamfer` bevels both rims) with their transform chains. A node with no `glb`, `box` or `cylinder`, or with a malformed box or cylinder, fails the car import with the node's path (`primitive`).
- Font (`font.rs`): `fonts/Jersey10.ttf` rasterised with `ab_glyph` at `SIZES` (18 and 36 px, `ui::theme::FONT_SIZE` and `TITLE_FONT_SIZE`), 1-bit, into LA8 atlases (white luminance, alpha = ink), glyphs U+0020..U+00FF plus `GLYPH_EXTRA` (the em dash and the ellipsis; a character outside these draws as nothing, so a test checks the game's own text against them), one pixel margin per glyph.
- Ogg music is copied through.

## Shipped textures (`pack_textures`)

`import` writes full decoded pixels + mips (what `asset_check` reads). The shipped form is made afterwards by `crates/import/src/bin/pack_textures.rs`, which `tools/prune_neutral.sh` runs on the staged copy (CI `export-data`, `build_rust_android.sh`, `build_viewer_ios.sh`; web and Windows take the CI artifact): each texture `.tapn` keeps its path and header but its `pixels` section becomes a `webp` section, the base level as lossy WebP (`webp_quality` in `config/game.toml`, 90, lossless alpha, `exact` so transparent pixels keep their bled colour). `assets::texture::Texture::load` decodes it and rebuilds the mips with `mip_chain`, so every reader sees the same `pixels` layout. Sources in the repo are never touched; raise quality by changing `webp_quality` in `config/game.toml` and re-running the prune/pack. Only `Texture::load`'d `.tapn` textures are packed; launcher icons and other non-neutral files are untouched. Packing is lossy, so run it only after `asset_check`.

## Checking it

`cargo run --release -p assets --bin asset_check -- build/neutral` reads back every file the importer wrote (CI `export-data` runs it). Unit tests sit beside the code (`#[cfg(test)]` in `texture.rs`, `scene.rs`, `out.rs` and the others).
