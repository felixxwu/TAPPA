# Code notes: `crates/synth`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. See CLAUDE.md, "Comments"; keep each note next to its symbol's file when the code moves.

## `crates/synth/src/shot.rs`

- `Shot::gain`: 0 is silent, so a catalogue row that leaves it out makes no sound.
- `Shot::vary`: The most the pitch moves at random each time the shot starts, as a share: 0.025 is 2.5% either way.
- `Part::decay`: How fast it dies away, per second: the level is `exp(-decay * t)`.
- `Part::slide_s`: How long the pitch takes to reach its `*_end_hz`; 0 means the whole part. An end of 0 Hz means no slide.
- `start`: A replaced sound fades from its last sample over `TAIL_S`, because cutting it off would click.
- `LATEST_START_S`: A shot that could not start within this time is dropped as stale. It is long enough for the click that unlocks a browser's audio to be heard.

## `crates/synth/src/layer.rs`

- `LayerFrame::grain_hz`: Grains per second. A low number crackles like gravel, 0 is a steady hiss like tarmac.
- `LayerFrame::grain_attack_ms`, `grain_release_ms`: About how long a grain takes to reach its top, and then to fall to a tenth of it. A row without a release gets `SHORT_RELEASE_MS`.
- `Grains`: All grains share one envelope, clicks smoothed by three one-pole filters, so overlapping grains cost no more than one. Two of the filters are the attack, because one alone leaves a corner at the start.
- `Peak::blend`: `hz` and `q` are weighted by share times decibels, so a row with no peak neither drags the centre nor leaves a step as its share reaches 0.
- `Bell`: A peaking filter made from the band filter: the sound plus some of its own band. `gain` includes the band's width, so both ramp together; stepping the width once a block clicks.
- `Grains::level`: Keeps the loudness the same whatever the rate and length of the grains, by dividing by the envelope's average level.

## `crates/synth/src/noise.rs`

- `Noise`: A generator, not a table, because a table's repeat is heard as a buzz in steady noise. The engine keeps its own table (`NOISE_TABLE_SIZE`), as its firing hides the repeat.
- `level_at_rate`: White noise spreads its power up to half the sample rate, so without this the same filter would sound quieter on a faster device.

## `crates/synth/src/limiter.rs`

- `CEILING`: The point where output used to clip, so a mix that never clipped comes out bit for bit the same.
- `limit`: Reacts on the same sample instead of looking ahead, so it adds no delay.

## `crates/synth/src/mix.rs`

- `Command`: `Shot` is much bigger than the rest and stays unboxed, because the audio thread would have to free the box.
- `LAYERS_PER_CAR`: Car slot `i` owns the layers from `i * LAYERS_PER_CAR`, matching its engine slot.
- `Mixer::block`: The engine bus is part of each voice's fader target, so moving the slider or muting fades instead of clicking.
- `Slot`: The reader gives up after a few tries and keeps the last frames, so the audio thread never waits for the game.

## `crates/synth/examples/mix_cost.rs`

- Prints how many milliseconds of work one second of audio takes. `todo/game-sounds.md` records the results.
