# Sound lab

**Source:** `tools/sound_lab.html`, `crates/labs/src/sound.rs` (`SoundLab`), `crates/labs/src/sounds.rs`. **Tests:** `crates/labs/tests/sound.rs`,
`node tools/tests/sound_lab_peaks.js`.

A page to hear and tune the game's sounds, on a computer or a phone. Every sample comes from the game's mixer (`synth::mix::Mixer`) built to
WASM; the page's JavaScript only draws controls and plays what it is given.

Run `tools/build_labs.sh`, then `open tools/sound_lab.html` (it works from disk).

`./web_start.sh` also serves it, at `/sound`. While that runs, saving `config/catalogue/sounds.json` or
`config/game.toml` rebuilds the labs, then the game, and the sound page and game tab each reload themselves. A
catalogue the game couldn't read (`crates/synth/examples/check_sounds.rs`) or a failed build prints the error and
leaves the last good build served.

- **Driving mix** plays the tyres, wind and stones together over a chosen car's engine, from a surface, speed,
  slide speed, grip use and wheel load (four wheels alike), with presets. It runs the game's own `driving.rs`,
  `rolling.rs`, `skids.rs` and `stones.rs`, compiled into the lab, at the camera's nearest distance and the game's
  `master_slider_top_db`, so the limiter works as it does in the game.
- **Driving levels** has a slider for each `roll_*`, `skid_*`, `wind` and `stone` row, in dB from the catalogue's
  level, and a tick to leave a sound out of what is heard. "Copy changed rows" copies every edited row, each
  line ready to paste over its row in the catalogue (all but the last row there end in a comma).
- **Crash** plays hits, scraping, a felled tree, landing, bottoming out, gear shift, handbrake, wreck and a person knocked down as the
  game puts them together, over the driving mix if that is on. It runs the game's `impacts.rs`, `scrape.rs`, `falls.rs` and
  `car_noises.rs`: a hit has a strength (speed lost), a side and a struck material, and hits pressed too quickly are dropped as in the game. A
  tree always lands in the middle, close by; in the game it lands where it stood. Lobby cars' crashes aren't here: they
  use the same `hit_*` and `wreck` rows, quieter with distance.
- **Crash levels** are the same sliders and ticks for the crash rows. A hit is two rows, so untick both to silence it.
- The engine plays at the Engine slider's default (`buses::DEFAULT_ENGINE_VOLUME`, 70%), here and in the table.
- It lists every row of `config/catalogue/sounds.json`, read when the lab is built. A row with `amp` is a layer
  (`LayerFrame`), any other a shot (`Shot`).
- Each field has a slider and a box. Edits stay in the browser, and an edited row is marked in the table, until
  its "Reset" (or "Revert row") or "Reset all rows" drops them, or the catalogue row comes to say the same. If
  the row changes to something else, the edit is kept and marked "file changed too"; Reset takes the file's row. "Copy row
  as JSON" gives the row to paste into the catalogue, leaving out fields that are zero.
- A layer's `peak1_db` and `peak2_db` stop at 24 dB either way, as in the game. Moving one on a row with no pitch for
  that peak also gives the row the pitch and `q` its sliders show, so it is heard at once.
- A layer sounds while one of its sliders is dragged, or for a second after a key moves one. "Hold / release"
  keeps it sounding until pressed again.
- "Start engine" plays the engine alone, with the same rpm and throttle sliders.
- The table shows each sound's peak and average level and the average against that engine at full throttle (at 70%) and
  the chosen rpm, for the loudness targets in `todo/game-sounds.md`. The music isn't played, so the menu sounds'
  target against it has to be judged in the game.
- "Gain dB" is added to the menu and countdown shots only, as the gain given to `Audio::play`
  is. It starts at `sfx_gearbox_volume_db` (`config/game.toml`). All other rows play at their own gain; the game turns hits down from there by strength.

## On a phone

`plan/sound-lab-phone.html` (git-ignored) is a single-file copy with the WASM inside: build, then put
`build/labs/labs.js` in place of the page's `<script src>` tag. The WASM carries source paths, so build the copy with
`RUSTFLAGS=--remap-path-prefix=$HOME=/h` before sharing it.
