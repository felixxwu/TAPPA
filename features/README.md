# Rally — Feature Documentation

This folder is the **agent-oriented overview** of the `rally` project. Each file
documents one feature area: what it does, where it lives, how the pieces fit
together, and which config knobs control it. Read this folder first to get
oriented before diving into source.

`rally` (TAPPA) is a small PS1-aesthetic **rally game** written in **Rust** (`crates/`).
**The game world is one authored level, Hafren Forest** (see [level-editor.md](level-editor.md)),
and the game is a run of stages on its roads ([rally-runs.md](rally-runs.md)).

The game began as a Godot project, deleted in December 2026; old GDScript can be read from git history
(`git log --all -- scripts/<file>.gd`).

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
| [configuration.md](configuration.md) | `config::Config` — every tunable in `config/game.toml`, the catalogues in `config/catalogue/*.json` |
| [save-persistence.md](save-persistence.md) | The save profile (`crates/game/src/save.rs`, `profile.rs`): owned cars, money, settings, the world keys, `profile.json` |
| [cloud-save.md](cloud-save.md) | Optional Firebase account — sign-in, Firestore profile sync, conflict resolution |
| [weather.md](weather.md) | Weather (dry / sandstorm / fog / storm / snow / night) — the `config/catalogue/weather.json` table, how the level drifts and fades between conditions, grip and headlights |
| [snow-region.md](snow-region.md) | Snow as a whole-map weather: the snowy look, per-surface grip, deep snow you bog down in |
| [regions.md](regions.md) | `config/catalogue/regions.json` — region look overrides; the level reads only `home`'s look, for its wheel particles and dust |
| [upgrade-catalogue.md](upgrade-catalogue.md) | Parts and upgrades in `config/catalogue/parts.json` and how `fitting::field` writes them onto a car's config, plus the drive-mode resolver |
| [tuning.md](tuning.md) | Per-car handling tuning, the last step of `fitting::field` |
| [aero-parts.md](aero-parts.md) | The rear wing and splitter a car shows when it wears the aero kit |
| [aero-lab.md](aero-lab.md) | `tools/aero_lab.html` + `crates/models/src/aero.rs` — design each car's rear wing (surface, struts, end caps) and front splitter, fitted to the body |
| [wheel-customization.md](wheel-customization.md) | How a car's wheels look: one shared tyre mesh sized and skinned per car |
| [engine-swap.md](engine-swap.md) | Engine swaps (a Garage part with a card page of your cars' engines, free roam's engine rows, the `swap:<car>` part) and the swap mass maths |
| [damage.md](damage.md) | `physics::damage::Damage` — per-car HP, impact attrition, bent wheels, misfire + rev cap as HP falls, the thermal chain and the wreck at 0 HP |
| [car-physics.md](car-physics.md) | Chassis, suspension, steering, braking, reset |
| [drivetrain-and-tires.md](drivetrain-and-tires.md) | Custom tire model, wheel spin, RWD/AWD/FWD |
| [wheel-input.md](wheel-input.md) | Racing wheel / force feedback plan status and the `viewer --pads` controller debug tool (`Pads.bat` in the Windows zip) |
| [suspension-geometry.md](suspension-geometry.md) | Suspension mounting points and per-axle caster/kingpin/scrub/trail/camber/toe vs travel, handling numbers that don't fit real mounts, camber in the tyre, rack torque, wheel close-up tooling and the screenshot report |
| [suspension-visuals.md](suspension-visuals.md) | The visible arms, springs, axles and driveshafts: seven generated types, how they follow the wheels |
| [engine-and-transmission.md](engine-and-transmission.md) | Torque curve, gearbox, clutch, rev limiter, auto-shift (`crates/engine_sim`); the engine catalogue cars reference by id |
| [engine-audio.md](engine-audio.md) | Procedural engine sound synthesis |
| [sfx.md](sfx.md) | **One-shot sound effects — `Audio::play_beep(...)` and the SFX bus. Read this before playing ANY sound; never open an audio stream at a call site.** |
| [music.md](music.md) | Interactive looping background music — `crates/game/src/audio/` (song table, timing maths, `MusicDirector`), the Music bus |
| [forced-induction.md](forced-induction.md) | Turbocharger (inertia-based shaft sim, boost, lag/anti-lag) + supercharger (rpm-linear belt drive, rpm-scaled drag) — stock or fitted as parts |
| [nitrous.md](nitrous.md) | Held-button torque multiplier with a per-stage tank — engine delivery/drain, the violet HUD gauge, the NOS input on keys, pad and touch, and the hiss synth layer |
| [loot.md](loot.md) | **Parts** — a car's record to its config (`fitting.rs`), fitting rules, and stunt pay |
| [world-session.md](world-session.md) | `Persist` and `Profile`: the saved world (starter car, pose, rally) and what happens at boot |
| [hud.md](hud.md) | `crates/game/src/hud/` — speed / gear / rpm, the health / boost / nitrous / temperature gauges, and the debug readouts (H) |
| [loading.md](loading.md) | How the game loads the level behind the loading cover, and what the cover shows |
| [trees.md](trees.md) | The level's trees and bushes; `tools/tree_lab.html` procedural tree playground; `tools/groundcover_lab.html` opaque grass-tuft playground |
| [geo-pipeline.md](geo-pipeline.md) | `tools/geo/` scripts: fetch Welsh LiDAR, OSM and satellite for a real square, build a level editor save and a ground-cover mask |
| [buildings.md](buildings.md) | `tools/building_lab.html` — procedural cottages / huts / barns as one-mesh, one-atlas low-poly buildings; `crates/models` + `bake_buildings` put a level's buildings in the game |
| [shop-lab.md](shop-lab.md) | `tools/shop_lab.html` — procedural roadside car shop / tuning garage generated from a seed and a level `stock` list (cars on the forecourt, part props, sign, bunting) |
| [multiplayer.md](multiplayer.md) | Peer-to-peer lobbies (up to 8, 4 on one screen): room codes, Firestore-signalled WebRTC (`crates/net`), the host-run `Lobby`, shared stages, group stage results, other players as ghosts, spectating |
| [start-lab.md](start-lab.md) | `tools/start_lab.html` + `crates/models/src/start_lines.rs` — procedural rally stage start (arch, start control, gazebos, tape, seeded sponsor adverts) baked into the level's buildings |
| [rallies.md](rallies.md) | The level's named rallies (`world_systems/rallies.rs`, `Game::set_rally`): the active rally's start lines and crowds |
| [level-ao.md](level-ao.md) | Fake ambient occlusion in the level view: a ground-darkening map round trees / buildings / log piles, bush-cover vertex shade, and base-darkening on trees, bushes, buildings and log piles |
| [level-streamer.md](level-streamer.md) | The level's ground streamed in four levels of detail with collision under the car, under a strict frame budget, on worker threads (`crates/terrain`, `crates/game/src/streamer.rs`) |
| [stage-replay.md](stage-replay.md) | The cleared stage replayed on a loop before its results: recording, pose-fed playback through the real car tick, the five-shot director camera |
| [rally-runs.md](rally-runs.md) | The game mode: runs of timed stages on random road routes, opponent cars won by beating them, per-car bought parts, upgrade draft, free roam, delta HUD; `tools/racing_line_lab.html` for the racing line |
| [rust-game.md](rust-game.md) | The game crates (`config`, `ui`, `game`): what each owns |
| [rust-spike.md](rust-spike.md) | Platform base: the physics, renderer and platform crates, the app entry points and the web build |
| [rust-sim.md](rust-sim.md) | The simulation crates (`gdcompat`, `synth`, `level`, `terrain`, `engine_sim`, `physics`) |
| [neutral-format.md](neutral-format.md) | The game's data files (`.bake.bin`, `.tapn` textures / scenes / fonts, resource JSON) in one zstd container, and the parity manifest |
| [asset-importer.md](asset-importer.md) | `crates/import`: writes the `.tapn` files from the source assets listed in `assets.json` (glTF, textures, SVG, font, music) |
| [renderer.md](renderer.md) | The Rust wgpu renderer core: buffers, batches, GPU cull, slot pools, upload budget, texture upload, the WebGL2 (CPU-cull) fallback path |
| [level-editor.md](level-editor.md) | **The game world:** the Hafren level (`game.toml` `level_path`) and `tools/level_editor_lab.html` (2D/3D level editor) that authors it, running the game's Rust roads and ground through `crates/labs` |
| [spectators.md](spectators.md) | Roadside crowds (start/mid/end) — boids-style steering while upright, knocked into single-capsule ragdolls by the car; `tools/spectator_lab.html` procedural spectator generator |
| [tire-marks.md](tire-marks.md) | Gravel ruts laid behind the wheels (`render::emitters` `Marks`, per-wheel ribbons, gated to the road, capped) |
| [wheel-dust.md](wheel-dust.md) | Grass blades flung from the driven wheels under wheelspin off-road (`emitters::WheelDebris`) |
| [dust-puffs.md](dust-puffs.md) | Opaque, flat-shaded low-poly dust clouds behind the wheels on road (`Dust`: gravel-coloured on gravel, near-white on tarmac) |
| [engine-smoke.md](engine-smoke.md) | Grey smoke puffed from the bonnet on each damage misfire (`EngineSmoke`) |
| [exhaust-flames.md](exhaust-flames.md) | Backfire flame from each exhaust pipe on a rev-limiter bang and while nitrous delivers (`Flames`) |
| [car-shadow.md](car-shadow.md) | The fake shadow laid on the ground under the player's car, fading with height (`Shadow::drape`) |
| [car-lamps.md](car-lamps.md) | Glowing head and tail lamp flares at each car's authored lamp centres; headlights with the night cone, tail lamps with it and under the foot brake |
| [camera.md](camera.md) | Camera modes: chase follow, bonnet hood, cockpit, and photo mode free-fly |
| [card-carousel.md](card-carousel.md) | **Card-list menus** — the side-scrolling card page (`pages::common::card_page`); which menus are cards and which are plain lists |
| [menus.md](menus.md) | The menu controller (`pages::menus::Menus`), the pause menu, button-order rules, popups, text input, the account page |
| [menu-navigation.md](menu-navigation.md) | **Keyboard / gamepad menu navigation — `ui::nav::Nav`.** Focus, WASD/arrow/D-pad movement, back routing. Read this before adding or changing ANY menu: every menu must work on keyboard and controller, and that is a CLAUDE.md rule with a required nav test |
| [settings.md](settings.md) | **Adding or changing a persisted setting** — the settings page, keys owned by their consumers, reading them back, and the Dev page |
| [modals.md](modals.md) | **Modals and confirms** — `pages::confirm` (`ConfirmSpec`), one modal at a time, the scrolled-body / pinned-exit page shape, `nav::input_blocked` |
| [ui-design-system.md](ui-design-system.md) | `ui::theme` — palette, pixel font sizes, box and button styling shared by every screen |
| [mobile-controls.md](mobile-controls.md) | On-screen touch controls (`game::touch`): six steer/throttle/brake schemes, tilt steering, the web portrait gate |
| [rendering.md](rendering.md) | PS1 look: low resolution, dither post-process, materials, fog |
| [asset-pipeline.md](asset-pipeline.md) | Source art → shipped bytes: import settings, texture sizing, the sky-panorama format, what is left out of a build |
| [car-scanning.md](car-scanning.md) | `tools/car_splat/` — walk-around video of a car → Gaussian splat → hand-modelled low-poly body → textured from the frames → game glb. Run it with the [car-from-video skill](../.claude/skills/car-from-video/SKILL.md) |
| [debug-tools.md](debug-tools.md) | The H debug view (force arrows, grip readouts) and other in-game debug aids |
| [adaptive-graphics.md](adaptive-graphics.md) | The level tunes its own draw distances, effects and resolution live to hold the frame rate; full-detail terrain kept under the car; the P overlay's adaptive page |
| [benchmark.md](benchmark.md) | The Hafren replay benchmark (`viewer --replay`, `?replay=1`): record a drive, replay it and measure every frame; the report and the phone profiling loop |
| [controls.md](controls.md) | Full input map / key bindings |
| [testing.md](testing.md) | `cargo test`: where tests live, synthetic cars, tests that need the level bake |
| [determinism.md](determinism.md) | Seeded random streams (`gdcompat::streams`) — every random draw from a named stream off one seed, so replays repeat exactly |
| [release-pipeline.md](release-pipeline.md) | The `Release` workflow — cache gate, Cloudflare Pages (web), itch/Play/GitHub Pages/Firestore jobs, the `install-butler` composite action, secrets |
| [pwa-offline.md](pwa-offline.md) | Web build as an installable, offline-capable app: the service worker (`web/game/sw.js`), the install chip (`web/game/pwa.js`), what the deploy script precaches |
| [update-check.md](update-check.md) | "A newer build is out" check for native builds, **not wired up today** — what is missing, the Pages-published `version.json`, per-store destinations, why web and iOS are excluded |

## Crate map

| Crate | Owns |
|-------|------|
| `app` | The game binary (`viewer`): native window, web page, the playing shell (`shell.rs` and `shell/`, `play.rs`), the replay benchmark, screenshot tools, the P overlay (`Perf`) |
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
