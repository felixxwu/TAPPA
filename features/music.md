# Music

> **Nothing joins `MENU_GROUP` since the title screen was deleted**, so the menu context never fires today.

Interactive, looping background music. A single track loops into itself
seamlessly; the system is built so context tracks (HQ / event) can later swap on
an exact bar boundary. Ported from the `wufo3` project's double-buffered Tone.js
loop scheduler, adapted to Godot's audio model. Design spec:
`docs/superpowers/specs/2026-07-16-interactive-music-loop-scheduler-design.md`.

**Tests:** `tests/headless/test_music_library.gd`, `tests/headless/test_music_schedule.gd`, `tests/headless/test_music_director.gd`

## File structure contract

A song is split into **4 segments** played in order. Each segment file is authored
(4/4) as **4 bars lead-in + 8 bars main + 4 bars lead-out** (16 bars). The 8-bar
main is what re-triggers; the lead-in and lead-out are transition material that
plays **simultaneously (full-volume sum)** across the seam between consecutive
segments (segment N's lead-out over segment N+1's lead-in, and vice-versa). The
short 8-bar re-trigger means a song swap can land roughly every 8 bars (~11 s at
168 bpm) instead of waiting a whole 32-bar phrase. bpm is per song (shared by its
4 segments), so bar duration is derived per song, not global. Files must import
with looping OFF and no leading/trailing silence.

Six tracks ship today, four segments each, as ~128 kbps Ogg Vorbis
(`echo_chamber` and `skillz` are the HQ pool — `skillz` also doubles as a rally
song; `skillz`, `deadlock`, `nightandday`, `threaded`, `whoyouare` are the rally
pool). Segments must be authored so N→N+1, the 4→1 wrap, and a cross-song
4→(new)1 all sum cleanly.

## Lazy loading (boot memory)

`SONGS` stores segment **paths**, not preloaded streams. A `preload` inside a
`const` resolves at parse time, so the old table pulled all 24 segments (~4.5 MB)
into memory the instant anything touched `MusicLibrary` — which the `Music`
autoload does at boot, on the single-threaded wasm cold-start path, for audio that
is only ever one song (~4 × 180 KB) at a time (`todo/mobile-web-performance.md`
§2.11).

- `MusicLibrary.by_id(id)` is the **loading** accessor: on first request for an id
  it `load()`s that song's segments and caches the resolved entry
  (`{id, bpm, segments}`) in a static dict, so replaying a song never re-loads.
  `MusicDirector._bpm_for(id)` and `_launch` both go through it, so a song is loaded
  the first time it's scheduled and stays resident thereafter. (`_bpm_for` checks the
  `_bpm_override` test hook first — a `{id: bpm}` dict that bypasses `MusicLibrary`
  entirely — and otherwise reads `bpm` off the loaded entry, defaulting to 0.0.)
- `MusicLibrary.entry_of(id)` returns the **raw authored entry** (paths) and loads
  nothing; `segment_count` is built on it. Anything that only needs shape or
  existence must use these — calling `by_id` for a mere existence check defeats
  the laziness.
- `is_loaded(id)` / `clear_cache()` are the test hooks
  (`tests/headless/test_music_library.gd` asserts first-request load, second-request
  caching, and that iterating the catalogue loads nothing).

## Context selection (scene state, not transitions)

Which track plays is decided by live state, not by transition hooks (which are fragile). A
front-door menu would join the `MusicLibrary.MENU_GROUP` node group while it is open (none does
today), and every frame
`MusicDirector._process` asks `_menu_open()` and resolves `_song_for_context`: with a menu open
it wants the **current menu song** — one entry of `MusicLibrary.MENU_SONGS` (`echo_chamber`,
`skillz`); otherwise the **current rally song** — one entry of `MusicLibrary.RALLY_SONGS`.
The result is re-queued via `play_song`, which is idempotent and **latches the swap for the
next 8-bar handoff**, so the change lands beat-aligned. The `MusicDirector` autoload persists
across scene changes, so playback is continuous throughout.

