# Testing

**Source:** each crate's `#[cfg(test)]` modules and `crates/*/tests/`. **Tests:** this page.

- Run a crate's tests with `cargo test --release -p <crate>`; the whole workspace or a whole crate
  only when the user asks. Release mode matters: the physics and level tests are slow in debug.
  After a change, run the specific tests: `cargo test --release -p <crate> --test <file> <name>`.
- Parallel runs are safe (temp files are keyed by process id, ports are bound to 0). Cargo serialises
  `cargo test` on the `target/` lock, so for real parallelism run `cargo test --no-run` once and then
  the binaries in `target/release/deps/` directly.

## Rules

- Strict TDD: turn each request into a failing test first, then implement. Test the real scenario the
  user described, not a mock of it.
- Never test tuning values (`config/game.toml`, authored catalogue entries): no pinned stats,
  ordering across entries, or "entry X exists". Test the logic that holds for any reasonable values.
  Sanity guards such as mass > 0 are fine. Ask: would a designer retuning this break the test?
- Never depend on a specific catalogue entry. Build synthetic input with the fields the code reads.
- Subagents write code and tests but never run them (`cargo check` is fine). The parent runs the
  targeted tests after every subagent reports. Exception: a `/repo-health` loop pass runs its own tests, because
  only one subagent works at a time there.
- Fix every failing test you see, including ones already failing. If a green test breaks, suspect the
  new change first; change the test only if the user asked for the behaviour to change.
- Don't poll shells to wait for background work; the harness sends a completion notification.
- Two tests count allocator calls and require none: `crates/synth/tests/no_alloc.rs` (the audio callback) and
  `crates/physics/tests/no_alloc.rs` (`Car::tick`, driving and scraping a wall).
- Tests that slow work stays off the physics tick count what was built on the calling thread
  (`physics::boxes_built_on_this_thread`, `build_jobs::cover_tiles_built_on_this_thread`,
  `Streamer::built_on_the_tick`), never time it ([level-streamer.md](level-streamer.md), "Pacing and threads").
- Synthetic cars: `physics::testing` (`fixture_cars`, `baseline_car`, `synthetic_setup`,
  `template`). `template()` is the default config on the catalogue's first car with
  its suspension geometry, tyre trail, camber loss, dampers and diff locks zeroed; tests that need one of those
  set it. Tests never depend on a particular catalogue entry's identity or numbers (CLAUDE.md).
- Tests on the real Hafren level need `tools/levels/hafren_5km.bake.bin` (`tools/fetch_bakes.sh`)
  and `benchmark/runs/hafren.rec`; tests that draw need `build/neutral` and a GPU. Without them they
  return early. `TAPPA_PARITY_REQUIRED=1` turns that into a failure, so set it for a full check.
- A test that can lack such an input reads it with `assets::testing::repo_file` or wraps the result in
  `assets::testing::or_skip` (`crates/assets/src/testing.rs`), never a bare `else { return }`. Anything
  that is always there (committed files, a level that must load) gets `unwrap`.
- `/repo-health` (`.claude/skills/repo-health/SKILL.md`) runs the whole-repo checks: clippy and every test, mutation
  tests, discarded errors, dependency audits, the replay, the web build, a review of its own commits, splitting big files, long functions, recurring bugs and stale docs. It
  commits each finished job on its own, never pushes, and logs each run in `plan/repo-health.tsv`.
- `node tools/web_check.mjs play` (menus, start a stage, drive, take a photo, save on leaving) and `... replay` run the built web game
  (`tools/build_viewer_web.sh`) in headless Chromium on the real GPU. They fail on any page error and save
  screenshots to `build/web-check/`. `play` also prints the wasm heap after loading and after driving; it never shrinks, so the load's peak is what a phone must give. However a check ends, its server and browser stop with it.
- `node tools/web_check.mjs sound` counts web audio dropouts while driving, with and without extra CPU load ([benchmark.md](benchmark.md), "Web audio dropouts").
- `node tools/web_check.mjs lost` takes the graphics device away mid-stage, in a menu, while loading and while the page closes, and checks the save, the message and Reload by key and tap (`--webgl` does the same on the WebGL fallback, where a panic behind the message while loading is expected). Run both after touching the page's error screen or `Player::frame`'s start.
- **Aborted requests.** `web_check.mjs` ends with a count of `net::ERR_ABORTED` requests, about 100 to 140 a run. They
  are harmless: the local server (`tools/bench_collector.py`) sends `Cache-Control: no-store`, and for such a
  file Chromium cancels the request as soon as the page has read its last byte. Every byte has arrived by then, so
  `preload` keeps the file and nothing is fetched again. The deployed files are `immutable` (`cloudflare/_headers`): served
  that way, the same build had no aborts, and the offline worker's requests for all the preload files came from the browser's cache.
  A preload that really fails still shows on the loading screen and fails the check.
- Browser-lab logic that is still JavaScript has node checks in `tools/tests/`
  (`node tools/tests/<name>.js`).
- The car splat tools have Python checks there too (`python3 tools/tests/car_splat_<name>.py`; needs
  numpy and Pillow), and so does the farm placer (`python3 tools/tests/add_farms.py`, same needs).
  `python3 tools/tests/geo_square.py` also needs `tools/geo/requirements.txt` and skips itself without it.
- `tools/dep_guard.sh` keeps the headless crates (`config`, `ui`, `game`) free of GPU, window,
  audio and browser dependencies.
