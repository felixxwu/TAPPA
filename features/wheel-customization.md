# Car wheels (how a car's wheels look)

A car's wheels are not part of its body `.glb`. Every car is drawn from the shared car
scene (`car.tscn.tapn`, imported by `crates/import`), whose `Wheel*/Tire` nodes are one
tyre mesh reused for all cars, sized and skinned per car from its catalogue entry
(`config/catalogue/cars.json`). So any wheel texture fits any body: there is no rigging or
wheel-well fitment.

What joins the wheels to the body is in [suspension-visuals.md](suspension-visuals.md).

There is no wheel-swap screen: a car always wears its own wheels.

## Where it lives

| Piece | Where |
|---|---|
| Size and placement | `crates/app/src/viewer/load.rs` → `wheel_spec`: `track`, `wheelbase`, `wheel_radius`, `wheel_width_front` / `wheel_width_rear`, and the rest drop from the suspension travel and stiffness |
| Texture | the car's `wheel_texture` catalogue field, read in `viewer::load::load_car` |
| Mesh building | `crates/render/src/car.rs` → `from_scene`: scales the tyre mesh to the spec's radius and width (`tyre_size`), groups the four tyres into `WheelMount`s and swaps in `wheel_texture` for their material |

Wheel size is a physics value (ride height, grip) and comes only from the car's own
entry; the texture is cosmetic.

## Tests

- `crates/app/src/viewer/load.rs` → `every_car_with_a_wheel_texture_gets_it_on_all_its_wheels`
  (needs `build/neutral`, skips without it).
