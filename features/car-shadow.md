# Car Shadow

**Source:** `crates/render/src/car.rs` (`Shadow::drape`, drawn by `CarRenderer` with `shaders/car_shadow.wgsl`);
fed each frame from `crates/app/src/viewer.rs` (the `Shadow::drape` call with `car_shadow_soft_m`, `car_shadow_alpha` and `car_shadow_fade_height_m` from `game.toml`).

**Tests:** `crates/render/tests/renderer.rs` (`the_draped_shadow_darkens_the_ground_under_the_car_and_not_beyond_it`),
the `drape` unit tests in `crates/render/src/car.rs`.

The renderer runs no real shadows for the car (see [rendering.md](rendering.md)), so the player's car gets a fake
one: a soft-edged rectangle the size of the car's body (a rounded-box distance blurred by the soft width either side
of the outline) on the ground under it.

- It is a grid draped over the drawn ground (`viewer.rs` `drawn_height`), so it follows bumps instead of lying on
  one tilted quad, and turns with the car's heading.
- Its outline is the car's body footprint, scaled along the car's own axes, so it matches the body's width, length
  and heading; a car change resizes it.
- It darkens to the alpha and fades linearly with the car's height above the ground, vanishing at the fade height,
  so jumps read as airtime.
- `config/game.toml` still has `car_shadow_alpha`, `car_shadow_soft_m` and `car_shadow_fade_height_m`, but the
  viewer uses its own constants; wire them through if the shadow needs tuning.
