# SFX — one-shot and driving sounds

**Source:** `crates/game/src/audio/mod.rs` → `Audio::play`, `play_shared`, `play_beep`; the rows in
`config/catalogue/sounds.json`, read by `crates/game/src/audio/sounds.rs`;
the voice that plays it is `crates/synth/src/shot.rs` (`ShotVoice`); a `Command::Beep` becomes a one-part `Shot`
in `Mixer::apply` (`crates/synth/src/mix.rs`).
**Tests:** `crates/game/tests/audio.rs` (`a_beep_is_logged_…`, `a_beep_with_defaults_…`,
`a_disabled_sfx_config_…`, `a_headless_game_has_only_master_and_sfx_buses`) and
`crates/synth/src/mix.rs` → `a_beep_sounds_then_ends_and_the_sfx_bus_scales_it`,
`a_beep_is_the_decaying_sine_it_asks_for`; `crates/synth/src/shot.rs` for voices, stealing and pan; split screen in
`crates/app/src/link.rs` → `a_seats_coin_and_stunt_beeps_are_heard_but_its_volumes_leave_the_mix_alone`.

**If you want to play a sound when something happens, this is the whole page you
need.** A designed sound is a row in `config/catalogue/sounds.json` (an `id` plus the fields of
`synth::shot::Shot`; a misspelt field stops the game loading), played with one line:

```rust
self.audio.play("menu_move", level_db, pan);  // pan -1 left, 0 centre, 1 right
self.audio.play_shared("countdown");          // once for everyone: silent on a split-screen seat
```

A row is a one-shot with a `gain`, or a layer (a sound that goes on) with an `amp`, `hz` and `q`; see "Driving sounds".
A row without an `id`, with neither or both of `gain` and `amp`, or with a layer field missing stops the game at the
first sound, naming the row. `level_db` sets the sound against the rest of
the mix; the menu and countdown rows share `sfx_gearbox_volume_db`, which `play_shared` applies itself. Both return
`false` when headless, when `sfx_enabled` is off, or for an unknown id. `Audio::set_effects_volume` moves the SFX bus.

A plain beep needs no row:

```rust
self.audio.play_beep(0.0, 0.0, 0.0);       // the standard cue, tuned in game.toml
self.audio.play_beep(1200.0, 0.0, 0.0);    // a higher-pitched variant
self.audio.play_beep(1200.0, 0.25, 3.0);   // pitch, length (s), +dB on the configured level
```

A `0.0` pitch or length means "use the configured default". Don't open an audio stream
at the call site: the game crate only queues `synth::mix::Command`s, and the audio thread
in `crates/platform/src/audio.rs` mixes them, so the game and its tests need no device.

## How a beep travels

1. Headless (`Audio::new(.., headless: true)`) `play_beep` does nothing and returns `false`.
2. Otherwise `beep_spec` fills in defaults and adds the per-call dB offset to
   `sfx_beep_volume_db`; with `sfx_enabled = false` it returns `None` and nothing plays.
3. It queues `Command::Beep { hz, sec, amp, decay }`; the mixer plays it as a decaying
   sine with a 2 ms fade at its end, on the **SFX** bus. When all 16 voices (`SHOTS`) are busy it replaces the
   lowest-priority sound, and among those the quietest, then the oldest; if every sound outranks it, it is dropped.

In split screen every local player's beeps are heard. `attach_seat` (`crates/app/src/link.rs`) gives
a joining player's game audible audio, and `EngineMix::frame` passes on only its `Command::Beep`s and `Command::Shot`s: the
music and the bus volumes stay the host's.

## Shots and layers in the mixer

`Command::Shot(Shot)`, what `play` queues, plays a richer sound: up to six parts of sliding tone and filtered noise, with pan and priority.
A sound that goes on (tyres, wind) is a `LayerFrame` in the slot, next to the engine frames
(`AudioHandle::publish`). Both use the SFX bus.

## Driving sounds

