# Engine Audio

Procedurally synthesised engine sound, no samples, driven by the live engine's rpm,
throttle, shift, fuel cut, boost and nitrous state.

## Components

- **`crates/synth/src/lib.rs`**: pure DSP. `SynthConfig` (the voice's settings),
  `Inputs` (one frame of engine state), `Synth::new(&SynthConfig, mix_rate)` and
  `Synth::fill(buffer, n_frames, &Inputs)`, `attenuation_db`.
- **`crates/game/src/audio/engine_feed.rs`** (`local_frame`, `remote_frame`): the game side.
  `synth_config(&Config)` (in `synth_config.rs`, which the sound lab also compiles in) builds a `SynthConfig` from the fitted config;
  `local_frame(engine, cfg, wheel_speed, dist_sq)` turns the engine
  state into an `EngineFrame` (the `Inputs` plus a volume and a silent flag) and one-shot
  `Cue`s. `Game::update_engine_audio(camera)` calls it with the camera distance and the
  driven-wheel speed (`Drivetrain::driveline_omega() × wheel_radius`), reading
  `Game::fitted`.
- **`crates/app/src/link.rs`** (`Sound::frame`, `EngineMix`): every frame collects up to
  `synth::mix::ENGINES` (8, the lobby player cap) engine voices: voice 0 is the host game,
  one voice per local split-screen seat game. Each local game gets its own
  `Command::Engine { voice, synth }`, is updated with its own
  camera (host attenuated, seats with no distance so every local car plays at normal
  volume, except while a seat spectates: then its parked car fades with distance from its camera), and its frame is silent only while that game's menu is open. Network peers in
  the host game's remote tracks get one voice each from their `Pose` (`rpm`, `throttle`,
  `speed`, `nitrous`) with a synth config from that car's catalogue engine (`Game::engine_config_for_model`), or from the
  engine of the car named in `Pose.engine_from` when the peer has swapped engines,
  and attenuation against the nearest of the local games' cameras
  (`engine_feed::remote_frame`); local seats' own ghost poses are skipped so a car is
  never counted twice. Cues are sent as `Command::Cue { voice, cue }`. The array of frames
  (unused slots silent) is published as one slot write. `EngineMix::slot_voices` remembers the
  `SynthConfig` each slot last got and sends a new one only when it differs: after a car,
  engine or part change, or when a slot passes to another player. A network peer keeps its slot
  while others join and leave (`EngineMix::slot_for`) and moves only when a local player needs it.
- **`crates/synth/src/mix.rs`**: the audio thread. The engine frames, and the layers beside them, reach it through a
  seqlock (`Slot`, written only by the single `SlotWriter`): the reader gets all slots or
  nothing and never waits. Cues and other commands come through the SPSC `ring`.
  `Mixer::render` (the only thing the device callback calls) renders every voice with its
  own `Synth` at the frame's `volume_db` on the Engine bus and sums them, then layers, shots (beeps included) and
  music. A limiter (`crates/synth/src/limiter.rs`) turns the mix down only where it would pass ±1, and leaves it untouched below that. The final output stage clamps each sample to ±1 and turns NaN into silence, so a bad bus level cannot reach the device (`a_nan_bus_level_never_reaches_the_device_as_nan`). Nothing in the mixer blocks or locks. A voice's pending cues are taken on every block, silent or not, so a blow-off raised while the engine is silent is dropped rather than firing when it comes back (`a_cue_raised_while_the_engine_is_silent_is_dropped_not_held`).
- The mix rate is that of the output device the game started on (`platform::audio::open`; a later device is resampled to; `Synth::new` gets
  `AudioHandle::rate`).

**Tests:** `#[cfg(test)]` in `crates/synth/src/lib.rs` (firing phases, determinism, output
within the rails, the same bass, pops and noise on a faster device, the noise table,
fuel-cut duck, blow-off, silent nitrous,
`attenuation_db`) and `crates/synth/src/mix.rs`
(`engine_is_silent_until_a_synth_and_a_live_frame_arrive`, `two_voices_render_as_the_sum_of_each_engine`,
`a_cue_fires_on_only_its_own_voice`, `the_last_voice_slot_renders`, and the seqlock, ring and music cases); `crates/game/tests/audio.rs`
(`engine_cues_fire_once_and_their_flags_are_consumed`, `nitrous_cues_fire_once_when_several_frames_are_drawn_between_ticks`,
`a_killed_or_distant_engine_is_silent`, `the_synth_config_builds_from_the_game_config`,
`a_remote_car_is_loud_near_any_screen_camera_and_silent_when_far_or_stopped`,
`a_car_model_gives_its_catalogue_engine_for_remote_audio`); `crates/app/src/link.rs` tests
(`every_lobby_member_can_have_an_engine_voice`,
`a_full_mixed_lobby_gives_each_player_a_voice`,
`every_local_game_gets_its_own_voice_at_normal_volume`,
`a_car_gets_a_new_voice_when_its_engine_changes_and_only_then`,
`a_peer_keeps_its_voice_when_the_players_before_it_change`,
`a_seat_keeps_sounding_while_the_host_menu_is_open`,
`a_seats_parked_car_is_left_behind_while_it_watches_a_distant_player`,
`a_remote_peer_gets_a_voice_from_its_pose_and_a_local_ghost_does_not`).

