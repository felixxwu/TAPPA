# Code notes: `crates/game`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/game/src/audio/alerts.rs`

- `Once::step`: Wrong way and overheating flicker at their thresholds, so the condition has to stay clear for `rearm_s` before it counts as starting again. The first sight never fires.
- `Alerts`: Replaced with a new one to forget what was seen, so a placed or newly mended car isn't warned about what it starts with.

## `crates/game/src/audio/buses.rs`

- `slider_to_amplitude`: Raises a slider position to the 1.66 power so that each +10 dB doubles perceived loudness and the slider tracks it.
- `Buses`: `None` is a bus that does not exist yet; Master always does.
- `DEFAULT_ENGINE_VOLUME`: Lives here, not in `mod.rs`, because the sound page compiles this file in to play its engine at the same level.
- `set_slider`: Sets a slider position on an existing bus and returns the dB written, or `None` when the bus is missing; `top_db` is the dB at full position.

## `crates/game/src/audio/engine_feed.rs`

- `local_frame`: Reads and clears the engine's one-shot flags. `dist_sq` is camera to car, `None` when there is no camera.

## `crates/game/src/audio/synth_config.rs`

- `synth_config`: The `config::Config` fields the engine synth (`synth::SynthConfig`) reads. `engine_feed` re-exports it, and `crates/labs` compiles this file in, so it may use only `config` and `synth`.

## `crates/game/src/audio/library.rs`

- `track_id`: The command-ring track id for a song's segment.
- `same_song_ids`: The other segments of a segment's song, in playing order from the one after it.
- `authored_files`: Every segment file the authored songs need, as `(track id, path under the asset root)`.

## `crates/game/src/audio/mod.rs`

- `BeepSpec`: A beep request with the configured defaults filled in.
- `new`: `headless` games keep the music state moving but queue no commands.
- `play_beep`: Zeros mean "the default"; queued to the audio thread unless headless.
- `play`: `gain_db` sets the row's own level against the rest of the mix, and `pan` replaces the row's.
- `play_outside`: `play` for a sound from outside the car, which the cockpit camera muffles.
- `play_message`: A row at the menu and countdown level, for a sound meant for this player alone.
- `play_shared`: For a sound that means the same to every split-screen player, so only the host's game plays it.
- `set_music_volume`: Applies a slider value; returns the clamped value for the caller to save.
- `set_engine_volume`: A slider at 0 is still a tiny gain in dB, so `update` mutes the engine bus for it.
- `update`: One frame of music: the director's decisions become commands, and the engine bus mutes while a loading screen is up or the engine volume is 0.
- `publish_engine`: Hands the engine state to the audio side: the frame replaces the slot's value, the cues each play once.
- `row`: The tick's `audio` row for the replay trace.
- `LONGEST_EASE_S`: The most time one drawn frame may ease the weather and forest by, so a long stall doesn't make them jump.
- `add_surroundings`: Weather and forest stay out of a seat's block, or split screen would play them once a player.
- `update_engine_audio`: Frame side: reads the engine's audio state and queues it. `camera` is where the player listens from.
- `note`: Queues a tick's noise for the next drawn frame. A gain that isn't finite is dropped.
- `play_noises`: Empties the queue even under a menu, so nothing old sounds when it closes.
- `heard_at`: Distance is from the camera, or from the car without one; pan is how far the place lies to the car's right.

## `crates/game/src/audio/car_feed.rs`

- `hear_car`: Runs once a tick, not once a frame, because several ticks can fall in one frame and a gear change or touchdown between them would be lost. It always empties `Car.impacts`.
- `car_now`: The handbrake is the player's input, not the car's brake, which the game holds by itself after the finish.
- `hear_tree`: Called once a tick with the largest tree felled, however many fall.
- `hear_warnings`: Runs at the end of each tick, after the run and the lobby have set the phase. A stage replay returns before it.
- `hear_driving`: A message about driving, dropped under a menu like every driving sound, and after a wreck.
- `hear_phase`: Called before `report_to_lobby`, which leaves the pay to the group's result in a lobby. `settled` runs again from that result, so it makes no sound.
- `hear_loss`: Not gated by the menu, because the Failed or Leaderboard page opens in the same tick.
- `into_stop`: Goes below 0 while the spring is out of its bump stop, so a rule can tell how far back out it came.
- `material`: The rules have their own `Material`, because the sound page compiles them without the physics.

## `crates/game/src/audio/car_noises.rs`

- `settle`: Takes in the car's state after it was put somewhere. The landing that follows is the drop onto its wheels, so it stays silent.

## `crates/game/src/audio/weather.rs`

- `Weather`: Keeps each noisy weather's own level, because `show_weather` changes the weather all at once outside free roam and `weather_fade` alone would let the old sound stop dead.

## `crates/game/src/audio/steam.rs`

- `COLD_SHARE`: A broken cooling system is heard even before the engine warms.

## `crates/game/src/audio/forest.rs`

- `Forest::step`: `count` is only called now and then, since searching the trees every frame is wasted work: the car moves little between counts and the level is eased anyway.

## `crates/game/src/audio/rattle.rs`

- `RattleIn`: `loads` are in quarters of the car's weight, 0 for a wheel in the air, so a landing is a jolt.
- `Rattle::step`: Runs once a tick, not once a frame, as a jolt lasts one tick.

## `crates/game/src/audio/driving.rs`

- `driving.rs`, `rolling.rs`, `skids.rs`, `stones.rs`, `sounds.rs`, `noise.rs`, `impacts.rs`, `falls.rs`, `scrape.rs`, `car_noises.rs`, `lobby_hits.rs`, `weather.rs`, `steam.rs`, `forest.rs` and `rattle.rs` may use only `config`, `synth` and each other (through `super::`), so that `crates/labs` can compile them in.
- `heard`: The last step of every layer. Pass the layer before distance; it applies `volume_db`.

## `crates/game/src/audio/rolling.rs`

- `mix`: Pitch, width, grains and peaks are averaged by loudness, so a wheel or surface fading to nothing leaves no step.
- `HISS_GRAINS_HZ`: The mixer reads 0 grains as a steady hiss, but on the way down to 0 they thin out into single clicks. This many already sound steady.
- `tyre`: `level` is halved because a side adds two wheels.

## `crates/game/src/audio/driving_feed.rs`

- `wheel_in`: A contact keeps its last values while its wheel is in the air, so only the tread speed is passed on then.

## `crates/game/src/audio/skids.rs`

- `skid`: `slip_use` jumps at walking pace, so a skid also needs some slip speed before it is heard.
- `HISS_GRAINS_HZ`: A steady row has 0 grains, which would blend with a crackling one into single clicks, so it counts as this many.

## `crates/game/src/audio/stones.rs`

- `Stones::step`: `due` is the random wait left, spent only while stones can hit and the gap is over. A hit adds the next wait to the overshoot instead of replacing it, so the rate is the same at any frame rate, but never goes below zero, or stones left over from a burst would be thrown after it.
- `BIG_ONES_RARITY`: The power a random share is raised to, so most stones are near `QUIETEST_DB` and few near full level.
- `LONGEST_STEP_S`: A longer wait between calls throws nothing, so a stall or a closed menu isn't caught up.

## `crates/game/src/audio/sounds.rs`

- `read`: A row with `gain` is a shot and one with `amp` a layer. A row that could never be heard is refused, and so is one with a field nothing reads, so a misspelt field can't quietly do nothing.
- `countdown_sound`: One beep for each second shown, the first included (the clock starts at `full_s`), then `go`.

## `crates/game/src/audio/music_director.rs`

- `Context`: What the game is showing this frame.
- `outgoing`: The song being left, and when the new one's first beat lands.
- `advance`: Moves the grid on to `now`; returns the segment to start, if one is due.
- `tick`: One frame at time `now`.
- `song_title`: The title of the song being heard: a new song takes over on its first beat, not when its lead-in starts.

## `crates/game/src/audio/schedule.rs`

- `fire_start`: When the incoming song's voice must start so its lead-in ends exactly at the handoff.
- `late_by`: How far past `start` we are, clamped into the lead-in so a late start never skips into the loop.
- `catch_up`: After a stall, skips whole loop bodies until the handoff is ahead of `now`, dropping the missed re-triggers.

## `crates/game/src/camera/chase.rs`

