# Trees

**Source:** `crates/physics/src/static_world.rs` (`Trees`: the baked trees as per-tile hitbox
bodies near the car and the camera's focus, `fell`, `standing_near`), `crates/physics/src/tree_fall.rs` (the felling
maths), `crates/physics/src/car.rs` (`Car::react_to_trees`), `crates/game/src/trees.rs` (the
falling animation, `Felled`, and the snowy species `SNOW_TREES`), `crates/assets/src/bake.rs` (`LevelBake::row_for_sample`) and
`crates/app/src/viewer/` (`layout.rs` `star_card`; `tree_sheets.rs` `padded_sheets`, `keep_coverage`; `instances.rs` `drawn_trees`),
`crates/render/shaders/tree.wgsl` (placement, wind sway, sheet level). Ground-cover tufts are
`crates/terrain/src/placement.rs` and `crates/render/shaders/cover.wgsl`
([level-editor.md](level-editor.md)).

**Tests:** `crates/physics/src/tree_fall.rs` unit tests, `crates/physics/tests/trees.rs`,
`crates/game/src/trees.rs` unit tests, `crates/app/src/viewer/` unit tests
(`star_card_is_six_quads_across_the_sheet` in `layout.rs`, the sheet padding in `tree_sheets.rs`, the draw list in `instances.rs`), `crates/render/tests/renderer.rs`
(sway, standing and felled), `crates/terrain/src/placement.rs` unit tests (bushes on slopes).

How the level bakes its trees (`crates/bake`, `LevelBake::tree_xf`, the per-row visibility lists)
is in [level-editor.md](level-editor.md). This file covers felling, wind sway, sheet swapping, the
star-card layout and the labs the tree art comes from.

## Which trees are drawn

The bake stores, for viewpoints along the roads, which trees can be seen. The viewer picks a
visibility row with `LevelBake::row_for_sample`: a row is seen from its first sample, so a road's first samples (whose
block starts on the previous road) use the next row, else the trees near the car vanish for a few
frames. A road too short to have a row of its own uses the nearest row of any road.

The rows only know what is seen from the road, so away from it they miss trees that are solid.
`drawn_trees` therefore adds every tree within `TREES_ALWAYS_DRAWN_M` of the camera
(`LevelBake::trees_near`), refreshed each `COVER_CELL_M` the camera moves. They are more instances
of the same tree mesh, not more draw calls. A hidden tree further off still appears only as you come near it.

## Felling: crash a tree over at speed

A tree's solid trunk is half as wide as its drawn one, so a near miss stays a miss (`trunk_widths`; `tree_trunk_solid_share` and the per-species `tree_trunk_width_fracs` in `config/game.toml`, measured on the pictures in `tools/levels/trees/`). No trunk is thinner than 0.2 m. A new species needs its own fraction, or it gets that least width.

Crash into a tree carrying real speed and it topples over and loses its hitbox, so you can drive
on through where it stood. Hit one slowly and it stays a solid obstacle.

