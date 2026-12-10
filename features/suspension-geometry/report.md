# Suspension geometry: screenshots and edge cases

Written 2026-12-10, alongside the implementation (see [../suspension-geometry.md](../suspension-geometry.md) for where it lives).
Every picture is the **front-left wheel** (or the front-right where a label says so), drawn by the game's own wheel-pose code and rendered with `viewer --wheel-rig` / `--wheel-scene`
(software Vulkan, so the lighting is flat). Each row has three views: **front** (camera ahead of the car looking back, so camber shows as a tilt of the tyre's end-on silhouette),
**side** (from outboard), and **front-outboard** (45°, where toe, steer angle and camber all show).

The car is the viewer's default car (a 1970s sedan). All ten catalogue cars were given the same plausible rally-style numbers, which are **handling-neutral**:
front caster 5°, kingpin 8°, scrub radius 30 mm, mechanical trail 25 mm, static camber -1.2°, camber gain -14°/m, caster gain +6°/m; rear static camber -1.0°, camber gain -10°/m.
Toe and bump steer are 0 on every shipped car, and the tyre's camber coefficients are 0 in `config/game.toml`, so **nothing about how the cars drive changed**. Those numbers are placeholders for you to tune.
"Exaggerated" rows below use `--rig-geometry` overrides in the test rig only; no car has those values.

## 1. Travel sweep

![travel sweep](01-travel-sweep.jpg)

The wheel moves in its arch from 200 mm below ride height to 250 mm above it. Camber follows the gain curve (the numbers in the stat lines of the scene sheets: +1.9° fully drooped, -1.2° at ride height, about -5° near full bump).

## 2. Steering

![steering at ride height](02-steering-at-ride-height.jpg)
![steering at full bump](03-steering-at-full-bump.jpg)

The wheel turns about its own axis, and the hub swings by scrub and trail as it does (visual only). The inside wheel of a left turn (+25°) and the outside wheel of a right turn (-25°) both read correctly. Steering with the suspension compressed (second sheet) keeps the same pivot.

## 3. Things the shipped cars deliberately don't use yet (exaggerated)

![toe](04-toe-demo.jpg)
![bump steer](05-bump-steer-demo.jpg)
![camber](06-camber-demo.jpg)

Toe-in of 3° is visible but subtle; bump steer turns the wheel as it moves through its travel; -8° static camber with -30°/m gain is unmistakable.

## 4. Real situations (the real physics, scripted inputs)

| Sheet | Situation | What the stat lines say |
|---|---|---|
| ![](07-scene-rest-and-air.jpg) | At rest, airborne, upside down | At rest every wheel reads 0 mm from ride height and -1.21° camber (authored -1.2°). Airborne and upside down the springs droop fully (-223 mm), camber reads +1.9° and trail drops to 16.6 mm (less caster gain), rack torque 0. |
| ![](08-scene-braking.jpg) | Braking from 175 km/h | See "not explained" below. |
| ![](09-scene-cornering.jpg) | Cornering left at about 80 km/h | Outside wheel (FR) is compressed 177 mm and leans to -4.6°; inside (FL) is extended to 0.15°, camber near zero, rack torque about -536 N m (the tyres trying to straighten the wheel). |
| ![](10-scene-handbrake-slide.jpg) | Handbrake slide | Same pattern with the rear unloaded (rear-left -106 mm). |
| ![](11-scene-landing.jpg) | Landing from 2.5 m | Peak compression 297 mm, camber about -5°, trail grows to 36 mm. |

## Edge cases

### Seen in the renders
- **Fully drooped wheels (airborne, upside down):** poses stay finite and sensible. Camber goes positive (top out) because the gain curve is negative per metre of bump.
- **Peak bump on landing:** the tyre stays inside the arch and the camber change is smooth. The hidden-bump clamp (`hidden_bump_travel`) still decides what is drawn above the mount.
- **Outside wheel under cornering load:** more negative camber than the inside wheel, as intended; both left and right lean top-in when bumped. The drawn direction is also pinned by tests (`car_visual::negative_camber_tips_the_top_of_either_wheel_towards_the_car_and_positive_away`, `render::car::wheel_matrix_lean_tips_the_top_the_way_lean_says_and_leaves_the_hub_alone`), not just by eye.
- **Steering at the lock limits (±25°) and compressed:** no visual pop or mesh flip.

### Handled in code, covered by tests
- **Neutral geometry is bit-for-bit the old behaviour** (`a_neutral_axle_is_exactly_the_rack_angle`; every cars-without-geometry test in `car_behaviour` still passes).
- **Mirrored sides:** toe and camber mirror between left and right; caster-induced camber goes opposite ways on the inside and outside wheel.
- **Static values hold at ride height whatever the gain** (`authored_static_camber_holds_at_the_cars_own_ride_height_whatever_the_gain`).
- **Car on its roof or side, ground normal pointing "down" in the car's frame:** the lean off the ground is bounded to ±0.6 rad (`the_lean_off_the_ground_is_bounded_…`). This one was found while reviewing the code, before any screenshots: without the bound, a non-zero `tire_camber_grip_loss` could have taken all of a tyre's grip.
- **Camber grip loss:** only applies when the tyre coefficient is set; with it unset camber alone leaves grip unchanged.
- **Pneumatic trail:** adds to the aligning pull while the tyre is below its limit and fades to nothing at it.
- **Airborne wheels:** no contact, so no lean and no camber effect on the tyre.

### Known limits and things I have not verified
- **Braking dive reads oddly. Not explained.** After 25 ticks of full braking from 175 km/h all four wheels read *below* ride height (front -22/-20 mm, rear -80/-80 mm), where I expected the front to compress. The front-rear difference (58 mm, nose lower than before) is the dive, but the whole car is also lifted. I haven't isolated why (road crest, aero load dropping with speed, or something in the existing suspension). This is the existing physics, not the geometry, but you may want to look at it.
- **The hub offset from scrub and trail is visual only.** The ray cast still starts from the old hardpoint, so the tyre's contact patch does not move.
- **No jacking.** Steering about an inclined axis would lift the car a little; it isn't modelled.
- **Caster-induced camber is linear in the rack angle** (`-side × rack × sin(caster)`), exact only for small angles. At hairpin locks (we saw 54° to 69° in the replay) it is an approximation.
- **Camber thrust has only a sign unit test** (`ground_camber`) and is off by default; there is no integration test that a leaning tyre pushes a car sideways, because the test world has no tilted ground.
- **Only the player's car uses the geometry for drawing.** Yard cars, ghosts and remote players are built with `lean: 0.0`, so they don't show camber.
- **All ten cars have identical placeholder numbers.** A car with a very different layout (live axle, long-travel truck) would want its own.
- **Rack torque has no on-screen readout yet.** It is `Car::rack`, tested, and printed in the `STAT` lines, but not drawn in the H overlay.
- **At rest the front wheels read -0.2° of rack with no input.** I saw this in every scene; I did not check whether it predates this work.
- **The viewer's cornering and slide shots look at the road from a low camera;** the terrain under the wheel looks patchy in two shots (the renderer's near-ground detail, not the wheel).
- **Only the viewer's default car was photographed.**

## Reproducing

```
mkdir -p build/parity && cp web/game/data/car_setup.json build/parity/       # for the parity tests
cargo build --release -p app --bin viewer
# GPU-less container: apt-get install mesa-vulkan-drivers, then
export XDG_RUNTIME_DIR=/tmp/xdg VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json
./target/release/viewer --game-shot=0 --car-setup=web/game/data/car_setup.json --size=480x360 --out=out \
    --wheel-rig="-200,-100,0,100,250;0,25,-25"
./target/release/viewer --game-shot=0 --car-setup=web/game/data/car_setup.json --size=640x480 --out=out --wheel-scene=corner
```

The data the viewer needs (`build/neutral`, the level bake, `camera_path.tapn`) comes from `cargo run --release -p import --bin import -- --out build/neutral` and the `bakes` release (`tools/fetch_bakes.sh`; its `gh release` calls are blocked in Claude sessions, so use `gh api repos/.../releases/assets/<id>`).
