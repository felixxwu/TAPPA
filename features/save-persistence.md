# Save / Persistence

**Source:** `crates/game/src/save.rs` (the document's shape, loading with fallbacks, `migrate`,
`sanitise`, the write), `crates/game/src/profile.rs` (`Profile`, the in-memory save and its debounce),
`crates/game/src/persist.rs` (`Persist`, which moves the game's progress in and out of the profile),
`crates/platform/src/storage.rs` (`Storage`, `save_dir`), `crates/app/src/link.rs` (`PlatformStore`).

**Tests:** `crates/game/tests/save.rs` (fallbacks, newer and older files, backfill, roster pruning,
the `.bak`, also when it does not fit, the new-game reset), `crates/game/tests/persist.rs` (progress, car and free roam surviving a
restart, the wipe, the warning when saving fails, a Godot-written save being picked up), `crates/platform/src/lifecycle.rs`
(`going_away_events_flush`).

The profile is one JSON document, `profile.json`, holding everything the player's progress changes
plus device settings. `Game::profile` is the live copy; `Persist` saves and loads it, and the cloud
layer ([cloud-save.md](cloud-save.md)) uploads a copy.

## Where it is stored

Saves go through the `save::Store` trait (named text blobs). The app's store is
`PlatformStore(platform::storage::Storage)`:

- **Native:** one file per key in `platform::storage::save_dir()`, which is the Godot version's
  folder (`~/Library/Application Support/Godot/app_userdata/TAPPA` on macOS, `%APPDATA%\Godot\...` on
  Windows, `~/.local/share/godot/...` elsewhere), so saves from the Godot build are found. Each write
  goes to `<key>.tmp` and is renamed over the real file.
- **Web:** `localStorage`, one item per key. It is synchronous, so a write has landed when `set`
  returns.

Tests use `save::MemStore`.

## The document

`save::default_profile()` is the whole schema:

- `schema_version`: `SCHEMA_VERSION` (9). Anything else is refused (see Durability).
- `created_utc` / `updated_utc`.
- `next_instance_id`, `cars` (`KEY_CARS`), `world` (`KEY_WORLD`): owned-car instances and the world
  block of the Godot-era layout. The game reads them in `sanitise` and the cloud's progress test
  but writes neither.
- `settings`: a flat `{key: value}` bag, read and written with `Profile::get_setting` /
  `set_setting` / `erase_setting`. Settings are never uploaded to the cloud.
- `cloud_revision`, `cloud_uid`, `cloud_upload_hash`, `unsynced`: cloud bookkeeping. `unsynced` is persisted on purpose,
  so offline progress still reads as unsynced after a relaunch.
- `used_teleport_anywhere`: declared, but nothing reads or sets it.

Unknown keys are kept as they are. **Declare every top-level key you write in `default_profile()`**:
`Profile::save` prints an error naming any key it doesn't know (`undeclared_keys`).

**Credentials are not stored here.** The sign-in session lives in a separate `auth.json` (and the
multiplayer guest's in `guest_auth.json`), never uploaded ([cloud-save.md](cloud-save.md)).

### The game's progress lives in `settings`

`Persist` keeps the career in settings keys, the same keys the Godot version used:

| Key | What |
|---|---|
| `level_money` | `Profile::money` |
| `level_cars` | `Profile::cars`, the owned car ids |
| `level_car` | `Profile::owned`, the driven car's record (`model_id`, `parts`, `tuning`; see [upgrade-catalogue.md](upgrade-catalogue.md)) |
| `roam_saved` | free roam's car, parts, engine swap and spot (`owned`, `level`, `x`, `z`, `yaw`, `active`); `Game::roam_save`, every `ROAM_SAVE_EVERY_S` while roaming; stays on the device |
| `car_tuning` | each car's Tune sliders, `{car id: tuning}` (`fitting::TUNING_KEY`; see [tuning.md](tuning.md)) |
| `run_saved` | the solo run in progress, saved after each cleared stage and each upgrade (`saved::SAVED_KEY`; see [rally-runs.md](rally-runs.md)) |
| `level_rally` | the rally shown |
| `STATS_KEY`, `GARAGE_KEY` | run stats and bought parts (`crates/game/src/world_systems/run/`) |

`Persist::frame` writes money, cars and the driven car when they differ from what it last wrote
(`record`), free roam every few seconds, and the rally when it changes. `Persist::start` loads the
profile and applies those keys to the game (`apply`): a saved car whose model is still in the
catalogue becomes the driven car and is fitted. A new player gets the starter car (`give_starter_car`).
A save for the car already being driven keeps its damage; a save for another car starts it whole.

`apply` also fills `car_tuning` from the records in `level_car`, `roam_saved` and `run_saved` for cars
that have no entry yet, because saves from before that key kept tuning only there.
`Persist::new_game` erases every `PROGRESS_SETTINGS` key, `roam_saved` and the `RETIRED` keys
(left by older versions) and resets the profile.

## API (`Profile`)

- `load_or_new(store)`; `save(sync, now)`, debounced: `sync = true` also stamps `updated_utc`, sets
  `unsynced` and asks the cloud for a push; `false` (every `set_setting`) only writes to disk.
- `tick_save(store, now)` writes once the debounce is due; `save_now`; `flush_and_sync` (write now and
  ask the cloud to push now).
- `reset_new_game(store)`: a fresh profile keeping `settings`, `cloud_revision` and `cloud_uid`, so
  the wipe's upload lands above the old cloud copy.
- For the cloud layer: `has_unsynced`, `mark_synced`, `adopt_profile` (a downloaded profile through
  the same `migrate` + `sanitise` as a file, keeping this device's settings) and
  `write_conflict_backup` (`profile.json.conflict.bak`).
- `grant_car` adds to the `cars` list, with an id above every id already listed even if `next_instance_id` lags behind.

## Durability

- **Backup:** `save::write_profile` copies the current file to `profile.json.bak` before writing, so
  one generation is kept. An unreadable current file is not copied: `.bak` keeps the last readable
  copy (the unreadable one is already in `profile.json.corrupt.bak`).
- **Debounced:** `save` arms a `SAVE_DEBOUNCE_SEC` (1 s) max-wait, so a burst of changes is one write.
- **Load fallback chain** (`save::load_or_new`): primary → `.tmp` (a write whose rename failed) →
  `.bak` → fresh default. An unreadable primary is first copied to `profile.json.corrupt.bak`, which
  nothing rotates.
- **No migration.** `migrate` refuses any profile whose `schema_version` is not exactly
  `SCHEMA_VERSION`, and the game starts on a fresh profile. A profile from a **newer** version (a
  stale cached web build, say) is first copied to `profile.json.newer.bak`. What survives is a key
  backfill from `default_profile()`, so a key added without a version bump appears on an existing
  profile.
- **Sanitise:** with a known model roster (`Profile::known_models`), cars whose `model_id` left the
  catalogue are dropped and `world.car` is repointed.
- **Flush on the way out:** the platform turns window and app events into `Lifecycle`; focus lost,
  hidden, paused and closing all flush (`Lifecycle::should_flush` → `Persist::flush` in
  `crates/app/src/play.rs`), as do quitting and the post-wipe reboot. Reloading or closing the web page
  counts as closing (`Runner::exiting` in `crates/platform/src/window.rs`; `tools/web_check.mjs play`
  leaves the page mid-drive and checks the save changed). Losing the graphics device on web flushes too
  ([rust-game.md](rust-game.md), "Lost graphics").
- **A failed write** (site data blocked in the browser, storage full, a folder that can't be written) is
  never fatal: the game plays on from memory and tries again every `SAVE_RETRY_SEC` (2 s) and on leaving the
  game. The first failure in a row is printed (`Save: could not write the profile`) and sets `Profile::save_failing`.
  While that is set, `account::drive` shows the "Progress is not being saved" popup when a menu is
  open, so it never interrupts driving, until the player has dismissed it once. A `.bak` that doesn't fit is printed and doesn't stop the save itself.
- **Blocked or cleared storage can't wipe the cloud copy:** it takes the sign-in (`auth.json`) with it, and a
  blank profile that signs in again takes the cloud's progress ([cloud-save.md](cloud-save.md)).
