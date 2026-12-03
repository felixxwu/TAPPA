# Farm story mode: grow crops, drive everything

**Status:** brainstorm draft 2026-12-01, started: the starting farm is chosen (farm 2, "Hafod Wen" in `farmSites`), new players spawn there in the acty and the old new-player tutorial is gone (2026-12-03). **Target: the Rust game** (`crates/game`, `crates/render`), not Godot. Open questions at the bottom need the user's call
before any code.

**Pitch:** a Stardew-style farming loop where every verb is a drive. You start with a small plot,
drive to a supplier to buy seed, plant, wait for it to grow, then drive the harvest to buyers. Money
buys more fields, buildings, machines, and eventually more farms at fixed sites around Hafren. Every
purchase and every crop stage shows up as 3D on the farm itself.

## What already exists (build on it, don't duplicate)

- **Deliveries** — `LevelView.delivery` ({from, to, cargo, pay}), authored per teleport point as
  `"deliveries": [{"to", "cargo", "kg", "pay"}]` in `tools/levels/hafren_5km.json`; pay per km
  (`GameConfig.level_delivery_pay_per_km`), cargo HP that drops with car damage (`_on_car_damaged`),
  cargo kg added to car mass, sat nav / route / turn arrow / nav beam. See `features/level-editor.md`
  (deliveries) and `features/car-cargo.md` (boxes on the car).
- **Money** — device setting `level_money` (`LevelView.money`), start money
  `GameConfig.level_start_money`.
- **Shops** — level `"shops"` list, `open_store`, `_confirm_spend`, purple shop beacons.
- **Buildings** — `tools/buildings.js` generator (cottage, hut, garage, Dutch barn…), baked by
  `tools/bake_buildings.js` into `.buildings.bin`, drawn merged by `LevelBuildings` in one draw call.
  `pack_level.js` already levels pads and clears trees under buildings. The 30 delivery-career
  buildings beside teleport points include farms.
- **Economy tuning harness** — `tools/career_sim.gd` plays whole careers headless; extend it to the
  farm loop rather than balancing by hand.

## Core loop

1. At your farm: open the sky view, pick a tilled square, choose a crop you hold seed for → planted.
2. Crops grow on a clock (see Q2). Each crop has N visual stages.
3. Harvest: select a ripe square in the sky view → crates go to the barn or into the car as cargo.
4. Sell run: a buyer point wants crop X; drive it there. Existing cargo-HP rule means rough
   driving bruises the produce → lower pay. This is the "driving matters" hook.
5. Buy run: drive to the supplier, buy seed → seed is cargo you carry home (Q3).
6. Spend: more fields, a barn (storage), a greenhouse (off-season), a trailer (more cargo per run),
   then a second farm.

## Farm UI: sky view over a tile grid (decided 2026-12-01)

The farm is a grid of large square tiles (Stardew-like, simplified; roughly 10 m each, 5×5 to
start). You don't drive on tiles to work them and there is no card-carousel menu:

- **Enter**: stop at the farm and press the service prompt (the existing teleport-point/shop prompt);
  the camera rises to a straight-down sky view of the farm, like the shop orbit camera hands back
  afterwards (`_start_orbit` / `close_service_state` pattern in the Godot game).
- **Select a square**: click / tap it, or arrows / d-pad move a highlight and A / Enter selects;
  B / Esc returns to the car. Keyboard + gamepad nav is required (CLAUDE.md menus rule), with a nav test.
- **Square card**: a small black panel beside the selected square (UITheme look, 18/36 px text)
  whose actions depend on its state:
  - rough ground (rocks, stumps): "Clear $N" — buying land is clearing squares; price rises as you grow;
  - tilled, empty: "Plant <crop> ×<seed held> · <days>" per seed type, greyed with no seed;
  - growing: crop, stage, time to ripe;
  - ripe: crates, time until it rots, "Harvest to barn" / "Harvest into car".
- **Start**: day 1 has exactly one tilled square (the home plot); everything else is rough ground.
- Small corner panels: farm name, money, day; control hints.
- Everything shown is the real 3D farm seen from above (crops, rocks, barn), so the sky view also
  exercises the farm renderer. Mockups: `farm_tiles.html` (views 4 and 5) were shown in chat, not committed.

## Data model (sketch)

One save block, `level_farms` (device setting, next to `level_money`, erased by `forget_progress`):

```
{ "<farm_id>": {
    "owned": true,
    "buildings": ["barn", "silo"],          # ids from a FARM_BUILDINGS table
    "tiles": { "<col>,<row>": { "crop": "wheat", "planted_at": <game time> } | "tilled" }, # absent = rough
    "storage": { "wheat": 12 } } }
```

Static, authored data:
- **Farm sites** in the level JSON: `"farms": [{"id", "name", "x", "z", "yaw", "price",
  "grid": {"x", "z", "yaw", "cols", "rows", "tile_m"}, "building_slots": [{x, z, yaw, kinds}]}]` — edited in the level
  editor lab like shops. Fixed slots keep the farm renderer deterministic and the bake simple.
- **`CropLibrary`** table: id, seed price, grow time, stages, yield, sell price, kg per crate,
  season. A tunable table like `CarLibrary` — tests must not pin its values (CLAUDE.md testing rules).
