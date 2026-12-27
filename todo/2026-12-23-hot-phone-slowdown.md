# Keep the web game smooth on a phone that gets hot

**Status:** 2026-12-27. Step 2 is built (`features/benchmark.md`, "Long runs") and 4c is done as far as it is cheap to go; none of 4c's second round is measured on the phone yet.
Reported by the user: on their phone the web game starts to slow once the phone gets hot. The processor is the limit (see "Measured").
The user chose no 60 cap and no lower resolution. A steady 30 is a last resort, and only after asking them.

**Depends on:** nothing. Needs the phone for steps 1, 3 and 5.

**Goal:** a frame rate the phone can hold for a long session. A steady lower rate beats a high one that
collapses after a few minutes.

## What we know

- **The web game on a touch screen has no frame cap.** `target_fps_web = 0` (`config/game.toml`) is
  `UNCAPPED` in `crates/game/src/shell/fps.rs`, so it draws as often as the browser asks, which may be
  120 times a second on a 120 Hz phone. That makes heat for frames nobody needs, and is the first suspect.
- **The player can already cap it:** Settings > Display > Frame rate (Auto, 30, 60, Uncapped; saved as
  `fps_cap`).
- **The frame is 720 lines tall** (`render_height`), whatever the phone's screen. `World::fit_window`
  (`crates/app/src/viewer.rs`) applies it on resize. `virtual_resolution` is only the dither grid;
  changing it saves nothing.
- **The long replay heats a phone and times both chips** (`&minutes=`): `busy_ms` is the processor's work before
  the wait for the next refresh, `gpu_*_ms` the graphics chip's. See `features/benchmark.md`.
- **The Mac can't stand in for a hot phone.** Chrome can slow the page's main thread (`Emulation.setCPUThrottlingRate`,
  reachable from the Playwright in `tools/web_check.mjs`), but perhaps not the workers, and nothing slows
  the graphics chip. Use the Mac to check that a fix reacts, and the phone to find the cause.

- The bloom (`features/rendering.md`, "Bloom") adds a full-size blend and seven smaller draws a frame. Its GPU cost on a phone is unmeasured: compare with `bloom_strength = 0`.

## Measured on a Pixel 8, 2026-12-26 (Chrome 159, 120 Hz screen, charging over USB)

- **The processor is the limit, not the graphics chip.** In 19 minutes of real play the case went from 33 to
  43 °C. The processor was held back from the first minute (38 °C), its fastest core falling from 2.9 GHz to
  about 1 GHz; the graphics chip only from minute 19. The screen still updated about 59 times a second then,
  with Chrome's main thread busy 86% of the time.
- **A 60 cap (4a) may not help.** Chrome ran the uncapped replay at about 60 already, and one minute at
  `&fps=60` was worse (56.5 fps, slowest 1% 30.5, against 59.8 and 52.6).
- **The uncapped 10-minute replay stayed smooth** and reached 36.7 °C: it is lighter than playing.
- **Where the main thread's time goes** (60 s CPU profile of the replay on the hot phone, share of busy time):

| Work | Share |
|---|---|
| Ground cover: `Cover::stream`, `cover_changes`, `Live::retarget` and `fill` (these two also handle trees and terrain) | about 18% |
| `Renderer::upload_scene`, of which `Car::upload` 7.6% (suspension rebuilt and uploaded, a write per wheel part) | 14% |
| A new staging buffer for each frame's instance changes (`create_buffer_init` in `crates/render/src/frame.rs`) | 5% |
| Physics step (Jolt) | 4% |
| Recording the scene's draws (`draw_scene`) | 3% |
| Bloom passes (`Bloom::prepare`) | 3% |

**After three fixes** (35 s profiles of one-minute replays, case about 38 °C, share of busy time). The phone was
less throttled than in the profile above, so compare the shares and not frame times:

| Work | Before | After |
|---|---|---|
| Picking the drawn tufts (`cover_changes`) | 7.1% | 0.5% |
| Staging buffer for instance changes (`create_buffer_init`) | 5.0% | 0 (its replacement `write_buffer` costs some of that back) |
| `Car::upload`, with all its uniforms in one write | 7.6% | 7.1%, about the noise |
| `Live::retarget` and `swap` | 5.0% | 5.3%, now mostly finding the tufts that left in `swap` |

