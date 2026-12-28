# Settings — adding one, and where it lives

**Sources:** `crates/game/src/pages/settings.rs` (the page builder: `SettingsPage`,
`PAGES` (row key to page), the option tables, `SettingsModel`), `crates/game/src/pages/menus.rs` →
`Menus::settings_key` / `Menus::set` (turns a press into an `Effect`), `crates/app/src/shell/effects.rs`
→ `Shell::apply` (applies and saves it) and `show_saved_settings` (reads it back), and `game::profile::Profile`
`get_setting` / `set_setting` / `erase_setting` (`crates/game/src/profile.rs`).

**Tests:** `crates/game/tests/pages.rs` (`settings_back_steps_out_of_a_sub_page_then_the_menu`,
`controls_page_walks_rows_and_columns_and_back_leaves`,
`dev_page_buttons_are_reachable_in_order_and_back_leaves`,
`fullscreen_button_shows_only_where_it_works_and_is_reachable_by_nav`,
`the_display_toggles_are_reachable_by_nav`, `the_camera_settings_offer_every_camera_mode`),
`crates/ui/tests/ui.rs` → `every_registered_page_is_navigable`.

The settings page opens from the pause menu, the main screen and the gear on every run page ([menus.md](menus.md)). The top list is
kept short enough not to scroll: Audio, Display (Camera and Frame rate are inside it), Controls (Mobile
controls is inside it; on touch the Mobile controls row takes its place), Account and progress (Reset
progress is inside it), plus Dev. Back steps up one level and lands on the row that was opened
(`Settings::key`). Put a new setting inside one of these before adding a row.
Test: `the_settings_list_fits_a_window_without_scrolling_and_back_lands_on_the_row_that_was_opened`.

**Two things every new setting needs, both easy to miss:**

1. **It must be read back at boot or wherever it is used.** Writing `set_setting` at toggle
   time only means the choice silently won't survive a restart unless the code that uses it
   reads the profile. `racing_line` (`world_systems/run/game.rs`) and `steer_assist_on`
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
| Racing line | `world_systems::run::game::RACING_LINE_KEY` | `racing_line` |
| Rear-view mirror | `game::hud::live::MIRROR_KEY` | `hud::live::mirror_on` (off unless true) |
| Speed camera flash | `game::trap_scene::FLASH_KEY` | `trap_scene::flash_on` (on unless false) |
| Steering assist | `game::tick::STEER_ASSIST_KEY` | `steer_assist_on` |
| Key bindings | `game::input::remap::SETTING_KEY` | `local_player.rs` `sync_bindings`, `Shell::show_saved_settings` |
| Dev mode | `DEV_MODE_KEY` (`crates/app/src/shell.rs`) | `dev_mode` |
| Camera mode | `game::camera::manager::SETTING_KEY` | saved when C cycles the camera (`play.rs`) |

Two rules:

- **Never put a setting's key or read-back on the settings page.** A gameplay or rendering
  module would then depend on the UI to know how to behave.
- **Never write the player's choice into `config::Config`.** The config is the authored
  baseline a setting's default comes from; the choice goes in the profile.

The menu's own copy of the values (`SettingsModel`) is refreshed from the profile every
frame (`Shell::show_saved_settings`, called by `Shell::prepare`), so it is right whether Settings opens
from the pause menu or the main screen. Test: `a_rebind_from_the_main_menus_settings_…` in
`crates/app/src/shell/effects.rs`.

## Pages

- **Audio:** Master, Music, Engine and Effects sliders → `Audio::set_master_volume` / `set_music_volume` /
  `set_engine_volume` / `set_effects_volume`, saved as `master_volume` / `music_volume` / `engine_volume` / `effects_volume` and restored at start (`persist::restore_device_settings`).
  A **Reset to defaults** button (`reset_audio`) under them sets all four to `SettingsModel::default` and saves them, with no confirm.
- **Display:** its own **Frame rate** submenu (`SettingsPage::FrameRate`, opened by key `frame_rate`, back returns to Display) with the frame-rate options (`FPS_OPTIONS`: Auto, 30, 60, Uncapped; Auto = `fps::AUTO`, resolved each frame by `fps::resolve_auto` to the monitor refresh rate rounded down, read from winit every 2 s in `play.rs` and 60 when unknown; saved as `fps_cap`; `play.rs` waits out the rest of
  each frame's budget, `game::shell::fps::wait_ms`; the desktop default is `target_fps = -1` (Auto): with vsync (`present_mode = fifo`) an uncapped game queues frames in bursts, a quick few then a long wait, which measured as a 95th-percentile frame of 34 ms against 19 ms with a 58-60 cap), plus the Display toggles: Fullscreen (only where
  `SettingsModel::can_fullscreen`, i.e. not iOS/Android; toggles the window),
  Rear-view mirror (off by default, `Effect::Mirror`), Speed camera flash (on by default, `Effect::TrapFlash`), Steering assist.
