# Racing wheel input and force feedback

**Status:** the controller debug tool, a console set-up wizard, wheel input (steering + two pedals) and direct steering are in, untested on real hardware; force feedback (Windows, first version) is in and untried on hardware; a calibration menu page and paddles/clutch/buttons are not (`todo/2026-12-10-steering-wheel-ffb.md`, stages 1-3).
**Source:** `crates/game/src/input/wheel.rs` (`WheelConfig`, `Wheel`, `Wizard`), `crates/app/src/wheel_setup.rs` (`--setup-wheel`), `crates/app/src/play.rs` (`drive_input`, `wheel`), `crates/physics/src/car.rs` (`direct_steering`, `update_steering`), `crates/platform/src/pads.rs` (debug tool), `DeviceEvent::PadRawAxis` in `crates/platform/src/input.rs`, `crates/platform/src/input.rs` (`Gamepads`, the standard-layout mapping the game uses today), `crates/app/src/main.rs` (`--pads`), `.github/workflows/deploy.yml` (`Pads.bat`)
**Tests:** `crates/platform/src/pads.rs` (formatting, axis ranges), `crates/game/src/input/wheel.rs` (calibration maths, wizard on fake readings), `crates/physics/tests/car_behaviour.rs` (`direct_steering_*`), `crates/game/tests/run.rs` (`a_replay_of_a_wheel_drive_steers_directly_like_the_drive_did`). None needs hardware.

## Controller debug tool

`viewer --pads` (or `--pads=<seconds>`, which stops after that long) prints every controller `gilrs` can see: name, system name, vendor:product, uuid, how `gilrs` maps it (SDL mapping / driver layout / none), whether `gilrs` can send it force feedback, power. Then it prints raw events live: axes as `pad N axis <code> (<gilrs name>) <value>` with the lowest and highest value seen so far, buttons as pressed / released. Axis jitter below 0.05 is not repeated. At the end (time limit only) it prints each axis's range.

The Windows zip ships `Pads.bat` beside `Tappa.bat`: double-click it with the wheel plugged in, turn the wheel, press each pedal and paddle, and read off which code is which. This is how the raw layout of a wheel is learned before the input mapping is built.

Notes for reading it:
- On Windows `gilrs` uses the Windows.Gaming.Input backend (`gilrs-core` `windows_wgi`). A wheel that is not an Xbox-style pad usually shows `mapping: none (raw codes only)` and axes named `Unknown`; the code is what identifies it.
- `gilrs` force feedback is rumble kinds only (strong/weak magnitude). Constant, spring and damper forces for a wheel need DirectInput on Windows, so "force feedback: not available" for a wheel is expected and is why stage 3 plans a separate backend.

## Wheel input (set up with `viewer --setup-wheel`)

