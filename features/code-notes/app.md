# Code notes: `crates/app`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/app/examples/lab_cars.rs`

- `(module)`: Writes every car's drawn mesh for the aero lab (`build/labs/cars.json`), and with `--profiles` prints each body's shape as text. `cargo run --release -p app --example lab_cars`
- `main`: The imported texture names its source image, which the page shows as it is.

## `crates/app/src/checks.rs`

- `jolt_worker`: The heightfield shape is built on a worker; the world and the box stay on this thread.

## `crates/app/src/game_loop.rs`

- `Clock`: Banks real time and pays it out in whole ticks; a backlog past the cap is dropped, not caught up.
- `Sim`: What the loop needs from the simulation, so it can be tested without a physics world.
- `step`: One tick; false when there is nothing left to play.
- `run_frame`: One frame: the due ticks (none while paused, and the backlog is forgotten), then `present` regardless.
- `replay`: Plays the recorded drive through `sim` and times every frame after 60 unsampled warm-up frames held at tick 0. A long run (`Options::minutes`) gets a new sim from `again` at each lap, with its own warm-up.
- `GameFiles`: Where the replay's game inputs live: the recording and the level's files.
- `car`: A catalogue car id to drive instead of the recording's.
- `load_setup`: The catalogue car `id` with its geometry, for swapping it into a running game.
- `load_game`: The recorded car on the real level, spawned from the catalogue with the recording's poses fed in.
- `Level`: Where the game's level comes from: its files, the bake the renderer already decoded, or another seat's whole level. Hafren's bake is about 100 MB decoded, so a running game holds one, shared by drawing and driving.
- `replay_game`: `replay` of the recorded drive through the real `Game`.

## `crates/app/src/link.rs`

- `PlatformStore`: The save and cloud blobs, kept in `platform::Storage`.
- `start_update_check`: The "newer build" check: none where it does not apply; `poll` each frame until it yields the latest build.
- `EngineMix::slot_voices`: The engine sound each mixer slot was last given. A network player keeps the same slot (`RemoteCar::slot`) until they leave or a local player needs it, because moving a car to another slot restarts its engine sound with a click.
- `AIRBORNE_M`: How far a lobby car's centre is above the ground before its tyres are off it; at rest it is 0.5 to 0.65 m up.
- `Ear`: A local camera's place and right-hand direction, which lobby cars are heard from.
- `lobby_tyres`: A `Pose` has no wheels, so the ground is read once under the car's centre.
- `MusicLoad`: The music still decoding on workers. A segment that fails is replaced by another of its song, which has the same tempo, so the beat carries on instead of dropping out for a whole loop.
- `Sound`: The open audio device, the music being loaded, and the game's side of the command ring.
- `attach_seat`: Gives a split-screen player's game non-headless audio so its beeps are queued; its music director is never ticked.
- `EngineUpdate::seat_shots`: The beeps and shots from split-screen players' games. Their other commands (bus volumes) are dropped, because there is one mix and the host owns it.
- `EngineUpdate::muffle_hz`: The cockpit's low-pass, or 0 for none. Local players share one mix, so all of them must be in the cockpit.
- `load_music`: Reads every song segment under `assets` and decodes it on a worker; tracks reach the mixer as they finish.
- `attach`: Gives `game` real (non-headless) audio; the engine's voice follows with the next `frame`.
- `attach`: A restart (e.g. after wiping progress) gets a fresh director that knows nothing of the song still playing.
- `frame`: One frame: music decisions, the engine state and everything queued reach the audio thread.

## `crates/app/src/local_player.rs`

- `car_id`: The car model the physics and the renderer currently have, by catalogue id.
- `preview_rx`: The car picture being loaded for a menu card, and the ids that failed so they are not asked for again.
- `ghost_id`: The pace ghost's car: the id shown, and a model still loading.
- `bound`: The `input_bindings` setting last handed to `controls`, to notice a rebind.
- `sync_car`: Follows the game's chosen car (`level_car_id`): after a wipe, a first purchase or a cloud save with another car, loads that car's model and geometry and swaps both the drawn and the physics car.
- `sync_car`: A model key (`fitting::model_key`): the kit can come and go on the same car. If a new look for the same car fails to load, the car keeps its old look and its upgrades until its look next changes. If a different car fails to load, the player goes back to the car they had.
- `sync_car`: Only another car needs new physics geometry; swapping it would also reset the car on the road.
- `sync_ghost`: Loads the model of the car the stage's pace ghost shows, when it changes.
- `sync_previews`: Loads, one at a time, the cars the page on screen shows in 3D on its cards, and hands each to the shell.
- `hear`: Updates the controls from a key or pad event and says what the menus should hear. Whose event it is, and the mouse, touch and wheel, are `Player::hear`'s job.
- `take_input`: Hands the game this frame's driving input, look and camera button.
- `steers_alone`: A wheel steers on its own: the keys and sticks would add to its angle.
- `sync_bindings`: Picks up a changed `input_bindings` setting, so a rebind applies at once and saved bindings apply at startup.

## `crates/app/src/main.rs`

