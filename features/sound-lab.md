# Sound lab

**Source:** `tools/sound_lab.html`, `crates/labs/src/sound.rs` (`SoundLab`). **Tests:** `crates/labs/tests/sound.rs`.

A page to hear and tune the game's sounds. Every sample comes from the game's mixer (`synth::mix::Mixer`) built to
WASM; the page's JavaScript only draws controls and plays what it is given.

Run `tools/build_labs.sh`, then `open tools/sound_lab.html` (it works from disk).

- It lists every row of `config/catalogue/sounds.json`, read when the lab is built. A row with `amp` is a layer
  (`LayerFrame`), any other a shot (`Shot`). Until the catalogue has a layer, the page adds a scratch one.
- Each field has a slider and a box. Edits stay in the browser, and an edited row is marked in the table, until
  its "Reset" (or "Revert row"), "Reset all rows", or a change to that row in the catalogue drops them. "Copy row
  as JSON" gives the row to paste into the catalogue, leaving out fields that are zero.
- A layer sounds while one of its sliders is dragged, or for a second after a key moves one. "Hold / release"
  keeps it sounding until pressed again.
- "Start engine" plays a chosen car's engine underneath, with rpm and throttle sliders.
- The table shows each sound's peak and average level and the average against that engine at full throttle and
  the chosen rpm, for the loudness targets in `todo/game-sounds.md`. The music isn't played, so the menu sounds'
  target against it has to be judged in the game.
- "Gain dB" is added to every shot, as the gain given to `Audio::play` is. It starts at `sfx_gearbox_volume_db`
  (`config/game.toml`), the gain of the menu and countdown sounds.
