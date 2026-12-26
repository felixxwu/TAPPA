# Visible suspension

**Source:** `crates/models/src/suspension.rs` (`Rig`, `Kind`), `crates/app/src/suspension.rs` (`rig`), `crates/render/src/car.rs` (`Rig`, `RigPiece`, `Car::pose_rig`, `WheelMount::held_in_arch`), `crates/models/src/arch.rs` (`room`), `config/catalogue/cars.json` (`suspension_front`, `suspension_rear`)
**Tests:** `crates/models/src/suspension.rs`, `crates/models/src/arch.rs` (unit), `crates/render/src/car.rs` (`a_wheel_moves_freely_low_in_its_arch_then_slows_and_never_passes_the_top`), `crates/app/src/viewer/load.rs` (`every_catalogue_car_has_a_body_and_four_wheels_in_the_imported_car_scene`), `crates/game/tests/run.rs` (`a_drivetrain_conversion_changes_the_drawn_car_so_its_driveshafts_follow_the_driven_wheels`)

The arms, springs, brakes, axles and driveshafts between a car's wheels and its body. It is looks only: physics has its own mounting points ([suspension-geometry.md](suspension-geometry.md)), and it never shows from the chase camera. Low cameras, replays, jumps and crashes show it, most of all on cars with open undersides (f150, acty).

## Types

Each car names one per axle in `cars.json`. Sizes come from its track, wheel size and hub height.

| Name | What it is |
|---|---|
| `double_wishbone` | two A-arms and a coilover |
| `macpherson` | lower arm and a strut |
| `twin_i_beam` | two crossing beams with radius arms (old Ford trucks) |
| `multi_link` | four links, a trailing blade, separate spring and damper |
| `semi_trailing` | angled trailing arm and a coilover |
| `torsion_beam` | trailing arms joined by a cross beam |
| `leaf_axle` | solid axle on leaf springs |

Front axles also get a steering rack and tie rods. Driven axles get a diff and spinning half shafts, or a diff in the solid axle. When the engine is far from a driven axle (`TRANSAXLE_REACH_M`), an engine sump, gearbox and propshaft join them; otherwise a transaxle block does. `engine_pos` places the engine.

A new type is a `Kind`, its name in `Kind::parse`, and a method on `Side`.

## How it moves

Every tube, drum, slab and coil is one piece (at most `MAX_RIG_PIECES`, 192). `Rig::shape` makes the mesh once, each point given relative to its piece. `Rig::pose` turns the four wheel poses into one `Piece` each (start, length and two directions across), only when a wheel has moved. `Car::upload` sends those with the car's other uniforms in one write, and the vertex shader (`ps1_models_lit.wgsl`) places the points. The list of pieces never changes, so anything that picks which parts exist, such as propshaft or transaxle, uses the resting hubs and never the pose: right after a car swap the old mesh can be posed on the new car's wheelbase. Sizes across a piece belong to the shape, so a pose can't change them.

Parts between body and wheel simply stretch; only damper sleeves keep their length. `Rig::settle` first adds a solid axle's tilt to the lean of both its wheels, so a wheel bent by a crash keeps its own lean on top. Whoever poses a car therefore leaves that tilt out (`car_visual::wheel_poses`).

`Rig::new` measures the body's underside round each axle (`Underside`), so inner mounts stay above the floor and springs stop under the bodywork. Leaf springs shorten, both halves alike, to end under the body on a car with little overhang behind the axle (acty). When a corner is crushed, its mounts move by the same amount as its wheel.

## Wheels stay inside their arches

Physics lets a wheel rise much further than the bodywork has room for. The drawn wheel stops early, in two steps, and physics never knows: on a hard landing the drawn tyre sinks into the ground instead of coming through the wing.

- `car_visual::wheel_poses` stops it `hidden_bump_travel` below the physics mount.
- `WheelMount::held_in_arch` (`crates/render/src/car.rs`) then keeps it under `WheelMount::room`, slowing over the last 4 cm (`ARCH_EASE_M`). A crushed corner takes its arch along. The pace ghost's wheels go through it too.

`room` is measured per wheel when the car loads (`fit_arches` in `crates/app/src/viewer/load.rs`, `models::arch::room`), so a new car needs no numbers. Where the wing covers the tyre, the tyre may tuck up past the arch liner until it would meet the outer skin. Where the tyre stands proud of the wing, it stops at the arch lip. It is measured with the wheel straight and upright, before an aero kit is fitted (a wing over the boot is not an arch).

To look at it: `--wheel-scene=landing`, or `--wheel-rig=300;0`. Both frame a front wheel; for the rears, point `wheel_rig`'s wheel pick (`crates/app/src/main.rs`) at a wheel that doesn't steer.

## Which cars have it

The player's car, ghosts, other players' cars and the car cards, since they all load through `viewer::load::load_car`. For-sale yard cars don't: `stock_model` ignores the rig. A drivetrain conversion adds `+drive<mode>` to the model key (`fitting::model_key`), so the shafts follow the driven wheels.

It costs one draw per car (two for a ghost, which draws twice), listed as "car suspension" in the P overlay. It is hidden with the body in the cockpit view.

To look at it: `--wheel-rig` writes `front_axle`, `rear_axle` and `low_side` views ([debug-tools.md](debug-tools.md)).
