# Level editor

A hand-built patch of world, edited in a browser lab and driven in the game. The game is
played on one level, Hafren Forest (`tools/levels/hafren_5km.json`, `config/game.toml`
`level_path`).

**Source:** `tools/level_editor_lab.html` (the lab), `crates/labs/src/ground.rs` (`LabGround`,
the lab's ground and roads), `crates/bake` (the offline bake), `crates/level` (the bake read
at run time), `crates/game/src/load.rs` (`Game::load`, which builds the game from the level
files).

**Tests:** `crates/labs/src/ground.rs`, `crates/level/src/bake.rs`, `crates/assets/src/bake.rs`
and `crates/assets/src/level_json.rs` unit tests; `crates/bake/tests/visibility.rs`; lab node checks `node tools/tests/lab_history.js`,
`lab_join.js`, `lab_clear.js`.

## The lab

`tools/level_editor_lab.html` is a standalone page (it opens `levels/hafren_5km.json` by default, over HTTP; `?level=<path>` opens another save, `?level=` the last browser session): a 2D top-down editor of a square (600 m by default) beside a
live three.js render of it. Serve the repo over http (`python3 -m http.server`) so it can load the
game's textures; `?level=levels/<name>.json` opens a save. `tools/open_level_editor.sh` does both for the Hafren level. The toolbar's "2D only" checkbox (remembered in localStorage) hides the 3D view, gives the map the full width and skips all 3D rebuilds and rendering until it is unticked.

