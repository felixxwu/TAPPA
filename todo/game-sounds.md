# Game sounds: menus, driving, crashes and the world

**Status:** 2026-12-25. Phase 1 is built (tasks A to E); the "How the user checks it" steps are still to be done by ear.
The user approved the four phases and their order. Phase 2 is split into tasks; all of A to G are built, and its levels are still to be balanced by ear.
Phase 3 is split into tasks A to H: A to G are built, its levels are still to be balanced by ear, and H waits for the user; phase 4 gets split the same way when it starts.

**Depends on:** nothing. Later phases depend on phase 1 (see each phase).

**Goal:** everything the player does or hits makes a sound. Today the game has an engine, music, and a few
beeps (coin, stunt, upgrade reels).

**Agreed:**

- The game's own synth makes every sound, except licence-free recordings for the few it fakes badly: big
  crashes, wrecks, falling trees, crowds and birds. Playing recordings arrives in phase 3's task H.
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
  tyre and wind layers together about 10 dB below it (measured in phase 2, "First levels"), a big crash level with it, small hits 6 to 12 dB below.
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
pub struct LayerFrame { pub amp: f32, pub hz: f32, pub q: f32, pub grain_hz: f32, pub grain_attack_ms: f32, pub grain_release_ms: f32, pub pan: f32, pub peaks: [Peak; 2] }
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

These web figures can't be set against those under phase 2's "Cost", which used a different wrapper.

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

**Depends on:** phase 1 (built).

**Scope:** rolling noise on gravel, tarmac, grass, snow and ice; skids, wheelspin and lock-ups; stones hitting the
underside; wind from speed; rolling noise for lobby cars.