- **Racing line** (`SettingsPage::RacingLine`, inside Display): Off, Braking only, Line only or Full
  (`run::game::RACING_LINES`, names only, no descriptions) → `Effect::RacingLine`, saved as a number in `racing_line`.
  An older save's `true` reads as Full and `false` as Off.
- **Camera** (inside Display): Chase / Bonnet / Cockpit (`camera::manager::MODES`) → `CameraManager::set_mode`, saved as `camera_mode` and
  restored at start.
- **Controls:** a menu (`SettingsPage::Controls`) with the Gearbox automatic/manual toggle and submenus, each its own `SettingsPage`: Mobile controls (below), Key bindings (`Bindings`), Racing wheel (`Wheel`: set-up button and the wheel sliders) and Connected devices (`Devices`, then `Device(n)`). Back steps out one level. What follows describes the contents of those pages, top to bottom: key bindings, racing wheel, connected devices. Bindings: one row per action (`BINDINGS`), a keyboard and a controller column;
  press a cell, then a key or button. See [controls.md](controls.md). Racing wheel: Set up racing wheel, Force feedback, Wheel damping, Road feel (`ffb_rumble`, `Effect::FfbRumble`), Invert force feedback (`ffb_invert`, `Effect::FfbInvert`, profile `ffb_invert`, `persist::saved_ffb_invert`, default from `config/game.toml`), Pedal deadzone (`pedal_deadzone`, `Effect::PedalDeadzone`, profile `pedal_deadzone`, `PEDAL_DEADZONE_RANGE`, default `input::wheel::DEFAULT_PEDAL_DEADZONE` = 1%; `play/controls.rs` `drive_input` runs the final throttle and brake, from keys, gamepad triggers and wheel pedals alike, through `input::wheel::apply_pedal_deadzone`), Steering range / Steering response (`wheel_lock`, `wheel_linearity`; profile keys of the same names, ranges `WHEEL_*_RANGE`; `persist::apply_wheel_feel` copies a saved value over `WheelConfig::lock_share` / `linearity` each frame, so an unset one keeps what `wheel.json` says; a `wheel_deadzone` left in an old profile, from when it had a slider, is ignored). Test: `the_controls_page_holds_bindings_and_every_wheel_setting_…`. Connected devices: lists Keyboard, Mouse, Touch screen (touch only) and every
  controller; picking one opens `SettingsPage::Device(i)`, a report with one focusable row per line (so up/down
  scrolls it). The controller part comes from `platform::dinput::reports` on Windows (DirectInput `EnumObjects`: every axis, button and hat by name; Windows' gamepad layer, and so `gilrs`, shows the Moza R3 as 2 axes and no buttons), else `platform::pads::reports` (fresh `gilrs` instance: name, ids, mapping,
  force feedback and every axis and button the device has, with its raw code and mapped name; values are not live,
  `Pads.bat` shows those). `Menus::probe` supplies it (set in `Shell::new`), `Menus::refresh_devices` runs it when the
  page opens and on its Refresh button. Test: `crates/game/tests/pages.rs` `input_devices_list_every_device_…`.
- **Force feedback slider:** a row on the Racing wheel submenu (key `ffb`, `Effect::FfbScale`). Saved in the profile as `ffb_scale` (slider position 0-1, `persist::saved_ffb_slider`, default `ffb_slider_default` in `config/game.toml`); the strength is the position squared (`persist::ffb_scale_of`, so the bottom third of the slider covers 0-10%, and the label shows the strength), and `play/wheel.rs` multiplies `ffb_gain` by it. Test: `force_feedback_slider_is_reachable_by_keyboard_…`.
  Under it a **Wheel damping** slider (key `ffb_damper`, `Effect::FfbDamper`, profile `ffb_damper`, `persist::saved_ffb_damper`, default `ffb_damper` in `config/game.toml`) sets the damper effect's strength. Test: `wheel_damping_slider_is_reachable_by_keyboard_…`.
- **Mobile controls** (inside Controls; in the top list on touch): the six touch layouts (`SCHEME_OPTIONS`), see
  [mobile-controls.md](mobile-controls.md).
- **Account and progress:** cloud sign-in, sync, delete account ([cloud-save.md](cloud-save.md)).
- **Reset progress** (inside Account and progress, hidden while deleting the account): a confirm popup (`confirm::wipe_progress`), then `Persist::new_game`
  erases the world's keys (money, cars, car, pose, rally, run stats, garage), resets the
  profile, gives the starter car, respawns and, when signed in, clears the cloud save. Once
  done, `Shell::reboot` reloads the game behind the loading cover ([loading.md](loading.md)).
- **Dev** (always shown): Add money (`DEV_MONEY_GRANT`), Weather (cycles
  `Game::dev_force_weather` through Auto and every weather in the catalogue (snow included, which turns the whole map snowy), not saved; see [weather.md](weather.md)),
  Dev mode (saved; with it on, F jumps to the stage finish, and in the rally pick wins the highlighted rally's pay and car), Teleport anywhere (`dev_teleport_anywhere`,
  saved; the full-screen map then lands under the pointer instead of snapping to the nearest road).

There is no Graphics page: the game always draws at its authored settings.