What was left in `Car::upload` was mostly the suspension: rebuilding every vertex and sending them all each frame.
It now sends one small transform per piece and the vertex shader does the rest. Not measured on the phone yet.

## Second round, measured in desktop Chrome only, 2026-12-27

The drawn ground, its cover and the scenery were compared with last frame's from scratch every frame. They are now only
looked at when something moved: a ground revision (`Streamer::ground_rev`), a per-tile answer to "would any tuft change
detail" (`LayerShown` in `crates/app/src/viewer/instances.rs`), one write a frame for all the material rows
(`Materials::flush`), and crowds that are only sent when they changed.

One-minute replays of the builds before and after, one straight after the other, on a machine with no graphics chip
(so its times are only good for comparing the two):

| Processor time per frame | Before | After |
|---|---|---|
| Drawing, average | 2.43 ms | 2.18 ms |
| All work, average | 3.75 ms | 3.54 ms |
| All work, slowest 5% | 6.79 ms | 6.44 ms |

What is left is spread thin. The biggest single costs are the browser's own: copying what each frame sends to the graphics chip, and
submitting the frame.

## Steps

1. **Try the caps by hand (no code).** On the phone, play the same stage for 10 minutes at Uncapped, 60 and
   30, letting it cool in between. Turn the P overlay on if a keyboard is to hand; otherwise judge by eye.
   Write down the phone model, its refresh rate, the browser, and when each run starts to slow.
   *If 60 stays smooth, go straight to step 4a.*
2. **A long replay. Done.** Add `&minutes=<n>` to the web replay (`web/game/index.html`, `run_replay` in
   `crates/app/src/web.rs`, `replay` in `crates/app/src/game_loop.rs`) that starts the recording again
   until the time is up.
   - Report one row per minute: frame rate, slowest 1%, `busy_ms` p95. Keep per-frame arrays out of it.
   - Skip the draw breakdown every 30th frame, which reads back from the graphics chip.
   - Let it take a frame cap and a render height, so runs can be compared. The replay draws to its own fixed
     size (`render_size`) and doesn't apply the player's cap today.
   - Time the graphics chip with WebGPU's `timestamp-query` where the browser offers it. Where it doesn't,
     compare two render heights: if the lower one is faster when hot, the graphics chip is the limit.
3. **Measure on the phone.** Serve it over HTTPS (`features/benchmark.md`, "On the phone and in the
   browser"), start each run cool, unplugged and at the same brightness, 10 minutes each: uncapped, 60, 30, and
   uncapped at a lower render height. Put the results in the device table there.
4. **Fix what the numbers show, the smallest thing first.**
   - **a. Cap the frame rate on touch web** by changing `target_fps_web` to 60. One value; players who chose
     their own cap keep it. Check first that the cap gives even frames in a phone browser: `wait_ms` was tuned on
     desktop, and 60 on a 90 Hz screen can't be even.
   - **b. If the graphics chip is the limit:** lower the render height when frames stay slow. Decide first
     whether a softer picture suits the pixel look, and keep the UI sharp (it has its own scale, `ui::stretch`).
   - **c. If the processor is the limit:** find the cause in the replay report before lowering any quality.
     Ground cover, the scenery buffer, the car's uniforms, the suspension and the per-frame comparisons are done.
     Measure them on the phone before cutting anything else.
   - **d. Only if a fixed cap or height isn't enough:** step down automatically, resolution first and then
     frame rate, and step back up slowly so it doesn't flip back and forth.
5. **Prove it.** Repeat step 3 with the fix: the last minute should run about as well as the second.

## Adaptive graphics

The old controller was deleted in `50c9c578` because nothing used it; `git revert 50c9c578` brings it back. It
juggled ten settings and was never connected to the game, so prefer 4a to 4d. Bring it back only if step 3
shows that several settings need trading against each other.

## Open questions

- Which phone and browser, and what is its refresh rate?
- Do the installed Android and iOS games slow down too? They are also uncapped (`target_fps_mobile = 0`).

## Done when

The phone holds its frame rate for 10 minutes of the long replay, the results are in `features/benchmark.md`,
and `features/settings.md` describes any new default.