- **Undo / redo:** toolbar buttons, Ctrl/⌘ Z and Ctrl/⌘ Shift Z (or Ctrl Y). Every `save()` (the end of each edit) pushes a copy of `level` (`snapshot`); `stepHistory` restores one through `loaded()` with `restoring` set, which skips the history reset and the big-level shading rebuild. The cover grid is copied only when `coverEdited` (set by `paintCover` / `coverRebuild`); the height grid is shared. 100 steps; loading, Reset and Random start a fresh history.
- **Biome:** removed. Snow is a weather now ([weather.md](weather.md)); the editor's "Snow preview" checkbox shows the level snowy.
- **Spectators:** the save's top-level `spectators: [{x, z, r, n}]` (origin and radius in metres, same x east / z south frame as `logPiles`; people count `n`; omitted when empty, kept in the autosave, not part of `bakeKey`). The **Spectators** tool (toolbar, or `P`) adds a group on a click of empty ground (r 8, n 10); drag a group to move it, drag the rim handle, scroll or `[` `]` to change `r`, the pop-up edits `r` and `n`, Delete removes it. 2D draws each as a circle with its count (legend layer "Spectators"). 3D (`rebuild3DSpectators`) scatters `n` seeded people per group inside `r` on `heightAt`, each facing the nearest road point, built by `crates/models` through `LABS.spectator_crowd` into one merged mesh; only groups in the ground window are built.
- **Teleports:** the save's top-level `teleports: [{x, z, name?, heading?}]` (omitted when empty, not part of `bakeKey`), one per cluster of buildings (Hafren's 24 were placed once on the road nearest each cluster's centre, buildings within 100 m sharing one). `name` is optional, shown beside the point in the lab's 2D view and on the in-game map; Hafren's (Felix, 2026-11-23) are the nearest real OpenStreetMap place / stream / hill name where one is close, else what the spot looks like (the level's real centre is British National Grid 285500 E, 287400 N; level x = east, z = south from there). The **Teleport** tool (toolbar, or `T`) adds one on a click; in any tool a cyan diamond can be dragged to move it, its pop-up's Name field names it and its Car faces field sets `heading` (compass degrees, 0 = north / -z, 90 = east / +x; blank removes it), drawn as an arrow from the diamond (shown always, edited only in the field), Delete removes it (legend layer "Teleports"). The 3D view shows each as a spinning, bobbing obelisk (`rebuild3DTeleports` / `animateTeleports`). The game no longer reads `teleports`: its full-screen map (`crates/game/src/hud/map_page.rs`) teleports to the nearest road sample of the pointer (or anywhere with the Dev toggle); the key stays in the save and out of the bake key.
- **Fences:** the save's top-level `fences: [{kind: "fence"|"hedge", pts: [[x, z], ...]}]` (metres, 0.1 m; omitted when empty, not part of `bakeKey`; the lab has no bake key of its own). The **Fences** tool (toolbar, or `F`; the Kind select picks fence or hedge) adds points to a new line with each click, Enter or Esc finishes it; in any tool a point can be dragged, Delete removes it (a line left with under 2 points goes), shift+Delete removes the whole line, and the pop-up's Kind select converts the line. Every edit goes through `save()`, so undo covers it. Legend layer "Fences": hedges dark green at their 1.4 m base width, fences thin brown. The 3D view builds the game's own models: `rebuild3DFences` calls `LABS.fence_meshes` (`crates/labs/src/props.rs`, which runs `crates/props` `fences` on `LabGround` height and road clearance: posts every <= 2.5 m with bigger end posts, netting band and top wire; hedges as 7-point jittered rings every 1 m; spans within road half-width + 0.75 m of a road are skipped) and draws the solid triangles with the noise texture (`LABS.leaf_texture`) and the netting with `LABS.net_texture`, fading out past 60 m. `tools/geo/pack_level.js` is meant to clear trees (and cover) within 0.5 m of a fence, or half the hedge width + 0.5 m of a hedge, plus each tree's `low` reach.
- **Size:** a save's `size` (metres, square centred on the origin; missing = 600, and a save of 600 omits it) sets `SIZE`; the
  height grid is `N` cells a side (read from the heightmap's length, ~3 m; `make_level.py` uses `round(size / 3)`), the cover grid
  is `size * size` bytes. Up to `WIN_M` (600) everything is as described below. Above it (`big()`, e.g. `tools/levels/hafren_5km.json`,
  5 km, ~185k trees, from `make_level.py <name>` on a 5 km fetch then `pack_level.js`; OSM there has no width tags, so
  `make_level.py` → `half_width` guesses each road's half-width from its `highway` class and `tracktype` grade; Hafren's were then
  replaced (2026-11-24) by `tools/geo/measure_road_widths.py`, which measures the bright gravel strip across each road in the 0.5 m
  satellite image, skipping samples under canopy and near junctions, and gives roads it can't see or that were edited by hand a typical
  width of their class):
  - 2D: the map shades the saved height grid once into one offscreen image (`buildBigShade`, contours every 10 m on every third cell,
    only drawn at zoom 0.4 and up); roads and road nodes are culled to the viewport, and zoomed out below 0.5 the roads are one
    constant-width stroke (`roadPath`); trees are bucketed into 50 m squares (`treesInView`) and drawn as an evenly thinned set of
    dots when more than `TREE_DRAW_MAX` are on screen. Loading fits the whole square; the zoom floor follows it.
  - 3D: the ground, road ribbons and trees exist only in a `WIN_VIEW_M` (300 m) window (`T`, `placeWindow`) around the view centre, rebuilt when
    the centre moves `WIN_MOVE` (50 m) from the window's centre; nothing is drawn outside it. While a road node, handle or gravel patch point is being dragged the 3D trees, buildings and props are not rebuilt (only the ground and roads), and catch up on release. `heightAt` falls back to the saved
    ground outside the window. The grass texture is offset so it stays put in the world as the window moves.
  - Junctions: the shader reads the window's junctions (nearest `JUNC_MAX`, with a status-line note if any are cut) from a float
    data texture (`setJuncTex`, `uJT` / `uJN`), not a fixed array.
  - Off: the localStorage autosave is skipped. Ground cover works at any size.
- **Steep roads:** the **Steep roads** map legend layer highlights every road segment whose **grade %** (|Δheight| / horizontal run × 100 between adjacent samples' smoothed road heights `sh`) is **greater than** the toolbar's editable threshold (default 30%) in solid red in both the 2D map and the 3D view; while the layer is on the toolbar shows how many road segments are over the threshold. The classification is `LabGround::steep_samples` (`crates/labs/src/ground.rs`, returning a 0/1 flag per sample for the segment to the next sample; a segment crossing a chain boundary is never flagged); the lab only draws the mask (`steepPath` in 2D, `steepMesh` in 3D).
- **Road bends:** the **Road bends** map legend layer highlights every road segment whose pitch angle (atan of the height change per horizontal run) differs from the previous segment of the same chain by more than the toolbar's editable threshold (default 1°), in orange in the 2D map and 3D view; `LabGround::bend_samples` (`crates/labs/src/ground.rs`) returns the 0/1 flag per segment, and the toolbar shows how many segments are over the threshold while the layer is on.
- **Terrain:** seeded noise, or a real height grid (`heightmap`) carried in the save. Near the road the
  ground is pulled to the road's own level, smoothed along it, and stays flat for `level_road_flat_margin` in `config/game.toml` past the road edge (`bake::ground::FLAT_MARGIN`, which the lab's Rust ground uses too), then blends back to the LiDAR height over `FALLOFF` (1 m). The lab rebuilds the ground on a 1.5 m grid (`G`), the same as the game, so that blend shows.
- **Road network:** `level.roads` is an array of chains, each a Hermite spline through nodes with a
  half-width and an optional hand-set tangent scaled by a tension (a legacy single `road` loads as one chain;
  saves write `roads` only). The lab no longer builds roads or ground in JS: `rebuildRoads` makes one `LABS.LabGround` (`crates/labs/src/ground.rs`, a wrapper over `crates/bake` `ground`, the game's own build; kept in the page's `labGround`, `tools/build_labs.sh` builds `build/labs/labs.js`, and the page shows an error without it) and reads `samples()` (x, z, half-width, height, tarmac, chain, segment, metres along), `junctions()` and `patch_heights()`; `rebuildGrid` is one `grid(x0, z0, cell, n)` call (heights, then `roadD`); levels with no height grid get seeded noise sampled on a ~3 m grid (`terrainGrid`) and passed in. `roadSamples(roads)` (for `randomLevel`/`scatter`) builds a throwaway `LabGround` on flat ground. The JS `natural` calls `labGround.natural`. On `hafren_5km` rebuildRoads+rebuildGrid went from ~2.5 s to ~65 ms under node. `roadSamples` concatenates the chains' samples in chain order; a chain's first
  sample has `first: true` and segments never span it (`nearestRoad`, terrain, drawing skip them).
  Junctions are derived, never stored (`junctions`): chain ends within 0.75 m of each other or of another
  chain's node, centre = mean, half-width = widest member. Road height is smoothed per chain, then eased to the
  junction's level over `JUNCTION_BLEND` (40 m); that level is the mean of each member chain's smoothed height at its
  sample nearest the centre (`crates/bake/src/ground.rs`), so a road ending on a slope meets the others halfway
  instead of dropping to the bare ground in a few metres. In 3D each junction's weight (1 − smoothstep(1.5·w, 3·w, d))
  is computed per pixel (`junc_at`, `uJ`) and passed as the fifth argument of `gravel`; roads overlapping at a
  junction are separate ribbons lifted 1 cm apart, with the per-pixel edge discard making the union. In 2D a junction
  is an orange disc. The bake rows use the concatenated sample index.
  Editing: the toolbar's Tool select decides what a click on empty ground does: **Pan** (the default) only pans and selects — nothing can be dragged in it, **Trees** adds a tree of the "New tree" species, **Roads** extends the selected road
  end (with none selected, a double-click on empty ground starts a new road). Click a node to select, drag it to move; clicking the selected node again selects the next node within reach of the pointer (`nodesNear`), so nodes stacked under it (a junction's road ends) can be reached; **n** then click starts a road; double-click a road inserts a node; **x** splits the road at the selected
  node; a road end sharing its point (within 0.75 m) with another road's end offers **Join with road N** (`joinRoad`), merging the two into one chain; Delete removes a node, shift+Delete the whole road. Dragging or placing a road end within 12 px of another
  road's node snaps onto it, forming a junction. `tools/geo/pack_level.js` clears trees and cover off every road. It takes the save format (`pack`/`unpack`) out of `level_editor_lab.html` by text and the road samples and polygon distance from the labs WASM (`build/labs/labs.js`, built by `tools/build_labs.sh`), so it measures roads the way the game does.
  A selected node's **Clear trees off road** button (`clearRoad`) does the same for that node's whole road (**Clear ground cover off road** clears only the cover, out to the pop-up's own distance, 0.5 m by default), with the
  same margins (cover within 0.5 m of the edge; a tree goes when its trunk is within 0.5 m plus its kind's `low` x its scale,
  where `low` in the lab's `KINDS` is how far that species' leaves spread in its lowest 3 m, so wide-skirted spruces stay
  well back while sparse broadleaves can stand at the edge). Re-measure `low` with `tools/tree_low_reach.py` after
  re-exporting an atlas. Once fixed, re-running `pack_level.js` on a packed save (`node pack_level.js ../level_editor_lab.html ../levels/<name>.json`,
  from `tools/geo`) re-clears it in place; it only removes trees, so a looser margin never brings trees back. A lab download
  keeps cover and heights as `coverWebp` / `heightWebp`, which node can't decode, so the script round-trips them through libwebp's `dwebp` / `cwebp` (`brew install webp`).
  It also clears trees (same per-kind margin) and cover off every building's footprint, and levels a pad under each building on a slope,
  since the game seats a building on the lowest ground under it: buildings whose pads would overlap share one, ground on and beside a
  road keeps its height, and a pad that would leave any building on rougher ground is dropped. Re-running it changes nothing.
- **Trees:** the game's 6-card star atlases ([trees.md](trees.md)) or the lab's own in `tools/levels/trees/`.
- **Visibility** is not baked in the lab: `crates/bake/src/visibility.rs` computes it into the game's bake (see "Trees and baked visibility" below). The lab shows every tree.
- **WASD** (`walk`) moves the view centre, the sight-line eye and the 3D camera's target, relative to the
  3D camera's facing (40 m/s, 400 with shift), kept inside the square.
- **Map legend** (top-right of the 2D view, `LAYERS` / `show` in `draw2D`): checkboxes hide trees, buildings,
  log piles (`level.logPiles`, drawn as their real footprint — `pileFootprints` asks `LABS.log_pile_footprint`, the game's `props::LogPile`), roads, ground cover and contours. Hidden trees and roads
  can't be clicked or selected. 2D map only; the 3D view always shows everything.
  The 3D view draws log piles too (`rebuild3DLogPiles`: one mesh per pile from `LABS.log_pile_mesh`, the game's `props::LogPile`, random jitter included).
- **Ground cover** (`level.cover`, `level.coverTypes`): a 1 m grid of type ids over the square, `SIZE * SIZE`
  bytes, row 0 = north edge (z = -SIZE/2), col 0 = west edge, 0 = none. `coverTypes` is `[{id, name, col}]`
  (defaults 1 verge grass, 2 molinia, 3 heather, 4 bilberry/scrub). The **Ground cover** tool (toolbar select, or
  `c`) paints a round brush (`[` `]` size, `e` paint/erase, shift-drag erases, `1`-`4` pick the type, right-drag
  pans); the **Ground cover** box in the map legend tints the 2D map; **Import cover mask** loads a greyscale PNG where pixel value = type id
  (`tools/geo/cover_mask.py` writes `tools/geo/data/<name>/cover_index.png`), stretched to the square.
  Cover is not part of `bakeKey`. The 3D view draws it as opaque tufts (`rebuild3DCover`): one InstancedMesh per
  (type, preset) in `COVER_RENDER` (tufts per m² each), positions from `hash2(cell, layer, k)` seated on
  `heightAt`, only within `COVER_REACH` of the 3D target, each hidden past its own cut-off within `COVER_FADE` in the shader, and
  regenerated when the cover or terrain changes or the target moves 10 m. The tuft presets and material come from
  `tools/groundcover_tufts.js` (geometry from `LABS`, the Rust `build_tuft`, via `crates/labs`), shared with the Ground Cover Lab ([trees.md](trees.md)).
- **Buildings**: `level.buildings` (read-only in the editor for now) are drawn as footprints on the 2D map and as `crates/models` meshes (`LABS.build_building`) in 3D (`rebuild3DBuildings`, one shared atlas, unshaded with baked sun); see [buildings.md](buildings.md).
- **Saves** are packed: trees as `treesBin` (base64, 7 bytes per tree, little-endian: x and z uint16 of `round((v + size/2) * 10)` clamped, rot uint8 of 256 per turn, scale uint8 hundredths (sx == sy), kind uint8 index into `kinds`; `packTrees`/`unpackTrees` in the lab, `crates/assets/src/level_json.rs` for the bake; the legacy `[x, z, rot, sx, sy, kind index]` rows still load; `bakeKey` mixes rot in 1/256 turns so a bake survives the quantisation), the height
  grid and the cover as base64 (int16 decimetres / bytes). A save with no cover loads as all zero, and an empty
  cover is left out of the save. Cover is saved run-length encoded as `coverRle` (base64 of `(type byte, run length varint)` pairs, row-major; `rleEncode`/`rleDecode` in the lab, `terrain::cover::decode_cover` / `rle_decode` in the game, which needs the save's `size`); the legacy raw `cover` still loads. `tools/geo/webp_pack.py` (last step of the geo pipeline, after `pack_level.js`) rewrites a packed save to `heightWebp` (lossless WebP, (N+1)², int16 decimetres + 32768 as R = high byte, G = low byte) and `coverWebp` (lossless WebP, `size`², R = type id, row 0 = north; farm covers from `tools/geo/add_farms.py` are lossy q90); `assets::level_json` and `terrain::cover::decode_cover` read both these and the legacy keys, and the lab reads them async (`unpackAsync`) on file load and `?level=`. The lab's **Save .json** writes the WebP keys too (`packForDownload`: canvas `toBlob("image/webp", 1)`, which Chrome encodes losslessly; each image is decoded back and the legacy key kept if any value differs), so a download can go straight into `tools/levels/`. Its localStorage autosave stays in the legacy formats. The 2D overlay is one cached `size x size` offscreen canvas (`coverOverlay`), repainted per brushed rectangle (`coverPaintRect`), so painting stays cheap at 5 km.

`tools/levels/hafren_5km.json` is a 5 km square of Hafren Forest (Wales): Welsh Government LiDAR
ground heights, OSM roads, and trees at LiDAR canopy peaks with species picked from canopy
height and satellite colour.

## In the game

`Game::load` (`crates/game/src/load.rs`) builds the game from three files beside the save:
`<name>.bake.bin` (heights, road frame, road samples, trees, visibility; below), the save
`<name>.json` itself (cover, fences, log piles, spectators, plots and the rest not baked) and
`<name>.buildings.bin` ([buildings.md](buildings.md)). From them it makes:

- the streamed ground, chunks and collision ([level-streamer.md](level-streamer.md)), drawn by
  `crates/render/shaders/terrain.wgsl` with the gravel and tarmac roads read per pixel from the
  bake's road frame (see "Gravel road" and "Tarmac roads" below); ground steeper than a
  threshold is drawn as bare rock (`rock`);
- the road and surface queries the car uses (`TerrainSurface` → `level::Bake::surface_at`,
  `road_nearest`, `road_pose`, `spawn_pose` in `crates/level/src/bake.rs`, over
  `level::Roads` in `crates/level/src/roads.rs`); R and the pause menu's reset put the car back
  on the nearest road, or at the run's checkpoint during a run (`Game::reset_to_road`,
  `crates/game/src/world_systems/mod.rs`), and so does the off-road timer
  (`off_road_reset_timeout_s`);
- tree hitboxes near the car and the camera's focus (`physics::static_world::Trees`) and felled trees
  (`crates/game/src/trees.rs`), see [trees.md](trees.md);
- fences and hedges (`physics::static_world::Fences`: box colliders per span, skipping spans
  within road half-width + 0.75 m of a road; meshes from `crates/props` `fences`, the same code
  the lab's 3D view calls, and a hedge gets a closed end wherever it stops, including both sides of
  a road; both cut a line into the same spans with `props::FenceLine`);
- log piles (`crates/game/src/log_piles.rs`, from the save's `logPiles`);
- spectators ([spectators.md](spectators.md));
- ground cover streamed by tile (`crates/game/src/cover.rs` `Cover::stream`, placements from
  `crates/terrain/src/placement.rs`, the cover grid from `terrain::cover::decode_cover`; bush
  layers also slow the car through `physics::bushes`).

### The bake

`crates/bake` (`cargo run -p bake --release -- tools/levels/<name>.json`) writes
`tools/levels/<name>.bake.bin` straight from the save. `ground.rs` builds the roads and ground
(chains, junctions, bend flattening, gravel patches and yards, ground height, road frame);
`build.rs` (`bake`, `set_visibility`, `to_neutral`) bakes heights, frame, road samples and trees
and writes the container (`assets::container`, read back by `assets::bake::LevelBake`).
`crates/level/src/key.rs` computes the key (`bake/src/key.rs` re-exports it, and `BAKE_VERSION`
and `FLAT_MARGIN` / `MAX_BEND_DEG` come from there too): a hash of the save minus `KEY_IGNORES`
(cover, fences, log piles, spectators, teleports, plots and other keys that aren't baked) plus
`level_road_flat_margin` and `level_road_max_bend_deg`, then `-v<BAKE_VERSION>`. Bump `BAKE_VERSION` when the bake's maths
changes. `--key <save>` prints the key; `--compare A B` diffs two bakes. The game computes the
same key at load: `SharedLevel::build` compares `level::key::level_key` (the save's `neutralKey` stamp when shipped, else its own key) with the bake's `neutral_key` header and
flags a mismatch, which puts a red warning on the home screen (see [rally-runs.md](rally-runs.md)).
Parity with the real bake is tested by `crates/game/tests/stale_bake.rs`. Serde's `float_roundtrip`
feature must match the bake's, or the key changes; `level` and `bake` both pin it.

What the bake holds: final ground heights on a 1.5 m grid (uint16 over `height_base`;
`level::Bake::height` clamps into the square so the edge repeats outwards), the road frame as
RGBA8 at `FRAME_CELL` (2 m) texels (across, signed within ±`FRAME_RANGE` 16 m; half-width;
along, modulo `ALONG_PERIOD` 64 m; junction weight in the low 4 bits and tarmac weight in the
high 4), the road samples, the gravel patches, the trees and the visibility rows.

**Shipping bakes.** `*.bake.bin` is git-ignored. `tools/bake_level.sh [save]` (default: the
`level_path` save) runs the bake and then `tools/publish_bake.sh`, which refuses a missing,
stale or visibility-less bake and uploads `<name>-<neutral key>.bake.bin` to the `bakes`
release. CI runs `tools/fetch_bakes.sh`, which downloads the asset matching each level's key
and fails naming the bake command if it is missing ([release-pipeline.md](release-pipeline.md)).
Flow: edit level, bake (which publishes), push.

### Road network and junctions

The save's `roads` is an array of chains (each an array of the lab's node dicts); an older
save's single `road` loads as one chain (`bake::ground::chains`). Each chain's Hermite spline is
sampled and the chains concatenated, a segment being a sample pair in the same chain. Junctions
are not saved: chain ends within `JUNCTION_TOL` (0.75 m) of each other, or of another chain's
node, or of an earlier or later node of the same chain (a loop closing on its own road), cluster into one; the centre is the mean, the half-width the widest node. Each chain's
height is smoothed on its own (a moving average, then bend flattening: bends tighter than
`BEND_START_RADIUS`, down to `BEND_GRADE_KEEP` of their grade at `BEND_FLAT_RADIUS`, hand their
climb to straighter road within `BEND_SPREAD`), then eased over `JUNCTION_BLEND` (40 m) to the
junction's level, the mean of the smoothed heights of the chains that pass through it (chains
that end there never set it; with no through chain, all members count, and a chain that passes the
junction twice counts and is pinned at each pass, `Ground::junction_visits`); junctions within
that distance of a sample share it (each contributes `1 − smoothstep`, the rest stays the
chain's own height), and a through chain that alone sets the level is not eased at all.
`limit_bends` then caps how fast the road's pitch may change between adjacent samples: every
segment's pitch (`atan(Δheight / arc length)`) may differ from the previous segment's by at most
`level_road_max_bend_deg` in `config/game.toml` (degrees, default 1.0). Per chain it clips the
pitch sequence to that bound (skipping segments between two pinned samples) and shifts each
pinned-to-pinned interval by a constant angle so the pinned heights match (junction samples and
the inside of levelled gravel patches/yards stay exact, so junctions keep their level). `Ground::junction_at` gives a
point's junction weight, 1 − smoothstep(1.5 w, 3 w, d); the frame stores it, it eases the
half-width to the junction's so the edge has no step, and `gravel()` fades ruts, crown, verge
moss and streaks to an even pad with it.

### Ground cover

The save's `coverRle` / `coverWebp` (one byte per 1 m cell, row 0 = north) and `coverKinds`
(type id to `[[tuft recipe, tufts per m²], ...]`, written by the lab from `COVER_RENDER` +
`PRESETS`, so the game carries no preset copy) feed the cover. Tufts are built by
`terrain::placement::build_tuft` (bushes also get a far version, `build_far_bush`), placed per
tile by a cell hash on the baked height, and dither in and out with distance
(`crates/render/shaders/cover.wgsl`). Beyond the tufts, the ground vertex colour is multiplied by
each cover type's tint (`terrain::cover::tints` / `ground_multiplier`). Bush layers' spots
(`terrain::cover::tile_bushes`) slow the car. See [trees.md](trees.md) for the tufts.

### Trees and baked visibility

The bake stores the trees tile by tile (`TREE_TILE_M` 100 m squares), species by species inside
a tile, as `tree_xf` (12 floats each), `tree_kind` and `tree_tile_first`. The visibility rows
list, for every `EVERY` (4) road samples, which trees can be seen from there, kept as diffs
against the previous row (`vis_add` / `vis_rem`) and decoded by `LevelBake::decoded_row`
(`crates/assets/src/bake.rs`), or by `decoded_row_from` when an earlier row is already held. The renderer draws the rows for the camera's nearest road sample
(`tree_row` in `crates/app/src/viewer.rs`) plus every tree near the camera (`drawn_trees` in `viewer/instances.rs`, see
[trees.md](trees.md)); a bake with no rows draws only those near ones.

`crates/bake/src/visibility.rs` computes the rows on the CPU: from each row's sample it
renders three lateral offsets (−1, 0, +1 of half-width + 3 m), two eye heights (1.2 and 3 m) and
four 90-degree yaws at `VIEW_PX` (384 px), near 0.3 m, out to the tree draw distance, into an
exact ID buffer. The ground is the height field (lowered by `GROUND_SLACK_M` so a tree it only
just covers still counts), rebuilt per `WINDOW_M` window; each tree is its six star cards with
the sheet's alpha below 128 discarded. A sheet that can't be read fails the bake rather than drawing as an opaque card. Rows run on all cores and are cached under
`target/bake-cache/<name>`. `cargo run -p bake --example vis_check` checks a bake's rows.
The bake key doesn't cover `level_tree_draw_m`: after raising it, rebake by hand, or trees past the
old distance stay missing with no stale warning.

### Gravel patches

The save's `gravelPatches` (`[[{x, z}, ...], ...]`, polygons) are level gravel pads: turning areas at dead ends and yards
round buildings, so the player can turn round and buildings look reachable. `crates/bake/src/ground.rs` (`parse_patches`, `Ground::build`) does the maths, the lab reaches it through `LabGround`, and
the game reads the result from the bake (`level::Roads::patch_at`, `level::polygon_distance`):

- **Level:** a patch sits at the mean height of the road samples inside it, or, with none, the mean ground at its corners.
  The ground inside is that level (5 cm under it, like a road) and blends back over `PATCH_FALLOFF` (4 m) past its edge plus the
  road flat margin.
- **Roads onto it:** only a road that enters a patch is eased to its level, by distance *along the road network*
  (`network_distances`, crossing junctions through `junction_links`, so every road at a nearby junction moves together and
  meets level; a hairpin or a road merely passing beside the patch is untouched), over `JUNCTION_BLEND` m, longer when it has more height to make up (`PATCH_RAMP`,
  capped at `PATCH_BLEND_MAX`). Two patches joined by a road are first pulled toward each other's level until the road
  between them climbs no more than it did before (so the pads' height gap doesn't become a ramp); between them the levels are
  blended, weighted toward the nearer by inverse square distance, so the road never steps from one level to the other.
- **Look:** the bake writes a patch's texels into the road frame as an even junction pad (`bake::build::PATCH_HALF` half-width,
  junction weight 1, never tarmac) wherever it is off every road and nearer the patch's inside than any road's edge (the road surface, ruts and tarmac, always wins over a patch, in the lab too, where the road material's polygon offset beats the patch's), so `gravel()` draws it
  with no ruts or direction and the existing shader needs nothing new. The polygons are stored in the bake (`z_patches`).
- **Driving:** `level::Bake::surface_at` counts a patch as road (gravel grip), but a tarmac road across one stays tarmac (test `a_gravel_patch_is_road_weight_but_not_tarmac`); the off-road reset clock (`is_off_road` in `crates/game/src/world_systems/mod.rs`) doesn't run on one.
- **Made by** `tools/geo/pack_level.js` when the save has no `gravelPatches` (delete the key to remake them): a jittered
  disc of `DEAD_END_R` m just past each dead end (a road end meeting no other road, away from the square's edge), and each
  building's footprint grown by `YARD` m plus a mouth on the nearest road within `DRIVE_MAX` m. Patches within `MERGE_GAP`
  m merge (convex hull), since two nearby pads at different heights leave a steep ramp. Trees and cover are cleared off them.
- **Lab:** the "Gravel patches" layer in 2D; the **Gravel patch** tool (G) adds a 12 m square with a click; drag corners,
  double-click an edge to add one, Delete removes a corner, Shift+Delete the patch. 3D draws each as `gravel()` with junction
  weight 1, pulled in front of the road ribbons by a depth offset.

**Crop plots.** The save's top-level `plots: [{farm, rows, pts: [{x, z}]}]` (not part of `bakeKey`, never levels or paints the ground) are fields: `pts` the polygon, `rows` the compass degrees the crop rows run along (0 = north / -z, 90 = east). Hafren has two at a farm, placed with `tools/geo/add_plots.py` (belts and clumps of trees round the farm and the farm road's bend come from `tools/geo/add_farm_trees.py`) (which also clears the trees and cover inside; trees need a terrain re-bake, cover does not: `coverWebp` is in the bake key's ignore list because the game reads cover from the save at load). The editor draws each as a brown polygon with green row lines every 3 m (legend layer "Crop plots", display only); the game builds each plot at load (`placed_buildings` in `crates/app/src/viewer/layout.rs`, from `Inputs::plots`, not baked): one mesh per plot from `crops::build_with_lods` (detail 0 with 1 and 2 appended as coarse levels, leaving out any that would repeat the level before; bare and seeded plots have only detail 0), following the ground, one draw per plot, no collider. A plot may also carry `crop` (one of `models::crops::CROPS`, default the first; "Empty" is bare tilled soil with no rows, "Seeded" has a grown crop's paired ridges with a line of seed on each and no plants, for any growing crop (the seed texture is painted below the cut-outs in the atlas `detail` strip); the plot menu's Crop select sets it). The 3D view draws each plot with `LABS.build_crop` (`plotMesh` in the lab, on the building atlas material, plants lifted onto the terrain per vertex; the soil sheet itself is flat). The building lab's "Crop plot" mode builds any polygon + row angle (a level plot picked from the save, or a rectangle) from `crates/models/src/crops.rs` (`build`, convex polygons, one merged mesh, LODs 0..2: 0 close-up plants with leaves, ears and flower heads (`plant`), 1 one simple shape per plant (wheat and rape: a strip), 2 a strip per row; each crop repeats its own atlas strip (soil, wheat, maize, potatoes, cabbages, sunflowers, rape in `buildings.rs` `STRIPS`/`paint_atlas`, pale base colours tinted by vertex colour). After changing the atlas, regenerate `build/neutral/tools/levels/buildings_atlas.png.tapn` (import + pack_textures) or the game samples stale strips and crops look black) through `LABS.build_crop`. Plots don't stop the off-road reset clock, and their grip is that of the ground.

**Gravel yards.** The save's `gravelYards` (same polygon format) are gravel pads that leave the terrain as it is: `crates/bake` `parse_yards` passes them to `Ground::build` after the levelled patches, so they reach the bake's patch list (`z_patches`: gravel texels, gravel grip, no off-road reset) but take no part in `level_patches` or `ground_near` (no level, no roads easing onto them). A road that ends in a yard eases to the terrain's own height there (`ease_yard_ends`), stopping before the nearest junction or levelled patch so those keep their level. `tools/geo/add_farms.py` writes one per farm courtyard. The lab passes it to `LabGround`, draws each yard dashed in 2D and as gravel cells on the ground's own height in 3D (not editable), and keeps it, with `farms`, untouched on save.

### Tarmac roads

A road node with `tarmac: true` is paved; the flag blends between nodes like the half-width (the samples' `st`, the lab's sample `t`), so a
road that changes surface fades over one segment. `make_level.py` paves the OSM public roads (`unclassified` and up, the 3 m
half-width ones); everything else is a gravel track. In the lab the node pop-up's **Tarmac** box sets one node and **Whole road to this
surface** copies it along the chain; 2D draws paved samples grey.

- **Grip:** `level::Bake::surface_at` returns a `SurfaceMix` with the tarmac weight, so the drivetrain, dust and tyre marks treat it as
  tarmac with no level-specific code. `road_nearest` carries it too.
- **Bake:** the frame's alpha keeps the junction weight in its low 4 bits and the blended tarmac weight in its high 4
  (`level::Bake::frame_tarmac`), so the surface fades over the segment in the game as in the lab; the samples' `st` is stored with the road samples.
- **Look:** `tarmac()` in `crates/render/shaders/terrain.wgsl` (and the lab's copy beside `gravel()`): `textures/tarmac.png` (also from `tools/bake_gravel.js`,
  1.25 cm texels over 3.2 m) holds chippings whose alpha is how much wear strips their binder, so the wheel tracks (one lane each side
  above 2.4 m half-width) show pale stone and the rest stays dark; an oily strip mid-lane, squared repair patches every 8 m along, and a
  crumbly, mossy edge (`tarmac_edge`, less ragged than `gravel_edge`). The two are mixed by the frame's blended tarmac weight.

### Gravel road

The default road is a gravel forestry track, drawn the same way in the game (`crates/render/shaders/terrain.wgsl` → `gravel`) and the
lab (`GRAVEL_GLSL`, a verbatim copy patched into the road's `MeshBasicMaterial`; keep the two in step):

- **Stones** are baked, not computed: `textures/gravel-forest.png` (`node tools/bake_gravel.js`) is a seamless 256 px tile over
  6.4 m (2.5 cm texels, nearest filtered with mipmaps, so distance doesn't shimmer). RGB is the stone colour; alpha is each
  stone's rank. A stone shows only where the road's looseness exceeds its rank, so one tile serves both the bare ruts and the
  stony crown; big stones have high ranks and appear only on loose ground. Gaps (rank 1) show the shader's dust colour.
- **Road-shaped masks** are a few value-noise lookups per pixel: two wheel ruts about 0.8 m either side of the centre that
  wander along the road, swept mostly clean, with tyre-polished streaks and damp patches; moss on the crown and verges; a
  ragged edge up to 0.45 m inside the half-width (`gravel_edge`).
- **Inputs:** world xz, signed metres across, half-width, metres along. The game's shader reads them per pixel from the bake's road frame, filtering |across| unsigned so a sign flip between roads can't fake a road. The lab's
  road mesh carries `rd` = (across, along, half-width) and discards past the edge instead of blending into grass.
- The lab shades in gamma space like the game, with no sRGB decode or encode, so the colours match (`crates/render/tests/colour_space.rs`).

- **Ice preview:** with "Snow preview" on, road ribbons and road pads show the game's ice patches (`ice_at` in `SNOW_GLSL`, a copy of `level::ice_at`; see [snow-region.md](snow-region.md)).
