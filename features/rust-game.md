# Rust game crates

What the game crates own and how a tick and a frame run. The headless crates are `config`
(+ `config_derive`), `ui` and `game`; `platform`, `render` and `app` add the window, GPU,
audio and browser. `tools/dep_guard.sh` keeps the headless crates free of GPU, window,
audio and browser dependencies.

- `config`, `config_derive`: tunables, catalogues, car setup ([configuration.md](configuration.md)).
- `ui`: layout, widgets, focus and menu navigation.
- `game`: `Game`, its tick, the world systems, pages, HUD, profile, save and cloud.
- `app`: the frame loop, the viewer (loading and drawing the world), the shell (menus and
  overlays on screen), play, replay and the command line.

Tests: `cargo test --release -p game -p ui -p config` ([testing.md](testing.md)). Level
tests need `tools/levels/hafren_5km.bake.bin` and skip without it.

## Reporting problems

A browser drops stderr, so code that runs in the web game reports a problem with `platform::warn` (stderr natively,
`console.warn` on web), not `eprintln!`. `game` can't depend on `platform`, so it calls `log::warn`
(`crates/game/src/log.rs`); the web entry point (`crates/app/src/web.rs`) points that at `platform::warn` with
`game::log::send_warnings_to`. Never log tokens, emails or save contents.

## input

`crates/game/src/input/`. No platform dependency, so device names cross the boundary as strings.

- `table.rs`: the actions (name, deadzone, default events, index consts like `ACCELERATE`).
  It is the source of the actions and their default bindings.
- `bindings.rs`: bindings use Godot's numbering (keycodes, joypad button/axis indices) so
  saved `input_bindings` from older saves still load. Tables: Godot keycode <-> DOM key
  code (`code_to_godot_key`), button/axis index <-> the Debug names of platform
  `PadButton`/`PadAxis` (stick Y is sign-flipped), `describe`, and the saved form (`Dict`,
  `Bindings`; the profile layer converts to JSON). Tests are in this file.
- `remap.rs` (`Remap`): `events`, `rebind`, `reset_defaults`, `current_event`,
  `slot_for_event`; only `REBINDABLE` actions honour overrides; an unparseable saved slot
  becomes empty.
- `actions.rs` (`Input`): feed `key` / `pad_button` / `pad_axis`; read `pressed`,
  `strength`; two edge latches, `take_tick_edges` (sim tick) and `take_frame_edges`
  (menus), so a tap shorter than a tick is still seen. Reset and shift bits carry in `TickInput` slot 10 until a tick reads them (`Play::take_input`).

## game: `Game` and its tick

`crates/game/src/`: `lib.rs` (`Game`), `tick.rs` (`Game::tick`, `Game::tick_replay`,
`TickInput`), `trace.rs` (`audio_row`, `final_save`, scripted steps through the
`ActHost` trait), `replay.rs` (`Recording::parse` decodes a `.rec` file, Godot's
`store_var` encoding that the existing recordings use, formats 1 and 2).

- `TickInput` is the 11-float row (10 strengths plus a just-pressed bitmask); `.car()`
  hands it to `physics::car::CarInput`.
