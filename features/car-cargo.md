# Car Cargo

**Source:** `crates/render/src/cargo.rs` and `cargo/layout.rs`, `tools/cargo_lab.html`, `models/car_cargo.json`; Godot original `scripts/car_cargo.gd`.

**Tests:** `tests/headless/test_car_cargo.gd`

Cardboard boxes held down by orange straps, shown on the player's car while a delivery's cargo
is aboard (`LevelView.delivery` has `cargo_hp`; see the deliveries part of
[level-editor.md](level-editor.md)). The look depends only on the car, never on what is being
delivered or how heavy it is.

## Authoring: the cargo lab

`tools/open_cargo_lab.sh [car_id]` builds the labs' WASM, imports `build/neutral/car.tscn.tapn` if it is
missing, serves the repo and opens `tools/cargo_lab.html`. The page is only picking, editing and saving; the
roster (`config::Catalogue`), the car body (`render::car::from_scene`, so wheels and wing are left off), the
rules below (`crates/render/src/cargo/layout.rs`: `first_guess`, `settle`, `drape`) and the box and strap
meshes (`render::cargo::part_from`) are Rust, exposed by `crates/labs/src/cargo.rs`. `?car=all` visits every
car once so each gets a first-guess layout.

- **First guess** (`first_guess`): Roof, Back (rear deck) or Bed (a pickup's floor between its
  rails, found by ray-casting the body; the default for `BED_CARS`, the Acty and F-150). 2–5
  boxes by the patch's area (or the Boxes field), with two straps across them.
- **Boxes** are `{x, z, w, h, d, yaw, lift, shade}`; their height is not authored: each rests on
  the highest point under its footprint, the body or a box listed before it (`settle`),
  plus `lift`.
- **Straps** are `{z, yaw, span, width}`: a vertical slice through (0, z) at a heading, always centred on the car's middle line,
  pulled taut `span` either side over whatever lies under it: it bridges gaps and dips and only
  touches the outermost edges, never bending inward (`drape`, an upper convex hull). Moving a strap re-drapes it.
- Drag an item to slide it over the car; arrows / Q E / PgUp PgDn nudge it (help in the panel).
- **Save** writes `models/car_cargo.json` via the browser's file picker (Download as a fallback);
  unsaved edits survive reloads in localStorage until saved or reverted.

## In the game

The file stores the lab's knobs plus what the game draws: each box's resting `y` and each
strap's draped `points`, `side` axis and `color`. `CarCargo.build(car_id)` turns one car's entry
into a single vertex-coloured mesh with the car-body shader (lit through
`GameConfig.apply_car_light`); a car with no entry carries nothing. `LevelView._add_effects`
parents it to the car and `_process` shows it only while cargo is aboard. It has no collider
and adds no mass (the cargo's `kg` does that, separately). `models/car_cargo.json` is in every
export preset's `include_filter`.

## In the Rust game

`crates/render/src/cargo.rs` (`part`, `part_from`) builds the same mesh from `models/car_cargo.json` (embedded with `include_str!`) as one vertex-coloured `CarPart`. `Car::set_cargo` (`crates/render/src/car.rs`) uploads it as its own small buffer, drawn with the car pipeline and its white texture: one extra draw call, no shadow caster, only while `Car::cargo_visible`. `game::car_visual::cargo_aboard` (`Game::cargo_aboard`) is true while the active delivery has `cargo_hp`; `viewer.rs` `World::set_lamps` follows the game's car id to set the boxes and sets `cargo_visible` each frame. Tests: `render::cargo` unit tests and `car_visual` `cargo_shows_only_while_a_picked_up_delivery_is_active`. The delivery's `kg` is shared over the boxes by volume and added to the Jolt body as point masses where they sit (`car_visual::cargo_spots`, `Car::set_load`, shim `body_set_load`), moving the mass, centre of mass and inertia; the springs stay those of the empty car, so it sags at the loaded end. A car with no layout carries it at its own centre of mass. `set_load` also runs when fitted parts change `vehicle.mass`, which the body otherwise wouldn't follow (`Car::needs_weighing`). Test: `car_behaviour.rs` `cargo_weighs_the_car_down_where_it_sits_and_comes_off_again`.
