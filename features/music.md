# Music

Looping background music. Each song is four segments played in order; a song change waits for
the next 8-bar handoff, so it lands on the beat.

**Source:** `crates/game/src/audio/` (`library.rs` the song table, `schedule.rs` the timing maths,
`music_director.rs` `MusicDirector`, `buses.rs` the volume buses, `mod.rs` `Audio`),
`crates/synth/src/mix.rs` (`Mixer`: music voices, `seam_start`), `crates/app/src/link.rs`
(`Sound`: loads and decodes the files, feeds the game's commands to the audio thread),
`crates/platform/src/audio.rs` (`decode_ogg`), `audio_device.rs` (the audio device).

**Tests:** `crates/game/tests/audio.rs` (scheduling, context, stall recovery, volumes, track ids,
title), `crates/synth/src/mix.rs` unit tests (playing from an offset, seams, fades),
`crates/app/src/link.rs` (a segment that fails to load).

## File structure contract

A song is split into **4 segments** (`music/<stem>1..4.ogg`, listed in `assets.json`). Each
segment is authored in 4/4 as **4 bars lead-in + 8 bars main + 4 bars lead-out**. The 8-bar main
is what repeats; the lead-in and lead-out are transition material that plays summed across the
seam between consecutive segments (segment N's lead-out over segment N+1's lead-in). bpm is per
song, so bar length is per song. Files have no leading or trailing silence. Segments must be
authored so N→N+1, the 4→1 wrap and a cross-song 4→(new)1 all sum cleanly.

Six songs ship (`library.rs` `SONGS`), as Ogg Vorbis. `MENU` is the menu pool (`echo_chamber`,
`skillz`), `RALLY` the driving pool (`skillz`, `deadlock`, `nightandday`, `threaded`,
`whoyouare`). `Library::track_id` numbers each song's segments for the mixer;
`authored_files` lists the files `Sound::load_music` fetches and decodes on worker threads at
start-up (`play/startup.rs`). All 24 stay decoded in memory, as 16-bit samples (`Track`): about 100 MiB at 48 kHz. A segment that hasn't finished decoding yet plays nothing. One that fails to
download or decode is logged (`platform::warn`), and once the rest are decoded the next loaded segment of
the same song plays in its place (`MusicLoad`, `same_song_ids`). A song with no loaded segment is silent.

## Which song

`Audio::update` runs once a frame (`Player::frame` in `crates/app/src/play.rs` → `Sound::frame`)
with a `Context`: `menu_open` is true while any menu is up or the shell is loading. The director
wants the current **menu song** when a menu is open and the current **rally song** otherwise, and
calls `play_song` when that differs from what it last asked for. Each is a random pool entry
(`MusicDirector::pick`, from the seeded `music` stream) and is held until the next loading edge:
on `Context::loading` going true both are re-picked, never the one just played. `skillz` is in
both pools.

`play.rs` passes `loading` while the loading cover is up (`Shell::is_loading`): fresh songs are picked
as a load starts, and the Engine bus is muted under the cover (`Audio::update`).

## Timing model (handoff-anchored)

The scheduled point is the **handoff `H`**: where the outgoing segment's main loop ends and the
incoming segment's begins. The incoming lead-in must end at `H`, so it starts at
`H − lead_in_sec(bpm)` (`schedule::fire_start`). After a launch, `H` moves on by `loop_body_sec`
(the 8-bar main). `MusicDirector::advance` picks what to launch at each handoff: segment 0 of
`requested_song` if it differs from the current one, else the current song's next segment,
wrapping 4→1. `late_by` gives how far into the lead-in a late launch starts; `catch_up` moves the
grid on after a stall, dropping a repeat rather than drifting.

The director's clock is the wall clock (`platform::now_ms`). It only decides *which* segment comes
next and roughly when.

## The mixer lines segments up

`Audio::update` turns a launch into `Command::PlayTrack { id, from_sec, lead_in_sec, body_sec }`;
the mixer decides exactly *when* it sounds. The new segment's lead-in must end on the sample where
the playing segment's main loop ends. The mixer knows that by the audio clock (`seam_start`), so it
skips into the new lead-in when the request came late, or holds it silent for the right number of
frames when it came early. That cancels the device's buffer jitter, the drift between the wall
clock and the audio clock, and the stretch on web where sound is held back until the first key
press. `from_sec` is used only when nothing is playing. A request more than a whole loop away from
the playing segment's seam can't be lined up: the old segments fade out over `FADE_FRAMES` and the
new one starts from the estimate. At most three voices exist (`VOICES`): when sound runs behind the
wall clock, the next segment is already waiting while the current one and the previous one's tail
still play. A segment stopped while it waits is dropped, so it never sounds. `Sound::attach` sends `StopMusic` so a restarted game never plays over the previous song.

## Stall recovery

When the main thread stalls (a long load, a backgrounded browser tab), sound may underrun while
the wall clock runs on. With `stall_recovery` on (`Sound::attach` turns it on for every audible
game), `MusicDirector::tick`:

- **Detects** a frame gap over `music_stall_threshold_sec`, then stops all music
  (`MusicAction::StopAll` → `Command::StopMusic`) and clears the current song, once.
- **Resumes** after `music_resume_stable_sec` of normal frames, and not while `Context::loading`,
  by seeding a fresh grid and launching segment 0 of the wanted song.

A headless game (`Audio::new(.., headless = true, ..)`, the tests and tools) moves the director's
state but launches nothing (`MusicDirector::audible`).

## Volume

Four buses (`buses.rs`: Master, Music, Engine, SFX; a headless game has only Master and SFX).
Settings → Audio has Master, Music, Engine and Effects sliders (`pages/settings.rs`, `Menus::set` →
`Effect::Master` / `Music` / `Engine` / `Effects` → `Audio::set_master_volume` / `set_music_volume` /
`set_engine_volume` / `set_effects_volume`; Engine is every engine voice, lobby cars' included, and
Effects is the SFX bus and leaves the engine alone). Values are
slider positions 0..1: `buses::slider_to_amplitude` raises them to a power before converting to
dB, so perceived loudness is proportional to the position. The Master slider's full position is
`master_slider_top_db` (`config/game.toml`, -6 dB), and every Master level sits that far below the
pure curve (50% is near -16 dB). Master at 0 mutes outright (`Command::BusMute`). Master scales
music, engine and effects; Music, Engine and Effects are trims on top, and their full position adds 0 dB.
Engine at 0 mutes the Engine bus from `Audio::update`, which also mutes it while loading.

The volumes are saved (`master_volume`, `music_volume`, `engine_volume`, `effects_volume`) and restored at start. A fresh save uses
`DEFAULT_MASTER_VOLUME` / `DEFAULT_VOLUME` (`music_director.rs`), `DEFAULT_ENGINE_VOLUME` (`audio/buses.rs`) and full for Effects,
which the sliders start from too.
Reset to defaults on that page puts all four back to these.

## Song title

The pause menu shows "WUFO - <title>" in the bottom bar between the buttons, or just above the bar when they leave no room (`Menus::song_spot`, from
`MusicDirector::song_title`). After a song swap it keeps the old title through the incoming
lead-in and changes on the new song's first beat.

## Not built

- Ducking music under effects or engine audio.
