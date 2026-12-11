# Rally — Feature Documentation

This folder is the **agent-oriented overview** of the `rally` project. Each file
documents one feature area: what it does, where it lives, how the pieces fit
together, and which config knobs control it. Read this folder first to get
oriented before diving into source.

`rally` (TAPPA) is a small PS1-aesthetic **rally game** written in **Rust** (`crates/`).
**The game world is one authored level, Hafren Forest** (see [level-editor.md](level-editor.md)),
and the game is a run of stages on its roads ([rally-runs.md](rally-runs.md)).

The game was first written in Godot and ported to Rust; the Godot project was deleted in
December 2026. **Many pages below were written for the Godot version** and still cite
`scripts/*.gd`, `*.tscn` and `tests/headless/` files that no longer exist. What they describe is
usually what the Rust port does, under the same names (`car.gd` → `crates/physics/src/car.rs`,
`level_streamer.gd` → `crates/terrain` + `crates/game/src/load.rs`, …). When you use such a page,
find the Rust code and rewrite the page's references to it (CLAUDE.md, "Feature documentation").
Old GDScript can be read from git history (`git log --all -- scripts/<file>.gd`).

## How to use this folder

- Skim this README for the big picture and the crate map at the bottom.
- Open the feature file that matches what you're working on.
- Every gameplay/look value lives in `config/game.toml`, and the catalogues (cars, engines,
  parts, regions, weather) in `config/catalogue/*.json`, both read by `crates/config`. See
  [configuration.md](configuration.md).
- Area docs open with a `**Source:**` line and a `**Tests:**` line. Keep both current when you
  change an area (pointing at Rust files), and give any new doc both plus an entry in the index
  table below.