**Source:** `crates/game/src/audio/driving.rs` (`DrivingIn`, `layers`, wind), `driving_feed.rs` (`Game::driving_in`),
`rolling.rs` and `skids.rs`. **Tests:** `crates/game/tests/audio_wind.rs`, `audio_rolling.rs`, `audio_skids.rs`; `crates/app/src/link.rs` for split screen, menus and lobby cars.

Wind, rolling, skids, stones and lobby cars' rolling are built. Their levels are balanced by ear on the sound
page ([sound-lab.md](sound-lab.md)), and `crates/synth/examples/mix_cost.rs` measures what they cost.

1. Once a drawn frame `Game::update_engine_audio` reads the car into a `DrivingIn` and turns it into the car's 12 layers
   (`driving::layers`), with scraping in slot `scrape::SCRAPE` and the layers under "Weather, steam, forest and rattle". They stay in `Audio` until taken, and a headless game keeps none.
2. `EngineMix::frame` copies them into that car's block (`layers_of`), or leaves the block silent while that player's
   menu, photo mode, live page or a loading screen is up. A dead engine doesn't silence them.
3. `Sound::frame` publishes all the blocks with the engine frames. The mixer fades each change over 5 ms, so stopping
   doesn't click.

**Stones** (`stones.rs`) are shots of the `stone` row, not layers: wheels on moving gravel throw an irregular patter of
dull noise ticks and thuds, mostly small quiet ones with a big one now and then, up to `sfx_stone_rate_hz` a second over four wheels (double for a skidding wheel), never within `sfx_stone_gap_s`,
on the wheel's side. None on tarmac, grass or snow, under that player's menu or while paused. A stage replay has them. Tests: `crates/game/tests/audio_stones.rs`.

Every layer goes through `driving::heard`, which lowers it with the camera's distance and returns silence at the
farthest distance, below `sfx_layer_floor_db`, with `sfx_enabled` off, or if any of its numbers isn't finite.

**Rolling** (`rolling.rs`) is one layer for the left wheels and one for the right, panned by `sfx_side_pan`. Each wheel
on the ground takes the `roll_*` row of what is under it, blended by weight at an edge; in snow, `roll_snow` and
`roll_ice` replace the rest. It gets louder, higher and denser with speed and louder with load. A wheel that is locked,
or spinning on the spot, doesn't roll. A row with `grain_hz` 0 plays as very dense grains, so a crackle turns into it
smoothly. `grain_attack_ms` and `grain_release_ms` are how long each grain swells and dies away: long, overlapping grains
make a soft rush, short ones a crackle. `remote_rolling` is the same sound for a whole lobby car, in one layer.

**Lobby cars** (`lobby_tyres` in `crates/app/src/link.rs`) have one driving layer, rolling, from the speed in their `Pose` and the
ground under its position in the host's level. They are as loud as that car's engine sound, and panned by where they
are from the nearest local camera. A car in the air, too far to hear or no longer sending is silent, and all of them are
while every local player is in a menu. Pace ghosts and split-screen seats' own lobby copies add nothing. Tests:
`crates/app/src/link.rs`.

**Skids** (`skids.rs`) are one layer a wheel, on its own side, and one sound covers sliding, wheelspin and locked
wheels. A wheel on the ground is heard when both are true: `slip_use` is past `sfx_skid_start_use` (fully in at
`sfx_skid_full_use`), and its tread and the ground differ (slip speed, faded in from `sfx_skid_fade_from_ms` to
`sfx_skid_fade_to_ms`, reaching full level at `sfx_skid_full_ms`). Tarmac, loose ground (gravel and grass) and snow have their own `skid_*`
rows, blended by weight. They differ in brightness and body, never pitch: keep `q` near 1 or below, as a narrow band
whistles. Ice is `skid_snow` at a third of the level. A hard gear change can chirp a driven wheel for a few hundredths of a second.

**Peaks.** Any layer row can have two broad boosts or cuts after its band, `peak1_*` and `peak2_*`: `hz` is the centre,
`db` how much (up to 24 either way; 0 or left out is off and costs nothing) and `q` how narrow (1 if left out). Where
two rows blend, a peak's `db` follows each row's share, and its `hz` and `q` lean to the row with the stronger peak.
Centres in a simple ratio, such as 2 or 1.5, sound like a chord.

