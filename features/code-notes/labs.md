# Code notes: `crates/labs`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/labs/src/aero.rs`

- `aero_kit`: The kit fitted to a body (`tris`: nine numbers a triangle), as `[{piece, positions, normals, color}]`.

## `crates/labs/src/ground.rs`

- `NearRoad`: The road nearest a point, searched without a distance limit.
- `sample`: Index of the road sample the nearest segment starts at.
- `t`: Where along that segment, 0 to 1.
- `new`: `json` is `{roads, gravelPatches}` as the editor saves them; an empty `heightmap` means flat ground.
- `samples`: Road samples, 8 numbers each: x, z, half-width, height, tarmac, chain, segment, metres along the chain.
- `junctions`: Junctions, 3 numbers each: x, z, half-width.
- `grid`: A (n+1) x (n+1) window of vertices, row by row from (x0, z0): the heights, then how far each is beyond the road's edge (1000 with no road near).
- `NO_ROAD_M`: How far off a level with no roads pretends its road is, so a log pile stays where it was placed.
- `polygon_distance`: Signed metres from (x, z) to a polygon's edge, negative inside; `xz` is x, z pairs.

## `crates/labs/src/models.rs`

- `LabModel`: Flat triangle arrays; `normals` and `uvs` are empty for models that have none (spectators).
- `build_building`: One building as the game bakes it; `l`, `w`, `h` (metres, optional) come from a map footprint.
- `atlas_pixels`: The shared building atlas as RGBA bytes, `atlas_width()` x `atlas_height()`.
- `spectator_crowd`: A crowd merged into one model. `roots` holds 16 numbers per person (a column-major 4x4, e.g. three.js `Matrix4.elements`), `seeds` one seed each. `opts_json` is `{limbless, pose, rain, marshals}`.
- `LabRng`: The generators' seeded random numbers, for pages that place people the same way the models are seeded.
- `build_farm_building`: One farm building at LOD `detail` (0 full, 2 coarsest).
- `build_farm`: A whole seeded farmstead merged into one model at LOD `detail`.
- `farm_layout`: The seeded farmstead's layout as JSON: `{style, slots: [{x, z, yaw, kind}]}`.
- `build_crop`: A crop plot over the polygon `pts` (flat x, z pairs, as the level's `plots[].pts`), rows along compass `rows` degrees, at LOD `detail`.

## `crates/labs/src/props.rs`

- `LabProps`: Triangle lists as flat arrays: solid parts carry colours, netting does not (the page tints it).
- `fence_meshes`: Every fence and hedge in `lines_json` (`[{kind, pts: [[x, z], ..]}, ..]`), standing on the ground and skipping spans near a road.
- `log_pile_mesh`: The `index`th roadside pile of the level as the game builds it, for the save's (x, z).
- `log_pile_footprint`: The same pile from above: `[x, z, rot, length, width]`, `rot` being the logs' direction and x, z where it stands after being kept off the road.
- `leaf_texture`: The leaf noise as 32x32 RGBA8 pixels.
- `net_texture`: The stock netting as 16x128 RGBA8 pixels (row 0 is the top).

## `crates/labs/src/shops.rs`

- `(module)`: Shops and rally start lines for the labs and the editor: the game's own generators flattened into arrays for three.js. Sign text is not drawn here: `texts` lists where each label goes, and the page paints it.
- `LabScenery`: One shop or start line: triangle arrays like `LabModel`, plus `texts` and `info` as JSON strings.
- `texts`: `[{text, color, w, h, p: [x, y, z], q: [x, y, z, w]}]`, the labels to draw.
- `shop_catalogue`: `{palettes: [name], styles: [{id, label}]}` for the lab's drop-downs.
- `shop`: A shop from `seed`. `opts_json` is `{pal, size, sign, bunting, style, noPad}`, every key optional.
- `start_line`: A start line from `seed`. `opts_json` is `{width, len, arch, event}`; `info.ads` has each sponsor's colours, font, emblem and tag so the page can paint adverts.

## `crates/labs/src/lib.rs`

- `synth_config`: The engine underneath the sound lab's sounds is built by the game's own function, compiled in from its source.

## `crates/labs/src/sound.rs`

- `SoundLab::drive`: `rows` is a JSON list of catalogue rows as edited on the page; the driving sounds use these and a row left out is silent. Every wheel gets the same input, and below 1 m/s a slide is the tread spinning on the spot.
- `SoundLab::render`: Stones, hits, falling trees and scraping step here, since the game steps them as time passes.
- `SoundLab::hit`, `scrape`, `fell`, `car_noise`: What the Crash panel's buttons call. They go through the game's rules, so the page can't sound different from the game. `scrape` goes on until `scrape_end`.
- `car_noises`: Walks a still car through the moment that makes each noise, because the rules hear changes, not events.
- `take_rows`: The first call also lowers Master to `master_slider_top_db`, so the limiter works as it does in the game.
- `SoundLab::hold`: A held row uses the second car's first layer, so it sounds over the driving mix.
- `SoundLab::play`: `gain_db` scales the row's `gain`, as `Audio::play` does.
- `SoundLab::measure`: `[peak, average, seconds]` of a row on its own: a shot over its audible length, a layer (a row with `amp`) once it has settled. A layer ignores `gain_db`.
- `SoundLab::measure_engine`: The same three numbers for the car's engine alone at full throttle, the level the other sounds are judged against.

## `crates/labs/src/sounds.rs`

- `layer`: The game's `driving.rs`, `rolling.rs` and `skids.rs` ask `super::sounds` for their rows; in the lab that is this module, holding the page's edited rows.

## `crates/labs/src/stage.rs`

- `roads`: The game's own road graph, stage builder and racing line, compiled in from its sources: the `game` crate itself can't build for the browser (its physics is C++).
- `new`: `json` is a level save; its heights decide, as in the game, where a start or finish line can go.
- `roads`: Every road sample, 3 numbers each: x, z, half-width; a NaN triple between separate roads.
- `build`: Builds a stage of about `length_m` from a random straight start drawn by `seed`; false when none is found.
- `centre`: The stage's road centre, 3 numbers a sample: x, z, half-width.
- `line`: The racing line for these settings, 2 numbers a point.
- `line_settings`: The game's own margin, sweeps and shortness for the ghost's line, in the page's slider order.
- `corridor_m`: How far along the route either side a line point's corridor reaches.
- `line_checks`: The racing line's sharpest turn between neighbouring points in degrees, and its least room to the stage road's edge in metres.
- `times`: Seconds a generic car takes along the road centre and along the racing line, both on flat ground.

## `crates/labs/src/trees.rs`

- `part`: Part 0 is bark, 1 leaves, 2 snow.
- `stats`: `[branches, leaves, snow clumps, reach from the trunk, highest point, size x, size y, size z]`.
- `tree_data`: `{params, shapes, leafShapes, extra, presets, gameTrees}`.

## `crates/labs/src/tufts.rs`

- `leaf`: uv.x: positive scales the shader's blocky leaf noise, negative asks for round leaf clumps, 0 is a plain blade.
