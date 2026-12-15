# Suspension geometry (Rust)

**Source:** `crates/engine_sim/src/geometry.rs` (`wheel_frame`, `AxleGeometry`, `CamberTyre`, `ground_camber`), `crates/physics/src/car.rs` (`Car::spawn`, `physics_process`, `read_rack`), `crates/physics/src/vehicle.rs` (`WheelParams::geometry/side/ride_compression`, `travel_from_ride`), `crates/engine_sim/src/drivetrain.rs` (`tire_force`, `WheelIn.lean`), `crates/game/src/car_visual.rs` (`wheel_poses`), `crates/render/src/car.rs` (`WheelPose.lean`, `wheel_matrix`), `crates/app/src/main.rs` (`--wheel-rig`, `--wheel-scene`), `config/game.toml`, `config/catalogue/cars.json`
**Tests:** `crates/engine_sim/src/geometry.rs` (unit), `crates/physics/tests/car_behaviour.rs` (toe, camber grip loss, rack torque, neutral, static camber at ride height). Parity tests skip without `build/parity/car_setup.json`: `mkdir -p build/parity && cp web/game/data/car_setup.json build/parity/` and run with `TAPPA_PARITY_REQUIRED=1` so a missing file fails instead of skipping.

How the wheel's heading, camber and hub are worked out, how camber enters the tyre, and the rack torque readout: see [car-physics.md](car-physics.md) › *Suspension geometry* and [drivetrain-and-tires.md](drivetrain-and-tires.md) › *Camber*. How to photograph it: [debug-tools.md](debug-tools.md) › *Wheel close-ups*.

**Report with screenshots and edge cases:** [suspension-geometry/report.md](suspension-geometry/report.md).

Part of the wheel / force-feedback plan in `todo/2026-12-10-steering-wheel-ffb.md` (stage 4).

## Ray-cast hub height fix (December 2026)

`Vehicle` (`crates/physics/src/vehicle.rs`) used to start the suspension ray one wheel radius above the hardpoint but scale the hit
distance as if it started at the hardpoint, so the hub sat ~25% of the ray short: the default car's tyres were ~90 mm inside the
ground. The ray now starts at the hardpoint and `hit_distance` is the true distance, so the hub is exactly `wheel_radius` above flat
ground. Consequence: every car sits ~90 mm higher (spring equilibrium is unchanged, the ground is simply where it really is).
Side effect: a sideways slide now dies away more slowly (tyre forces act at the real contact point, ~90 mm lower arm for roll), so the
parity test `a_centred_stick_points_the_nose_where_the_car_is_going` samples at 90 ticks instead of 60. The assist code is unchanged.

Braking-dive check (`--wheel-scene=dive`): at replay tick 900 braking from 157 km/h compresses the front (+44/+29 mm) and lifts the rear (−44/−58 mm), as expected. The earlier "all four below ride height" reading at tick 2100 is specific to that spot in the replay (terrain), not a general suspension fault; traced: at tick 2100 the car is climbing at +3.4 m/s vertically over a crest, so the body keeps rising while the road falls away and all four springs extend (every wheel still touches). It is not a suspension fault.

Flat-ground check: parity test `braking_on_flat_ground_dives_the_nose_and_lifts_the_tail` (`crates/physics/tests/car_behaviour.rs`) brakes each fixture car on a flat plane and compares with a coasting control: front travel higher, rear lower, every wheel grounded. It runs at 6 m/s because the fixture cars start in a low gear, where engine braking alone saturates the tyres at 25 m/s (AWD coasting then decelerates exactly like braking).

## Per-car numbers (December 2026)

A car with no value for a geometry key gets 0 (neutral), not the previous car's number (`config::Catalogue::apply_car`, `GEOMETRY_KEYS`).

Each car in `config/catalogue/cars.json` now has its own values for all of caster, kingpin, scrub, mechanical trail, static camber, camber gain, caster gain, static toe and bump steer (front), and static camber, camber gain, static toe, bump steer (rear), picked from the real-world layout the car imitates (double wishbone roadster/viper/xjs, MacPherson FWD hatches, live-axle muscle cars and trucks with 0 rear camber gain, rear-engine 911 with more rear toe-in and camber). They are plausible values, not measured ones. Static toe is deliberately uniform on every car: front `static_toe_deg_front = -0.1` (slight toe-out) and rear `static_toe_deg_rear = 0.2` (slight toe-in); positive is toe-in and negative toe-out in `wheel_frame`. Quadratic terms (`*_per_m2`) are still 0.
The tyre coefficients in `config/game.toml` are on at modest values: `tire_camber_grip_loss = 2.0`, `tire_camber_thrust = 0.15`, `tire_pneumatic_trail_m = 0.035`. These do change handling slightly (outside tyres lean about 3-4 degrees in a corner); the pneumatic trail only affects the rack torque readout.
