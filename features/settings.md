# Settings — adding one, and where it lives

**Sources:** `crates/game/src/pages/settings.rs` (the page builder: `SettingsPage`,
`CATEGORIES`, the option tables, `SettingsModel`), `crates/game/src/pages/menus.rs` →
`Menus::settings_key` / `Menus::set` (turns a press into an `Effect`), `crates/app/src/shell.rs`
→ the `Effect` match in `Shell` (applies and saves it), and `game::profile::Profile`
`get_setting` / `set_setting` / `erase_setting` (`crates/game/src/profile.rs`).

**Tests:** `crates/game/tests/pages.rs` (`settings_back_steps_out_of_a_sub_page_then_the_menu`,
`controls_page_walks_rows_and_columns_and_back_leaves`,
`dev_page_buttons_are_reachable_in_order_and_back_leaves`,
`fullscreen_button_shows_only_where_it_works_and_is_reachable_by_nav`,
`the_display_toggles_are_reachable_by_nav`, `the_camera_settings_offer_every_camera_mode`),
`crates/ui/tests/ui.rs` → `every_registered_page_is_navigable`.

The settings page opens from the pause menu ([menus.md](menus.md)). Its categories
(`CATEGORIES`): Audio, Display, Camera, Key bindings (hidden on touch), Mobile controls,
Account, Reset progress, plus Dev.

**Two things every new setting needs, both easy to miss:**

1. **It must be read back at boot or wherever it is used.** Writing `set_setting` at toggle
   time only means the choice silently won't survive a restart unless the code that uses it
   reads the profile. `racing_line_on` (`world_systems/run/game.rs`) and `steer_assist_on`
   (`crates/game/src/tick.rs`) are the pattern to copy: the consumer reads
   `profile.get_setting(KEY)` with a default each time it needs it.
2. **Its row must be keyboard + gamepad navigable**, with a nav test — see
   [menu-navigation.md](menu-navigation.md). This is a CLAUDE.md rule for every menu change.

`get_setting` / `set_setting` is a generic key → JSON map in the save profile, so a new
setting needs no save-format change — see [save-persistence.md](save-persistence.md).

## Every persisted setting owns its key next to its consumer

The settings page does not own any setting. Each key is a `const` in the module that uses
it, which also owns its default:

| Setting | Key const | Read by |
|---|---|---|
| Mobile control scheme | `game::touch::SETTING_KEY` | `touch::scheme_from_setting` (each HUD frame, `Shell::paint_hud`) |
| Racing line | `world_systems::run::game::RACING_LINE_KEY` | `racing_line_on` |
| Steering assist | `game::tick::STEER_ASSIST_KEY` | `steer_assist_on` |
| Key bindings | `game::input::remap::SETTING_KEY` | `play.rs` `sync_bindings`, `Shell::open_pause` |
| Dev mode | `DEV_MODE_KEY` (`crates/app/src/shell.rs`) | `dev_mode` |
| Camera mode | `game::camera::manager::SETTING_KEY` | saved when C cycles the camera (`play.rs`) |

Two rules:

- **Never put a setting's key or read-back on the settings page.** A gameplay or rendering
  module would then depend on the UI to know how to behave.
- **Never write the player's choice into `config::Config`.** The config is the authored
  baseline a setting's default comes from; the choice goes in the profile.

The menu's own copy of the values (`SettingsModel`) is refreshed from the profile when the
pause menu opens (`Shell::open_pause`, and the per-frame sync in `Shell::prepare`).

## Pages

- **Audio:** Master and Music sliders → `Audio::set_master_volume` / `set_music_volume`.
- **Display:** frame-rate options (`FPS_OPTIONS`), Fullscreen (only where
  `SettingsModel::can_fullscreen`, i.e. not iOS/Android; toggles the window), Racing line,
  Steering assist.
- **Camera:** Chase / Bonnet / Cockpit (`CAMERA_OPTIONS`) → `CameraManager::set_mode`.
- **Key bindings:** one row per action (`BINDINGS`), a keyboard and a controller column;
  press a cell, then a key or button. See [controls.md](controls.md).
- **Mobile controls:** the six touch layouts (`SCHEME_OPTIONS`), see
  [mobile-controls.md](mobile-controls.md).
- **Account:** cloud sign-in, sync, delete account ([cloud-save.md](cloud-save.md)).
- **Reset progress:** a confirm popup (`confirm::wipe_progress`), then `Persist::new_game`
  erases the world's keys (money, cars, car, pose, rally, run stats, XP, garage), resets the
  profile, gives the starter car, respawns and, when signed in, clears the cloud save. Once
  done, `Shell::reboot` reloads the game behind the loading cover ([loading.md](loading.md)).
- **Dev** (always shown): Add money (`DEV_MONEY_GRANT`), Level up, Weather (cycles
  `Game::dev_force_weather` through Auto and the pool, not saved; see [weather.md](weather.md)),
  Dev mode (saved; with it on, F jumps to the stage finish).

There is no Graphics page: the level tunes its draw distances live — see
[adaptive-graphics.md](adaptive-graphics.md).

## Known gaps

- The frame-rate options change only the menu's highlight: `Effect::Fps` is ignored in
  `Shell`, and `game::shell::fps` (`SETTING_KEY`, `resolve`, `default_cap`) is not called.
- Master and Music volumes are not saved.
- The Camera page doesn't save its pick, and the saved camera mode is never read back
  (`Game::load` builds `CameraManager::new(&config, None)`).
