# Regions

**Source:** `config/catalogue/regions.json`, loaded into `config::Catalogue::regions`
(`crates/config/src/catalogue.rs`).

**Tests:** none; nothing reads the table.

A region is an authored **look**: sky panorama, ground textures, tree species, particle
colours. Regions came from the procedural island's biome rings, which were deleted in
November 2026. The table ships five rows: `home`, `greece`, `taiga`, `home_coast` and
`snow`. A row has an `id`, optional look keys (`sky_panorama`, `grass_texture`,
`gravel_texture`, `tree_mix`, `spawn_bush_mesh`, `background_color`,
`grass_particle_color`, `grass_particle_square`, `dust_color`) and an optional
`look_from: "<other id>"`, meaning "that region's look, with my keys on top". Texture
paths are still written as Godot `res://` paths.

## What the live game reads

Nothing. `Catalogue::authored` parses `regions.json`, but no code reads
`Catalogue::regions`. On Hafren every part of the look comes from elsewhere:

- dust and wheel debris colours: `config/game.toml` keys (`dust_puff_color`,
  `dust_puff_tarmac_color`, `dust_puff_snow_color`, `wheel_particle_grass_color`) read by
  `render::emitters::Params::from_config` (`crates/render/src/emitters.rs`);
- fog colour and light: the weather table ([weather.md](weather.md)), through
  `Game::look_of` in `crates/game/src/world_systems/mod.rs`;
- trees: the species set per level in the editor ([level-editor.md](level-editor.md));
- snow: the level's own snow map ([snow-region.md](snow-region.md)).

Something new that wants a region look has to read `Catalogue::regions` itself (and
resolve `look_from`) first.
