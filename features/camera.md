# Cameras

**Source:** `crates/game/src/camera/manager.rs` (`CameraManager`, `Mode`), `crates/game/src/camera/chase.rs`
(`ChaseCamera`), `crates/game/src/shell/photo.rs` (`PhotoCamera`), `crates/game/src/shell/orbit.rs`
(`Orbit`, `FlyIn`, `IdleOrbit`), `crates/game/src/tick.rs` (`Game::view`, `step_chase_camera`), `crates/app/src/shell/photo.rs`
(photo mode input), `crates/app/src/shell.rs` (the idle and menu orbits), `crates/render/src/cockpit.rs`.

**Tests:** unit tests in `camera/manager.rs` and `camera/chase.rs`; `crates/game/tests/game.rs`
(`the_chase_camera_steps_each_tick_and_the_view_follows_it`,
`putting_a_moving_car_somewhere_else_does_not_jolt_the_chase_camera`,
`the_chase_camera_is_at_its_usual_height_at_once_when_the_car_is_put_lower_down`,
`the_chase_camera_is_behind_the_car_at_once_after_a_slide_ends_in_a_reset`,
`the_look_stick_swings_the_chase_camera_only_while_no_menu_is_up`,
`the_look_stick_turns_the_bonnet_and_cockpit_cameras_at_once_and_only_while_no_menu_is_up`); `crates/game/tests/spectate.rs`
(`the_camera_is_behind_the_next_watched_car_at_once`,
`the_camera_keeps_its_distance_from_the_tail_of_a_longer_or_shorter_watched_car`,
`the_camera_button_leaves_the_saved_camera_alone_while_watching_another_player`); `crates/game/tests/shell.rs` (`photo_*`,
`orbit_holds_its_radius_turns_with_time_and_recognises_its_centre`,
`the_idle_orbit_waits_then_fades_in_from_the_driving_camera_and_reset_starts_over`,
`the_idle_orbit_pulls_back_from_the_bonnet_without_turning_the_view_round`,
`the_start_flies_from_the_orbit_into_any_driving_camera_without_a_jump`,
`the_flight_to_the_driving_camera_is_over_by_the_green_light`); `crates/app/tests/fly_in.rs`;
`crates/game/tests/pages.rs` (`the_camera_settings_offer_every_camera_mode`,
`photo_mode_row_closes_the_menu_and_asks_the_host`); `crates/game/tests/run.rs`
(`the_replay_shows_the_whole_car_even_from_the_cockpit`), `crates/game/src/hud/live.rs`
(`top_labels_clear_the_mirror_and_the_inset_is_centred_at_the_top`), `crates/render/src/mirror.rs`
(`the_inset_is_centred_at_the_top_and_keeps_its_aspect`) and `crates/render/tests/renderer.rs`
(`the_rear_mirror_draws_a_second_view_and_insets_it_top_centre`), and `crates/app/tests/mirror_frames.rs`
(`the_label_box_matches_the_drawn_inset_in_the_window_and_in_screenshots`), `crates/app/tests/cockpit_wheel.rs` (also
`a_free_camera_leaving_the_drivers_seat_sees_the_interior_stay_put_and_then_the_body`,
`looking_round_from_the_cockpit_swaps_the_interior_for_the_body_until_the_stick_is_let_go`), and `crates/render/src/cockpit.rs`
(`faces_of_different_colours_never_share_a_plane_where_they_overlap`,
`the_ground_beside_the_car_is_hidden_below_the_side_windows`), and
`crates/app/src/shell/photo.rs` (`the_photo_camera_stops_when_the_window_loses_focus_with_keys_and_mouse_held`,
`a_second_finger_or_a_thumb_on_shoot_does_not_swing_the_photo_camera`,
`two_fingers_pinch_to_zoom_without_turning_and_the_one_left_looks_again`,
`a_held_shoulder_button_zooms_until_it_is_let_go_or_the_window_loses_focus`,
`the_photo_saved_band_shows_in_photo_mode_but_never_in_the_next_picture`).

The driving camera has three modes, Chase, Bonnet and Cockpit, listed once in `manager::MODES` with their settings-page name and text (the first, chase, is the default),
cycled with the `cycle_camera` action (C, or gamepad Y / North; `crates/game/src/input/table.rs`) or
picked on the settings page's Camera list (`SettingsPage::Camera`), which shows the same table. The choice is saved
in the profile setting `camera_mode` (`manager::SETTING_KEY`), and
`CameraManager::activate_current` restores it, falling back to chase for an unknown value.
`Game::cycle_camera` does nothing while a menu is up or something else has the view (`Game::borrowed_view`:
the replay, a spectated player, the flyover or a wreck), as the player would not see what they had picked.

