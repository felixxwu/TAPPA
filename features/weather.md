# Weather (dry / sandstorm / fog / storm / snow / night)

On the Hafren level the weather drifts: drive time is cut into slots, each slot draws a
condition from a weighted pool, and fog, sky and brightness move to it. Every effect of a
condition (grip, particles, tree sway, headlights, sky) is read out of one table,
`config/catalogue/weather.json`. There is no rain condition; the storm uses the `"rain"`
particle kind.

**Source:** `crates/game/src/world_systems/weather.rs` (`Look`, `blend`, `parse_pool`,
`draw`) and `crates/game/src/world_systems/mod.rs` (`Game::tick_weather`, `show_weather`,
`weather_look`, `look_of`). Drawing: `crates/app/src/viewer/effects.rs` → `apply_weather`,
`weather_particles` (see "Weather looks" in [renderer.md](renderer.md)).
**Tests:** `crates/game/tests/world_systems.rs` (pool parsing and the seeded draw,
`a_look_fades_between_weathers_and_crossfades_the_night_sky_in_instead_of_swapping_it`),
`crates/game/src/car_visual.rs` → `headlight_amount_reads_the_rows_named_field`,
`crates/game/src/world_systems/run/mod.rs` (the run's per-stage draw).

## The weather table

`config/catalogue/weather.json` is read through `config::Catalogue` (`weather`, `by_id`).
An entry holds the condition's **shape**: which `config/game.toml` keys it reads and which
features it has, never the numbers. Every key but `id` is optional, and an omitted key means
"this condition does not have that feature":

| key | meaning | read by |
| --- | --- | --- |
| `id` | stable id; `game.toml` `weather`, the ids in `level_weather_pool` and `run_stage_weather` | everything |
| `grip_mult` | key holding the tyre μ multiplier. Omitted ⇒ exactly 1.0 | `Catalogue::apply_car` → `CarSetup::weather_grip` (`crates/config/src/car.rs`) |
| `particles` | particle kind (`"rain"` / `"sand"` / `"snow"`). Omitted ⇒ none | `viewer/effects.rs` `weather_particles` → `render::effects::Weather::spawn` |
| `particle_count` | key for the particle count | `weather_particles` |
| `particle_speed` | key for particle speed (m/s). Omitted ⇒ the kind's own speed | `weather_particles` |
| `wind_dir` | key for the heading the particles blow towards, in degrees (0 = +X, 90 = +Z): rain leans, snow drifts, sand flies along it. Omitted ⇒ no wind, rain and snow fall straight down | `weather_particles` |
| `look` | `background_color`, `sun_energy_mult`, `fog_density_mult`, `fog_sky_affect` keys | `Game::look_of` |
| `sky_panorama` | present only on `night`: fades the night sky in | `Game::look_of` (`Look::night_sky`) |
| `wind` | crosswind body force: `strength` / `gust` / `dir_deg` keys | `Game::show_weather` → `Car::wind` ([car-physics.md](car-physics.md)) |
| `headlights` | key holding the headlight strength (0..1). Omitted ⇒ lights off | `game::car_visual::headlight_amount` |
| `foliage_wind` | key holding tree-sway strength. Omitted ⇒ `foliage_wind_strength` | `Game::look_of` (`Look::sway`) |

No condition has a `wind` entry now, so nothing pushes the car; `Car::wind` still applies
one if a row gains it.

**Dry is the absence of every feature**: its entry is `{"id": "dry"}`. Grip multiplies by
exactly 1.0, no particles are built and the look is the scene's own.

An unknown id behaves like dry everywhere: `by_id` finds nothing and every reader falls back
to its "omitted" value.

### Adding a condition

1. Add its tuning keys to `config/game.toml`.
2. Add one entry to `config/catalogue/weather.json` naming them.
3. Add `id:weight` to `level_weather_pool` (free roam) and/or the id to `run_stage_weather`
   (rally runs) if it should be drawn.

No consumer changes unless the condition needs a new kind of feature.

## On the level

- **Drift (free roam).** `Game::wanted_weather` cuts `drive_time` into
  `level_weather_hold_s` slots. Slot 0 is `level_weather`; each later slot is a seeded
  (`weather_seed`, from the game seed's `"weather"` stream) weighted pick from
  `level_weather_pool` (`weather::draw`, parsed by `parse_pool`, which drops unknown ids and
  zero weights) that never repeats the slot before. An empty or unusable pool holds
  `level_weather` for the whole drive. The default pool has no `sandstorm` or `snow`.
- **Rally runs** pick each stage's weather up front: `run::draw_weather` walks the
  `run_stage_weather` list so stage 1 gets its first entry and later stages lean towards the
  later entries. The run sets it as `forced_weather` when it places a stage
  (`world_systems/run/game.rs`) and clears it afterwards.
- **Dev override.** Settings → Dev → Weather cycles `forced_weather` through Auto and each
  pool id (`Game::dev_weather_ids`, `dev_force_weather`). A saved state (F9) also forces its
  weather (`crates/app/src/state.rs`).
- **Showing a condition** (`Game::show_weather`) sets `game.toml` `weather`, the car's and
  drivetrain's weather id (grip), the car's wind, and the target `Look`. The clock runs on
  the physics tick (`tick_weather`).
- **Fade.** In free roam the look blends from the old condition to the new over
  `level_weather_fade_s` (`weather::blend`, smoothstep). `Look::night_sky` is the night sky's share (0..1) and
  blends the same way, so the sky crossfades between day and night over the whole fade: the renderer draws the day panorama,
  then the night panorama over it with that share as its alpha (a second sky draw, only while the share is between 0 and 1). Outside free roam
  (runs, menus) the switch is immediate. Changing car or fitting another engine mid-fade (`Game::swap_car`) gives the new car the
  weather's grip and wind through `Game::put_car_in_weather` and leaves the fade running.
- **Fog thickness is the fog's far end:** `Look::fog_end = level_fog_end_m / fog_density_mult`.
- **Brightness** is `Look::light` (the row's `sun_energy_mult`), sent as the world-light
  entry of the shared shader params (`render::params::set_weather`) and the car's
  `light.world`. Headlights and lamp flares are added on top, unscaled.
- **The driver reacts late.** The headlights move to the new condition only once the fade
  passes `LIGHTS_AT` (`Game::headlight_amount` reads `systems.lights`).
- **Particles** are rebuilt when the shown id changes (`apply_weather` → `Effects::set_weather`).
  They fill a box round the camera, and `Effects::build_weather` leaves out those `Camera::sees` says are
  out of view (`weather_out_of_view_is_left_out_and_weather_at_the_edge_of_the_view_is_not` in
  `crates/render/src/effects.rs`).
- **Snow is its own weather.** There is no snow height threshold: the map is either fully
  snowy or not. `show_weather` calls `set_world_snow(id == SNOW)`, which sets
  `Terrain::set_snow` and has the streamer rebuild every built chunk (in-flight jobs are
  marked stale and rebuilt on arrival). Trees swap species per layer (`trees::snow_kind`)
  and the minimap and level map repaint. `Game::set_snow` seats deep-snow drag and visual
  depth from where the car is; it adds no grip change of its own.

## Grip

`engine_sim::drivetrain` multiplies μ by the condition's `weather_grip` entry times
`global_grip_mult`, memoised on `weather_mu_id` and re-resolved only when the weather id or
`global_grip_mult` changes (this is the per-wheel hot path). `snowfall_grip_mult` is the
lowest weather grip. Details in [drivetrain-and-tires.md](drivetrain-and-tires.md).

## Wet roads

Dust and tyre smoke are suppressed on a wet road (`render::emitters`, `wet`). A weather is wet when
its `weather.json` entry rains (`"particles": "rain"`, `Game::weather_is_wet`).

## Headlights

The headlight cone is computed in the shaders (`crates/render/shaders/headlight.wgsl`,
prepended to the lit shaders), so it costs no draw. Its shape (`headlight_*` keys) is shared;
only its **strength** is per condition, through the `headlights` key, because the cone is
added to the light term and a storm's dimmed day is far brighter than night. `night` and
`storm` author one. The lamp flares read the same amount. Shader side:
[renderer.md](renderer.md) (car lamps entry).