- `ChaseParams`: The `config::Config` fields the chase camera reads, plus the world's gravity.
- `Target`: What the camera reads off the car each tick. `wheelspin_excess` is `None` for targets with no drivetrain (replay and ghost bodies).
- `LookInput`: Look input for one tick: the angle the right stick points at (radians to the left, `None` when let go) and whether this is the camera in use (the mouse and touch swivel is the chase camera's only).
- `follow`: Whose car the camera is on: a watched player's id with its `Track::times_moved`, or `None` for the player's own. A change of car, or the watched car being put somewhere else, calls `retarget`.
- `look_by`: Swivel the view by `yaw` radians and count it as look input.
- `mouse_motion`: Mouse motion; the caller decides `may_look` (always on desktop, a drag or captured pointer on web).
- `paused`: The game paused or its window went away: a finger lifted meanwhile sends no release.
- `retarget`: The camera now follows a different car, or the same one put somewhere else at a standstill: drop the velocity history so the first tick reads no acceleration spike, and the eased travel direction, height, FOV, lean and shake so the camera sits at the new spot at once. Where the player was looking is kept.
- `tick`: One physics tick (`_timed_physics_process`).
- `update_shake`: Rotation-only shake: one intensity from impacts (a decaying envelope) and continuous sources, as three layered sines.

## `crates/game/src/camera/manager.rs`

- `SETTING_KEY`: The `Save` setting key the chosen mode is stored under (the mode's integer).
- `MODES`: Every camera with its settings-page name and text, in cycle order; the first is the default for a fresh profile.
- `View`: A camera's pose and field of view for the renderer.
- `per_car_offset`: A car's own `bonnet_cam_offset` (car-local metres) from its catalogue row; zero when it has none.
- `new`: `saved` is the profile's `camera_mode`, or `None` when unset; an unknown value falls back to the default.
- `cycle`: Advance to the next mode, wrapping. The caller persists `mode() as i64` under `SETTING_KEY`.
- `set_mode`: Jump to `mode` (the settings page). An integer that is not a mode changes nothing and returns `false`.
- `activate_current`: Hand control back to the player's chosen mode after another system borrowed the view; re-reads the saved choice.
- `refresh_bonnet`: Re-read the bonnet offset and fov from the config.
- `look_round`: Turn a camera seated on the car by a right-stick look, moving the eye out of the body when the look would show it.
- `cockpit_view`: The cockpit camera: the driver's eye at the same place in every car (`cockpit_offset`, car-local).
- `bonnet_view`: The bonnet camera: the car's transform times the shared offset plus the car's own `bonnet_cam_offset` (car-local).

## `crates/game/src/car_visual.rs`

- `WheelPose`: One wheel as drawn: hub in car space, steering about y, and spin about the axle in the renderer's sign (forward driving is negative).
- `lean`: Camber as a lean about the car's forward axis, signed for the wheel's side (positive tips the top towards -x).
- `wheel_poses`: One pose per physics wheel, in the car's wheel order. A tyre never draws above its authored mount: travel past it (`hidden_bump_travel`) is hidden. Its turn is the drivetrain's `spin_angle` alone, so a locked wheel is drawn still.
- `wheel_poses`: The same frame the tyre's heading comes from, so the drawn wheel and the simulated one agree. Only a solid axle's tilt is left out of the lean: the drawn axle adds it (`models::suspension::Rig::settle`).
- `lean_for`: The drawn lean (rotation about the car's forward axis) for a camber: negative camber (top in) tips a right wheel's top towards -x and a left wheel's towards +x.
- `exhaust_locals`: Tail pipes as (x, y, z, yaw degrees) in car space: the car's authored `exhaust_offsets`, else two straight-back pipes at the rear axle.
- `smoke_local`: Where engine smoke leaves the car: lateral and height from `engine_smoke_offset`, length from the engine's place along the wheelbase.
- `LampLevels`: How bright the head and tail lamps glow, each 0..1: headlights follow the night cone strength; tail lamps run dim with it and light fully under the foot brake.
- `headlight_amount`: The headlight cone's strength for weather `id`, 0..1: the weather row's `headlights` field.
- `lamp_locals`: Where a car's head and tail lamps sit in car space; a car with no authored entry has none.
- `lamp_levels`: The lamp brightness this tick: the shown weather's headlight strength and the car's brake lamp.
- `LampWear`: When each lamp of one drawn car broke (infinity while it works), so a broken one can flicker out. Lamps already broken at the first look are dead at once.
- `top_x`: A rotation about the car's forward axis by `lean` takes the point straight above the hub to (-sin, cos).
- `negative_camber_tips_the_top_of_either_wheel_towards_the_car_and_positive_away`: +x is the car's right: a right wheel's top going to -x is inwards, a left wheel's going to +x is inwards.

## `crates/game/src/cloud/auth.rs`

- `GUEST_AUTH_KEY`: Where the multiplayer guest session is kept, apart from the cloud-save account so a guest never syncs a save.
- `sign_outs`: Counts sign-outs so the manager can reset sync after one, whoever caused it.
- `code_in_link`: A link's `oobCode`. Links that open the app come from Firebase Hosting as `/__/auth/links?link=<the sign-in link, percent-encoded>`, so the code is looked for inside `link` too.
- `code_from`: The code from a pasted link or a bare code.
- `guest`: A separate session for multiplayer guests, stored under its own key.
- `token_fresh`: True when the id token can be sent as is, without a refresh first.
- `sign_in_anonymously`: A guest account with a real uid and no email, for players who never signed in.
- `restore`: Reloads the stored session (no token yet; the first call refreshes). Emits `SignedIn` when there is one.
- `message_for`: A player-facing sentence for a failed Identity Toolkit reply.

## `crates/game/src/cloud/busy.rs`

- `cover`: A full-screen cover that stays up at least `MIN_COVER_VISIBLE_SEC`, so a fast reply doesn't flash.
- `end`: Ends the busy state and returns how many more seconds the UI should keep the cover up first.
- `failure_text`: The one place a failed reply becomes player-facing text; empty when it succeeded.

## `crates/game/src/cloud/codec.rs`

- `os`: `std::env::consts::OS`: "macos", "windows", "linux", "android", "ios".
- `store_build`: Signed Play Store / App Store builds, the only ones whose links open the app.
- `link_domain`: The Firebase Hosting domain that serves the app-link files.
- `with_emulators_from_env`: Points at the local emulators when `FIREBASE_AUTH_EMULATOR_HOST` / `FIRESTORE_EMULATOR_HOST` are set.
- `sign_in_link_body`: The `sendOobCode` body. Store builds add the Hosting domain and app id so the emailed link opens the app; everywhere else the landing page shows a code to paste.

## `crates/game/src/cloud/mod.rs`

- `Out`: The outcome of any cloud call: `error` is player-facing text, `state` names how a sync ended.
- `Event`: What the cloud reports; the app drains them with `take_events`.
- `guest`: The multiplayer guest session, kept apart from the cloud-save account.
- `multiplayer_auth`: The Firebase config, id token and uid a lobby signs its room messages with. Not signed in: starts a guest (anonymous) sign-in and returns `Ok(None)` until it lands; call again each frame. A failed sign-in is returned once as `Err` with player-facing text.
- `multiplayer_auth`: Calling again after a failure waits a few seconds rather than asking the server again every frame.
- `forget_finished_sign_in`: Called each frame no lobby command is waiting, so a failure nobody waited for is not reported to the next attempt; a sign-in still running is kept and reused.
- `fresh_token`: A guest whose session the server refuses gets a new guest account; an expired cloud-save account is reported instead.
- `boot`: Restores the stored session and starts the first pull, or finishes a sign-in whose code came in on the page URL.
- `open_link`: A sign-in link, or a page query holding its `oobCode`, reached the app (an app link, or the web page's own URL); anything else is ignored.
- `resume`: The app came back to the foreground.
- `tick`: Advances every cloud call. The profile is lent to the async logic for the duration, so it always sees the live one.
- `set_suspended`: Holds sync off while something else (a benchmark) owns the profile.
- `set_may_land`: Whether the player is in the menus, the only place a newer cloud save may replace the one being played.
- `publish_local_wipe`: Uploads the blank profile after "New game", above the old cloud copy.
- `start_account_deletion`: Order matters: sync stops first so it cannot re-create the document mid-delete, and a stale sign-in is renewed by a fresh link before anything is deleted.

## `crates/game/src/cloud/net.rs`

- `Poller`: Returns the reply once it has arrived; `Err` is a transport failure (any HTTP status, even 4xx, is `Ok`).
- `Transport`: The app implements this over `platform::http::request`; tests use a fake server.
- `uri_encode`: Percent-encodes everything but the unreserved characters.
- `request_json`: Requests go out one at a time; a second caller waits its turn.
- `yield_now`: Resumes on the next tick.
- `Op`: The result slot of a spawned operation; `take` returns it once, after the operation finished.

## `crates/game/src/cloud/sync.rs`

- `PUSH_DEBOUNCE_SEC`: A disk write is free, a network round trip is not: bursts of progress collapse into one upload.
- `suspended`: Held while something else (a benchmark's throwaway world) owns the profile.
- `from_document`: `None` when the document has no `profile` field (unreadable).
- `has_progress`: Real progress is more than the starting garage and a couple of checkpoints; used to avoid overwriting a career with a blank world.
- `due`: True when a background sync should start now: the debounce timer fired with something to upload, or a retry timer fired (a retry runs with nothing to upload too, to look for a newer cloud copy).
- `conflict`: The cloud copy the player still has to choose about. The account page reads it from here, so the choice stays open until it is made.
- `unresolved`: "Keep this device" failed; without a connection, sync is let go again so the next check asks the player once more.
- `is_own_unanswered_upload`: The cloud copy is one this device sent without ever reading the reply (the game closed, or the connection dropped), so it is no news and no conflict. `remember_upload` writes a hash of the upload to disk before sending, because the game may be closed before the reply.
- `flush`: The last chance to upload (app closing); true when a pull should start now.
- `stop`: Turns sync off and waits out any round trip already under way.
- `restart`: Undoes `stop` and checks the cloud on the next tick, because changes made while sync was off asked for no upload. A retry already waiting keeps its later time.
- `push_wipe`: Uploads a freshly wiped profile above whatever revision the cloud holds now, discarding any waiting conflict. A lower revision would be ignored by devices further ahead, which would later upload the old progress again.
- `held`: A newer cloud copy (or a conflict) found while `may_land` was false. No upload starts while it is there. `chosen`: the player already picked "Use cloud" for it, so it lands without asking again.
- `land_held`: Called every tick. It skips while a check is under way, because that check lands or holds the copy itself.
- `land`: Decides between taking the copy and asking, at the moment it lands, because progress may have been made while it waited.
- `apply_remote`: Replaces the local profile with the cloud's copy, optionally backing the old one up first.

## `crates/game/src/cover.rs`

- `Layer`: One cover layer's tufts in a tile: key `"<kind>:<layer>"`, whether it is the far (bush dome) set, 12 floats per tuft.
- `stream`: Builds the tiles within `far_reach` of `at` (the 3x3 around it always, the rest a couple per tick, nearest first) and drops the far ones.
- `request`, `attach`: `stream` with the building done elsewhere: which tiles to build, each asked for once, and the answers. An answer for a tile since dropped is ignored. A late tile only appears late, so nothing is ever built here instead.

## `crates/game/src/build_jobs.rs`

- `cover_tiles_built_on_this_thread`: Counts for the tests that keep this work off the tick.
- `CoverSource`: All a cover or bush tile is worked out from, cheap to clone into a job.
- `SAPLING_RADIUS_M`: How wide a tree too small for a hitbox is to the car, as a bush radius.

## `crates/game/src/crowd.rs`

- `(module)`: Roadside spectator crowds: each group steers its members away from the car, the road, trees and each other, and knocks over whoever the car reaches. Scalars keep the precision the recorded crowd behaviour was made with: 2D vector parts are f32, every plain number is f64, and a vector times a float rounds the float to f32 first.
- `Params`: The crowd tuning from the config, as far as the crowd reads it.
- `CarSpine`: The line down the middle of the car that people are knocked by and flee from; `to_nose` runs from the centre to its front end, and it ends as far behind the centre. A zero `to_nose` is a point.
- `combine`: Fleeing and separation share the top tier; road and tree avoidance get the speed left over, then the anchor pull.
- `knock_launch_velocity`: Launch speed `speed x factor` clamped to the allowed band, aimed along `dir` tilted up by `lift_ratio`. Zero launch when the tilted direction cancels to nothing.
- `knock_launch`: What the car's motion does to a knocked body: its launch velocity and tumble spin. `forward` is the car's -Z axis, used when it is nearly stopped.
- `Knocked`: A member the car reached this tick; the caller turns it into a ragdoll and applies the drag.
- `sample_avoid`: The road and tree push at `pos`, sampled live: what the per-member cache approximates.
- `step`: One `_physics_process`: knock whoever the car reached (nobody while it is `overhead`, flying above their heads), then (every `sim_interval`th tick) steer the rest. Returns the members knocked.

## `crates/game/src/debug_draw.rs`

- `Vertex`: World position then RGBA.
- `BORDERS`: Border colour by ground detail level: near, mid, far.
- `BORDER_REACH_M`: Tiles with no corner or centre this close to the car (metres) are left out.
- `arrow`: Appends a shaft and two barbs as line-list pairs; nothing for a force too small to see.
- `arrows`: Line-list vertices for the force arrows.
- `tile_borders`: Line-list vertices outlining the loaded ground tiles near the car, draped on the terrain.
- `tile_fills`: Triangle-list vertices tinting the drawn ground near the car by its detail level, in the border colours.
- `tile_fills`: A far chunk is not drawn while the same ground has a mid mesh.
- `hull`: Triangle-list vertices for the hull prism.

## `crates/game/src/fitting.rs`

- `kit_mode`: The layout a drivetrain conversion part (`drivetrain:<mode>`) gives.
- `is_system`: A stock system every car has (engine, tyres, brakes and so on), as against a bought part.
- `follows`: The system whose level part `id` shares.
- `max_level`: The highest level `id` goes to: its own `max`, or `usual` when it has none.
- `AWD_KIT`: The one conversion a run's draft can offer, to a car not already driving all its wheels.
- `shop_parts`: Every part that can be bought for car `car_id`: the catalogue's, and a conversion to each layout it doesn't have.
- `shop_items`: Everything the Garage sells for `car_id`: every stock system, `shop_parts` and the engine swap, less rows marked `sold: false`.
- `swap_part`: The fitted id of an engine swap, `swap:<donor car>`. The bought id is plain `swap`, which never fits by itself because it names no engine.
- `starting_taken`: A run's starting taken levels from an owned record's fitted systems above stock, so the draft starts at their bought level.
- `groups`: The parts sorted into the upgrade menus' groups; empty groups are left out.
- `part_type`: A car holds one part of each type: every conversion is the same type.
- `price_pi`: The PI points a part is priced at when its row sets them, for a part whose worth the score can't measure.
- `mid_sentence`: A part label in lower case for the middle of a sentence, with AWD, RWD and FWD left in capitals.
- `drawback`: The fixed cost of having part `id` fitted, in a few words.
- `invulnerable`: The car takes no damage at all (the Indestructible upgrade).
- `pairs`: `(field, config key)` pairs of a part row's `table`.
- `apply_part`: Puts one part row on the car at `level` (from 1). A level only ever adds; a part's drawbacks don't change with it.
- `apply_part`: A car that already has this kind of boost from the factory keeps its own and gains the part's on top.
- `field`: The config half of fielding an owned car: the car's baseline, its engine swap, its switched-on parts, then its tuning. `base` is the config untouched by any earlier fielding.
- `field`: Engine levels add the same share of power with or without forced induction, so the stronger boost replaces base torque.
- `field`: A small engine turns a small blower, so it loses less to driving it.
- `crank_nm`: What the engine puts into the clutch flat out at `rpm`: its torque curve and boost, less its own friction.
- `top_speed_mps`: The fastest the car can still be pulling at its redline: that power against drag and rolling resistance.
- `top_speed_mps`: Just under the redline, where the torque curve cuts off.
- `limiter_mps`: The road speed at which top gear meets the redline.
- `gear_for_top_speed`: Sets the final drive so top gear reaches the redline at the car's top speed, whatever has been done to the engine. Streamlining (`drag_mult`, the share of drag it leaves) is left out, so it never lengthens the gears it should be helping.
- `streamlined`: The share of drag the Streamlining upgrade leaves on this car (1 without it).
- `drag_left`: The share of drag Streamlining leaves after `steps` picks: each takes its `step` share of what is left, so drag never reaches zero.
- `close_ratios`: A close-ratio box: one more gear than stock, all spaced afresh. Top gear keeps its ratio, first tops out at `first_share` of top speed or stays as stock if that is shorter, and each gap (as a ratio) is a power `shrink` of the one before, so the revs drop less with every upshift.
- `model_key`: Which model to draw for car `id`: its id, marked `+aero` when it wears its aero kit.
- `car_in_model_key`: The catalogue id in such a key. `Pose::car` is a key too, so look a peer's car up through this.
- `drawn_car`: The model of the car being driven: the kit shows with the bought part or any downforce upgrade.
- `apply`: Works the owned car's config out afresh and puts it on the driven car; false when the car isn't in the catalogue.
- `record`: A car record: model `id` with `parts` as (part id, level).
- `start`: Fields the driven car: keeps the saved record if it is this car's, else starts it bare; then applies it.
- `TUNING_KEY`: Profile setting: `{car id: tuning}`, every car's sliders. Written by `keep_tuning` on each slider move.
- `keep_tuning_of_old_records`: Saves from before `TUNING_KEY` hold tuning only in car records, which getting into a car replaces. Copied without asking for a cloud push: reading an old save is not progress and must not raise a conflict.
- `drive`: Makes `owned` the driven car's record and applies it, with the car's kept tuning in place of the record's (a saved run or free roam may hold an older one). A new way of getting into a car goes through this.
- `switch_to`: Makes `id` the driven car, with no parts, its kept tuning and no damage. Mending here matters because the new model loads later and `swap_car` keeps the damage; a model that fails to download also comes back through here (`sync_car` in `crates/app/src/local_player.rs`).
- `with_part`: `owned` with part `id` at `level`, in place of any of its type it had.
- `with_part_from`: `owned` with part `id` put back as `start` had it (its level, another part of its type, or none), to measure what a run added.
- `without_part`: `owned` without part `id`.
- `level_on`: The level part `id` is at on record `owned`; `None` when it isn't on it.
- `power_w`: The car's peak power in watts as fielded, with full boost: the most torque × engine speed on the engine's torque curve.
- `AERO_QUOTE_MPS`: Speed the aero line quotes downforce at (100 km/h), and g to turn newtons into kilograms.
- `MASS_NOTE_KG`: The least a mass change is mentioned beside another change (a part's own weight).
- `change_line`: One short line for what changes between the car fielded as `before` and as `after`: "+50 hp", "-100 kg", "+12% grip". Empty when they field the same (or either car isn't in the catalogue).

## `crates/game/src/flyover.rs`

- `LEG_M`: Metres of road each new leg asks for; a leg is appended before the camera's look-ahead runs out.
- `Tuning`: The tuning the flyover reads from `config/game.toml`.
- `at`: The point `d` metres along the line, between its samples.
- `step`: Moves the camera on by `dt` seconds; `false` when the road ran out and no new leg was found.
- `step`: The eased eye can cut a corner over a bank, so it is kept above the ground under it.
- `flyover_wanted`: Whether the menus between runs are up (main screen, rally pick, garage, …), so their backdrop flies along the roads.
- `flyover_view`: The flyover's camera, while it is on.
- `step_flyover`: Moves the main screen's flyover on one tick; the world then streams around it (`focus`).
- `step_flyover`: Every sample already flown, but the last, is closed, so a new leg never turns straight back.
- `step_flyover`: A dead end: start again somewhere else next tick, with a cut.

## `crates/game/src/hud/banner.rs`

- `tick`: Advances by `dt` (it runs while paused too, so the caller passes real frame time).

## `crates/game/src/hud/chrome.rs`

- `past_edges`: A box well beyond the HUD's screen on every side, for anything that must cover the whole window: that screen is only the phone's safe area.
- `map_close`: The full-screen map's bottom-left `< Back` button (drawn by `paint_map_frame`); a press there closes the map.
- `BARS`: The glyph's two bars, relative to the button's top-left.
- `paint_fullscreen_button`: Four corner brackets.
- `photo_exit`: Photo mode's touch buttons: Exit top-left, Shoot bottom-right, both inside the safe area `screen`.
- `paint_money`: The player's money (yellow) in a box left of the corner button, their level (light blue) left of that, and in a lobby its code and player count.
- `money_box`: One box as tall as the corner button, ending at `right_edge`; returns the x 8 px left of it for the next box.
- `paint_top_label_in`: A black box of text in `color`, centred across the top of the screen at `y`; returns the y just below it.
- `off_road_text`: The warning while the off-road clock runs: nothing until `warn_after` seconds, then the seconds left before the reset.
- `paint_minimap`: The minimap's square on screen; it shows the image given to `UiPass::set_image`.
- `paint_minimap_readout`: A short readout in the bottom middle of the minimap: the distance to go, or the money.
- `paint_stunt`: The last stunt's pay in a black box just above the minimap.
- `paint_minimap_lifted`: The same square, moved up by `lift` (negative) to clear the touch controls.
- `YAW_ROWS`: The yaw torque readout's rows: label, colour.
- `YAW_GAP`: Space between rows, and round the panel's edge.
- `paint_yaw`: The debug view's turning readout, bottom middle: the yaw torque the input wants, what the handling model asks for (eased toward the input), what the tyres make and the spin assist's push, each a bar from the middle (left of it turns the nose right, right of it left) scaled to `y.scale`, with its value in kN m. `lift` raises it clear of touch controls.
- `paint_yaw`: Positive (nose left) grows right of the middle; the heading says so.
- `BUTTON_CLEAR`: How far the top readouts stay from the fullscreen button, beside it or below it.

## `crates/game/src/hud/dial.rs`

- `Dial`: One frame's readings; a negative `hp`, `temp`, `boost` or `nitrous` means that gauge isn't shown.
- `home_rect`: Bottom-right, the same gap in from the edges as the minimap is at bottom-left.
- `scale_for`: Top of the scale for an engine with this redline: the next whole thousand at least 1000 rpm past it.
- `bezel_lit`: Bezel segments lit for a health fraction.
- `readout_boxes`: Where the speed (three digits wide), gear and ABS light sit, from the dial's centre; no label may cover them.
- `labels`: The words and scale numbers that fit, most important first.
- `TOUCH`: Boxes may overlap by this much, in pixels, before a label is dropped.
- `pips_lit`: Nitrous pips lit for a tank fraction.
- `rim_color`: The face's rim colour: warming to red as the engine heats past half temperature.
- `arc`: A flat-ended band of `w` centred on radius `r`, from angle `from` to `to` (either order).
- `ring_spans`: The stretches of one pixel row a ring can touch, a pixel wider at each end; `arc` tests only these, because the dial is painted every frame and most of a ring's box is its empty middle.
- `line`: A flat-ended line of width `w`.
- `paint`: Paints the dial with its top-left at `origin`; `seconds` drives the overheat blink.
- `paint`: The number ends at a fixed edge so "mph" stays still as the digits change.

## `crates/game/src/hud/gap.rs`

- `FULL_S`: The gap in seconds that fills a side of the bar.
- `paint`: The gap display from `y` down; returns the y just below its caption. Every digit sits in a slot as wide as a 0, so the number doesn't shift as the hundredths tick.
- `paint_beside`: The gap as a box on the mirror's right edge; draws nothing and returns false when it doesn't fit.
- `SHORT_ARM`: With less room than this on each side of the number, the bar goes under it.

## `crates/game/src/hud/hud.rs`

- `corner_index`: The grid cell for a wheel: front axle on the top row, left wheel in the left column.
- `grip_text`: One grip cell's text; `fraction` is not clamped (over 1 means sliding) and negative means no reading.
- `from_hsv`: HSV to RGBA.
- `Damage`: The car's damage readings this frame; `None` for a car with no damage model.
- `update_health`: Feeds the health and heat gauges from `Game::shown_car`; a watched player's pose carries no heat, so those readouts go blank.
- `update_gauges`: Feeds the rest of the dial from `Game::shown_car`; a reading it lacks is drawn as absent (-1).
- `update_damage`: Drives the dial's health rim, impact flash and heat gauge off the damage model.

## `crates/game/src/hud/live.rs`

- `COUNTDOWN_SCALE`: The countdown digits' size, a whole multiple of the body text so the pixel font stays sharp.
- `image`: A picture not yet uploaded, and its side; the host takes it.
- `lift`: How far up (negative) the minimap sits to clear the touch controls.
- `TELEPORT_ANYWHERE_KEY`: Profile setting the Settings → Dev "Teleport anywhere" toggle saves.
- `MapShot`: The map picture's centre, zoom and side in pixels; `place` turns it into a screen rect and texel scale for the current view, `stale` says when panning outran the margin, zoom stretched too far or the view rested at another zoom.
- `MAP_MARGIN` / `MAP_LEAD` / `MAP_STRETCH`: How far the painted map reaches past the screen, when it must be redone, and how far it may stretch meanwhile.
- `map_side`: The picture side: even, the screen's longer edge plus the margin either side.
- `MapPaint`: Runs one map picture on a worker with one texel per screen pixel at the shot's zoom; `clear_outside` makes past the level edge transparent.
- `page`: The open full-screen map's view and aim.
- `Picture`: A painted minimap picture and the ground it shows: its middle and width in metres.
- `update`: Steps the sat nav.
- `update`: The snow weather came or went: both maps are painted again, the small one at once.
- `paint_minimap_image`: While spectating the map follows the player being watched.
- `paint_minimap_image`: The map turns with the camera, so in a drift only the car's arrow swings.
- `paint_minimap_image`: The picture on screen may be older than the one `frame` asks for, so the car is placed on what it shows.
- `repaint_minimap`: Painting takes several frames' time, so only the first picture is painted here; later ones go to `take_job`.
- `repaint_minimap`: Opening the full map throws away a job that had not started.
- `map_picture`: The first map picture is painted at once; later ones are painted on a worker while the old one slides and scales in place.
- `open_at`: Clears the cached map picture and opens the map centred on the car, at least fit-zoom.
- `input`: Runs one map input and returns `MapOut::Teleport` with the aimed world spot snapped to the nearest road sample, unless `page.anywhere` is on; teleporting closes the map.
- `paint_map`: The dimmed backdrop, the mapped picture, car arrow, target ring on the road point (or pointer when anywhere), pointer/centre crosshair and Back button.
- `paint`: Paints the full map while it is open, else the HUD.
- `take_job`: Minimap or map painting for the host to run on a worker.

## `crates/game/src/hud/map.rs`

- `OUTSIDE`: The minimap's ground beyond the level's edge.
- `MapView`: World/screen conversion and fit zoom for the full-screen map: `zoom` is screen pixels per metre.
- `to_screen` / `to_world`: Convert between world metres and screen pixels around `center`.

## `crates/game/src/hud/map_page.rs`

- `(module)`: The full-screen map's state: open, view (centre and zoom in pixels per metre), pointer aim and drag, and the input it handles.
- `CLICK_PX`: A press that never strays this far before its release is a click; once it has, it stays a pan drag, even let go where it began.
- `ZOOM_MAX`: Zoom limit in pixels per metre; the minimum is half fit zoom.
- `MapInput`: Device event the map reacts to; positions are screen pixels.
- `wheel_factor`: Zoom for `dy` wheel notches, clamped to three.
- `MapPage::view`: The `MapView` for a screen rect and level width.
- `open_at`: Opens centred on the car, at least fit zoom.
- `zoom_by`: Zooms around a screen point, keeping the world spot under it still.
- `pan_held`: Held pan direction slides the map at `PAN_SPEED_PX` per second.
- `pinch_by`: Two fingers zoom by their spread while the ground at their midpoint follows the midpoint.
- `aim`: The pointer if there is one, else screen centre.
- `input`: Applies one event; returns the aimed world spot when a click/tap or Accept asks to teleport.

## `crates/game/src/hud/minimap.rs`

- `home_rect`: Bottom-left square (x, y, w, h) with no touch controls in the way; `gap` is the house font size.
- `Frame`: What the shader needs this frame; `redraw` means the north-up picture must be painted again, with `xf` = (scale, origin_x, origin_y) taking world spots to texture pixels.
- `on_map`: Where ground direction `dir` points on a minimap turned by `turn`.
- `route_due`: Decides whether the sat-nav line must be worked out again (the target changed, or the car moved `route_move_m`).
- `refresh`: `fwd` is the heading on the ground plane that the map turns to put at the top; `route_changed` is `route_due`'s answer for this frame.

## `crates/game/src/hud/minimap_paint.rs`

- `MapData`: The level's drawable features, gathered once from the bake and the level JSON.
- `snow`: The snow weather is on: the whole map is drawn snowy.
- `new`: `cover` is `terrain::cover::decode_cover(json)`, `buildings` is `world::building_footprints`.
- `Picture`: The north-up picture, `px` square, centred on world `at` and `pic_m` metres across.
- `paint_picture`: Paints the picture for the frame (`frame.xf` = scale, origin) and returns it as `px` x `px` RGB floats; `route` is the sat-nav line (empty for none).
- `snap_road`: The nearest road sample to a world spot, or the spot itself with no roads.
- `ARROW_RIM`: How far from the middle, in image widths, an off-map opponent is held.
- `Lens`: What of the round image depends only on its size: each pixel's place on the ground from the car, its rim shade and its alpha. `LiveHud` keeps one until the minimap changes size, because working it out every frame cost more than the rest of the HUD.
- `warp`: The round heading-up image, `side` pixels square (RGBA bytes): the picture scrolled, turned and tilted, cut to a circle with its black rim and the car's arrow, pointing `arrow` on the image (up is [0, -1]). `opponents` are the arrows of the pace ghost and the other players, each as metres from the car on the ground and the way it points on the image; the car's own arrow is drawn over them.
- `rim_arrow`: An arrow off the map waits on its rim, on the side it is.
- `map_uv`: Where a ground spot `offset` metres from the car lands on the round image, in 0..1 across it: `warp`'s mapping run backwards. The tilted view has no place for a spot far behind the car, so such a spot is first pulled straight towards the car, which keeps its bearing.
- `car_arrow`: The car's arrow on both maps: its tip and two tail corners, at `c` and pointing along `fwd` (a unit vector); `d` is the minimap's side.
- `fill_triangle`: Sets the pixels of a `d` x `d` RGBA buffer whose centres lie inside a triangle, visiting only the triangle's bounding box.

## `crates/game/src/hud/nav.rs`

- `to`: The destination the route leads to; the minimap redraws its line when this changes.
- `left_m`: Metres still to drive along the route to the finish; None with no destination or no route.
- `beam`: The finish's spot on the ground, where the column of light stands.
- `route_left`: Length of the drive from `p` through `pts` to `dest`.
- `RUN_ROUTE`: Starts the route name while a rally stage is on.
- `follow`: Distance left and the junction arrow for the car at `p` on the current route.
- `arrow_rows`: Instance rows placing the 3D arrow for a camera at `eye`; the renderer draws it (`App` hands them to `World::set_arrow`).

## `crates/game/src/hud/route_arrow.rs`

- `nearest_point`: Index of the route point nearest `p` (the first on ties).
- `next_junction`: The first junction after point `at` and within `reach` metres along the route.
- `ahead`: The route point `metres` along the route past point `i` (or the last point).
- `ARROW_MESH`: A flat arrow 4 m long pointing along +X, lying in the XY plane: three triangles' worth of corners.
- `rows`: Where the arrow floats: `x` is the horizontal direction it points; it is turned about its own length to face `eye`, so it never shows edge-on. Returns the three rows of the affine that places `ARROW_MESH` (the renderer's instance format).
- `corners`: The arrow's corners in world space (`rows` applied to `ARROW_MESH`).

## `crates/game/src/input/actions.rs`

- `(module)`: Live action state from raw device events, with two independent edge latches: one drained by the sim tick (so a tap shorter than a tick is still seen) and one drained per rendered frame (menus).
- `Ev`: One binding in Godot's numbering (keycodes, joypad button and axis indices).
- `Edges`: Bit per action (there are fewer than 32), set when the action went down or up since the last drain.
- `key`: `code` is the DOM-style key name the platform reports ("KeyW", "ArrowUp").
- `pad_button`: `name` is the Debug name of the platform's `PadButton`.
- `pad_axis`: `name` is the Debug name of the platform's `PadAxis`; `value` is as gilrs reports it (stick up is positive).
- `binds`: Whether `ev` is one of the events `action` currently responds to.
- `take_tick_edges`: Edges since the last tick; call once per sim tick.
- `take_frame_edges`: Edges since the last rendered frame; call once per frame.

## `crates/game/src/input/bindings.rs`

- `(module)`: Bindings are stored in Godot's numbering (keycodes, joypad button/axis indices) so saves made by the Godot version still load; this file holds the tables to and from the platform's names (DOM key codes, `PadButton`/`PadAxis` debug names) and the saved-dict form.
- `RIGHT_MODIFIERS`: Right-hand modifiers share the Godot code of their left twin.
- `pad_button_to_godot`: `name` is the Debug name of the platform's `PadButton`; the digital trigger buttons have no Godot index.
- `pad_axis_to_godot`: `name` is the Debug name of the platform's `PadAxis`. Godot reports stick-up as negative Y, gilrs as positive, so the sign multiplier (-1 for the Y axes) must be applied to the value.
- `Dict`: A saved event as the profile stores it: `{"type": "key", "keycode": 75}`. The profile layer converts this to and from JSON.
- `Bindings`: Action name -> slot name -> saved event; kept raw so unknown or odd entries survive a load and save unchanged.

## `crates/game/src/input/remap.rs`

- `(module)`: Rebinding model behind the settings "Key bindings" page: factory defaults from the action table plus the player's saved overrides (one keyboard slot and one controller slot per rebindable action).
- `REBINDABLE`: Rebindable actions in display order, with their labels.
- `bindings_to_json`: The saved `input_bindings` setting as JSON: `{action: {slot: {"type": "key", "keycode": 75}}}`.
- `bindings_from_json`: Reads the saved setting back; anything that isn't an action, slot and event object is skipped.
- `events`: The events an action responds to now: defaults, with each overridden slot replaced.
- `rebind`: Binds `ev` to the slot it belongs to and takes it from any other rebindable action; false (a no-op) if `slot` is not that slot. Picking what the slot already shows changes nothing and returns true.
- `YIELD_TO_REBINDS`: Actions that can't be rebound and give up a key while the player has it bound to something else. Worked out in `events`, not saved, so they get the key back by themselves.

## `crates/game/src/input/wheel.rs`

- `(module)`: A racing wheel as a driving input: raw axis readings (the code `gilrs` gives each axis) become steering and pedal strengths through a calibration the player's set-up wizard (`viewer --setup-wheel`) writes to `wheel.json`. Steering is a position in -1..=1 (negative left); pedals are 0..=1. While a calibrated wheel is the active device the game steers directly (`Car::direct_steering`): the wheel angle is the road-wheel angle.
- `WHEEL_FILE`: The storage key the calibration is kept under.
- `PedalCal`: A pedal: the raw reading with the foot off and with it flat down (either may be the larger).
- `SteerCal`: The wheel: raw readings at the centre and at each full lock.
- `position`: -1 (full left) to +1 (full right) before deadzone and curve.
- `lock_share`: Share of the wheel's travel that gives full lock: 1 is the whole range, 0.5 reaches full lock at half the turn.
- `deadzone`: Steering within this much of the centre reads as straight.
- `linearity`: Exponent applied to the steering position: 1 is linear, above 1 softens the middle.
- `without_device`: The code without the `@vendor:product` the platform adds; calibrations saved before that was added hold only this part.
- `Wheel`: Live readings run through a `WheelConfig`.
- `active`: Whether the wheel has reported since it was calibrated and is still plugged in, so a configured but unplugged wheel leaves keyboard and pad in charge.
- `unplugged`: Forgets the readings that came from this device, so a pedal held as the wheel is pulled out does not stay down.
- `steer`: -1 (left) to +1 (right).
- `Step`: The set-up steps, in order.
- `Wizard`: Learns a `WheelConfig` from what the player does at each step: the axis that moved furthest from its resting value is the one meant.
- `moved`: The axis (not in `skip`) now furthest from its resting value, with that rest value and the current one.
- `advance`: Takes what the player did in the current step and moves on; `Err` says what to ask again.
- `run_wizard`: Drives the wizard like a player would: every step, the named axes move and the rest sit still.

## `crates/game/src/lib.rs`

- `Game`: Everything one run of the game holds. A system a game was made without is absent (`None`), not stubbed with fake state.
- `wheel_driving`: A calibrated racing wheel is driving: the car steers directly from the wheel angle.
- `touch_driving`: The on-screen controls are driving. They have no shift buttons, so the gearbox shifts itself even when set to manual.
- `look_stick`: The angle the right stick points at (radians to the left of straight ahead), `None` when let go; the app sets it before `tick`.
- `car_swaps`: Counts `swap_car` calls and stage-replay jumps (`stage_replay`), so the renderer can drop the old tyre marks and particles.
- `fitted`: `config` with the driven car, its engine and its fitted parts applied.
- `paused`: The world stands still: only the in-stage (or free roam) pause menu and photo mode freeze it. Set through `hold_for_menu`.
- `menu_up`: A menu has the input: the car gets none, but the world keeps moving behind it.
- `debug_overlay`: The H key's debug view: force arrows, collision hull and dev readouts over a body-less car.
- `stream_out`: With `Some`, everything built round the car (`build_jobs::Work`) queues here for the app to run on workers instead of running inline; it hands them back through `stream_done`.

## `crates/game/src/load.rs`

- `GRAVITY`: The gravity the chase camera divides by to read acceleration in g.
- `JOBS_PER_TICK`: Ground jobs built on the tick thread per tick, until the app hands them to workers.
- `LevelFiles`: The bytes of one level's files: the bake, the level JSON and the `.buildings.bin`.
- `SharedLevel`: What every seat's `Game` on one level shares, decoded once. `cover` alone is 25 MB on Hafren (one byte per square metre). `json` leaves out the packed height, cover and tree data (`assets::level_json::drop_packed`): nothing reads it once decoded, and it is nearly all of the file.
- `on_bake`: `build` on a bake the caller already decoded, so the renderer and the game hold one copy.
- `Spawn`: Where the car starts: position and orientation quaternion.
- `LevelState`: The level-side state `Game` streams: the level JSON, the bush cover grid, the static scenery and the ground collision bodies in the physics world.
- `ground`: Each tile's body and the sample stride it was built at, so a finer rebuild replaces a coarse one.
- `active`: Where the shown start lines stand (what the renderer draws).
- `shop_labels`: Every shop's sign text in world space.
- `build_world_round`: Builds everything round a spot the car is about to be put at, on this thread even when the app has workers: the car lands before they could answer.
- `hull_half`: Half the hull's size along axis `k` (0 across, 2 along the car).
- `load`: `config` is the live tunables; `setup` is the car from `config::apply_car` with its geometry. The ground around `spawn` is built before this returns.
- `swap_car`: Puts a different car model (`setup`, geometry included) in the driven car's place, where it stands, then fields it from the profile. Fielding a car with a swapped engine calls `swap_car` again, so the new body's pose is synced first; without that the second swap would read an unset pose and put the car at the map's centre. Health and wear carry over: the profile switches to a car before its model has loaded, so the damage on the old body (a continued run's, say) already belongs to the new one. A car at 0 HP comes back whole.
- `put_car`: Every move of the driven car to a new spot (reset, respawn, teleport, stage start) goes through here: it stops the car dead, so the chase camera drops its velocity history too.
- `place_car_at`: The car upright on the ground at (`x`, `z`), turned `yaw` radians about the vertical.
- `focus`: Where the world is built around: the camera, moving with whatever it follows (the car, or a player being watched).
- `stream_world`: Keeps terrain, trees and fences built around the camera, and the ground and bush fields around the car wherever that is; does nothing for a game made with `Game::new`.

## `crates/game/src/pages/account.rs`

- `wipe_done`: A finished cloud wipe (true if it worked), held until the busy cover has gone down.
- `drive`: Call every frame: runs the page's requests, collects replies, and keeps the page and conflict prompt in step with the cloud.

## `crates/game/src/pages/common.rs`

- `Page`: A built page: its root (the nav is attached there) and what each pressable widget means.
- `rows`: A list page's focusable rows, which take a tap to select and another to press.
- `steps`: The rows among them whose value left and right change.
- `Intent`: What a nav outcome asks the host to do.
- `card_at`: The card under logical point `p`, if the page has a carousel.
- `select_card`: Puts the cursor on card `i`'s button; `glide_from` then slides the row to it.
- `row_x`: The row's current slide offset, for a drag to start from.
- `set_row_x`: Puts the row `x` pixels along and fades each card by how close it is to the middle.
- `glide_from`: A slide from where the row is now to the card holding the cursor, if it is not already there.
- `end_drag`: Drag release: walks from the selected card towards the row, taking each next card once the row is past `CAROUSEL.drag_step` of the way to its centre.
- `selected_card`: Index of the card holding the cursor.
- `sync_carousel`: Jumps the card row so the focused card sits in the middle.
- `CAROUSEL`: The card row's size and motion from the `card_carousel_*` keys.
- `Glide`: The row's slide between two offsets, eased out cubically (`TRANS_CUBIC`, `EASE_OUT`).
- `step`: Advances by `dt` seconds; returns the offset now and whether the slide is over.
- `card_alpha`: The selected card is opaque; the others fade back (`card_carousel_unselected_alpha`).
- `CARD_ICONS`: Every `icons/cards/*.png` the game can name (`Entry::icon`, a part's icon); the app loads each at start and packs it into the font atlas, so one missing here draws nothing.
- `CARD_VIEW_PAD`: How far the icon sits in from the art slot's edges; the card scroll view is this much taller than the cards, so they sit this far in.
- `carousel_x`: The row offset that puts card `i`'s middle on the screen's middle; cards can be wider than `CAROUSEL.card_w`, so it reads where layout put them.
- `back_button`: A `< Back` action button at the row height.
- `greyed`: Shown but can't be picked: the title is drawn in the muted colour.
- `icon`: An `icons/cards/` name drawn in the card's art slot (`generic` when empty).
- `car`: A catalogue car id shown spinning in 3D in the art slot instead of the icon (`CardUI`'s `car` entry key).
- `row`: On a list page: what the row does, the heading it sits under and the colour of its value (`extra`).
- `back_button`: Accept sends the key.
- `back_button`: Left and right send `<key>:-` and `<key>:+`.
- `back_button`: Text typed one character at a time: left and right send `<key>:-` and `<key>:+` (the cursor), up and down `<key>:up` and `<key>:down` (the character), Accept `<key>:ok`.
- `back_button`: Shown, never under the cursor.
- `header_roles`: Colours for `header` lines by index; missing ones are ink.
- `back`: The `< Back` action row button, with the key Back reports as; `None` for a page whose Back is the host's.
- `backdrop`: Dim the game behind the page (the pause overlay's backdrop).
- `actions`: More buttons beside Back.
- `card_page`: A titled row of cards, one focusable title button each, with the cursor on `selected`.
- `slider_row`: A panel (lit while its slider has the cursor) with the name over the value on the left and the slider over its end labels on the right.
- `footer`: Buttons along the bottom, which never scroll away.
- `backdrop`: Dim the game behind the page.
- `list_page`: The vertical counterpart of `card_page`: titled, scrolling rows (label left, value right) over a row of footer buttons.
- `list_page`: An unlettered button laid over the whole row takes the cursor and the taps.
- `sample_list`: A list longer than the screen, for the navigation check and the UI shot.

## `crates/game/src/pages/confirm.rs`

- `stats`: A before and after table under the body; empty for a plain question.
- `back_index`: The action Back triggers; a negative or out-of-range index means the first one.
- `open`: Opens the popup unless a modal is already up; `None` means refused.
- `dismiss`: Takes the popup down: it stops being a modal and is freed.

## `crates/game/src/pages/conflict.rs`

- `spec`: Decide later is first and the back action, so Back never overwrites either side.

## `crates/game/src/pages/damage.rs`

- `DamageReport::new`: Grades each corner's alignment and damper wear, and the cooling, into `Grade` levels; a timeline with no samples falls back to the current health.
- `DamageReport::nose_left`: Which wheels point left of straight, seen from above: positive toe, the same sign as steering left.
- `Grading::from_config`: The grade shares and the wear limits the grades are measured against.
- `layout`: The two cards and the check card's column positions, sized from the font so every grade word fits.
- `counted_percent`: The percentage shown during the scan, counting up to the exact final value.
- `paint`: Draws the title and both cards; the cards fade in, and the check card's rows reveal one after another.

## `crates/game/src/pages/gift.rs`

- `(module)`: The victory screen of a run won against a car you didn't own: the opponent's car is the player's. Gold rays turn behind the car's own spinning 3D picture (the car preview strip, drawn larger), which pops in with a burst of confetti; the title, the car's name and the run's totals drop in above and below. The page itself only has its two buttons.
- `Gift`: What the screen shows.
- `car`: The won car's catalogue id (its picture) and name.
- `beat`: Who was beaten ("You beat the …"), and the run's totals under the car with their colours.
- `MAX_SCALE`: Most the car picture is scaled up, and the share of the screen's height it may fill.
- `spring`: Overshoots a little before settling at 1, for the car's pop.
- `paint`: Paints the screen `t` seconds after it opened, in `area` above the button.
- `paint`: Slowly turning rays behind the car, grown in with the pop.
- `paint`: The car's own spinning picture, popping up to full size (in whole steps, so its pixels stay square).

## `crates/game/src/pages/join_code.rs`

- `ALPHABET`: The letters a room code is made of (`A`–`Z`).
- `slots`: The code's slots; a blank slot is a space in the stored code.
- `typed`: `code` and the cursor after a typed key: a code letter fills the cursor's slot and moves on, `back` clears the one before.
- `typed`: On a filled last slot, Backspace clears it where it stands.
- `complete`: The code once every slot is filled.
- `shown`: The code as shown: blanks as `_`, the cursor's slot in brackets.
- `keypad`: The on-screen letter keys as `type:<letter>` entries laid out in three QWERTY rows, with Delete (`type:back`) at the end of the bottom row.

## `crates/game/src/pages/loading.rs`

- `random_tip`: A tip other than `last`; `pick(n)` returns an index below `n` from the caller's random stream.
- `set_title`: A pinned title ignores later `set_title` calls; a trailing ellipsis is dropped because the dots animate it.
- `sync`: Pushes the state onto the labels.

## `crates/game/src/pages/menu_sound.rs`

- `code_typed`: The join code is typed straight into the game, past the menus, so the shell says when it changed.
- `of`: A press the page ignored is only heard for Accept and for a slider pushed past its end; Up at the top of a list stays silent, or a held key would buzz.
- `Gate`: One per screen (each split-screen seat has its own), fed wall-clock seconds.

## `crates/game/src/pages/menus.rs`

- `offer_spin`: `spun` remembers the last offer revealed, so only a new `RunPage::deal` spins; a popup or another page drops the spin, which leaves the cards landed.

- `Effect`: What the host must apply after a press; the menus own their own state, the game owns the rest.
- `(top level)`: A weather id to force, or "" to follow the level's own draw.
- `(top level)`: A card on a rally-run screen; the game moves the run on.
- `(top level)`: The pause menu's Quit run.
- `(top level)`: The pause menu's Map row raised the full-screen map.
- `ScrollDrag`: A finger dragging a settings list up or down; `moved` once it passed the tap threshold.
- `SliderDrag`: A held slider, by page key and the track rect it had when pressed: every change rebuilds the tree, so node ids and rects don't last.
- `pause_model`: The pause menu's own rows for what is on (a run, free roam); the host sets it before opening the menu.
- `pressed_again`: The press landed on a list row that already had the cursor, so releasing there presses it.
- `last_card`: The card the cursor was last on, which a button under the cards acts on.
- `caret_visible`: Whether a text field's caret is in the lit half of its blink.
- `wipe_body`: The wipe confirmation's body; the cloud line only when a cloud copy will also go.
- `open_at`: Opens the pause menu with the cursor on card `card`.
- `top`: The page that takes presses: the popup if one is up, else the main page.
- `show`: Rebuilds the tree for the current view; the cursor lands on `focus` (a page key) when it still exists.
- `refresh`: Rebuilds the page that is already up after a value on it changed, keeping its scroll; `show` starts a page at the top.
- `text_before`: What the field held when its text page opened, for Cancel.
- `leave_text_field`: Navigation ignores arrows while a field is edited, which would cut a gamepad off from Cancel and Done.
- `set_typed`: Replaces the whole text, which is what a phone's keyboard hands over.
- `set_account`: Runs every frame and must do nothing when nothing changed. A rebuild leaves the page without a layout until the next draw, so rebuilding each frame makes every tap miss.
- `rebuild_in_place`: Rebuilds what is up when something the player didn't press changed it (cloud status, window width), keeping the cursor (also a popup's), typing and scroll.
- `take_sounds`: What the presses since the last frame should sound like; the shell drains it even in photo mode, or the press that opened it would play on leaving.
- `toggle`: Esc or Start: opens the menu from the drive screen, else steps back like Back does.
- `press`: One direction, accept or back press.
- `step_press`: Left and right on a list's step row change its value, and Accept does nothing there but sound blocked (a code row also takes up, down and Accept); `None` for any other press.
- `show_conflict`: Puts the cloud's two diverged saves in front of the player, opening the menu if it is closed.
- `set_account`: Takes the cloud's current state for the account page, rebuilding it only when something shown changed.
- `type_if_editing`: Types `text` if a field is being edited; false means nothing was listening.
- `raise_popup`: A popup the game brings up by itself: it goes over the page that is up, or over a freshly opened pause menu when none is.
- `open_popup`: The page is rebuilt under the popup and again when it closes; both keep the cursor on the card it was on.
- `open_run`: Shows a rally-run screen over the game; the cursor stays on the card it was on when the same screen is refreshed.
- `open_run`: A list keeps its cursor by key and its scroll.
- `covers_run_screen`: Settings, the tune page or a prompt the game raised is up over that run screen, so a refresh must not take it away.
- `scroll_node`: The top page's scroll list and how far down it is.
- `results`: The stage-cleared picture to paint, when that screen is up.
- `replay_up`: Whether the stage replay is up: the game keeps running behind it.
- `close_run`: Closes a rally-run screen that has ended, along with any popup over it.
- `run_up`: Whether a rally-run screen is up with no popup over it.
- `start_capture`: Starts waiting for the key or pad press to bind to a `slot:action` button; false if `key` isn't one.
- `capture`: The press the player made while a binding button waited; a press from the other kind of device keeps waiting.
- `set_bindings`: Takes the saved `input_bindings` setting.
- `pause_up`: Every page but the Wrecked one pauses the game; a wreck keeps rolling behind its page.
- `set_weathers`: Takes the weather ids the Dev page's weather button steps through, and the one forced now ("" for Auto).
- `tick_busy`: Once per frame with the clock in seconds: the cloud cover goes up with the account request and stays at least `MIN_COVER_VISIBLE_SEC`.
- `show_save_failing`: Shows the warning that progress is not being saved, unless no menu is open or another popup is up. `account::drive` asks every frame until the player has read it (`save_warning_read`), because starting a run both saves and changes the screen, which closes a popup raised in that frame.
- `show_wipe_failed`: Shows the failure notice; false (nothing shown) when another popup is already up: popups don't stack.
- `busy_text`: Headline and detail for the cover: the wipe has its own words, other cloud calls a generic one.
- `hit`: The widget under `p` (logical pixels) that can take the cursor, topmost first; if none is, one whose row-high touch area holds `p`.
- `pointer_down`: A press: starts a card drag on a card page (unless it lands on a button outside the cards, like Back), else puts the cursor on the widget under `p` (a slider also jumps to `p`).
- `wheel`: Scrolls the page's list by mouse wheel notches (positive is down); a touchpad sends many small fractions of one.
- `pointer_up`: A release: ends a card drag (snapping to a card), presses the card or button that was tapped.
- `pointer_up`: A finger has no left and right, so a second tap steps a value up.
- `glide_tick`: Steps the card row's slide.
- `glide_tick`: Card widths are only known once laid out, so a row at rest re-centres on its card every frame.
- `update`: Once per frame: the opening cursor grabs of every page in the tree.

## `crates/game/src/pages/mod.rs`

- `registry`: Every page with a default model, for the navigation check.

## `crates/game/src/pages/pause.rs`

- `PauseModel`: Host rows beside the built-in ones.
- `run`: The pause menu during a rally run: Quit run beside the usual rows.
- `narrow`: The bottom bar has no room for three buttons, so Settings goes in the list; set from the window's width.
- `leave_entry`: The extra that ends the run or free roam. It is kept away from Resume, and Down from the list never lands on it.
- `PauseEffect`: What the host must do after a press.
- `return_card`: The card to put the cursor on when the menu is shown again.
- `set_armed`: Armed only once the world has loaded; disarming never closes an open menu.
- `button_visible`: The pause button is offered only while the menu is armed and closed.
- `input`: Esc/Start toggle the menu; Back steps out of settings, else resumes. `modal_up` is a popup or the cloud cover.
- `pick`: A card was activated.
- `returned`: The host's page (map, garage, photo mode) closed: show the menu again on the card that opened it.

## `crates/game/src/pages/results.rs`

- `(module)`: The stage-cleared screen's picture, built like the roadmap: the same stage strip over a panel. The page itself only has Continue.
- `time_s`: The time the stage is judged on, with `penalty_s` already in it; none (shown as DNF) for a player who never reached the finish.
- `lines`: Each source of pay and what it earned.
- `purse`: The purse with this stage's pay already in it.
- `counted_on`: Whether any amount on screen changed between two page times while still counting, which the shell ticks on. False once everything has landed, so a jump to the end is silent.
- `counted_at`: When the total has finished counting; the total hops, the coins burst and the purse counts from then.
- `layout`: The block is centred between the top and the Continue button. When the columns get too narrow they stack, with the big figures at title size beside their labels.
- `time_rows`: In a lobby a player can clear a stage behind the target, because someone else beat it.
- `paint_burst`: Scattered but repeatable: a different multiple of an irrational step for each quality.
- `graph_room`: What the rows leave free at the bottom of the time panel. Rows on a short screen spread over the whole panel, so there is none.

## `crates/game/src/pages/stage_graph.rs`

- `(module)`: Distance along the stage (up) against the stage clock (across), one curve per player and the target's.
- `curves`: You first and the target last, which is the order of the key; painted in reverse, so your line lies on top.
- `StageGraph::of`: Colours go by join order, so a player keeps theirs unless somebody leaves. A player who left the lobby has no number and is called Left.
- `paint`: The key goes first when the height is short, then the whole graph.
- `paint_curve`: Works in columns of 2 px, each filled from the lowest to the highest point the curve has in it, so a checkpoint reset shows as a drop and the line never breaks. Equal neighbouring columns become one quad.

## `crates/game/src/pages/spin.rs`

- `filler`: The reel above and behind the landing card; it starts on the last entry and avoids showing the pick right beside itself.
- `WIND_UP`, `turned`: The share of the spin spent speeding up; after it the reel slows along a cubic.

## `crates/game/src/pages/ready.rs`

- `(module)`: The page itself only has the two buttons; both panels are painted here, over the undimmed world.
- `TUNE`: The run key the menus catch themselves to open the tune page; it never reaches the game.
- `Upgrade::level`, `top`: The level the car is on and the highest it can reach, both counting stock as level 1. The squares leave stock out: one per upgrade there is, filled for each the car has.
- `Upgrade::change`: What this run's levels changed, against the car as it left the garage.
- `layout`: Panels sit either side of the car; on a narrow screen they stack. `roomy` rows have an icon and the change under the name; when they don't fit, every row is one line of text.
- `Leaving`: The last frame of the page, replayed with each quad moved towards its edge while the countdown runs. Offsets are whole `PATTERN_PERIOD`s, as checkers are fixed to the screen and would flicker between other steps.
- `fit_change`: Drops whole pieces from the end of a long change rather than cutting one short.

## `crates/game/src/pages/roadmap.rs`

- `(module)`: The briefing before each stage. The page itself only has the start button; everything else is painted here. Cleared stages in the strip fill green one after another, the next one has the green underline, the rest wait dim.
- `done`: Stages cleared so far; the stage about to be driven is `done + 1`.
- `length_m`, `target`: Those of the stage already built behind the screen, not the planned length. Later stages have no route yet, so the strip shows only their numbers.
- `layout`: Both cars show at every size; on a narrow screen the route goes and its length becomes one of the facts.
- `paint_split`: The slash is drawn as thin bands, each a few plain quads, so the whole split stays in the UI's one draw call.
- `paint_side`: The previews are never drawn inside `DrawList::clipped`: a clipped preview keeps its size but its picture shifts, because it is sampled from the quad's corner.

## `crates/game/src/pages/run.rs`

- `RunPage`: What a run screen shows; `Game::run_page` builds it, the menus draw it and send each press back as `Effect::RunKey`.
- `id`: Which screen this is, so a refresh of the same screen keeps the cursor.
- `back_key`: What Back means: a card key, or `None` for a screen that can't be left with Back.
- `results`: Set on the stage-cleared screen, which is painted by `results::paint` over a lone button instead of cards.
- `confirm`: A popup over the page (the draft's before-and-after figures); its keys come back as run keys.
- `gift`: Set on the gift screen after a won run, painted by `gift::paint` over a lone button.
- `roadmap`: Set on the roadmap before a stage, painted by `roadmap::paint` over a lone button.
- `ready`: Set on the last screen before a stage, painted by `ready::paint` over two buttons, with no dimming.
- `replay`: The stage replay: the game plays on behind a lone button, with no dimming.
- `list`: Drawn as a list (`entries` are its rows) instead of cards.
- `header_roles`: A list's header colours, in `header`'s order; plain where it has none.
- `footer`: A list's buttons along the bottom.
- `actions`: A card page's buttons beside Back.
- `button_page`: The entries as buttons along the bottom of a dimmed screen.
- `button_page`: Boxed, because behind these lines is usually the sky.
- `default_build`: The main screen with a placeholder model, for the navigation check.

## `crates/game/src/pages/settings.rs`

- `Settings`: Which sub-page is showing; Back steps out of a sub-page to the list, then out of the menu.
- `go_back`: `true` when it stepped back within the menu, `false` when the menu itself should close.
- `open`: Goes to the page a row's key opens; `false` when the key opens none.
- `key`: The row that opens the page showing, so Back can land on it.
- `can_fullscreen`: Phones are always full-screen, so only desktop and web offer the toggle.
- `touch`: Touch controls are on, so the keyboard-only Key bindings page is hidden.
- `dev_status`: What the last Dev action did, shown under the page heading.
- `binds`: The keyboard and controller text of each `BINDINGS` row; empty shows the factory text.
- `capturing`: The binding button waiting for a key or pad press.
- `AccountModel`: What the account page shows and what the player has typed into it.
- `build`: The settings panel: a SETTINGS title, the page in a scroll, and one Back button along the bottom.
- `options`: The name-and-blurb rows of the display, camera and scheme pages; the chosen one is highlighted and opens the cursor.
- `scheme_diagram`: A miniature phone screen showing one touch-control scheme (ids as in `SCHEME_OPTIONS`), beside the row's text.

## `crates/game/src/persist.rs`

- `RETIRED`: Keys earlier versions wrote; a wipe still clears them out of old saves. Old saves' keys nothing reads now; a new game still clears them (`level_map_seen` was the minimap's discovery fog).
- `Progress`: The progress the game holds in memory, in the shape it is saved under `settings`.
- `wiped`: Set by `new_game`; the shell takes it to clear its own state (open conversation).
- `reboot`: Set once a wipe is fully done (cloud answered, any failure notice dismissed); the app then restarts the game like a fresh launch.
- `give_starter_car`: A player who owns no car starts with the default one.
- `car_value`: The car being driven in the shape of the `level_car` setting: its owned entry, else just its model id; `Null` when the game has no car id.
- `start`: Call once the level is loaded: reads the save, applies the stored progress, restores the cloud session and finishes a sign-in whose code came in on the page URL.
- `saved_car`: The model id of the car saved last time, for choosing which car to build before the game exists.
- `starting_car`: The car a play session starts in: the saved one if the catalogue still has it, else the new-player default (`level_car_id`), never the replay's.
- `frame`: Call every frame with the wall clock in seconds. A profile replaced outside the menus can only be a wipe, so what is going on is ended before the new profile is applied.
- `record`: Leaves equal values alone, because setting a progress key marks the save as unsynced and a waiting cloud save would then ask the player to choose for nothing.
- `drive_saved`: Takes the car's sliders from `car_tuning`, which is newer than the `level_car` record when a slider was moved in free roam.
- `flush`: The window is closing, hidden or paused: write everything now and let the cloud try a last upload.
- `new_game`: Starts a new game: forgets the progress kept in the device settings, wipes the career, puts the game back to a first-time player's (the default car at the spawn), then uploads the starting money and car over the cloud copy. They are written out because `apply` keeps the running game's money and cars when a save lacks them, so an empty save would not reach a device that is playing. Free roam ends first, as its car is never saved as the driven one.
- `open_link`: An emailed sign-in link opened the app.

## `crates/game/src/profile.rs`

- `changes`: Counters for profile changes, flushes and replacements: watchers remember the last value they saw.
- `save`: Marks the profile dirty. `sync` false is churn (where the car is): written to disk, but not worth a cloud upload.
- `flush_and_sync`: The single "we are about to go away" entry point (close, pause, page hidden).
- `reset_new_game`: Wipes the career but keeps the cloud bookkeeping (so the wipe uploads above the old copy) and the device's settings.
- `adopt_profile`: Swaps in a profile from the cloud through the same migrate and sanitise path as a file; `false` (nothing changed) when it is from a newer build. Settings stay on this device.
- `write_conflict_backup`: A copy nothing rotates, so "use cloud" chosen by mistake is recoverable.
- `models`: The model of each owned car. An entry of `cars` is a model id, or a record with a `model_id`, so ask this or `owns` and never compare entries.
- `set_setting`: Device preferences are never uploaded, so changing one owes the cloud nothing.
- `undeclared_keys`: Top-level keys code wrote that `default_profile()` does not declare (and the file did not already carry).

## `crates/game/src/replay.rs`

- `STRIDE`: Floats per recorded tick: basis 9, origin 3, linear velocity 3, angular velocity 3, throttle, steer, handbrake.
- `Var`: A decoded Godot `store_var` value (the `.rec` format), only the types a recording holds.
- `container_type`: The element type a typed Array or Dictionary announces before its contents.
- `Pose`: One recorded tick's pose of the car.
- `PoseState`: The pose with its velocities as plain arrays, ready for the physics world.
- `parse`: Decodes the bytes `FileAccess.store_var` wrote: a u32 length, then one Dictionary.
- `len`: Recorded ticks: the input rows of a format 2 file, else the pose rows.

## `crates/game/src/save.rs`

- `SCHEMA_VERSION`: Any other version, older or newer, is refused and the player starts fresh; nothing migrates.
- `Store`: Named text blobs that survive restarts; the app backs it with `platform::Storage`.
- `migrate`: Refuses any schema but the current one (`None`) and backfills keys a correctly versioned file lacks; unknown keys stay.
- `sanitise`: Drops owned cars whose model is gone; `None` keeps them all. Repoints (or drops) a world whose active car was dropped.
- `load_or_new`: Primary file, then the `.tmp` of a write whose rename failed, then `.bak`, then a fresh default. An unreadable primary is copied to `.corrupt.bak`, and a newer build's profile to `.newer.bak`, since saving replaces them.
- `write_profile`: Keeps the previous file as `.bak` for one generation, unless that file is unreadable, so `.bak` stays the last good copy; `Store::set` is itself atomic. A failed backup doesn't stop the save. It is reported only when the save itself lands, so retries against a full disk don't fill the log.
- `iso_utc`: `YYYY-MM-DDTHH:MM:SS` in UTC for a Unix time in seconds.

## `crates/game/src/shell/fps.rs`

- `default_cap`: Config's cap for this platform: web gives touch its own cap, native mobile has one, else desktop.
- `budget_ms`: Milliseconds one frame may take under `cap` (0 means a 60 fps budget).

## `crates/game/src/shell/orbit.rs`

- `start`: Starts circling `centre` from wherever the camera `from` is now.
- `is_for`: Whether a request for `centre` is the orbit already running, so it should carry on rather than restart.
- `FlyIn`: The flight from the run page orbit to the driving camera once a stage is started.
- `FlyIn::turn`: How far round the car is still to go. Kept from step to step, so a flight from dead ahead can't change its mind about which way round to go.
- `FlyIn::step`: The height closes in later than the rest, so the eye comes over the roof and not through the boot.
- `IdleOrbit`: The slow circle round a car left standing: fades in from the driving camera, and any press drops it at once.
- `set_away`: While the window is unfocused there is no wait.
- `step`: The camera to use instead of `view`, once the car at `car` has been left alone long enough, or at once if the player is away.

## `crates/game/src/shell/photo.rs`

- `max_range_m`: How far the camera may fly from where it entered, in metres; 0 means no limit.
- `pad_move`: Gamepad axes as the camera-local axis triple (x right, y up, z forward); a stick's up reads negative.
- `zoom_look_scale`: Look speed scale at lens `fov` against `base_fov`: the ratio of view widths, never above 1.
- `enter`: Seats the camera on the gameplay camera's transform and lens; roll is dropped.
- `basis`: Yaw about world up, then pitch about the new right, so the horizon stays level.
- `look_by`: Turns by a yaw/pitch delta in radians, slowed as the lens zooms in.
- `look_stick`: A right stick's look for one frame of `dt` seconds.
- `zoom_by`: Pinching apart (factor above 1) narrows the lens; the result stays inside the configured range.
- `wheel`: Mouse wheel notches turned, up (positive) zooms in; a trackpad sends many small fractions of a notch, and 0 for a sideways scroll.
- `apply_move`: Flies for `dt` seconds along a camera-local axis; forward and right are flattened to horizontal and up is world up.

## `crates/game/src/spectators.rs`

- `(module)`: The level's roadside crowds: which groups exist near the car, where their members stand, who is knocked into a ragdoll. The steering itself is `crowd::Group`; this file places the groups, spawns and drops them with distance, and turns each knocked member into a Jolt capsule from `physics::ragdoll`.
- `GroupDef`: One entry of the save's `spectators`: a disc of `n` people.
- `on_road`: They may stand on the road (a road closed to the car behind tape).
- `Models`: The baked figures, one per `kind: "spectator"` entry of the buildings bin: how far each one's feet sit above its origin, and the ragdoll capsule that fits the largest.
- `from_aabbs`: From each figure's mesh bounds `[x, y, z, size x, size y, z]` in node order.
- `from_buildings`: From the buildings bin's spectator entries, in file order; an error when there are none.
- `CarPose`: Where a car is, as the crowds see it at the start of a tick.
- `spine_half_m`: Half the car's length less half its width, so a circle of the car's half width run along the spine touches the bumpers.
- `Body`: A knocked-over member: its ragdoll body in the physics world.
- `Live`: A group that exists because the car is near.
- `Figure`: A standing person to draw.
- `live`: In the order the groups were spawned; `None` is a group that placed nobody (kept, so it isn't rebuilt every check).
- `wants_alive`: A group appears inside `spawn_m` and stays until the car is past `despawn_m`.
- `place`: Up to `count` seeded standing spots inside the disc, off the road, clear of obstacles and `separation` apart.
- `edge_homes`: Each member's spot just off the road's edge when there is room, else where it stands. `cells` is the road in the order it was rasterised. `blocked` spots (too near a tree or wall) are stepped past.
- `assign_models`: A model index per member, seeded so a respawned group looks the same; `umbrella` picks within the second half of the baked models (the umbrella set) instead of the first.
- `umbrella_weather`: Whether the weather id carries umbrellas: only `storm`.
- `set_weather`: Records the weather's model set and reassigns every live group's models when it changes.
- `road_cells_near`: The road cells in the box round `centre`, in raster order, where `surface` gives the road weight.
- `tree_points_near`: Baked tree positions within `reach` of `centre`.
- `footprint_points`: Points round and inside each building, farm part and shop outline, for crowds to stand and steer clear of. The inside points start 1.5 m in, past the reach of people outside, so they only stop placement indoors.
- `defs_from_json`: The save's `spectators` list: each `{x, z, r, n}`.
- `params_from`: The crowd's `config/game.toml` tuning as `Params`.
- `set_extra`: Replaces the groups added on top of the save's own, dropping any of the old ones alive.
- `restart`: Drops every crowd and places the ones near `car` afresh.
- `tick`: One physics tick: refresh by distance every `CHECK_S`, then each live group in order. Returns how many members the car knocked down.
- `refresh`: Spawns the groups the car has come near and frees the ones it has left.
- `figures`: The people still standing, feet on `ground(x, z)`.
- `fallen`: The knocked-over people: model and the ragdoll's pose.
- `step_group`: One group's tick: knock whoever the car reached, steer the rest, retire ragdolls left behind.

## `crates/game/src/stage_replay.rs`

- `(module)`: The stage replay shown before the stage results: the stage just driven, played back on a loop under a director camera until the player presses Continue (`features/stage-replay.md`). Recording keeps, per tick, the body's pose and velocities before the physics step and the input the car was given. Playback sets that pose each tick, then runs the real car tick with that input (the benchmark's pose feed), so the engine note, gear changes, suspension, wheel spin, dust, exhaust flames and smoke all come out of the live simulation. Each loop starts from the car as it stood at the green light; after the replay the car is put back as it finished.
- `Frame`: One recorded tick: the body's state (position, rotation xyzw, linear and angular velocity) and the car's input.
- `vehicle`: The car's own pose and velocities, which can differ from the body's (`Vehicle::transform` and its velocities).
- `direct_steering`: Whether a racing wheel was steering the car directly, with none of the steering assists: the same input steers differently otherwise.
- `steer_assist`: Whether the steering assist was on for this tick, whatever the setting says now.
- `CarState`: Everything about the car a replay changes, so it can be put back.
- `set_body`: Not `Vehicle::sync`: that re-casts the suspension and would step the springs a second time in the tick.
- `KEY_EVERY`: Ticks between full car keyframes. The physics engine keeps state of its own that can't be copied (contact caches), so a replayed tick can differ a hair from the driven one; snapping to a keyframe this often keeps the engine and wheels in step with the drive (a gear change lands within this many ticks of where it was).
- `Tape`: A stage being recorded: each tick since the green light, and the whole car every `KEY_EVERY` ticks from the first.
- `Playback`: A replay on screen.
- `after`: The car as it finished, put back when the replay ends.
- `felled_after`: The trees lying when the replay started, put back when it ends.
- `Fell`: A tree knocked over on the stage, so the replay can fell it again; the tape pairs it with the frame it happened in.
- `record_stage_tick`: Records this tick of a stage being driven; call before the car's tick with the input it is given.
- `start_stage_replay`: Starts playing the recorded stage, if there is one; false when there is nothing to show.
- `stop_stage_replay`: Ends the replay and puts the car back as it finished the stage.
- `restart_playback`: The car jumps back to the start line: the renderer starts its dust and tyre marks afresh rather than streaking.
- `tick_playback`: One tick of the replay in place of the driven tick: the recorded pose, then the car's own tick on the recorded input.
- `tick_playback`: The replayed car is a ghost of the run: it shows the damage the last keyframe recorded, takes none of its own and fells nothing.
- `replay_view`: The replay camera's view, while a replay is on.
- `Shot`: The shots the replay cuts between, in turn.
- `replay_view`: Circles the car.
- `replay_view`: A fixed offset off to one side and above.
- `replay_view`: Low at the front wheel, looking down the road.
- `replay_view`: High and pulled back: the helicopter.
- `replay_view`: Planted on the verge up the road, holding still while the car passes.
- `SHOT_DWELL_S`: Seconds each tracking shot holds; the roadside shot cuts when the car has passed instead.
- `CLEARANCE_M`: The least height a camera keeps over the ground under it.
- `Director`: The replay's camera director: five shots with dwell and roadside rules, and the constant-subject-size zoom on the roadside and helicopter shots.
- `cut`: Back to the first shot, as at the start of a loop.
- `plant_at`: On a bank above the road the camera stands on top; in a dip it is lifted to the road's height so it can see.
- `step`: One step of `dt` seconds following the car at `car`; `ground` gives the terrain height under a point.
- `step`: Never under the ground (the wheel camera rides with the car, so it is left alone).
- `target_fov`: The lens for this shot at `distance` from the car: the base lens for tracking shots, the framing zoom for the others.

## `crates/game/src/streamer.rs`

- `Work`: One ground build, `Send`, so the app can run it on a worker and hand the result to `Streamer::finish` at a tick boundary.
- `ground_rev`: Moves when a chunk, a hole or a horizon cut may have changed. The numbers come from one counter for the whole program, so another level's streamer never shows one already seen.
- `holes`: Per mid/far chunk, a bit per near tile that has a detailed mesh over it (bit = z * tiles_per_chunk + x).
- `stale`: Builds handed out before the snow changed: built again here when they come back.
- `tick`: Replans when the focus changed chunk or the timer ran out, then returns up to `max` queued jobs not yet handed out (the head of the queue first).
- `build_waiting_collision`: Does up to `max` queued collision-only jobs here. They draw nothing, so sending them to a worker would build a mesh only to throw it away and hold up the ground ahead.
- `finish`: Takes a finished build at a tick boundary: attaches the mesh, builds collision, recuts holes. A near tile whose neighbours changed while it was building gets its new edges here, because the planner already counts those edges as drawn.
- `built_on_the_tick`: How often `guard_collision` had to build ground itself.
- `guard_collision`: Builds the collision under the car at once if it has none (the safety net under a fast car, a teleport or a car parked far from the camera).
- `rebuild_meshes`: The ground's look changed (the snow came or went): every mesh already built is built again, here, and builds still out on workers are built again when they come back. Collision and the plan are untouched.
- `settle`: Replay mode: plan from here and build everything on this thread before returning.
- `terrain`: A tiny flat-ish level with one road across it.

## `crates/game/src/tick.rs`

- `ACTIONS`: The driver's input actions in `TickInput` order; a `.rec` recording's input rows use the same order.
- `TickInput`: One tick of driver input: a strength per action, then a bitmask of the actions that went down this tick.
- `tick`: Advances the game one physics tick. A paused game does nothing; `present` and the UI still run. The call order is fixed because replays depend on it: script, recorded pose, snow, flyover, streaming, falling trees, spectators, then (unless replaying) the car, chase camera, weather, road recovery, run and lobby.
- `tick_replay`: One tick of the loaded recording, driven by its own input row; false when it has ended.
- `run_script`: `trace::act` for every scripted step due this tick.
- `step_snow`: Snow under the car (`tick_snow`), only on a level.
- `course_afresh`: Felled trees and everyone near the car stand in their place again, for a stage starting or starting over.
- `crowds_afresh`: Everyone near the car stands in their place again, at once.
- `step_spectators`: The roadside crowds: refresh by distance, steer, knock and ragdoll, round the watched player's car while spectating (its knocks neither pay nor slow this player's car). Runs before the car, so it sees last tick's pose.
- `step_car`: The car's own tick (`Car::tick`): input, bushes, the physics step, then `after_car`.
- `step_car`: On the line the handbrake is held, which declutches, so the throttle only revs the engine. Past the finish line, and behind any menu, the driver stands on the brakes and the handbrake (just the handbrake once stopped, so the brake pedal doesn't select reverse).
- `step_car`: Past the finish line or behind a menu nothing the car meets damages it.
- `step_chase_camera`: The chase camera follows the car after the physics step; the bonnet and cockpit cameras are read off the car by `view`.
- `look_mouse`: Mouse motion of `dx` pixels swivels the chase camera; `may_look` is false when the pointer is not captured (web without a drag).
- `look_touch_pressed`: A finger went down; `on_controls` is true when it landed on something that drives the car, so it cannot look.
- `look_touch_drag`: A look finger moved `dx` pixels.
- `hold_for_menu`: A menu opens (`up`) or closes. Menus take the input; the world only freezes for a menu over a stage or free roam, where the player paused mid-drive. In a lobby it never freezes: the others are still driving.
- `view`: The camera the player sees through, after this tick; `None` for a game made without cameras.
- `in_cockpit`: Whether the player is looking from the driver's seat, so the renderer draws the cockpit and hides the body. Never during a stage replay, whose director camera films the whole car from outside.
- `step_weather`: The weather clock (`tick_weather`) and the shop yard, only on a level.
- `step_road_recovery`: A car left standing behind a menu is not put back on the road under the player's feet. Revving through the countdown is not being stuck, or the car would be reset to the start line at the green light. Nor is revving a manual car in neutral or with the clutch down, or holding the throttle past the finish line, where the game keeps the car stopped.
- `STEER_ASSIST_KEY`: The profile setting that turns the steering assist off when false.
- `steer_assist_on`: Whether steering chases a turn rate and catches slides (on unless switched off).

## `crates/game/src/touch.rs`

- `scheme_from_setting`: A saved scheme id clamped to a real one; anything unset or odd is the default.
- `Params`: The tuning the layouts and tilt read from `config::Config`.
- `region_at`: Which digital region a point is in. Tested in the order that lets NOS and the pedals win over the simple scheme's halves.
- `owns`: Whether a touch here lands on a control; the chase camera's free look takes only touches that land on none.
- `button_rects`: The controls that need a clear thumb (the simple halves cover the screen and are left out).
- `compute_layout`: The hit rects for a scheme: big, bled to the screen edges and tiled with no gaps; the drawn buttons are insets of these.
- `bottom_band_lift`: How far up (a negative offset) the bottom-corner minimap and dial move together so neither sits on a touch control.
- `steer_from_x`: Steer in -1..1 for a thumb at screen x on a slider; the track's centre is straight and the thumb stays on the rail.
- `tilt_steer`: Steer from the screen-space gravity vector (m/s², pointing down; +x = the screen's right edge down): deadzone, then sensitivity.
- `gravity_from_orientation`: Gravity in screen space from the browser's `deviceorientation` angles and the screen's rotation, all in degrees.
- `Outputs`: What the controls hold this frame.
- `steer`: -1 full left to +1 full right.
- `Controls`: The live state: which finger holds which button, who owns the slider, and the layout they are tested against.
- `active`: Shown and read only while the player is using touch, not keyboard or pad.
- `configure`: Adopts the scheme, screen size, nitrous fitting and tuning, re-laying out when any changed; a new scheme drops everything held.
- `clear`: Lets go of every finger (a menu opened, the app was hidden, or the scheme changed).
- `press`: A finger lands; one that is still thought down lost its release, so its old hold is dropped first.
- `take`: Gives a finger whatever control is under it: the slider if no other finger has it, else a button, else nothing.
- `drag`: A finger moves: the slider's finger keeps steering even off the rail, any other takes what it is over now, so a thumb held through a menu (which drops every hold) steers again.
- `release`: A finger lifts; letting go of the slider springs the steering back to centre.
- `update`: Works out this frame's outputs; `gravity` is the screen-space reading for the tilt scheme (none reads as level).
- `paint`: Draws the buttons and slider: black outlined faces, checked green while held.
- `face`: NOS is drawn exactly as tall as GAS but keeps its whole width, as it is already narrow.

## `crates/game/src/trace.rs`

- `WALL_CLOCK_KEYS`: Keys stamped from the real clock, so they differ every run.
- `audio_row`: The tick's audio row: the music director's state and every bus's volume (`None` for a bus not created yet).
- `final_save`: The save at the end of a run, minus the keys stamped from the real clock.
- `ActHost`: What a scripted step calls into; the game implements it with the same functions the matching menu buttons call.
- `act`: Runs one scripted step `{tick, do, args}`; an unknown action is an error.

## `crates/game/src/fall_curve.rs`

- Apart from `trees.rs` so that `crates/labs` can compile it in. It uses nothing else from the game.
- `FLAT_ANGLE`: Tilt a felled tree settles at: just past flat, so it reads as lying down.
- `fall_angle`: Eased tilt `elapsed` seconds into a fall of `duration`: quick topple, gentle settle, never past `FLAT_ANGLE`.
- `landing_s`: When the falling tree passes level, which is when it is heard to land.

## `crates/game/src/trees.rs`

- `topple_axis`: Level axis to topple about so the tree falls along `dir`.
- `rev`: Changes whenever any felled tree's pose does, so a renderer knows when to redraw them.
- `knock_down`: Starts a tree's fall from its standing pose; a tree already down is left alone. Returns whether it was newly felled.
- `restore`: Replaces every felled tree with these, already at rest.
- `stand_all`: No tree is down any more.
- `put_back`: Returns to an earlier copy, with a new `rev` so the renderer notices.
- `SNOW_TREES`: Each tree species and its snowy version, by sheet name. The snow weather draws every tree as its snowy version, and any other weather draws a snowy tree placed in the level as its plain one; the level's own trees never change.
- `SNOW_ONLY`: Snowy species with no plain version of their own, and the plain one they are drawn as.
- `snow_kind`: Tree kind `kind` (a sheet path such as `levels/trees/birch.png`) as drawn with the snow weather on or off: the same path with the species swapped, or `kind` itself when it has no other version.

## `crates/game/src/world.rs`

- `building_footprints`: The outline of every baked building, farm part and shop, for the minimap, the ground's ambient occlusion and the crowds' `footprint_points`.
- `scenery`: Everything solid that isn't trees, fences or bushes, in a fixed order (buildings and shops, then piles, then the edge wall). `buildings` is the level's parsed `.buildings.bin`; `SharedLevel::on_bake` parses it once for everything that reads it.
- `scenery`: crops have no collider
- `scenery`: an entry or farm part whose header lists `solids` stands as those boxes instead of one over its footprint, and a shop's `fence` is a second body right after the shop
- `rally_lines`: Where each end of rally `name` (the level JSON's `rallies`) stands and which baked variant it draws: `(seed, x, z, yaw)`, start then finish. Empty for an unknown name or no variants.
- `rally_names`: The names of the level JSON's `rallies`, in order.
- `LinePose`: One end of the shown rally: which baked variant stands at `(x, y, z)` (y is the ground) with its -z turned to `yaw`.
- `dress_line`: The start line standing at `pose`, each of its objects set on the ground under it; `height` is the world's ground.
- `line_ground`: The ground under a point of the line at `pose`, in the line's own space.
- `line_signs`: The sign text of the line at `pose`, in world space.
- `line_seeds`: The seeds of the start-line variants there are to draw from.
- `shop_labels`: Every shop's sign text in world space, standing on the ground at the shop's origin.
- `set_rally`: Picks the rally whose lines show and whose crowds line the road; "" or an unknown name leaves none.
- `show_rally`: Rebuilds the active rally's line poses (for drawing) and spectator crowds from `Game::rally`.
- `show_lines`: Stands start lines `(seed, x, z, yaw)` in the world, drawn but not solid, in place of any shown before; returns the crowds that line them.

## `crates/game/src/world_systems/connection.rs`

- `Connecting`: The text the Multiplayer pages show meanwhile.
- `Failed`: Why (bad code, host left, can't connect), shown until the player presses OK or back.
- `leave_lobby`: Leaves `Failed` alone: the network closes a frame after a failure, and that must not take the reason off the screen.
- `remote`: The other players' cars, by peer id; empty outside a lobby.

## `crates/game/src/world_systems/activity.rs`

- `Activity::Menu`: `flyover` is the main menu's camera flying along the roads (`flyover.rs`).
- `Activity::Roam`: `car` is the car to give back when free roam ends (`run::game::roam`).
- `RunView::Spectating`: The other player the camera follows after this player's stage ended.
- `RunView::Replay`: The replay on screen.
- `watch`, `play_back`: Do nothing without a run.
- `with_racing`: The run is out of `systems` while the closure runs, so `systems.run()` is `None` inside it; use the run handed in. The closure must not start or end a run, since the one handed in is put back.

## `crates/game/src/world_systems/loot.rs`

- `recompute_weight_front`: The front-axle weight share after the engine (a point mass `engine_pos` of its weight on the front axle) is swapped.

## `crates/game/src/world_systems/mod.rs`

- `WorldSystems`: What the systems remember between ticks; the visible results live in `Game` and `Game::profile`.
- `lights`: The condition the headlights suit; it trails `shown` through a fade.
- `fade`: How far the look has faded from the first of `look` to the second, 0..1.
- `knocked`: Spectators the car knocked down since the stunts last counted them.
- `pending_m`: Metres driven and the top speed since the stats were last written.
- `run`: The rally run under way (or just ended, its result on screen); `None` at the menus.
- `popup`: The one open confirm popup on a run page (`Popup`): repair, take a card or buy a part. `show` closes it with every page change.
- `Attempt`: What belongs to one try at a stage: the wreck, the stuck and off-road clocks, the tape, and where stunt money is counted from. `Game::stand_at_start` replaces it whole, so nothing in it can carry over. Free roam uses the wreck and the clocks too.
- `wreck_s`: Seconds since the car was wrecked; `None` when it isn't.
- `run_opponent`: The opponent picked, whom the car pick and the run are against.
- `run_gift`: The car a won run just handed over, for the gift screen, and the one it showed last.
- `parts_car`: The car whose parts are open (or last were), the screen Back leaves them for, the part last pressed and the one being bought.
- `run_rev`: Bumped whenever the run's screen changes; the shell shows the new page.
- `run_seed`: When set, every run and menu backdrop is drawn from this seed, so tests and replays repeat.
- `launch_seed`: Differs every launch (the host sets it from the clock), so menu backdrops and runs don't repeat between sessions.
- `can_quit`: The host can close itself (desktop): the main screen offers Quit game.
- `quit`: Quit game was pressed; the host saves and closes.
- `stunt_base`: The stunt money earned before the stage began.
- `run_scenic`: The start line the menu backdrop is parked at.
- `run_tapes`: The stage's tape across each untaken junction road (no hitbox); the renderer draws them.
- `tape`: The stage being driven, recorded for the replay before the results (`stage_replay`).
- `activity`: What the player is doing (`activity.rs`). Private: other files go through its methods.
- `connection`: The link to other players (`connection.rs`). Private: other files go through its methods.
- `net_out`: Lobby messages and events waiting for the host app to send or act on.
- `net_cmd`: What the multiplayer menu asked the network to do.
- `can_multiplayer`: This host can join lobbies (web and desktop, not phones).
- `join_code`: The room code typed so far on the join page.
- `join_cursor`: Which slot of the room code the join page is editing.
- `net_now`: The app's clock in seconds, the one other players' poses are stamped with as they arrive.
- `NetCmd`: A request from the menus to the network side.
- `start_world_systems`: Reads the weather table and starts the configured weather; called once by `load`.
- `world_snow`: Whether the whole map is snowy (the snow weather is on).
- `set_world_snow`: Makes the whole map snowy or not: the ground built so far is built again (synchronously: call it behind a screen, as a stage's roadmap is), and the renderer and minimap notice `world_snow` changed and swap the trees and repaint.
- `dev_add_money`: The Dev page's "Add money": the persistence layer saves the new balance like any other change.
- `dev_own_all_cars`: Turning Dev mode on puts every catalogue car in the player's collection; they stay when it goes off.
- `dev_weather_ids`: The weather ids the level draws from, for the Dev page's weather button.
- `dev_force_weather`: The Dev page's weather button: "" goes back to the level's own draw.
- `look_of`: What condition `id` looks like once it has fully arrived.
- `look_of`: The level's own fog colour, used when the condition names none.
- `fog_end`: Thicker weather pulls the far end of the fog in.
- `weather_look`: The sky and light to draw this tick.
- `show_weather`: The condition goes to the config, the tyres and the crosswind, and its look arrives at once.
- `put_car_in_weather`: The part of a weather the driven car feels (grip, wind, config), so a car swapped in mid-fade gets it without the look jumping to the end.
- `headlight_amount`: How strongly the shown weather switches the headlights on.
- `tick_weather`: The drive clock runs and a new hold slot swaps the weather.
- `tick_weather`: In free roam a new weather fades in over `level_weather_fade_s`; a run stage starts in its own at once.
- `weather_fade`: How far the shown weather has faded in, 0..1.
- `set_snow`: Bog drag and snow depth follow how snowy the ground under the car is (grip comes from the weather alone).
- `tick_snow`: Snow under the car bogs it down.
- `after_car`: What `car.tick` leaves for the level: felled trees start falling, an engine giving up wrecks the car.
- `tick_stunts`: The car was just placed somewhere, so nothing under way counts.
- `tick_stunts`: Free roam pays nothing, stunts included, and neither does driving on after a stage has ended.
- `settle_stunts`: Pays what is under way as the stage ends (nothing after a wreck) and returns all the stunt money made on the stage, so it is in the stage's pay and not only in the purse.
- `tick_stunts`: ponytail: the car counts as a circle, so a tree off a corner reads a little far; use the hull if that shows.
- `driverless`: True once the wreck page would be up (the delay after the engine gave up): the car then gets no driver input, and a stage counts as lost.
- `new_car_unwrecked`: A car put in the old one's place starts its give-up and impact counts at zero.
- `place_car_facing`: On `p`, facing along `dir` (x, z), the ground around built first.
- `place_car_on`: The ground around `p` is built before the car lands there.
- `place_car_on_road`: Places the car on the nearest road point to `p`, facing along the road the way nearest its current heading (`level::Bake::road_pose`); falls back to `place_car_on` with no streamer.
- `respawn`: A wreck goes back to the spawn, mended and cold.
- `reset_to_road`: Onto the nearest road point, facing along it the way the car pointed; the nitrous charge is kept. Does nothing once the car is done with its stage (`run_finishing`): its player may be watching someone else, and moving the parked car would jerk that camera and rebuild the ground around the wrong car.
- `off_road_hud`: The off-road countdown for the top of the screen. The clock stops where it was in a wreck, and while spectating it is not about the car on screen, so both hide it.
- `tick_road_recovery`: A stuck, off-road or fallen car goes back on the road, unless it is done with its stage; `throttling` is the driver's pedal.

## `crates/game/src/world_systems/rallies.rs`

- `variant_for`: The baked variant (by seed) a rally end draws, picked by a hash of its rally and end; `None` with none baked.
- `crowd_groups`: Spectator group centres {x, z} along both sides of a line at (x, z) turned by `yaw`, leaving out the start control.
- `crowd_defs`: `crowd_groups` as the spectator groups `Spectators::set_extra` takes.
- `Label`: One piece of baked sign text standing in the world: `pos` is its centre, `normal` the way it faces, `w` x `h` metres the room it fits in.
- `line_labels`: The labels of a start line standing at `(x, y, z)` turned to `yaw`, from its baked `texts`.

## `crates/game/src/world_systems/roads.rs`

- `RoadMap`: Every road sample's position and joined samples. `Game::road_map` works it out once per level (about 7 ms) and shares it between the flyover, stage building, sat nav and performance index.
- `graph`: The road samples joined along their chain and across junctions (another chain's sample within twice the junction tolerance).
- `is_junction`: Whether road sample `id` is where roads split: joined to more than the samples either side of it.

## `crates/game/src/world_systems/run/compare.rs`

- `Stat`: One figure before and after; `better` is `None` when it doesn't change.
- `figures`: Each figure's name, value, shown text and whether more of it is good. Every car gives the same rows in the same order, because `sheet` pairs them by position.

## `crates/game/src/world_systems/run/game.rs`

- `START_TRIES`: Tries at finding a start whose roads allow a route of the asked length.
- `HEADING_LOOKAHEAD`: Route samples ahead of the start the car's heading is read from.
- `FIT_PARTS`: The key of the car pick's button that opens the parts of the car the cards are on.
- `CROWD_SPREAD`: How much of the tape's width the crowd behind it spreads over.
- `COIN_LIFT_M`: How high a coin's centre floats over the road.
- `Screen`: Which screen the run menus show.
- `(top level)`: Pick the car to race: the unlocked ones, and the rest greyed with the level that opens them.
- `(top level)`: Pick which owned car to drive against it.
- `(top level)`: The owned cars and what is fitted to each.
- `(top level)`: One car's parts: buy them, fit them, take them off.
- `(top level)`: The roadmap before a stage: where the run stands, and the button to the ready screen.
- `(top level)`: The last screen before a stage: what is on the car, a way to tune it, and the button that starts the countdown.
- `(top level)`: A stage is on: no screen.
- `(top level)`: Just past the finish line: the car brakes to a stop while the margin over the ghost shows; Continue starts the replay.
- `(top level)`: The stage just driven, replayed on a loop under the director camera, before its results.
- `(top level)`: A stage was lost (wrecked or too slow) with a free retry left: retry it or give up.
- `(top level)`: The run is won; if it handed over the opponent's car, the car spins on show (`pages::gift`).
- `(top level)`: Free roam is on and the car is being driven: no screen.
- `(top level)`: Create or join a lobby, or leave the one this player is in.
- `(top level)`: Typing a lobby's room code.
- `(top level)`: The host picked a rally: join it or not.
- `(top level)`: This player picked a car; the others haven't yet.
- `(top level)`: This player's stage is over (finished or wrecked): watching the others until everyone is done.
- `penalty_text`: The cut penalty's line, under the target time.
- `tape_points`: The stage's tapes as pairs of 3D ground points.
- `RACING_LINE_KEY`: The profile setting that hides the racing line when false.
- `LINE_AHEAD_M`: How far ahead and behind the car chevrons are drawn: seen almost edge-on from the driver's seat, they are under a few pixels past this.
- `CHEVRON_GAP_M`: Metres from one chevron to the next, and the length their slope is read over.
- `BRAKE_BLEND_MPS`: The range of speed over a chevron's limit across which it turns from go to brake.
- `Chevron`: One chevron of the racing line: its place above the ground, the way it points and how much it says brake (0 to 1).
- `racing_line_on`: Whether the racing line is drawn on the road (on unless switched off).
- `racing_line_chevrons`: The chevrons of the drawn racing line around the car, fixed to the road; empty outside a stage or when switched off.
- `limits_from_here`: The line's speed limits with the stretch just ahead worked out again for the path from where the car really is back onto the line, on the ground under that path. The chevrons stay on the line; only their colour follows the car.
- `coin_points`: The stage's coins still standing, floating above the road.
- `ghost_car`: The catalogue id of the car the ghost shows, while a stage is on.
- `on_ground`: One tyre number (`GRIP` or `SLIP_PEAK`) for the ground at a point, blended over grass, gravel, tarmac and ice as `engine_sim::surface::surface_tire_params` does for the player's car.
- `road_grip`: The tyre grip multiplier of the road at `p` (tarmac or gravel), as the player's car gets it.
- `snowless_road_grip`: The same without ice patches, whatever the weather: the PI benchmark is built once and kept, so it must not depend on the weather it was built in.
- `run_repace`: Works the ghost's times out again on the stage already built, when a lobby's average PI arrives.
- `stock_car`: Catalogue car `id`, stock, as the speed profile sees it with `weather`'s grip: what an opponent's ghost drives.
- `nitrous_share`: How much of a stage the nitrous lasts, 0 to 1; the pace model and the before-and-after table both weigh its power by it.
- `sim_fielded`: A fielded car (`fitting::field`'s config) as the speed profile sees it, dry.
- `sim_fielded`: The pace model has no button to hold, so the tank counts as a little extra torque spread over the whole stage.
- `sim_fielded`: A lighter car presses each tyre less, which the tyres reward with more grip per newton.
- `brake_n`: `brake_torque` counts twice, once per axle; the bias only shares it out (`Drivetrain::step`).
- `cue_car`: The player's car as the braking cue sees it. Only this car has a `Balance`: the ghost and PI keep the whole-car model, so tuning the balance never moves a car's PI.
- `balance`: Each axle's grip is a share of the whole car's, so weather and `run_draw_brake_grip` still scale it. The lever is the height of the centre of mass above where the tyre forces act (`wheel_roll_influence` sets how far down that is).
- `WEIGHT_TRANSFER`: The share of the car's weight that pulling away shifts from the front wheels to the rear.
- `LAUNCH_REVS`: The share of peak-torque revs a launch is held at on the slipping clutch.
- `pull_table`: The best gear's drive at each whole m/s up to the car's top speed, from the same engine figures the driven car runs on.
- `GHOST_SAMPLE_S`: Half the time either side the pace's speed and turn are measured over.
- `ghost_motion`: What the target pace's ghost car is doing, and the stage clock it is read at; `None` outside a stage.
- `ghost_tune`: The ghost's suspension and lean tuning (`run_ghost_*`).
- `level_max`: The most a system or part can be levelled to.
- `part_change`: What changing the driven car from record `before` to `after` does, as one line ("+50 hp"); part `id`'s blurb when the change reads as nothing.
- `run_active`: A run is being driven (any stage phase).
- `run_driving`: A stage is being driven past the green light, so the replay records it.
- `run_finishing`: Just past the finish: the car is braked to a stop on its own while the finish screen shows, or while a lobby waits for the others.
- `run_held`: The car is held on the line (countdown, or a screen between stages).
- `opponents`: Every car that can ever be raced, lowest stock PI first and ties by id: all but the one a new player starts with.
- `can_enter`: Whether a car may start a rally: its PI must reach the rally's minimum, except in a lobby, where a guest may own no car that does.
- `perf_of`: A car's PI, worked out by driving a lap, so it is kept per car record (car and fitted parts) once the real route exists, never from the fallback route.
- `owned_ids`: The player's cars, lowest PI with their fitted parts first and ties by id, which puts the fastest last.
- `catalogue_ids`: Every catalogue car id, in catalogue order.
- `car_figures`: A car's stock power, weight and layout in one line.
- `run_points`: The level's rally start and finish points: where the menu's backdrop may park.
- `run_menu_boot`: Opens the run menus once the world is up; later calls do nothing.
- `run_menu_boot`: A run quit with the game closed leaves its parts and levels on the saved car.
- `run_go_main`: Back to the main screen: the run is cleared, the car is mended and put at a random scenic start line.
- `run_restore_car`: The car's own parts and look again, as the garage has them, mended.
- `run_scenic`: Parks the car along the road at a random rally start or finish. The menu camera sometimes flies past it, and free roam begins there when it has no saved spot.
- `run_start`: Starts a run in owned car `id` against `opponent`: its fitted parts at level 1, the first stage on the line.
- `run_strip_parts`: The driven car back to stock.
- `run_build_stage`: Builds the stage `run.k`, puts the car on its line and starts the countdown.
- `run_place_stage`: A snow stage turns the whole map snowy before anything is built or timed (and a stage after one turns it back).
- `stand_at_start`: Everything a stage's start puts right, for its first try and a retry alike: the car in its place with fresh dampers and a cool engine, no wreck, trees and people standing, and a new `Attempt`. Anything new a stage must not inherit goes in `Attempt`, or here if it lives elsewhere, not in the callers.
- `run_place_stage`: The ghost sets off just behind the line, the car a little further back.
- `set_tapes`: Tape across every road the route leaves untaken, with a crowd behind each; the crowd is the level's extra spectator groups.
- `stage_lines`: A start line where the stage starts and one where it finishes, each facing along the route.
- `stage_lines`: Each line is turned to the road over its own half length, not just its first few samples.
- `clear_tapes`: The tape, lines and crowds of the stage are gone, and the active rally's stand again.
- `run_pool`: The upgrades a draft deals from: the systems and an AWD conversion. Bought parts have no cards of their own, they level up with a system.
- `tick_run`: One game tick of the run: clock, progress, and the end of a stage.
- `tick_run`: Shown like a stunt's pay, though it is paid with the stage at the finish.
- `run_key`: A card on a run screen was pressed.
- `run_key`: A card is only taken once its figures are confirmed.
- `run_leave`: From a finished run back to the main screen.
- `run_continue`: From the damage report's Upgrade car button (and the last stage): the victory screen, or the draft.
- `leaderboard_continue`: The leaderboard's Continue: a cleared stage goes on to the damage report (or victory on the last stage), a failed one settles into the Failed or Over screen.
- `run_pick`: Refitting the car would mend it; a picked upgrade carries the lost HP over and only Repair mends.
- `run_damage_repair`: The damage report's Repair button: mends the car and the next stage's turn, skipping the draft.
- `run_after_stage`: After a cleared stage's pay (and the lobby leaderboard): the last stage wins the run, else the damage report opens.
- `hp_fraction`: The car's current HP as a 0..1 share, for the damage report when there is no tape.
- `behind_ghost`: Drives the failed stage again from its start, on a free retry: the same route, ghost and coins, the car's damage all mended. Where the car waits: `run_start_behind_ghost_cars` of the run car's lengths (`run_car_half_length`) behind the ghost's start, so the race reads at the green light.
- `run_retry`: The replay shows the attempt that cleared the stage, not the one that failed.
- `run_quit`: The pause menu's Quit run: the run is lost, the money earned stays.
- `run_hud`: What the HUD shows during a stage: the delta against the target pace, the metres left and the cut penalty line once there is one; `None` outside driving.
- `dev_win_rally`: Dev mode's F in the rally pick: pays the highlighted rally's stage pay and victory bonus and gives its car, open or locked. Each press pays again; run stats don't change.
- `dev_finish_stage`: Dev mode's F: puts the car on the finish line of the stage being driven, which the next tick clears.
- `run_reset_to_checkpoint`: During a stage a reset goes back to the last checkpoint, facing along the route; false outside one.
- `run_countdown`: The countdown's remaining whole seconds while it runs.
- `stage_pay_text`: An opponent's pay line: "£2K per stage", or the first and last stage's pay when they differ.

## `crates/game/src/world_systems/run/game/lobby_flow.rs`

- `lobby_page`: The invite, waiting-for-cars and leaderboard pages; `None` while spectating, so the stage HUD shows.
- `lobby_dress`: In a lobby, guests can't pick a retry: the Failed page waits for the host instead.
- `lobby_key`: Handles a press that means something different in a lobby; false when it should go the single-player way.
- `lobby_tick`: Each game tick: runs the lobby's clock (the 30 s wait) and acts on what it decides.
- `lobby_out`: Queues messages for the app to send and acts on events at once.
- `hear_company`: The join and leave sounds, from the member list before and after a message. A guest's first list is silent, since everyone on it was already there.
- `lobby_event`: A new rally ends whatever run a guest is still in, since the host only proposes one after its own run is over.
- `lobby_event`: Back on the roadmap, so everyone starts the retry together.

## `crates/game/src/world_systems/run/game/mp_menu.rs`

- `multiplayer_page`: The Multiplayer page, given the lobby's code and player count when in one.
- `mp_screen`: Once a join has gone through, the code page gives way to the Multiplayer page.
- `mp_page`: The Multiplayer and room-code pages.
- `mp_key`: Handles a press on the Multiplayer menus (and the main screen's Multiplayer entry); false when the key isn't theirs.
- `mp_key`: While a join is under way the code can't change underneath it.

## `crates/game/src/world_systems/run/game/roam.rs`

- `(module)`: Free roam: the main menu's sandbox. The player drives anywhere with no stage, and its pause menu swaps to any catalogue car, sets every system to any level, fits any part, fits any car's engine and teleports to any spot on the map. The car mends itself and never wrecks, and its nitrous (fitted at the start) never runs out. Nothing in it pays money or XP.
- `CHANGE_CAR`: The pause menu's free-roam rows; each is also the key its press sends to `Game::run_key`.
- `CLEAR`: The Upgrades page's row that takes every part off.
- `ENGINE`: The Upgrades page's engine rows: `engine:<car id>` fits that car's engine.
- `teleport_to`: Places the car on the road at a world spot picked on the full-screen map (`place_car_on_road`), mending it when in free roam.
- `roaming`: Whether free roam is on (driving, or one of its pages up).
- `pause_model`: The pause menu's own rows: free roam's, a run's Quit run, or none.
- `roam_tick`: Every tick of free roam: the car mends a little (`free_roam_heal_hp_per_s`, dents and wear with it) and the nitrous tank stays full.
- `roam_save` / `roam_restore`: Free roam's car, parts and spot live in the `roam_saved` setting, apart from `level_car`, which is not written while roaming so the menus keep their own car. `active` means the game was closed mid free roam, and `run_menu_boot` goes straight back in. Saved on change of parts, every few seconds, on flush and on leaving.
- `roam_fresh_car`: The car bare, mended.
- `roam_start`: From the main menu: the car the player last drove, bare, where the menu had it parked.
- `roam_leave`: Back to the main menu in the car free roam began with.
- `roam_key`: A press on a free-roam page, or one of its pause rows.
- `roam_key`: The new body is put down where the old one was, so it starts on the ground at rest.
- `roam_engines`: Every engine the driven car can swap to, one per engine, as (the first car with it, the engine's catalogue row).
- `roam_levels`: The levels part `id` steps through: a system is always there (1 to the top), a part or conversion is off or on.
- `roam_step_part`: One step up or down, wrapping at the ends.
- `roam_page`: The free-roam screens' models; `None` while driving.

## `crates/game/src/world_systems/run/game/run_pages.rs`

- `run_page`: The current screen's model; `None` while a stage is on. Each screen has its own function.
- `opponents_page`: Only a rally still to be won stands out.
- `draft_page`: The way out is on the left, going ahead on the right.
- `over_page`: A won car turns the victory screen into its prize: the car pops in above the run's totals.

## `crates/game/src/world_systems/run/game/stage_end.rs`

- `StageEnd::Group`: `stage` is the stage the lobby decided; a result for another stage, or one already paid, changes nothing.
- `StageEnd::NoStage`: No route could be found for the next stage.
- `StageEnd::Quit`: A stunt still under way is not paid (`stage_stunts`); a stage that ends by itself pays it (`settle_stunts`).
- `After::Watch`: The stage is over for this player and others still drive: the waiting screen, following the first of them.
- `settled`: A stage's end, alone or once the lobby has settled it: the pay, or the failed / over screen.
- `lost_stage_screen`: From the leaderboard of a failed stage on to the Failed or Over screen.
- `pay_stage`: Pays a stage once, whatever calls it, and saves the tape's HP keyframes into `Run::hp_history` for the damage report.
- `report_to_lobby`: In a lobby, a stage that just ended is reported and waits for the others, so nothing is paid yet; `None` outside one. A result the report settles right away is applied to the same run here.
- `group_decided`: The lobby settled the stage: anyone still driving stops; a cleared stage is paid and goes on to the finish board, a failed one opens the leaderboard before the Failed or Over screen.

## `crates/game/src/world_systems/run/game/spectate.rs`

- `spectate_view`: The chase camera on the player being watched; `None` when not spectating.
- `spectate_step`: Switches to the next (`dir` 1) or previous (-1) player still driving.
- `spectate_tick`: Each tick while spectating: moves on from a player who stopped driving and steps the chase camera after the one watched. True when it drove the camera, so the player's own chase step is skipped.
- `spectate_tick`: Several ticks can run in one frame; each moves the clock on so the camera never sees the car stand still then jump.
- `spectate_hud`: The top label and the wait's countdown while spectating.
- `lobby_wait_hud`: For a player still driving once someone else has finished: how long is left before the stage ends for everyone.
- `pace_at`: The ghost line's pace at a point: the nearest leg the car is heading along, so a hairpin reads the leg being driven (any leg when none faces that way).
- `shown_car`: The car the screen is about: the watched player's while spectating, otherwise the player's own, which is also what a stage replay shows. The camera, HUD, minimap, crowds and streamed ground all read it. `None` in `ShownCar` is a reading the other player doesn't send.
- `watched_car`: A pose from an older build has no redline, so the player's own is used. The pose is unpacked with every field named, so a new one has to be used or turned down here.
- `lobby_now`: The lobby's clock in seconds; it only has to agree with itself. ponytail: game ticks, so it stops while paused; swap for a host clock if the wait must run behind a menu.
- `spectate_pose`: Where the watched player is now, smoothed between their messages the same way their ghost car is drawn.

## `crates/game/src/world_systems/run/garage.rs`

- `GARAGE_KEY`: Profile setting: `{car id: {"bought": [part ids], "fitted": [part ids]}}`.
- `garage_model`: The model of an owned car as the garage keeps it, wearing its aero kit if one is fitted.
- `money_scale`: How money follows a car's stock PI; part prices use it as it is, rally pay through `pay_mult`.
- `pay_mult`: What a rally against a car of this PI pays against the base, never below it.
- `stock_pi`: A car's PI without parts, kept per car because each one drives a simulated lap; not kept while the stand-in route is in use.
- `part_price`: Rounded to the three digits `money` shows, so the shown price is the charge. Measured on the stock car, so it never depends on what is fitted or owned.
- `roam_gain`: PI points a free-roam upgrade adds: what its fitted levels add now, or what its first step would add when it is off.
- `part_gain`: PI points `part` adds to `car` with its other fitted parts on. An engine swap that isn't fitted counts the best engine the player owns; none without another engine.
- `fitted_gain`: PI points all the fitted parts add together over the stock car.
- `stock_gain`: PI points a part adds to the stock car. An engine swap counts its best engine in the catalogue, because one purchase fits any of them.
- `can_fit`: Whether bought part `part` can go on `car`: a slot is free and no part of its type is on (a conversion swaps for another).
- `refund_off_sale_parts`: Runs at the end of `Persist::apply`, after `written` is noted, so the next frame sees the new money and saves it with the garage.
- `fit_engine`: Fits the engine of `donor`, a car the player owns; naming the car itself puts its own engine back.
- `toggle_part`: Fits a bought part, or takes a fitted one off; both are free.
- `switch_part`: `toggle_part` without its sound, so a purchase that also fits the part is heard once.
- `buy_part`: Buys `part` for owned car `car`, fitting it if there is room.
- `part_level`: The level a fitted part is worth on a run: 2 for a stock system (its first upgrade step), 1 for any other part.
- `run_record`: `car` as a run starts it: its fitted parts at level 1, and its fitted stock systems at level 2 (their first upgrade step).

## `crates/game/src/world_systems/run/ghost.rs`

- `TRAVEL_M`: How far a wheel moves in its arch from rest.
- `DRIFT_EASE_S`: How quickly the drift angle builds and fades.
- `Motion`: What the pace is doing this moment. `yaw` is about +y from -z (left positive), as are `yaw_rate` and drift.
- `grip`: The pace car's cornering limit, in g.
- `max_drift`: The slip angle of peak grip on the surface under it.
- `step`: Damping against the target's own speed means a steady climb is followed without sagging behind.
- `Drawn`: The drawn ghost: body `pose` (basis columns then origin, the origin's y being the ground under the model's middle) and each wheel's hub height shift.
- `step`: Moves on `dt` seconds (0 holds still). `wheels` are the hubs in car space, forward being -z.
- `step`: The plane through the ground under the wheels: mean height, and its slope fore-aft and across.
- `step`: Ry(yaw) · Rx(pitch) · Rz(roll)

## `crates/game/src/world_systems/run/lobby.rs`

- `check_picks`: Sends the average PI once every racer has picked; also run when a racer leaves, who may be the last one missing.
- `(module)`: A multiplayer lobby's shared state: who is in it, the rally they race, and when each stage starts and ends. Pure and network-free: messages come in, messages to send and events for the game go out. The host decides.
- `(top level)`: A player quit the rally but stays in the lobby: nothing waits for them again.
- `rpm`: The gauges a spectator sees: engine revs, gear (negative is reverse) and the share of health left.
- `(top level)`: `to: None` sends to everyone this side is connected to.
- `members`: In join order; the host is first.
- `racers`: Who the stage waits for: the members at `Start`, minus anyone who left.
- `Step`: What the lobby is doing. `Racing` lasts from `Start` to `Over`, so it covers the results and drafts between stages too.
- `invite`: The opponent this player is invited to race; none once they turned it down. The invite itself stays until the host's `Decline`, because a `Start` already on its way must still start the run.
- `pressed_ready`: Whether this player pressed Start on that stage. Guests keep their own press too; only the host collects everyone's.
- `results`: Each player done with the stage: whether they beat the target, and their time or why they have none.
- `takes_car_update`: Whether a pose or dents for `id` sent by `from` count: only the player or the host may move a member's car, and never this side's own.
- `player_number`: 1-based, in the order players joined; the host is 1.
- `Standing`: One row of the stage leaderboard: a player and their finishing time (`None` when they gave up, wrecked or timed out, with which of these in `out`; a host from an older build sends no `out`, and the row then gives no reason).
- `newly_ready`: Ready is sent only to the host and never passed on, so a guest can't know who else is ready. Asked before the message is applied, because the last ready clears the set and starts the stage.
- `drop_racer`: Host only: a player left the rally; the stage and later starts stop waiting for them.
- `record`: Host only: notes a player done with the stage (with their time, or why they have none) and settles it once everyone is in.
- `standings`: The last settled stage's ordered rows: finishers by time, then DNFs, as broadcast in `Msg::Result`.
- `latest_clock_s`: The latest stage clock another player can honestly be at: how long the stage has run here, plus `WAIT_S` of slack in case Go reached this side late.
- `traces`: The other players' distances this stage, for the results graph; kept after a player leaves, gone when the next stage starts. Your own is `Run::trace`.
- `record`: Tells the guests who is done, so their wait timer and still-driving list match the host's.
- `Room`: A host and its guests wired together in memory, with every event each side got.
- `pump`: Delivers every queued message: a guest only reaches the host, the host reaches whoever `to` names.
- `race`: Proposes, has everyone accept and starts stage 0.

## `crates/game/src/world_systems/run/mod.rs`

- `(module)`: Rally runs: a chain of timed stages against one opponent's car, paid by the clock, with one level picked after each. `Run` is the pure state machine (no game, no catalogue); `game.rs` ties it to the car, the world and the profile.
- `PAY_STEP`: Stage pay comes in whole multiples of this.
- `(top level)`: The car is held on the line while the countdown runs.
- `(top level)`: Finished inside the target: the pay is shown.
- `(top level)`: Picking one of the offered cards.
- `Params`: The tuning (`run_*` in the config) a run reads.
- `growth`: Each stage of a rally is this many times as long as the one before.
- `rally`: Which rally this is (opponents lowest PI first, from 0); each one's first stage is `rally_step_m` longer than the last one's.
- `effort_start`, `catch_up`: The ghost's effort on stage 1, and the share of the PI gap it closes after each pick.
- `rival_pi`: The rival's PI before rounding; none until it first catches up.
- `rival_gain`: What the last catch-up added to the shown PI.
- `rival_waits`: In a lobby, the stage is built but the ghost isn't known until everyone has picked.
- `checkpoint_m`: Route metres between checkpoints, where a reset puts the car back.
- `coin_gap_m`: The least route metres between coins, what each pays (before the opponent's multiplier) and how near the car must pass to take one.
- `weather`: A weather id per stage; the last one holds for any later stage. From config it is the pool, easiest first, that `Run::new` draws from.
- `weather_hard_last`: How many of a run's last stages are never the easiest weather.
- `retries`: Free retries of a failed stage (wrecked or too slow) per run.
- `cut_mult`: A cut off the road costs this many times the ghost's time for the road skipped, less the time spent off it.
- `cut_grace_s`: Cut penalties up to this many seconds are let off.
- `stage_m`: Route length the stage `k` (from 0) asks for.
- `catch_up`: The rival's next PI; a rival level with the player or ahead holds.
- `weather_for`: The weather of stage `k` ("" leaves the level's own draw).
- `stage_pay`: What clearing stage `k` (from 0) pays against an opponent worth `mult`, before the speed bonus, coins and stunts.
- `rally_pay`: What winning a whole rally pays at least: every stage's pay plus the victory bonus, without speed bonus, coins and stunts.
- `WEATHER_SEED`: Keeps the weather draw apart from the stage and card draws, so a change to one doesn't reshuffle the other.
- `WEATHER_FLOOR`: The least chance weight any weather keeps, so every one stays possible where allowed.
- `draw_weather`: A run's weather per stage from the pool (easiest first): the first stage gets the easiest, later stages lean towards harder weather the further in they are, and the last `weather_hard_last` never get the easiest.
- `Payout`: What a cleared stage paid.
- `stunts`: Stunt money earned on the stage (already in the purse). Filled in when the driving ends, however it ends, so a player who wrecks or is too slow still has it counted when the lobby clears the stage.
- `REPAIR`: The old Repair card key, still accepted by `Run::pick` for old saves; repair is chosen on the damage report now.
- `PACE_SPAN`: Route samples either side of the car's progress the ghost's line is searched over.
- `opponent`: The car raced against, which a win hands over.
- `pay_mult`: What this opponent pays against the base.
- `k`: The stage being driven, from 0.
- `penalty_s`: Seconds added to the clock for cutting off the road; the stage is judged on `elapsed_s + penalty_s`.
- `left_route`: While the car is off the route: the sample it left at and the clock then.
- `pace`: Seconds into the stage the target pace reaches each route sample (the last is `target_s`): the delta and the ghost.
- `ghost_grip`: The ghost car's cornering limit in g.
- `at`: Where the car was last tick; the start of the ghost's line until the first one.
- `ghost_line`: The ghost's racing line, one point abreast of each route sample.
- `shown_line`: The racing line drawn on the road: like the ghost's, but staying further from the edges.
- `shown_here_m`: How far along `shown_line` the player is: its point nearest the road node reached, looked for only around the road distance so a looping stage cannot jump.
- `brake_limit`: The speed the player's car may carry at each sample of `shown_line` and still make the bends ahead.
- `cue_car`: The car `brake_limit` was worked out for, kept so the limits near the car can be worked out again each frame.
- `earned`: Money the run has earned: stage pay, fast bonuses, coins, the victory bonus, and the stunts of every try, cleared or not.
- `offer`: Upgrade card keys on offer (no Repair card).
- `hp_history`: The cleared stage's HP fractions over time, from the tape's keyframes, for the damage report.
- `repair_advance`: Repair chosen on the damage report: skips any open draft and moves to the next stage; the last stage wins the run instead.
- `taken`: The upgrades taken this run and how many times each.
- `coins`: The stage's coins still standing, and how many were taken.
- `start_coins`: The stage's coins as it began, put back for a retry.
- `retries_left`: Retries of a failed stage still to use this run.
- `spent`: Road samples earlier stages drove: no later stage of the run uses them again.
- `rng`: The generator the card draw uses, so a seed replays the same run.
- `stage_rng`: The generator stage `k` is built from: the same for every player sharing the seed, whatever cards each drew.
- `group_clear`: Someone else in the lobby beat the target: this stage counts as cleared, without the fast bonus.
- `stop`: The lobby's wait ran out with this player still driving: the stage ends here, no retry spent.
- `end_driving`: The one way out of `Phase::Driving`, quitting and restarting included. It takes the stage's stunt money, already in the purse, so no ending can leave it out of `earned`.
- `begin_stage`: Stage `k` starts on `stage`, `pace` being the ghost's seconds to each of its samples (the last is the target): the clock is zero and the countdown is running.
- `set_coins`: The stage's coins: they stand again if the stage is retried.
- `restart`: The clock back to zero, the coins back and the countdown running, on the stage already built. It unpacks the run with every field named and no `..`, so a new field doesn't compile until someone decides whether it starts over (`Car::stop_driving` does the same). What the run keeps (`retries_left`, `earned`, `stats_counted`) stays; `paid` must be cleared or the retried stage pays nothing.
- `can_retry`: Whether the stage just lost can be driven again: wrecked or too slow, with a retry left.
- `retry`: Spends a retry on the failed stage: the same route, ghost and coins, from the start. False when none can be used.
- `delta_s`: How far ahead (negative) or behind (positive) the target pace the run is at this point of the route, in seconds.
- `total_s`: The time the stage is judged on: the clock plus any cut penalty.
- `stopped_by`: Why this player never reached the finish of a stage someone else in the lobby cleared.
- `finish_s`: `total_s`, or none when the player never reached the finish: their clock stopped early, so it says nothing against the target.
- `lost_to_penalty`: Too slow only because of the cut penalty: the clock alone beat the target.
- `pace_here`: When the ghost passes where the car is. Read off the ghost's own line, whose samples sit up to a few metres along from the road centre's.
- `checkpoint`: The route sample of the last checkpoint passed (the start counts as one). While the car is off the route it is the last one before it left: `progress` keeps creeping along beside the car, so counting from there would let a reset skip the road cut with no penalty.
- `back_to_checkpoint`: The car was put back at the last checkpoint: progress goes back with it.
- `left_m`: Metres of route left.
- `tick`: One tick of `dt` seconds with the car at `p`; `final_stunts` settles the stage's stunt money and is called only if the driving ends on this tick. Returns true when the phase changed.
- `tick`: The car waits behind the first sample, so the start itself never counts as leaving. The stage ends only on the route at its last sample: that sample is also the nearest one to a car far off to the side of the finish.
- `coin_value`: What one coin pays in this run (paid with the stage's pay at the finish).
- `cut_penalty`: The penalty for rejoining the route at `progress` after leaving it at sample `left`, `off_s` seconds ago: nothing when the time off cost the player at least `cut_mult` times the ghost's time for the road skipped, or when it is within the grace.
- `fast`: Never more than the stage itself pays, however far under the target time.
- `finish`: Stunt money is already in the purse and in `earned`; the rest (`Payout::due`) is paid by the host.
- `advance`: After the pay screen: the last stage wins the run, else the cards are drawn from `pool` (the keys that can still be levelled).
- `pick`: Takes card `key`; the run moves on to the next stage (which the host then builds). Returns how many times the card is now held (0 for the old Repair key), or `None` for a key not on offer.
- `quit`: Ends the run by the player's choice. `stunts` is the stage's stunt money so far, counted only if the car was still driving.
- `level`: The level `key` is at: 1 as every run starts, one more for each time it was taken.
- `held`: How often `key` has been taken this run.
- `steady`: A ghost taking 1.5 s per sample of `straight(n)`.
- `drive_through`: Starts `r` driving, then takes it through `path`, one point per 0.1 s tick.

## `crates/game/src/world_systems/run/remote.rs`

- `velocity`: Measured across a tenth of a second of the smoothed path (`VELOCITY_SPAN_S`), so the camera reads no jolt where one message hands over to the next.
- `was_moved`: Further than any car drives between two messages (`TOP_SPEED_MPS`, well above the fastest car, plus `MOVED_SLACK_M`), so the car was put there: a reset to the last checkpoint or to the road.
- `times_moved`: How often that happened, so the spectator camera can start afresh behind the car.
- `at`: Flip one quaternion when they point apart so the car turns the short way.
- `rolling_speed`: `Pose::speed` has no sign, so the way the car moves between the two poses round the drawn moment tells whether its wheels roll backwards.
- `rotation_stays_unit_length_between_poses`: The same turn written as the negated quaternion; the short way round is near identity.
- `rotation_stays_unit_length_between_poses`: Up to just before the second pose; at it, the received quaternion is returned as written.

## `crates/game/src/world_systems/run/rng.rs`

- `next_u64`: xorshift64*
- `from_state`: Resumes from a `state()` value exactly, so a saved run draws the same numbers it would have (a state can be even).
- `below`: A whole number in `0..n` (0 when `n` is 0).

## `crates/game/src/world_systems/run/stage.rs`

- `Graph`: The road samples, which of them join (`roads::graph`) and the ground height at each (empty: flat).
- `Exit`: A road leaving a junction the route doesn't take: `at` is the junction, `dir` points down the untaken road. `road` is that road's centre line from the junction, up to `EXIT_ROAD_M` of it.
- `Tape`: Tape across an untaken road, no hitbox: its two ends and where the crowd stands on the closed road behind it.
- `tapes`: A tape square across each exit's road, `offset_m` along it and `half_m` either side of its centre, with the crowd `behind_m` further on. Where that would reach the stage's own road (`widths` are its half-widths) the tape moves further down the side road, or nearer if the road ends first; a stub with no spot off the stage gets none.
- `MIN_EXIT_M`: A junction neighbour closer than this is the same junction's other chain.
- `SAME_EXIT_M`: Two untaken exits this close and this parallel, or reaching the same spot down their road, are one road.
- `EXIT_WALK_STEPS`: Samples followed down a junction road to find which way it leads.
- `EXIT_ROAD_M`: How far down an untaken road its centre line is followed, and so the furthest a tape can stand.
- `TAPE_CLEAR_M`: The gap a tape keeps from the stage's tarmac.
- `LINE_HALF_M`: A start or finish line's dressing reaches this far up and down the road from the line.
- `LINE_RUN_M`: The straight, level road looked for around a line: its whole length, with room for the gap between samples.
- `LINE_BEND_M`: Most the sideways bend and the rise or fall over that stretch may stray from a straight line, and from level.
- `FINISH_SEARCH_M`: How much further than its length a route may run looking for such a stretch to finish on.
- `STEP_BUDGET`: Steps the search may take before giving up on a start.
- `crosses`: Whether sample `n`, reached at distance `at_m` along the route, would come back near a part of the route well behind it.
- `build`: A random route of at least `target_m` metres from road sample `start`. At each junction the way on is drawn at random (`heading`, if given, is tried first from the start), a route never comes back near itself, and dead ends are backed out of. Samples in `spent` are never driven. `None` when no such route is found.
- `build`: One frame per route sample: the ways still to try from it.
- `build`: popped from the back
- `build`: The finish line goes in the middle of a straight, so the road carries on under the half past it.
- `JUNCTION_STEPS`: Steps from a junction within which road stays free, so a later stage can still pass through that junction.
- `road_of`: The samples of `route` that are road rather than junction: what later stages of a run must not drive again.
- `start_on_straight`: The route with its start line moved to the middle of the straight, level road it sets off along, so there is road under the whole line. `None` when it doesn't set off along one, or the line would sit on a junction.
- `straight_and_level`: Whether the last `LINE_RUN_M` of the path run straight (no sample strays `LINE_BEND_M` from the chord) and level (none sits `LINE_RISE_M` off it, and the ends differ by no more).
- `side_road`: The road from `n` through its junction neighbour `m`, always taking the sample furthest from `n` and never stepping onto the route.
- `route_dir`: Which way the route runs from its sample `k`, read `MIN_EXIT_M` back (`ahead` false) or forward along it. A junction's roads can join on a sample next to the route's own, so this catches an "exit" that is really the route.
- `progress`: How far along the route (as a sample index) the car is: the nearest sample within `window` of the last one, never going back. A car that left the route (a reset, a wrong turn) and rejoins it further on is picked up there.
- `on_route`: Whether `p` is on the route around sample `i`: within `REJOIN_M` of the stretch either side of it.
- `dir_on_passed`: Which way the route runs at `p`, if `p` is on the part of it before `progress`. Read across `MIN_EXIT_M`, because at a junction neighbouring samples can share a spot or step backwards.
- `REJOIN_M`: How close to the route a car off its expected stretch must come to be picked up again; well under the gap the route keeps from itself, so it can't latch onto the wrong part.
- `lattice`: A square lattice of samples `step` metres apart, 4-connected.
- `a_second_chain_along_the_road_the_route_came_in_on_is_not_an_exit`: The route runs along x; at its middle sample a side road leaves along z and another chain doubles back alongside the incoming road.
- `a_side_road_joining_a_main_road_gets_the_tape_and_the_main_road_does_not`: Three chains meet at (20, 0): the main road in (A) and out (B) along x, and a side road (C) along z. Like the level's graph, every sample of another chain within 4 m is linked.

## `crates/game/src/world_systems/run/stats.rs`

- `FLUSH_M`: Driven metres kept in memory before they are written to the profile.
- `rec`: Everything newer than the fields above, by name: counts and totals add up, records (`best`) keep the biggest.
- `stunts`: Counts what the stunts paid this tick and the drifts and jumps that ended.
- `stat`: Changes the saved stats with `f` and saves them.
- `run_stats_live`: The stats with the distance and top speed not yet written included, for the page.
- `note_driving`: Counts a tick's driving; writes it out once enough has built up.

## `crates/game/src/world_systems/run/trace.rs`

- `add`: Samples may come late, twice or not at all, as other players' arrive on an unordered channel; one is kept per half second.
- `MAX_POINTS`: Past this many, the spacing doubles and the points thin out, so a long stage is kept whole.
- `over_with_finish_by`: A finish later than anyone could honestly have is ignored and the line ends at its last sample.
- `finish`: The official time, cut penalty included. The line then ends there at the finish, whatever samples come later.

## `crates/game/src/world_systems/run/target.rs`

- `(module)`: The target pace of a stage: how fast a reference car could drive the route, from a speed profile (corner grip, engine power, braking, drag, hills). It gives the time at every route sample, which sets the target time, the delta and where the ghost is.
- `BEND_SPAN`: Samples either side a corner's radius is measured across, so 2 m road wiggles don't read as hairpins.
- `Line`: How the racing line is found (`run_line_*` in the config): it keeps `margin_m` inside the road's edge, and the solver runs `iters` sweeps at each scale.
- `shortness`: 0 turns as little as possible; towards 1 the line also takes the shorter way, clipping apexes tighter.
- `SCALES`: Route samples a point stands for at each solver scale, coarse first: the coarse scales settle long corners fast, the fine scale the detail.
- `RELAX`: Over-relaxation of each sweep: steps a little past each point's best spot, which settles the line in fewer sweeps.
- `racing_line`: The minimum-curvature racing line along the road centre `line` (`half_w` the road's half-width at each sample): the line as a whole turns as little as possible while each point stays on the stage's own road near it (see `solve`). It cuts to the apex of long corners, straightens chicanes where the road allows and drops small wiggles. The two ends stay on the centre; point `i` stays abreast of centre sample `i`.
- `racing_line`: Where the route hops between roads at a junction its samples bunch up, step sideways or back. The line is solved on an evenly spaced copy through only the samples that move on along the way forward, then read back at each sample's distance along it.
- `CORRIDOR_M`: How far along the route either side a point's corridor reaches.
- `REF_PASSES`: How many neighbour-averaging passes smooth the route into the rails' reference line: enough to round a hairpin wider than any rail reaches, so neighbouring rails never cross (about √passes × `EVEN_STEP_M` ≈ 28 m of smoothing).
- `RAIL_M`: How far either side of the reference line a rail reaches, and the step its tarmac is looked for in.
- `EVEN_STEP_M`: The spacing of the evenly spaced copy the line is solved on.
- `WAY_SPAN`: Samples either side the route's way forward is read over, so a junction hop of a sample or two doesn't turn it.
- `MIN_FORWARD_M`: How far on a sample must be from the last kept one to count as moving on.
- `cleaned`: Which route samples to keep once a junction hop's bunched, sideways or backward samples are dropped: what the sat nav draws and follows.
- `forward_samples`: The samples to keep (always the first and last) and each sample's distance along the kept ones (a dropped sample takes the last kept one's). A sample is dropped when it moves on less than `MIN_FORWARD_M` along the route's way forward from the last one kept: a junction hop's bunched, sideways or backward samples. A sharp turn is kept (a hairpin at a junction is one); the solver's free points smooth it.
- `lerp_at`: The point of `pts` at distance `d`, `at` being each point's distance (never decreasing); where several share a distance the last is taken.
- `solve`: The minimum-curvature solve on an evenly spaced line. Each point slides along its own rail: a straight line across a heavily smoothed copy of the route, so rails turn gently and neighbouring ones never cross, even at a hairpin. A rail's usable part is where it lies on its corridor's tarmac at least `margin_m` from the edge. A point's corridor is the stage's own road within `CORRIDOR_M` of it along the route, as a 2D shape: at a hairpin both legs fall inside it, so their overlap is usable, but a stretch of the route further on (or a side road) never is. Each sweep moves every point along its rail towards the spot that bends least between its neighbours. The ends stay put.
- `solve`: Each rail's usable stretch: the run of good tarmac nearest the road centre's crossing of the rail (the reference may lie off the road).
- `solve`: A rail with no good tarmac (a road narrower than twice the margin) keeps its point on the road centre.
- `solve`: The spot that bends least, (−p₋₂ + 4p₋₁ + 4p₊₁ − p₊₂) / 6, blended towards the shortest-way spot.
- `solve`: Points between this scale's ones move by the share of their neighbours' moves, as the start for the next scale.
- `Car`: The few numbers of a car the profile needs.
- `drag`: Drag force per (m/s)².
- `grip`: Tyre grip as a fraction of g, weather included, before the road's surface.
- `driven`: Share of the weight on driven wheels (1 for four-wheel drive).
- `roll`: Rolling resistance: a force of this times the car's weight, always against it.
- `downforce`: Downforce per (m/s)², both axles.
- `load_sens`: How fast grip per newton falls as load rises (0: not at all).
- `brake_n`: The most force the brakes themselves can make, however good the tyres.
- `brake_grip`: How much harder the tyres grip under braking than when cornering or driving (the Brakes upgrade).
- `pull`: What the engine and gearbox give at each whole m/s; empty for a car that is only its `power_w`.
- `Car::accel`: The spinning engine's inertia counts only while the engine is the limit; when the tyres are, its spare torque spins it up and all the grip pushes the car.
- `Pull`: The best gear at one speed: the force at the wheels, and the mass it moves, which counts the spinning engine.
- `MIN_LONG_SHARE`: Tyres busy cornering still give at least this share of their grip to braking or drive.
- `ease`: The car as driven at `effort`: grip, power and braking all scaled.
- `Balance`: How weight, grip, downforce and braking split between the axles; `None` treats the car as one tyre.
- `Balance::dive`: The share of the braking force that moves from the rear tyres to the front as load: centre of mass height over wheelbase.
- `Axle`: `weight` and `brakes` are this axle's shares of the car's; `grip` is against the car's own `grip`, at parked load.
- `DIVE_ROUNDS`: Braking moves load forward, which changes the braking, so it is settled by repeating.
- `side_accel`: The axle that lets go first sets the cornering grip.
- `brake_accel`: The most the car can brake (m/s²) while holding a bend: each axle gives the lesser of its spare grip and its share of the brakes.
- `sprint_s`: Seconds from rest to speed `to` on a dry flat straight; `None` if the car never gets there.
- `stopping_m`: Metres to stop from speed `from` on a dry flat straight; `None` if the car never stops.
- `spare_accel`: What the tyres have left along the car (m/s²) while holding a bend of `radius` at speed `v`.
- `tyre_accel`: The most the tyres can push the car (m/s²) at speed `v` on a surface of grip `local`, downforce included.
- `corner_speed`: Downforce grows with speed, so the speed the bend allows is settled by repeating.
- `radii`: How tight the road bends at each sample of `line`.
- `times`: Seconds from the start to each sample of `line` (heights `h`, empty for flat; `local` the road's grip multiplier at each sample, empty for 1).
- `times`: Seconds left of a gear change, during which the car carries its speed and gains none.
- `times`: A gear change only takes its own share of a sample, however short the shift.
- `limits`: The most speed `car` may carry at each sample of `line` and still make every bend after it: corner speeds, worked backwards through the braking.
- `limits_into`: `limits` for a stretch whose last samples' limits are already known (`known_end`), so the braking for bends past the stretch still counts.
- `rejoin`: The path from the car's place beside the line smoothly back onto it. `first` is the path's first sample (a little behind the car, so its bends can be measured), `here` the last sample before the car, `joined` the first one back on the line. The easing takes a set time, not distance, so being a few metres off on a straight doesn't look like a bend at speed.
- `MAX_OFF_M`: A car further off than this counts as this far off, so the path can't fold over itself inside a bend.
- `bend_coins`: Where a stage's coins stand: one at the tightest point of each bend sharper than `max_radius_m`, out on the bend's outside edge (`edge_m` in from it) and at least `clear_m` from the racing line `raced`, so taking one costs the player the line. Bends closer than `gap_m` share one.
- `bend_coins`: The outside of the bend is the side the road turns away from.
- `radius`: The radius of the circle through three points (very large when they are in line).
- `at_time`: Where the pace is `s` seconds in: a point along `line` between the samples it falls between, and the way it faces.
- `at_time`: The heading blends from the way into this segment's start to the way out of its end, so it turns smoothly rather than snapping at each sample.
- `tarmac`: Clearance inside a road `half` wide either side of the samples of `road`.
- `downforce_raises_the_speed_allowed_and_weak_brakes_lower_it`: A straight into a tight bend.
- `a_v_hairpin_clips_its_inside_apex`: The inside corner, where the two roads' inner edges meet: 4 m / sin 30° out along the middle of the 60° between them.
- `a_later_stretch_of_the_route_alongside_is_never_jumped_to`: Out along z = 0, round a 60 m loop, and back along z = 7: the two stretches' tarmac overlaps, but they are 400 m apart along the route.
- `a_wiggle_narrower_than_the_road_is_driven_straight`: The ends stay on the wiggle, so measure against the straight chord between two points well inside.
- `coins_stand_on_the_outside_of_sharp_bends_off_the_racing_line`: Straight along x, a right-angle left turn of 15 m radius, then straight along z.

## `crates/game/src/world_systems/stunts.rs`

- `Reading`: What the car is doing this tick; `near` is each tree close by with the gap to the car's side in metres.
- `knocked`: Spectators knocked down this tick.
- `Ended`: A drift or jump that has just paid: how long it lasted and how far the car travelled.
- `drift_m`: Metres travelled so far in the drift and in the jump under way.
- `ended`: The drifts and jumps that paid in the latest `step`, for the stats.
- `bowled`: Spectators hit in one go, and the time since the last.
- `settled`: The car has stood on its wheels since it was last placed, so dropping in isn't a jump.
- `earned`: Everything paid so far, so a delivery's banner can leave it out.
- `step`: Counts the time `on`; once it has been off for `grace` seconds, returns how long it lasted.
- `step`: Travelling tail first but still sideways; dead straight is only reversing.
- `step`: Pays only if the car gets its nose back in front without losing its speed, so a spin-out earns nothing.
- `settle`: Ends and pays everything under way, as if the car had stopped for the grace time.
- `hit`: A hit spoils the drift, the reverse entry, the speed run and the trees close by; a jump survives, as every landing is a hit.
- `reset`: The car was put somewhere else: nothing under way counts.

## `crates/game/src/world_systems/weather.rs`

- `SNOW`: The snow weather, the one that turns the whole map snowy.
- `Look`: What the sky and light look like under one condition, or part-way between two.
- `sky_affect`: How far the sky is tinted toward the fog colour, 0..1.
- `sway`: How far trees sway, as a fraction of their height.
- `LIGHTS_AT`: How far through a fade the driver switches the headlights to suit the new weather.
- `blend`: The look `t` (0..1) of the way from one condition to the next.
- `parse_pool`: A pool string ("dry:4,fog:1") as (id, weight) pairs, dropping unknown ids and empty weights.
- `draw`: The weather for a hold slot: slot 0 is `first`, and each later slot is a weighted pick that never repeats the one before.

## `crates/game/src/yard.rs`

- `CarSize`: A car's visible bounds in its own space (nose toward -z, origin between the wheels).
- `YardCar`: One for-sale car standing in the world, nose to the road.
- `pos`: Its origin on the ground, and the turn about y that takes its model into the world.
- `yard_layout`: Centres (x, z) for cars of the given (width, length) sizes: rows of up to four, on the yard in front of a building `bx` (`[x0, x1, z0, z1, height]`, front = +z); a missing box gives a row at the shop's origin.
- `park_stock`: Every shop's for-sale cars. `level` is the level JSON (`shops[i].stock`), `buildings` the baked buildings (each shop entry carries its origin, yaw and `box`), `sizes` each stocked car's bounds by id (a car with none is left out), `ground` the terrain height.
- `to_world`: A world point of the car's own-space point `p`.
- `body`: The solid box over the car's visible bounds.
- `Yard`: The yard's cars, each solid in the world until the player owns that model.
- `hidden`: Which cars are gone (owned) and so no longer drawn.
- `set_yard`: Fills the yards with `cars`, leaving out the models the player already owns.
- `sync_yard`: A bought model's car leaves every yard; its body comes back if the car is no longer owned (a cloud profile swapped in mid-play).

## `crates/game/tests/hud.rs`

- `the_yaw_readout_draws_left_turns_right_of_the_middle_and_right_turns_left_of_it`: The tyres row's bar: the only quad in the tyres colour wider than a glyph pixel and shorter than a text line.

## `crates/game/tests/pages_mp.rs`

- `show`: Shows the game's current page in `m`, laid out.
- `press`: One press through the menus, its run keys handed to the game, then the page shown again.
- `the_join_code_page_is_navigable_by_keys_and_pad`: Up and down change the letter under the cursor (forward from blank, or back from the end); left and right move it.
- `the_join_code_page_is_navigable_by_keys_and_pad`: Typing overwrites from the cursor, so a fix after the fact is left, then the right letter.

## `crates/game/tests/run.rs`

- `new_player`: A new player: only the starter car.
- `drive_stage`: Drives `ticks` of a stage on full throttle, returning the car's position and engine speed on each tick.
- `drive_stage_with`: The same, on `input` every tick and with a racing wheel steering directly or not.
- `drive_stage_with`: Settled on its wheels first, as on a start line.
- `the_replay_drives_the_stage_again_on_a_loop_and_puts_the_car_back_after`: Twice round: the replay follows the drive tick for tick, engine included, and starts again at the end.
- `a_replay_of_a_wheel_drive_steers_directly_like_the_drive_did`: Throttle with the wheel held a quarter turn left: direct steering holds that angle, the assists would not.
- `a_replay_of_a_wheel_drive_steers_directly_like_the_drive_did`: The replay is run by the keyboard-and-assist path, which must not matter: the recording knows a wheel was steering.
- `a_replay_of_a_wheel_drive_steers_directly_like_the_drive_did`: The pose is fed in from the tape each tick, so the steering angle is what shows whether the car steered the same way.
- `past_the_line_the_car_brakes_to_a_stop_under_the_margin_and_continue_starts_the_replay`: Full throttle from the player is ignored: the car stops on the brakes and handbrake.
- `past_the_line_the_car_brakes_to_a_stop_under_the_margin_and_continue_starts_the_replay`: Nothing past the line damages the car.

## `crates/game/tests/run_level.rs`

- `a_run_builds_a_stage_holds_the_countdown_and_clears_when_the_route_is_driven`: Drive the route by putting the car on each sample in turn, well inside the target time.

## `crates/game/tests/run_lobby.rs`

- `level_game`: A game on the real Hafren level, so stages are built on its roads.
- `pump`: Carries every message each game queued to the other, until both are quiet.
- `link`: Puts the host `h` (at `levels.0`) and a guest `g` (at `levels.1`) in one lobby, each owning its first catalogue car.
- `pick_rally`: The host picks the first open rally and both pick their car; the lobby starts it.
- `racing`: With no level to build stages on: a straight stage on the roadmap, both press Go and the lobby starts it.

## `crates/game/tests/spectate.rs`

- `lobby`: A host lobby of me, b, c and d, on stage 0, where I have given up and the rest still drive.
