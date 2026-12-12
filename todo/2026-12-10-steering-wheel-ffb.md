# Steering wheel + force feedback (and the suspension geometry behind it)

**Status:** draft from a conversation with the user 2026-12-10. Stage 4 (suspension geometry) has landed in a first version, completed items removed; see its section for what is left. Stages 1–3 are agreed in outline, not started; the open questions need the user's steer before work begins.
**Depends on:** nothing unfinished. Stage 3 (self-aligning torque) is better with stage 4 (geometry) but ships without it.

## Why

Let a player drive with a racing wheel and pedals, and feel the car through the wheel on native builds.

## Goals

- Wheel, pedals and paddles work as an input device (desktop, web, Linux/Windows/macOS), with calibration and rebinding.
- A **direct steering** mode: the wheel angle sets the front wheel angle.
- Force feedback on Windows and Linux: self-aligning torque (goes light past peak grip), centring, damping, road texture, impacts, with a gain slider.
- Later: suspension geometry (steering axis, toe/camber/caster as functions of travel) so the torque and the wheel visuals come from real geometry.

## Non-goals

- Force feedback on the web build. The Gamepad API only has dual-rumble; the only route is WebHID with a protocol per brand (Chromium only, no mature library: `webhid-wheel` covers FFBeast and USB-PID devices, LibreCorsa lists classic Logitech wheels as untested). Wheel **input** on web is in scope; FFB is not.
- Full wishbone/linkage modelling (curves per car are enough).

## What exists today (verified in code)

- **Input:** `crates/platform/src/input.rs` uses `gilrs`; `translate_pad_axis` maps only the standard stick and trigger axes (`PadAxis`). Actions are analog strengths (`crates/game/src/input/actions.rs`, `bindings.rs`, `remap.rs`, `table.rs`). Rebinding UI is in Settings → Key bindings (`features/controls.md`).
- **Tick:** fixed 60 Hz (`crates/game/src/tick.rs`, `1.0 / 60.0`).
- **Steering is not direct.** `Car::update_steering` (`crates/physics/src/car.rs`) turns the input into a *turn-rate request* (`steer_request` eased at `steer_request_rate`), then aims the wheels at `null + share * asin(slip_peak)` with counter-steer, `yaw_hold_gain`, drift pull and the spin assist. Below `tire_norm_floor` the input steers the wheels directly. See `features/car-physics.md` ("The Rust game no longer servos…").
- **Tyre slip data:** `Drivetrain::front_axle_state()` (`crates/engine_sim/src/drivetrain.rs`) gives `slip_angle`, `slip_lat`, `slip_long`, `slip_peak`, `v_long`, `in_contact`, load-weighted over the axle.
- **Suspension travel is tracked per wheel:** `WheelState::suspension_length` in `crates/physics/src/vehicle.rs` (ray-cast strut, clamped to `rest_length ± travel`; springs, dampers and bump stop from `Car::spawn`). The strut itself is still a straight ray; toe, camber and caster now change with travel through `crates/engine_sim/src/geometry.rs` (`wheel_frame`).
- **Force feedback:** a first Windows version exists (`crates/platform/src/ffb.rs`, `features/wheel-input.md`, "Force feedback"): constant force from `Car::rack` plus a centring spring and damper, per rendered frame; the scripted drive and `build/debug/` logs are how it is checked without a person at the wheel.

## Stages

### 1. Wheel as an input device
- **Done (untested on hardware):** `viewer --pads` / `Pads.bat` lists controllers and raw axes; `viewer --setup-wheel` / `SetupWheel.bat` learns steering + two pedals into `wheel.json`; the game reads it (`features/wheel-input.md`). Next: run both with the Moza R3 and report what they show. Still to do: calibration menu page, paddles/clutch/buttons, web.
- Read raw `gilrs` axes/buttons for a wheel-class device (steering, throttle, brake, clutch, paddles, d-pad), not only the standard layout. Add a calibration page (range, centre, invert, per-pedal range) with keyboard + gamepad navigation (`features/menu-navigation.md`) and a nav test.
- Persist the mapping in the profile like `input_bindings`.
- Web: Gamepad API axes, same mapping.
- Wheel angle degrees-of-rotation setting (e.g. 270–900°) and a linearity/deadzone option.

