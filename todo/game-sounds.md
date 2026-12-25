# Game sounds: menus, driving, crashes and the world

**Status:** 2026-12-25. Phase 1 is built (tasks A to E); the "How the user checks it" steps are still to be done by ear.
The user approved the four phases and their order. Phases 2 to 4 get split into tasks, as phase 1 was, when they start.

**Depends on:** nothing. Later phases depend on phase 1 (see each phase).

**Goal:** everything the player does or hits makes a sound. Today the game has an engine, music, and a few
beeps (coin, stunt, upgrade reels).

**Agreed:**

- The game's own synth makes every sound, except licence-free recordings for the few it fakes badly: big
  crashes, wrecks, falling trees, crowds and birds. Playing recordings arrives in phase 3, which needs it first.
- Menu sounds, countdown and go use the **Gearbox** style, a variant of the mechanical one. The user picked it by
  ear on 2026-12-25; it is the only style shipped. Its parameters are in "Gearbox rows" below.

**Left out:** punctures, water, tunnels, a co-driver, and sounds on the world map.

## What existed before phase 1 (checked in the code)

- `Mixer` (`crates/synth/src/mix.rs`) renders everything on the audio thread: `ENGINES = 8` engine voices,
  `BEEPS = 8`, `VOICES = 3` for music. When all beeps are busy a new one overwrites slot 0. A beep is a
  decaying sine that stops dead at its end.
- It is fed two ways: a latest-value `Slot` holding one `EngineFrame` per engine, and a command `ring` of 256
  (`RING_CAPACITY`). A push to a full ring fails, and `Sound::frame` ignores that.
- Output is stereo, but only music uses it; `Synth::fill` writes the same signal to both sides. The only
  protection against overload is the clamp in `to_sample`.
- Engine noise is a 4096-sample table (`NOISE_TABLE_SIZE`, `crates/synth/src/lib.rs`), which repeats every
  85 ms at 48 kHz. The engine hides that; steady wind or gravel would not.
- `Game` only queues commands (`Audio` in `crates/game/src/audio/mod.rs`), so tests need no device.
  `Sound::frame` and `EngineMix::frame` (`crates/app/src/link.rs`) collect them from every local game.
  **From a split-screen seat only `Command::Beep` gets through**; every other command is dropped.
- On web a worker renders about 43 ms ahead (`AHEAD = 2048` frames, `crates/platform/src/audio.rs`) inside
  `worker_load::timed`, so its cost is already in the P overlay's worker figure. The browser starts audio only
  after a key, click or tap. On iOS `open()` returns an error, so there is no sound at all.
- Settings > Audio has Master and Music only (`crates/game/src/pages/settings.rs`). `Bus::Sfx` and
  `Bus::Engine` exist without sliders.
- `Menus.cues` (`crates/game/src/pages/menus.rs`) already carries the reel's tick and clunk to
  `Shell::run_step`, which plays them. No other menu action makes a sound.

## Design

Extend the one mixer with two kinds of sound. No audio framework, scene graph or event bus.

| Kind | For | Travels as |
|---|---|---|
| **Shot** | anything with a start and an end: clicks, hits, countdown | `Command::Shot` through the ring |
| **Layer** | anything that goes on: tyres, wind, rain | `LayerFrame` in the `Slot`, next to the engine frames |

A shot is up to six parts (`PARTS`) that start together or after a delay. Each part is a sine or triangle that can
slide in pitch, a band of filtered noise, or both, under its own envelope. One shot takes one voice, however many
parts it has. A layer is a band
of filtered noise whose level, pitch, width and graininess follow the game. Grain is what separates gravel
(crackle) from tarmac (hiss). A narrow noise band gives a tyre squeal, so layers need no separate tone.

**Rules for every phase**

- **Tuning is data.** Each sound is a row in `config/catalogue/sounds.json`, with an `id` and the fields of
  `Shot` or `LayerFrame`. The game and the sound lab read the same rows. Rates and thresholds that aren't part of
  a sound go in `config/game.toml`.
- **When voices run out** (16 shots): a new shot takes a free voice; otherwise it replaces the voice with the
  lowest priority, and among those the quietest, then the oldest. The
  replaced sound fades out over 2 ms. If every voice outranks the new shot, the new shot is dropped.
  Priorities: 0 detail (stones, rattle), 1 ordinary driving, 2 menu, coin and stunt, 3 countdown, big crash, wreck.
  Layers and engines have their own voices and are never stolen.
- **Repeated events are limited where they start**, not in the mixer: at most one of each menu sound a frame,
  and a minimum gap for stones and impacts.