- `Game::tick` (skipped entirely while paused), in order: `run_script` (due `{tick, do, args}` steps through `trace::act`), `feed_pose`,
  `step_snow` (`tick_snow`: snow drag and depth from `Game::set_snow`; the deep-snow ground
  lift is `terrain.wgsl`'s vertex shader, its depth set by `render::params::set_weather`),
  `step_flyover`, `stream_world`, `Felled::step`, `step_spectators`; then, unless a stage
  replay is playing (`tick_playback` + `step_weather` instead), `step_car` (`Car::tick`,
  then `after_car`), `step_chase_camera` (unless spectating), `step_weather`,
  `step_road_recovery`, `tick_run`, `lobby_tick`.
- `Profile` (`profile.rs`) owns money, owned cars and the settings; new save state goes there.
- Tests: `crates/game/tests/game.rs` (scripted steps, `Game::load` on the
  real level, W drives forward on flat ground, `.rec` decoding).

### Save and cloud

`save.rs` works over the `Store` trait (`get/set/remove` of strings; `MemStore` in tests,
the app adapts `platform::Storage`): `load_or_new` (primary, `.tmp`, `.bak`, default;
`.corrupt.bak` / `.newer.bak` copies), `migrate`, `sanitise`, `write_profile` (rolls
`.bak`). `Profile.doc` is the whole profile JSON. The save folder is
`platform::storage::save_dir()`, Godot's `user://` folder, so saves made by the old game
still load.

`persist.rs` (`Persist`) is the glue the playing game uses: `start(&mut Game, page_query)`
loads the save and applies progress, `frame(&mut Game, now)` writes changes (debounced) and
ticks `Cloud`, `flush` on close/pause/hidden, `open_link(url)` for an app link. Settings keys:
`level_money`, `level_cars`, `level_car` (the owned record of the driven car) and
`level_rally`; `RETIRED` keys are erased by a new game. `Persist::saved_car` /
`starting_car` choose the car before the `Game` exists.

`cloud/`: `Cloud::new(Rc<dyn Transport>, Rc<dyn Store>, Config)`, the app implementing
`Transport` over `platform::http` (`app/src/link.rs`: `HttpTransport`, `PlatformStore`).
The async logic (`auth.rs`, `sync.rs`, deletion in `mod.rs`) is polled once per
`Cloud::tick(&mut Profile, now)` by a no-op-waker executor (`net.rs` `Tasks`); time is
injected, there are no threads. Results arrive as `Op<Out>` (`take`) and `Event`s
(`take_events`). `Config::with_emulators_from_env` reads the `FIREBASE_*_EMULATOR_HOST`
vars. `Cloud::open_link(url)` finishes a sign-in from any URL carrying `oobCode=`
(`take_page_query` reads and clears the web page's). Tests: `crates/game/tests/{cloud,save,persist}.rs`.
See [cloud-save.md](cloud-save.md).

### Game::load and what Game owns

`load.rs`: `Game::load(&LevelFiles { bake, level, buildings }, Config, &CarSetup, Spawn,
seed)` builds the whole game headless. `Game` owns the physics world with the static
scenery (`world::scenery`, incl. log piles and the edge wall) and the car
(`Car::spawn_from`), `Streamer` (ground meshes plus the heightfield bodies in
`level.ground`), `Trees`, `Fences`, `Bushes` (physics only), `cover::Cover` (the drawn
tufts: `Cover::stream` builds 32 m tiles with `terrain::placement::placements` within
`ground_cover_far_reach`; test `crates/game/tests/cover.rs`), `trees::Felled`,
`spectators`, `ChaseCamera` + `CameraManager`, the three configs (`authored`, `config`,
`fitted`; [configuration.md](configuration.md)), `Catalogue` and `Profile`.

`stream_world` runs every tick centred on `focus` (the flyover, a watched player, or the
car) while `guard_collision` keeps ground under the car; it derives the planner clock from
`tick_no` (never wall time). With `Game::stream_out` set, `stream_world_at` queues
`build_jobs::Work` (ground, tree hitboxes, ground cover, bushes) for the app to run on `platform::Workers`, and results come back through
`Game::stream_done`, finished at the start of the next tick.

The driven car follows `level_car_id`: `sync_car` (called from `LocalPlayer::sync_loads`, `local_player.rs`, every frame) notices a
different id, loads `viewer::load_car_source` + `game_loop::load_setup` and swaps the drawn
car (`World::set_car_source`) and the physics car (`Game::swap_car`: spawns the new one where
the old stood, retargets the chase camera, bumps `Game::car_swaps`, which makes
`World::run_game_effects` replace the `Effects`). Parts, tuning and the engine swap are
`fitting.rs` ([tuning.md](tuning.md)).

## camera

`crates/game/src/camera/`. `chase.rs`: `ChaseCamera::tick(&Target, LookInput, dt)` takes
the car's transform, velocity, half length, nitrous and wheelspin and leaves `transform` +
`fov`. `ChaseParams::from_config` reads the `chase_*`, `shake_*`, `follow_*` and
`smoothing` keys. Free look: `look_by`, `mouse_motion`, `touch_*` and the stick in
`LookInput`; a swivelled view stays put while the car is stopped. The shake is deterministic
sines (no RNG). `manager.rs`: `MODES`, `cycle`, `set_mode`, `activate_current(saved)`,
`bonnet_view`; the caller saves `mode() as i64` under `SETTING_KEY`. `Game::view()` is the
active camera's `View` (replay, spectate or flyover first).

Input: `Game::look_stick` (the angle the `look_*` actions point at, `Input::look`), `Game::look_mouse(dx,
may_look)` from `play/controls.rs` (on wasm only while the left button is held, `Player.mouse_down`),
and touch look through `Game::look_touch_pressed/drag/released`. The orbit camera round a parked car and
photo mode are in `shell/` (below).

## world

Physics side: `physics/src/statics.rs` builds `StaticBody`s (`building`, `shop`,
`log_pile`, `edge_wall`, `obstacle_parts`); `physics/src/contacts.rs` fills
`Car::snapshot`'s `last_contacts` when `record_contacts` is on. Game side:
`world.rs` `scenery(bake, level, buildings)` collects everything solid except trees,
fences and bushes; `log_piles.rs` reads the level's `logPiles`; `trees.rs` is the felling
animation (`Felled::knock_down` / `step`, `topple_axis`, tilted by `fall_curve.rs`'s `fall_angle`; the collision box is
removed by `physics::Trees::fell`); `crowd.rs` is a spectator group's steering
(`Group::step`, force functions, `knock_launch`).

- `spectators.rs`: `Spectators::tick` (refresh every 0.5 s with spawn/despawn distances,
  `step_group`, knocks to `Ragdolls::spawn` with `knock_launch`, `soft_drag` per knock,
  ragdolls retired behind the car), `figures(ground)` and `fallen(gw)` for the renderer.
  `Models::from_buildings` reads the capsule size and foot offsets from the spectator entries of
  the level's `.buildings.bin` (`SharedLevel::build` in `load.rs`). See
  [spectators.md](spectators.md).

### Start lines

`Game::set_rally(name)` is the one entry point (the saved `level_rally` setting restored by
`Persist`, the trace `set_rally` step); see [rallies.md](rallies.md). `Game::show_lines`
records each line in `LevelState::active` (`world::LinePose`, built on its ground by
`world::dress_line`) for the renderer and feeds `rallies::crowd_defs` to
`Spectators::set_extra`; start/finish lines have no colliders. A run passes its stage number, so the "SS n" board at both ends
names the stage being driven; a rally's own lines have no stage and keep a seeded number. `world::rally_lines` picks each end of the named rally.

Drawing: `viewer/layout.rs` `Layout::sync_lines` turns `LevelState::active` into one instance per
line (two rewritable meshes filled by `show_line`, with coarse levels, so two draw calls
per rally). Sign text: `world::line_signs` turned into `render::Sign`s by
`Shell::sync_signs` (rebuilt only when the signs change) and drawn by
`render::labels::LabelPass` as glyph quads in the sign's plane (`glyph_quads`, 6 cm off the
surface), nearest-texel atlas reads with alpha cut, depth-tested and depth-written in the
main pass, so hills and cars hide it. All signs are one mesh and one draw call
(`LabelPass::upload` copies only signs that pass `labels::visible`: facing the camera,
within `REACH_M`); no shadow. Fence banners and gazebo valances with a designed picture have no label (the picture carries the sponsor's name; `start_lines::sponsor_face`). Shop signs use the same path: `world::shop_labels` bakes every
`kind: "shop"` entry's `texts` into world-space `Label`s once at load
(`LevelState::shop_labels`).

## streamer

- `crates/terrain/src/planner.rs`: the pure planner (`Planner`, `PlanSettings`): per-chunk,
  per-tile and per-horizon-block flags plus a priority queue of jobs, driven by a focus
  point, a velocity and a clock in µs. `plan` (rings, hysteresis, the collision block, the
  near-tile corridor, restitching, `plan_horizon`), `apply_rings`, `rush_collision` /
  `guard_collision`, `run_due`; `complete(id)` attaches a
  finished build; `settle` finishes the whole queue. Drops are queued in `changes` for the
  owner. Notes per symbol: [code-notes/terrain.md](code-notes/terrain.md).
- `crates/terrain/src/placement.rs`: `placements` (tuft transforms per `<id>:<layer>`,
  near and far), `build_tuft`, `build_far_bush`.
- `crates/game/src/streamer.rs`: `Streamer` owns a `Planner` and an `Arc<Terrain>`. `tick`
  replans and returns `Work` items (`Send`), which the app runs on `platform::Workers`;
  `finish` takes a result at a tick boundary and attaches mesh, collision and recut holes.
  `settle` builds everything on the calling thread. `game` never spawns threads itself.
- Tests: `crates/terrain/tests/planner.rs`. See [level-streamer.md](level-streamer.md).

## World systems

`crates/game/src/world_systems/`: `mod.rs` (`WorldSystems` state and the `impl Game` steps),
`activity.rs` (`Activity`: in the menus, roaming or in a run, and the run's view),
`connection.rs` (`Connection`: not connected, connecting, failed, or in a lobby with the other players' cars),
`weather.rs`, `roads.rs`, `loot.rs` (engine-swap mass maths), `rallies.rs`, `stunts.rs`,
`run/` (rally runs, [rally-runs.md](rally-runs.md)). Tests:
`crates/game/tests/world_systems.rs`.

- `after_car`: free roam's `roam_tick`, felled trees to `Felled::knock_down`, impact damage,
  a give-up starts a wreck.
- `step_weather` (`tick_weather`, `show_weather`: config, tyres, crosswind), `step_road_recovery`
  (`tick_road_recovery`: stuck / off-road / void timers, `reset_to_road`; throttle held at a standstill
  counts as stuck, but not with the brake also held, which is a burnout, nor in neutral or with the clutch
  pressed (`Engine::in_gear`), nor while a stage's countdown holds the car; a car that is done with its
  stage is never put back, by the timers, the button or the pause menu). `LiveHud::paint`
  shows `chrome::off_road_text` once `systems.attempt.off_road_s` passes `off_road_warning_after_s`
  (`Game::off_road_hud`; nothing while wrecked or spectating).
- `Game::respawn_at_spawn` puts the car on the bake's spawn pose (`level::Bake::spawn_pose`:
  the first spawn node, facing the second).

### Wreck

`Game::load` and `swap_car` turn `Damage::thermal` on, so 0 HP (impact or overheating)
counts a give-up; `after_car` then kills the engine and starts `systems.attempt.wreck_s`, the seconds since the wreck (`None` when not wrecked). Once the
car is driverless (`wreck_page_delay_s`, watched from outside until then, [camera.md](camera.md)), `Shell::wreck_step` opens `Menus::open_wreck`
(`pages/wreck.rs`); it closes the page when the car is no longer wrecked. That page does not
pause the game. See [damage.md](damage.md).

## Shell logic

`crates/game/src/shell/`: `fps.rs` (default cap, `resolve_auto` and `wait_ms` for the frame budget),
`update_check.rs` (`Check::start(&dyn Transport, build)`, over the same
`cloud::net::Transport`), `photo.rs` (`PhotoCamera`: look, zoom, flight, range clamp) and
`orbit.rs` (`Orbit`, the orbit camera).

## Audio

`crates/game/src/audio/`: `Audio` (beeps, bus volumes, queued commands, the trace `audio`
row), `music_director.rs`, `schedule.rs`, `library.rs` (song table), `buses.rs`,
`engine_feed.rs` (`local_frame`), `synth_config.rs` (`synth_config`: the app's
`Sound::frame` sends a fresh `Synth` whenever the car, engine or parts change the sound
settings, read from `Game::fitted`). Pure state: no threads, no device. The app calls `Audio::update(now,
Context)` and `Game::update_engine_audio(camera)` per frame, then sends `take_commands()`
and `take_engine_frame()` to the audio thread. The loading page counts as a menu, so the
first song at launch is a menu song.

The audio thread side is `synth::mix` (`Slot` seqlock for the engine frame, `ring` SPSC
command ring, `Mixer`) driven by `platform::audio` (`open` = cpal on desktop, AAudio
on Android (`ndk`), none on iOS yet (`open` returns an error); `detached` for tests; when the device goes away,
`audio_device.rs` moves the same `Mixer` to the new default output; `decode_ogg` = lewton, run on `Workers`). On web, `open`
runs the `Mixer` on a rayon worker that keeps a ring in shared wasm memory ahead of the
speaker, and an AudioWorklet (`web::start_audio` in `audio.rs`) copies it to the output.
See [engine-audio.md](engine-audio.md), [sfx.md](sfx.md), [music.md](music.md).

## ui crate

- `crates/ui`: GPU-free. `theme.rs` (palette, `px`, `BoxStyle`, `mark_selected`,
  `LINE_SPACING`), `stretch.rs` (`logical_size`, `mirror_inset`, `frame_stretch`, `safe_insets`, `safe_shift`,
  `design_height_for`, `benchmark_window_size`, `device_scale`, `pixel_frame`),
  `text.rs` (`FontMetrics` from `assets::font`; sizes are a multiple of `FONT_SIZE`),
  `layout.rs` (`Tree` arena: anchors, VBox/HBox, Margin, Panel, Center, Scroll, Label and
  Button min sizes resolved to exact rects; a Scroll reserves `SCROLLBAR_W` only on
  overflow), `nav.rs` (`Nav::attach/update/handle`, `input_blocked`, `Tree::modals`, scroll
  follow via `Tree::dirty_layout`, `Opts::order`, `PageDef` + `verify_pages`), `draw.rs`
  (`paint` -> `DrawList` of `Quad`s, scroll clipped on the CPU).
- UI text is pixel-aligned on the window: `Shell::attach_surface` makes the UI pass draw
  onto the window surface after the blit at an integer device scale (`device_scale`: window
  height / 720, rounded, min 1), so Jersey 10 stays crisp. `DrawList::text` rounds the
  origin and every glyph rect. Tests: `crates/ui/tests/ui.rs`
  (`text_quads_sit_on_whole_pixels`, `ui_frame_is_an_integer_device_scale`).
- Pages are registered in `game::pages::registry()` and checked by `verify_pages` in a test
  ([menu-navigation.md](menu-navigation.md)).

### hud

`crates/game/src/hud/`, logic only (no GPU, no clock; callers pass `dt`) plus quad painting
through `ui::DrawList`. The whole map shows from the start.

- `map.rs`: shared minimap/map types and colours, and `MapView` (world/screen conversion, fit
  zoom). `map_page.rs`: the full-screen map's state and input (`MapPage`, `MapInput`).
  `minimap.rs`: `home_rect`, `Minimap::refresh`, `route_due`, `MinimapCfg`.
  `minimap_paint.rs`: `MapData::new` (its buildings, farmsteads and shops come from
  `world::building_footprints`, the baked list), `paint_picture` (the north-up picture), `snap_road`,
  `warp` (the heading-up disc).
- `route_arrow.rs`: `nearest_point`, `next_junction`, `ahead`, `ARROW_MESH`, `rows` /
  `corners`. The arrow is a real 3D mesh, one prop draw (`PropsSource::arrow`, `viewer/load.rs`
  `arrow_mesh`), posed each frame by `Nav::arrow_rows` -> `Shell::arrow_rows` ->
  `World::set_arrow`, so buildings hide it.
- `nav.rs` (`Nav`): the sat nav along the rally stage's route (minimap line, junction arrow,
  `left_m` shown by `chrome::paint_minimap_readout`, which shows the money when there is no
  route).
- `live.rs` (`LiveHud`): composes the minimap and `Nav`; the minimap picture is repainted on
  a worker through `take_job` (`repaint_minimap`).
- Full-screen map (`hud/map_page.rs`, `app/src/map_input.rs`, `LiveHud`): opened from play
  with M / Select or the pause menu's Map row (which closes the menu and raises the map), but
  never during a run, where its teleport would skip road (`Game::can_open_map`); the
  game pauses while it is up (`Shell::holds_input`). `MapPage` stores the view in screen
  pixels per metre: wheel zooms around the pointer, `+`/`-` and shoulder buttons zoom around
  the centre, the right stick zooms (`MapPage::zoom_held`, up zooms in), two-finger touch
  pinches (`MapPage::pinch_by`), a drag and held WASD / arrows / D-pad / left stick pan at
  600 px/s (`MapTouch::pan_dir` -> `MapPage::pan_held`); the
  bottom-left `< Back` button (`chrome::map_close`) and Esc / East / M / Select close it.
  The pointer (mouse or tap) is the cursor, dropped back to the screen centre on reopening or
  on stick or held-key pan and stick zoom; the aimed world spot snaps to `MapData::snap_road`
  and the map draws a ring there, while the Settings → Dev "Teleport anywhere" toggle
  (`dev_teleport_anywhere`, `LiveHud::teleport_anywhere`) makes it land exactly under the
  pointer. A click, tap or Enter / A sends `MapOut::Teleport` and `Game::teleport_to` places
  the car on the road, facing along it the way nearest the car's current heading
  (`Game::place_car_on_road` -> `level::Bake::road_pose`), mended when roaming. While open, `LiveHud::map_picture` paints a `MapShot` at
  the screen's resolution with a `MAP_MARGIN` beyond the view and repaints on a worker when
  panning leaves the margin (`MAP_LEAD`), zooming stretches past `MAP_STRETCH`, or the view
  comes to rest at another zoom (`MapShot::stale`); the old picture slides and scales until
  the new one arrives. The picture clears to transparent past the level edge so the dimmed
  game shows through. Tests: `hud::map_page`, `hud::live`, `app::map_input`.
- `banner.rs` (`Banner::paint`), `dial.rs` (`Dial::paint`), `hud.rs` (gear/boost/grip texts,
  `corner_index`, gauge tints, `Hud::update_damage`), `chrome.rs` (pause button, money and
  level boxes `paint_money`, the round minimap `paint_minimap` uploaded by
  `render::UiPass::set_image`, `ui.wgsl` mode 2). `TOGGLE_MAP` (M / Select) opens and closes
  the full-screen map.
- Tests: `crates/game/tests/hud.rs`.

## Menu pages

`crates/game/src/pages/` holds the menu pages on `ui::Tree` (see
[menu-navigation.md](menu-navigation.md), [menus.md](menus.md)).

- On a page with a card row, `Shell` handles the pointer: a drag slides the row and snaps on
  release (a step past `card_carousel_drag_step_fraction` of a card, `Page::end_drag`), a tap centres a card or
  presses the centred one (`Page::card_at`/`select_card`), and every nav move runs
  `Page::sync_carousel` so the row slides through `Glide`, stepped by `Shell::glide_tick`.
- Slider rows: `pages/common.rs` `slider_row`.
- Menu touch (`Menus::pointer_down/move/up/wheel`): a tap on a `Kind::TextField` opens
  its text page ([menus.md](menus.md), "Text input"), and `Player::sync_keyboard` raises the on-screen keyboard for
  `Shell::typed_text`; a press inside a
  `Kind::Scroll` starts a `ScrollDrag` that scrolls past 8 px and cancels the press; the
  wheel scrolls the first scroll list. `SettingsModel::touch` hides the keyboard-only "Key
  bindings" entry. Photo mode with touch controls shows `chrome::photo_exit` and
  `photo_shoot`, hit-tested in `Shell::photo_input`. Tests: `game/tests/pages.rs`
  (`tapping_a_text_field_starts_editing_it`,
  `dragging_a_settings_list_scrolls_it_without_pressing_what_was_under_the_finger`,
  `key_bindings_entry_is_hidden_on_touch`); `chrome.rs`
  (`photo_buttons_sit_inside_the_safe_area_and_apart`).
- On-screen keyboard (`platform::soft_keyboard`): Android native asks the OS. The web build draws its fields on a
  canvas, which a phone browser never opens a keyboard for, so `soft_keyboard.js` keeps an invisible `<input>` that
  takes the focus while a field is edited. Its whole text arrives as `DeviceEvent::SoftText` (phone keyboards send no
  usable key events), its Enter as `SoftDone` and Escape as `SoftCancel`. Native iOS has no on-screen keyboard yet.
- New players: everyone owns the default car (`level_car_id`, `persist::give_starter_car`)
  and `Game::respawn_at_spawn` puts it at the spawn.
- Wipe progress (Settings > Account and progress > Reset progress): the confirm popup (default and Back = Cancel);
  "Wipe everything" queues `account::Cmd::Wipe`, run as `Persist::new_game`: erases the
  progress settings and `RETIRED` keys, `Profile::reset_new_game`, resets the live `Game`
  (default car from `authored`, `fitting::start`, `respawn_at_spawn`) and uploads the empty
  save over the cloud copy. It sets `Persist::wiped`; once the cover is down it sets
  `Persist::reboot` and `Player::frame` restarts like a fresh launch (`Shell::reboot` zeroes
  `run_rev`). See [cloud-save.md](cloud-save.md). Test: `pages.rs`
  `wipe_progress_asks_first_and_only_the_second_button_wipes`, `persist.rs`.
- Dev page (Settings > Dev, offered by `Shell::offer_dev`): Add £`DEV_MONEY_GRANT`
  (`Game::dev_add_money`), Weather
  (`Game::dev_force_weather` sets `systems.forced_weather` until the next stage sets its
  own) and Dev mode (the `dev_mode` setting; on adds every catalogue car to the collection).
  With Dev mode on, F during a stage puts the car on the finish (`Game::dev_finish_stage`), and
  F in the rally pick wins the highlighted rally (`Game::dev_win_rally`: stage pay, victory bonus and car).
  `SettingsModel::dev_status` shows what the last action did. Tests: `pages.rs`
  `the_dev_buttons_return_their_effects_and_weather_steps_through_the_pool`, `run_level.rs`.
- Colours: money is always yellow (`theme::MONEY` / `Role::Money`), the player's level light
  blue (`theme::LEVEL` / `Role::Level`); set `Entry.role` / `header_roles` on pages.
- Car cards show a rotating 3D car: see [card-carousel.md](card-carousel.md)
  (`render::preview`, `ui::Kind::CarPreview`, `shell.rs` `render_previews`).

## UI shots

- `viewer --ui-shot=<name|all> [--out=<dir>] [--size=WxH] [--software]` (`crates/app/src/ui_shot.rs`,
  `names()`) renders the real page builders and HUD headlessly at 1280x720 (or `--size`: 400x720 is a narrow window, 1200x540 a wide phone) over a flat
  colour, through `Present` so the bloom shows; `hud_states` poses the dials (`paint_hud`). A name not in `names()` is an error that
  lists the valid ones. The resume, failed and lobby waiting pages come from a real `Game` put in that state (`game_page`). See `names_for`, tested in `crates/app/tests/ui_shot.rs`.
- Card icons: `ui::Kind::Icon`, packed under the glyph atlas by `FontMetrics::add_icon`
  (loaded in `app::shell::load_font` from `icons/cards/*.png.tapn`; the names are
  `game::pages::common::CARD_ICONS`, the same set as `assets.json` lists, guarded by
  `tests/pages.rs` tests). The font atlas holds the 18 px and 36 px glyphs
  (`FontMetrics::glyph(c, mult)`).

## app: frame loop, play and replay

`crates/app/src/`: `game_loop.rs`, `present.rs`, `viewer.rs` (and `viewer/`), `play.rs` (and `play/`), `shell.rs` (and `shell/`),
`main.rs` (command line, options read by `args.rs`).

- `game_loop::Clock` is the fixed 60 Hz accumulator: whole ticks per frame, at most
  `MAX_TICKS_PER_FRAME`, a bigger backlog is dropped. `run_frame` runs the due ticks (none
  while paused) then always calls `present`. Tests in `game_loop.rs`.
- `present::frame(gpu, world, game, target, seconds, ui)` draws `Game` state
  (`World::draw_game`: camera from `Game::view()`, car pose, ground from the streamer,
  effects from `game_effect_inputs`), else no scene, then the UI at logical size.
- Play: `viewer --play [--windowed] [--frames=N] [--screenshot=file] [--autodrive]
  [--assets=] [--levels=] [--car=]` (`play.rs`) opens a vsynced window (borderless fullscreen
  on desktop unless `--windowed` or `--frames`). Controls come from the action table and the
  saved `input_bindings` (`LocalPlayer::sync_bindings` re-reads them every frame). Pause and map
  are opened by `Shell` on Escape/Start and M/Select. Each frame: `Clock` + `run_frame`, then
  `Shell::prepare`, `present::frame`, `Sound::frame`. `--frames` quits after N frames and
  prints ticks, speed and position. It reads and writes the real save, so an unattended run needs its own:
  `HOME=<scratch folder> viewer --play --autodrive ...` (macOS).
- F9 in play (`save_snapshot`) writes `snapshots/<unix seconds>/`: `state.json` (the
  viewer's `--state=` input), `state.txt` (tick, car transform, velocities, wheels),
  `inputs.txt` (recent `TickInput`s, one line per tick) and `screenshot.png`.
  `--play --inputs=<snapshot>/inputs.txt [--cam=side]` replays a snapshot's inputs from a
  fresh start (menus are not in the log, so it is not exact); an unreadable file stops with an error naming its path (`start_play`); `--spikes` prints every frame
  over 25 ms (or whose gap since the last frame is over 25 ms) with the whole period (its real length, not the 250 ms the simulation step is capped at) split into the fps-cap sleep, the input section, time outside the frame (event loop / the OS) and the force feedback send, then the frame's own sim split and the draw+present time broken into encode, surface acquire (vsync wait), queue submit and present (`present::Timing`). The per-frame debug log (`build/debug/run-*.log`) carries the same `period_ms`, `slept_ms`, `pre_ms`, `ffb_ms` and `outside_ms`. See [debug-tools.md](debug-tools.md).
- Replay benchmark: `viewer --replay [--rec=] [--ticks=N] [--fixed] [--software] [--out=]
  [--label=]`; web `?replay=1&full=1` ([benchmark.md](benchmark.md)). `replay_game` loads
  `Game` from `GameFiles` (`benchmark/runs/hafren.rec` and the level files) with `pose_feed`
  on. The report is `Perf::report` (`perf.rs`).
- Loading is parallel: `platform::load_many(&paths)` starts every fetch in list order and
  returns the results in order (on web a dropped download is retried in `platform::load`); `platform::join2` overlaps two futures. `viewer::load_car_as`
  fetches the level and car files in one batch; `play/startup.rs` joins it with `Shell::load`.
- Streaming in play: `LocalPlayer::pump_streaming` runs `Game::stream_out` work on `Workers`;
  `World::settle_game` uploads the first chunks. `Renderer::frame` keeps a CPU mirror of the
  instance table and uploads each frame's changes in one staging buffer, copied on the GPU to each
  cluster of nearby slots (`apply_all`, `CLUSTER_GAP`), under a budget, and the viewer builds at most
  `LIVE_PER_FRAME` new instances a frame. The live set's keys (`stream.rs` `Keys`) hash with
  foldhash and are held in two parts: ground cover, which is handed only the tufts that came or
  went (`Live::swap`), and everything else, compared as a whole when it changes (`Live::retarget`).

### Scripts and web

- `./rust_start.sh` and `./web_start.sh` run on macOS, Linux and Windows (Git Bash). They
  call `tools/fetch_viewer_data.sh` (with no `build/neutral` it downloads CI's
  `viewer-data` artifact with `gh`; otherwise it re-runs the importer, so new source images
  are never missing), and source `tools/host_cc.sh` (on a host with no `cc` and with
  distrobox, re-runs the script inside the `tappa-build` distrobox). `web_start.sh` builds
  (`tools/build_viewer_web.sh`, `tools/wasm_bindgen.sh`), runs `tools/build_labs.sh`, and
  serves with `tools/bench_collector.py`, which also serves every `tools/<name>_lab.html` at
  `/<name>` and lists them at `/labs`. From the repo it hands out only the folders in
  `LAB_FILES`, since it listens on the whole network (`python3 tools/tests/bench_collector.py`).
- The page is `web/game/index.html`: with no `?replay`/`?check` it plays the game
  (`web.rs` `run_game` -> `play::run`). `portraitGate` covers the page with a "rotate your
  phone" overlay while the window is portrait; a tap requests fullscreen and a landscape
  lock. iPhone Safari tabs are gated behind an install prompt (see
  [mobile-controls.md](mobile-controls.md)), and the page links `manifest.webmanifest`
  (`display: standalone`) and `icon.png` for Add to Home Screen. An inline `#boot` loading screen, styled to match the menus (its colours are copied from `crates/ui/src/theme.rs`), shows before the wasm loads; it fetches
  `preload.json` (`tools/web_manifest.py`) and `web/game/loader.js` `preload` downloads the
  files with one progress bar (after 30 s with no bytes from any file it stops with an error and a
  Retry that keeps the finished files); `serveFromCache` hands the held bytes to the game's own
  fetches and frees them after one read, or two for the level's JSON and buildings, which the renderer and the game each load (they share one decoded bake), so
  the level downloads once (`node tools/web_check.mjs play` fails if it doesn't). `platform::signal_ready()` (after the first presented
  frame) calls `window.__gameReady`, which hides it. Test: `node web/game/loader.test.mjs`.
- **Lost graphics (web).** When the browser takes the WebGPU device or WebGL context away (likeliest on a phone short of memory), the canvas stays black for good. `watchGraphics` in the page notices and calls `web.rs` `graphics_lost`; the next `Player::frame` saves, calls
  `window.__graphicsLost` with the text from `crates/app/src/graphics_lost.rs`, and ends the game loop, which also stops the sound. The page shows the `#boot` error screen with a focused **Reload** button (key, click or tap; no gamepad) and never reloads by itself. Nothing is shown while the page closes, because
  the loop has already ended by then. There is no recovery without a reload. A rally in progress is lost, as when the tab is closed (money earned in it stays, and only Save & quit on the Upgrades screen keeps a run); free roam resumes where it was. A guest leaves the lobby and counts as having given up; a host's lobby
  ends for everyone. If the game crashed on the loss and can't answer, the page shows a shorter message by itself after 1.5 s, which says nothing about progress. Test: `node tools/web_check.mjs lost`, and again with `--webgl`.
- Offline play and the install chip: [pwa-offline.md](pwa-offline.md).
- Web play: `platform::window` makes `<canvas id="view">` the window; `setup` and
  `game_loop::load_game` go through `later` (`pollster::block_on` natively, `spawn_local` on
  web). The loading page stays up until no chunk is queued and the ground cover has settled
  (`Player::lift_loading_when_settled`; it also lifts after `SETTLE_GIVE_UP_FRAMES` when no menu opens, as when free roam resumes). The loading page's backdrop is stretched over the whole window past the safe-area insets (`Tree::bleed_backdrops` in `Shell::prepare`), so a camera cutout never shows the world past it (test in `crates/app/tests/loading_screen.rs`). The page starts a 2 to 4 thread `initThreadPool`;
  sound is silent until the first key press, click or touch. `platform::window::run` uses
  `ControlFlow::Wait` on web.
- `mobile.rs` is compile-only.

## P overlay

`Shell` (`shell/perf_overlay.rs`, `Perf`): P (`TOGGLE_PERF_OVERLAY`) turns it on and off.
It shows, refreshed every 0.25 s: fps, average and worst frame, and `1% low` fps (the rate of the slow tail of the last 240 frames, `Perf::low_fps`: an average of 60 fps made of alternating 2 ms and 31 ms frames still reads about 32 low); two bar graphs: `frame time` (the real period between frames, waits included, so a vsync or swap-chain stall shows at its full length; `Shell::feed_period`) and `cpu busy` (the work without the swap-chain wait); tris, draws (drew),
objects; the threads line (terrain `Workers` jobs in flight); trees and cover counts;
per-worker load (`platform::worker_load`; a job still running counts in every frame it spans). On web, an `audio dropouts` line counts the times the sound ran out and the silence that made, since the page loaded (`platform::audio::dropouts`; see benchmark.md, "Web audio dropouts"). The draw numbers come from
`Renderer::poll_stats` (`render/src/stats.rs`): while `Renderer::stats_on` is set,
`Renderer::frame` copies the indirect draw arguments into a staging buffer read back a few
frames later, so it never waits on the GPU; `tally` turns them into `FrameStats`. `draws`
and `tris` are the sums of the table's rows (cars, props and the mirror's second view included; the `HUD + menus`
and `bloom` rows, which `Shell` adds, are not), `drew` the batch draws with visible instances, `objects` the visible
instances.

A table down the right edge has one row per kind of thing drawn (`FrameStats::rows`, built
by `Renderer::poll_stats` and each pass's `stats`, via `stats::add`; the HUD row is added in
`Shell`): count, count per level of detail, triangles, draw calls. A newly drawn thing needs
a row. Under the text: two histograms of the last 240 frames (`Perf::bars`: whole frame
time, then busy time without the waits), memory over time (`platform/src/memory.rs` `used_bytes`) and one histogram per
worker. All of them record while the overlay is off, so opening it shows the latest
frames. Tests: `shell/perf_overlay.rs` (`p_turns_the_overlay_on_and_off`,
`perf_page_shows_draws_threads_and_scenery_once_the_read_back_lands`),
`render/src/stats.rs` (`totals_come_from_every_row_but_objects_only_from_visible_instances`).

## labs

`crates/bake` is also a library (`ground`: `Ground::build`, `ground_near`, `junctions`,
`patch_heights`). `crates/labs` (`ground.rs`: `LabGround`, `polygon_distance`) compiles it
to WASM via `tools/build_labs.sh` for `tools/level_editor_lab.html`
([level-editor.md](level-editor.md)).