**Wind** follows the car's speed: its level rises with the square of it, reaching its row's `amp` at
`sfx_wind_full_ms` and at most 1.5 times that beyond, and its pitch rises too. It goes on in the air and in a
stage replay. Lobby cars have none.

## Hits and the car's own noises

**Source:** `crates/game/src/audio/car_feed.rs` (`hear_car`, `hear_tree`), the rules in `impacts.rs`, `falls.rs`, `scrape.rs`,
`car_noises.rs` and `lobby_hits.rs`, `noise.rs` and `Audio::note`; what the car hit is `crates/physics/src/impact.rs`.
**Tests:** `crates/game/tests/audio_car.rs`, `audio_impacts.rs`, `audio_falls.rs`, `audio_scrape.rs`, `audio_car_noises.rs`,
`audio_lobby_hits.rs`, `crates/physics/tests/car_behaviour.rs`.

Hear them on the sound page's Crash panel ([sound-lab.md](sound-lab.md)), or as files from `drive_wav` ([debug-tools.md](debug-tools.md)).

1. `Car::after_step` reports what the body struck (`Car.impacts`: where, how hard, what) and slides along (`Car.scrape`).
   It only reports; the physics never reads them.
2. At the end of each tick, in a stage replay too, `Game::hear_car` hands these, the wheels, the gear and the handbrake to the rules in
   `impacts.rs`, `scrape.rs` and `car_noises.rs`. `Game::hear_tree` gives the largest tree felled in a tick to `falls.rs`.
   After a reset, and on a replay's first tick, the rules only take in the new state, so being placed is silent.
3. A rule returns `Noise`s, which `Audio::note` queues. A tick doesn't know the camera, so `update_engine_audio` plays them once a drawn
   frame: at the car's distance, or from their own place if they have one. Under that player's menu, or too far away, they are
   dropped, not kept for later.
4. Scraping is a layer, in slot `scrape::SCRAPE` of the car's block.

**Hits** (`impacts.rs`) play two rows together: `hit_small`, `hit_medium` or `hit_big` by the speed lost, and the `struck_*` row of
what was hit. Harder is louder, up to `sfx_impact_full_ms`. Only the hardest hit of a tick counts, and for `sfx_impact_gap_s`
after one, only a hit at least twice as hard is heard. The sound comes from the side of the car that was hit, left or right of the
car itself, so it stays there when the camera looks from elsewhere.

**Falling trees** (`falls.rs`) crack at once in the middle, louder for a larger tree hit faster, and thud from where the tree
stood, louder for a larger one. The thud is timed from the drawn fall (`fall_curve::landing_s`): it plays as the drawn tree passes
level, about half way through `tree_fell_duration_s`, not when the animation ends. Closing a replay forgets trees still falling.

**Scraping** (`scrape.rs`) plays while the body slides along something, louder with speed and silent below 0.5 m/s.
Stone and metal use `scrape_hard`, the rest `scrape_soft`. It gets louder at once. When contact ends it fades over
`sfx_scrape_hold_s`, and a change of side or surface eases over the same time, so flickering contact is one steady rasp.

**The car's own noises** (`car_noises.rs`):

- Landing: after `sfx_land_air_s` with every wheel off the ground, louder the faster it comes down. Below 0.8 m/s it is silent.
- Bottoming out: when a wheel enters its bump stop, louder the deeper it goes, from the side of the wheels that did. That wheel has to
  come back out before it counts again, and two thuds are at least `sfx_bottom_gap_s` apart.
- Gear shift: each change of gear, automatic ones too, at least 0.1 s apart.
- Handbrake: when the player pulls it, not while it is held. It follows the player's input, so the brake the game holds
  after the finish is silent.
- The short drop after a reset is silent: no landing, and no bottoming out for `sfx_bottom_gap_s`.

**Lobby cars' crashes** (`lobby_hits.rs`, played by `EngineMix::frame` in `crates/app/src/link.rs`) come from their falling health, the
only sign of a hit that is sent. A fall of `sfx_lobby_min_fall` within `sfx_lobby_compare_s` is a hit, with its row and level by how much
was lost; reaching zero is a wreck. It plays at that car's volume and side. First sight of a car, a change of car, repairs and slow loss from overheating are silent.