### Random menu song and rally song (per visit / per event)

Neither context plays a fixed song. `MusicDirector` holds `_current_menu_song` and
`_current_rally_song`, and **re-picks both at every loading screen**: `_tick`
calls `_update_loading_edge`, which watches the `loading_screen` group and, on its
rising edge (empty → present), calls
`MusicLibrary.random_rally_song(_current_rally_song)` and
`MusicLibrary.random_menu_song(_current_menu_song)` — each a uniformly random pool
entry (`RngStreams.shared("music")`), **never the one just played** (no back-to-back repeat within that pool).
So a fresh song is chosen for whichever context is entered next each time an event
loads / you return to HQ / the next event begins, and it's held for that whole
visit (every HQ-scene frame resolves to the same locked-in HQ song, every non-HQ
scene resolves to the same locked-in rally song, until the next loading edge).
The edge check runs **before** the stall/suspend early-returns, so it still fires
on the web build (where a load suspends the director) — the pick lands while the
loading screen is up, so the following scene uses it. `_current_menu_song` and
`_current_rally_song` are each seeded once in `_ready` (and lazily by
`_song_for_context`) so a scene entered before any loading screen still has a valid
song. `skillz` is shared by both pools — it's an independent per-context pick, so
a rally can play `skillz` at the same time HQ's own pick (independently) also
happens to be `skillz`.

> Cross-tempo caveat: an HQ↔rally swap sums Echo Chamber's lead-out with the rally
> song's lead-in (and vice-versa). These are now Ogg Vorbis, which carries no fixed
> per-file encoder head-delay (the MP3 issue this note used to flag), so the summed
> tails stay tightly aligned at the swap seam. Swaps are also infrequent (HQ↔rally,
> and rally songs only change across a loading screen — never mid-event).

## Timing model (handoff-anchored)

The scheduled invariant is the **handoff `H`** — where the outgoing segment's main
loop ends and the incoming segment's main loop begins. The incoming segment's
lead-in must end at `H`, so it starts at `H − lead_in_sec(bpm)` (a faster song
starts later). After launching, `H` advances by `loop_body_sec` (the 8-bar main).
Continuous play is a constant 8-bar interval.

## Segment sequencing

`MusicDirector` tracks `current_song` + `current_segment`. At each handoff
`advance()` decides what to launch next: **segment 0 of `requested_song`** if the
requested song differs from the current one (a scene/context change interrupts the
sequence), otherwise **the next segment of the current song, wrapping 3→0**. So a
song plays 1→2→3→4→1→… until a different song is requested, at which point it jumps
straight to that song's segment 1 at the next beat-aligned handoff.

## Components

- **`scripts/music_schedule.gd`** (`MusicSchedule`) — pure static timing math
  (bar durations, `fire_start`, `late_by`, `advance_handoff`, `seed_handoff`,
  `catch_up`). No nodes/audio; fully unit-tested (`tests/headless/test_music_schedule.gd`).
- **`scripts/music_library.gd`** (`MusicLibrary`) — the `SONGS` catalogue
  (`id → {bpm, segment_paths}`) + `by_id` / `entry_of` / `segment_count`, plus the
  menu group (`MENU_GROUP`), the menu pool
  (`MENU_SONGS`/`random_menu_song`), and the rally pool
  (`RALLY_SONGS`/`random_rally_song`) — both pool pickers share the private
  `_random_from_pool` helper. Same pattern as `EngineLibrary`, except the audio
  is **lazy-loaded** (below).
- **`scripts/music_director.gd`** (`class_name MusicDirector`, autoload singleton
  **`Music`** — the singleton can't be named `MusicDirector` without colliding
  with the class) — one `AudioStreamPlayer` + `AudioStreamPolyphonic`; each 8-bar
  segment is a voice via `play_stream(stream, from_offset)` so overlapping tails
  share one mix timeline. `advance(now)` is the pure per-frame decision (segment
  sequencing + swap latch); `seed_grid(now, id)` is the first-play grid seed;
  `_process` reads the scene state (`update_for_context`) then applies `advance`.
  `PROCESS_MODE_ALWAYS` keeps music playing while paused. No hardcoded autostart —
  the first frame picks the song from the live scene.