- **Menus and pausing.** Layers go silent while that player's menu is up, as engines do now
  (`f.silent |= ...` in `EngineMix::frame`), including in a lobby, where the world keeps running. New driving
  shots are not started while it is up; shots already sounding finish. Menu sounds always play. Layers also go
  silent while loading.
- **Split screen.** Every local player's shots and layers are heard, centred on their own car. A sound that
  means the same to all of them (countdown, go, weather) plays once, from the host.
- **Lobby cars** send no tyre or impact data: `Pose` (`crates/game/src/world_systems/run/lobby.rs`) has
  position, speed, throttle, rpm, gear and hp. They get only what that supports: rolling noise from speed and
  the ground at their position, and a crash from a drop in `hp`. The network protocol doesn't change.
- **Distance.** Sounds away from the listener use `synth::attenuation_db` with the engine's
  `engine_audio_ref_distance_m` and `engine_audio_max_attenuation_db`, measured to the nearest local camera.
- **Loudness, as a starting point for tuning by ear**, against the player's own engine at full throttle: all
  tyre and wind layers together about 6 dB below it, a big crash level with it, small hits 6 to 12 dB below.
  Menu sounds sit about 6 dB below the music. The lab shows these numbers. The engine and music levels don't change.
- **Overload.** A limiter on the master turns peaks down smoothly. Below its ceiling it does nothing.

## Phase 1: groundwork, menus, countdown

### Scope

1. Measure what audio costs now, natively and on web, before changing anything.
2. Shots, layers, panning, noise with no audible repeat, voice stealing, limiter.
3. The sounds catalogue and the calls that play from it.
4. An Effects volume slider.
5. Menu sounds: move, confirm, back, slider, blocked.
6. Countdown and go.
7. A sound lab page.

### Which signal drives each sound