**Left out:** gusts, because no row in `config/catalogue/weather.json` has a `wind` key, so `Car.wind` is always
`None` (storm noise is phase 4's weather layer); a wet-road hiss; skids, stones and wind for lobby cars, whose `Pose`
can't support them; opponents' pace ghosts, which have no engine sound either.

### Where each signal comes from

Everything is read once per drawn frame in `Game::update_engine_audio` (`crates/game/src/audio/mod.rs`), which already
runs for the host and every local player. `Drivetrain` and `WheelContact` are in
`crates/engine_sim/src/drivetrain.rs`. Ranges are from a scripted drive of three cars on flat ground (see "First
levels").

| Signal | Source | Per | Unit and range |
|---|---|---|---|
| Speed of the car | `Car.vehicle.linear_velocity`, length | car | m/s, 0 to about 50 |
| Wheel on the ground | `Drivetrain.contacts[i].live`; the other fields are stale while it is false | wheel | bool |
| Speed along the ground | `WheelContact.v_long` | wheel | m/s, signed |
| Tread speed | `Drivetrain::wheel_omega(i)` × `wheel_radius` in `Game.fitted` | wheel | m/s, signed |
| Slip speed | hypot(tread speed − `v_long`, `s_lat`) | wheel | m/s; under 1 rolling, 5 to 15 cornering hard, up to the car's speed when locked |
| How far past the grip limit | `WheelContact.slip_use` | wheel | 1 is the limit; 0 to 0.4 rolling straight, about 1.4 in a hard corner, 3 to 11 locked or spinning |
| Load | `WheelContact.n_force` ÷ (`mass` in `Game.fitted` × 9.8 ÷ 4) | wheel | about 1 at rest, 0 to 4 |
| Road, tarmac | `WheelContact.road_weight`, `tarmac_weight`; gravel is road − tarmac, grass is 1 − road | wheel | 0 to 1 |
| Snow | `Drivetrain.cfg.deep_snow_depth_m > 0`; then all ground that isn't ice is snow, roads too | car | bool |
| Ice | new `WheelContact.ice_weight`, from `SurfaceParams.ice_weight` | wheel | 0 to 1, only in snow |
| Left or right | `Drivetrain.specs[i].hardpoint.x`: negative is left | wheel | m |
| Lobby car | `Pose.speed` (m/s), `Pose.pos`; ground from `Game.surface`, `surface_at(x, z)`, with `ice_weight()` in `crates/engine_sim/src/surface.rs` | car | |

- **Don't use `WheelContact.slide_ratio`.** Despite its name it is a grip constant of the surface, not a measure of
  sliding.
- Wheelspin is a tread faster than the ground and a lock-up is one slower. Both show up in the slip speed, so one skid
  sound covers sliding, wheelspin and lock-ups with no separate cases.
- Neither slip measure works alone. Slip speed is high in any fast corner, and `slip_use` jumps at walking pace. A
  skid needs both.

### What sounds when

| State | Rolling, skids, wind | Stones |
|---|---|---|
| In the air | no rolling or skid from a wheel whose `live` is false; wind goes on | none |
| Stopped | silent; a wheel spinning on the spot still skids, also during the countdown | none unless a wheel spins |
| Engine dead, wreck page, still rolling | sound: `EngineFrame` silence from `engine.killed` must not reach the layers | sound |
| Pause menu, photo mode, live page, lobby page, finish page, loading | silent, by the rule the engine follows in `EngineMix::frame` | not started |
| Reset to checkpoint | silent at once: `Car::reset_to` clears contacts and speed. Nothing extra to do | none |
| Stage replay | sound, at the replay camera's distance: `tick_playback` ticks the real car, so contacts are live | sound; so don't start them from `Game::step_car`, which playback skips |
| Split screen | every local player's own, centred on their car, silenced by their own `menu_up` | same |
| Lobby car | rolling only, quieter with distance, panned from the nearest local camera | none |
| Spectating | the watched car is a lobby car, so rolling only; the player's own car fades with distance | own car: with distance |
| Pace ghost | silent | none |
| `sfx_enabled = false`, or headless | silent | none |

### Shared API, pinned

Three small files under `crates/game/src/audio/`, each using only `config` and `synth`, so the sound lab compiles the
same code by `#[path]`, as it does `synth_config.rs`. Any of them reaches the rows through `super::sounds`, which the
lab also includes at its crate root. Nested modules wouldn't resolve both ways, so keep them side by side.

```rust
// crates/game/src/audio/driving.rs
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelIn {
    pub live: bool,
    pub right: bool,
    pub ground_ms: f64,
    pub tread_ms: f64,
    pub side_ms: f64,
    pub slip_use: f64,
    pub load: f64,
    pub road: f64,
    pub tarmac: f64,
    pub ice: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrivingIn {
    pub speed_ms: f64,
    pub snowy: bool,
    pub volume_db: f64,
    pub wheels: [WheelIn; 4],
}

pub const ROLL_LEFT: usize = 0;
pub const ROLL_RIGHT: usize = 1;
pub const SKID: usize = 2;
pub const WIND: usize = 6;

impl WheelIn { pub fn slip_ms(&self) -> f64; }
pub fn layers(input: &DrivingIn, cfg: &Config) -> [LayerFrame; LAYERS_PER_CAR];
pub fn heard(layer: LayerFrame, volume_db: f64, cfg: &Config) -> LayerFrame;

// crates/game/src/audio/driving_feed.rs (not for the lab: it reads the car)
impl Game { pub fn driving_in(&self, volume_db: f64) -> DrivingIn; }

// crates/game/src/audio/engine_feed.rs
pub fn distance_db(dist_sq: Option<f64>, cfg: &Config) -> f64;

// crates/game/src/audio/rolling.rs
pub fn rolling(input: &DrivingIn, cfg: &Config) -> [LayerFrame; 2];
pub fn remote_rolling(speed_ms: f64, wheel: WheelIn, snowy: bool, volume_db: f64, pan: f32, cfg: &Config) -> LayerFrame;

// crates/game/src/audio/skids.rs
pub fn skids(input: &DrivingIn, cfg: &Config) -> [LayerFrame; 4];

// crates/game/src/audio/sounds.rs
pub enum Sound { Shot(Shot), Layer(LayerFrame) }
pub fn read(rows: &[Value]) -> Result<Vec<(String, Sound)>, String>;
pub fn shot(id: &str) -> Option<Shot>;
pub fn layer(id: &str) -> Option<LayerFrame>;

// crates/game/src/audio/mod.rs
impl Audio {
    pub fn publish_layers(&mut self, layers: [LayerFrame; LAYERS_PER_CAR]);
    pub fn take_layers(&mut self) -> Option<[LayerFrame; LAYERS_PER_CAR]>;
}

// crates/game/src/audio/stones.rs
pub struct Stones { /* random generator, seconds since the last stone */ }
impl Stones {
    pub fn new(seed: i64) -> Stones;
    pub fn step(&mut self, input: &DrivingIn, dt_s: f64, cfg: &Config) -> Option<(f64, f32)>;
}

// crates/app/src/link.rs
pub struct EngineUpdate { /* as now */ pub layers: [LayerFrame; LAYERS] }
```

- **Block of 12 layers per car:** 0 and 1 rolling left and right, 2 to 5 one skid per wheel, 6 wind, 7 scraping (phase
  3), 8 steam, 9 rain or storm, 10 forest (phase 4), 11 spare. Lobby cars fill only 0. Car `slot` starts at `slot *
  LAYERS_PER_CAR`.
- `volume_db` is the distance loss from `synth::attenuation_db`, 0 with no camera distance. Work it out in
  `update_engine_audio` with `distance_db`, not from `EngineFrame.volume_db`, which a dead engine silences. It multiplies every `amp`; at
  the floor (`engine_audio_max_attenuation_db`) every `amp` is 0. `rolling`, `remote_rolling` and `skids` get this by
  returning each layer through `driving::heard`, which also applies `sfx_layer_floor_db` and `sfx_enabled` and turns a
  non-finite number into silence. `layers` doesn't apply it again.
- `Stones::step` returns `(gain_db, pan)`, before distance.
- **Rows** hold a sound at full level. The loader tells a layer from a shot by `amp`; fields left out read as 0, which
  is how the sound page copies them. A row with `amp` needs `amp`, `hz` and `q` above 0. One with neither `amp` nor
  `gain`, or with both, is an error naming its id.

### First levels

Tried through the real `Mixer` with a throwaway program: a scripted drive (full throttle, coast, corner, handbrake,
brake) at 48 kHz. Levels are averages in dBFS for the MX-5, whose engine is typical. Every one is a starting point for
tuning by ear. The rows, stones and stone keys have since been retuned to be softer; `config/` has the current values.

| Row | amp | hz | q | grain_hz |
|---|---|---|---|---|
| `roll_gravel` | 0.6 | 900 | 0.5 | 350 |
| `roll_tarmac` | 0.4 | 700 | 0.4 | 4000 |
| `roll_grass` | 0.7 | 350 | 0.5 | 120 |
| `roll_snow` | 0.55 | 500 | 0.6 | 700 |
| `roll_ice` (not tried in the drive) | 0.25 | 2200 | 0.7 | |
| `skid_tarmac` | 5.0 | 950 | 6 | |
| `skid_loose` | 2.0 | 600 | 0.7 | 500 |
| `skid_snow` | 1.2 | 500 | 0.7 | 700 |
| `wind` | 0.7 | 420 | 0.35 | |

`stone` is a shot, priority 0, `vary` 0.2, not yet tried: one part, 0.03 s, noise at 1800 Hz (q 2) with a 420 Hz tone
under it, `gain` 0.15.

Keys in `config/game.toml`, beside the other `sfx_` ones:

| Key | First value | Meaning |
|---|---|---|
| `sfx_roll_full_ms` | 30 | speed at which rolling reaches its row's level |
| `sfx_skid_full_ms` | 8 | slip speed at which a skid reaches its row's level |
| `sfx_skid_start_use`, `sfx_skid_full_use` | 0.9, 1.6 | `slip_use` where a skid fades in, and where it is fully in |
| `sfx_wind_full_ms` | 45 | speed at which wind reaches its row's level |
| `sfx_side_pan` | 0.6 | how far left and right the wheels sound |
| `sfx_layer_floor_db` | -60 | a layer quieter than this gets `amp` 0 and costs nothing |
| `sfx_stone_rate_hz`, `sfx_stone_gap_s` | 5, 0.12 | most stones a second, and the least time between two |

Formulas, with `w = min(1.5, sqrt(load))`:

- **Rolling, per wheel:** `amp × min(1.5, (r ÷ full)^1.5) × w ÷ 2`, where `r` is the smaller of ground and tread
  speed, so a locked wheel stops rolling. A side adds its two wheels. `hz` × (0.7 + 0.3 × r ÷ full), `grain_hz` × r ÷
  full. Between surfaces, blend the rows' numbers by weight.
- **Skid, per wheel:** `amp × smoothstep(start_use, full_use, slip_use) × sqrt(min(1, slip ÷ full)) × w ÷ 2`. Blend
  tarmac, loose and snow rows by weight; ice uses the snow row at a third of the level.
- **Wind:** `amp × min(1.5, (speed ÷ full)²)`, `hz` + 6 × speed.

| MX-5, average dBFS | Engine | Rolling | Skids | Wind | Limiter turns the mix down by |
|---|---|---|---|---|---|
| Full throttle to 37 m/s, gravel | -5.5 | -19.5 | -33 | -26 | 1.4 dB |
| Same, tarmac | -5.6 | -23 | -31 | -25 | 0.3 dB |
| Coasting from 37 m/s, gravel | -13.6 | -16 | silent | -21 | 1.2 dB |
| Same, tarmac | -13.4 | -19 | silent | -21 | 0 dB |
| Handbrake at speed, tarmac | -13.7 | -25 | -17 | -22 | 0.2 dB |
| Handbrake at speed, gravel | -13.3 | -23 | -18 | -23 | 0.7 dB |

So the layers together sit about 10 dB below the engine at full throttle, not the 6 dB first planned: the engine alone
almost fills the headroom, and louder layers only make the limiter turn the engine down. The Charger, the loudest
engine, already loses 2 to 3 dB. Aim for under 1.5 dB with the MX-5. If a layer should be louder than that allows, the
engine has to come down, which is the user's choice.

### Tasks

Agents run `cargo check` only; the parent runs the tests. A corrects `features/sfx.md` where it says what the loader
accepts and that the game sends no layers; G writes up the rest, so B to E don't collide there.

| Task | Files | After | Model |
|---|---|---|---|
| A. Wind, and the path for layers | `game/src/audio/{sounds,driving,rolling,skids,mod}.rs`, `app/src/link.rs`, `sounds.json`, `game.toml`, `features/sfx.md` | | Opus |
| B. Rolling | `game/src/audio/rolling.rs`, `engine_sim/src/drivetrain.rs`, one line in `driving_feed.rs` | A | Opus |
| C. Skids | `game/src/audio/skids.rs` | A | Sonnet |
| D. Stones | `game/src/audio/stones.rs`, `game/src/audio/mod.rs` | A | Sonnet |
| E. Lobby cars | `app/src/link.rs` | B | Sonnet |
| F. Drive to WAV | `app/examples/drive_wav.rs` | A | Opus |
| G. Lab panel, cost, docs | `crates/labs/**`, `tools/sound_lab.html`, `synth/examples/mix_cost.rs`, `features/` | B, C, D, E | Sonnet |

B, C, D and F share no file and can run together. E can join as soon as B is in. Tests go in a new file per task
(`crates/game/tests/audio_{wind,rolling,skids,stones}.rs`), so they don't collide either.

**A. Wind, and the path for layers** (first, alone; the smallest thing that can be heard while driving).

1. The loader reads both kinds of row, as pinned above.
2. Add every row and key from "First levels", so B, C and D never edit the shared files. The rows can be played in the
   lab at once.
3. `driving_feed.rs` fills `DrivingIn` from the car (a method on `Game`, which `driving.rs` can't use), and `layers`
   puts wind in layer 6. `rolling` and `skids` exist and return silent frames; `ice` is 0 until B.
4. `update_engine_audio` publishes the layers. `EngineMix::frame` copies them into the car's block, leaving them
   silent under the same test as `f.silent` (`host_menu_open` for the host, `menu_up` for others), kept apart from the
   engine's own silence. `Sound::frame` publishes `&update.layers` in place of `silent_layers()`.

*Accepted when* wind rises with speed, stops with the car and in every menu, and is there with a dead engine.
*Tests:* a layer row without `gain` loads and one without `q` doesn't; `layer` and `shot` don't return each other's
rows; wind is silent parked and louder at higher speed; a killed engine leaves it on; `EngineMix::frame` puts each
player's layers in their own block, and a menu silences only that player's; `sfx_enabled = false` gives silence.

**B. Rolling.** Add `ice_weight` to `WheelContact`, set beside `tarmac_weight` from `surf`. The struct isn't in any
recorded trace, so none should change. Write `rolling` and `remote_rolling` by the formula, and fill `WheelIn.ice` in
the one place A left it 0.

*Accepted when* each of the five surfaces sounds different and changing surface has no step.
*Tests:* an airborne wheel and a parked car are silent; each surface alone gives its row's numbers at full speed; half
gravel and half tarmac lies between; only the left wheels on the ground sounds only on the left; a locked wheel
doesn't roll; snow replaces gravel, tarmac and grass; ice shows only in snow; more load is louder, up to the cap.

**C. Skids.** Write `skids` by the formula, layer `SKID + i` for wheel `i`, panned to its side.

*Accepted when* a handbrake turn, a launch and a locked brake are heard on tarmac and on loose ground, and gentle
driving has none.
*Tests:* a rolling wheel is silent at any speed; a locked wheel at speed and a spinning one at a standstill both
sound; high `slip_use` with almost no slip speed is nearly silent; a fast corner under the limit is silent; an
airborne spinning wheel is silent; tarmac and gravel use their own rows.

**D. Stones.** `Stones` lives in `Audio`, with a `gdcompat::Rng` of its own, so no game or trace randomness moves. For
each live wheel, the chance per second is `sfx_stone_rate_hz ÷ 4 × gravel × min(1, faster of ground and tread speed ÷
sfx_roll_full_ms)`, doubled in a skid; nothing on tarmac, grass or snow. Gain is random, mostly quiet and rarely loud, and pan
follows the wheel. `update_engine_audio` calls `step` with the time since its last call, from `Game.tick_no` ×
`TICK_DT`, so a paused game throws none, and not at all while `menu_up`. It plays through `Audio::play("stone", gain +
volume_db, pan)`, and the host's and seats' commands are both collected after that in the same frame. After a pause of
over 0.25 s in calls, start again rather than catch up.

*Accepted when* gravel ticks now and then at speed and never rattles steadily.
*Tests:* never two inside the gap; none on tarmac, parked, airborne or under a menu; more at speed than slowly, over
60 s with a fixed seed; the same seed gives the same stones; the recorded traces don't change.

**E. Lobby cars.** `EngineMix::frame` collects each local camera's right-hand direction (basis column 0 of
`game.view()`) as well as its position. For each remote slot it reads the ground under `pose.pos` from the host's
`surface`, or gravel without one as other code does, and writes `remote_rolling` to that car's layer 0. Pan is the
direction to the car along the nearest camera's right, × `sfx_side_pan`. Set `live = true` on the `WheelIn` passed in,
or it is silent. `Pose.pos` is the car's centre, 0.5 to 0.65 m above the ground at rest, so a car more than 1 m above
`Game::ground_height` is in the air: silent. A parked car has no speed, so it is silent too. `remote_frame`
doesn't change, and the network protocol doesn't either.

*Accepted when* a passing car sweeps from one side to the other and fades with distance.
*Tests* (in `link.rs`, with its existing `game()`): a car to the camera's right pans right; a far one is silent; two
local players hear it once, from the nearer; a local seat's own ghost adds nothing; when a car leaves, its layer goes
silent.

**F. Drive to WAV: the check without ears.** `cargo run --release -p app --example drive_wav -- <out dir>`, run by the
parent. It needs no window, sound card or graphics.

**Done** (`features/debug-tools.md`, "Drive to WAV"), with named scenes on flat ground and one car (`--car` picks
another). The surface and car matrix in step 1 and the pass or fail thresholds in step 4 and below are left out:
levels are being tuned by ear.

1. Build a `Game` on a flat box, as the tests in `link.rs` do but 10 km wide, with a real car from the catalogue and a
   fixed surface. Drive it with scripted `TickInput`s: parked, launch, full throttle for 12 s, coast, corner,
   handbrake, brake to a stop, a drop from 3 m, a reset, then a menu. Repeat for gravel, tarmac, grass, snow and ice,
   with the MX-5, the Charger and the F-150.
2. Feed `EngineMix::frame` and the real `Mixer` (through `ring()` and `slot()`), 800 samples a tick. Render each group
   alone as well: engine, rolling, skids, wind, stones.
3. Write one 16-bit WAV for each mix. Writing the 44-byte header by hand needs no new dependency.
4. Print the table under "First levels" for every stage, with average and peak, and how many dB the limiter took. End
   with an error if a "silent" cell in "What sounds when" isn't under -80 dBFS after 0.2 s, if any sample goes over 1,
   or if a skid isn't at least 15 dB louder under the handbrake than while coasting.

The recorded drives (`hafren*.rec`) can't stand in for driving: they were made on older terrain, so the car is in the
air for a fifth to three quarters of them. A drive along Hafren's own roads would need something that steers, which
doesn't exist; leave it to the user's ears. Hafren has all of gravel, tarmac and grass.

*Accepted when* the tables hold for all three cars and the WAVs exist to send to the user.

**G. Lab panel, cost, docs** (last). **Done** (`features/sound-lab.md`).

1. The lab gets a "Driving" panel: surface, speed, slip speed, slip use and load, feeding a `DrivingIn` with four
   equal wheels through the shared `layers`, over the engine it can already play. Drop `SCRATCH_LAYER` for the
   catalogue's rows. Change the page's loudness note from 6 to 10 dB. It also has a level slider for each driving
   sound, plays the stones, and copies all changed rows at once.
2. `mix_cost`: add "driving", the MX-5's real layers with two skids at once. Measure again and write it below. Its
   layer values are written into the example, worked out on tarmac.
3. `features/sfx.md` (what each sound is driven by), `sound-lab.md`, `code-notes/{game,labs}.md`.

### Cost

- Budget: the full lobby, 8 engines and 17 layers, costs about 10 ms per second of audio on the web. Phase 2 sends the
  mixer nothing beyond what that case measured, so it should stay there. Anything over 12 ms has to be explained.
- A layer costs nothing at `amp` 0, once faded. So a grounded car that isn't sliding pays for three layers, not seven:
  that is what `sfx_layer_floor_db` and the `slip_use` gate are for.
- **Sharing noise.** Each layer draws its own random numbers. One block of noise per car, shared by its layers, is
  simple in `LayerVoice::add_to`, since each layer filters it differently. It isn't needed: left and right would then
  carry the same noise and sound narrower. After that, one skid per axle.

Measured in one session, in milliseconds per second of audio: `cargo run --release -p synth --example mix_cost`
natively, `node crates/synth/examples/mix_cost_web.mjs` in headless Chromium. "Before" is phase 1 as committed,
"after" is wind, rolling, skids and stones as committed, before any later change to how a layer makes its grains.

| Playing | Native before | Native after | Web before | Web after |
|---|---|---|---|---|
| nothing | 0.3 | 0.3 | 0.5 | 0.5 |
| 1 engine | 1.2 | 1.2 | 1.8 | 1.8 |
| 1 engine, 8 beeps | 5.3 | 5.3 | 8.4 | 8.4 |
| 8 engines | 7.7 | 7.7 | 11 | 11 |
| 8 engines, 8 beeps | 11.8 | 11.8 | 17.6 | 17.5 |
| 16 three-part shots | 24 | 24 | 43 | 43 |
| 1 engine, 10 layers | 4.2 | 4.2 | 5.3 | 4.7 |
| 8 engines, 17 layers | 12.8 | 12.9 | 17 | 17 |
| 8 engines, 16 shots, 96 layers | 61 | 61 | 92 | 90 |
| driving: 1 engine, rolling, two skids, wind | | 3.0 | | 3.6 |

- Phase 2 costs nothing in the old cases. Driving alone with two skids adds about 1.8 ms to one engine, natively and on
  web. Stones are not counted: at most five 30 ms shots a second.
- The full lobby reads over 12 ms, but so does phase 1's code (native 12.8 now, 8.2 when first measured), so the
  Mac was slower that day, not the mixer.
- **16 shots on web, 21 then 28 ms, was not the code.** The code as it was when 21 was measured (before phase 1's
  review fixes) and as committed give the same figure in the same wrapper: 17.5 and 17.6 in `mix_cost_web.mjs`, 35.7
  and 35.6 in the two throwaway wrappers the old figures came from. Those runs were also 30% higher while the Mac was
  busy, which is the likely source of the 28.

### How the user checks it

F's WAVs first. Then in the game: drive from tarmac to gravel to grass; lock the brakes; pull the handbrake in a
corner; spin the wheels from a standstill; coast at speed to hear the wind; jump; pause in a slide; watch the stage
replay; then the same in snow, with a second player, and with a car passing in a lobby. Levels are tuned in the lab
and copied to `sounds.json`.

## Phase 3: hits, crashes and the car's own noises

**Depends on:** phases 1 and 2 (built).

**Scope:** impacts by strength, position and what was hit; falling trees; the wreck; scraping; landing; bottoming out;
gear shift; handbrake; people knocked down; crashes of lobby cars. Last, recordings for the few the synth fakes badly.

**Left out:** bushes (they stay soft), breaking glass and loose parts, and any sound for a lobby car's gears or landings.

### Where each signal comes from

`Car::after_step` (`crates/physics/src/car.rs`) already works out how hard a crash is: `dv`, the change of speed in that
tick in m/s. It only has to be passed on.

| Signal | Source | Unit and range |
|---|---|---|
| Impact | `dv` and `body_hit`'s `Hit.at` in `after_step`, pushed to a new `Car.impacts` | m/s in one tick; the damage floor is about 0.82, a wall at 50 km/h up to 14 |
| Side | `Hit.at.x` in the car's own space: above 0 is right | m |
| What was hit | the body contact with the largest impulse. A tree if `Trees::hit` knows it, else by `GameWorld::name_of`, see below | |
| Scraping | a body contact this tick, and the car's speed along it: `v + ω × (point − centre)` less the part along the contact normal | m/s |
| Tree falls | `Fell` (`crates/game/src/stage_replay.rs`), made in `Game::after_car` and replayed by `tick_playback`; size is `standing.basis.rows[1][1]` ÷ `level_tree_full_height_m`, as in `Trees::hit` | 0 to 1 |
| Tree lands | `fall_curve::landing_s`: when the drawn fall (`fall_angle`) over `tree_fell_duration_s` (2 s) first lies level, about 1.1 s; the rest only tips it on into the ground | s |
| Speed into the tree | `Car.approach_velocity`, flat | m/s |
| Wreck | where `Game::after_car` starts `systems.wreck_s`; overheating wrecks too, with no impact | |
| Landing | `Vehicle::wheels_in_contact()` rising from 0; hardness is `−approach_velocity · contact_normal` of a touching wheel | m/s |
| Bottoming out | `rest_length − WheelState.suspension_length` passing `rest_length × WheelParams.bump_start` | share of the bump zone: 0 at its start, 1 fully in, below 0 while the spring is out of it |
| Gear shift | `Drivetrain.engine.gear` changing | −1, 0, 1 and up |
| Handbrake | `CarInput::HANDBRAKE` going down in the input the car was ticked with; the constant has to become `pub` | bool |
| Person knocked | `knocks` in `Game::step_spectators` | count |
| Lobby car crash | `Pose.hp` falling quickly | 0 to 1 share of full health |

`name_of` gives `Building`, `Shop`, `ParkedCar`, `LogPile<n>` and `EdgeWall` (`crates/physics/src/statics.rs`),
`Collision` for both trees and fences (`static_world.rs`), and nothing for ground.

- **`dv` is only a crash when the body touched something.** It also rises on landings, kerbs and bushes. Push an
  `Impact` only when `body_hit` returns a `Hit`, inside the `suppress_impact_frames` check (or a reset sounds like a
  crash), and before `register_deceleration`, which ignores invulnerable cars and light knocks.
- Classify contacts **before** `react_to_trees` fells any tree. `Trees::fell` rebuilds the tile's shape, after which the
  same contact names another tree or none.
- A felled tree gives speed back (`plough_restore_velocity`) before `dv` is taken, so `dv` is far too small for the noise.
  The crack therefore comes from `Fell` and approach speed, never from the impact.
- Gravity alone is 0.16 m/s a tick, so a car lying on its roof has a small `dv` every tick. The floor
  `sfx_impact_min_ms` has to stay above that.
- One crash lasts several ticks and the first is not always the hardest. That is what the gap rule below is for.
- Don't use `last_contacts` (`crates/physics/src/contacts.rs`): it builds JSON for traces.
- People become ragdolls with bodies of their own, but those never touch the car (`ragdolls_ignore`), so they need no
  classification.

### What sounds when

| State | What happens |
|---|---|
| Pause, photo mode, menus, finish page | nothing new starts; detectors keep up, so closing the menu releases no backlog. Falling trees stay due while paused and are dropped silently if they land under a menu |
| Rolling out after the finish | hits sound; `step_car` puts the damage back, so no wreck |
| Wreck page, engine dead | hits, scraping and landing still sound |
| Reset to checkpoint, spawn, new run | silent: while `suppress_impact_frames > 0` the detectors only take in the new state. Trees still falling are forgotten in `course_afresh`. The first frame of a replay, and each time it starts over, settles the same way and forgets them too |
| Stage replay | sounds, at the replay camera's distance. `tick_playback` skips `step_car` and `after_car`, so it calls `hear_car` itself. It ticks the car without `Trees`, so a tree that stood sounds as a fence, and the wreck itself has no sound, only its hit |
| Split screen | every player's own, centred on their car. Seats' shots already pass `is_heard_from_a_seat` |
| Lobby car | a crash from `hp` only |
| `sfx_enabled = false`, headless | nothing, and nothing piles up |

### Voices: hits before stones

No mixer change is needed. In `shot::start` (`crates/synth/src/shot.rs`) a new shot takes a free voice, or replaces the
one with the lowest priority, then the quietest, then the oldest, unless every voice outranks it. The `stone` row has no
`priority`, so it is 0; every row below has at least 1. So any hit takes a stone's voice at once, with the usual
2 ms fade, and a stone can never take a hit's. Stones use up to 9 of the 16 voices, and one crash uses at most
three (the car's body, what it hit, a tree or the wreck).

| Priority | Rows |
|---|---|
| 1 | `hit_small`, all `struck_*`, `land`, `bottom_out`, `gear_shift`, `handbrake`, `knock_person`, `tree_land` |
| 2 | `hit_medium`, `tree_crack` |
| 3 | `hit_big`, `wreck` |

### Shared API, pinned

One tick's noises are found in `Game`, queued, and played from `update_engine_audio`, the only place that knows the
camera. The rules are in small files that use only `config` and `synth`, side by side in `crates/game/src/audio/`, so
the sound page compiles the same code by `#[path]`.

```rust
// crates/physics/src/impact.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Struck { Ground, Stone, Wood, Metal, Tree, Fence }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impact { pub at: Vec3, pub dv_ms: f64, pub struck: Struck }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scrape { pub at: Vec3, pub speed_ms: f64, pub struck: Struck }
// new fields of Car, cleared in stop_driving
pub impacts: Vec<Impact>,
pub scrape: Option<Scrape>,

// crates/game/src/audio/noise.rs
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Noise { pub id: &'static str, pub gain_db: f64, pub pan: f32, pub at: Option<[f32; 3]> }

// crates/game/src/audio/impacts.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material { Ground, Stone, Wood, Metal, Tree, Fence }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImpactIn { pub dv_ms: f64, pub side: f32, pub material: Material }
#[derive(Default)]
pub struct Impacts { /* seconds since the last hit, how hard it was */ }
impl Impacts { pub fn step(&mut self, hits: &[ImpactIn], dt_s: f64, cfg: &Config) -> Vec<Noise>; }

// crates/game/src/audio/falls.rs
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Falling { pub size: f64, pub speed_ms: f64, pub at: [f32; 3], pub lands_in_s: f64 }
#[derive(Default)]
pub struct Falls { /* trees on their way down */ }
impl Falls {
    pub fn start(&mut self, tree: Falling, cfg: &Config) -> Noise;
    pub fn step(&mut self, dt_s: f64, cfg: &Config) -> Vec<Noise>;
    pub fn clear(&mut self);
}

// crates/game/src/audio/scrape.rs
pub const SCRAPE: usize = 7;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrapeIn { pub speed_ms: f64, pub side: f32, pub material: Material }
#[derive(Default)]
pub struct Scraping { /* the last contact and its fading level */ }
impl Scraping {
    pub fn step(&mut self, touch: Option<ScrapeIn>, dt_s: f64, cfg: &Config);
    pub fn layer(&self, volume_db: f64, cfg: &Config) -> LayerFrame;
    pub fn clear(&mut self);
}

// crates/game/src/audio/car_noises.rs
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarNow { pub wheels_down: usize, pub fall_ms: f64, pub into_stop: [f64; 4], pub right: [bool; 4], pub gear: i32, pub handbrake: bool }
#[derive(Default)]
pub struct CarNoises { /* the last CarNow, seconds in the air and since each noise */ }
impl CarNoises {
    pub fn settle(&mut self, now: &CarNow);
    pub fn step(&mut self, now: &CarNow, dt_s: f64, cfg: &Config) -> Vec<Noise>;
}

// crates/game/src/audio/lobby_hits.rs
#[derive(Default)]
pub struct LobbyHits { /* recent health */ }
impl LobbyHits { pub fn step(&mut self, hp: f64, now_s: f64, cfg: &Config) -> Option<Noise>; }

// crates/game/src/audio/car_feed.rs (not for the lab: it reads the car)
impl Game {
    pub(crate) fn hear_car(&mut self, input: &TickInput);
    pub(crate) fn hear_tree(&mut self, fell: &Fell);
}

// crates/game/src/audio/mod.rs
impl Audio {
    pub fn note(&mut self, noise: Noise);
    pub fn waiting(&self) -> usize; // noises queued, for tests
}
```

- `Struck::from_body_name`: `Building`, `Shop`, `EdgeWall` are `Stone`; `LogPile<n>` is `Wood`; `ParkedCar` is `Metal`;
  `Collision` that isn't a tree is `Fence`; no name is `Ground`. `car_feed.rs` turns it into `Material`, because
  the lab has no physics.
- `side` is `at.x` ÷ the car's half width, held to −1 to 1; pan is `side × sfx_side_pan`.
- `hear_car` runs at the end of `step_car` and of `tick_playback`, once per tick: several ticks can fall in one
  frame, and an edge must not be lost between them. It always empties `Car.impacts`, headless or not.
- `hear_tree` is called once a tick, with the largest tree felled (`car_feed::largest`), so `Falls::start` always gets
  one tree.
- `note` queues, and does nothing when headless, with `sfx_enabled` off, or for a `gain_db` that isn't finite. `Falls::start`
  has to return a `Noise`, so until C is built its stub returns `tree_crack` at minus infinity dB. `update_engine_audio` empties the queue: nothing plays if `menu_up` or
  too far, else `play(id, gain_db + distance, pan)`. With `at` set, distance is from the camera to that place, and pan is
  its direction along the car's right. The scrape layer is written over slot 7 of what `driving::layers` returned.

### Formulas

- **Impact.** Under `sfx_impact_min_ms`: nothing. Gain is `−20 × (1 − √(dv ÷ sfx_impact_full_ms))` dB, at most 0. The
  car's body sounds as `hit_small`, `hit_medium` from `sfx_impact_medium_ms`, or `hit_big` from `sfx_impact_big_ms`;
  what it struck sounds with it, at the same gain. Two rows per hit instead of a row for every pair keeps
  tuning to nine rows. Within `sfx_impact_gap_s` of a hit, only one at least twice as hard sounds.
- **Tree.** `tree_crack` at `sfx_tree_quietest_db × (1 − √(size × min(1, speed ÷ sfx_tree_full_ms)))` dB; `tree_land` at
  `sfx_tree_quietest_db × (1 − size)` dB from where it stood. Several trees in one tick: only the largest cracks and lands.
- **Scrape.** Level is `min(1, speed ÷ sfx_scrape_full_ms)`, nothing under 0.5 m/s. It rises at once and fades over
  `sfx_scrape_hold_s`, since contacts flicker from tick to tick. `scrape_hard` for stone and metal, else `scrape_soft`.
- **Landing.** After at least `sfx_land_air_s` with no wheel down, `−18 × (1 − √(fall ÷ sfx_land_full_ms))` dB;
  under 0.8 m/s nothing.
- **Bottoming out.** On passing into the stop, per wheel, gain by how deep it gets in that tick; armed again only once
  the spring is 5% of its travel back out, which is an `into_stop` of about −0.17 with `bump_start` at 0.7. At most one each `sfx_bottom_gap_s`.
- **Gear shift** at most every 0.1 s, **handbrake** on the press only. Both centred at 0 dB: the row sets the level.
- **Lobby car.** `hp` isn't interpolated, so each pose shows its drop as one step. Compare with the highest value of
  the last `sfx_lobby_compare_s`; a fall of `sfx_lobby_min_fall` or more is a hit at once, and the comparison starts
  afresh. Within `sfx_impact_gap_s` of a hit, only a fall at least twice as big sounds. `hit_small`, `hit_medium` from
  `sfx_lobby_medium_fall`, `hit_big` from `sfx_lobby_big_fall`, `wreck` on reaching 0. Gain is
  `−20 × (1 − √(fall ÷ sfx_lobby_big_fall))` dB, at most 0. Rising health is never a sound.

### First levels

Applying what the user said about phase 2: nothing crunchy or chopped, so every attack is 1.5 ms or more and every release
12 ms or more; no hummable pitch, so noise only, with `noise_q` under 1.6, and bands that slide down instead of
ringing; every repeated hit has a `vary`. Each big sound has a low part for weight and a part between 500 and 1500 Hz,
which is what gets through the engine. All of it is in `sounds.json`; no code may hold a frequency, a decay or a gain
that belongs to one sound.

Parts are `delay ms / length ms / attack ms / decay / release ms / noise Hz → end Hz / q / amp`; where there is an end Hz,
`slide_s` is the part's length.

| Row | gain | vary | Parts |
|---|---|---|---|
| `hit_small` | 5 | 0.12 | 0/90/2/45/20/320→200/1.0/1 · 0/50/1.5/80/15/900/0.8/0.4 |
| `hit_medium` | 3.2 | 0.1 | 0/180/2.5/24/40/220→120/0.9/1.2 · 0/120/2/38/30/700→450/0.8/0.7 |
| `hit_big` | 1.5 | 0.08 | 0/420/3/10/120/150→70/0.8/1.5 · 0/300/3/15/80/600→300/0.7/1 · 60/350/15/12/120/1100→600/0.6/0.35 |
| `struck_ground` | 2.2 | 0.15 | 0/140/4/30/40/260→160/0.8/1 |
| `struck_stone` | 1.25 | 0.12 | 0/80/1.5/55/20/1200→800/0.8/0.8 · 20/160/8/25/50/500/0.7/0.5 |
| `struck_wood` | 2.25 | 0.15 | 0/90/2/48/20/480→380/1.5/1 · 25/70/3/60/20/760/1.4/0.5 |
| `struck_metal` | 0.9 | 0.15 | 0/160/2/28/40/1400→900/0.9/0.7 · 15/200/6/20/60/650→420/1.1/0.8 |
| `struck_tree` | 2.2 | 0.12 | 0/120/2/36/30/360→260/1.4/1.2 · 0/60/2/70/15/950/0.9/0.4 |
| `struck_fence` | 1.8 | 0.2 | 0/50/1.5/75/15/850/1.2/0.8 · 35/60/2/65/15/620/1.2/0.6 · 80/70/2/60/20/980/1.1/0.4 |
| `tree_crack` | 2 | 0.12 | 0/70/1.5/60/20/900→600/1.2/1 · 45/90/2/45/25/650→450/1.3/0.9 · 120/300/20/12/100/500→300/0.8/0.5 |
| `tree_land` | 2 | 0.1 | 0/350/8/11/120/140→80/0.8/1.4 · 0/600/30/6/250/1500→900/0.5/0.3 |
| `wreck` | 1.6 | 0.05 | 0/600/3/7/200/130→60/0.8/1.5 · 80/500/10/9/150/700→350/0.7/0.9 · 250/900/60/4/400/1300→500/0.5/0.35 |
| `land` | 2.9 | 0.1 | 0/160/4/26/50/200→110/0.9/1.3 · 0/90/3/45/30/650→450/0.8/0.4 |
| `bottom_out` | 2.7 | 0.12 | 0/80/2/50/20/280→190/1.2/1.1 · 0/40/1.5/90/12/800/0.9/0.4 |
| `gear_shift` | 1.3 | 0.06 | 0/30/1.5/130/12/700/1.3/0.8 · 35/45/2/90/15/420/1.3/1 |
| `handbrake` | 1.2 | 0.08 | 0/25/1.5/150/12/1100/1.2/0.6 · 30/25/1.5/150/12/1000/1.2/0.6 · 60/50/2/85/15/480/1.2/0.9 |
| `knock_person` | 2 | 0.15 | 0/110/5/38/35/230→150/0.9/1.1 |

| Layer row | amp | hz | q | grain hz | grain attack / release ms | peaks |
|---|---|---|---|---|---|---|
| `scrape_hard` | 0.3 | 700 | 0.6 | 350 | 15 / 60 | 420 Hz 5 dB q 0.8 · 1500 Hz 4 dB q 0.7 |
| `scrape_soft` | 0.42 | 420 | 0.7 | 180 | 25 / 90 | 300 Hz 4 dB q 0.7 · 900 Hz 2 dB q 0.7 |

| `config/game.toml` key | Value | |
|---|---|---|
| `sfx_impact_min_ms` | 0.4 | lightest knock heard |
| `sfx_impact_medium_ms`, `sfx_impact_big_ms` | 2, 6 | |
| `sfx_impact_full_ms` | 12 | loudest |
| `sfx_impact_gap_s` | 0.12 | |
| `sfx_scrape_full_ms`, `sfx_scrape_hold_s` | 15, 0.12 | |
| `sfx_land_air_s`, `sfx_land_full_ms` | 0.2, 6 | |
| `sfx_bottom_gap_s` | 0.25 | |
| `sfx_tree_quietest_db`, `sfx_tree_full_ms` | −14, 20 | a tree's quietest level, and the speed for its loudest crack |

A set these by measuring each row's loudest 60 ms (A-weighted) against the average of six engines at full throttle with
the Engine slider at its default of 70%. The formulas then turn most hits down: `hit_small` and `hit_medium` have high gains because
they only play below `sfx_impact_big_ms`. Task G checks them as played. Aim for: a big
crash level with that engine at full throttle, small hits, landings and bottoming out 6 to 10 dB below, gear shift and handbrake about
12 dB below, scraping level with the skids.

G raised `hit_small`, `hit_medium`, `bottom_out`, `gear_shift` and `handbrake`. As played now, in dB against that engine:

| Sound | Level |
|---|---|
| hit losing 0.5 / 1.9 / 4 / 9 / 12 m/s, on stone | −15 / −11 / −7 / −2 / +1 |
| landing at 1 / 3 / 6 m/s | −13 / −8 / −3 |
| bottoming out at 10 / 50 / 100% depth | −15 / −10 / −7 |
| gear shift, handbrake | −12, −12 |
| tree cracks, small to full size | −12 to −2 |
| tree lands, small to full size | −11 to −1 |
| wreck, person knocked down | +1, −10 |
| scraping at 15 m/s, stone / wood (average) | −6 / −8 |
| skids for comparison: tarmac / gravel / snow (average) | −7 / −8 / −2 |

In a full gravel slide with stones and wind, a big crash or wreck stands clear of everything. A medium hit is about level with the rest, and
light hits, gentle landings and bottoming out are mostly covered. The limiter never worked in any scene, even with Master at full.

### Cost

Milliseconds of work per second of audio, from `mix_cost`, measured as in phase 2 but on a quieter machine, so
compare within this table only. The mixer didn't change; only what is playing did.

| Playing | Native | Web |
|---|---|---|
| driving, before phase 3 | 1.8 | 2.2 |
| driving through a big crash: a scrape and three three-part shots | 4.7 | 5.2 |
| 8 engines, 17 layers | 8.0 | 10.2 |
| 16 three-part shots | 16.3 | 28.6 |

A crash stays well under the 12 ms limit and lasts under a second.

### On the sound page

`/sound` lists every row of `sounds.json`, with a slider for each field, a play button and a copy button, so each new
row is there as soon as A adds it, and can be tuned before the game plays it. `./web_start.sh` rebuilds the page when the file
is saved. What the page can't do by itself is play a hit as the game puts it together; that is G's "Crash" panel.

### Tasks

A first, alone. Then B, C, D, E and F in parallel: each owns its own files, and none edits what A owns. Then G. H waits
for the user. Subagents don't run tests; the parent does.

`sounds.json` is being edited live by the user. Only A and H add rows: re-read the file just before, append at the end,
reformat nothing, change no existing row. If it has uncommitted changes that aren't yours, stage only your own added
lines, with a patch through `git apply --cached`.

**A. Signals, queue and rows.** *Opus. Depends on nothing.*
Owns `crates/physics/src/{impact,car,world,lib}.rs`, `crates/physics/tests/car_behaviour.rs`,
`crates/game/src/audio/{mod,noise,car_feed}.rs`, `crates/game/src/{tick,stage_replay}.rs`,
`crates/game/src/world_systems/mod.rs`, `crates/labs/src/lib.rs`, `config/catalogue/sounds.json`, `config/game.toml`,
`crates/game/tests/audio_car.rs` (new).

1. Land every signature above. The five rule files start as stubs that return nothing, already called from
   `hear_car`, `hear_tree` and `update_engine_audio`, and included in the lab.
2. `after_step` fills `Car.impacts` and `Car.scrape`. `stop_driving` lists every field of `Car`, so the compiler asks for
   the new ones there. `scrape` is `None` in any tick without body contact or while impacts are suppressed. Neither goes
   into `snapshot`, so recorded traces don't change.
3. `hear_car`, `hear_tree`, `note` and the queue. The wreck and `knock_person` need no rule file, so A plays them
   directly: `after_car` and `step_spectators` call `note`, one person sound a tick however many fall.
4. All rows and keys from "First levels".

*Accepted when* a car driven into a wall leaves an `Impact` with the right side and material, the wreck is heard, and all new
rows play on `/sound`.
*Tests:* a hit on the left has `at.x < 0`; each named body gives its `Struck`; a felled tree is still `Tree`; a reset
and a landing on the wheels leave no impact; a knock below the damage floor does, and so does one on an invulnerable car;
sliding along a wall gives a `Scrape` of about the car's speed and resting against it about 0; a noise under a menu is dropped
and not played later; a headless game queues nothing; the replay reaches `hear_car`; a wreck sounds once, and never after the finish.

**B. Impacts.** *Sonnet. Depends on A.* Owns `crates/game/src/audio/impacts.rs`, `crates/game/tests/audio_impacts.rs`.
Reads `ImpactIn`. Edge cases: several hits in one tick (take the hardest), `dv` that isn't finite, a car resting on its
roof.
*Accepted when* the same wall is heard as light, medium and heavy at three speeds, on the side it was hit.
*Tests:* harder is louder; a left hit pans left; each material plays its row; two equal hits inside the gap make one
sound; one twice as hard inside the gap is heard; under the floor is silent; a steady small `dv` every tick is silent.

**C. Falling trees.** *Sonnet. Depends on A.* Owns `crates/game/src/audio/falls.rs`, `crates/game/tests/audio_falls.rs`.
Reads `Falling`. Edge cases: a second tree felled while the first is falling, a run restarted mid-fall, leaving the
place before it lands.
Also owns `crates/game/src/stage_replay.rs`: `stop_stage_replay` has to clear `audio.falls`, or a tree felled in the replay
lands after it is closed.
*Accepted when* a felled tree cracks at the car and thuds from where it stood as the drawn tree reaches the ground, in the replay too.
*Tests:* it lands once, after its time and not before; a faster hit and a larger tree are louder; a second tree felled while the first
falls lands too; `clear` forgets trees on the way down; no time passing lands nothing.

**D. Scraping.** *Sonnet. Depends on A.* Owns `crates/game/src/audio/scrape.rs`, `crates/game/tests/audio_scrape.rs`.
Reads `ScrapeIn`; reuses `driving::heard` for distance, the floor and `sfx_enabled`. Edge cases: contact that comes and
goes every other tick, turning from wall to grass, stopping against the wall.
*Accepted when* sliding along a wall is one steady rasp that fades when the car leaves it.
*Tests:* faster is louder; flickering contact holds the level; it reaches silence after the hold; standing still is
silent; hard and soft surfaces pick their rows; it pans to its side; `clear` silences it at once.

**E. The car's own noises.** *Sonnet. Depends on A.* Owns `crates/game/src/audio/car_noises.rs`,
`crates/game/tests/audio_car_noises.rs`. Reads `CarNow`. Edge cases: washboard road (no landing), wheels touching one
after another, a car at rest on a bent spring, reverse to first at a standstill, a shift while another is still inside
its gap, the handbrake held through a menu.
After `settle`, ignore landings until the first touchdown: a reset drops the car from 1 m, and some would thud.
Also owns `crates/game/src/tick.rs`: at the finish `step_car` drives the car with a made-up input that holds the handbrake
(`stopping`), and that mustn't click.
*Accepted when* a jump gives one landing and a hard one a bottoming thud too, and each shift and handbrake pull clicks once.
*Tests:* one landing per jump, louder from higher; a hop shorter than the limit is silent; one sound per trip into the
stop, none while it stays there; one per gear change, none for the same gear; the handbrake sounds on the press and not
while held; after `settle` with a new gear or in the air, nothing sounds.

**F. Lobby car crashes.** *Sonnet. Depends on A.* Owns `crates/game/src/audio/lobby_hits.rs`, `crates/app/src/link.rs`,
`crates/game/tests/audio_lobby_hits.rs`. `RemoteCar` keeps a `LobbyHits`; `EngineMix::frame` plays its noise through the host's
`Audio::play` after the loop (the host is borrowed until then, and its commands are taken later in `Sound::frame`), at
that car's `volume_db` and with the pan `lobby_tyres` works out, which moves into a function both use. Nothing plays
unless `someone_playing`. Edge cases: a car seen for the first time, already damaged; a new run filling health up; a
driver changing car; slow loss from overheating.
First make `a_lobby_car_sends_only_rolling_and_fades_with_distance_until_silent` (`link.rs`) independent of the tuned rows: a
louder `roll_gravel` keeps the layer just above the floor at 5 km. That is inaudible, about 70 dB below the engine, so only
the test is wrong.
*Accepted when* a lobby car that hits something is heard from its side, quieter further away.
*Tests:* a sudden drop sounds once, even spread over several frames; a slow loss and a rise don't; the first value
doesn't; a bigger drop picks a bigger row; reaching 0 is a wreck; under every player's menu nothing plays.

**G. WAV scenes, crash panel, levels, cost, docs.** **Done.** *Opus. Depends on B to F.*
Owns `crates/app/examples/drive_wav.rs`, `crates/labs/src/sound.rs`, `tools/sound_lab.html`, `crates/labs/tests/sound.rs`,
`crates/synth/examples/mix_cost.rs`, `features/{sfx,sound-lab,debug-tools}.md`, `features/code-notes/{physics,game,labs}.md`.

1. `drive_wav` gets the scenes `wall_hits` (three speeds), `wall_slide`, `tree_fall`, `drop` (landing and bottoming out) and
   `gears_and_handbrake`, and the groups `impacts`, `scrape` and `car`. `group_of_shot` knows only the stone row and
   `group_of_layer` has nothing for slot 7. The scenes are built from synthetic statics, as `ramp_at` is.
2. Measure each group against the engine at 70% and correct the gains in "First levels". Hand changed gains to the
   user as a list if they have touched those rows by then, and don't overwrite them.
3. The page's "Crash" panel: strength, side, material and a Hit button through the shared `Impacts`; a scrape held at a speed
   through `Scraping`; buttons for the other rows; and level sliders like the driving ones. It can run over the
   driving mix, so hits are judged with stones and engine playing. JavaScript is UI only.
4. Add a `mix_cost` case of driving with a big crash and measure as phase 2 did. A crash is at most three shots of three
   parts for under a second, less than the "16 three-part shots" case; anything over 12 ms has to be explained.

*Accepted when* each scene's sound can be found in its WAV above the engine, a full set of stones never swallows a hit, and
the panel sounds like the game.
*Tests:* with 16 voices full of priority 0 shots, a priority 1 shot is heard (in `crates/synth`, synthetic shots); the
panel plays the same rows as `Impacts` for the same hit.

**H. Recordings.** *Opus. Depends on G, and on the user's answer below.*
Owns `crates/synth/src/{mix,shot}.rs`, `crates/app/src/link.rs`, `crates/game/src/audio/{mod,sounds}.rs`, `assets.json`,
`features/sound-licences.md` (new). For `hit_big`, `wreck`, `tree_crack` and `tree_land` only.

1. `Command::Clip { id, gain, pan, priority }`, played by the shot voices so stealing and pan are shared.
   Files load through `decode_ogg` and `Command::Track`, with ids after the music's (24 used of `TRACKS = 64`), and
   `is_heard_from_a_seat` lets `Clip` through.
2. A row names its takes in `sounds.json`; one is picked at random, never the same twice running. While a file
   is missing or still loading, the row's synth parts play.
3. Two or three takes each, mono, a few seconds: web players download them. CC0 where possible, nothing that forbids commercial
   use. `sound-licences.md` lists source, author, licence and link.

*Accepted when* the user prefers each recording to the synth row it replaces; one that they don't is left out.
*Tests:* a missing clip falls back to the synth; a clip obeys priority, pan and gain; it ends on time; seats' clips pass.

### Choices for the user

Decided: synth only for now, no recordings; automatic shifts click too, quietly; a person knocked down makes a dull
thud, no voice.

1. **Recordings now, or after hearing the synth versions?** They are agreed for big crashes, wrecks and trees, but they add
   downloads and licences. *Recommended:* after G, and only where the synth disappoints.
2. **Should an automatic gearbox click too?** *Recommended:* yes, the same quiet sound; the row's gain turns it off for both.
3. **Should knocking a person down make a sound?** *Recommended:* yes, a soft dull thud and no voice.

### How the user checks it

G's WAVs first. Then in the game: hit a building, a log pile, a parked car, a fence and a tree that falls, slowly and
fast, on each side; slide along a wall; jump; shift by hand and pull the handbrake; wreck the car; do some of it on
gravel at speed, where stones are busiest; watch the replay; then with a second player and in a lobby.

## Phase 4: results, warnings and atmosphere

**Depends on:** phase 1; crowds and birds need phase 3's task H; steam, rain and forest need phase 2's layers.

| Sound | Signal |
|---|---|
| Fitting a part | `Game::run_pick` succeeding; the garage's fit action |
| Money or PI counting | the counting display, if it has one: a tick per step, limited |
| Lobby join, leave, ready | the lobby's player list and ready flags changing between frames |
| Reset | `Game::reset_to_road` |
| Wrong way | `Game::wrong_way()` becoming `Some` |
| Penalty | `Run.penalty_s` rising |
| Finish, won, lost | `Game::end_stage` (`hear_phase`), `run_finish_stats` |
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

**Defaults** told to the user, not yet explicitly agreed: everything except spectators and birds; race messages and
warnings first, then weather; warnings sound once until they clear; counting ticks quiet and limited.

### Traced in the code

- `Audio::note` drops what is queued while `menu_up`. Finish, won and lost open a page in the same tick, so they play at once.
- **Split screen:** each local player has a `Game` whose own `tick` calls `tick_run`. The player's own events use `play`;
  events that mean the same to all use `play_shared`.
- **Endings:** the player's own finish or failure sounds in `after_stage` (`run/game/stage_end.rs`), before `report_to_lobby`, which leaves the pay to the group's result.
  The group's result arrives later in `group_decided`, which can call `settled`, so `settled` makes no sound.
- **Garage:** `fit_engine`, `buy_part` and `toggle_part` in `run/garage.rs` return whether they succeeded; sound only on true.
- **Counting:** `Results::purse_at` runs on page time, `Shell.painted_t` in `crates/app/src/shell.rs`. `hud_paint.rs` already works
  out `purse_at` there, so ticks are detected in the shell. `results::paint` stays free of audio.
- **Join and leave:** `lobby_joined` and `lobby_left` are called from `crates/app/src/multiplayer.rs` for each connected peer.
- **Ready and peers:** `Msg::Ready` goes to the host and is not passed on, so only the host hears `lobby_ready`. A guest hears of
  every peer through `Msg::Members`, so it hears joins and leaves.

### Tasks

1. **Groundwork** (built). Rows in `sounds.json`, the `config/game.toml` keys and `audio/alerts.rs`.
2. **Race messages** (built). Wrong way, penalty, reset, finish, won, lost. Depends on 1.
3. **Warnings** (built). Low health, overheating. Depends on 1.
4. **Weather** (built). Rain, storm, sandstorm in layer 9, host only, faded by `weather_fade`. Depends on 1.
5. **Menus** (built). Fitting a part, counting ticks, lobby join, leave, ready (ready on the host only). Depends on 1.
6. **Rattle and steam** (built; layer 8).
7. **Forest** (built; layer 10, host only, quieter with speed).
8. **Cockpit muffling** (built). One low-pass over engine, layers and the world's shots, after 4, 6 and 7.
9. **Levels, sound page, `mix_cost`, docs** (built).

**Cost**, native, 2026-12-26, on a busy Mac, in ms per second of audio: 1 engine and its 12 layers 4.4, 8 engines and 19 layers 13.0,
driving 2.8, driving from the cockpit 3.0. `mix_cost` now fills all 12 of a car's layers; it used 10 before.

Left out: spectators and birds.

**Tests first:** each warning sounds once per crossing; weather and forest come from the host only; a crowd is silent
out of range; muffling leaves the SFX shots of the menu untouched.

**By ear:** play one full rally with nothing else on, then one in rain, one in a lobby, and one in the cockpit camera.
Listen for anything tiring after ten minutes, and turn that down first.

## Risks

- **Web cost.** Audio shares one worker loop with a 43 ms cushion. If phase 2's layers use it up, the sound
  crackles. Compare with the baseline after each phase; phase 2's "Cost" says what to cut first.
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
