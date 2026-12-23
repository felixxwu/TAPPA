# Suspension geometry (Rust)

**Source:** `crates/engine_sim/src/linkage.rs` (`Mounts`, `TravelTable`), `crates/engine_sim/src/geometry.rs` (`wheel_frame`, `AxleGeometry`, `CamberTyre`, `ground_camber`), `crates/physics/src/car.rs` (`Car::spawn`, `physics_process`, `read_rack`), `crates/physics/src/vehicle.rs` (`WheelParams::geometry/side/ride_compression`, `travel_from_ride`), `crates/engine_sim/src/drivetrain.rs` (`tire_force`, `WheelIn.lean`), `crates/game/src/car_visual.rs` (`wheel_poses`), `crates/render/src/car.rs` (`WheelPose.lean`, `wheel_matrix`), `crates/app/src/main.rs` (`--wheel-rig`, `--wheel-scene`), `config/game.toml`, `config/catalogue/cars.json`
**Tests:** `crates/engine_sim/src/{geometry,linkage}.rs` (unit), `crates/physics/tests/suspension_handling.rs` (every car on mounting points against its curves), `crates/physics/tests/car_behaviour.rs` (toe, camber grip loss, rack torque, neutral, static camber at ride height).

How the wheel's heading, camber and hub are worked out, how camber enters the tyre, and the rack torque readout: see [car-physics.md](car-physics.md) › *Suspension geometry* and [drivetrain-and-tires.md](drivetrain-and-tires.md) › *Camber*. How to photograph it: [debug-tools.md](debug-tools.md) › *Wheel close-ups*.

**Report with screenshots and edge cases:** [suspension-geometry/report.md](suspension-geometry/report.md).

Part of the wheel / force-feedback plan in `todo/2026-12-10-steering-wheel-ffb.md` (stage 4).

## Mounting points (December 2026)

An axle with `suspension_mounts_front` / `suspension_mounts_rear` in `cars.json` gets its camber, caster and toe over travel from where its arms are bolted on. `Car::spawn` solves the arms once per wheel into a table (`TravelTable`, every 2 cm) and `wheel_frame` looks it up. Points are for the right wheel: x metres from the car's middle, y up and z back from the hub at ride height.

| Points | Suspension |
|---|---|
| `lower` (2), `upper` (2), `link` | double wishbone, multi-link |
| `lower` (2), `strut_top`, `link` | MacPherson strut |
| `pivots` (2) | semi-trailing arm, torsion beam, Twin I-Beam (its pivot is past the car's middle, so x is negative) |

`link` is the inner end of the steering or toe link. The wheel-side ball joints are not listed: on a steered axle they sit on the axis given by caster, kingpin, scrub and trail (`Upright::steered`). Static camber and toe are still alignment settings. The sideways movement of the hub, roll centres and anti-dive are not modelled; the wheel is still a vertical ray.

**The arms stop at the bump stop.** Physics lets a wheel rise `hidden_bump_travel` past the point where the drawn wheel stops, up to about 36 cm above ride height on a hard landing. No real arm reaches that far, and solving there once steered a wheel by 40 degrees. Past the drawn stop the angles hold.

**Solid axles.** A `leaf_axle` has no mounting points. Both its wheels lean with the axle, so camber comes from the height difference between the two wheels (`AxleGeometry::on_solid_axle`, `Vehicle::geometry_travel`): they stay square to the road while the body rolls. Bump steer works on the same difference, so it steers the axle in roll and does nothing when both wheels rise together.

**The curves are the test's target.** `camber_gain`, `caster_gain` and `bump_steer` stay in `cars.json` as a plain description of what the mounts do, and `suspension_handling.rs` drives every car on both and fails if they handle differently. To change a car's handling on purpose, move its mounts and its curves together. An axle with neither mounts nor a solid axle would run on its curves.

Most mounts were fitted by a numerical search to match the curves closely within about 8 cm of ride height. A strut cannot follow a straight camber line: it loses camber gain as it rises, so strut fronts stand up to about 4.5 degrees more upright at the bump stop than their curve says.

### Cars whose handling changed

Measured in `suspension_handling.rs` drives against the old curves. The other cars moved by less than 1% on flat ground.

| Car | Why | What changed |
|---|---|---|
| charger, beast | rear tyres now stay flat to the road | 16% less cornering in a gentle bend (more understeer); limit grip within 2% |
| acty | the same, and a normal-width steering rack | 19% less cornering in a gentle bend; steering up to 9% heavier near the limit |
| f150 | the same, and real Twin I-Beams: -62 deg/m of front camber, was -10 | 8% more cornering in a gentle bend, 3% more in a hard one; steering 30-90% heavier; 19% less turning after a landing |
| porsche911 | a normal-width steering rack | steering 2-9% heavier, cornering within 1% |

### Still not realistic

- **Floors:** most inner lower mounts sit 6-20 cm below the car model's floor, which is drawn about level with the hubs. The drawn arms are kept above it, so they are not in exactly the same place as the physics ones.
- **Travel:** 12-19 cm up and 16-31 cm down from ride height is long for a road car. On the f150 it tilts a hanging front wheel by about 19 degrees.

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

Each car in `config/catalogue/cars.json` now has its own values for all of caster, kingpin, scrub, mechanical trail, static camber, camber gain, caster gain, static toe and bump steer (front), and static camber, camber gain, static toe, bump steer (rear), picked from the real-world layout the car imitates (double wishbone roadster/viper/xjs, MacPherson FWD hatches, live-axle muscle cars and trucks with 0 rear camber gain (the axle's own tilt replaces it), rear-engine 911 with more rear toe-in and camber). They are plausible values, not measured ones. Static toe is deliberately uniform on every car: front `static_toe_deg_front = -0.1` (slight toe-out) and rear `static_toe_deg_rear = 0.2` (slight toe-in); positive is toe-in and negative toe-out in `wheel_frame`. Quadratic terms (`*_per_m2`) are 0 except on the f150 front.
The tyre coefficients in `config/game.toml` are on at modest values: `tire_camber_grip_loss = 2.0`, `tire_camber_thrust = 0.15`, `tire_pneumatic_trail_m = 0.035`. These do change handling slightly (outside tyres lean about 3-4 degrees in a corner); the pneumatic trail only affects the rack torque readout.
