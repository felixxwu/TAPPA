# SFX — one-shot sound effects (beeps)

**Source:** `crates/game/src/audio/mod.rs` → `Audio::play_beep`, `Audio::beep_spec`;
the voice that plays it is `crates/synth/src/mix.rs` (`Command::Beep`, `BeepVoice`).
**Tests:** `crates/game/tests/audio.rs` (`a_beep_is_logged_…`, `a_beep_with_defaults_…`,
`a_disabled_sfx_config_…`, `a_headless_game_has_only_master_and_sfx_buses`) and
`crates/synth/src/mix.rs` → `a_beep_sounds_then_ends_and_the_sfx_bus_scales_it`; split screen in
`crates/app/src/link.rs` → `a_seats_coin_and_stunt_beeps_are_heard_but_its_volumes_leave_the_mix_alone`.

**If you want to play a sound when something happens, this is the whole page you
need.** The answer is one line at the call site, inside `Game`:

```rust
self.audio.play_beep(0.0, 0.0, 0.0);       // the standard cue, tuned in game.toml
self.audio.play_beep(1200.0, 0.0, 0.0);    // a higher-pitched variant
self.audio.play_beep(1200.0, 0.25, 3.0);   // pitch, length (s), +dB on the configured level
```

A `0.0` pitch or length means "use the configured default". Don't open an audio stream
at the call site: the game crate only queues `synth::mix::Command`s, and the audio thread
in `crates/platform/src/audio.rs` mixes them, so the game and its tests need no device.

## How a beep travels

1. `play_beep` always logs its raw arguments to `Audio::beeps` (read once per tick by
   `take_beeps` into the trace row, `crates/game/src/tick.rs`, so tests and the trace see
   every cue even headless).
2. Headless (`Audio::new(.., headless: true)`) it stops there and returns `false`.
3. Otherwise `beep_spec` fills in defaults and adds the per-call dB offset to
   `sfx_beep_volume_db`; with `sfx_enabled = false` it returns `None` and nothing plays.
4. It queues `Command::Beep { hz, sec, amp, decay }`; the mixer plays it as a decaying
   sine on the **SFX** bus (`BeepVoice`; when all `BEEPS` slots are busy the first is overwritten).

In split screen every local player's beeps are heard. `attach_seat` (`crates/app/src/link.rs`) gives
a joining player's game audible audio, and `EngineMix::frame` passes on only its `Command::Beep`s: the
music and the bus volumes stay the host's.

## Buses

`crates/game/src/audio/buses.rs` holds four buses: Master, Music, Engine, SFX. Every sound
goes to its own bus so a settings slider or a mute acts on one lever. The SFX bus is created
headless too (only playback is skipped), so the bus layout holds in tests.

## Tunables (`config/game.toml`)

| Key | Purpose |
|---|---|
| `sfx_enabled` | Master switch; false makes every call silent (still logged) |
| `sfx_beep_frequency_hz` | Default cue pitch |
| `sfx_beep_duration_sec` | Default cue length |
| `sfx_beep_volume_db` | Default cue level (per-call dB offsets this) |
| `sfx_beep_decay` | Exponential tail decay rate; higher = more percussive |

Tests must not pin these values (see `CLAUDE.md` → Testing).

## Wired cues

- **Stunt payout** — each paid stunt beeps at `stunt_sfx_freq_hz` / `stunt_sfx_duration_s`
  (`crates/game/src/world_systems/mod.rs`, the stunt step).
- **Coin pickup** — taking a rally-run coin plays the same beep in `Game::tick_run`
  (`crates/game/src/world_systems/run/game.rs`).

The countdown, impact/wreck sounds and UI clicks have no cue yet. Recorded clips would add a
second `Command` kind next to `Beep`, on the same SFX bus.
