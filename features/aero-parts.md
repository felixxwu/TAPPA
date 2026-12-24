# Aero parts (spoilers & splitters)

The rear wing and front splitter a car shows when it wears an aero kit are the
**visual** half of the `aero` part (`config/catalogue/parts.json`, id `aero`: downforce
and extra drag). The geometry is generated, not authored: see
[aero-lab.md](aero-lab.md) for how a kit is designed and built.

## When a car wears its kit

- `game::fitting::drawn_car` (`crates/game/src/fitting.rs`) picks the model the player's
  car is drawn with: `model_key(id, true)` (`"<id>+aero"`) when the bought `aero` part is
  fitted or a `downforce` upgrade above level 1 is, otherwise the plain id.
- The car picker and garage cards use `garage_model` (`crates/game/src/world_systems/run/garage.rs`),
  which shows the kit when the `aero` part is fitted. Opponents and other cards stay stock.
- `app::viewer::load::load_car` (`crates/app/src/viewer/load.rs`) splits `+aero` off the key and
  `fit_aero` adds the kit built by `models::aero::build` for that car's body as one more
  untextured, vertex-coloured `CarPart` (one extra draw call).

## Authored `_aero` meshes

`render::car::from_scene` (`crates/render/src/car.rs`) skips any glb node whose name
contains `_aero`, so a wing modelled into a car's `.glb` is never drawn. No shipped car
glb has one; the generated kit replaces them.

## Tests

- `crates/game/tests/run.rs` → `the_aero_kit_shows_on_a_car_that_has_an_aero_upgrade_and_never_on_an_opponent`
- `crates/app/src/viewer/load.rs` → `a_car_wearing_its_aero_kit_has_one_more_part`
- `crates/game/tests/run.rs` checks the `aero` part raises `drag_coefficient`.
