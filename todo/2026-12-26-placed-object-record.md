# One record for each placed object

**Status:** 2026-12-26. Updated 2026-12-27: bushes are done (section 3). Trees and buildings wait until something touches them (section 4). Log piles (`44ad738`) are the model to copy.

**Depends on:** nothing.

## 1. Why

When drawing, physics and the editor each work out where an object stands and how big it is, the copies drift apart and the car hits something other than what is on screen. Fixed one at a time so far: bushes (`2306b76` size, `78a16fa` foot height) and log piles (`44ad738`). The same kind of drift, outside placed objects: `8f39885` (HUD test pictures), `67749f1` (racing line lab), `c99e06c` (top speed in the parts table).

## 2. The rule

Work out an object's final position, size, foot height and rotation once, in one plain struct. Everything else reads the struct and never the recipe or the level's raw row.

`props::LogPile` (`crates/props/src/log_pile.rs`) does this: `beside_road` builds it, and `mesh`, `physics::statics::log_pile` and `labs::ground` read it. A test checks that the solid box fits the drawn logs.

## 3. Bushes: done

`props::Bush` (`crates/props/src/bush.rs`) holds the foot, height, radius, yaw and scale. It is in `crates/props`, next to `LogPile`, because `physics` already depends on that crate and not on `terrain`. `terrain::placement::placements` draws from it, `terrain::cover::tile_bushes` hands it to `physics::bushes::Bushes::stream`, and saplings use it too. Test: `every_bush_is_drawn_over_exactly_the_space_the_car_meets`.

## 4. Others, as they come up

Convert an object when a bug or a feature touches it, not all at once. Each needs its own check that the drawn and the hit shape agree.

Trees and buildings were measured on Hafren Forest on 2026-12-27, drawn shape against solid shape 0.4 to 1.2 m above the ground. Positions, angles and heights agree everywhere. These differed:

- **Tree trunks** (done): each solid trunk is half its drawn width (`static_world::trunk_widths`), at least 0.2 m.
- **Shop yard fences** (done): the generator returns them as `Shop::fence`, and all six shops have a solid one with an open gateway.
- **Open-sided buildings** (done): Dutch barns, machine sheds, hay barns and the lean-to at Tor Du Car Sales are solid only at walls, posts and roof (`open_solids`, `Shop::solids`).
- **Small farm things** (done): the silo, haystack, stepped hay bales, tractor, chicken coop and pig sty have their own solid boxes (`farms::open_solids`), so their empty corners and the sty's yard are open.

Closed buildings (houses, garages, huts, cowsheds, stables, closed barns) match to within a few centimetres on nearly every wall.

## 5. Docs

`features/renderer.md`, `features/damage.md`, and the `terrain` and `physics` code notes.