- **Before you change behaviour, find the assertion that pins it** (`grep` the crate's tests).
  Renegotiating such an assertion (updating it, and saying so) is part of the change, not
  follow-up work.

## Feature index

| File | Covers |
|------|--------|
| [configuration.md](configuration.md) | `config::Config` resource — every tunable, the `Config` autoload |
| [save-persistence.md](save-persistence.md) | `Save` autoload — player profile (owned cars, HP, inventory, the world block) at `user://profile.json` |
| [cloud-save.md](cloud-save.md) | Optional Firebase account — sign-in, Firestore profile sync, conflict resolution |
| [weather.md](weather.md) | Weather (dry / sandstorm / fog / storm / snowfall / night) — the `WeatherLibrary` table every condition is read from, how `LevelWeather` drifts and cross-fades it on the level, and the headlight cone |
| [snow-region.md](snow-region.md) | The Alps — the map's NE corner. The first region to influence HANDLING as well as look: per-surface grip overrides, deep snow you sink into and bog down in, frozen lakes you drive on, snowfall |
| [regions.md](regions.md) | `RegionLibrary` — region catalogue (look overrides per region). The level reads only `home`'s look, for its wheel particles and dust |
| [upgrade-catalogue.md](upgrade-catalogue.md) | `UpgradeLibrary` — the `EFFECTS` descriptor table and the `apply` pipeline that writes a car's `boosts` onto its config, plus the drive-mode resolver |
| [tuning.md](tuning.md) | `TuningLibrary` — free, reversible per-car handling tuning (grip / brake-bias / aero sliders) |
| [aero-parts.md](aero-parts.md) | Spoiler/splitter meshes tagged `_aero` in a car glb — hidden by default, revealed when the aero kit is enabled |
| [aero-lab.md](aero-lab.md) | `tools/aero_lab.html` + `crates/models/src/aero.rs` — design each car's rear wing (surface, struts, end caps) and front splitter, fitted to the body |
| [wheel-customization.md](wheel-customization.md) | Cosmetic wheel swap — any car's wheels on any owned car (free, ungated, texture-only) |
| [engine-swap.md](engine-swap.md) | `EngineSwap` + `car.gd::_apply_engine_swap`, plus the legacy owned-car `swapped_engine` read path and the engine-detune power knob |
| [damage.md](damage.md) | `DamageModel` — per-car HP, impact attrition, power/steer degradation, misfire + rev cap as HP falls; in free roam 0 HP gives up into the wreck page |
| [car-physics.md](car-physics.md) | Chassis, suspension, steering, braking, reset |
| [drivetrain-and-tires.md](drivetrain-and-tires.md) | Custom tire model, wheel spin, RWD/AWD/FWD |
| [wheel-input.md](wheel-input.md) | Racing wheel / force feedback plan status and the `viewer --pads` controller debug tool (`Pads.bat` in the Windows zip) |
| [suspension-geometry.md](suspension-geometry.md) | Per-axle caster/kingpin/scrub/trail/camber/toe curves vs travel, camber in the tyre, rack torque, wheel close-up tooling and the screenshot report |
| [engine-and-transmission.md](engine-and-transmission.md) | Torque curve, gearbox, clutch, rev limiter, auto-shift; `EngineLibrary` (`scripts/engine_library.gd`) — the catalog of real engines cars reference by id |
| [engine-audio.md](engine-audio.md) | Procedural engine sound synthesis |
| [sfx.md](sfx.md) | **One-shot sound effects — `Audio` autoload (`scripts/audio.gd`), `Audio.play_beep(...)`, the SFX bus. Read this before playing ANY sound; never hand-roll an `AudioStreamGenerator` at a call site.** |
| [music.md](music.md) | Interactive looping background music — `MusicSchedule` timing math, `MusicLibrary` catalogue, `MusicDirector` autoload (single-player polyphonic double-buffer), Music bus |
| [forced-induction.md](forced-induction.md) | Turbocharger (inertia-based shaft sim, boost, lag/anti-lag) + supercharger (stateless rpm-linear belt drive, rpm-scaled drag) — engine property, stock or fitted as `BoostLibrary` `turbo` / `supercharger` loot parts |
| [nitrous.md](nitrous.md) | Held-button torque multiplier with a per-stage tank — a loot part (`BoostLibrary` `nitrous`, `install_nitrous`), `EngineSim` delivery/drain, the violet HUD gauge, LEFT-Shift / joypad-X / mobile NOS input, and the all-hiss synth layer |
| [loot.md](loot.md) | **Parts** — `LootRules` (the parts catalogue, parts through the owned-car funnel, fitting rules) and `RestStopPage`, the level's Parts / Engine swaps / Tune pages |
| [world-session.md](world-session.md) | `WorldSession` (the profile's world block: seed and starter car), and the boot scene |
| [hud.md](hud.md) | `hud.gd` — speed / gear / rpm readouts, the Health / boost / nitrous / temperature gauges, and the debug readouts (H) |
| [loading.md](loading.md) | The loading screen and how `LevelView` loads the level behind it |
| [trees.md](trees.md) | The level's trees and bushes; `tools/tree_lab.html` procedural tree playground; `tools/groundcover_lab.html` opaque grass-tuft playground |
| [geo-pipeline.md](geo-pipeline.md) | `tools/geo/` scripts: fetch Welsh LiDAR, OSM and satellite for a real square, build a level editor save and a ground-cover mask |
| [buildings.md](buildings.md) | `tools/building_lab.html` — procedural cottages / huts / barns as one-mesh, one-atlas low-poly buildings; `crates/models` + `bake_buildings` + `LevelBuildings` put a level's buildings in the game |
| [shop-lab.md](shop-lab.md) | `tools/shop_lab.html` — procedural roadside car shop / tuning garage generated from a seed and a level `stock` list (cars on the forecourt, part props, sign, bunting) |
| [rally-runs.md](rally-runs.md) | `tools/racing_line_lab.html` — a random rally stage on Hafren at real road width with its racing line, for tuning `run_line_*` |
| [multiplayer.md](multiplayer.md) | Peer-to-peer lobbies (up to 4): room codes, Firestore-signalled WebRTC (`crates/net`), the host-run `Lobby`, shared stages, group stage results, other players as ghosts, spectating |
| [start-lab.md](start-lab.md) | `tools/start_lab.html` + `crates/models/src/start_lines.rs` — procedural rally stage start (baked into the level's buildings.json) (arch, start control, gazebos, tape, seeded sponsor adverts) laid out around a road of a given width |
| [rallies.md](rallies.md) | `LevelRallies` — the level's named rallies: spot finder (`tools/rally_spots.gd`), baked gravel pads, the active rally's start lines (solid) and crowds, the Dev rally picker |
| [level-ao.md](level-ao.md) | Fake ambient occlusion in the level view: a ground-darkening map round trees / buildings / log piles, bush-cover vertex shade, and base-darkening on trees, bushes, buildings and log piles |
| [level-streamer.md](level-streamer.md) | `LevelStreamer` (`scripts/level_streamer.gd`): the level's ground streamed in four levels of detail with collision under the car, under a strict frame budget, on worker threads |
| [stage-replay.md](stage-replay.md) | The cleared stage replayed on a loop before its results: recording, pose-fed playback through the real car tick, the five-shot director camera |
| [rally-runs.md](rally-runs.md) | The game mode: menu-only runs of timed stages on random road routes, opponent cars won by beating them, per-car bought parts, upgrade draft, `run_balance` report, delta HUD |
| [rust-game.md](rust-game.md) | The game crates (`config`, `ui`, `game`): what each owns |
| [rust-sim.md](rust-sim.md) | The Phase 4 simulation crates (`gdcompat`, `synth`, `level`, `terrain`, `engine_sim`, `physics`) |
| [neutral-format.md](neutral-format.md) | The Godot-free data files (`.bake.bin`, `.tapn` textures / scenes / fonts, resource JSON) in one zstd container, and the parity manifest the Rust reader is diffed against |
| [asset-importer.md](asset-importer.md) | `crates/import`: writes the `.tapn` files from the source assets listed in `assets.json` (glTF, textures, SVG, font, music) |
| [renderer.md](renderer.md) | The Rust wgpu renderer core: buffers, batches, GPU cull, slot pools, upload budget, texture upload, the WebGL2 (CPU-cull) fallback path |
| [level-editor.md](level-editor.md) | **The game world (default mode):** `level_view.tscn` (`LevelView`, `Scenes.WORLD`), which drives the Hafren level (`game.toml` `level_path`), and `tools/level_editor_lab.html` (2D/3D level editor) that authors it; its map (M), with discovery fog (`LevelDiscovery`) The lab's roads and ground run the game's Rust code through `crates/labs` (`tools/build_labs.sh`). |
| [spectators.md](spectators.md) | Roadside crowds (start/mid/end) — boids-style steering while upright, knocked into single-capsule ragdolls by the car; ghost to the car, not obstacles; `tools/spectator_lab.html` procedural stylised spectator generator |
| [tire-marks.md](tire-marks.md) | `TireMarks` — gravel ruts laid behind the wheels (per-wheel ribbon mesh, gated to the road, capped) |
| [wheel-dust.md](wheel-dust.md) | `WheelParticles` — cheap surface debris flung from the driven wheels under wheelspin (one CPU pool + MultiMesh, ring-buffered; per-particle colour/size/roll picks gravel clods, grass blades, or nothing on tarmac) |
| [dust-puffs.md](dust-puffs.md) | `DustPuffs` — opaque, flat-shaded low-poly dust clouds left behind the rear wheels on road (gravel-coloured on gravel, near-white on tarmac) (one blob mesh + MultiMesh; size/tumble in the instance basis; hidden near the camera; pops at end of life) |
| [engine-smoke.md](engine-smoke.md) | `EngineSmoke` — grey smoke puffed from the bonnet on each damage misfire (own small CPU pool + MultiMesh, grows & fades) |
| [exhaust-flames.md](exhaust-flames.md) | `ExhaustFlames` — backfire flame from each exhaust pipe on a rev-limiter bang and while nitrous delivers |
| [car-shadow.md](car-shadow.md) | `CarShadow` — the fake blob shadow laid on the ground under the player's car, fading with height |
| [car-lamps.md](car-lamps.md) | `CarLamps` — glowing head and tail lamp flares at each car's authored lamp centres; headlights with the night cone, tail lamps with it and under the foot brake |
| [camera.md](camera.md) | Camera modes: chase follow, bonnet hood, and photo mode free-fly |
| [card-carousel.md](card-carousel.md) | **Every menu is a card list** — `CardCarousel` (the side-scrolling card widget) and `CardUI` (`card_page` / `card_list` — build a menu from a list of entry dicts); which menus are cards and which are plain pages |
| [menus.md](menus.md) | Scene routing (`Scenes`), the pause menu, the rest-stop page and world pages, modals |
| [menu-navigation.md](menu-navigation.md) | **Keyboard / gamepad menu navigation — the `MenuNav` framework.** Focus, WASD/arrow/D-pad movement, back routing. Read this before adding or changing ANY menu: every menu must work on keyboard and controller, and that is a CLAUDE.md rule with a required nav test |
| [settings.md](settings.md) | **Adding or changing a persisted setting** — the one-module-per-setting apply-owner pattern (`*_setting.gd`), boot re-application, the shared `SettingsMenu` on the pause menu, and the developer-only pages |
| [modals.md](modals.md) | **Modals and confirms** — `ConfirmPopup`, the one-modal-at-a-time `MODAL_GROUP`, the scrolled-body / pinned-exit modal page shape, and `MenuNav.input_blocked` |
| [ui-design-system.md](ui-design-system.md) | `UITheme` + global theme — palette, pixel font, panel/button styling shared by every screen |
| [mobile-controls.md](mobile-controls.md) | On-screen touch buttons: steer/throttle/brake (phones/web) |
| [rendering.md](rendering.md) | PS1 shaders, dither post-process, materials, fog |
| [asset-pipeline.md](asset-pipeline.md) | Source art → PCK: texture import settings, the live/orphan car-texture trap, the 1024×512 sky-panorama house format, export exclude filters, PCK sizing |
| [car-scanning.md](car-scanning.md) | `tools/car_scan/` — walk-around video of a car → Apple Object Capture photogrammetry → low-poly textured body glb |
| [debug-tools.md](debug-tools.md) | Force-arrow visualization overlay |
| [adaptive-graphics.md](adaptive-graphics.md) | The level tunes its own draw distances, effects and resolution live to hold the frame rate; full-detail terrain kept under the car; the P overlay's adaptive page |
| [benchmark.md](benchmark.md) | The Hafren replay benchmark (`run_level_replay.sh`, `?replay=1`): record a drive, replay it and measure every frame; the report and the phone profiling loop |
| [controls.md](controls.md) | Full input map / key bindings |
| [testing.md](testing.md) | `cargo test`: where tests live, synthetic cars, tests that need the level bake |
| [determinism.md](determinism.md) | `RngStreams` — every random draw from a named stream seeded off one `--seed`, so replays repeat exactly |
| [release-pipeline.md](release-pipeline.md) | The `Release` workflow — cache gate, Cloudflare Pages (web), itch/Play/GitHub Pages/Firestore jobs, the `install-butler` composite action, secrets |
| [update-check.md](update-check.md) | Launch-time "a newer build is out" prompt for every NATIVE build (Play included — a testing track doesn't self-update) — `UpdateCheck`, the Pages-published `version.json`, per-store destinations, why web is excluded |

## Crate map

| Crate | Owns |
|-------|------|
| `app` | The game binary (`viewer`): native window, web page, the playing shell (`shell.rs`, `play.rs`), the replay benchmark, screenshot tools, the P overlay (`Perf`) |
| `game` | The game state and `Game::tick`: car, level, streamer, trees, crowds, camera, pages, HUD, runs, save and cloud (`features/rust-game.md`) |
| `ui` | Menu pages as plain data: layout, theme (`theme.rs`), focus and keyboard / pad navigation (`nav.rs`) |
| `config` | Tunables (`config/game.toml`), catalogues, and `Catalogue::apply_car` (a car's config and its physics geometry) |
| `physics` | Jolt wrapper, the car (`car.rs`), damage, tree falls, ragdolls; synthetic test cars in `testing.rs` |
| `engine_sim` | Engine, gearbox, clutch, forced induction, the tyre model (`drivetrain.rs`) |
| `synth` | Engine audio synthesis |
| `level`, `terrain`, `bake` | The level's terrain queries, ground-chunk building, and the offline level bake |
| `models`, `props` | Seeded model generators (buildings, shops, start lines, spectators, trees) and hand-built props |
| `render` | The wgpu renderer (`features/renderer.md`) |
| `platform` | Native vs web: files, storage, audio, input devices, workers |
| `net` | Multiplayer lobbies (`features/multiplayer.md`) |
| `assets`, `import` | The `.tapn` data format and the asset importer (`assets.json`; `features/asset-importer.md`) |
| `labs` | The game's code compiled to WASM for the browser labs in `tools/` |
| `gdcompat` | Godot-exact maths and RNG the port kept so saves and replays stay compatible |

**Code notes** ([code-notes/](code-notes/)): one page per crate holding what code comments used to say — what a value means, why something is done a certain way, outside constraints — listed by source file and symbol. The code has no comments (CLAUDE.md, "Comments"), so search here for a file's name before changing it: [app](code-notes/app.md), [bake](code-notes/bake.md), [engine_sim](code-notes/engine_sim.md), [game](code-notes/game.md), [labs](code-notes/labs.md), [models](code-notes/models.md), [physics](code-notes/physics.md), [platform](code-notes/platform.md), [render](code-notes/render.md), [terrain](code-notes/terrain.md), [ui](code-notes/ui.md).

Release / CI: `.github/workflows/deploy.yml`, `tools/build_viewer_web.sh`, `tools/build_rust_*.sh`,
`tools/build_viewer_ios.sh`, `tools/deploy_pages.sh`, `cloudflare/` ([release-pipeline.md](release-pipeline.md)).

> **Keep this current:** when you add or change a feature, update the matching
> file here in the same piece of work (see CLAUDE.md).
