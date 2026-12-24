# Benchmark (the Hafren level replay)

**Sources:** `crates/app/src/game_loop.rs` (`replay_game`, `replay`, `load_game`),
`crates/app/src/perf.rs` (`Perf`, the report), `crates/app/src/main.rs` (`viewer --replay`),
`crates/app/src/web.rs` (`run_replay`, the web entry), `web/game/index.html` (the URL
flags), `crates/game/src/replay.rs` (`Recording`, the `.rec` format), the collector
`tools/bench_collector.py` (served by `web_start.sh`) and `tools/device_targets.py` (the
device targets table).

**Tests:** `crates/app/src/perf.rs` (`report_has_the_keys_the_benchmark_tools_read`),
`crates/app/src/viewer.rs` (`the_breakdown_counts_draw_calls_not_the_instances_in_them`),
`crates/app/src/game_loop.rs` (`a_long_frame_runs_at_most_eight_ticks`,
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
post is ignored) and returns it; the page keeps it as `window.__replay`. An Android build
runs the replay instead of the game when a `replay` file sits in its external data folder
(`crates/app/src/mobile.rs`), writing `report.json` beside it.

## The report

`Perf::report` writes schema `rally-bench/1`: `label`, `timestamp`, `device`
(`viewer::device_info`: os, GPU adapter name, web, gl), `stats` (`Perf::stats`: frame
count, duration, `fps_avg`, `fps_1pct_low` (inverse p99 frame), frame avg/p95/p99/max,
`spikes` at or over `SPIKE_MS` (28 ms), and `busy_*` / `draw_phase_*` avg/p95/p99/max,
nearest-rank percentiles), `scripts` (mean ms of `game.tick`, `present`, `draw`),
`draw_breakdown` (the renderer's draw calls by owner at the draw-call peak, sampled
every 30th frame, `World::breakdown`) and `frames` (per-frame `frame_ms`, `busy_ms`,
`draw_phase_ms`, `t_s`, `physics_ms`, `scripts_ms`).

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
  and rebuilds when they change (`--no-watch` turns it off). An edit saved while a build
  is running, the first one included, starts another build after it
  (`tools/tests/web_start_watch.py`). It writes `building` /
  `failed` / a fresh id to `build/rust-web/web-build-id`, served as `GET /build-id`; the
  poller injected into the served `index.html` retitles the tab "Rebuilding…" or "Build
  failed", and reloads it once a new build is ready.

Web autoplay policy suspends audio until a user gesture, so a replay that boots straight
from the URL never starts audio.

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

## Draw calls

Web is draw-call bound (CLAUDE.md, "Draw calls"). The report's `draw_breakdown` gives the
peak frame's instanced draw calls: `draws` in total and `by_owner` split by terrain level or
pipeline (`Tree`, `Cover`, `Plain`, …), not counting the car, props pass, effects or UI; the in-game P overlay lists every drawn object's count, tris
and draws live (`Perf` in `crates/app/src/shell/perf_overlay.rs`, fed by `crates/render/src/stats.rs`).

## Game-state event log

`crates/game/src/trace.rs` snapshots the game each tick (`trace::read`) and turns two
snapshots into events in a fixed kind order (`trace::diff`), collected in `Game::events`
by `Game::trace_tick`; `trace::act` runs a scripted step (`set_rally`, `money`, `wreck`)
from `Game::script`. Tests: `crates/game/tests/game.rs`.