| Sound | Signal |
|---|---|
| Move | `Outcome::Moved`; a tap that only selects a list row; a newly selected card; a slider pressed where it already is; a join-code letter typed or deleted |
| Confirm | `Outcome::Activated`, `StartedTyping`, `StoppedTyping`; a captured key binding; the menu opening in `toggle` |
| Back | `Outcome::Back`; any button that goes back (`common::is_way_back`: keyed `back` or the page's `back_key`) |
| Slider | `Outcome::Adjusted`; a changed value in `slide_to`; a step row changing its value |
| Blocked | `Outcome::Ignored` for Accept, or for Left/Right on a slider; Accept on a step row |
| Countdown | `Run.countdown_s` crossing a whole second in `Game::tick_run` |
| Go | `Run.phase` going from `Countdown` to `Driving` in `Game::tick_run` |

- `step_press` returns before `Nav`, so it needs its own push. `Menus::wheel` only scrolls and stays silent.
- One press makes one sound: a click or tap on an unfocused control plays only its action.
- Up or Down at the end of a list is also `Ignored`; it stays silent, or a held key would buzz.
- **A disabled button can't make the blocked sound.** `nav::is_focusable` excludes it, so neither the keyboard,
  the pad nor the pointer (`Menus::hit`) can reach it.
- A press that lands the upgrade reels (`Menus::land`) keeps its clunk and makes no second sound.
- `Shell::run_step` returns early in photo mode, before it takes the cues. Take them before that return, or the
  press that opened photo mode is heard on leaving it.

### Shared API, pinned

Tasks build against exactly these names. Changing one means telling the other tasks first.

```rust
// crates/synth/src/shot.rs
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shot {
    pub gain: f32, pub vary: f32, pub pan: f32, pub priority: u8,
    pub parts: [Part; PARTS],
}
pub const PARTS: usize = 6;
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Part {
    pub delay_s: f32, pub length_s: f32, pub attack_s: f32, pub decay: f32, pub release_s: f32, pub slide_s: f32,
    pub tone_hz: f32, pub tone_end_hz: f32, pub tone_amp: f32, pub triangle: f32,
    pub noise_hz: f32, pub noise_end_hz: f32, pub noise_q: f32, pub noise_amp: f32, pub high_pass: f32,
}
impl Shot { pub fn read(field: impl Fn(&str) -> f32) -> Shot; }

// crates/synth/src/layer.rs
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayerFrame { pub amp: f32, pub hz: f32, pub q: f32, pub grain_hz: f32, pub pan: f32 }
impl LayerFrame { pub fn read(field: impl Fn(&str) -> f32) -> LayerFrame; }

// crates/synth/src/mix.rs
pub const LAYERS_PER_CAR: usize = 12;
pub const LAYERS: usize = ENGINES * LAYERS_PER_CAR;
pub fn silent_layers() -> [LayerFrame; LAYERS];
// Command gains: Shot(Shot)
impl SlotWriter { pub fn write(&mut self, engines: &[EngineFrame; ENGINES], layers: &[LayerFrame; LAYERS]); }

// crates/platform/src/audio.rs
impl AudioHandle { pub fn publish(&mut self, engines: &[EngineFrame; ENGINES], layers: &[LayerFrame; LAYERS]); }

// crates/config/src/catalogue.rs: Catalogue gains
pub sounds: Vec<Value>,

// crates/game/src/audio/mod.rs
pub const EFFECTS_VOLUME_KEY: &str = "effects_volume";
pub const DEFAULT_EFFECTS_VOLUME: f64 = 1.0;
impl Audio {
    pub fn play(&mut self, id: &str, gain_db: f64, pan: f32) -> bool;
    pub fn play_shared(&mut self, id: &str) -> bool;
    pub fn set_effects_volume(&mut self, linear: f64) -> f64;
}
// Audio gains: pub seat: bool

// crates/game/src/pages/menu_sound.rs
pub enum MenuSound { Move, Confirm, Back, Slider, Blocked, Reel(super::spin::Cue) }
impl Menus { pub fn take_sounds(&mut self) -> Vec<MenuSound>; }  // replaces take_spin_cues
```

- `gain` scales the whole shot; **a row without `gain` is silent**. `vary` is the most its pitch moves at random
  each time it plays (0.025 = 2.5% up or down). `triangle` blends the tone from sine (0) to triangle (1), and
  `high_pass` the noise from band-pass (0) to high-pass (1). `slide_s` of 0 slides over the whole part, and
  `release_s` of 0 fades over 2 ms.
- `Shot::read` asks for `gain`, `vary`, `pan` and `priority`, then for each part's fields as `parts/0/tone_hz`. With a
  catalogue row: `Shot::read(|f| row.pointer(&format!("/{f}")).and_then(Value::as_f64).unwrap_or(0.0) as f32)`.
  It builds strings, so read rows once, not on every play.
- `pan` runs from -1 (left) to 1 (right); 0 leaves both
  sides at full level, so nothing centred gets quieter. A `*_end_hz` of 0 means no slide. `read` takes a missing
  field as 0.
- Car slot `i` owns layers `i * LAYERS_PER_CAR` onwards, matching its engine slot.
- `play` returns `false` when headless, when `sfx_enabled` is off, or for an unknown id. `play_shared` does
  nothing on a seat. `attach_seat` sets `seat`.
- Row ids: `menu_move`, `menu_confirm`, `menu_back`, `menu_slider`, `menu_blocked`, `countdown`, `go`.

### Gearbox rows

Task B copies these into `config/catalogue/sounds.json` unchanged. The levels are relative to each other; the
`gain_db` given to `Audio::play` sets them against the music. The mock-up they were picked in also
kept 35 ms between repeats of a sound, and 200 ms for `menu_blocked`.

```json
[
  {"id":"menu_move","gain":0.478,"vary":0.025,"priority":2,"parts":[
    {"length_s":0.005,"attack_s":0.0005,"decay":600,"release_s":0.0015,"noise_hz":3000,"noise_q":0.7,"noise_amp":0.9,"high_pass":1},
    {"length_s":0.018,"attack_s":0.0005,"decay":230,"release_s":0.004,"tone_hz":2150,"tone_amp":0.35},
    {"length_s":0.015,"attack_s":0.0005,"decay":280,"release_s":0.004,"tone_hz":3420,"tone_amp":0.25},
    {"length_s":0.012,"attack_s":0.0005,"decay":330,"release_s":0.003,"tone_hz":4730,"tone_amp":0.18},
    {"length_s":0.012,"attack_s":0.0005,"decay":260,"release_s":0.003,"slide_s":0.008,"tone_hz":520,"tone_end_hz":430,"tone_amp":0.45,"triangle":1}
  ]},
  {"id":"menu_confirm","gain":0.622,"priority":2,"parts":[
    {"length_s":0.01,"attack_s":0.0005,"decay":420,"release_s":0.003,"noise_hz":3200,"noise_q":1.5,"noise_amp":0.7},
    {"length_s":0.025,"attack_s":0.0005,"decay":170,"release_s":0.006,"tone_hz":2150,"tone_amp":0.2},
    {"delay_s":0.05,"length_s":0.035,"attack_s":0.001,"decay":110,"release_s":0.008,"noise_hz":750,"noise_q":1.2,"noise_amp":0.9},
    {"delay_s":0.05,"length_s":0.1,"attack_s":0.001,"decay":38,"release_s":0.025,"slide_s":0.035,"tone_hz":390,"tone_end_hz":250,"tone_amp":1,"triangle":1},
    {"delay_s":0.05,"length_s":0.06,"attack_s":0.001,"decay":75,"release_s":0.015,"tone_hz":1870,"tone_amp":0.22},
    {"delay_s":0.05,"length_s":0.045,"attack_s":0.001,"decay":100,"release_s":0.012,"tone_hz":2930,"tone_amp":0.14}
  ]},
  {"id":"menu_back","gain":0.805,"priority":2,"parts":[
    {"length_s":0.03,"attack_s":0.002,"decay":140,"release_s":0.008,"noise_hz":600,"noise_q":1.2,"noise_amp":0.6},
    {"length_s":0.065,"attack_s":0.003,"decay":50,"release_s":0.018,"slide_s":0.03,"tone_hz":280,"tone_end_hz":360,"tone_amp":0.8,"triangle":1},
    {"length_s":0.035,"attack_s":0.001,"decay":120,"release_s":0.01,"tone_hz":1870,"tone_amp":0.1},
    {"delay_s":0.05,"length_s":0.012,"attack_s":0.001,"decay":380,"release_s":0.004,"noise_hz":2400,"noise_q":1.5,"noise_amp":0.45},
    {"delay_s":0.05,"length_s":0.022,"attack_s":0.0005,"decay":200,"release_s":0.006,"tone_hz":2150,"tone_amp":0.12}
  ]},
  {"id":"menu_slider","gain":0.565,"priority":2,"parts":[
    {"length_s":0.003,"attack_s":0.0005,"decay":900,"release_s":0.001,"noise_hz":3800,"noise_q":0.7,"noise_amp":0.8,"high_pass":1},
    {"length_s":0.01,"attack_s":0.0005,"decay":420,"release_s":0.003,"tone_hz":2900,"tone_amp":0.35},
    {"length_s":0.008,"attack_s":0.0005,"decay":500,"release_s":0.002,"tone_hz":4610,"tone_amp":0.2}
  ]},
  {"id":"menu_blocked","gain":0.642,"priority":2,"parts":[
    {"length_s":0.05,"attack_s":0.002,"decay":65,"release_s":0.012,"slide_s":0.025,"tone_hz":270,"tone_end_hz":215,"tone_amp":1,"triangle":1},
    {"length_s":0.035,"attack_s":0.001,"decay":130,"release_s":0.008,"noise_hz":450,"noise_q":1.4,"noise_amp":0.8},
    {"delay_s":0.085,"length_s":0.065,"attack_s":0.002,"decay":55,"release_s":0.015,"slide_s":0.025,"tone_hz":245,"tone_end_hz":200,"tone_amp":1,"triangle":1},
    {"delay_s":0.085,"length_s":0.04,"attack_s":0.001,"decay":110,"release_s":0.01,"noise_hz":400,"noise_q":1.4,"noise_amp":0.8}
  ]},
  {"id":"countdown","gain":0.483,"priority":3,"parts":[
    {"length_s":0.006,"attack_s":0.0005,"decay":550,"release_s":0.002,"noise_hz":2800,"noise_q":0.7,"noise_amp":0.8,"high_pass":1},
    {"length_s":0.03,"attack_s":0.0005,"decay":140,"release_s":0.008,"tone_hz":2630,"tone_amp":0.2},
    {"length_s":0.022,"attack_s":0.0005,"decay":190,"release_s":0.006,"tone_hz":4180,"tone_amp":0.12},
    {"delay_s":0.008,"length_s":0.13,"attack_s":0.002,"decay":12,"release_s":0.035,"tone_hz":587.33,"tone_amp":0.8}
  ]},
  {"id":"go","gain":0.427,"priority":3,"parts":[
    {"length_s":0.012,"attack_s":0.0005,"decay":350,"release_s":0.003,"noise_hz":3000,"noise_q":1.2,"noise_amp":0.8},
    {"delay_s":0.04,"length_s":0.06,"attack_s":0.001,"decay":60,"release_s":0.015,"noise_hz":650,"noise_q":1,"noise_amp":0.9},
    {"delay_s":0.04,"length_s":0.14,"attack_s":0.001,"decay":24,"release_s":0.04,"slide_s":0.05,"tone_hz":430,"tone_end_hz":260,"tone_amp":1,"triangle":1},
    {"delay_s":0.04,"length_s":0.07,"attack_s":0.001,"decay":60,"release_s":0.02,"tone_hz":1870,"tone_amp":0.2},
    {"delay_s":0.045,"length_s":0.45,"attack_s":0.003,"decay":5.5,"release_s":0.12,"tone_hz":1174.66,"tone_amp":0.6}
  ]}
]
```

### Tasks

**A. Mixer** (first, alone). **Done.** Costs are under "Cost of the audio".
Owns `crates/synth/**`, `crates/platform/src/audio.rs`, `crates/platform/src/audio_device.rs`,
`crates/app/src/link.rs`.

1. Before any other change, add `crates/synth/examples/mix_cost.rs`: it renders 60 s through `Mixer` with 1 and
   with 8 engines plus 8 beeps, and prints milliseconds per second of audio. Hand over for the baseline to be
   recorded here. For web, read the P overlay's worker figure while driving alone, after a key press.
2. `Shot` and its voice replace `BeepVoice`. `Command::Beep` stays and becomes a `Shot` in `Mixer::apply`, so no
   caller changes. Every shot fades out over its last 2 ms or so instead of stopping dead.
3. Noise is a small random generator per voice (xorshift) through a band-pass filter. The engine's table stays.
4. Layers ramp `amp` and `pan` per sample, as `Fader` does, and skip all work while silent.
5. The limiter goes after the master gain and before `to_sample`, with one gain for both sides, an instant
   catch and a slow release.
6. `EngineMix::frame` lets `Command::Shot` through from seats. Rename `seat_beeps` to `seat_shots`. Pass
   `silent_layers()` to `publish` until phase 2. `attach_seat` can't set `seat` until task B has added it, so that
   one line is B's.

**B. Catalogue, play calls, countdown** (after A). **Done.** The level for the Gearbox rows is
`sfx_gearbox_volume_db` in `config/game.toml`: `play_shared` applies it, and menu sounds pass it to `play`.
Owns `config/catalogue/sounds.json`, `config/game.toml` (sound keys), `crates/config/src/catalogue.rs`,
`crates/game/src/audio/**`, `crates/game/src/world_systems/run/game.rs`, the `attach_seat` line in `link.rs`,
`crates/game/tests/audio.rs`.

1. Land the signatures above first, so C compiles.
2. `crates/game/src/audio/sounds.rs` reads the rows once, as `SPIN` in `pages/spin.rs` does.
3. A pure `countdown_sound(before_s, after_s, full_s) -> Option<&'static str>` decides the beep, including the
   first one, when `before_s == full_s`. `tick_run` passes it to `play_shared`.

**C. Menus and slider** (after B's step 1, alongside the rest of B). **Done.**
Owns `crates/game/src/pages/{menus,menu_sound,settings,mod}.rs`, `crates/game/src/persist.rs`,
`crates/app/src/shell.rs`, `crates/app/src/shell/effects.rs`, `crates/game/tests/{pages,persist}.rs`.

1. Effects slider: `SettingsModel.effects`, `Effect::Effects(f32)`, a third row in the Audio page, its arm in
   `Menus::set`, `Shell::apply`, `show_saved_settings` and the slider list in the `effects.rs` test.
   `saved_volumes` returns `(master, music, effects)`.
2. Menu sounds as in the signal table. `Shell::run_step` plays each kind at most once a frame.

**D. Sound lab** (after A, alongside B and C). **Done.**
Owns `crates/labs/src/sound.rs`, `crates/labs/src/lib.rs` (one line), `crates/labs/Cargo.toml`,
`tools/sound_lab.html`, `features/sound-lab.md`.

1. The lab renders through the real `Mixer` in WASM and returns samples; the page's JavaScript only plays them
   and draws controls. It needs the `synth` crate as a dependency.
2. It lists every row in `sounds.json`, with a control per field, play, and "copy row as JSON". It holds a layer while its controls move, and can play an engine underneath.
3. It shows each sound's peak and average level next to the engine's, for the loudness targets.

**E. Docs and checks** (last). **Done.** `features/{sfx,settings,engine-audio,menus,README}.md`. `sfx.md` says the
countdown and UI clicks have no cue, and describes slot 0 being overwritten; both become wrong. Measure the cost again.

Order: A, then D and B together, with C starting once B's signatures are in. B and C both touch the `game`
crate but no file in common. The parent runs the tests; the agents run `cargo check` only.

### Cost of the audio

Milliseconds of work per second of audio, at 48 kHz in 128-frame blocks, from the `mix_cost` example. Web is the same
mixer built to WASM and run in headless Chromium on the same Mac. The P overlay's worker figure in the running
game has not been read. "17 layers" is a full lobby: 10 for the player's car and 1 for each other car. "Before" and
"after" are from before and after task A's change; "end" is phase 1 as committed, after the review fixes. The web build
of `mix_cost` is a throwaway wrapper that isn't in the repo.

| Playing | Native before | Native after | Native end | Web before | Web after | Web end |
|---|---|---|---|---|---|---|
| nothing | 0.05 | 0.3 | 0.2 | 0.07 | 0.3 | 0.35 |
| 1 engine | 0.7 | 0.9 | 0.8 | 0.85 | 1.1 | 1.15 |
| 1 engine, 8 beeps | 3.0 | 3.3 | 3.4 | 4.2 | 4.4 | 5.4 |
| 8 engines | 4.7 | 5.0 | 5.0 | 6.6 | 6.8 | 7.1 |
| 8 engines, 8 beeps | 7.0 | 7.3 | 7.6 | 10.1 | 10.1 | 11.3 |
| 16 three-part shots, tone and noise | | 15 | 16 | | 21 | 28 |
| 1 engine, 10 layers | | 2.6 | 2.7 | | 2.7 | 2.9 |
| 8 engines, 17 layers | | 8.0 | 8.2 | | 9.5 | 10 |
| 8 engines, 16 shots, all 96 layers | | 37 | 39 | | 42 | 53 |

**Looked at and left alone:** SIMD in the mixer, a worker thread of its own for audio and a shorter web buffer. The mixer
costs about 1% of a core, and web audio dropped out once in three minutes of driving under extreme load and never without
it ([benchmark.md](../features/benchmark.md), "Web audio dropouts").

### Tests to write first

- `crates/synth` (synthetic shots, no catalogue rows): a shot ends when its length says; it doesn't jump at its
  end; a full pan is silent on the other side and centre is equal on both; a ninth sound no longer cuts the first; a
  low-priority shot never replaces a higher one, and a higher one replaces the quietest of the lowest; noise doesn't
  repeat within several seconds; a silent layer adds nothing; a level change is a ramp, not a step; layers
  survive the slot; the limiter leaves a quiet mix sample-for-sample unchanged and keeps a loud one under its ceiling
  without clipping; NaN still never reaches the device.
- `crates/app/src/link.rs`: a seat's shots are heard and its volume commands still aren't.
- `crates/game/tests/audio.rs`: an unknown id and a headless game play nothing; a shared sound is queued by the
  host and not a seat; the Effects volume moves only the SFX bus; `countdown_sound` fires once per second, first
  one included, and never after the start.
- `crates/game/tests/pages.rs`: each row of the signal table; Up at the top of a list is silent; the Effects
  slider is reachable and adjustable by keyboard and pad.
- `crates/game/tests/persist.rs`: the Effects volume survives a restart, is clamped, and is full when never saved.

### How the user checks it

1. `tools/sound_lab.html`: play the menu sounds, countdown and go; they should match the Gearbox style picked.
2. In the game: go through Settings with keyboard, pad and mouse; hold a slider; start a stage and listen to
   the countdown, alone and in split screen (one set of beeps, not one per player).
3. Set Effects to 0: menus, coins and countdown go silent; engine and music stay.
4. Listen to coins, stunts and the upgrade reels: they should sound as before.

## Phase 2: tyres, stones and wind

**Depends on:** phase 1.

**Scope:** rolling noise on gravel, tarmac, grass, snow and ice; skids, wheelspin and lock-up; stones hitting the
underside; wind with speed and gusts.

**Design.** One new file, `crates/game/src/audio/driving.rs`, with a pure function from a `DrivingIn` (plain
numbers read from the car) to the car's `LAYERS_PER_CAR` frames. `Game::update_engine_audio` calls it and
publishes the result beside the engine frame; `EngineMix::frame` copies it into the car's block and silences it by the
menu rule. Block: 0 and 1 rolling left and right, 2 to 5 one skid per wheel, 6 wind, 7 scraping (phase 3), 8
steam, 9 rain or storm, 10 forest (phase 4), 11 spare. Lobby cars fill only 0.

| Sound | Signal |
|---|---|
| Rolling, by surface | `WheelContact.road_weight`, `tarmac_weight`, new `ice_weight`; snow from `Game::world_snow()`; level from `v_long` and `n_force`; nothing unless `live` |
| Skid | `WheelContact.slide_ratio`, `s_lat`: squeal on tarmac, scrub on loose ground |
| Wheelspin, lock-up | `Drivetrain.wheel_w[i]` × wheel radius against `v_long`; `slip_long_norm` |
| Stones | shots at random, more often with speed and slip on loose ground |
| Wind | `Vehicle.linear_velocity`, plus `Car.wind` gusts through `wind_magnitude` |

- `WheelContact` has no ice value. `surface_tire_params` already computes it (`SurfaceParams.ice_weight`), so
  carry it across where `tarmac_weight` is set in `drivetrain.rs`. Check it doesn't change any recorded trace.
- Reuse `looseness` from `crates/game/src/input/rumble.rs`, so sound and rumble agree about the ground.
- `Car.wind` is `None` in most weather, so wind noise has to come from speed first. A gust depends on distance
  driven, not time, so a parked car hears a steady value; let the gust fade out at a standstill.
- Lobby cars: panning needs the listener's right-hand direction, and `EngineMix::frame` collects only camera
  positions. Collect both.

**Tests first** (synthetic `DrivingIn`): airborne wheels are silent; a parked car is silent; gravel, tarmac and
ice differ in level or grain; a locked wheel at speed skids and a rolling one doesn't; the left wheels sound from
the left; wind rises with speed; a menu silences the layers; stones never come faster than their minimum gap.

**By ear:** drive from tarmac to gravel to grass; lock the brakes; spin the wheels from a standstill; coast at speed
with the throttle closed to hear the wind; then the same in snow and storm, and with a second player. The
lab plays each surface with a speed slider.

**Layer rows:** `read` in `crates/game/src/audio/sounds.rs` rejects a row without `gain`, so before the first layer row
ships it must accept one as the lab copies it: told apart by `amp`, with no `gain` and zero fields left out.

## Phase 3: hits, crashes and the car's own noises

**Depends on:** phase 1. Scraping uses phase 2's layer block.

**Scope:** impacts by strength, position and what was hit; falling trees; wreck; scraping bodywork; landing;
bottoming out; gear shift; handbrake. Playing recordings.

**Design.** The game already works out how hard each crash is: `Car::after_step` (`crates/physics/src/car.rs`)
computes `dv`, the car's change of speed in that tick in m/s. `Damage::register_deceleration` turns it into HP
loss, which also sizes the dents. The only thing missing is passing it on. In `after_step`, push
`Impact { at, dv, struck }` to a new `Car.impacts` list, drained in `Game::after_car` as `Car.felled_trees` is. `at` is
`Hit.at`, in the car's own space, so `at.x` gives the pan. (`Hit.push` is only a direction.) `dv` picks between
small, medium and big rows and sets the level.

| Sound | Signal |
|---|---|
| Impact | `Car.impacts`; within the minimum gap only a clearly harder hit sounds again |
| What was hit | `Impact.struck`, new: the strongest body contact. A tree if `react_to_trees` found one there, else by `GameWorld::name_of`: `Building`, `Shop`, `ParkedCar`, `LogPile<n>`, `EdgeWall`; `Collision` that isn't a tree is a fence or hedge; no name is ground |
| Tree cracks, then lands | `Car.felled_trees`, level from approach speed and tree size; the thud comes `tree_fell_duration_s` later |
| Lobby car crashes | a sudden drop in `Pose.hp`, a 0 to 1 share of full health; there is no `dv`, position or material |
| Person or prop knocked | the count `step_spectators` gets from `s.tick`; bushes stay soft |
| Wreck | `Damage.gave_up_count` changing, where `after_car` sets `systems.wrecked` |
| Scraping | body contact that lasts, with sideways speed along it: layer 7 |
| Landing | `Vehicle::wheels_in_contact()` rising from 0, scaled by the downward speed of the tick before |
| Bottoming out | `WheelState.suspension_length` passing into the bump stop (`WheelParams.bump_start`) |
| Gear shift | `Engine.gear` changing |
| Handbrake | `CarInput::HANDBRAKE` going down in `Game::step_car` |

- Don't build on `last_contacts` (`crates/physics/src/contacts.rs`): it makes JSON for traces. Read
  `World::contact_points()`, as `body_hit` does.
- `register_deceleration` ignores invulnerable cars and any `dv` below a floor (`impact_threshold_g`, about 0.82 m/s
  per tick). `dv` still exists there, so record the impact before that call and light knocks can be heard. Stay inside
  the same `suppress_impact_frames` check, or a reset would sound like a crash.
- Record an impact only when `body_hit` returns a `Hit`. `dv` alone also rises on landings, wheel bumps and bushes;
  wheels aren't part of the body's contacts, so this filters those out.
- Classify trees inside the contact loop of `react_to_trees`, before it fells any. `Trees::fell` rebuilds the
  tile's shape, so `Trees::hit` with the same contact afterwards can name the wrong tree or none.
- A felled tree gives back part of the car's speed (`plough_restore_velocity`) before `dv` is worked out, so `dv`
  is too small for the noise it should make. When the struck thing is a felled tree, set the level from
  `Car.approach_velocity` and the tree's size (the second value of `Trees::hit`), not from `dv`. A tree that stays
  standing uses `dv` like anything else. Damage keeps using `dv` unchanged.
- `Game::step_car` puts the damage back after the tick while a run is finishing or a menu is up. `Car.impacts` is outside
  `Damage`, so it survives: a car still rolling after the finish makes crash sounds, as the player sees the hit, but
  never the wreck sound. While a menu is up the list is drained without playing, by the rule in "Design".
- `WheelState.relative_velocity` and `suspension_force` are private; the signals above don't need them.

**Recordings.** Add `Command::Clip { id, gain, pan, priority }`, played by the shot voices so stealing and panning
are shared. Files load through `decode_ogg` and `Command::Track`, with ids after the music's (24 used of
`TRACKS = 64`), and `EngineMix::frame` must let `Clip` through from seats. Each file gets a line in
`assets.json`, and a new `features/sound-licences.md` lists its source, author, licence and link. Take CC0 where
possible and nothing that forbids commercial use. Keep the set small (two or three takes each, mono, a few
seconds), since web players download it. If a file is missing, the synth row plays instead.

**Tests first:** a hit on the left pans left; a harder hit is louder; two hits inside the gap make one sound; a reset
makes none; a landing on the wheels records no impact; a knock below the damage floor does; an invulnerable car is still
heard; each struck kind picks its row; a felled tree is recorded as a tree and is louder at higher speed; a hit after
the finish sounds and one under a menu doesn't; landing sounds once per jump; a felled tree lands after its fall; a missing clip falls back to the synth.

**By ear:** hit a building, a tree that falls, a log pile and a parked car, slowly and fast; slide along a wall; jump;
wreck the car. The lab gets a "crash" panel with strength, side and material.

## Phase 4: results, warnings and atmosphere

**Depends on:** phase 1; crowds and birds need phase 3's recordings; steam, rain and forest need phase 2's layers.

| Sound | Signal |
|---|---|
| Fitting a part | `Game::run_pick` succeeding; the garage's fit action |
| Money or PI counting | the counting display, if it has one: a tick per step, limited |
| Lobby join, leave, ready | the lobby's player list and ready flags changing between frames |
| Checkpoint reset | `Game::run_reset_to_checkpoint` |
| Wrong way | `Game::wrong_way()` becoming `Some` |
| Penalty | `Run.penalty_s` rising |
| Finish, won, lost | `run_phase_changed`, `run_finish_stats` |
| Low health | `Damage::health_fraction()` falling past `hud_low_hp_warn_frac` |
| Overheating | `Damage::is_overheating()` turning on |
| Damage rattle | `Damage::damage_fraction()` with wheel load changes: quiet shots |
| Steam | `Damage.cooling_broken`: layer 8 |
| Rain, storm, sandstorm | `systems.shown` and `Game::weather_is_wet()`, faded with `weather_fade()`: layer 9, host only |
| Forest | layer 10, host only, quieter with speed; birds as clips, not in rain |
| Spectators | crowd clips by distance to the nearest group in `crates/game/src/spectators.rs` |
| Cockpit muffling | camera mode in `crates/game/src/camera/manager.rs`: one low-pass over the engine and layers, not menus |

**Design.** Edges are found in `Game`, by comparing with the last tick, and play a row; no event system. Warnings sound
once when they start and only again after clearing. Muffling is the only new mixer feature; in split screen it
follows the host's camera only when every local player is in the cockpit.

**Before starting:** check the counting displays, the garage's fit action and the lobby's ready state in the code.
They haven't been traced for this spec.

**Tests first:** each warning sounds once per crossing; weather and forest come from the host only; a crowd is silent
out of range; muffling leaves the SFX shots of the menu untouched.

**By ear:** play one full rally with nothing else on, then one in rain, one in a lobby, and one in the cockpit camera.
Listen for anything tiring after ten minutes, and turn that down first.

## Risks

- **Web cost.** Audio shares one worker loop with a 43 ms cushion. If phase 2's layers use it up, the sound
  crackles. Compare with the baseline after each phase; reduce per-wheel skids to one per axle first.
- **Hot phones** ([2026-12-23-hot-phone-slowdown.md](2026-12-23-hot-phone-slowdown.md)): every layer adds work all the time.
- **Late sounds.** About 43 ms on web is fine for driving but may be noticed on menu clicks. Judge it in phase 1.
- **Taste.** Levels can't be tested automatically. The lab and the "By ear" steps are the check.

## Open questions for the user

1. Should the Effects slider also turn the engine down? Assumed no: it moves menus, coins, tyres, wind and crashes.
2. Is iOS staying silent acceptable for now? It has no audio output, so none of this is heard there.

## Done when

Every row in the four signal tables makes its sound, alone and in split screen; the user has
signed off the levels by ear; the web game doesn't crackle with a full lobby; the cost before and after is
written here; every recording has its licence listed; and `features/sfx.md` describes the result.