## Public API (`Music` autoload)

- `Music.play_song(id)` — start if idle (first voice's lead-in is the intro), else
  latch a swap that lands at the next handoff.
- `Music.advance(now)` / `Music.seed_grid(now, id)` — the pure scheduling core
  (also the unit-test surface).

## Audio routing & volume

Bus NAMES (`"Master"` / `"Music"` / `"Engine"` / `"SFX"`) live in exactly one place —
`scripts/audio_buses.gd` (`class_name AudioBuses`, consts `MASTER` / `MUSIC` / `ENGINE`
/ `SFX`) — so a rename can't miss a copy. Every `AudioServer` lookup/creation in
`music_director.gd` and `audio.gd` goes through those consts rather than a raw string
literal; see `features/sfx.md`.

`MusicDirector` creates a dedicated **Music** bus at `_ready` (routed to Master),
independent of the procedural engine audio (`features/engine-audio.md`, on its
own **Engine** bus — also created here, by `_ensure_engine_bus`, and muted while a
`loading_screen`-group node is present; see engine-audio.md → "Muted during the
loading screen"). Volume is a **player setting** persisted in the save profile
(`Save.set_setting("music_volume", …)`, linear [0,1], default `DEFAULT_VOLUME =
0.6`) — the single source of truth (there is no `config::Config` volume). `_ready`
reads it via `Save.get_setting` (and again on `Save.replaced`, so a cloud download or wipe doesn't leave the old level); `Music.set_volume(position, persist := true)`
clamps, applies the taper (below) + `linear_to_db` to the bus live, and persists. The Settings menu's
**Audio** page (`SettingsMenu`, on the pause menu)
has a focusable `HSlider` (stepped in 5% increments, `step = 0.05`) that calls
`set_volume` as you drag — live even while paused (`PROCESS_MODE_ALWAYS`). Each
volume row (`SettingsMenu._make_volume_row`) sits inside its own
`UITheme.panel` so the slider track and grabber stay readable against the 3D HQ
backdrop.

**Master volume.** The same Audio page carries a **Master** slider *above* the
Music one. It drives `AudioServer` **bus 0** via
`MusicDirector.set_master_volume(linear, persist := true)` (persisted as
`Save.set_setting("master_volume", …)`, linear [0,1], default
`DEFAULT_MASTER_VOLUME = 0.5`), so because both the Music and Engine buses *send
to* Master it scales **everything** — music, engine audio and UI — while the Music
slider stays a relative trim on top of it. `0%` **mutes** bus 0 outright rather
than leaving it at a very low dB, so it is true silence. It lives on
`MusicDirector` because that autoload already owns the bus graph and runs before
the main scene; `_ready` applies it **unconditionally** (outside the
`Platform.is_headless()` guard that skips the music player), since bus 0 always
exists.

**Slider taper (logarithmic feel).** Both saved values are **slider positions**
(0..1), not raw amplitudes. `MusicDirector.slider_to_amplitude` (static, unit
tested in `test_music_director`) raises the position to
`VOLUME_TAPER_EXPONENT` before `linear_to_db`, so the sliders track *perceived*
loudness: feeding the position straight in as amplitude made 50% only -6 dB
(still roughly two-thirds as loud), whereas the taper puts 50% near -10 dB — the
point where loudness genuinely halves — and 25% near -20 dB. Both
`_apply_bus_volume` (Music bus) and `_apply_master_bus_volume` (bus 0) go through
it, so the two sliders feel the same. The percentage label in the settings menu
still shows the raw slider position.

## Clock & robustness

The scheduler clock is a **monotonic wall clock** (`Time.get_ticks_usec()`). In a golden
replay (`Benchmark.golden`, see `benchmark.md`) `music_director.gd` → `_audio_now` counts
physics ticks instead, so the music grid plays out identically on every run.
`AudioStreamPlayer.get_playback_position()` was the original plan, but it does
**not** advance for an `AudioStreamPolyphonic` stream (no single timeline), so it
cannot be used — the wall clock decides *when* to launch voices instead.
Overlapping voices still stay sample-aligned because they share the one
polyphonic mix timeline, and `from_offset` (late-compensation) absorbs per-frame
jitter; wall-vs-audio drift is ~ppm, negligible over a session. The `catch_up`
guard re-aligns the grid after a stall (dropping a re-trigger rather than
desyncing) — relevant to the single-threaded web build.

## Stall recovery (web)

The scheduler runs on a wall clock (`_audio_now()` = `Time.get_ticks_usec()`),
because an `AudioStreamPolyphonic` has no single playback position to read. On the
**web build** the loading screen (`LevelView` loading the level) blocks
the single main thread for seconds; the web audio pipeline underruns and goes
**silent**, while the wall clock keeps advancing. On resume the scheduler would
otherwise fire the next segment against time the audio never played — "goes silent,
resumes wrong".

`music_director` handles this in `_tick(now)` (called by `_process` with the real
clock; `_tick` is the testable seam):

- **Detect:** if the wall-clock gap between processed frames exceeds
  `game.toml` `music_stall_threshold_sec` (~0.5 s — far above a normal ~16 ms frame),
  a stall is inferred.
- **Suspend (edge-triggered):** stop the polyphonic playback (killing the now-dead
  voices), clear `current_song`/`requested_song`, and early-return each frame so the
  scene auto-restart path stays disabled. The stop/clear runs only on the transition
  into suspend; later stall frames just reset the stable window.
- **Resume (clean):** once frames have flowed normally for
  `game.toml` `music_resume_stable_sec` (~0.4 s) AND no `LoadingScreen` is present
  (it joins the `loading_screen` group), re-seed from the current clock and launch
  segment 0 of the scene's wanted song. The loading-group check is load-bearing —
  chunk-precompute frames can satisfy the stable window mid-generation, so the group
  check is what prevents a mid-load resume.

The whole mechanism is gated on `OS.has_feature("web")` (overridable in tests):
desktop has an independent audio thread that does not underrun on a main-thread
stall, so a GC/window-drag hitch there must not restart otherwise-fine music. The
same detector also recovers from tab-backgrounding (main loop throttles, audio
dies, wall clock races), not just the loading screen.

## Tests

`tests/headless/test_music_schedule.gd` (timing relationships),
`test_music_library.gd` (catalogue contract + lazy loading), `test_music_director.gd`
(scheduling logic, no real audio), plus an autoload-present check in
`test_smoke.gd`. Per project rules, none pin authored values (bpm, durations,
song identity) — they assert relationships and logic.

## Not yet built (see the design spec)

- `stop()` and event→HQ transition semantics.
- Ducking music under SFX/engine audio.

## Rust: one segment at a time, lined up by the mixer

The director (`crates/game/src/audio/music_director.rs`) decides *which* segment comes next on a wall-clock beat grid, but the mixer (`crates/synth/src/mix.rs`, `Command::PlayTrack`, `seam_start`) decides exactly *when* it sounds. Each segment is intro + loop + tail; the new segment's intro must end on the sample where the playing segment's tail begins. The mixer knows the playing segment's position by the audio clock, so it skips into the new intro when the request came late, or holds it silent for the right number of frames when it came early. That cancels the device's buffer jitter, the drift between the wall clock and the audio clock, and the stretch on web where the sound is held back until the first key press. The director's `from_sec` estimate is used only when nothing is playing. A request more than a whole loop away from the playing segment's seam can't be lined up: the old segment fades out over `FADE_FRAMES` and the new one starts from the estimate. At most two voices exist (the segment and the previous one's tail). `Sound::attach` (`crates/app/src/link.rs`) sends `StopMusic` so a restarted game never plays over the previous song.

## Rust: song title

The pause menu shows `MusicDirector::song_title` bottom centre. After a song swap it keeps the old title through the incoming lead-in and changes on the new song's first beat.