### 2. Direct steering mode
- **Done:** `Car::direct_steering` (wheel angle = road-wheel angle, full lock at every speed), switched on while a calibrated wheel is active. Decided with the user: no speed-sensitive lock reduction, real cars steer by wheel angle only. Stage replays record the mode. Left: a setting to turn direct steering on without a wheel.
- New path in `update_steering`: wheel angle → `steer_limit × f(speed)` front wheel angle, bypassing the turn-rate request, counter-steer and spin assist (the player does that with their hands). Decide the speed-sensitive lock-limit rule (see open questions).
- Selected automatically when a wheel is the active device, or by a setting. Sample the wheel every frame and apply it on the next tick to keep latency down.

### 3. Force feedback (native)
- A separate FFB loop (400 Hz–1 kHz) on its own thread, fed from the 60 Hz sim through a lock-free latest-value hand-off. The sim crates must stay free of clocks and sleeps (`clippy.toml`).
- Platform backends behind one trait: Windows DirectInput; Linux evdev via `gilrs::ff` (verify it supports constant/periodic effects on wheels before relying on it); macOS IOKit HID later if wanted.
- Signal: self-aligning torque ≈ front lateral force × (pneumatic trail that collapses past `slip_peak` + mechanical trail once stage 4 exists), plus speed-scaled centring, damping, clipping. Road texture and kerb/gravel buzz synthesised at the FFB rate from surface type and speed; impacts from the damage model. Gain, strength and per-effect sliders in Settings.
- FFB safety: ramp up on start, zero torque on pause, menus, load screens and on device loss.

### 4. Suspension geometry: what is left
The steering axis, camber in the tyre model and geometry-vs-travel curves have landed (`features/suspension-geometry.md`, report in `features/suspension-geometry/report.md`). Left:
- Per-car authored numbers (all ten cars share placeholders).
- A suspension lab page, an H-overlay readout of `Car::rack`, camber on yard/ghost/remote cars.
- Wishbone pivot-point modelling only if the curves prove too coarse.

## Testing and verification

- **Suspension lab** (`tools/suspension_lab.html`, Rust via `crates/labs`, `tools/build_labs.sh`; no game logic in JS): one corner of the car, a travel slider from full droop to full bump, wheel pose from the real geometry functions, steering axis / trail / scrub drawn as lines, toe/camber/caster read-outs, a steering slider that pivots the wheel about the axis. Per `CLAUDE.md`, the page is only UI.
- **Viewer shots:** `cargo run --release -p app --bin viewer -- --game-shot=<tick> --eye=… --out=<dir>` from a low side-on camera on a rough stretch to see wheel pose under load; H overlay draws the axis and rack force.
- **Unit tests** (logic that holds for any reasonable values, never pinned tuning numbers, synthetic cars not catalogue entries): zero travel gives the static angles; rack torque changes sign with lateral force; torque falls past peak slip; direct steering maps wheel angle monotonically to wheel angle; FFB output is zero when paused or the device drops; calibration maps min/centre/max to -1/0/+1.
- Menu nav test for the calibration page.
- P overlay stats entry if any new thing is drawn (axis debug lines excepted if debug-only).
- Docs: update `features/controls.md`, `features/car-physics.md`, add `features/force-feedback.md`, index it in `features/README.md`.

## Open questions (for the user)

- ~~Which wheels matter first?~~ Answered 2026-12-11: the user owns a Moza R3 (user says "Moser R3"; confirmed it is the Moza R3) direct-drive base and a Thrustmaster T300 (in storage, not the main one). Test on the R3 first, on Windows (the user connects it to their Windows PC): build the DirectInput backend first; the Linux evdev path comes after. This container is Linux with no wheel, so nothing here can be tried against hardware: the user has to run Windows builds (CI builds them) and report. Both are USB force-feedback wheels; the R3 is a direct-drive base, the T300 belt-driven. To verify before relying on it: how each shows up to `gilrs` (raw axes, PID force-feedback support) on Windows and Linux.
- Direct steering: full real lock at all speeds, or speed-limited lock for wheels with 900° rotation?
- Keep the steering assist switch (Settings → Display) as is, with the wheel always bypassing it?
- Stage 4: authored per-car numbers by hand, or derive plausible defaults from the car's size and drive type?
- Do you have hardware to test on, or do we ship stage 3 blind and rely on tester feedback?