**Known gaps.** In a stage replay a tree that stays standing sounds like a fence, and a wreck plays only its hit. Opening a lobby menu
mid-stage can click the handbrake in the replay.

All these shots have a `priority` of 1 to 3, so they take a voice from the stones, which have none.

## Race messages and warnings

**Source:** `crates/game/src/audio/alerts.rs` (`Once`), `car_feed.rs` (`hear_warnings`, `hear_driving`, `hear_phase`, `hear_loss`).
**Tests:** `crates/game/tests/audio_alerts.rs`, `run_lobby.rs`.

All are shots at `sfx_gearbox_volume_db`, centred and not lowered by camera distance. In split screen each player hears their own,
and `won` plays once, from the host.

| Row | When |
|---|---|
| `wrong_way` | `Game::wrong_way` starts |
| `penalty` | a cut penalty is charged, on rejoining the route |
| `reset` | a reset puts the car back on the road, in a stage or free roam, the automatic one too |
| `finish` | the player's own stage is cleared by reaching the finish |
| `lost` | the player is too slow or out of time, or the lobby's wait ends a stage nobody cleared while they still drive |
| `won` | the last stage's Victory page opens |
| `low_hp` | health falls below `hud_low_hp_warn_frac` |
| `overheat` | the engine starts overheating |

The lobby's result adds nothing for a player who already finished, failed or wrecked, nor for one still driving when somebody else cleared
the stage. A wreck plays only `wreck`. Driving messages and warnings are dropped under that player's menu; `finish`, `lost` and `won`
open a page as they play, so they aren't.

`wrong_way`, `low_hp` and `overheat` sound as they start and again only after being clear for `sfx_alert_rearm_s`. A condition already
true when first seen is silent. What was seen is forgotten when the car is placed or wrecked, while spectating, and outside a stage's
countdown and driving.

## Fitting, counting and the lobby

**Source:** `crates/game/src/world_systems/run/garage.rs` (`hear_fit`), `run/game/lobby_flow.rs` (`hear_company`), `run/lobby.rs`
(`newly_ready`), `pages/results.rs` (`counted_on`) and `crates/app/src/shell.rs` (`count_tick`). **Tests:**
`crates/game/tests/audio_menus.rs` and `crates/app/src/shell.rs`.

All are shots at `sfx_gearbox_volume_db`, and are heard under a menu.

| Row | When |
|---|---|
| `fit_part` | an upgrade is taken in the draft, the car is repaired between stages, or the garage buys, fits or takes off a part or changes engine |
| `count_tick` | the results page's amounts are counting, at most one each `sfx_count_gap_s` |
| `lobby_join`, `lobby_leave` | another player joins or leaves; a guest also hears the host leaving |
| `lobby_ready` | on the host only: another player presses go on the ready screen |

`fit_part` starts just after the menu's confirm sound, so the two read as one action. Free roam's upgrade pages make no fit sound.
In split screen the fitting player's sound plays, and counting and lobby sounds play once, from the host; a local seat joining or getting
ready counts as another player. A guest hears no ready sound, since the host doesn't pass ready flags on.

## Weather, steam, forest and rattle

**Source:** `crates/game/src/audio/weather.rs`, `steam.rs`, `forest.rs`, `rattle.rs`; `Game::add_surroundings` in `mod.rs`,
`Game::rattle_in` in `car_feed.rs`. **Tests:** `crates/game/tests/audio_weather.rs`, `audio_steam.rs`, `audio_forest.rs`,
`audio_rattle.rs`. The `weather_and_damage` scene of `drive_wav` plays all four ([debug-tools.md](debug-tools.md)).

| Slot | Rows | When | Whose |
|---|---|---|---|
| 8 | `steam` | cooling is broken and the car isn't wrecked; louder the hotter the engine | each car |
| 9 | `weather_rain`, `weather_sand` | the weather shown is `storm` or `sandstorm` | host only |
| 10 | `forest` | trees stand within `sfx_forest_reach_m` of the car | host only |
| shot | `rattle` | a damaged car's wheel load jumps | each car |

