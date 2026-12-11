# Boot, new game and the save's world block

**Source:** `crates/game/src/persist.rs` (`Persist`), `crates/game/src/profile.rs` (`Profile`),
`crates/game/src/save.rs` (`KEY_WORLD`, `sanitise`), `crates/app/src/play.rs` (`Player::start_car`,
`start_play`).

**Tests:** `crates/game/tests/persist.rs`, `crates/game/tests/save.rs`.

## Boot

There is no title menu: the game loads straight into the Hafren level. `Player::start_car` picks the
car to load: the one the user named (`--car=`, or the one an `--inputs=` replay needs), else
`Persist::starting_car` (the saved `level_car` setting's model, if the catalogue still has it), else
`config/game.toml` `level_car_id`. Once the level is loaded, `start_play` calls `Persist::start`, which
loads the profile (`Profile::load_or_new`), applies the saved progress (`apply`: money, owned cars,
the driven car and its parts, the active rally), gives a first-time player the driven car as their
only owned car (`give_starter_car`), and starts cloud sync. `Persist::place_saved` then puts the car
where it was saved (the `level_pose` setting, only if saved on the same `level_path`), else on the
level's spawn.

## New game (Wipe)

The settings page's Wipe (`pages/settings.rs`), once confirmed (`pages/confirm.rs`, "Wipe
everything"), queues `Cmd::Wipe` (`pages/menus.rs` `popup_key`), which `pages/account.rs` runs as
`Persist::new_game`: it
erases the level's settings (money, cars, car, pose, rally, run stats, XP, garage and the retired keys
in `RETIRED`), resets the profile to `save::default_profile` keeping only `cloud_revision`,
`cloud_uid` and `settings` (`Profile::reset_new_game`), restores `level_start_money` and the authored
`level_car_id`, gives the starter car, respawns at the spawn and publishes the wipe to the cloud
(`publish_local_wipe`).

## The world block (`save::KEY_WORLD`)

The profile still carries a `world` object, empty in a new profile (`default_profile`). Nothing in the
game writes it; the level keeps its progress in settings (above). It is read in two places:
`save::sanitise` repoints or clears its `car` if that owned car is gone, and the cloud's
`has_progress` / `describe_profile` (`crates/game/src/cloud/sync.rs`) count its `lit` and
`drive_time` keys from older saves. **Schema:** `save::SCHEMA_VERSION` is 9; a profile with any other
version is not migrated (`migrate` returns `None`) and the player starts fresh, a newer one first
copied to `profile.json.newer.bak`.