- **Buyers / supplier**: reuse teleport points + a `"wants": ["wheat", ...]` field rather than a
  new point type.

## Farm renderer (the big piece)

Goal: anything the player owns or grows is visible, at web draw-call cost close to today's.

- **Fields / crops**: one `MultiMesh` per crop *stage mesh* shared across ALL farms (CLAUDE.md
  "Draw calls"). Plants are instances scattered on a grid over the field polygon, each seated on the
  terrain height (follows the ground — no flattening needed for mild slopes). A stage change only
  rewrites instance transforms/custom data, no new nodes. Rows oriented along the field's long axis.
  Far crops: `visibility_range_end` + a cheap tinted ground decal / vertex-coloured field patch that
  reads as "green / golden / ploughed" from distance.
- **Soil**: ploughed/planted fields change ground colour. Options: paint into the ground-cover mask
  at runtime, or a single flat overlay mesh per field following terrain. (Q5)
- **Buildings**: generated by `tools/buildings.js` (add farm types: silo, greenhouse, polytunnel,
  chicken shed, farmhouse upgrades) and baked like shops. Because ownership changes at runtime, each
  farm's buildings are baked as their own single-surface mesh per slot-option and shown/hidden
  (the shop pattern in CLAUDE.md "Procedurally generated models"). A `tools/farm_lab.html` previews a
  whole farm from a save-block JSON so look can be iterated in the browser.
- **Machines / props**: tractor, trailer, crates, hay bales — static props merged per farm;
  any that repeat (bales, crates in storage) as a shared MultiMesh whose count follows `storage`.
- Budget check: benchmark (`features/benchmark.md`) with every farm maxed out; `draw_breakdown`
  should show farms as a handful of draw calls each.

## Farm sites and terrain

Farms only at authored sites. Pick them with a script like the teleport/log-pile pickers: sample
LiDAR slope over a candidate footprint, keep sites under a max mean slope (say ~8°) and max local
slope (~15°), near a road, away from shops. `pack_level.js` already flattens building pads; extend it
to *gently* grade field polygons (cap slope, don't flatten) and clear trees/cover off them. Crops then
just follow the graded terrain. Steep land is simply never offered as a field.

## First step (recommended): one living field

A single tilled square (the home plot) on one farm's tile grid whose crop is planted, grows through its stages on a clock,
and is drawn on the real terrain, with the state saved. No economy, no buildings yet. It is the
thing every later piece hangs off (selling needs a harvest, buildings and farms need the renderer
and the save block), and it tests the riskiest unknowns first: instanced crops following the ground,
draw-call cost on web, and how growth time feels while driving.

Touches: farm/field data in the level JSON (`crates/assets/src/level_json.rs`), a crop-state system
beside `crates/game/src/world_systems/deliveries.rs`, save in `crates/game/src/save.rs`, instanced
drawing alongside `crates/render/src/props.rs` / `batches.rs`.

## Later phases

1. **One farm, one crop, loop works** — farm site + 1 field, wheat, plant/grow/harvest/sell using
   existing delivery + cargo code. Crop drawn with placeholder MultiMesh stages. Save block.
2. **CropLibrary + supplier/buyer runs** — several crops, seed as cargo, buyer `wants`, bruising.
   Extend `career_sim.gd` for balance.
3. **Farm renderer proper** — soil overlay, staged crop meshes from a lab, LOD/far patch, benchmark.
4. **Buildings & upgrades** — farm building types in `buildings.js`, slots, `farm_lab.html`,
   (generator done 2026-12-02: `crates/models/src/farms.rs` + the building lab's "Whole farmstead" mode instead of a separate
   `farm_lab.html`; still to do: bake per farm/slot, build `Layout` from the level's `farms` + save block, show/hide per ownership)
   storage/trailer/greenhouse effects.
5. **Multiple farms** — site picker, buying farms, farm list in map/pause menu (keyboard+gamepad nav,
   `MenuNav.attach`, nav test).
6. **Story** — NPC dialogue (`features/npc-dialogue.md`) for the arrival, goals, unlocks.

Each phase: features/ doc (`features/farming.md`), tests per CLAUDE.md (logic like "a planted field
ripens after its grow time", "harvesting clears the field and adds cargo" — not crop values).

## Dependencies

- Built in the Rust game only (`todo/2026-11-27-rust-native-migration.md`); the Godot game gets none of it.

## Open questions

2. **Time**: real-time growth (minutes), in-game day clock with sleep, or "grows over N deliveries"?
   Stardew uses days; a driving game may prefer real minutes so you can do runs while it grows.
3. **Seed as cargo?** Must you physically carry seed home (more driving, risk), or is buying instant?
4. **Replace or sit beside** the current delivery career? Story mode as a separate save/mode from the
   title screen, or the same world where farming is an extra income stream?
5. **Soil look**: runtime-painted ground mask vs overlay mesh per field.
6. **Seasons / weather**: does `LevelWeather` affect growth (rain waters crops)? Snow region = no farms?
7. ~~Farm tasks beyond driving~~ — decided: farm work happens in the sky view, not by driving on tiles.
8. **How many farm sites** and roughly where — let the slope picker propose, user chooses?
