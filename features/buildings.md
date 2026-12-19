# Buildings (Building Lab)

The generator lives in `crates/models/src/buildings.rs` (`build(type, seed, Size{l,w,h})`, `paint_atlas`; labs reach it as `LABS.build_building` / `LABS.atlas_pixels`), shared by
`tools/building_lab.html` (the preview page) and the level editor lab. `tools/building_lab.html` is a standalone browser page (open the file directly, three.js from CDN, like the
tree lab) that generates Hafren-Forest-style buildings from a type + seed: stone cottage, rendered cottage,
stone terrace, timber hut (toilet block, optional solar panel), stone garage (timber gable, roller door) and
Dutch barn (curved rusty tin roof, open front on posts). `?type=<name>` / `?lineup=1` / `?farm=1` preselect.

**Farms.** `crates/models/src/farms.rs` generates farmsteads as level scenery (the farm story mode is gone), buildings only (farmland is the game's job, not the lab's).
`BUILDINGS` lists the types (farmhouse, barn, cowshed, stable, hay barn, machine shed, silo, granary, greenhouse, polytunnel, shed, chicken coop, pig sty) and props (haystack, hay bales, trough, tractor, trailer), sized by `footprint`.
`layout(seed)` makes a central courtyard (`STYLES`: Round, Oval, Long, Blobby, a star-shaped polygon round the origin), a road leaving it at a random bearing with a bend or two (`road`, `ROAD_W`), and buildings set round the courtyard's edge with their fronts facing in (a building's front faces `(sin yaw, cos yaw)`): the farmhouse opposite the road, the barn and a stock building at its sides, then extra buildings, then props (haystack, bales, trough, tractor, trailer) inside the courtyard. Everything is kept apart, and off the road, by a rotated-rectangle `overlap` test.
The ground reuses the game's gravel (`terrain.wgsl` `gravel`, [level-editor.md](level-editor.md) "Gravel patches" and "Gravel road"): the courtyard is an even pad with moss towards its ragged edge, the road is the dirt track with two wheel ruts, a crown and mossy verges, drawn as flat cells with the shader's colours in vertex colours (`gravel_colour`, on the atlas's plain white cell via `Builder::flat`), since the farm mesh has no terrain shader.
`build(&layout, seed, detail)` merges the ground and every slot into ONE mesh on the shared atlas, colour in vertex colours (`Builder::tint`). `detail` 0..=2 are the LODs (`LOD_ERRORS_M`: 1 drops small parts, 2 drops legs, wheels, posts, chimneys and bale detail; the gravel cells get coarser). `build_building(kind, seed, detail)` builds one alone.
The building lab's "Whole farmstead" mode (`LABS.build_farm`, `LABS.farm_layout`, `LABS.build_farm_building`) previews it; farm types also join the single-building list. Not yet baked or drawn in the game: a level's `farms` entries will build their `Layout` and call `build`.

Cheap to render by construction: every building is ONE mesh with ONE material and ~100–300 flat triangles.
Walls are plain quads/gable pentagons; doors and windows are cut-out decal quads 2 cm proud of the wall
(alpha-scissor, no holes in the walls).

Textures come from one procedurally painted atlas (`paint_atlas`), shared by all buildings, shops and start lines: 1024 x 4096 at
32 px per metre. The left 512 px hold a stack of 16 strips (`STRIPS`: stone, render, clad, darkwood, slate, rust, bluetin,
detail, chain, soil, wheat, maize, potatoes, cabbages, sunflowers, rape); the right 512 px hold the sponsor adverts, packed
down from the top (`crates/models/src/adverts.rs`, see [start-lab.md](start-lab.md)). UVs are fractions of the full width,
so the strips' texels are unchanged by the adverts.
Each strip is 16 m wide and wraps in U so walls tile along their length; it is 8 m tall and never wraps in V,
so no single face may be taller than 8 m (`Mesh.poly` maps V from the face's lowest point). The detail strip
holds the cut-outs, located by pixel rects in `DETAIL`.

"Download .glb" exports the current building(s) with the atlas embedded; "Download atlas PNG" exports the
atlas alone. `tools/levels/hafren_5km.json` has a `buildings` list (`{x, z, rot, type, L, W, h?, seed}`; `rot` is the ridge
direction in radians on the map, x east / z south). The 24 entries come from the OSM building footprints inside the
square (oriented bounding box of each outline), height from LiDAR DSM - DTM, and a type picked by eye from the
satellite crop and footprint size. The 30 beside the teleport points added for the delivery career (a farm, cottage and garage, or forestry hut per point) were placed by script along the road, clear of other roads, buildings and shop yards. The level editor lab draws them as footprints in 2D and as meshes in 3D
(`rebuild3DBuildings`). 
In the game: `cargo run -p models --release --bin bake_buildings tools/levels/<level>.json` also bakes shops and start lines, and writes `<level>.buildings.bin` (each building's triangles, already sized: a u32 header length, a JSON header of each entry's fields plus its float count `np`, then every entry's p/n/uv/c as little-endian float32) and
`tools/levels/buildings_atlas.png`. Re-run it after changing a level's buildings or `buildings.rs`. The game reads the `.bin` with `assets::buildings::parse_bin`, draws every entry in the level's merged buildings mesh (`viewer.rs` `building_rows`, one draw for all of them; Hafren: 68 buildings, ~11k vertices; unshaded with the baked sun shading in vertex colours, nearest-filtered atlas, alpha cut), and gives each a box collider over its footprint, seated on the lowest ground under it (`crates/game/src/world.rs` `scenery`). A building on a slope would bury its uphill side, so
`tools/geo/pack_level.js` levels a pad under each building, gives any building without one a gravel yard out to the nearest road (which sets its ground to the road's height) and clears trees and cover off its footprint (see [level-editor.md](level-editor.md)).

**Log piles.** The level JSON's `logPiles` list (`{x, z}`) places roadside timber piles (`crates/game/src/log_piles.rs` for the colliders, `props::log_pile` for the mesh, drawn from `viewer.rs`): sawn ends facing the nearest road (logs at right angles to it), a two-section pile's stacks side by side along
the road, pushed at least 7 m off its centreline, with a box collider. The list
is left out of the bake key (`crates/bake/src/key.rs`), so moving piles never forces a rebake. The Hafren sites were picked by script: verges with
no trees within 7 m, dense forest behind and sparser ground across the road, 200 m+ from buildings and 500 m apart.

**Farms in the level.** `tools/geo/add_farms.py` fills the eight flat sites picked from the LiDAR slope (see its `SITES`) with a seeded `farms::layout` each (the `farm_layout` bin prints one as JSON), turned so its track points at the nearest road node. The save gets, per site: a `farms` entry (`id`, `x`, `z`, `seed`, `style`, `turn`, `roadChains`, and `parts`: one `{type, x, z, rot, L, W, seed, dy}` per building, `type` a `farms::BUILDINGS` name, `dy` the part's base height above the ground at the farm's `x`, `z`, found from the seat the game gives it: lowest of five ground samples under the footprint, minus 0.1 m), a `gravelYards` polygon for the courtyard, and a new `roads` chain (the farm's track, then an A* route over gentle ground to the nearest existing road node; ending exactly on a node makes the junction). The script rewrites the save's `coverWebp` as lossy WebP (q90), unlike the other cover writers, which stay lossless. Trees and cover are cleared off all of it. A layout is rejected, and the next seed tried, when its farmhouse or barn would stand on ground that dips more than 0.9 m under it, near a road or building, or when the courtyard is steep; other parts that don't fit are dropped. `farms` is in the bake key's ignore list (`key.rs`), so editing parts needs only `bake_buildings`.
`bake_buildings` turns each `farms` entry into ONE `kind: "farm"` entry (`farms::build_farmstead`: every part at its own `dy`, so the farm is one draw, since every baked entry is a render batch and the renderer caps them at 128), whose header lists `parts` footprints (`x, z, rot, L, W, h`; `assets::buildings::footprints`). The game stands the mesh at the ground under the entry's `x`, `z` (`viewer.rs` `building_rows`), makes a box collider per part (`world.rs` `scenery`), and `ground_ao` and the crowds' `footprint_points` use the part footprints. `farms::SKIRT_M` of hidden wall (and posts) reaches below every part, so ground that dips under it shows no gap. Re-running the script removes its earlier roads, yards and `farms`; cleared trees stay cleared. After it: `cargo run -p models --release --bin bake_buildings <level>`, then `cargo run -p bake --release -- <level>` (publishing the bake is `tools/publish_bake.sh`). The level editor lab draws each farm's `parts` as ordinary buildings and the yards as gravel (`allBuildings`, `yardList` in `tools/level_editor_lab.html`), read-only, and a lab save keeps `farms` and `gravelYards` as they are.
