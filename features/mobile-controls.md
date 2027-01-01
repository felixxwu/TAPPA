# Mobile / Touch Controls

**Source:** `crates/game/src/touch.rs` (`Controls`, `compute_layout`, `tilt_steer`,
`gravity_from_orientation`, `bottom_band_lift`), wired by `crates/app/src/play/controls.rs`
(`Player::touch`, `extra_input`, `touch_mode`) and `crates/app/src/shell/hud_paint.rs`
(`Shell::paint_hud`). Tilt and touchscreen detection: `crates/platform/src/input.rs`
(`tilt`, `touchscreen`).

**Tests:** `crates/game/tests/touch.rs`, `window_points_scale_per_axis` in
`crates/app/src/shell.rs`.

On-screen touch controls for phones, with **six selectable schemes** picked on the
Settings → Mobile controls page (inside Controls when not on touch) ([settings.md](settings.md)) and saved per player.
Photo mode has its own small touch buttons (`chrome::paint_photo_buttons`, exit and shoot),
covered in [camera.md](camera.md).

## Schemes (`touch::SCHEME_*`)

`settings::SCHEME_OPTIONS` (`crates/game/src/pages/settings.rs`) holds the name and how-to
of each, **in the order the page lists them**, which is deliberately not id order:
`DEFAULT_SCHEME` (`SCHEME_BUTTONS_GAS_BRAKE`) is first. The ids are what the profile stores
and must stay stable; each option row carries its id explicitly.

| Id | Scheme | Steering | Throttle / Brake |
|----|--------|----------|------------------|
| 1 | `BUTTONS_GAS_BRAKE` (default) | left/right steer buttons | GAS + BRAKE pedals |
| 0 | `SLIDER_GAS_BRAKE` | bottom-left slider | GAS + BRAKE pedals |
| 2 | `SLIDER_BRAKE_AUTO` | bottom-left slider | **auto gas** + BRAKE |
| 3 | `BUTTONS_BRAKE_AUTO` | left/right steer buttons | **auto gas** + BRAKE |
| 4 | `SIMPLE_LR_AUTO` | tap left/right half | **auto gas**; **both halves = brake** |
| 5 | `TILT_GAS_BRAKE` | tilt the phone | GAS + BRAKE pedals |

**Auto gas** = full throttle unless braking (in the simple scheme, braking is both halves
at once).

The scheme is the profile setting `touch::SETTING_KEY` (`"mobile_control_scheme"`), read
with `scheme_from_setting` (clamped, default on a missing value). `Shell::paint_hud` reads it
every frame and calls `Controls::configure`, so a pick in the pause menu applies at once;
changing scheme drops every held finger.

## Behaviour

- **Outputs, not key presses.** `Controls::update(gravity)` returns `Outputs { gas, brake,
  nitrous, steer }`; `Player::extra_input` (`play/controls.rs`) hands them to `LocalPlayer::drive_input`, which merges them with keyboard and pad input, so the
  car needs no touch awareness beyond the gearbox: `Game::touch_driving` makes a manual one shift itself, as
  there are no shift buttons here. See [controls.md](controls.md).
- **Layout** (`compute_layout`): a right-hand pedal column (BRAKE at the bottom, GAS above
  when present; its height is `mobile_pedal_band_frac` of the screen), and on the left
  either the steering **slider**, two **steer buttons**, or full-height **left/right halves**.
  Hit regions tile edge to edge and reach the screen edges; the drawn face is a smaller inset
  (`shrink`, `BUTTON_SHRINK`), which gives the visible gap. Faces are black with a thin outline,
  checked green while held ([ui-design-system.md](ui-design-system.md)). NOS is drawn as tall as GAS and
  level with it (`face`). Look check: `--ui-shot=touch_buttons` / `touch_slider`.
- **Steering slider** (0 / 2): a finger pressing inside it captures it (`slider_owner`, one
  finger only); its X gives analog steer (`steer_from_x`, -1..+1). Lifting the finger
  re-centres steering. A finger sliding onto a free slider captures it too, so a thumb kept down through
  the pause menu steers again as soon as it moves.
- **Steer buttons** (1 / 3): full left/right. The pair spans `mobile_steer_width_frac` of the
  screen width, capped at `mobile_steer_max_px`.
- **Simple left/right** (4): one side steers that way; both at once brake and cancel steering.
  The halves are drawn only as faint arrows plus a tint while held.
- **Tilt** (5): `tilt_steer(gravity.x, tilt_sensitivity, tilt_deadzone)` maps the device roll
  (screen-space X gravity per g, past a deadzone) to analog steer; roll the right edge down
  to steer right. `tilt_invert` flips it for a device that reports the other sign.
- **Multitouch.** `press` / `drag` / `release` track each finger id to the region under it;
  sliding off a button lets it go, sliding onto another takes it. A press from an id that is
  still held proves its release was lost, so `press` drops the old hold first (otherwise a
  lost slider release pins steering).
- **Free look.** A touch that lands on no control (`Controls::owns`) goes to the chase
  camera's free look instead ([camera.md](camera.md)). In the simple scheme the halves cover
  the lower screen, so there is little room for it.
- **NOS button.** Only when the driven car has nitrous (`Config::has_nitrous`, the same gate
  as the sim; [nitrous.md](nitrous.md)). It sits just left of the GAS
  button on its row and at its height (or of BRAKE when there is no GAS), a fraction of a
  pedal wide. Holding it also counts as gas: nitrous does nothing off throttle, and a second
  thumb on the adjacent GAS would make it feel broken. Its width is capped by the gap to the
  steering cluster so it never covers it; below `MIN_NITROUS_W` it is dropped.
  `Layout::region_at` tests `Nitrous` first, since in the simple scheme it sits inside a
  steering half. The layout is recomputed when nitrous comes or goes with a car change.