## Synthesis model (`Synth::fill`)

One crank phase (0..1 over a 720° four-stroke cycle) plus a firing pulse per cylinder.
Per sample:

1. one-pole smooth rpm and throttle (`engine_smoothing_rate`); a shift cut targets zero
   throttle,
2. advance the crank phase (and a second one at half rate, see *Low octave*),
3. read the voice from the wavetable bank (`read_voice`),
4. scale it by the per-engine volume (`engine_volume_db`) and the fuel-cut duck,
5. add the noise floor (`engine_noise_level`, louder with throttle, not scaled by
   `engine_volume_db`), the limiter crackle and the forced-induction and nitrous layers,
6. apply the envelope (`lerp(engine_idle_gain, 1, throttle)`, ×0.8 during a shift),
   DC-block, soft-clip, add the gear whine, apply `engine_master_volume_db`, clamp to ±1.

The voice: each firing emits a decaying pulse
(`exp(-18·d)`) of harmonics weighted by `weights`, which `harmonic_weights(load, harmonics)`
gives as `(0.6 + 0.4·load)^h / h` for `engine_harmonics` harmonics.
`voice_bank` bakes it in `Synth::new` over one crank cycle into `VOICE_LOAD_TABLES` tables (one
per load level), working out each pulse's sines once for all of them because only the weights
depend on load: a car change or a player leaving a lobby builds synths mid-frame. It is read back per sample with interpolation in phase and load, so the per-sample
cost does not grow with cylinder count.

The firing phases come from `SynthConfig::firing_phases`: the fitted config's
`engine_firing_angles` / 720 (written by `Catalogue::apply_engine` from the engine's
`layout` and `config/catalogue/tables.json` `firing`), or evenly spaced cylinders when
there are no angles. Uneven tables (the V layouts) give the lumpy V-engine burble.

## Low octave

A second crank phase advances at half the rate, one octave down, and is crossfaded in by
`engine_low_octave_mix` (0 = normal voice only). At 0 the low phase is not read. It is an
engine property: `low_octave_mix` in `config/catalogue/engines.json`, copied by
`apply_engine`.

## Soft clipper

`Synth::soft_clip`: `sin((π/2)·clamp(x·drive, -1, 1)) · post_gain`, clamped to ±1. The
inner clamp keeps the argument on the quarter-wave where `sin` is monotonic, so peaks
round toward the rails. `engine_soft_clip_drive` (the pre-amp) is global;
`engine_soft_clip_post_gain` is an engine property (`soft_clip_post_gain`).
`engine_master_volume_db` scales the final mix after the clipper (every layer at once) and
is global.

**DC blocker.** The firing-pulse voice is strongly positive (each firing is a one-sided
decaying bump), so fed straight into the clipper it would pin to the +1 rail and collapse
into silent DC. A one-pole DC blocker (`DC_BLOCK_R_AT_48K`) centres the combined signal before the
clipper: `y = x - x_prev + R·y_prev`. `per_sample_at_rate` converts `R` and the limiter
crackle's decay, both given at 48 kHz, to the device's rate, so a 96 or 192 kHz device
keeps the same bass and the same pops (`a_faster_device_keeps_the_bass_of_an_idling_engine`).

## Rev limiter and misfires

The audio follows the sim's bouncing limiter (`Engine::update_limiter`) rather than faking
a stutter. `engine.fuel_cut` is the limiter or a damage misfire ([damage.md](damage.md));
`engine.limiting` is the limiter alone.

- On any fuel cut the voice is ducked toward `engine_limiter_cut_level` on its own fast
  envelope (`CUT_SMOOTH_RATE`), so each bounce edge stays crisp however slowly a car tracks
  rpm.
- On each limiter onset a short decaying noise burst (`engine_limiter_crackle`,
  `CRACKLE_DECAY_AT_48K`) stands in for overrun pops. A misfire ducks but does not crackle.

## Per-engine voicing

Each catalogue engine (`config/catalogue/engines.json`) carries `volume_db`, `noise_db`
(converted to the linear `engine_noise_level`), `low_octave_mix` and
`soft_clip_post_gain`; `Catalogue::apply_engine` writes them onto the config. The voice
level and the noise level are therefore set separately per engine; only the clipper's drive
is shared.

## Proximity attenuation

`attenuation_db(dist_sq, engine_audio_ref_distance_m, engine_audio_max_attenuation_db)`:
0 dB inside the reference radius, beyond it `10·log10(ref²/d²)` (amplitude `ref/d`, −6 dB
per doubling), floored. It takes the squared camera-to-car distance, so no square root.
The sound is not positional: only loudness changes.

## Silence