- **Threshold (size-aware).** `tree_fall::should_fell_sized(speed_mps, size, cfg)` is true when
  the approach speed in km/h is at least `tree_fell_speed_kmh × size` (0 disables felling).
  `size` is the tree's baked height over `level_tree_full_height_m`, clamped to 1
  (`Trees::hit`), so a small tree topples at a low speed. The speed is the car's pre-solve
  `approach_velocity` (set at the top of the car's physics step): after the solver, a head-on
  hit's velocity is near zero and would never fell.
- **Trigger.** After the world step, `Car::react_to_trees` looks through the car's contacts; each
  tree contact (`Trees::hit`, which turns the touched box's number into a tree) that the speed fells is felled (`Trees::fell` rebuilds only the
  tree's group of up to `GROUP_TREES` in its tile's compound shape, or removes the body with its last tree) and its id is pushed to
  `Car::felled_trees`. Ploughing into a line of trees drops each one.
- **Plough-through.** The solver stops the car before the reaction runs, so it hands back a
  size-scaled share of the forward momentum it shed: `plough_keep(size)` rises from 0 at full size
  (a big tree still stops the car dead) towards `tree_plough_keep_max` as the tree shrinks.
  `plough_restore_velocity` changes linear velocity only, so clipping a tree with a rear corner
  still spins the car, and never past the approach speed. It only applies when every tree touched
  that tick was felled; a standing one stops the car. Across several felled trees the largest one
  governs. Anything else the car touches that tick (a wall, a fence, the ground) keeps what it
  stopped: `stopped_by` takes back the restored speed going into it. `tree_plough_keep_max = 0`
  turns it off.
- **The fall.** `Game::after_car` (`world_systems/mod.rs`) takes `felled_trees` and calls
  `Felled::knock_down(id, standing transform, travel direction, tree_fell_duration_s)`. Each frame
  the pose is the standing basis turned about `topple_axis(dir)` (horizontal, across the travel)
  by `fall_angle(elapsed, duration)`, easing to `FLAT_ANGLE` (just past a right angle). The viewer
  draws a fallen tree from `Felled::pose` and rebuilds its tree list when `Felled::rev` moves.
- **Persistence.** Every start of a stage, a retry and a restart included, stands all felled trees up
  again (`Game::course_afresh` → `Felled::stand_all` and `Trees::stand_all`), so a crash never leaves
  a shortcut open for the next try. In free roam they stay down until a stage starts. A saved F9 state
  carries them (`viewer.rs` writes `Felled::poses`, `app/src/state.rs` calls `Felled::restore`).

Felling a tree spoils any near-miss stunt under way ([loot.md](loot.md)).

## Sheet swapping by distance

The tree array texture has six levels, 512 px tall down to 16. `tree.wgsl` picks one per tree:
`pixels = height × proj_y × target height / (2 × distance)`, `level = round(log2(512 / pixels))`, so FOV
changes and the small rear-view mirror are accounted for. For a 22 m spruce at 65° FOV in the 720 px frame the swaps are near 34, 69, 138, 276 and
550 m. Only the 512 px sheets ship: `padded_sheets` shrinks them at load, and `keep_coverage` keeps
each level as solid as the full one so forest doesn't thin or thicken at a swap. The Welsh
species' 512 px renders are in `tools/levels/trees/512/` (`tools/export_tree_lods.sh`).

## Wind sway

Standing trees bend in the wind in `tree.wgsl`'s vertex stage, so it costs no CPU per frame: a
per-tree phase hashed from the tree's horizontal origin (so neighbours don't sway in lockstep),
two summed sines at different rates so it doesn't read as a metronome, and a height² bend so the
base stays planted and only the crown moves. The bend scales with how high the crown stands above
the base, so it dies away as a felled tree tips over and a tree on the ground lies still. Direction is `foliage_wind_dir_deg`, rate
`foliage_wind_speed`.

Strength comes from the weather's look (`Game::look_of` → `weather::Look::sway`, blended across a
weather change, pushed by `params::set_weather`): a weather row's own `foliage_wind` entry in
`config/catalogue/weather.json` when it names one, else `foliage_wind_strength`. Only storm and
sandstorm name one (`storm_foliage_wind_strength`, `sand_foliage_wind_strength`), so wind reads
the same everywhere except in a storm. There is no weather-id branch in the sway path; see
[weather.md](weather.md).

## Star trees (6-card sheet)

