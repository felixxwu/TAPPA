# Testing

**Source:** each crate's `#[cfg(test)]` modules and `crates/*/tests/`. **Tests:** this page.

- Run a crate's tests with `cargo test --release -p <crate>`; the whole workspace with
  `cargo test --release --workspace --no-fail-fast`. Release mode matters: the physics and level
  tests are slow in debug.
- Synthetic cars: `physics::testing` (`fixture_cars`, `baseline_car`, `synthetic_setup`,
  `template`, `FlatGround`). `template()` is the default config on the catalogue's first car with
  its suspension geometry, tyre trail, camber loss and dampers zeroed; tests that need one of those
  set it. Tests never depend on a particular catalogue entry's identity or numbers (CLAUDE.md).
- Tests on the real Hafren level need `tools/levels/hafren_5km.bake.bin` (`tools/fetch_bakes.sh`)
  and `benchmark/runs/hafren.rec`; without them they return early. `TAPPA_PARITY_REQUIRED=1`
  turns a missing file into a failure.
- Browser-lab logic that is still JavaScript has node checks in `tools/tests/`
  (`node tools/tests/<name>.js`).
- `tools/dep_guard.sh` keeps the headless crates (`config`, `ui`, `game`) free of GPU, window,
  audio and browser dependencies.
