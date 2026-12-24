# Keep the web game smooth on a phone that gets hot

**Status:** 2026-12-23. Not started. Reported by the user: on their phone the web game starts to slow
once the phone gets hot. Not measured yet: we don't know whether the processor or the graphics chip is
the limit, how long it takes, or how far the frame rate falls.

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
- **The replay benchmark is too short to heat a phone** and only times the processor: `busy_ms` is the
  work before the wait for the next refresh. Nothing times the graphics chip (`required_features` is empty
  in `crates/render/src/gpu.rs`). See `features/benchmark.md`.
- **The Mac can't stand in for a hot phone.** Chrome can slow the page's main thread (`Emulation.setCPUThrottlingRate`,
  reachable from the Playwright in `tools/web_check.mjs`), but perhaps not the workers, and nothing slows
  the graphics chip. Use the Mac to check that a fix reacts, and the phone to find the cause.

- The bloom (`features/rendering.md`, "Bloom") adds a full-size blend and seven smaller draws a frame. Its GPU cost on a phone is unmeasured: compare with `bloom_strength = 0`.

## Steps

1. **Try the caps by hand (no code).** On the phone, play the same stage for 10 minutes at Uncapped, 60 and
   30, letting it cool in between. Turn the P overlay on if a keyboard is to hand; otherwise judge by eye.
   Write down the phone model, its refresh rate, the browser, and when each run starts to slow.
   *If 60 stays smooth, go straight to step 4a.*
2. **A long replay.** Add `&minutes=<n>` to the web replay (`web/game/index.html`, `run_replay` in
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
     Known target: `Live::retarget` (`crates/app/src/stream.rs`) checks every drawn item on each rebuild,
     about a fifth of draw time on the Mac.
   - **d. Only if a fixed cap or height isn't enough:** step down automatically, resolution first and then
     frame rate, and step back up slowly so it doesn't flip back and forth.
5. **Prove it.** Repeat step 3 with the fix: the last minute should run about as well as the second.

## Adaptive graphics

The old controller was deleted in `50c9c578` because nothing used it; `git revert 50c9c578` brings it back. It
juggled ten settings and was never connected to the game, so prefer 4a to 4d. Bring it back only if step 3
shows that several settings need trading against each other.

## Open questions

- Which phone and browser, and what is its refresh rate?
- Is a steady 30 acceptable on a hot phone, or is a softer picture at 60 better?
- Do the installed Android and iOS games slow down too? They are also uncapped (`target_fps_mobile = 0`).

## Done when

The phone holds its frame rate for 10 minutes of the long replay, the results are in `features/benchmark.md`,
and `features/settings.md` describes any new default.