Standing trees are a static star, not a camera-facing billboard. Every tree sheet is a horizontal
atlas of 6 equal frames; frame i is the tree seen from direction (sin(i·60°), 0, cos(i·60°)), trunk
centred, base at the bottom. `star_card` builds 6 vertical cards through the trunk at i·60° (card i
maps to frame i, u = (i + u)/6); all draw at once and nothing faces the camera. `tree.wgsl` places
them with the baked instance transform (which carries each tree's yaw and size).

Sheets for the level's species come from `tools/levels/trees/512/`, others from `textures/`
(`sheet_source`). The settings (params, seed, snow share) for every shipped tree live in
`gameTrees` in `crates/models/data/tree_lab.json`; `tools/export_tree_atlases.sh [height]`
re-renders the `textures/tree*` sheets in headless Chrome.

## Snowy versions

Under the snow weather each species draws its snowy twin (`trees::SNOW_TREES`: spruce, young
spruce, birch, alder, rowan, scrub; `dusted_spruce` turns plain when snow is off, `snow_kind`). The
swap is per layer in the viewer (`tree_layer_of[snow][kind]`), so the bake is unchanged. The GPU
sheet array holds only the current season's sheets (`season_sheets`), rewritten on a snow toggle.
The snowy sheets
come from the "Snowy …" presets in `crates/models/data/tree_lab.json`
(`tools/export_tree_lods.sh`).

## Tree Lab (procedural tree playground)

`tools/tree_lab.html` is a browser page (run `tools/build_labs.sh`, then open the file; three.js
from CDN) for designing procedural trees: recursive tapered branches with alpha-cut leaf cards,
sliders for trunk, branching, growth and leaves, presets and seeds. The generator, snow, leaf and
bark art, slider ranges, presets and game tree table are Rust (`crates/models/src/trees.rs`,
`crates/models/data/tree_lab.json`, exposed by `crates/labs/src/trees.rs`); the page paints the
canvases, previews, renders the sprites and exports. Every preset and game tree must fit the slider ranges (a test
checks it), else touching that slider jumps the tree to the slider's end. It exports a `.glb` mesh or a transparent
side-on PNG.

Beside the real tree it shows the star version, rebuilt on every change (`buildImpostor`): N
(slider, default 6) transparent renders taken evenly around the tree, each on a double-sided card
facing the direction it was shot from, all crossing at the trunk. `?preset=<name>` opens a preset
and `&render=1` hides the star version and sway, for headless screenshots. The Welsh-forest
presets (Sitka spruce, young spruce, birch, rowan, alder, roadside scrub) were tuned against a
Hafren Forest roadside photo. The Snow section adds snowy leaf cards (`paint_snow`, the same pass
the shipped snow sheets use) and low-poly snow clumps on every twig (`snow_mesh`); the snow
presets (snow-laden, young and dusted spruce, snow-bowed birch) were tuned against a photo of a
snowy Nordic forest road. A tree's height for the bake is `TREE_HEIGHT` in
`crates/bake/src/build.rs`; `tools/tree_low_reach.py` prints how far each sheet spreads near the
ground, for the level editor lab's `KINDS`. A single preset's sheet can be re-rendered by
`--dump-dom`-ing the lab headless with `?preset=<name>&atlas=1` and decoding the data URL in
`<pre id="atlasOut">`.

## Ground Cover Lab

`tools/groundcover_lab.html` (open the file directly, after `tools/build_labs.sh`; `PRESETS`,
`tuftMaterial` and a thin `buildTuft` live in `tools/groundcover_tufts.js`, shared with the level
editor lab) designs grass, heather and rush tufts. The geometry is the game's own
`terrain::placement::build_tuft` / `build_far_bush`, called through `crates/labs/src/tufts.rs`
(`LABS.tuft` / `LABS.far_bush`), so a seed's tuft matches the game's.

- **Tufts** are opaque, untextured, vertex-coloured triangles: each blade is a strip of quads up a
  bending centre line closed by a tip triangle (`add_blades`). The lab previews them as one
  instanced field round a car-sized box, with wind sway and a shrink-to-nothing distance fade, and
  shows triangles per tuft and in range. "Download tuft .glb" exports one tuft.
- **Shape "bush"** builds a mound instead (`add_bush`): a lumpy low-poly dome shaded base to tip.
  With `leafy: true` it is the leafy bush (`add_leafy_bush`): a jagged dome plus `spikes` leaf
  triangles near, a smaller dome with no spikes far (`build_far_bush`). Its leaf clumps are drawn
  by the fragment shader (`cover.wgsl` `cells`: nearest of one random point per cell over the 8
  nearest cells). `?bushcompare=1&view=near|far` shows old and leafy bushes side by side.
- In the game every bush, leafy or not, stands at the lowest ground under its rim
  (`props::Bush::on_ground`), so on slopes they sink in instead of showing their underside, but never by
  more than a third of their height (`SINK_LIMIT`), so steep banks still look full.
- "Flowers per tuft" perches small flat triangles on blade tips (`addFlowers`).

The game builds one mesh per ground-cover layer from the level's `coverKinds` recipes
(`viewer/layout.rs` `tuft_meshes`, plus a far mesh for bushes). The Hafren presets were matched to Street
View photos of the Hafren Forest roadside; `?scene=hafren` lays them all out in bands off a
single-track road (`MIX`).

## Level Editor Lab

See [level-editor.md](level-editor.md). Its Welsh tree sheets in `tools/levels/trees/` come from
the tree lab's "Download star atlas".
