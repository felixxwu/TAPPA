# Snow

Snow is a weather, not a region: while the `snow` weather is on, the whole Hafren map is
snowy, and off it none of it is ([weather.md](weather.md), "Snow is its own weather").
It changes the look, the grip and, off the road, makes the car bog down.

- **Weather entry:** `config/catalogue/weather.json` id `snow` (`snowfall_*` keys in
  `config/game.toml`, prefixed so they cannot clash with other `snow_*` keys)
- **Map switch:** `Game::set_world_snow` (`crates/game/src/world_systems/mod.rs`, called
  from `show_weather`) → `Terrain::set_snow` (`crates/terrain/src/lib.rs`), then
  `Streamer::rebuild_meshes` rebuilds every chunk
- **Handling seat:** `Game::set_snow`, run each tick (`step_snow` in `tick.rs` → `tick_snow`) from
  `Terrain::snow_at` under the car
- **Deep snow drag:** `Car::apply_deep_snow_drag` (`crates/physics/src/car.rs`) →
  `engine_sim::drivetrain::deep_snow_force`
- **Art:** `tools/gen_snow_textures.py` (`textures/snow-ground.jpg` and friends); snowy tree
  species are tree-lab sheets (`tools/export_tree_atlases.sh`, [trees.md](trees.md))

## Grip

- **Snowfall** multiplies all grip by `snowfall_grip_mult` (the weather's `grip_mult`),
  like any other weather.
- **Snow tyres:** `engine_sim::surface::surface_tire_params` treats the ground as snow when
  `deep_snow_depth_m > 0` and then applies the tyre compound's `tire_snow_grip_mult`
  instead of its tarmac multiplier (`engine_sim::tire::surface_mult`; the two are
  exclusive). See [drivetrain-and-tires.md](drivetrain-and-tires.md) for compounds.
- **Ice patches:** while snowy, the road (gravel, tarmac and road pads, never the verge) is icy where
  `level::ice_at` (`crates/level/src/ice.rs`) is high: integer-hash value noise at
  `ice_noise_freq_per_m`, cut at `ice_noise_cutoff`. It depends only on x and z, so every snow stage
  has the same icy spots. `engine_sim::surface::surface_tire_params` blends grip, slip peak, slide
  ratio and fall span toward `ice_grip`, `ice_slip_peak`, `ice_slide_ratio`, `ice_fall_span`
  (`ice_weight` in the result); `run::game::on_ground` uses the same blend
  for the target pace's grip and how wide the ghost slides. Snow tyres scale ice
  grip by `tire_snow_grip_mult`.
- **Drawn:** `terrain.wgsl` `ice_at` is a port of the Rust noise (freq in `P[8].w`, cutoff in `P[5].w`,
  both set by `render::params::set_weather`), tinting the road `ICE_COLOUR`. The level editor's snow
  preview (`tools/level_editor_lab.html`, `ice_at` in `SNOW_GLSL`) has a third copy with the two
  values hard-coded; change all three together.

## Seating it

`Game::set_snow(snow)` takes how much snow is under the car (0 or 1, since
`Terrain::snow_at` is the same everywhere) and sets:

- `deep_snow_drag` = `level_snow_drag × snow`, on the car's tuning and in the config;
- `deep_snow_depth_m` = `snow_visual_depth_m` once snow is at least half, else 0, on the
  drivetrain config (this is the snow-tyre switch above).

Leaving the snow sets both back to 0.

`set_snow` runs each tick and at once when the snow comes or goes (`set_world_snow`), so a stage built in the
same tick is timed on its own ice, not the last weather's.

## Deep snow

Low grip makes the car **slide**; drag makes it **bog**. Neither alone reads as deep snow.

### The sink

`Terrain::pack_vertex` writes `(snow, lift)` into each ground vertex's UV. `lift` ramps from 0.5 m
past the road edge over `snow_bank_width_m` (from `bake.road_nearest`), so the road itself
is never raised and the step reads as a plough bank at the verge. `terrain.wgsl` raises
the vertex by `snow_visual_depth_m × lift`, mixes in the snow texture by `snow` (half as
much on steep rock), turns road moss to snow and lightens the road toward white by
`level_snow_road_lighten` (`render::params` packs both values). Collision uses the bake's
heights, so the car, trees and props sit at true ground level, sunk in the drawn snow.

Snow also lifts the bush shade off the ground (`Terrain::pack_vertex`, `cover::bush_shade`), frosts
the ground cover (`cover.wgsl`, snow packed into the instance value in
`app::viewer`), swaps each tree to its snowy species (`game::trees::snow_kind`,
`viewer` `tree_layer_of[snow]`), paints the minimap white (`hud::minimap_paint`,
`MapData.snow`), and turns road-edge wheel dust white (`render::emitters`, `colour_for`,
`dust_puff_snow_color`).

### The bog

`Car::apply_deep_snow_drag` splits `deep_snow_drag` over the wheel count and, for each
live contact, applies `deep_snow_force` **at that contact**:

- The velocity damped is the velocity at the contact point (`linear + angular × offset`),
  so one side clipping deep snow yaws the car, and a car already spinning has its rotation
  damped too.
- The force scales with `1 − road_weight` of that contact, the same road weight the tyre
  solver already sampled, so the bog is zero on the road and feathers in at the verge.
- Dividing by the wheel count, not the live contacts, keeps a lifted wheel from making
  the others bog harder. Airborne wheels have no contact and do not bog.

## Snowfall

`render::effects::Weather::spawn("snow", …)`: slow fall drifted by
`snowfall_wind_dir_deg`, wide spread, small square quads that are not streaked along
their motion (streaking is what makes cheap snow look like rain).

## Tests

- `crates/terrain/src/tests.rs` → `snow_covers_the_whole_map_or_none_of_it`,
  `snowy_ground_is_drawn_white_in_uv_and_forest_is_not`
- `crates/game/src/streamer.rs` → `the_snow_coming_rebuilds_every_built_chunk_snowy`
- `crates/game/tests/level_scene.rs` → `snow_under_the_car_seats_the_bog_drag_and_leaving_it_clears_it`
- `crates/game/tests/run_level.rs` → `a_stages_target_time_is_for_its_own_weather_not_the_one_before_it`
- `crates/game/tests/run_level.rs` → `on_an_icy_stage_the_ghost_slides_no_wider_than_a_tyre_on_that_ground_grips`
- `crates/physics/tests/car_behaviour.rs` → `deep_snow_bogs_a_car_off_the_road`
- `crates/engine_sim/src/tire.rs` → `snow_and_tarmac_are_exclusive`
- `crates/game/src/trees.rs` → `every_species_swaps_to_its_snowy_version_and_back`
