# A newer cloud save waits until the player is in the menus

**Status:** 2026-12-26. Not started. One decision is open (section 3).

**Depends on:** nothing. `Activity` (`crates/game/src/world_systems/activity.rs`) says whether the player is in the menus.

## 1. Why

A newer save from another device can arrive at any moment. `Sync::apply_remote` (`crates/game/src/cloud/sync.rs`) puts it straight into the profile (`Profile::adopt_profile`), then `Persist::apply` (`crates/game/src/persist.rs`) works out what to change in the game that is running. Each piece of running state (the car being driven, its damage, its tuning, free roam, a saved run) needed its own rule there, and each missing rule was a bug: `6e1ec55`, `6d13afc`, `fa7c940`, `9f38a0d`. Wipes add their own cases: `6e0fb4f`, `b0b149c`.

## 2. The change

1. `Sync` gets a held save: a `Remote` that is newer and accepted, but not yet in the profile. Holding it in `Persist::apply` is too late, because the profile has already been replaced by then.
2. The game tells `Cloud` each frame whether a save may land: only when `WorldSystems::in_menu()`. Pulls that find a newer save while it may not land store it as held. A still newer one replaces it.
3. Uploads stop while a save is held (`Sync::may_start`, `push_inner`). Otherwise this device would overwrite the save it is holding back. The local save on disk goes on as usual.
4. In the menus the held save lands through `apply_remote`, and `Persist::apply` runs the same steps as at startup. Its branches for `game.roaming()` and `systems.run()` then go away.
5. A progress wipe doesn't wait: it ends the run or free roam and applies at once. Otherwise a wiped account keeps playing with old money.
6. Signing out, switching account (`reset_for_account`) and closing the game drop the held save. Nothing is lost, since the cloud still has it and the next start pulls it.

## 3. Open: progress made while a save is held

If the player earns money during the run, both sides have moved by the time the held save lands. Proposed: treat it as the conflict it is and show the existing conflict choice (`raise_conflict`, `crates/game/src/pages/conflict.rs`) at the main menu. The other choice is to take one side silently, which loses progress. **Ask the user before building this part.**

## 4. Tests

In `crates/game/tests/persist.rs` and `cloud.rs`, for a run, a replay, spectating and free roam:

- a newer save arriving changes nothing in the profile, the car or the run, and nothing is uploaded;
- back in the menus the game matches one freshly started from that save;
- a wipe applies at once and ends what is going on;
- quitting the game with a save held loses neither side.

Keep the regression tests of the commits above. Those that check a save landing mid-run change to check that it waits.

## 5. Docs

`features/cloud-save.md`, and the `persist.rs` and `cloud/sync.rs` notes in `features/code-notes/game.md`.
