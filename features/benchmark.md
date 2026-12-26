# Benchmark (the Hafren level replay)

**Sources:** `crates/app/src/game_loop.rs` (`replay_game`, `replay`, `load_game`),
`crates/app/src/perf.rs` (`Perf`, the report), `crates/app/src/main.rs` (`viewer --replay`),
`crates/app/src/web.rs` (`run_replay`, the web entry), `web/game/index.html` (the URL
flags), `crates/game/src/replay.rs` (`Recording`, the `.rec` format), the collector
`tools/bench_collector.py` (served by `web_start.sh`) and `tools/device_targets.py` (the
device targets table).

**Tests:** `crates/app/src/perf.rs` (`report_has_the_keys_the_benchmark_tools_read`,
`a_long_run_reports_each_minute_and_leaves_the_frames_out`), `crates/render/tests/gpu_timer.rs`,
`crates/app/src/viewer.rs` (`the_breakdown_counts_draw_calls_not_the_instances_in_them`),
`crates/app/src/game_loop.rs` (`a_long_frame_runs_at_most_eight_ticks`,
`a_long_replay_starts_again_until_its_time_is_up_and_a_short_one_never_does`,
`short_frames_add_up_to_whole_ticks`, `pause_stops_ticks_but_not_present`),
`crates/game/tests/game.rs` (`the_recorded_hafren_drive_decodes` and the `.rec` parser
tests).

The game's one benchmark replays a recorded drive through the Hafren level with the full
game and renderer and measures every frame.

## Level replay

`cargo run --release -p app --bin viewer -- --replay` (or `?replay=1` on the web page)
loads the level and `benchmark/runs/hafren.rec` (`--rec=<file>` for another) through
`load_game`: the car is the recording's (`--car=<id>` overrides), spawned at the first
recorded pose, and the game is seeded with the recording's seed. `Game::pose_feed` is on,
so each tick the recorded pose and velocities are written onto the car
(`Game::feed_pose` in `crates/game/src/tick.rs`) and the path, dust, marks and felled
trees repeat exactly; `Game::tick_replay` plays the recording's input rows (none in a
format 1 file).

`replay` (`game_loop.rs`) runs the normal frame loop (`run_frame`: a 60 Hz fixed-tick
accumulator, at most `MAX_TICKS_PER_FRAME` ticks a frame). The first `WARMUP_FRAMES`
(60) frames present at tick 0 and are not sampled. It stops at the end of the recording
or after `--ticks=N`. `--fixed` steps exactly one tick per frame instead of following
the wall clock.

The native run writes the report to `build/bench-results/<utc>-<label>.json` (`--out`
changes the folder, `--label` the label, default `rust-game`). On web, `?replay=1` plays
1800 ticks (30 s) unless `&until=<ticks>` or `&full=1` is given, `&label=` names the
report, and `run_replay` POSTs the report to `/bench` on the page's own origin (a failed
post only logs a warning) and returns it; the page keeps it as `window.__replay`. An Android build
runs the replay instead of the game when a `replay` file sits in its external data folder
(`crates/app/src/mobile.rs`), writing `report.json` beside it.

### Long runs

`?replay=1&minutes=10` plays the recording again and again until the time is up, to see what happens
once a phone is hot. Each lap is a new `Game` on the same level (`recorded_game`), so every lap does
the same work; reloading and the warm-up frames count towards the time but are not sampled. The page
asks the browser to keep the screen on. It can be combined with:

- `&fps=<n>`: the player's frame cap (`game::shell::fps::wait_ms`), 0 or absent for uncapped.
- `&height=<lines>`: the render height, instead of `render_height`. The replay keeps its own shape
  (1113x720 at the default height) whichever way the phone is held. The game fills the screen, so a
  20:9 phone in fullscreen draws about 1391x720, 25% more pixels; `&height=805` draws as many.
- `&until=<ticks>`: the length of a lap, the whole recording by default.

The report has a row a minute in `minutes`, which the page also shows at the end. Its `frames` arrays
are empty and it takes no draw breakdown, which would read back from the graphics chip.

## The report

`Perf::report` writes schema `rally-bench/1`: `label`, `timestamp`, `device`
(`viewer::device_info`: os, GPU adapter name, web, gl), `stats` (`Perf::stats`: frame
count, duration, `fps_avg`, `fps_1pct_low` (inverse p99 frame), frame avg/p95/p99/max,
`spikes` at or over `SPIKE_MS` (28 ms), and `busy_*` / `draw_phase_*` avg/p95/p99/max,
nearest-rank percentiles), `scripts` (mean ms of `game.tick`, `present`, `draw`),
`draw_breakdown` (the renderer's draw calls by owner at the draw-call peak, sampled
every 30th frame, `World::breakdown`) and `frames` (per-frame `frame_ms`, `busy_ms`,
`draw_phase_ms`, `t_s`, `physics_ms`, `scripts_ms`).

- `minutes` (long runs only): per minute, `frames`, `fps_avg`, `fps_1pct_low`, `busy_*` and `gpu_*`
  avg/p95.
- `gpu_avg_ms` / `gpu_p95_ms` are the time from the frame's first pass starting to its last one ending on
  the graphics chip (`render::gpu_timer::GpuTimer`), sampled on some frames, web only. They are `null` where
  the device has no `timestamp-query`. The chip slows its clock when it has time to spare, so a high
  value with a steady frame rate is not a limit; compare it with the temperature and clock below.
