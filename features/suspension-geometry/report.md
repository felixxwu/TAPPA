# Suspension geometry: screenshots and edge cases

Pictures taken 2026-12-10, when the geometry was first added; see [../suspension-geometry.md](../suspension-geometry.md) for how it works now.
Every picture is the **front-left wheel** (or the front-right where a label says so), drawn by the game's own wheel-pose code. Each row has three views: **front** (camera ahead of the car looking back, so camber shows as a tilt of the tyre's end-on silhouette),
**side** (from outboard), and **front-outboard** (45°, where toe, steer angle and camber all show).

**The numbers on the sheets are out of date.** The car is the viewer's default (`beast`), then on placeholder numbers shared by every car: front caster 5°, kingpin 8°, scrub radius 30 mm, mechanical trail 25 mm, static camber -1.2°, camber gain -14°/m, caster gain +6°/m, no toe or bump steer, and no camber effect in the tyre.
Since then each car has its own numbers and mounting points, the tyre's camber coefficients are on, and the ray-cast hub height was fixed (the tyres in these pictures sit about 90 mm into the ground). The pictures still show what each angle looks like.
"Exaggerated" rows use `--rig-geometry` overrides in the test rig only; no car has those values.

## 1. Travel sweep

![travel sweep](01-travel-sweep.jpg)

The wheel moves in its arch from 200 mm below ride height to 250 mm above it. Camber follows the gain curve (the numbers in the stat lines of the scene sheets: +1.9° fully drooped, -1.2° at ride height, about -5° near full bump).

## 2. Steering

![steering at ride height](02-steering-at-ride-height.jpg)
![steering at full bump](03-steering-at-full-bump.jpg)

The wheel turns about its own axis, and the hub swings by scrub and trail as it does (visual only). The inside wheel of a left turn (+25°) and the outside wheel of a right turn (-25°) both read correctly. Steering with the suspension compressed (second sheet) keeps the same pivot.

## 3. Toe, bump steer and camber (exaggerated)

![toe](04-toe-demo.jpg)
![bump steer](05-bump-steer-demo.jpg)
![camber](06-camber-demo.jpg)

Toe-in of 3° is visible but subtle; bump steer turns the wheel as it moves through its travel; -8° static camber with -30°/m gain is unmistakable.

## 4. Real situations (the real physics, scripted inputs)

| Sheet | Situation | What the stat lines on the sheet say |
|---|---|---|
| ![](07-scene-rest-and-air.jpg) | At rest, airborne, upside down | At rest every wheel reads 0 mm from ride height and -1.21° camber (authored -1.2°). Airborne and upside down the springs droop fully (-223 mm), camber reads +1.9° and trail drops to 16.6 mm (less caster gain), rack torque 0. |
| ![](08-scene-braking.jpg) | Braking from 175 km/h | All four wheels read below ride height: the car is going over a crest at that spot in the replay, not a suspension fault. |
| ![](09-scene-cornering.jpg) | Cornering left at about 80 km/h | Outside wheel (FR) is compressed 177 mm and leans to -4.6°; inside (FL) is extended, with camber near zero (0.15°); rack torque about -536 N m (the tyres trying to straighten the wheel). |
| ![](10-scene-handbrake-slide.jpg) | Handbrake slide | Same pattern with the rear unloaded (rear-left -106 mm). |
| ![](11-scene-landing.jpg) | Landing from 2.5 m | Peak compression 297 mm, camber about -5°, trail grows to 36 mm. |

## Edge cases

### Seen in the renders
- **Fully drooped wheels (airborne, upside down):** poses stay finite and sensible. Camber goes positive (top out) because the gain curve is negative per metre of bump.
- **Peak bump on landing:** the tyre stays inside the arch and the camber change is smooth. The hidden-bump clamp (`hidden_bump_travel`) still decides what is drawn above the mount.
- **Outside wheel under cornering load:** more negative camber than the inside wheel, as intended; both left and right lean top-in when bumped. The drawn direction is also pinned by tests (`car_visual::negative_camber_tips_the_top_of_either_wheel_towards_the_car_and_positive_away`, `render::car::wheel_matrix_lean_tips_the_top_the_way_lean_says_and_leaves_the_hub_alone`), not just by eye.
- **Steering 25° either way, also compressed:** no visual pop or mesh flip.

### Handled in code, covered by tests
- **Neutral geometry is bit-for-bit the old behaviour** (`a_neutral_axle_is_exactly_the_rack_angle`, `geometry_numbers_do_not_move_the_car_when_every_axle_is_neutral`).
- **Mirrored sides:** toe and camber mirror between left and right; caster-induced camber goes opposite ways on the inside and outside wheel.
- **Static values hold at ride height whatever the gain** (`authored_static_camber_holds_at_the_cars_own_ride_height_whatever_the_gain`).
- **Car on its roof or side, ground normal pointing "down" in the car's frame:** the lean off the ground is bounded to ±0.6 rad (`the_lean_off_the_ground_is_bounded_…`). Without the bound, `tire_camber_grip_loss` could take all of a tyre's grip.
- **Camber grip loss:** only applies when the tyre coefficient is set; with it unset camber alone leaves grip unchanged.
- **Pneumatic trail:** adds to the aligning pull while the tyre is below its limit and fades to nothing at it.
- **Airborne wheels:** no contact, so no lean and no camber effect on the tyre.

### Known limits
- **The hub offset from scrub and trail is visual only.** The ray cast still starts from the old hardpoint, so the tyre's contact patch does not move.
- **No jacking.** Steering about an inclined axis would lift the car a little; it isn't modelled.
- **Caster-induced camber is linear in the rack angle** (`-side × rack × sin(caster)`), exact only for small angles.
- **No test tilts the ground under a whole car.** Camber thrust is tested on the tyre alone (`a_leaning_tyre_pushes_the_way_it_leans_and_loses_grip` in `crates/engine_sim/tests/drivetrain.rs`).
- **Only the player's car uses the geometry for drawing.** Other players' wheels lean only where a crash bent their mounts, and don't show camber.
- **Rack torque is not drawn in the H overlay.** It is `Car::rack`, printed in the `STAT` lines and in the `rack_nm` field of the play log.

## Reproducing

With the game's data in place (`build/neutral`, the level bake and `camera_path.tapn`; see [../asset-importer.md](../asset-importer.md) and `tools/fetch_bakes.sh`):

```
cargo build --release -p app --bin viewer
./target/release/viewer --game-shot=0 --size=480x360 --out=out --wheel-rig="-200,-100,0,100,250;0,25,-25"
./target/release/viewer --game-shot=0 --size=640x480 --out=out --wheel-scene=corner
```

All options, and rendering without a GPU: [../debug-tools.md](../debug-tools.md) › *Wheel close-ups*.