**Weather** follows `weather_fade` and never changes faster than `level_weather_fade_s`, so a weather set all at once
still fades, and rain turns into sand without a gap. It is the same from every camera.

**Forest** counts the standing trees every `sfx_forest_look_s`, saplings left out, is full at `sfx_forest_full_trees`
of them, halves at `sfx_forest_half_ms`, and eases over `sfx_forest_ease_s`. It isn't lowered by camera distance.

**Rattle** needs `damage_fraction` over `sfx_rattle_from_damage`, at least 2 m/s, and a wheel's load rising by
`sfx_rattle_jolt` in one tick, in quarters of the car's weight. It is louder with more damage and a bigger jolt, at
most one each `sfx_rattle_gap_s`, at `priority` 0 so anything else takes its voice. A reset is silent.

Steam and rattle are silent under that player's menu. Weather and forest sit in the host's block but belong to everyone, so
in split screen they go on under the host's menu until no local player is driving (`EngineMix::frame`).

## Cockpit muffling

**Source:** `crates/synth/src/muffle.rs`, `Mixer::block` in `mix.rs`; `EngineMix::frame` in `crates/app/src/link.rs`.
**Tests:** in those files, and `crates/game/tests/audio_car.rs`, `audio_stones.rs`.

From the cockpit camera (`Game::in_cockpit`) the world outside sounds duller. One low-pass at `sfx_cockpit_cutoff_hz`
(12 dB an octave, no change of level) covers the engines, every layer and every shot marked `Shot::outside`. In split screen it is on
only while every local player is in the cockpit, as they share one mix. It is off in a stage replay, a flyover and while spectating.

- **Muffled:** what `Audio::play_outside` plays, which is all noises from `Audio::note` (hits, trees, landings, rattles, but
  also the gear shift and handbrake), stones and lobby cars' crashes.
- **Not muffled:** what `Audio::play` and `play_beep` play (menus, countdown, messages, warnings, coins) and music.

`EngineUpdate::muffle_hz` reaches the mixer through `AudioHandle::muffle`, in the same shared slot as the engine frames, so
web and native work alike. A change of camera eases over 5 ms. At 0, or a value that isn't finite, the
mixer skips the filter and its output is bit for bit what it was without it. `drive_wav --cockpit` renders it
([debug-tools.md](debug-tools.md)).

## Buses

`crates/game/src/audio/buses.rs` holds four buses: Master, Music, Engine, SFX. Every sound
goes to its own bus so a settings slider or a mute acts on one lever. The SFX bus is created
headless too (only playback is skipped), so the bus layout holds in tests.

## Tunables (`config/game.toml`)