`local_frame` returns a silent frame (and still consumes the latched cue flags) when
the engine is killed or the attenuation sits at its floor; `Sound::frame` marks it silent
while a menu is open; and `Audio::update` mutes the Engine bus while the loading page is up
(`Context::loading`) or the Engine volume slider is at 0. The slider sets the Engine bus, which the
mixer multiplies into each voice's volume. The mixer moves each voice to a new volume over
`FADE_FRAMES` (`Fader`), so an engine that falls silent (pause menu, stall) or comes back does not click
(`an_engine_fades_out_and_back_in_instead_of_clicking`). Once a silent voice has faded out, `fill` is skipped.

## Noise table

Every noise layer (floor, crackle, whistle, blow-off, anti-lag, nitrous) reads one
`NOISE_TABLE_SIZE` white-noise table built at `Synth::new` from a fixed seed, through its
own rolling index with a distinct start and stride, so the layers stay decorrelated. Layers
whose envelope is zero are skipped.

The indices step at the device's rate up to `MAX_NOISE_RATE_HZ` (48 kHz); a faster device
holds each value for several samples. Stepping on every sample there would spread the noise
over frequencies nobody hears, leaving it 3 dB quieter at 96 kHz and 6 dB at 192 kHz
(`every_noise_layer_is_as_loud_on_a_faster_device`).

## Forced induction

Four layers, each off at zero gain ([forced-induction.md](forced-induction.md) has the
sim):

- **Spool whistle.** Band-pass-filtered noise (a state-variable filter whose centre sweeps
  `engine_turbo_whistle_freq_min` → `_max` with `turbo_spin` = `omega_turbo /
  turbo_omega_ref`, resonance `engine_turbo_whistle_q`), blended with low-passed air rush
  (`engine_turbo_air_mix`, `TURBO_AIR_LP_HZ`). Level tracks `boost` ×
  `engine_turbo_whistle_gain`; runs only while boosted. Filter coefficients are computed
  once per `fill`.
- **Blow-off burst.** A decaying noise burst on the `bov` cue, scaled by
  `engine_turbo_bov_gain` × boost at the lift, decay `engine_turbo_bov_decay_ms`, with an
  optional flutter (`engine_turbo_bov_flutter_amount`, `_hz`). Throttle back on (not mid
  shift) kills the tail. The sim latches `engine.bov_event`; `local_frame` consumes
  it and sends `Cue::BlowOff`, so each blow-off fires exactly once although the engine
  steps several times per tick.
- **Anti-lag bangs.** Its own decaying burst (`engine_turbo_antilag_bang_gain`,
  `engine_turbo_antilag_decay_ms`), retriggered every `ANTILAG_BANG_INTERVAL` while
  `antilag_active`.
- **Supercharger whine.** A wavetable tone at `rpm × SUPERCHARGER_BELT_HZ_PER_RPM` while
  `supercharger_enabled`, scaled by `engine_supercharger_whine_gain`.
- **Gear whine** (straight-cut gears). The same tone at `wheel_speed ×
  engine_gear_whine_hz_per_mps`, faded out below `GEAR_WHINE_FADE_MPS`, scaled by
  `engine_gear_whine_gain` (0 unless a gearbox part sets it). It joins after the soft
  clipper at the clipper's quiet-signal gain, so the engine never distorts it.

Whistle and supercharger whine are added to the voice; blow-off and anti-lag ride the
noise.

## Nitrous

A synthesised layer ([nitrous.md](nitrous.md) has the physics), level
`engine_nitrous_hiss_gain`:

- **Trigger crack** on the `nitrous_trigger` cue: a decaying noise burst
  (`NITROUS_CRACK_DECAY_MS`) with a ramped attack, no flutter.
- **Hiss** while delivering: low-passed noise (`NITROUS_HISS_LP_HZ`), ramped in. No tone,
  so it stays recognisable next to a whistle or whine.
- **Tail** on release or on the `nitrous_empty` cue: a decaying hiss whose low-pass darkens
  as it fades (`NITROUS_TAIL_LP_HZ`, `NITROUS_TAIL_DECAY_MS`); running dry arms it at full
  strength.
- No loudness layer: nitrous already makes the rpm climb faster.

`nitrous_on` is the delivery state, never "nitrous is fitted". The sim latches
`nitrous_event` and `nitrous_emptied` as it does `bov_event`, and `local_frame` consumes them,
so each cue fires once however many substeps or drawn frames fall between. A network peer's
`Pose.nitrous` gives its voice the hiss and the tail, but no trigger crack: poses carry no cues.

## Related config

`config/game.toml`: `engine_harmonics`, `engine_idle_gain`, `engine_smoothing_rate`,
`engine_master_volume_db`, `engine_limiter_cut_level`, `engine_limiter_crackle`,
`engine_soft_clip_drive`, the `engine_turbo_*`, `engine_supercharger_whine_gain`,
`engine_nitrous_hiss_gain`, `engine_gear_whine_*`, `engine_audio_ref_distance_m`,
`engine_audio_max_attenuation_db`. Per engine (catalogue): `engine_volume_db`,
`engine_noise_level`, `engine_low_octave_mix`, `engine_soft_clip_post_gain`. See
[configuration.md](configuration.md).
