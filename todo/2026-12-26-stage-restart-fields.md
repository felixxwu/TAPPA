# Nothing carries over into a restarted stage unnoticed

**Status:** 2026-12-26. Done. `at` starts at the ghost line's start, `restart` puts the coins back, and `Attempt` (`crates/game/src/world_systems/mod.rs`) also holds the stuck and off-road clocks.

**Depends on:** nothing.

## 1. Why

A reset that lists what to clear forgets what is added later. Fixed one at a time: the start line crowd (`db670ed`), felled trees (`f913f69`), the replay's trees and crowds (`de9e086`), and the first try and the retry differing (`3e59feb`). `3140bc7` solved it for the car: `Car::stop_driving` names every field, so a new one doesn't compile until someone decides. `ChaseCamera::retarget` does the same.

`Run::restart` (`crates/game/src/world_systems/run/mod.rs`) still lists only what it clears.

## 2. The change

1. `Run::restart` unpacks `self` with every field named and no `..`. Fields that stay are written `field: _`.
2. Decide these on the way, since `restart` leaves them alone today:
   - `at`, where the car last was: still the end of the failed try until the first tick. Probably needs clearing.
   - `paid`: is cleared, and must stay so, or the retried stage pays nothing.
   - `stats_counted`: stays, since the run is counted once and not per stage.
   - `earned`: stays, since stunt money from a failed try is kept.
   - `coins`: put back by `spend_retry` from `start_coins`; consider moving that into `restart`.
3. The same for `Game::stand_at_start` (`run/game.rs`), which every try goes through. It clears state in `WorldSystems`, which has many fields that have nothing to do with a stage. Group the ones that belong to one stage (`tape`, `stunt_base`, the wreck state) in a struct of their own, and replace it whole.

## 3. Tests

- `a_restarted_stage_drives_exactly_like_its_first_try` (`crates/game/tests/run_level.rs`) stays the check on the whole.
- A unit test in `run/mod.rs`: a run driven, failed and retried equals a fresh one at its start, apart from the fields that stay.

## 4. Docs

`features/rally-runs.md` (Failed and retry) and `features/code-notes/game.md` (`stand_at_start`, `run/mod.rs`).
