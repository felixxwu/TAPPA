# One record for each placed object

**Status:** 2026-12-26. Not started. Log piles already work this way (`44ad738`) and are the model to copy.

**Depends on:** nothing.

## 1. Why

When drawing, physics and the editor each work out where an object stands and how big it is, the copies drift apart and the car hits something other than what is on screen. Fixed one at a time so far: bushes (`2306b76` size, `78a16fa` foot height) and log piles (`44ad738`). The same kind of drift, outside placed objects: `8f39885` (HUD test pictures), `67749f1` (racing line lab), `c99e06c` (top speed in the parts table).

## 2. The rule

Work out an object's final position, size, foot height and rotation once, in one plain struct. Everything else reads the struct and never the recipe or the level's raw row.

`props::LogPile` (`crates/props/src/log_pile.rs`) does this: `beside_road` builds it, and `mesh`, `physics::statics::log_pile` and `labs::ground` read it. A test checks that the solid box fits the drawn logs.

## 3. Bushes (first)

Today both sides start from `cover::tile_patches`, but then finish the sum separately: `placement::placements` turns a `Tuft` into a drawing matrix, and `cover::bush_spots` turns it into the `[x, top, z, radius]` the car hits.

1. Add a placed bush in `crates/terrain`: position, foot, height, radius, yaw. Built in one function from the patch and the ground height.
2. `placements` builds its rows from it, and `bush_spots` returns it instead of `[f32; 4]`. `physics::bushes::Bushes::stream` takes its numbers from it.
3. Test, on a slope and with scales at both ends of the range: the drawn mesh's bounds under its row matrix match the shape the car meets.

## 4. Others, as they come up

Convert an object when a bug or a feature touches it, not all at once. Each needs its own check that the drawn and the hit shape agree.

- **Trees:** the drawn and the solid tree both read the bake's rows (`physics::static_world::Trees`). The trunk's hitbox comes from `TreeParams` instead of the drawn trunk. That may be on purpose, so ask before changing it.
- **Buildings and shops:** `game::world` passes each footprint and top to `physics::statics::building`, while the drawn mesh comes from the bake.

## 5. Docs

`features/renderer.md`, `features/damage.md`, and the `terrain` and `physics` code notes.
