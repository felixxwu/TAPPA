# Boot, new game and the save's world block

**Source:** `crates/game/src/persist.rs` (`Persist`), `crates/game/src/profile.rs` (`Profile`),
`crates/game/src/save.rs` (`KEY_WORLD`, `sanitise`), `crates/app/src/play.rs` (`Player::start_car`,
`start_play`).

**Tests:** `crates/game/tests/persist.rs`, `crates/game/tests/save.rs`.

## Boot

The game loads straight into the Hafren level, with the run's main screen over it
([menus.md](menus.md)). `Player::start_car` picks the car to load: the one named with `--car=`, else
`Persist::starting_car` (the saved `level_car` setting's model, if the catalogue still has it, else
`config/game.toml` `level_car_id`). An `--inputs=` replay without `--car=` loads the benchmark
recording's car instead, and the saved car, if there is one, replaces it below.

Once the level is loaded, `start_play` calls `Persist::start_in`. It runs `Persist::start`, which:

- loads the profile (`Profile::load_or_new`);
- applies the saved progress (`apply`: money, owned cars, the driven car and its record, the active rally);
- gives a player who owns no car the driven one (`give_starter_car`);
- restores the volumes and the camera;
- starts cloud sync, on the first boot only.

`start_in` then switches to the car named with `--car=` if the save put another one back. The game saves
it as the driven car, so the next launch without `--car=` opens in it too.

`Persist::place_saved` puts the car where it was saved (the `level_pose` setting, only if saved on the
same `level_path`), else on the level's spawn; an `--inputs=` replay skips this. The main screen then
takes over: `Game::run_menu_boot` strips the car's parts and `run_scenic` moves it to a random rally's
start or finish, so the saved pose shows only on a level without rallies. A player who left during free
roam goes back into it, in the car and at the spot kept in the `roam_saved` setting
(`roam_resume_on_boot`), even over `--car=`.

## New game (Wipe)

The settings page's Wipe (`pages/settings.rs`), once confirmed (`pages/confirm.rs`, "Wipe
everything"), queues `Cmd::Wipe` (`pages/menus.rs` `popup_key`), which `pages/account.rs` runs as
`Persist::new_game`: it
erases the progress settings (`PROGRESS_SETTINGS` in `profile.rs`, the pose, the free-roam save and the
retired keys in `RETIRED`), resets the profile to `save::default_profile` keeping only `cloud_revision`,
`cloud_uid` and `settings` (`Profile::reset_new_game`), restores `level_start_money` and the authored
`level_car_id`, gives the starter car, respawns at the spawn and publishes the wipe to the cloud
(`publish_local_wipe`). The app then boots again ([cloud-save.md](cloud-save.md)).

## The world block (`save::KEY_WORLD`)

The profile still carries a `world` object, empty in a new profile (`default_profile`). Nothing in the
game writes progress to it or uses it; the level keeps its progress in settings (above). Only
`save::sanitise` still touches it, in older saves: it repoints its `car`, or empties the block, if that
owned car is gone.

**Schema:** a profile whose version is not `save::SCHEMA_VERSION` is not migrated (`migrate` returns
`None`) and the player starts fresh, a newer one first copied to `profile.json.newer.bak`.