- **HUD clearance.** `bottom_band_lift` moves the minimap, its readout and the stunt text up just enough to clear
  the buttons (`LiveHud.lift`).

## When it shows

`Controls::active` starts as `platform::input::touchscreen()` (always on iOS/Android; on the
web, `navigator.maxTouchPoints > 0`) or `mobile_controls_force`. Any touch turns it on and
any key, pad button, or stick or trigger pushed past its deadzone turns it off (`Player::touch_mode`), so the controls hide as soon as
the player picks up a keyboard or controller. With `mobile_controls_force` a left-mouse drag
acts as a finger, for desktop testing.

While a menu or photo mode is up, `paint_hud` clears every held finger and doesn't draw the
controls, so a finger lifted under a menu can't leave a button stuck. `Game::hold_for_menu(true)`
also drops the chase camera's look finger (`ChaseCamera::paused`), so a look finger held when the
pause button was tapped doesn't keep free look blocked after the menu closes.

Touch positions are converted from window pixels to the logical HUD frame by
`shell::window_to_logical` (per-axis scale).

## Tilt reading (web)

`platform::input::tilt` (wasm only; native returns `None`, so tilt does nothing in the
native phone builds yet) listens to the browser's `deviceorientation` events and returns
`(beta, gamma, screen angle)`; `gravity_from_orientation` turns that into screen-space
gravity:

- `deviceorientation` is used rather than `devicemotion` because beta/gamma have a defined
  sign, whereas `accelerationIncludingGravity` is negated on iOS.
- beta/gamma are in the device's natural (portrait) frame, so the vector is rotated by
  `screen.orientation.angle` (falling back to the legacy `window.orientation`, negated) into
  screen space; in landscape the steering axis is the device's natural Y.
- **iOS 13+** only delivers the events after `DeviceOrientationEvent.requestPermission()`,
  called from a user gesture, so it is asked on `click` / `touchend`.
- A cross-origin iframe (itch.io) blocks the sensor unless the embedder allows
  `accelerometer; gyroscope`.

## Portrait and web fullscreen

The game plays either way up: nothing asks the player to turn the phone and nothing locks the
orientation on the web (the Android app is still `sensorLandscape`).

When the screen is taller than wide, `portrait_layout` makes the foot of the screen a dashboard. Top to bottom:

- **Gauge strip** (`Layout::deck`, `hud/dash.rs` `paint`, `dash::STRIP_H` tall) in place of the dial: gear, rev bar
  over thin health and boost bars, speed, and the ABS light. See [hud.md](hud.md).
- **Buttons**: one row of four equal columns, steering in the left two and BRAKE then GAS in the right two. Hit regions fill the
  whole band and the faces are inset by only `PORTRAIT_INSET`. NOS is the top part (`PORTRAIT_NITROUS`) of the GAS column.
  The slider takes the two steering columns. With auto gas, BRAKE takes GAS's column too, or NOS does if the car has it. With
  tilt, BRAKE and GAS share the whole width. The simple scheme has no buttons, so its strip sits at the very bottom.

The strip and buttons are on solid black that runs past the screen edges, and end below the car. Look checks:
`--ui-shot=drive_buttons` / `drive_slider` / `drive_trap` / `drive_hot` / `drive_boost` / `drive_busy` with `--size=360x800`.
`Controls::deck` is `None` when touch is not in use, so a tall desktop window keeps the dial.
`camera_at` (`crates/app/src/viewer.rs`, `upright_fov`) widens the field of view so more of the road shows. Menu
layouts for narrow frames are in [ui-design-system.md](ui-design-system.md). Landscape is unchanged by all of it.

On iPhone/iPod Safari a tab can be neither fullscreen nor locked, so the play page is
gated: `iphoneInstallGate` (`web/game/index.html`) covers it with an "INSTALL TO PLAY"
prompt (Share → Add to Home Screen) and never boots the game; only an installed web app
(`navigator.standalone` or `display-mode: standalone`) plays, in a chrome-free window.
`web/game/manifest.webmanifest` (`display: standalone`, `orientation: any`, icon
`icon.png` from `icons/icon_192.png`) is copied beside the page by `tools/build_viewer_web.sh`
and to the site root by `tools/deploy_pages.sh`.

In game, the fullscreen button and the Display → Fullscreen toggle are offered only where
fullscreen works: `SettingsModel::can_fullscreen` comes from `platform::window::can_fullscreen`,
which on web checks `document.fullscreenEnabled` (or `webkitFullscreenEnabled`), so iPhone
Safari hides the button; iOS and Android native builds always hide it.

**Rotate to landscape.** On an upright web phone a second button sits by the fullscreen one
(`chrome::landscape_button`: below it on the drive screen, left of it in menus), with a matching
Display → Rotate to landscape row for keyboard and gamepad navigation. It goes fullscreen, which
the browser requires, then calls `screen.orientation.lock('landscape')`
(`platform::window::lock_landscape`). Leaving fullscreen releases the lock. It is offered only
(`platform::window::can_lock_landscape`) with a coarse pointer, Fullscreen API support and
`screen.orientation.lock`, so iPhone Safari never shows it, and it hides once the screen is wide.

## Related config

`mobile_controls_force`, `mobile_pedal_band_frac`, `mobile_steer_width_frac`,
`mobile_steer_max_px`, `tilt_sensitivity`, `tilt_deadzone`, `tilt_invert`
(`touch::Params::from_config`). See [configuration.md](configuration.md).