`Gamepads::poll` emits `DeviceEvent::PadRawAxis { pad, code, value }` for every axis reading (value as `gilrs` normalises it, -1..1), alongside the standard mapped events. `Wheel` keeps the latest reading per code and turns it into steering (-1 left .. +1 right) and throttle / brake (0..1) through a `WheelConfig`:
- `steer: {code, left, centre, right}` raw readings at full left lock, centre, full right lock (each side scaled separately, so an off-centre or lopsided wheel still reaches full lock);
- `throttle` / `brake: {code, released, pressed}`: either may be the larger number, so inverted pedals work;
- `lock_share` (share of the wheel's travel that is full lock; 1 = the whole range), `deadzone`, `linearity` (exponent). These three have no UI yet: edit `wheel.json`.

`viewer --setup-wheel` (or `SetupWheel.bat` in the Windows zip) walks through: rest, full left, full right, throttle flat down, brake flat down, picking at each step the axis that moved furthest from its resting value (`Wizard`), and writes `wheel.json` in the save folder (`platform::storage::save_dir()`, still Godot's `app_userdata/TAPPA` folder so old saves are found; key `game::input::wheel::WHEEL_FILE`). `Player` loads it at start (`crates/app/src/play.rs`).

While a calibrated wheel has reported (`Wheel::active`), `Player::drive_input` takes steering only from the wheel (keys and sticks would add to its angle), takes the larger of wheel and keyboard/pad for throttle and brake, and sets `Game::wheel_driving`, which `Game::node_car` (`crates/game/src/tick.rs`) copies to `Car::direct_steering`. In that mode `Car::update_steering` skips the turn-rate request, counter-steer, yaw hold, drift pull and eased steering rate: the road-wheel angle is `input × steer_limit` at once. Full lock is `steer_limit` at every speed, by decision: a real car points its wheels by the wheel angle and nothing else, so there is no speed-based lock reduction.

The post-stage replay (`crates/game/src/stage_replay.rs`) records `Car::direct_steering` per frame (`Frame::direct_steering`) and replays with it, so a wheel run's replay steers as the drive did.

Not done: a calibration menu page with keyboard/pad navigation (the wizard is console-only), wheel buttons/paddles/clutch, a setting to turn direct steering on without a wheel, web (the Gamepad API route).

## Force feedback (Windows)

`crates/platform/src/ffb.rs` (`Ffb::open`, `Ffb::set(force, spring, damper)`): DirectInput 8 through the `windows` crate. It opens the first attached force-feedback device (`EnumDevices` with `DIEDFL_FORCEFEEDBACK`), takes it exclusive and foreground on the game window and runs three infinite effects on the steering axis: a constant force (-1..1, positive = push right), a centring spring and a damper (0..1). The Moza driver does not implement `DIPROP_AUTOCENTER` or a device-wide `DIPROP_RANGE` (`E_NOTIMPL`), so those calls are best-effort. If the device was lost (alt-tab) it re-acquires and restarts the effect. Other platforms: `open` returns `None`. A separate DirectInput handle from the axis reader (`dinput.rs`).

`crates/app/src/play.rs` opens it once, the first frame a calibrated wheel has reported, and every frame runs `Feel::step` (`crates/game/src/input/wheel.rs`): `-Car::rack.torque / ffb_full_torque_nm * ffb_gain`, smoothed over `ffb_smoothing_s`, soft-clipped with `tanh` (so strengths between nothing and the limit exist; a hard clamp made every corner 100%), faded in over a second, and zero while paused, in a menu or with no wheel active. The spring (`ffb_centre_spring`, fading out by `ffb_centre_fade_kmh`) and damper (`ffb_damper`) stay on in menus: a direct-drive wheel with no centring force stays wherever it was left, and with direct steering that is a car held at full lock. `ffb_invert = true` flips the force for a wheel whose positive DirectInput direction is the game's left. The minus sign is because the rack torque is the tyres' pull toward the opposite lock (`trail_makes_the_tyres_try_to_straighten_the_wheels`), so the force opposes the steering angle (confirmed in a scripted run: steer right gives a push left).

The wheel force is also divided by the car's front-axle grip (`wheel::grip_scale`: `2 × mu × N` with `mu` = `wheel_friction_slip_front` × `tire::load_factor(...)` of the front tyre width and load, `N` = `mass × g × weight_front / 2`), relative to `ffb_grip_ref_n` and clamped 0.25-4×. A grippier, heavier or wider-tyred car gets less force and a loose light one more, so every car's peak force lands in a similar range instead of the big ones pinning the wheel. It reads the live car config, so tyre parts and tuning count; weather and surface do not (the physics already lowers the rack torque there). Tests in `wheel.rs`: `more_front_grip_means_less_wheel_force`, `the_grip_scale_is_bounded_…`.

The wheel is opened for force feedback only once the game window has focus (DirectInput refuses a foreground exclusive grab otherwise: `DIERR_OTHERAPPHASPRIO` reads as "Access is denied"). If it cannot be opened (for example another program has it exclusively) `play.rs` retries every `FFB_RETRY_MS` (1 s) for as long as the wheel is active, and warns once: it keeps the error and, once loading is over and no menu is up (a menu closed by the end of loading would swallow it), `Menus::show_ffb_failed` raises a popup (`confirm::ffb_failed`): Retry (`Effect::FfbRetry` → `Shell::ffb_retry`, the open is tried again) or Don't use my wheel (`Effect::FfbWheelOff` → `Wheel::disabled`: no wheel input or force feedback for the session). Back picks the second. Test: `a_failed_wheel_open_offers_retry_…` in `crates/game/tests/pages.rs`.

Scale: the simulated rack torque is about 7-15 N·m in a mild corner and 35-60 N·m at full lock, so `ffb_full_torque_nm` is 25 (at 6, 43% of a scripted drive was pinned at 100%; at 25 it is 2%).

Limits: updated once per rendered frame rather than from a 400 Hz+ thread, no road texture or impacts, no Settings slider, one device chosen with no way to pick.

## Debug log and the scripted drive

Every native `--play` run writes `build/debug/run-<time>.log` (`crates/app/src/debug_log.rs`, flushed every frame): the first line says whether force feedback opened, then `pad_axis` lines for gamepad stick events and a `frame` line per frame with tick, speed, wheel steer/throttle/brake, the first steered wheel's angle, `rack_nm`, the smoothed and final force, the spring, camera `look_yaw` and `look_stick`, and the mouse position, movement and event count. `viewer --play --wheel-script --windowed --frames=3000` drives the game with no hardware: it picks Free roam from the run menu, feeds `script_drive` (`wheel.rs`: accelerate, slow weave, hard right, hard left, brake, fast weave, 30 s) as a synthetic wheel, ignores the real wheel's events, and computes the force feedback output into the log without sending it to a device.

## Wheel axes come from DirectInput (Windows)

The Moza R3 with the ES wheel and SR-P Lite pedals shows through `gilrs` (the Windows gamepad layer) as 2 axes and 0 buttons, but through DirectInput as 8 axes, 128 buttons and 1 hat. So `crates/platform/src/dinput.rs` `Reader` (owned by `Gamepads`, polled with it every frame) reads the first force-feedback DirectInput device (its type is reported as first-person, not driving, so the type cannot pick it) non-exclusively in the background and turns every axis into `DeviceEvent::PadRawAxis` with `pad: READER_PAD` (100) and code `di:<object name>` (`di:X Axis`, `di:Slider`, ...). Values are scaled to -1..1 from each axis' own range (`axis_value`; the driver refuses to set a device-wide range, so the range is read back per axis). An axis is sent when it first reads and then when it moves by `CHANGE_MIN`. The wheel set-up and `Wheel` take these codes like any other, so `SetupWheel.bat` must be run again: a `wheel.json` written from the `gilrs` codes names axes that no longer report. If no device is found it retries every 180 polls (a wheel plugged in later is found).

While a DirectInput wheel is open, `Gamepads::poll` drops every `gilrs` axis event from the gamepad with the wheel's vendor id (`Reader::wheel_vendor`, from the product GUID). The Windows gamepad layer maps the wheel's other axes onto stick axes, and a released pedal rests at -1: the right-stick "look left" action was held at full for a whole run, so the chase camera orbited constantly (found from the `look_stick=-1.00` frames in `build/debug/run-*.log`).

Still not read: the buttons and the hat (no event type for them yet), and on other platforms the wheel stays on `gilrs`.
