# Cameras

The game has two camera modes, cycled with the **C / R keys** or the gamepad
**Y / Triangle (North)** button (`cycle_camera` action) or picked directly on the **settings page** (title-screen Settings or the
in-run pause menu — see [menus.md](menus.md)). A `CameraManager` node
(`scripts/camera_manager.gd`, `class_name CameraManager`) in `level_view.tscn` owns the
ordered cycle list `[CHASE, BONNET]` (the first entry is the default for a fresh profile (chase)) and makes exactly one camera `current` at a
time. Appending another `Camera3D` + `Mode` entry to its `ORDER` list extends the
cycle.

**Tests:** `tests/headless/test_camera_manager.gd`, `tests/headless/test_chase_camera_look.gd`, `tests/headless/test_chase_camera_aim.gd`, `tests/headless/test_chase_camera_fov.gd`, `tests/headless/test_chase_camera_ground.gd`, `tests/headless/test_chase_camera_shake.gd`, `tests/headless/test_photo_mode.gd`, `tests/headless/test_photo_mode_controls.gd`

## Idle orbit (Rust)

With the car left standing (`IDLE_SPEED_MPS`) and nothing pressed, the view fades into a slow circle round it
(`game/src/shell/orbit.rs` → `IdleOrbit`, `level_idle_orbit_*` in `config/game.toml`). Any key, button, click,
touch or stick push snaps straight back (`app/src/shell.rs` → `is_press`); a mouse move alone doesn't. It never
runs while paused or during the shop orbit. While the window is unfocused (`Shell::set_away`) there is
no wait, and regaining focus snaps back.

## Persistence & the settings page

The chosen mode is **persisted** in the save profile under
`CameraManager.SETTING_KEY` (`"camera_mode"`), so whatever the player last used —
whether by cycling with C or picking it in settings — is restored on the next run
(`_ready` reads `_saved_index()`; `cycle()`/`set_mode()` write via `_persist()`).
`CameraManager.MODES` is the display metadata (name + how-to per mode) the shared
`SettingsMenu` (`scripts/settings_menu.gd`) renders. `set_mode(mode)` jumps straight
to a mode (used by the pause-menu settings, which switch the live camera the instant
you pick it via the `SettingsMenu.camera_changed` signal); `current_mode()` reports
the active mode. With no `Save` autoload (a bare-logic harness) it falls back to
bonnet.

`activate_current()` re-asserts the player's chosen camera as the active one. It's
used when another system temporarily took over the viewport with its own `Camera3D` —
the level's shop / teleport orbit camera (`level_view.gd` → `orbit_camera`) — and must hand control back once
done. The hand-off goes through the manager (not a hard-coded chase camera), so a
player who picked **bonnet** keeps it through any of these instead of being snapped
back to chase.

## Chase camera

**Source:** `scripts/chase_camera.gd` (extends `Camera3D`). Node `ChaseCamera`
in `level_view.tscn`, with `target` wired to the `Car`.

A third-person follow camera that sits behind the car's **direction of
travel**. What is smoothed is *where the camera orbits to* — the direction it
sits relative to the car eases toward the travel direction instead of snapping
when the car's heading changes suddenly. The camera always looks **directly at
the car** (the look-at is not smoothed), so the target stays centred while the
viewpoint swings around gently.