- `run`: `--pads` runs until Ctrl+C; `--pads=<seconds>` stops after that long (and prints the ranges seen).
- `state_shot`: Draws a saved state (F9) to `<out>/state.png`.
- `wheel_rig`: `--wheel-rig=<compression mm list>;<steer degree list>`: puts the front-left wheel through every compression and rack angle (travel from ride height; the suspension length and steering are overwritten, nothing is ticked) and writes a front, side and front-outboard close-up of each. The wheel is drawn by the same `wheel_poses` the game uses, so this checks the real pose code.
- `wheel_rig`: `--rig-geometry=key=value,...` overrides the authored geometry on both axles for this rig only (try toe or bump steer without retuning a car).
- `wheel_rig`: The spawn drops the car from a height: let it come to rest on its springs first.
- `snap`: One close-up set (front, side, front-outboard) of `wheel` as the game poses it now, plus a `STAT` line of what the geometry says about it.
- `wheel_scene`: `--wheel-scene=<name>`: drives the real physics into a situation and photographs the front wheels there. Scenes: rest, dive, corner, slide, air, landing, flipped.
- `wheel_scene`: The yard is small and walled in: the driving scenes start from the recorded run, out on the road and already at speed, then take over with scripted inputs (`WHEEL_REPLAY_TICK` picks the moment: by default a near-straight 175 km/h stretch for `dive`, a 76 km/h one for `corner` and `slide`).
- `wheel_scene`: Lifts the car `up` metres and sets it falling from rest with the given orientation (x, y, z, w).
- `wheel_scene`: The tick just after the peak: compression has begun to fall.
- `wheel_cam`: A close camera on one wheel: `front` looks back at it from ahead of the car (camber shows), `side` from outboard, `quarter` from ahead and outboard.
- `wheel_cam`: Ahead of the car looking back along it: the camera's right is the car's left.
- `wheel_cam`: From ahead and outboard at 45 degrees: toe, steer angle and camber all show.

## `crates/app/src/mobile.rs`

- `run_replay`: Android only: reads `<dir>/neutral` and `<dir>/levels`, writes `<dir>/report.json`.
- `extract_assets`: Copies the APK's `assets/data` (listed in its `index.txt`: a version line, then one relative path per line) into `dir`, unless `dir` already holds that version. AssetManager cannot list subfolders, hence the index.
- `android_main`: The activity must keep pumping events or Android kills it as unresponsive.
- `android_main`: Saves and photos live under $HOME (`platform::storage::save_dir`), which Android leaves unset.
- `android_main`: First launch after an install or update copies the game data out of the APK; it runs on a thread so the window opens and input keeps being serviced, and `play` waits for it before loading.
- `viewer_play`: Called from ios/Viewer/main.m with the app bundle's `data` folder: opens the full-screen game and returns only when the app exits.

## `crates/app/src/multiplayer.rs`

- `shown`: The car model each player ghost shows, by peer id.
- `step`: One frame: start or leave a lobby when the menus ask, pass messages both ways, send this car's pose.
- `step`: The guest sign-in hasn't landed yet: try again next frame.
- `step`: The menus only rebuild their page when this moves.
- `step`: The game handles lobby events itself (`lobby_flow`); only sends reach here.
- `sync_players`: Loads the model of each other player's car as their poses name it, and drops ghosts of players who left.

## `crates/app/src/perf.rs`

- `percentile`: Nearest rank, as `BenchmarkStats.percentile`.
- `gpu_ms`: (seconds into the run, milliseconds) pairs, because a GPU time arrives frames late and not for every frame.
- `long`: A run measured in minutes: the report gets a row a minute instead of every frame.
- `track`: Adds `ms` to the named per-frame timer, like `PerfLog.track`; call once per name per frame.

## `crates/app/src/play.rs`

- `sync_keyboard`: Runs straight after each input as well as every frame, because a phone browser only opens its keyboard from inside the touch that asked for it.
- `frames`: Quit after this many frames (0 = play until the window closes).
- `autodrive`: Holds the throttle down, for unattended runs.
- `inputs`: A snapshot's `inputs.txt`: replayed tick by tick in place of the keyboard.
- `cam`: `side|front|rear|three_quarter`: a fixed camera on the car instead of the game camera.
- `windowed`: Open in a window instead of fullscreen (desktop starts fullscreen otherwise, unless `frames` caps the run).
- `settling`: While the loading page waits on streaming: quiet frames (menu open) and frames waited so far. It lifts after `SETTLED_FRAMES` quiet frames, or after `SETTLE_GIVE_UP_FRAMES` regardless, because a game resumed straight into free roam never opens a menu and the page used to stay up forever (`settle_step`).
- `wheel`: A racing wheel, once `wheel.json` (from `viewer --setup-wheel`) has calibrated one.
- `persist`: Save and cloud session; the account page reaches the cloud through `persist.cloud`.
- `later`: Runs `f` to the end: blocking natively, in the background on web (where the result lands on a later frame).
- `recreate_surface`: Android takes the window's native surface away while the app is in the background, so a resume needs a fresh wgpu surface on it.
- `frame`: The driver can't see the road behind the loading page, so input is dropped while `settling`.
- `play_sound`: Called after `drive_cloud`, so the main screen is already open when the loading page lifts; both count as menus.
- `run`: Opens the window and plays until it is closed (or `opts.frames` frames have run).

## `crates/app/src/seats.rs`

- `Device`: `Keyboard` means the right half only while someone holds `KeyboardLeft`. That is worked out from who is seated, so removing the sharer or a failed load needs no hand-back.

## `crates/app/src/play/controls.rs`