- `device.fps_cap` and `device.render_size` record what a web run was asked for.
- `frame_ms` is the wall-clock gap between frame ends.
- `busy_ms` is the frame's work before it waits for the next refresh (ticks, command
  build, submit and present). A browser holds the frame to the screen's refresh, so
  `frame_ms` hides headroom; `busy_ms` shows it.
- `draw_phase_ms` is the part that records the draws.

## On the phone and in the browser (`web_start.sh`)

```
edit code → ./web_start.sh → open http://localhost:8080/?replay=1&full=1 → the report POSTs back
→ build/rust-web/bench/*.json → analyse → repeat
```

- **The collector.** `tools/bench_collector.py` (`--stop-with-parent` ends it when its stdin closes) serves the web build **and** accepts
  `POST /bench`, writing each report to `<results>/<utc>-<label>.json` (`web_start.sh`
  passes `build/rust-web/bench`) and printing a one-line headline. With a cert file as its
  fourth argument it serves HTTPS, which a phone on the LAN needs (WebGPU and threaded
  WebAssembly need a secure context).
- **Rebuild on save.** While serving, `web_start.sh` fingerprints the sources every 2 s
  and rebuilds when they change, labs first (`--no-watch` turns it off). An edit saved while a build
  is running, the first one included, starts another build after it
  (`tools/tests/web_start_watch.py`). It writes `building` /
  `failed` / a fresh id to `build/rust-web/web-build-id`, served as `GET /build-id`; the
  poller injected into the served `index.html` retitles the tab "Rebuilding…" or "Build
  failed", and reloads it once a new build is ready.

**An Android phone on USB** needs no certificate, because `localhost` is a secure context:

```
adb reverse tcp:8080 tcp:8080
adb shell "am start -a android.intent.action.VIEW -p com.android.chrome -d 'http://localhost:8080/?replay=1&minutes=10&label=pixel8'"
adb shell dumpsys thermalservice     # "Thermal Status" (0 = not throttling); VIRTUAL-SKIN is the case, G3D the GPU
adb shell cat /sys/class/misc/mali0/device/cur_freq     # the GPU clock in kHz (Mali phones)
```

Read the "Current temperatures from HAL" list, as the cached one above it can be old. USB also charges the
phone, which adds heat. Use `./web_start.sh --no-watch`, since a rebuild reloads the page and loses the run.

Web autoplay policy suspends audio until a user gesture, so a replay that boots straight
from the URL never starts audio. Audio is measured by `web_check.mjs sound` below.

## Device targets

`python3 tools/device_targets.py [report.json | dir ...]` prints the table below from
stored reports (default folder `build/bench-results`; pass `build/rust-web/bench` for web
runs): the newest report per device class (`device.os/model`, `(web)` for a browser run)
and variant (the label's `-off-<nodes>` part, `rust-viewer` for labels starting with it,
else `full`), with `busy_ms` and `draw_phase_ms` p95/p99. A `-` means the report has no
such samples. `--self-test` checks it on synthetic reports. Re-run it and paste the output
here after measuring on a new device.

| Device class | Variant | busy p95 ms | busy p99 ms | draw_phase p95 ms | draw_phase p99 ms | Report |
|---|---|---|---|---|---|---|

No reports from the Rust game have been tabled yet.

## Web audio dropouts

`node tools/web_check.mjs sound [--seconds=60] [--runs=3] [--busy=n]` on a build from
`tools/build_viewer_web.sh`. Each run starts a stage in a fresh headless Chromium, holds the
throttle, taps the steering and resets to the road now and then, until it has `--seconds` of
driving; only time on a live stage with the engine sounding counts, and a stage that ends is
started again. It does this once without and once with
`n` extra Workers spinning (default twice the CPU threads). It prints a table and writes
`build/web-check/sound.json`:

- `dropoutsPerMin`, `silentMsPerMin`: how often the worklet ran out of rendered sound, and
  how much was silent (`window.__audioStats()`, also a line in the P overlay).
- `dropoutsBefore`: dropouts counted between the first fill and the start of the window.
- `audioClockLagMs`: how far the audio clock fell behind the page clock over the driving time. A
  few ms is measurement noise; more means the browser's audio thread itself ran late, which
  the counter cannot see.
- `drivenS`, `restarts`: the driving time measured, and how often a stage had to be restarted.
- `fps`: frames the game drew a second, which its frame cap holds below the browser's refresh rate.

It ends by killing the game's workers and fails unless the counter then counts the silence.
Headless Chromium runs muted, so no real sound device is involved. Compare settings on the
same machine with nothing else running.

Baseline on a 15-thread Mac, three 60 s runs each, with a 2048-frame lead and a pool of four:

| busy Workers | run | dropouts/min | silent ms/min | fps |
|---|---|---|---|---|
| 0 | 1, 2, 3 | 0, 0, 0 | 0, 0, 0 | 59, 60, 60 |
| 150 | 1, 2, 3 | 0, 0, 0.99 | 0, 0, 80.3 | 60, 60, 60 |

## Draw calls

Web is draw-call bound (CLAUDE.md, "Draw calls"). The report's `draw_breakdown` gives the
peak frame's instanced draw calls: `draws` in total and `by_owner` split by terrain level or
pipeline (`Tree`, `Cover`, `Plain`, …), not counting the car, props pass, effects or UI; the in-game P overlay lists every drawn object's count, tris
and draws live (`Perf` in `crates/app/src/shell/perf_overlay.rs`, fed by `crates/render/src/stats.rs`).

## Scripted steps

`trace::act` (`crates/game/src/trace.rs`) runs the steps in `Game::script` (`set_rally`, `money`, `wreck`),
each at its own tick. Tests: `crates/game/tests/game.rs`.