The camera's **height is a fixed height above the car**: it sits `(follow_distance + half_length) *
follow_height_ratio` above the car's origin (height is a share of the same length-adjusted,
dolly-zoomed distance the camera is placed at, so the angle down onto the car is the same for
every car length and holds as the dolly zoom pulls in), whatever the terrain under the camera is doing. The terrain is
**not** consulted at all (it used to be: the camera seated a fixed clearance over the
ground under *itself*, which raised and lowered the view relative to the car on every hill;
Felix asked for a fixed height above the car on 2026-10-26). Nor is the water level.
The car height it seats on is **eased**, not read raw: `_eased_base` moves it toward the car's
`global_position.y` at `chase_height_smoothing` (the usual `1 - exp(-rate·dt)` easing), so
suspension jolts and small bumps become a gentle float. A change of more than `SNAP_M` (30 m),
such as a reset, snaps instead. Because nothing checks the ground, the camera can dip into a
hillside or a prop that rises behind the car; there is no collision. Guarded by
`test_chase_camera_ground`.

### Free look

`chase_camera.gd` → `_input`, `look_by`, `_update_look`. A pause ends a look drag, since its release would never arrive. The player can swivel the chase camera
round the car with **mouse motion** (no button needed on desktop; on the **web build** only while
a mouse button is held or the pointer is captured — `_mouse_look_needs_drag` / `_mouse_may_look` —
because the embedded page never captures the pointer, so a bare hover spun the view; mouse events
the engine synthesised from a touch are skipped), a **touch drag that starts off the on-screen controls**
(`MobileControls.owns_point`; the ChaseCamera's `mobile_controls` export is wired to the scene's
`MobileControls`), or the **right stick** (`look_left` / `look_right`, axis 2, rate-controlled at
`chase_look_stick_speed`). Every source turns the view the way the input moves, as photo mode does.

The swivel `_look_yaw` is **added to the follow direction**: the orbit direction is
`_travel_dir.rotated(UP, _look_yaw)`, so while looking at the side of the car the camera keeps
following the car's travel and stays on that side. Only yaw; no pitch.

With no look input for `chase_look_hold_s` (and no finger held on a look drag) the swivel eases
back to 0 at `chase_look_return_rate`, so the view always returns to the default. Chase only: while
the chase camera isn't `current` (bonnet, photo mode, a takeover camera) its input is ignored and
the swivel is held at 0. Known limitation: like `PhotoModeControls`, the look touch trusts the
engine's touch events, so on a touch web build a dropped release keeps the swivel held until that
finger index is pressed again. Guarded by `test_chase_camera_look`.

Rust port: `ChaseCamera::touch_*` / `mouse_motion`, driven by `app/src/play.rs` (`Player::touch`; web mouse look needs the left button held). See [rust-game.md](rust-game.md).

### Behavior (`_physics_process`)

```
target_dir = horizontal(target.linear_velocity).normalized()   # direction of motion
# below MIN_TRAVEL_SPEED (1 m/s), fall back to the car's facing direction
travel_dir = slerp(travel_dir, target_dir, 1 - exp(-smoothing * delta))  # eased orbit
# follow_distance is the EUCLIDEAN distance to the car and the height is fixed, so
# the horizontal reach is what is left after the height.
distance   = (follow_distance + half_length) * dolly_ratio   # longer cars sit further back
height     = distance * follow_height_ratio                  # same angle for every car
horizontal = sqrt(distance^2 - height^2)
position   = target.position - travel_dir * horizontal       # behind the smoothed orbit
position.y = eased(target.position.y) + height               # fixed height above the car
aim = target.position + UP * chase_look_height + (-target.basis.z) * half_length * chase_look_ahead_ratio
look_at(aim, UP)                             # exact — look-at is NOT smoothed
```

`travel_dir` is the smoothed orbital direction, carried between frames; while
the car is stationary or crawling it eases toward the car's facing instead of
chasing velocity noise. The `1 - exp(-rate·dt)` slerp weight keeps the easing
frame-rate independent.

**Speed FOV (dolly zoom).** The chase camera widens its field of view with
horizontal speed to sell a sense of speed. The target FOV ramps linearly from
`chase_fov` (stationary) to `chase_fov + chase_fov_speed_boost` once the car
reaches `chase_fov_speed` (m/s), and the live `fov` eases toward that target with
the same frame-rate-independent `1 - exp(-chase_fov_smoothing · dt)` weight so it
breathes in and out rather than snapping.

**Nitrous FOV punch.** On top of the speed ramp, a further **fixed**
`chase_fov_nitrous_boost` degrees are added for as long as nitrous is actually
delivering — `chase_camera.gd` → `_nitrous_delivering`, which reads the target's
`drivetrain.engine.nitrous_delivering` (EngineSim's latched held-AND-charged-AND-combusting
state, *not* the `nitrous` input action, so a dry tank or a fuel cut punches nothing).
Fixed rather than speed-scaled because nitrous is used near the top of the speed ramp,
where a proportional boost would have almost nothing left to give. It eases in and out on
the same `chase_fov_smoothing` weight, and — being an ordinary FOV change — it is dollied
like any other, so at `chase_dolly_mix > 0` the car holds its size while the world
stretches past it. Targets with no drivetrain (replay/ghost bodies, test fixtures) are
skipped. See [nitrous.md](nitrous.md).

To keep the car itself roughly the same on-screen size while the FOV breathes,
the follow distance is scaled inversely — a **dolly zoom** (Vertigo effect). An
object of fixed size subtends an angle proportional to `1/(distance · tan(fov/2))`,
so holding that product at its standstill value means the full-dolly distance is
`follow_distance · tan(chase_fov/2) / tan(fov/2)`: the wider the FOV, the closer
the camera pulls in. The background rushes past faster while the car stays put.

`chase_dolly_mix` (0–1) sets how much of that correction is applied: the effective
ratio is `lerp(1.0, tan(chase_fov/2)/tan(fov/2), chase_dolly_mix)`. At `0` the
follow distance never changes (pure FOV zoom — the car grows with speed); at `1`
it's the full dolly zoom (the car keeps its size); in between softens an
over-eager pull-in. This effective distance (not the raw `follow_distance`) is
what the horizontal reach is solved from, and the same ratio scales the height above the car.

**Per-car length.** Before the dolly ratio is applied, the target car's half
length (`Car.half_length()` — half the spec's `body.z`) is added to
`follow_distance`. The camera is placed relative to the body origin (the wheelbase
centre), so a longer car would otherwise poke its nose/tail out of frame; pushing
the camera back by half the body length keeps the whole car visible. Falls back to
no adjustment when the target doesn't expose `half_length()` (flat test fixtures).

**Aim point (`_aim_point`).** The look-at does NOT target the middle of the car —
it targets a point `chase_look_ahead_ratio × half_length()` forward along the
car's **facing** (`-basis.z`), i.e. the nose at the default `1.0`. Because the
camera sits behind the car's direction of **travel** while the aim point rides its
facing, a drift (non-zero slip angle) swings the nose off the travel axis and the
whole frame slides sideways with it — motion a centred aim can't show. Set
`chase_look_ahead_ratio = 0` to go back to aiming at the body origin; targets
without `half_length()` (flat test fixtures) always aim at the origin.

**G-force lean.** After the look-at aims the camera, it leans into the car's
acceleration for a sense of weight transfer. The acceleration is the
frame-to-frame change in the car's `linear_velocity` (`(v - prev_v)/dt`, world
space, skipped on the first frame and whenever `dt == 0` so an unpause doesn't
spike it), projected onto the car's local axes: the **lateral** component
(`accel · basis.x`) rolls the view, the **longitudinal** component
(`accel · -basis.z`) pitches it (throttle lifts the nose, braking dips it). The
target angles are `component · gain` (degrees per m/s²), clamped to
`±chase_tilt_max_deg`, and the live roll/pitch ease toward them with the same
`1 - exp(-chase_tilt_smoothing · dt)` weight as the orbit/FOV smoothing — so the
lean decays back to level once the g-forces drop. A negative gain inverts that
axis. Applied via `rotate_object_local` (pitch about local `RIGHT`, roll about
local `FORWARD`), so it composes on top of the un-smoothed look-at. The bonnet
camera is unaffected (it already inherits the car body's suspension roll/pitch).

**Camera shake.** `chase_camera.gd` → `_update_shake`, applied last, on top of the
aimed-and-leaned shot. **Rotation only, never position**: a positional shake fights the
dolly zoom (which sets the follow distance precisely so the car holds its on-screen size)
and walks a close mount through the bodywork.

Every source pushes into **one** intensity, clamped to 1, scaled by the single
`shake_max_deg` amplitude — so sources stack but simultaneous events can never multiply
into nausea, and one dial bounds how violent it can ever get. Sources come in two kinds:

- **Impulsive — the g-force term, which covers every impact in the game.** A crash, a hard
  landing, a clipped bush, a kerb strike and a spectator are all the same thing to the
  camera: one spike in the car's acceleration. So there is no per-event plumbing and nothing
  to forget to wire up when a new hazard is added. It reuses the acceleration
  `_apply_gforce_tilt` already derives (which now returns it) rather than deriving a second,
  subtly different one, and takes the **full 3D magnitude** — unlike the lean's two
  projections — because a hard landing is almost entirely vertical. Gravity is not
  subtracted: free flight reads a steady ~1 g, below any sensible `shake_g_threshold`, and
  the landing spike after it is the part that matters. Same convention as `DamageModel`'s
  deceleration rule, and `shake_g_threshold` plays the same role as `impact_threshold_g` —
  it keeps ordinary cornering and braking quiet. It charges a decaying envelope
  (`shake_decay`), because an impact is over in one tick but must be *felt* for a moment
  after. The envelope is clamped to 1 **as it charges**, not where it is read: a 300 g
  arrest would otherwise store hundreds and spend seconds decaying back down through that
  headroom with the shake pinned at full.
- **Continuous — speed, wheelspin, nitrous.** Re-read every tick and never latched, so they
  stop the instant the condition does. Speed ramps to `shake_speed_gain` at
  `chase_fov_speed` — the same reference speed the FOV ramp uses, so the two "sense of
  speed" effects cannot disagree. Wheelspin reads
  `Drivetrain.drive_wheelspin_excess()`; nitrous keys off the same latched
  `nitrous_delivering` as the FOV punch.

The oscillation is **deterministic** — three incommensurate sines per axis on a phase
accumulator, not `randf` — so a replay of a run shakes the same way and the suite can assert
on it. The per-axis frequencies differ so pitch/yaw/roll never move together, which would
read as one wobble rather than a rattle.

Only the chase camera shakes. The bonnet camera is untouched (it already rides the body's
suspension), and the replay/cinematic cameras are deliberately steady.

### Exported / config

- `target: Node3D` — the node to follow (set in the scene to `Car`).
- `follow_distance` (m) and `follow_height_ratio` (height above the car =
  `(follow_distance + half_length) * follow_height_ratio`, scaled by the dolly zoom) — read from `Config.data`.
- `chase_height_smoothing` — how fast the seated height follows the car's; higher is more rigid.
- `smoothing` (5.0) — rate at which the camera's orbital position eases toward
  the travel direction; higher snaps faster, lower is more languid. The look-at
  is unaffected. See [configuration.md](configuration.md).
- `chase_fov` (85.0) — base field of view at a standstill.
- `chase_fov_speed_boost` (15.0) — extra FOV degrees added at full speed.
- `chase_fov_speed` (55.0 m/s) — speed at which the full boost is reached.
- `chase_fov_nitrous_boost` — extra FOV degrees while nitrous is delivering, a
  fixed amount at any speed (0 disables it).
- `shake_max_deg` — peak shake amplitude per axis; the master switch (0 = off).
- `shake_frequency`, `shake_decay` — oscillation rate, and how fast an impulse fades.
- `shake_g_threshold`, `shake_g_gain` — the impact source: g above which it shakes,
  and how much per g of excess.
- `shake_speed_gain`, `shake_wheelspin_gain`, `shake_nitrous_gain` — the three
  continuous sources' shares of the amplitude.
- `chase_fov_smoothing` (4.0) — easing rate for FOV changes.
- `chase_dolly_mix` (0–1) — how strongly the follow distance is pulled in to
  counteract the speed FOV (0 = distance fixed, 1 = full dolly zoom holding the
  car's on-screen size).
- `chase_look_ahead_ratio` (0–2) — how far forward the look-at aims, in multiples
  of the car's half length (0 = body centre, 1 = nose).
- `chase_look_height` (m) — how far above the car's centre the look-at aims, straight
  up in world space (0 = the body origin's height); higher tilts the view up the road.
- `chase_tilt_roll_gain` / `chase_tilt_pitch_gain` (deg per m/s²) — how far the
  view leans per unit of lateral / longitudinal acceleration; negative inverts.
- `chase_tilt_max_deg` — clamp on the g-force lean magnitude (either axis).
- `chase_tilt_smoothing` — easing rate for the lean; higher settles faster.

## Bonnet camera

**Source:** `BonnetCamera` `Camera3D` parented to the `Car` in `level_view.tscn`; no
per-frame script. Because it is a child of the car it is rigid to the car's
heading — a classic hood-cam that turns with the car and looks straight forward
(Godot cameras look down local `-Z`, which is the car's front).

Position and field of view come from `config::Config`:

- `bonnet_offset` (default `Vector3(0, 0.7, -0.6)`) — local offset on the car;
  `-Z` is the front, `+Y` raises it to eye height.
- `bonnet_fov` (default `75.0`).

On top of the shared `bonnet_offset`, each `CarLibrary` entry carries a
`bonnet_cam_offset` (`Vector3`, metres, car-local; defaults to `Vector3.ZERO`) so
an individual body can nudge its hood cam to the right spot. `car.gd`'s
`bonnet_cam_offset()` returns the active car's value (zero for the untouched
baseline), and `CameraManager.refresh_bonnet_offset()` sets the bonnet camera's
origin to `bonnet_offset + bonnet_cam_offset`. Because the bonnet camera is a
scene child of `$Car` (not re-parented at boot), `level_view.gd` calls `refresh_bonnet_offset()` right after fielding the car (`apply_car` /
`apply_owned`) — otherwise the per-car offset would only take effect on a later
car swap. `CameraManager._ready()` calls it too, since on a level that loads instantly the car is fielded before the manager is ready. `retarget()` (car swap) re-parents the camera and then calls
`refresh_bonnet_offset()` itself.

**Rust:** the offsets live in `config/catalogue/cars.json` (compiled in: rebuild after editing) and are read by
`camera::manager::per_car_offset`. Check them by eye with `viewer --game-shot=300 --car=<id> --cam=bonnet`: the
bonnet should fill at most a third of the frame. Too low a camera sits inside the body and shows the inside of the
hood as a flat dark block that fills far more than that (December 2026: the F-15, Serpent, Beast, XJS, Surger,
Miot and Porker were all raised). The Actus has no bonnet and is exempt.

To set a car's offset by numbers, run `tools/bonnet_clearance.gd`
(`Godot --headless --path . -s tools/bonnet_clearance.gd`). For every car with a body
model it drops rays onto the body as `car.tscn` seats it and prints the gap from the
camera down to the body, the highest body point in view ahead, roughly where the bonnet
starts, and the `bonnet_cam_offset.y` that leaves `CLEARANCE_M` (0.1 m) of space. Every
shipped car's y is set from it.

The `CameraManager` applies these on `_ready()` and via `retarget(fresh)`,
which re-parents the bonnet camera onto a fresh car and re-points the chase
camera's `target`.

## Photo Mode camera

**Source:** `scripts/photo_mode.gd` (`class_name PhotoModeCamera`, extends `Camera3D`).
Not part of the `CameraManager` cycle — it's a **standalone free-fly camera created on
demand** by `PhotoModeHost` (`scripts/photo_mode_host.gd`, attached by `level_view.gd` — every scene with a `PauseMenu` needs one, and `PauseMenu._on_photo_mode_pressed` stays put if nobody is listening; the host emits `opened(camera)` / `closed` so a world that streams round a viewpoint can follow the photo camera — the level does, see level-editor.md) when the player picks "Photo Mode" from the in-run pause menu (see
[menus.md](menus.md) → "Pause menu"). The whole world stays **frozen** (`get_tree().paused`
remains `true`); only the camera moves, seating itself on the transform and FOV of the
gameplay camera that was active when the player paused, so the shot doesn't jump.

Controls are **deliberately raw physical keys**, not `InputMap` actions, because WASD are the
rebindable driving keys and Ctrl/Shift have no actions: **W/A/S/D** move the camera
**laterally** in the horizontal plane (diagonals normalised so two keys are no faster than
one), **Shift** raises altitude and **Ctrl** lowers it on the **world Y axis** (so looking
straight up doesn't hijack vertical movement), the **mouse looks** around (yaw and pitch,
pitch clamped to ±89 degrees to prevent singularities; no roll — the free camera starts
level), and **Esc** (the `ui_cancel` action, or gamepad **Start** / the `pause` action)
leaves. On a **gamepad**, the left stick moves, the right stick looks (at `chase_look_stick_speed`, which is **degrees** per second, converted with `deg_to_rad` in `PhotoModeCamera._process`), the triggers lower and raise,
and B or Start leaves. Free roam limits the flight to the streamed range around where the camera
started (`max_range_m`: `chunk_m * far_radius`), because the terrain doesn't load further out while
the world is frozen. While photo mode is active, the pause menu is **disarmed** — Esc and the Pause
button talk to the photo camera, not the menu — and every on-screen `CanvasLayer` the scene is
showing is hidden, then brought back on exit. Exiting frees the camera, restores the chrome, calls `CameraManager.activate_current()`
to re-seat the gameplay camera, and opens the pause menu again via `PauseMenu.return_from_photo_mode()`.

The camera owns the mouse pointer (captured in `enter()`, released on `exit()` or if
`_exit_tree` fires without an explicit exit — a defensive safety so a host that frees the
camera can't strand a captured mouse). The lifetime is owned by `PhotoModeHost.open`,
which creates one, calls `enter(from)` to seat it on the current gameplay camera, and frees it
when the `exited` signal fires.

**Movement speed and mouse sensitivity** are read from `config::Config`:

- `photo_move_speed` (m/s) — how fast the camera travels in any direction (WASD movement
  and Ctrl/Shift altitude change use the same speed, travel direction is normalised so diagonal
  movement is no faster than cardinal).
- `photo_look_sensitivity` — **radians of turn per pixel** of mouse motion (applied to
  `InputEventMouseMotion.relative`).

### On-screen touch controls

**Source:** `scripts/photo_mode_controls.gd` (`class_name PhotoModeControls`, extends
`CanvasLayer`). Photo mode's mouse+keyboard story (above) leaves a phone with no way to
move the camera or even leave — there's no Esc key, and `MobileControls`/the Pause button
are hidden for the duration. `PhotoModeHost.open` closes that gap by
building a `PhotoModeControls` overlay, but **only when `Platform.is_touch()` is true**;
desktop and native keep the raw-key/mouse path above and get no overlay at all. It's freed
in lockstep with the camera in `PhotoModeHost._close`. Like the camera, its
`process_mode` is `PROCESS_MODE_ALWAYS` — the tree stays paused for the whole of photo
mode, and this overlay has to keep working through that. It draws on canvas layer 8, above
every in-game layer, so nothing the scene shows can cover the only way out. On a touch screen
`PhotoModeCamera.enter` does **not** capture the mouse (there's no pointer to capture, and on
Android a capture becomes OS pointer capture); look goes through this overlay instead.

It follows the `mobile_controls.gd` idiom throughout (see [mobile-controls.md](mobile-controls.md)):
raw `InputEventScreenTouch`/`InputEventScreenDrag` rather than `Control` buttons, so
several fingers register at once; pointer-index → region-name tracking; `Rect2` hit
regions recomputed on viewport resize (`_layout`/`_compute_rects`).

**Widgets:** an analogue MOVE thumbstick bottom-left (stick up = forward, right = strafe
right — the WASD equivalent), a LOOK thumbstick bottom-right (the gamepad right stick's
twin: turns at `chase_look_stick_speed` degrees/s, right turns right, up looks up —
`PhotoModeControls.apply_look_and_zoom`), UP/DOWN buttons in a column just inside the look
stick (the Ctrl/Shift altitude equivalent, on world up), ZOOM +/- buttons down the right
edge under HIDE (zoom while held at `photo_zoom_button_rate`, same clamp as the pinch), a
BACK button top-left (leaves photo mode, same as Esc), a BOOST toggle above the move stick (`PhotoModeCamera.boost`, also B / gamepad L3: flies `photo_boost_multiplier` times faster, lit while on, dropped on exit), a RENDER toggle button beside HIDE when the host offers a render mode
(`PhotoModeHost.render`; also R / gamepad Y via `PhotoModeCamera.render_requested` — the level's is `LevelView.photo_render`, see level-editor.md), and a HIDE button top-right (hides
every widget for a clean, chrome-free shot). The look stick and zoom buttons are the
visible twins of the drag and pinch gestures below, so a player who never guesses that the
empty screen is draggable still has a control for every axis. Each stick's knob carries its
name (MOVE / LOOK). `tools/photo_mode_capture.tscn` boots the Hafren level with touch forced on and
photographs the overlay.

**Gestures**, layered underneath the widgets: a one-finger drag anywhere off a widget
looks around (`PhotoModeCamera.look_by`, same sign convention as the mouse path — dragging
right turns the view left), and a two-finger pinch anywhere zooms the fov
(`PhotoModeCamera.zoom_by`). On desktop the mouse wheel zooms through the same `zoom_by`, one
`photo_wheel_zoom_step` per notch; a Mac trackpad's two-finger scroll (`InputEventPanGesture`) and pinch (`InputEventMagnifyGesture`) zoom too. Every look input (mouse, drag, look stick, gamepad) goes through
`PhotoModeCamera.look_by`, which slows it by `zoom_look_scale` — the ratio of the current lens's view
width to the one photo mode opened with, capped at 1 — so zoomed in, a drag moves the picture by the
same share of the screen. The one-finger look is suppressed for as long as a second
finger is down, so a pinch can never also swing the camera (`_register_free_pointer`
promotes the pair to a pinch and drops `_look_owner`). When one finger lifts, the other goes
back to looking.

**Controls legend:** off touch, `PhotoModeCamera._build_legend` lists the keyboard / gamepad controls in a panel bottom-left; H hides it (touch has the widgets instead).

**Taking a photo:** P or gamepad X (`PhotoModeCamera.take_photo`) saves the frame as a PNG in the system Pictures folder's `Rally Photos` (the user data folder where there is no Pictures folder), shows "Saved to <path>" (home folder as ~) for four seconds, hiding the legend and that note for the frame it saves and emits `photo_taken(path)`.

**While hidden, a plain TAP restores the widgets** — but a drag still looks and a pinch
still zooms, so a player can compose a shot with the chrome completely gone and only tap
to bring it back when they're done. `PhotoModeControls.is_tap` classifies a
press-then-release as a tap only if it barely moved and didn't linger
(`_TAP_MAX_DIST_PX`/`_TAP_MAX_DURATION_S`). The important corner: while hidden,
`hit_test` returns `""` unconditionally — **hidden means gone, not merely invisible** —
so a tap anywhere, including right over the now-invisible BACK button, restores the UI
instead of leaving photo mode outright.

**Feeding the camera:** each frame `PhotoModeControls` pushes a `Vector3` into
`PhotoModeCamera.touch_axis` (stick → x/z, held UP/DOWN → y), which `_process` adds to the
keyboard's `input_axis()` before calling `apply_move` — `apply_move` normalises the summed
direction, so holding the stick fully over and a key at the same time still can't exceed
`photo_move_speed`. `PhotoModeCamera.zoom_by(factor)` divides the live `fov` by the pinch
ratio and clamps it to `config::Config`'s `photo_fov_min` / `photo_fov_max` (see
[configuration.md](configuration.md)). The third new knob,
`photo_touch_look_sensitivity`, is the drag-to-look figure in radians per pixel — kept
separate from the mouse's `photo_look_sensitivity` because a finger drag and a mouse
delta don't cover comparable pixel ranges.

> Note that the opening `fov` is inherited from whichever gameplay camera photo mode
> took over, and is deliberately NOT clamped into the pinch range on entry — the shot
> opens exactly as the player saw it. The chase camera's speed/nitrous FOV boost can
> therefore start it wider than `photo_fov_max`, in which case the first pinch snaps it
> into range.

> **Known limitation — no web touch-drop watchdog.** `mobile_controls.gd` survives mobile
> browsers dropping `touchend` events with an elaborate JS pointer-watchdog that rebuilds
> pressed state from the browser's own live pointer list every frame (see
> [mobile-controls.md](mobile-controls.md) → *Stuck-touch recovery*).
> `PhotoModeControls` has **no such watchdog** — it trusts the engine's touch events
> directly. So on a touch **web** build, a dropped release can strand the thumbstick or a
> held UP/DOWN button in the pressed state. If this turns out to bite in practice, port
> the same watchdog pattern over rather than re-deriving it from scratch.

One non-obvious piece of the takeover: the `PostProcess` `SubViewportContainer` is always
`PROCESS_MODE_ALWAYS` (`post_process_view.gd._ready`). Its `_process` mirrors the current camera
into the `SubViewport` that actually renders the world (see [rendering.md](rendering.md)), so
paused it would freeze and the photo camera would fly around with nothing on screen changing.

## Rust: the cockpit camera

The third mode in `crates/game/src/camera/manager.rs` (`Mode::Cockpit`, after chase and bonnet in `ORDER`, also offered in Settings → Camera through `settings::CAMERA_OPTIONS`). The eye sits at `cockpit_offset` in car space, the same in every car, with `cockpit_fov` (`CameraManager::cockpit_view`). The interior is `render::cockpit::source()`: a dash with two gauge faces, a windscreen frame (A-pillars and roof bar), a rear-view mirror and a steering wheel, all in eye space and vertex-coloured. The renderer draws it as a second `render::Car` (`Renderer::set_cockpit`), posed at the camera each frame by `World::pose_cockpit` in `crates/app/src/viewer.rs`. That costs two draw calls: the interior, plus the steering wheel as the model's one "wheel" so it can turn. It shows in the P overlay as "cockpit" and needs no LODs, since it always sits at the eye. The steering wheel follows `Car::steering`, the front wheels' real angle after the steering rate limit and the steering assist, not the stick, times `cockpit_steer_ratio` (`cockpit::wheel_pose`). An orange band at the top of the rim shows how far it is turned. While it is shown the player's car body and wheels are hidden (`body_hidden`, `wheels_hidden`) but its lamps and shadow stay. Render it with `viewer --game-shot=<tick> --cam=cockpit`.