`Game::view` decides what the screen shows: the stage replay's director camera, a spectated
player, the menu flyover ([rally-runs.md](rally-runs.md)) or a wreck if any is active, else the chosen mode.

**A wreck is watched from outside.** From the tick the car is wrecked, `Game::wreck_view` circles it
(`Orbit::round_wreck`; `wreck_orbit_m`, `wreck_orbit_rad_s`) until it is mended or put at a start; the chosen mode
then comes back. `Game::clearest_wreck_angle` picks where the circle starts: behind the car, or the nearest angle
from which no building or slope hides the car for `wreck_page_delay_s`. If something still gets between them, the
camera moves in front of it, and it stays `wreck_orbit_clearance_m` off the ground. Tests:
`a_car_at_zero_hp_wrecks_then_respawns_mended`, `a_wall_beside_a_wreck_never_hides_it_from_the_camera`
(`crates/game/tests/game.rs`).

On top of that the shell may override the eye (`Shell::photo_eye`): photo mode, the orbit round the car
on run pages, or the idle orbit.

## Idle orbit

With the car standing (under `IDLE_SPEED_MPS`, `shell.rs`), no menu or loading screen up and nothing
pressed, the view fades into a slow circle round it after `level_idle_orbit_after_s`
(`IdleOrbit::step`; `level_idle_orbit_m`, `_rad_s`, `_blend_s`). The circle starts on the side the view looks
from, not where the camera sits, so the bonnet camera (ahead of the car's centre) pulls back instead of
swinging round to face the car. Any key, button, click, touch or stick
push snaps straight back (`shell/keys.rs` `is_press`); a mouse move alone doesn't. While the window is
unfocused (`Shell::set_away`) there is no wait, and regaining focus snaps back.

## Run page orbit

While a run page that isn't a replay or the flyover is open (roadmap, results), the camera circles a
point 1 m above the car at `level_shop_orbit_m` (28 m). The damage report and the ready screen circle at
`level_damage_orbit_m` (18 m) behind the dimmed page.
`Shell::start_car_orbit(game, radius_key)` builds it with `Orbit::start_at` and restarts it when the
radius changes. Both use `level_shop_orbit_rad_s` and start from the bearing the camera had.

## Flying in to the driving camera

Pressing Start on the ready screen flies the camera from that orbit into the chosen driving mode while the
countdown runs (`FlyIn`, started by `Shell::run_step`, stepped by `Shell::photo_eye`). It takes
`run_fly_in_s`, or the whole countdown if that is shorter, so the driver always has the wheel view by the green
light. It swings round to behind the car as it closes in, so it never passes through the car or arrives
facing backwards, and comes down last, over the roof. In the cockpit mode the interior replaces the car's
body once the eye is inside (see [Cockpit camera](#cockpit-camera)). A retry has no flight, as the car has been
moved away from where the camera was circling.

## Chase camera

`ChaseCamera::tick`, stepped once per physics tick by `Game::step_chase_camera`. A third-person follow
camera that sits behind the car's **direction of travel**. What is smoothed is where it orbits to: the
travel direction eases toward the car's horizontal velocity (or its facing below `MIN_TRAVEL_SPEED`,
1 m/s) with weight `1 - exp(-smoothing·dt)`. The first tick after `retarget` takes it at once, so the camera
starts behind a car that was just moved or is newly watched instead of swinging round to it. The look-at is not smoothed, so the car stays centred while
the viewpoint swings round gently.

```
distance   = (follow_distance + half_length) * dolly_ratio
height     = distance * follow_height_ratio
horizontal = sqrt(distance² - height²)
position   = car - orbit_dir * horizontal
position.y = eased(car.y) + height
aim        = car + UP * chase_look_height + facing * half_length * chase_look_ahead_ratio
```

- **Height** is a fixed height above the car, never the terrain: the camera can dip into a hillside or
  prop behind the car; there is no collision. The car height it sits on eases at
  `chase_height_smoothing`. It snaps on the first tick after `retarget` (a car swap, `Game::put_car`, or `ChaseCamera::follow` going to or from a watched player),
  so a retry or reset never shows the camera sinking through a hill, and on any other jump of more than
  `SNAP_M` (30 m). `retarget` drops the eased FOV, lean and shake too, and
  names every field of `ChaseCamera`, so a new one must be cleared or kept to compile.
- **Per-car length.** Half the car's length (`Game::half_length`, or the watched car's from its
  catalogue row while spectating) is added to `follow_distance`, so long
  cars stay in frame and every car is seen at the same angle.
- **Aim point.** The look-at aims `chase_look_ahead_ratio × half_length` forward along the car's
  facing (the nose at 1.0). Because the camera follows the travel direction while the aim follows the
  facing, a drift slides the frame sideways with the nose. 0 aims at the body origin.
- **Speed FOV and dolly zoom.** The target FOV ramps from `chase_fov` to
  `chase_fov + chase_fov_speed_boost` at `chase_fov_speed` m/s, plus a fixed `chase_fov_nitrous_boost`
  while nitrous is actually delivering (`Engine::nitrous_delivering`, not the button, so holding it off the
  throttle adds nothing; fixed rather than speed-scaled because nitrous is used near the top of the speed ramp; see
  [nitrous.md](nitrous.md)). The FOV eases at `chase_fov_smoothing`. To keep the car about the same
  size on screen, the distance is scaled by `lerp(1, tan(chase_fov/2) / tan(fov/2), chase_dolly_mix)`:
  0 keeps the distance (pure zoom), 1 is a full dolly zoom.
- **G-force lean.** The frame-to-frame change in the car's velocity, projected on its axes, rolls
  (lateral) and pitches (longitudinal) the view by `chase_tilt_roll_gain` / `chase_tilt_pitch_gain`
  degrees per m/s², clamped to `chase_tilt_max_deg` and eased at `chase_tilt_smoothing`. Skipped on the
  first tick after `retarget` (a car swap, or `Game::put_car` moving the car: a reset, respawn, teleport
  or stage start), so losing all its speed at once spikes neither the lean nor the shake.
- **Shake** (`update_shake`), rotation only, never position (a positional shake fights the dolly zoom).
  Every source adds to one intensity clamped to 1 and scaled by `shake_max_deg` (0 turns it off).
  The impulsive source is the 3D acceleration in g (gravity not subtracted) above `shake_g_threshold`,
  times `shake_g_gain`; it charges an envelope that decays at `shake_decay` and is clamped as it charges,
  so a huge spike doesn't pin the shake for seconds. Every impact (crash, landing, bush, spectator)
  reaches the camera this way with no per-event wiring. The continuous sources, re-read each tick, are
  speed (`shake_speed_gain` at `chase_fov_speed`), wheelspin (`shake_wheelspin_gain` ×
  `Drivetrain::drive_wheelspin_excess`, see [drivetrain-and-tires.md](drivetrain-and-tires.md)) and
  nitrous (`shake_nitrous_gain`). The oscillation is sines on a phase accumulator at
  `shake_frequency`, not random, so a replay shakes the same way. Only the chase camera shakes.

All the knobs are `config/game.toml` keys read by `ChaseParams::from_config`; see
[configuration.md](configuration.md).

### Free look

**Right stick, every driving camera.** The view looks where the stick points at once and stays there while it is held:
left looks left, down looks back, and every angle between works. Letting go looks forward again at once, moving or
parked. `Input::look` turns the four `look_*` actions into an angle (`Game::look_stick`, radians to the left, `None`
when the stick is let go or pushed less than `LOOK_DEADZONE`). In the chase camera the angle is the swivel described
below. In the bonnet and cockpit cameras `CameraManager::look_round` turns the view about the car's up axis. For a look
within `look_seat_deg` of straight ahead the eye stays where it is; for any other it moves along the look, at the same
height, to `look_clearance_m` past the edge of the body box (`Game::half_width`, `Game::half_length`), so it sits beside
the car for a look to the side and behind it for a look back and none of the body is in the picture. From the cockpit
the interior is hidden then and the body drawn, as for any eye away from the seat. The picture cuts to the new angle
instead of sweeping there: `smooth::blend_pose` does not blend a turn of more than `SNAP_TURN_RAD`.

**Mouse and touch, chase camera only.** The player can swivel the chase camera round the car with the mouse (`Game::look_mouse`; on web only
while the left button is held, because the page never captures the pointer), a touch drag that starts
off the on-screen controls (`play/controls.rs` `Player::touch` → `Game::look_touch_pressed` / `look_touch_drag`,
see [mobile-controls.md](mobile-controls.md)). Sensitivities: `chase_look_mouse_sensitivity`, `chase_look_touch_sensitivity`.

The swivel is added to the follow direction (yaw only), so the camera keeps following the car's travel
from that side. With no mouse or touch input for `chase_look_hold_s` and the car moving (a finger on a look drag
counts as input even while still, so the wait starts when it lifts), it eases back to 0 at `chase_look_return_rate`. While another mode is active, look input
is ignored and the swivel is held at 0. While a menu or photo mode is up, mouse, touch and stick
(`Game::free_look_stick`) are ignored, even in a lobby,
where the world keeps moving. Spectating always shows the chase camera, so looking round works there
whatever mode is saved (`Game::chase_current`; `mouse_touch_and_stick_look_round_the_watched_car_whatever_camera_is_saved`
in `crates/game/tests/spectate.rs`). `ChaseCamera::paused` drops a look drag whose release would
never arrive: when a menu opens, and when the window loses focus or is hidden (`Player::let_go_of_look`, which also lets go
of the mouse button). The first mouse move after the window loses or regains focus only sets where the pointer is, so
coming back at the other side of the window doesn't swing the view (`look_focus_tests` in `crates/app/src/play/controls.rs`).

## Bonnet camera

`CameraManager::bonnet_view`: rigid on the car at `bonnet_offset` (car space, -Z forward) plus the car's
own `bonnet_cam_offset` from `config/catalogue/cars.json` (`manager::per_car_offset`, zero when absent),
with `bonnet_fov`. Check an offset by eye with `viewer --game-shot=300 --car=<id> --cam=bonnet`: the
bonnet should fill at most a third of the frame. Too low a camera sits inside the body and shows the
inside of the bonnet as a flat dark block.

## Cockpit camera

`CameraManager::cockpit_view`: the eye at `cockpit_offset` in car space, the same in every car, with
`cockpit_fov`. The interior is `render::cockpit::source()`: a dash with two gauge faces, a door each side, a windscreen
frame, a rear-view mirror and a steering wheel, in eye space and vertex-coloured. The renderer draws it
as a second `render::Car` (`Renderer::set_cockpit`), posed at the driver's eye each frame by
`World::pose_cockpit` (`crates/app/src/viewer/cars.rs`): two draw calls, the interior plus the steering wheel
as the model's one "wheel" so it can turn. It shows in the P overlay as "cockpit" and needs no LODs,
since it is only drawn from inside. The wheel follows `Car::steering` (the front wheels' real angle after
the rate limit and steering assist) times `cockpit_steer_ratio` (`cockpit::wheel_pose`), blended between physics steps like the car; an orange band
at the top of the rim shows how far it is turned. While it is shown the player's car body and wheels
are hidden (`body_hidden`, `wheels_hidden`) but its lamps and shadow stay.
Photo mode, the idle orbit and the flight in keep the interior, fixed to the car, while their eye is within
`SEAT_REACH_M` (`viewer.rs`) of the driver's; further out the body is drawn instead. Render it with
`viewer --game-shot=<tick> --cam=cockpit`.

## Rear-view mirror

The **rear-view mirror** is a second scene renderer (`render::mirror`, `Renderer::frame`): the full scene is
drawn again from a camera behind the car looking backward, into its own small offscreen target, then
composited as a wide, shallow inset at the **top centre** of the pane (`World::draw_game` builds the camera
with `rear_camera` from the car's smoothed pose; the eye sits `mirror_eye_height_m` up and `mirror_eye_back_m`
past the tail, pitched down `mirror_pitch_down_deg`, with vertical FOV `mirror_fov_deg`). The inset is
`mirror_width_frac` of the pane width and `mirror_aspect` wide in renderer pixels (the horizontal
stretch makes it that much wider on screen), `mirror_top_frac` down from the top.

- **Off by default, turned on in Settings → Display** ("Rear-view mirror", profile setting
  `rear_view_mirror`, `hud::live::mirror_on`). When on it shows in all driving views (chase, bonnet,
  cockpit), in the main play pane and in each split-screen pane (sized to its own pane). Hidden behind menus, the stage replay, spectating, photo mode,
  the main-menu flyover, a wreck and any free/idle-orbit camera eye (`hud::live::mirror_shown`, plus the
  `World::eye` / `Shell::eye_set` override checks).
- **HUD top labels go under it**: `LiveHud::paint_top` starts its stack at `top_label_start`,
  from `LiveHud::mirror`, set from `hud::live::mirror_rect` on the HUD's screen. That is the same `ui::stretch::mirror_inset`
  the renderer draws with, its aspect multiplied by `Shell::frame_stretch` (`ui::stretch::frame_stretch`:
  the renderer frame's x scale over its y scale in the screen): the horizontal stretch (1.15) in the window,
  where the frame is presented stretched, and 1 in the unstretched screenshots (`viewer --game-shot=<tick> --ui=hud` PNGs).
  Off-road, spectating, lobby wait and penalty labels sit below the mirror; the gap to the ghost sits beside it when there is room ([hud.md](hud.md)).
- **Pass sharing**: the renderer shares its uploaded level/car/effect buffers between the two cameras by
  rendering the mirror in its own command buffer submitted before the main frame's uploads and pass, then
  compositing the mirror texture over the graded frame in `color_view` (`mirror.wgsl`). The mirror pass
  leaves out the cockpit interior and debug shapes; the main pass keeps them. P overlay row "mirror"
  counts the duplicate scene draws; each pane pays them on web (draw-call bound) in exchange for a small
  mirror fill-rate target. No post-process or grade on the mirror image.

Config keys: `mirror_width_frac`, `mirror_aspect`, `mirror_top_frac`, `mirror_eye_height_m`,
`mirror_eye_back_m`, `mirror_pitch_down_deg`, `mirror_fov_deg` in `config/game.toml`.

## Photo mode

Picked from the pause menu (`Effect::PhotoMode`), it seats a free-fly `PhotoCamera` on the current
view's transform and FOV, so the shot doesn't jump, and freezes the game (`game.paused`). Leaving it
reopens the pause menu at "Photo Mode".

- **Keyboard and mouse** (raw keys, since WASD are rebindable driving keys): W/A/S/D fly horizontally,
  Shift / Ctrl go up and down on world Y, a left-button drag looks (yaw and pitch, pitch clamped to
  ±`PITCH_LIMIT_DEG`, no roll), the wheel zooms by `photo_wheel_zoom_step` a notch (a trackpad scroll by its fraction of one), B (held) boosts by
  `photo_boost_multiplier`, P takes a photo, H hides the controls legend, Esc leaves.
- Held keys, the boost, a held zoom button and a look drag count as let go when the window loses focus (`Shell::set_away`),
  as their release goes to the other app.
- **Gamepad:** left stick flies, right stick looks at `chase_look_stick_speed` degrees per second,
  triggers go down / up, LB / RB (held) zoom out / in at `photo_pad_zoom_notches_per_s` wheel notches a
  second, L3 boosts, X takes a photo, Start leaves. Sticks have a `STICK_DEADZONE`.
- **Touch:** a drag looks (`photo_touch_look_sensitivity`, separate from the mouse's
  `photo_look_sensitivity` because a finger and a mouse cover different pixel ranges); Exit and Shoot
  buttons (`hud/chrome.rs` `photo_exit`, `photo_shoot`) leave and take a photo. Two fingers on the view pinch
  to zoom and do not look; a thumb on Shoot counts as neither. There is no way to fly by touch.
- Flight is normalised (`apply_move`), so two keys or a key plus a stick are no faster than
  `photo_move_speed`. Zoom clamps the FOV to `photo_fov_min` / `photo_fov_max`; the opening FOV is not
  clamped, so the shot opens exactly as seen. Looking is slowed by `zoom_look_scale` when zoomed in, so a
  drag moves the picture by the same share of the screen.
- **Taking a photo** (`play/saving.rs` `save_photo`, `platform::pictures::save`) saves what the window shows as
  `~/Pictures/Rally Photos/rally_<unix time in ms>.png`, or downloads it under that name on web, then shows a
  "Photo saved" (or "Photo failed") banner. The legend, buttons and banner are left out of the picture.
  `render::present::picture` draws the frame the way `Present` does, glow included, at the window's own size in device
  pixels, because the frame itself is narrower ([rendering.md](rendering.md), "Logical size and horizontal stretch").
  `node tools/web_check.mjs play` takes one in the browser.