| Key | Purpose |
|---|---|
| `sfx_alert_rearm_s` | How long a warning condition must be clear before it sounds again |
| `sfx_count_gap_s` | Least time between two money-counting ticks |
| `sfx_forest_reach_m`, `sfx_forest_full_trees` | How near a tree counts, and how many make the rustle full |
| `sfx_forest_half_ms`, `sfx_forest_ease_s`, `sfx_forest_look_s` | Speed that halves the rustle, time to change from none to full, time between counts |
| `sfx_rattle_from_damage`, `sfx_rattle_jolt`, `sfx_rattle_full` | Least damage, least and loudest rise in a wheel's load |
| `sfx_rattle_gap_s` | Least time between two rattles |
| `sfx_cockpit_cutoff_hz` | Where the cockpit camera starts turning the world's high sounds down; lower is duller, 0 is off |
| `sfx_enabled` | Master switch; false makes every call silent (still logged) |
| `sfx_beep_frequency_hz` | Default cue pitch |
| `sfx_beep_duration_sec` | Default cue length |
| `sfx_beep_volume_db` | Default cue level (per-call dB offsets this) |
| `sfx_gearbox_volume_db` | Level of the menu, countdown, go, race message and warning rows against the music |
| `menu_sound_gap_s`, `menu_sound_blocked_gap_s` | Shortest time before a menu sound, or the blocked one, plays again |
| `sfx_layer_floor_db` | A driving sound quieter than this is switched off and costs nothing |
| `sfx_roll_full_ms` | Speed at which rolling reaches its row's level (1.5 times that at most) |
| `sfx_side_pan` | How far left and right the wheels sound |
| `sfx_skid_start_use`, `sfx_skid_full_use` | `slip_use` where a skid fades in, and where it is fully in |
| `sfx_skid_fade_from_ms`, `sfx_skid_fade_to_ms` | Slip speeds a skid fades in between, so walking pace is silent |
| `sfx_skid_full_ms` | Slip speed at which a skid reaches its row's level |
| `sfx_wind_full_ms` | Speed at which wind reaches its row's level |
| `sfx_stone_rate_hz`, `sfx_stone_gap_s` | Most stones a second off four wheels, and the least time between two |
| `sfx_impact_min_ms`, `sfx_impact_full_ms` | Speed lost in a tick for the lightest hit heard, and for the loudest |
| `sfx_impact_medium_ms`, `sfx_impact_big_ms` | Where a hit changes from the small row to the medium and the big one |
| `sfx_impact_gap_s` | How long after a hit only a much harder one is heard |
| `sfx_scrape_full_ms`, `sfx_scrape_hold_s` | Speed at which scraping reaches its row's level, and how long it takes to fade |
| `sfx_land_air_s`, `sfx_land_full_ms` | Shortest time in the air that makes a landing sound, and the fall speed of the loudest |
| `sfx_bottom_gap_s` | Least time between two bottoming-out thuds |
| `sfx_tree_quietest_db`, `sfx_tree_full_ms` | Level of the smallest tree's sounds, and the speed for the loudest crack |
| `sfx_lobby_compare_s`, `sfx_lobby_min_fall` | How far back a lobby car's health is compared, and the smallest fall that is a hit |
| `sfx_lobby_medium_fall`, `sfx_lobby_big_fall` | Health lost where a lobby car's hit becomes medium, and big |
| `sfx_beep_decay` | Exponential tail decay rate; higher = more percussive |

Tests must not pin these values (see `CLAUDE.md` → Testing).

## Wired cues

- **Menus** — `Menus` records a `MenuSound` (`crates/game/src/pages/menu_sound.rs`) for what each key, pad or
  pointer press does, one sound a press. No page plays its own.

  | Sound | When |
  |---|---|
  | move | the cursor moves, a tap only selects a row or card, a join-code letter is typed or deleted |
  | confirm | accept, typing starts or stops, a key binding is captured, the menu opens |
  | back | Back or Esc, and any button that goes back (`common::is_way_back`) |
  | slider | a slider or step row changes value |
  | blocked | Accept on nothing (step rows included), or a slider pushed past its end |

  The upgrade reels add their tick and clunk. `Shell::play_menu_sounds`, called from `run_step`, drains them through a
  `Gate`: each kind once a frame, and not again within `menu_sound_gap_s` (`menu_sound_blocked_gap_s` for blocked).
  The reels have no gap and stay plain beeps. Disabled buttons can't be focused, so they are silent, as are Up and
  Down at the end of a list, scrolling and the world map. The pointer has no hover focus, so moving it is silent.
  Tests: `crates/game/tests/pages.rs` (`menus`, `upgrade_spin`).

- **Stunt payout** — each paid stunt beeps at `stunt_sfx_freq_hz` / `stunt_sfx_duration_s`
  (`crates/game/src/world_systems/mod.rs`, the stunt step).
- **Coin pickup** — taking a rally-run coin plays the same beep in `Game::tick_run`
  (`crates/game/src/world_systems/run/game.rs`).

- **Countdown and go** — `Game::tick_run` asks `sounds::countdown_sound` for a beep on each new second of the
  countdown, the first moment included, and `go` when it runs out.

- **Wreck** — `Game::after_car` notes `wreck` where it sets the car wrecked.
- **Person knocked down** — `Game::step_spectators` notes `knock_person`, not for a car that is only watched.

Recorded clips would add another `Command` kind, on the same SFX bus.
