# Racing wheel input and force feedback

**Status:** the controller debug tool, a console set-up wizard, wheel input (steering + two pedals) and direct steering are in, untested on real hardware; a calibration menu page, paddles/clutch/buttons and force feedback are not (`todo/2026-12-10-steering-wheel-ffb.md`, stages 1-3).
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