- `MOUSE_FINGER`: The finger id the forced-mouse stand-in uses; real touch ids are small.
- `raw_binding`: The binding a raw press stands for, in the saved Godot numbering.
- `shell_event`: What the shell hears of an event, for the first player and every split-screen seat alike: a menu gets it as it is, driving follows the player's bindings.
- `follow_bindings`: The shell opens pause and the map on Escape / Start and M / Select, and cycles the overlays on H and P; this makes the bound input stand in for them, and drops the default one while it is bound to something else.
- `touch`: Routes one finger: on a control it drives that control, anywhere else it looks around, and it stays with whichever took it until it lifts.
- `extra_input`: What the wheel, touch and `--autodrive` ask for. Only the first player has them, so a guest's `LocalPlayer::drive_input` gets `ExtraInput::default()`.
- `touch_mode`: Touch controls show while the player is using touch, and give way to a key, a pad button, or a stick or trigger pushed past its deadzone (and drop any held finger).
- `mouse_forced`: `mobile_controls_force`: a left-click drag stands in for a finger, so the overlay can be tried on a desktop.
- `mouse_pedal`: Left click is gas and right click brake while driving (a Steam Deck's triggers in its desktop layouts); they act as the pad triggers, so remapping applies.

## `crates/app/src/play/driven_game.rs`

- `neutral_while_paused`: A game behind a menu gets no driver input, so nothing held before the menu opened lingers in it.
- `take_input`: Hands a frame's input to the game, for the host and split-screen seats alike. Reset and shift taps wait in slot 10 until a tick reads them, because a frame can run no tick at all.

## `crates/app/src/play/saving.rs`

- `save_snapshot`: F9 on web: sends the frame's state to the dev server, which serves it back as `state.json`. The banner waits for the server's answer, so it says "State not sent" where there is no such server.
- `save_photo`: Photo mode's shot: the last frame, at the window's size, as a PNG through `platform::pictures::save`. The browser hands the pixels over a few frames later, so `report_saved` shows the banner when the save is done.
- `save_snapshot`: F9: writes `snapshots/<unix seconds>/` with the car's physics state, the recent inputs and a screenshot, for debugging.

## `crates/app/src/play/startup.rs`

- `SETTLED_FRAMES`: How many frames in a row nothing new must be built before the loading page lifts.
- `STARTUP_JOB`: Android unpacks the game data on a thread while the window opens; the one job lives here until it ends.
- `startup_pending`: `None` when nothing is being unpacked, `Ok(false)` while it runs, `Ok(true)` the moment it finishes, `Err` if it failed.
- `start_car`: The car a session opens in: `--car`, else the saved one or the new-player starter (never the recording's); none when replaying inputs.
- `start_play`: Desktop windows can close themselves; a browser tab or a phone app is closed by the player.
- `lift_loading_when_settled`: The world streams in behind the loading page, which stays up until the ground and its cover stop arriving.
- `loading_frame`: The loading page gets two frames on screen before the (natively blocking) load starts.

## `crates/app/src/play/wheel.rs`

- `unplug_wheel`: Also drops the open force feedback device, because its spring and damper are gone once the wheel has lost power and are only sent again when their value changes.
- `feel_in`, `rumble_in`: What the force feedback and the road rumble read off the game each frame.

## `crates/app/src/present.rs`

- `frame`: Draws `game` (nothing with none, as while loading), lets `ui` draw over it (on the window surface when there is one, else on the frame at logical size), and with a canvas shows it; returns the ms spent recording the scene draw and the ms spent waiting for a free screen image.

## `crates/app/src/map_input.rs`

- `(module)`: Turns device events into `MapInput` for the full-screen map, and tracks the pan keys, D-pad and left stick.
- `map_input`: M / Select toggle, Esc / East cancel, Enter / Space / South accept, +/- and shoulder zoom, wheel at the pointer, pointer move and click.
- `MapTouch`: Fingers on the open map (one drags, two pinch-zoom); `pan_dir` combines held arrows, WASD, D-pad and left stick into a unit pan vector; `zoom_dir` is the right stick y (up is positive and zooms in). `LeftY` is negated because the pad reports stick up as positive while screen pan y grows downward.

## `crates/app/src/shell.rs`

- `RENDER_HEIGHT`: `game.toml` `render_height`: the UI is laid out in a frame this tall (sizes are authored at 400 and scaled by `theme::UI_SCALE`).
- `Screen`: Which full-screen UI is up besides the HUD.
- `load_font`: The Jersey 10 metrics with the card icons packed under the glyph atlas, ready for `UiPass::new`.
- `safe_px`: The OS safe area in window pixels (x, y, w, h); empty means the whole window is safe.
- `inset`: Logical-pixel gaps at the left/top and right/bottom that notches and system bars cover.
- `shift_quads`: Moves the quads from a given index on by an offset, so a layer laid out for the safe area lands inside the window.
- `touch`: The on-screen touch controls; the app feeds them fingers and reads what they hold.
- `run_rev`: The rally-run screen revision last shown.
- `painted_t`: Seconds the painted screen between stages has been up.
- `count_tick`: Set while painting, where the game is read-only, and played by `play_menu_sounds`. `ticked_t` is the page time of the last tick.
- `map_touch`: Fingers on the map for drag/pinch and the keys, D-pad and stick held to pan it; `track` sees every event, `feed` turns touches into map input.
- `IDLE_SPEED_MPS`: Slower than this the car counts as left standing.
- `IntroCam`: The camera circling the car while a run screen is up.
- `missing_previews`: The car pictures the page on screen asks for that are not drawable yet, for the host to load and hand to `add_preview`.
- `add_preview`: Makes car `id` (its loaded mesh) drawable on the cards that show it.
- `render_previews`: Draws this frame's car cards into the strip: one pass, only while a page asks for a car.
- `attach_surface`: Draws the UI straight onto a window surface of `format` at an integer scale of the window's own pixels, rather than inside the (stretched) scene frame.
- `perf_wants_stats`: Whether the perf page is up, so the renderer should read back its draw counts.
- `feed_perf`: Hands the perf page its numbers; a `None` read-back keeps the last one.
- `feed_period`: Hands the overlay the real time since the last frame. The `dt` given to `prepare` is capped for the simulation, so it would hide the length of a long stall.
- `feed_busy`: Hands the histogram one frame's working time, not counting the wait for the screen.
- `arrow_rows`: Instance rows for the 3D sat-nav arrow, seen from the game camera; `None` when there is none to show.
- `beam`: Where the column of light over the sat nav's destination stands, if there is one.
- `offer_dev`: Settings shows the Dev page wherever it is opened from: the pause menu or the run screens.
- `reboot`: Back to the loading page with the menus shut, as a fresh launch starts.
- `reboot`: The restarted game counts its screen changes from zero again.
- `input`: Esc, Start and Backspace/E/East go back or open the menu; arrows, WASD, D-pad, stick, Enter, Space and A move and press; the mouse and touch click, drag and tap.
- `input`: The spectating screen has no menu, so left and right switch the player being watched here.
- `input`: On the room-code page the letters arrive as `DeviceEvent::Text`; the matching letter `Key` is dropped so it does not also move, go back or toggle an overlay.
- `input`: While the full map is up (or M / Select is pressed to open it) the map consumes the event: the mouse/touch aim, drag and pinch, held pans, zoom keys/shoulders and Accept. A teleport goes to `Game::teleport_to`; the map pauses the game through `holds_input`.
- `typed`: Feeds the text field being edited: characters from `DeviceEvent::Text`, so every keyboard layout works, Backspace and paste from `Key`. Enter and Esc fall through so they end the edit.
- `shortcut`: Ctrl or Cmd is held, so a letter is a shortcut, not typing. Not with Alt: Windows reports AltGr (`@` on a German keyboard) as Ctrl+Alt.
- `drive_cloud`: Runs the account page's cloud requests; call once a frame with the game's save and cloud. It then sets the pause again with `hold`, which counts photo mode and the full map as well as the menus.
- `run_step`: Shows the rally-run screen the game asks for, over an orbit of the car (the main screen flies along the roads instead); away when a stage is on.
- `start_car_orbit`: The camera circles the car while a run screen is up.
- `wreck_step`: Puts the Wrecked page up once the wreck has had its moment, and away if the wreck rolls onto a point that mends it.
- `holds_input`: Whether anything on screen takes the input from the car: a menu or photo mode.
- `hold`: Tells the game whether a menu has the input; photo mode also freezes the world so the shot holds still.
- `track_held`: Sees every event before a page can keep it to itself (photo mode, the map, key capture, the syncing cover), so the pointer, the modifier keys and the left stick are never remembered as they were before that page.
- `stick_action`: The left stick as a direction press when it crosses the half-way mark (once per push).
- `FLY_IN_REACH_M`: The flight to the driving camera only starts if the car is still where the camera was circling, give or take its drop onto its wheels.
- `photo_eye`: The renderer's eye while photo mode is up (`Some(Some)`), or an orbit or the flight in is running, and one `Some(None)` when it ends so the game camera returns.
- `take_photo_shot`: True once after a photo was asked for and a legend-free frame was drawn; the app then saves the picture.
- `logical`: A window-pixel point in the UI's logical space, scaling each axis by its own ratio.
- `hud_logical`: Like `logical`, but measured from the safe area's corner, the space the HUD and touch controls are laid out in.
- `safe_size`: The logical size left once the safe-area gaps are cut off.
- `set_safe_area`: Sets the OS safe area in window pixels (x, y, w, h); menus and the HUD keep inside it while the 3D picture stays edge to edge.
- `pedal_click`: Whether a mouse click at `p` falls on the drive screen itself, clear of menus and buttons.
- `take_fullscreen_request`: The fullscreen state the settings button asked for since the last call.
- `wants_keyboard`: Whether a text field is being edited, so letter keys mean text.
- `typed_text`: The text being edited and what kind it is, which the phone's on-screen keyboard is opened for.
- `poll_paste`: Types in text the browser's async clipboard read delivered since the last call.
- `sync_fullscreen`: Tells the Display page whether the window is fullscreen right now (F11 and Esc change it behind the menu's back).
- `set_window`: The real window's pixel size, which pointer positions are in.
- `prepare`: Lays out and paints this frame's UI and uploads it; `Shell::draw` then draws it inside `Renderer::draw_over`.
- `prepare`: The replay shows only the car and its Continue button.
- `paint_caret`: A blinking caret at the end of the text field being edited.
- `sync_signs`: Hands the renderer the sign text of every shop and of the shown rally's start lines as real text on the signs, whenever that set changes.
- `sync_signs`: The start clock beside the car counts down with the on-screen countdown.
- `LineSigns`: The shown start lines' sign text, kept so that a new clock face does not build both lines again.
- `overlay`: For stills: prepares and draws the UI straight onto the renderer's last frame.
- `fullscreen_rect`: In menus there is no pause button, so fullscreen takes its corner.
- `window_to_logical`: Scales a window-pixel point into the UI's logical space; each axis has its own ratio because the window need not match the logical aspect.

## `crates/app/src/shell/effects.rs`

- `apply`: Every `Effect` a menu can return is handled here, so a new one fails to compile until it is.
- `show_saved_settings`: Read back from the save every frame, so the menu always shows what is stored. Key bindings are parsed only when the saved value changes (`shown_bindings`).

## `crates/app/src/shell/hud_paint.rs`

- `paint_debug`: The debug view's numbers, top left: car readouts, then each tyre's curve and where it is on it, in the car's plan view.
- `paint_menu_corner`: The money, level and fullscreen boxes in the top-right corner, drawn over an open menu's darkening.

## `crates/app/src/shell/keys.rs`

- `is_press`: A key, button, click, touch or pushed stick; a resting mouse or drifting stick doesn't count.
- `stick_push`: Negates `LeftY` (the pad reports up as positive) so up is Up.
- `event_from_device`: The binding a raw key, pad button or pushed stick or trigger stands for, in the saved Godot numbering.

## `crates/app/src/shell/perf_overlay.rs`

- `Perf`: The P overlay, turned on and off with P: frame times, what the renderer drew and how the terrain streams.
- `busy`: Each recent frame's working time in ms, oldest first, for the histogram.
- `memory`: Memory in use in MB, one value a second, oldest first.
- `workers`: Each worker's working time in ms, one value a frame, and its total since the last text refresh.
- `PerfFeed`: What the perf page shows besides frame times: the last GPU read-back, world-building jobs in flight (`None` when they run on the frame thread) and the trees packed and cover tiles around the camera.
- `workers`: Share of the last refresh each worker spent working, and how many there are.
- `memory_scale`: Pixels per MB: the history's peak reaches the top of its box.
- `bars`: One pixel-wide bar per value, standing on the bottom of the box whose top-left corner is `(x, y)`.
- `perf_text`: The perf page from one refresh's mean and worst frame time (seconds) and the latest feed.
- `CELL_PX`: The right-hand list: the name, then numbers (count, each level of detail in use, triangles, draw calls).
- `steady_text`: Draws `text` with every digit and space as wide as the widest digit, so a changing number doesn't shift what follows it.
- `paint`: The interface is one draw of two triangles a quad, counted before this list adds its own.
- `paint`: Starts under the frame text, which can reach this far across a narrow window.
- `paint`: Under the memory graph and its label, clear of the right-hand list.

## `crates/app/src/shell/photo.rs`

- `Photo`: Photo mode's free camera (`game::shell::photo::PhotoCamera`) and the keys, sticks, shoulder buttons and fingers that steer it.
- `Shot`: A photo asked for, then the frame drawn without the legend, then handed to the app to save.
- `photo_input`: One photo-mode event; true when the player left photo mode.

## `crates/app/src/shot.rs`

- `encode_png`: `rgba` is `width * height` pixels; the alpha is dropped.

## `crates/app/src/state.rs`

- `(module)`: Look-only game state: what one frame shows, saved as JSON (F9) and drawn again natively (`--state=`) or on web (`?state=`). The level is not saved; ground, trees and scenery are rebuilt around the car.
- `Frozen`: The parts of a loaded state the world draws in place of what the game holds.
- `wheels`: Hub, steer, spin and lean (camber) per wheel.
- `apply`: Puts `game` and `world` into the saved state; draw it afterwards without ticking.
- `apply`: Lets grass, trees and spectators build up around the car.
- `apply`: Older state files hold five numbers per wheel (no camber): the sixth reads as 0.
- `load`: Loads the car and game a state file asks for and applies it.

## `crates/app/src/stream.rs`

- `Keys`: Live-set keys; thousands are rebuilt and diffed as the camera moves, so they use a fast hash.
- `Want`: One thing to draw; a terrain chunk also carries its level and vertex bytes, and gets its slot here.
- `backlog`: Whether `fill` still has new things to add.
- `Live`: Held in two parts, so a change to one never costs a pass over the other: ground cover (`COVER_PART`), kept up to date by `swap`, and the rest (`ALL_BUT_COVER`), by `retarget`.
- `unplaced`: What found the table or its ground level full; tried again at the next `retarget`, whichever part that is for.
- `restock`: Clears and re-queues everything held (the snow weather toggled).
- `retarget`: Given everything a part should hold, clears what left and queues what is new for `fill`, most important first. A part given no keys is forgotten; the others stay as they are.
- `swap`: Given only what went and what came, so the cost follows the change and not the size of the part. Something that went while still queued is taken off the queue.
- `retarget`: A full table should lose grass tufts first: ground (tag 1), buildings (4), trees (3), then tufts (2). Popped from the back, so sorted last-first.
- `fill`: Adds up to `budget` of the queued things, asking `make` for each.

## `crates/app/src/ui_shot.rs`

- `BACKGROUND`: The flat colour a UI shot clears to behind the page, as 8-bit RGB.
- `names_for`: The shots a `--ui-shot` value asks for.
- `names`: Every name `render` accepts: the idle HUD, the HUD states of `benchmark/flows/hud_states.json` and the pages.
- `game_page`: The pages only a game in the right state shows (a saved run, a failed stage, a lobby guest waiting), asked of a real `Game` so the shot can't differ from it.
- `has_money`: The money box shows on the pause menu's pages (which includes settings), not on the garage, tune or wreck pages.
- `level_map_data`: The minimap as the game shows it on the level's first frame: the car at the spawn point, ground shown within the reveal radius.
- `spawn_minimap`: The UI shots' minimap start: the car on road 31 at node 4, facing node 3 (or at the first teleport when `at_teleport`). `with_route` draws a route from there along the road to node 0.
- `render`: `assets` holds `fonts/Jersey10.ttf.tapn`, `levels` the level files; returns `FRAME` RGBA pixels.
- `render`: The H overlay's turning readout mid-corner: the input asks for more than the eased request, the tyres lag it, the assist catches a slide.
- `render`: Wrapped text takes its height from the width the pass before gave it.
- `render`: The whole level, then zoomed in on a corner of it, with the cursor away from the car.
- `render`: Mid coin burst.

## `crates/app/src/viewer.rs`

- `LIVE_PER_FRAME`: How many new instances a frame builds; a row crossing queues tens of thousands, spread over the next frames.
- `SEAT_REACH_M`: A free camera this close to the driver's eye is inside the car, so the cockpit is drawn instead of the body.
- `crowd_rows`: The crowd's per-model instance rows: standing people turned to their yaw, fallen ones at their ragdoll's pose.
- `live_crowd`: The crowd rows for the running game's spectators on the current streamer's terrain; none until both exist. Used by the frame and by `capture`.
- `ground`: Bilinear on the baked height grid, as LevelBake.height.
- `cam`: Fixed camera for shots (`--cam=side|front|three_quarter`), looking at the car instead of using the game camera.
- `eye`: Free camera for shots (`--eye`): 15 floats (transform, fov, near, far) used instead of the game's.
- `frozen`: A loaded state file's values, drawn in place of the game's.
- `player_spin`: Each other player's wheel spin angle, and the clock it was last turned at.
- `snow`: The snow weather as last drawn: a change redraws every tree, tuft and ground chunk in its other look.
- `render_size`: A 16:9 window's frame at `game.toml` `render_height`, narrowed by the horizontal stretch (the path's own 400-tall logical size is only the design height).
- `yard`: The for-sale cars on the shop yards, in the order their meshes were built.
- `fit_window`: Re-sizes the frame to what a window of this size shows: `render_height` tall, as wide as its aspect allows after the horizontal stretch.
- `scenery_counts`: For the P overlay: the trees packed into the live set and the ground-cover tiles around the camera.
- `tree_row`: The tree visibility row for a camera at `at`; with the game's level bake it uses that bake's indexed road lookup (`level::Bake::nearest_sample`), else a scan of every road sample.
- `car_cam`: A camera frame (basis columns then origin) beside the car: `side` is level with it, `front` ahead, anything else three-quarter from the front left.
- `set_signs`: Replaces the sign text standing in the world.
- `set_beam`: Stands the column of light on the sat nav's destination (`None` hides it).
- `set_racing_line`: Draws the racing line along `points` (empty hides it).
- `set_tape`: Stretches tape across the junction roads a stage leaves untaken and stands the stage's coins (empty hides them).
- `set_arrow`: Places the sat-nav arrow for the next frame (`None` hides it).
- `draw_game`: Records one frame of what `game` holds: its camera, its car and the ground its streamer has built; the grass comes from `game.cover`; trees and buildings come from the level files around the camera.
- `draw_game`: Everything streamed in goes, and comes back below in the new look (trees as the other species, snowy tufts, rebuilt ground).
- `capture`: The last drawn frame as a state file (see `state.rs`).
- `aim_at_crowd`: `--eye=ex,ez,tx,tz[,h,fov]`: looks from `h` m over the ground at (ex, ez) toward (tx, tz) and parks the car 30 m behind the camera, with the crowds placed around it.
- `settle_game`: `settle` for a live game: frames of its current state until every queued upload has landed.
- `breakdown`: How many batches drew anything in the last frame, by owner (terrain level, else pipeline). Each is one draw call, however many instances it holds.

## `crates/app/src/viewer/cars.rs`

- `GHOST_ALPHA`: How see-through the stage's pace ghost is (0 invisible, 1 solid).
- `chunks_near`: The ground chunks within `reach` metres of `at`, finest first.
- `drawn_height`: Height of the surface the streamer draws (LevelStreamer.height_at): the finest built chunk under the point with its deep snow on top (`Chunk::drawn_height`), else the baked grid. `near` is `chunks_near`.
- `car_footprint`: Width and length of the car's parts in car space, which is what the shadow quad covers.
- `on_body`: Lamps or pipes (position plus one number that is kept) moved with the dented body as it is drawn.
- `own_wheels_moved`: The player's drawn wheels, each with how far a crash moved its mount.
- `set_car_source`: Draws `car` from now on instead of the car the world was built with.
- `pose_cockpit`: Puts the cockpit interior at the driver's eye, where it stays while a free camera moves about inside, lit like the car, with its steering wheel following the front wheels' real angle.
- `pose_ghost`: Places the pace ghost at its point on the route with its faked suspension, lean and drift, lit like the player's car; hidden outside a stage.
- `pose_ghost`: A clock that went back or leapt is a new stage: the body starts again at rest.
- `pose_ghost`: The model's lowest point sits on the ground.
- `pose_players`: Places the other players' ghost cars where their latest poses put them. Their wheels, dust and smoke use `Track::rolling_speed`, so a car that backs up rolls backwards.
- `set_player_ghost_source`: Shows another player's car as a see-through ghost under their peer id (`None` removes it).
- `player_ghost_ids`: Peer ids of the other players' ghost cars now loaded.
- `set_ghost_source`: Shows `car` as the see-through pace ghost (`None` removes it).
- `needs_bending`: Whether the drawn body is visibly out of date. Bending uploads the whole body (about 1 MB), so a mending car waits for `DENT_SEEN_M` of change; losing the last dent always counts, so a mended car ends up exactly straight.
- `match_wheels`: For each drawn wheel mount, the physics wheel it shows: the nearest hardpoint (top view) not already taken, so no two drawn wheels ever share one. Reads only authored positions, never a pose that is rewritten each frame.

## `crates/app/src/viewer/effects.rs`

- `GHOST_WHEEL_REACH_M`: How far above the ground a ghost's wheel still counts as touching. A ghost's wheels stay at their rest spot, so this covers the suspension hanging out: in the Hafren recording 99.9% of touching wheels are under 0.2 m.
- `weather_particles`: The particle field the weather table asks for under condition `id`, if any.
- `game_effect_inputs`: What the effects read off the physics car each tick: per-wheel contact state and the car's pose and engine counters.
- `game_effect_inputs`: The effects take the ground to be a radius under the hub, but the drawn hub sits several cm lower than that.
- `apply_weather`: Hands the weather's fog, light, sky, sway and falling particles to the renderer.

## `crates/app/src/viewer/instances.rs`

- `RoadTrees`: The trees the nearest road sample sees, kept until the row changes: the set of things to draw is rebuilt often, for new ground or a new camera cell, and decoding a row from its keyframe can replay up to 63 earlier ones. A new row further along the same keyframe steps on from the held one.
- `wanted_but_cover`: The keys to draw from `eye` apart from the game's ground cover, and how many of them are trees.
- `game_cover_key`: A key for tuft `k` of layer `li` in game cover tile `t`; the flag bit tells it from a key into the level files' cover.
- `GroundShown`: The ground's keys and horizon cuts, worked out again only when `Streamer::ground_rev` moved. Building them every frame was one of the largest costs on a phone.
- `Wanted`: Makes the instance for a key. Keys of one ground cover layer come out in a row, so the layer and its mesh are looked up once and held.
- `LayerShown`: `already_right` skips a layer that is wholly in or out of reach and already shown so, from its bounds, without testing a tuft.
- `cover_changes`: The tufts that came into or went out of reach, looking only at new tiles, dropped ones, and those whose `staggered_cell` the camera left. `shown` remembers for each tile which tufts are drawn, one flag per tuft.
- `staggered_cell`: Each tile sees the camera cell edges shifted by its own whole metres, so neighbours are picked again on different frames; all at once sent thousands of instances to the GPU in one frame. A pick holds for one cell because `COVER_CULL_SLACK_M` is longer than the cell's diagonal.
- `pick_tufts`: Tests one layer's tufts against draw range from `eye` and reports only those whose flag flipped.
- `ground_key`: `tag` is what makes a changed chunk a new key: a near tile's stitch, a horizon cut's hash, or a coarse chunk's covered tiles.
- `ground_keys`: The streamer's near, mid and far chunks as live-set keys; a far chunk under a mid one at the same coord is left out. A mid or far chunk wholly under near tiles is left out; one partly under them carries which tiles in its key.
- `cut_tag`: A hash of the cut filling all 16 tag bits of `ground_key`, so a re-cut block gets a new live-set key and is uploaded again. Two cuts with the same tag would leave the old one on screen, so keep every bit.
- `sunk_vertices`: Grid vertices of a horizon block whose four cells are all drawn finer: sunk under that finer ground instead of cutting a hole.
- `terrain_reach`: Extra culling radius of a terrain instance: a horizon block is far wider than the slack the others get.
- `covered_vertices`: Vertices of a coarse chunk whose surrounding cells all lie under near tiles (`mask`, a bit per tile), skirts following their grid vertex. Cells past the chunk's edge count as covered, so a covered edge hangs no skirt wall up through the near tiles.
- `game_terrain`: Covered coarse vertices all go to one point under the chunk, so the triangles between them have no area and draw no pixels.

## `crates/app/src/viewer/layout.rs`

- `tuft_meshes`: One mesh per ground-cover layer, plus a simpler far one for bushes, built from the level's recipes; keyed as the cover layers are.
- `star_card`: Six crossed cards, as Foliage._alpha_card_mesh: card i shows the i-th sixth of a tree sheet.
- `building_mesh`: A baked building with its triangle winding and texture V flipped (the bake writes them the other way round), darkened toward the ground. A farm's buildings stand at different heights in one mesh, so each is darkened from the terrain under it.
- `building_mesh_on`: `building_mesh` for a model whose ground isn't flat: its base is darkened by height above `ground`.
- `building_rows`: Where a baked building or shop stands: its rows in the world.
- `lines`: A rewritable mesh for each end's start line, the shown lines as (mesh, rows), and the poses they were made from.
- `spheres`: Each building-like mesh's bounding sphere in its own space, for picking its level of detail.
- `places`: Where every building and shown start line stands, as `Renderer::set_places` takes it.
- `sync_lines`: Follows the shown rally; true when its lines changed and the live set needs retargeting.
- `show_line`: Builds the start line standing at `pose` into its mesh, its coarser levels after the full one.
- `line_slot`: Room for any start line on any ground: no slope adds vertices to a flat one, and each coarser level is a part of it.
- `line_slot`: Two corners give the slot a bounding sphere that holds any line.
- `plot_building`: A level plot growing its `crop` as a building mesh: soil and plants following the ground, with its coarser levels, and where it stands.
- `placed_buildings`: The mesh and place of every baked building that stands in the world, then of every crop plot.
- `TERRAIN_SLOTS`: How many chunks of each ground level (near to horizon) fit on the GPU at once.
- `ground_n`: Vertices along one side of a ground chunk of `level`.
- `assemble`: Batches draw in this order: near ground first, so the coarser levels underneath fail the depth test before shading.
- `every_near_tile_the_planner_keeps_has_a_gpu_slot`: The car at a few spots inside one tile; a tile counts if its nearest point is in reach.

## `crates/app/src/viewer/load.rs`

- `SKY`: The scene's overcast noise sky, which the weather leaves in place unless it is a night stage.
- `Paths`: Where the neutral files live: `assets` holds what the importer wrote (default `build/neutral`), `levels` the level's bake files (default `tools/levels`).
- `Inputs`: Everything read from disk (or the network on web), decoded but not yet on the GPU.
- `Kept`: The part of `Inputs` that `World` reads for as long as it lives. The tree sheets are here because a change to or from snow uploads them again, and the car because the wheels are posed from its mounts.
- `Upload`: The part nothing reads once it is on the GPU. `World::new` drops each piece right after its upload, before the game loads its own copy of the level, because the web heap never shrinks. Car swaps and other players' cars load their own files, split-screen seats load all of theirs again, and Android's resume only makes a new surface. The game does not recover from a lost GPU device (the picture stays black until it is restarted); a recovery would have to load these files again.
- `tree_layers`: The sheet paths `sheets` holds: the bake's tree kinds, then the other version (snowy or plain) of any that has one.
- `tree_layer_of`: Per bake tree kind, its layer among that season's uploaded sheets, with the snow weather off (0) and on (1).
- `cover_kinds`: The level's `coverKinds`: ground-cover recipes by cover id, each a list of layers.
- `load_car_source`: Just the drawn car `id`, for swapping into a running `World`.
- `load_car_as`: `load` drawing the car `car` (a catalogue id) instead of the one the camera path was recorded with.
- `load_car_on`: `load_car_as` drawing a bake that is already decoded, as a split-screen seat does.
- `load_car_as`: Every tree kind in both versions, so the snow weather swaps species by layer, with no load.
- `STOCK_DRAW_M`: Far-cull distance of a for-sale car.
- `park_yard`: The for-sale cars at every shop (each shop's `stock` in the level JSON): loads each stocked model once, stands them on their yards and merges each car into one world-space mesh, so a car is a single draw.
- `posed`: A car part's vertices in car space: wheels sit at their hub.
- `stock_vertices`: The car's lit, atlas-textured triangles (`render::car::stock_model`) standing at `at`.
- `ground_ao`: The terrain shader's AO texture: trees from the bake, building and shop footprints, and log piles from the save when it is shipped.
- `load_car_as`: Decodes the level bake (39 MB on disk) and parses the save once each and lends them to every step; each extra copy costs start-up time and memory.
- `build_props`: Fences, hedges and log piles from the level's save; none if the save is not shipped beside the bake.
- `spectator_meshes`: One triangle list per spectator entry of the buildings bin, in file order.
- `spectator_meshes`: Darkened toward the feet like CrowdPool's _with_base_shade (`level_ao_spectator_base` over `level_ao_spectator_base_height_m`).
- `arrow_mesh`: The sat-nav arrow: `ARROW_MESH` in the route colour (vertex colours are decoded from sRGB by the Plain surface, so encode them first).
- `body_node`: The body node for a car id: the `...Body` top-level node whose name holds the id (beast -> TheBeastBody).
- `wheel_spec`: The wheel numbers of catalogue car `id`: where `Car._relocate_wheels` puts the wheels and how far each axle's hub rests below its mount.
- `fit_aero`: Adds car `id`'s aero kit to its drawn model, as one more untextured part.
- `load_car`: `model` is a catalogue id, with `+aero` after it to wear the aero kit (`fitting::model_key`). A texture that fails to load fails the whole car, so the caller handles it like any other failed load instead of keeping an untextured car.

## `crates/app/src/viewer/tree_sheets.rs`

- `sheet_source`: The 512 px tall sheet to draw; the Welsh species' originals are half that, so they have a second render.
- `season_sheets`: Which sheets each season draws, both lists the same length so `World::show_season` can rewrite the array in place.
- `padded_sheets`: The tree sheets share one array texture, so each picked one is stretched to the tallest, padded clear to the widest, and shrunk to every level.
- `padded_sheets`: Multiples of the smallest level's shrink, so every level is exactly half the one above.
- `halved`: Averages 2x2 blocks down to `w` x `h`, weighting colour by alpha so clear texels don't darken the edges.
- `keep_coverage`: Trees are cut out at half alpha, so a shrunk sheet makes its most opaque texels solid until as much is covered as at full size.
- `keep_coverage`: Takes the next alpha down only while that lands nearer the wanted count.
- `shrunk_sheets_keep_their_coverage`: Every other column solid: a plain average would be half-clear everywhere.

## `crates/app/src/web.rs`

- `(top level)`: Re-exported so wasm-bindgen emits `initThreadPool` for the page; nothing in Rust calls it.
- `start`: The linker no longer re-runs C++ static constructors on every export call, so the first thread (main) runs them once.
- `start`: Without this a Rust panic reaches the console only as "unreachable executed".
- `run_game`: The default page: the playable game on `<canvas id="view">`, keyboard and gamepad driven; returns at once and runs on the browser's frames.
- `run_replay`: `?replay=1`: plays the Hafren recording through the game on the page's `<canvas id="view">` and posts the report to `/bench`; `until` ticks (0 = all), `minutes` (0 = once), `fps_cap` (0 = none), `height` in lines (0 = `render_height`). `viewer` selects the camera-only replay (`?viewer=1`).
- `run_state`: `?state=<url>`: draws a saved state on `<canvas id="view">` and holds it.

## `crates/app/src/wheel_setup.rs`

- `(module)`: `viewer --setup-wheel`: a console wizard that learns which raw axes are a racing wheel's steering and pedals and writes `wheel.json` beside the game's other saved data. The learning itself is `game::input::wheel::Wizard`.
