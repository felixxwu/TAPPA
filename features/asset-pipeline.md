# Asset Pipeline & Export Sizing

How source art in `blender/` and `textures/` becomes the bytes a build ships, which of
those bytes are deliberately *not* shipped, and the import settings that decide the size.
How the importer works is [asset-importer.md](asset-importer.md); how it looks is
[rendering.md](rendering.md). This file is about what it costs.

## From source to shipped bytes

1. `crates/import` imports every file listed in `assets.json` into `build/neutral` as
   `.tapn` files, with full decoded pixels and mips.
2. `tools/prune_neutral.sh`, run on a staged copy (and in CI after `asset_check`), deletes
   the files the game never loads, listed as globs in `tools/neutral_unshipped.txt`: the
   `.glb.tapn` car models (the car is built from the `.glb`s into `car.tscn.tapn` via `car.json`), texture
   duplicates the car scene never names, unused skies, other biomes' trees and ground, the small Welsh tree sheets (the game
   draws the ones in `tools/levels/trees/512`), and
   icons the UI draws itself. Add a path there only after checking no code builds it; a miss
   shows up as a missing-file error in a native `viewer --play` run.
3. It then runs `pack_textures`, which turns every texture's pixels into lossy WebP at
   quality 90 with lossless alpha. `assets::texture::Texture::load` decodes it and rebuilds
   the mips (`mip_chain`). Source images in the repo are never touched.

## Car body textures

A car body's texture is the one its `.glb` material names. `import::scene` maps a glb's embedded
image to a file beside the glb, `<folder>/<glb stem>_<image name>.png` (for example
`blender/mx5/mx5_car_body_texture.png`), and the embedded bytes themselves are never read.
That file must be listed in `assets.json`; if a car's texture is missing or doesn't decode, the car
fails to load with an error naming it (`load_car` in `crates/app/src/viewer/load.rs`).

Wheels use the catalogue's `wheel_texture` instead ([wheel-customization.md](wheel-customization.md)).

## Texture settings in `assets.json`

The keys keep their Godot import-setting names; only these change what the game gets
(`crates/import/src/texture.rs` → `import`):

- `process/size_limit`: halves the image until its longest side is at most this many pixels (0 = keep), so any size works, not only powers of two. The
  live car bodies use 512, which is invisible at the game's low internal resolution with
  nearest filtering.
- `mipmaps/generate`: writes mips. Leave it on for anything drawn in 3D: ground, foliage
  and wheels without mips alias badly and thrash the texture cache at distance.
- `process/fix_alpha_border`: bleeds the nearest opaque colour into transparent pixels so
  cut-out edges don't fringe.
- `compress/mode`: 2 marks the texture `VRAM` and forces RGBA; otherwise it changes
  nothing. Every shipped texture ends up WebP either way.

## Sky panoramas

The skies (`textures/sky-night.jpg`, `sky-snow.jpg`, `sky-greece.jpg`) share a house
format: **1024×512 equirectangular JPEG**, a tonemapped LDR downscale of a CC0 Poly Haven
HDRI, which keeps each in the tens of KB. The game draws `textures/sky_overcast.png` by
day and `textures/sky-night.jpg` when the weather row has a `sky_panorama`
(`app::viewer` constants `SKY` / `NIGHT_SKY`); the others are pruned.

`sky-night.jpg` is Poly Haven `rogland_clear_night` (CC0): darkened to 55% brightness,
saturation +18%, resized to 1024×512. The darkening belongs in the asset: night fog
covers the horizon, and a bright panorama punched a lit dome through it. A new sky with a
visible sun also needs `tools/align_sky_sun.py` run over it (see
[rendering.md](rendering.md), "Sun alignment").
