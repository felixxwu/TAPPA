# Asset importer (`crates/import`, Phase 6.4)

Native-only crate that turns the source assets into the `.tapn` tree the Rust game reads (`features/neutral-format.md`), with no Godot. `cargo run --release -p import --bin import -- --out build/import [--root DIR]`.

## What it reads

- `.import` files stay the settings source (`ini.rs`): `importer=` picks the class, `[params]` the options. Folders walked: `blender models textures icons fonts tools/levels music` (`run.rs` `FOLDERS`).
- `texture` (`texture.rs`, `svg.rs`): PNG, JPEG, WebP decoded to RGBA/RGB with mips; SVG rasterised by `tiny-skia` at Godot's scale. Lossy and GPU-compressed sources store the source's decoded pixels (no `blocks.*`).
- `scene` (`scene.rs`, `mesh.rs`): glTF/GLB with Godot's import steps redone: compacted vertices, flipped winding, mikktspace tangents (a zero tangent from degenerate UVs becomes (0,0,-1), what Godot's 16-bit packing yields), meshopt LODs and Godot's index/vertex reordering, sRGB base colours, missing image files become texture `null`.
- Car (`car.rs`, source `car.json`): replaces `car.tscn`. Materials, the GLB bodies (hidden) and box/cylinder primitives (Godot's generators reproduced) with their transform chains.
- Font (`font.rs`): `fonts/Jersey10.ttf` rasterised with `ab_glyph` at 18 and 36 px, 1-bit, into LA8 atlases (white luminance, alpha = ink), glyphs U+0020..U+00FF plus U+2014, one pixel margin per glyph.
- Hand-edited JSON sources copied through: `theme/ui_theme.tres.json`, `materials/wheel_tire.tres.json`, `shader_globals.json`. Ogg music is copied.

## Shipped textures (`pack_textures`)

`import` still writes full decoded pixels + mips (that is what `import_compare` and `asset_check` compare against Godot). The shipped form is made afterwards by `crates/import/src/bin/pack_textures.rs`, which `tools/prune_neutral.sh` runs on the staged copy (CI `export-data`, `build_rust_android.sh`, `build_viewer_ios.sh`; web and Windows take the CI artifact): each texture `.tapn` keeps its path and header but its `pixels` section becomes a `webp` section, the base level as lossy WebP (`WEBP_QUALITY` = 90, lossless alpha, `exact` so transparent pixels keep their bled colour). `assets::texture::Texture::load` decodes it and rebuilds the mips with `mip_chain`, so every reader sees the same `pixels` layout. Sources in the repo are never touched; raise quality by changing `WEBP_QUALITY` and re-running the prune/pack. Only `Texture::load`'d `.tapn` textures are packed; launcher icons and other non-neutral files are untouched. Packing is lossy, so run it only after `asset_check`/`import_compare`.

## Checking it

`tools/import_check.sh` (also `.github/workflows/import-check.yml`, which runs only when asset sources or the importer change, or by hand) has Godot export `build/neutral`, runs the importer into `build/import`, then `import_compare` exits 1 outside tolerance:

- JSON, ogg, lossless textures: byte-exact.
- Lossy-source textures: PSNR >= 30 dB (SVG >= 25), premultiplied. Measured 28.7-52 dB across the set; the SVG icons are the lowest.
- Scenes: node paths, transforms, materials exact; vertex error within 1.5 quantisation steps, attributes within 5e-3, same LOD count, LOD index counts within 5%, LOD edge length within 10%. A few surfaces (charger, f150/wheel, mx5/wheel) differ in vertex order only through simplifier ties and are reported as notes.
- Font: same glyph set, ascent/descent and advances; ink overlap (IoU) >= 0.95 (measured 0.98).

Drop the script and job when Godot is deleted (6.6).
