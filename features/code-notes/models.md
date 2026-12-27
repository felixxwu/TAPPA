# Code notes: `crates/models`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/models/src/adverts.rs`

- `(module)`: Sponsor adverts (fence banners and gazebo valances) as the designed pictures, packed into the right half of the shared building atlas. A picture is found by seed, sponsor name and shape; a sign with no picture is drawn as flat colour with its name as a text marker.
- `PICTURES`: The restored pictures in `models/start_lines/adverts/`, one per seed, sponsor and shape; each file name carries the same key. They are compiled in, so the labs and the bake paint the same atlas. Only `paint` may use the picture bytes: the game never calls it, so the linker leaves them (about 630 KB) out of the game.
- `COLUMN_X`: The advert column starts this far in: just past the strip half, with a gutter.
- `COLUMN_W`: The widest picture the column holds; wider pictures are shrunk to it.
- `GUTTER`: Blank pixels kept around each picture, so filtering never blends one picture into the next.
- `Placed`: A picture in the column: its key, its shape (width over height in its own pixels) and its cell after any shrinking.
- `decode`: Reads a PNG as RGBA pixels. The pictures are RGBA, 8 bits a channel.
- `shrink`: Box-filtered downscale, so a shrunk advert keeps its colours and edges instead of picking single pixels.
- `PLACED`: Every picture in `PICTURES` order, stacked down the column from the top. Worked out at compile time from the PNG headers (`place`), so `cell` never decodes a picture while the game dresses a line.
- `header_u32`: A big-endian number in a PNG's header: the width is at byte 16, the height at 20.
- `cell`: The atlas cell of the picture for `sponsor` on `seed`, if one was drawn at this shape (within 1%).
- `paint`: Decodes every picture, shrinks the wide ones and copies them into the atlas's right half; the strips are painted first and stay in the left half.
- `the_pictures_fit_the_advert_column_without_overlap`: Every cell is inside the right half and the atlas's height, and no two cells share a row.
- `an_advert_is_painted_upright_in_its_cell`: The restored pictures are the right way up; a copy flipped vertically would fail this.

## `crates/models/src/aero.rs`

- `(module)`: Bolt-on aero kits (rear wing with struts and end caps, front splitter) built to fit a car's body: the wing's feet stand on the surface under them and the splitter follows the shape of the nose. Car space: +x right, +y up, -z forward. Shared by the aero lab and the game.
- `PIECES`: The kit's pieces, in the order `build` returns them.
- `SINK`: How far a foot sinks into the panel under it, so no gap shows on a curved surface.
- `LIP_DROP`: The furthest a lip's underside reaches down for the body, so it overhangs a tailgate or pickup bed without walling it off.
- `Body`: The car body as bare triangles, nine numbers each.
- `crossings`: Every place the body meets the line through `at` parallel to `axis`, in no order.
- `column`: Every height the body crosses at (x, z).
- `cast`: The furthest along `axis` (towards `sign`) the body reaches on the line through `at` parallel to that axis.
- `top`: The height of the body's upper surface at (x, z).
- `nose`: The foremost point of the body at (x, y): the lowest z.
- `solid`: Appends one closed solid, turned so its faces point outwards, with flat normals.
- `loft`: A skin over rings of the same length, closed at both ends.
- `bar`: A strut: a bar `thick` across through `path`, `depth.0` long (front to back) at its foot and `depth.1` at its head. `top` tilts its last face to run along (y, z).
- `bar`: Across the bar in the car's side plane.
- `Wing`: Where the wing sits: its cross-section at any point across the span, `s` from -1 (left tip) to 1 (right tip).
- `height`: Height of the wing's middle at the strut line, unused when it lies on the body.
- `ring`: A wing that lies on the body hangs from its front edge; a raised one turns about its middle.
- `ring`: The underside of a lip drops to the panel below it.
- `faces_at`: The underside and top of the cross-section at `s`, at distance `z` along the car.
- `one_piece`: A wing and its two uprights as one skin (the Charger Daytona's): the uprights turn into the wing through rounded corners. The wing's `span` is the width between the feet; `struts.spacing` and the end caps are not used.
- `one_piece`: `half` is the feet; `top` is where the leaning uprights' lines cross the wing, and `trim` how far the corner starts short of that.
- `one_piece`: The cross-section at (x, y) of the side-on outline, heading (tx, ty); `k` turns it from upright (0) into wing (1).
- `one_piece`: `v` runs outwards from the upright and upwards from the wing.
- `splitter`: Tipping the plate about the line where it meets the nose; positive lifts the front edge.
- `splitter`: The nose at each station: the foremost bodywork in the band just above the plate.
- `kit`: Car `id`'s kit as the aero lab saved it; null for a car without one.
- `build`: The kit `kit` (a car's entry in `aero_kits.json`) fitted to `body`: one mesh per entry of `PIECES`.
- `build`: Where each strut's head ends up once it leans in towards the other.
- `build`: A swan neck rises in front of the wing and hangs it from above.
- `wedge`: A block car whose deck is at y = 1 and whose nose is a point: further back the further from the middle.
- `a_lip_hanging_over_a_drop_does_not_reach_down_to_it`: A deck at y = 1 that ends at z = 0, with a floor far below behind it.
- `a_blended_wing_is_one_piece_from_the_body_to_its_full_width`: The uprights end where the wing's corners start.
- `leaning_struts_in_narrows_their_heads_and_not_their_feet`: The widest the struts are near the body and near the wing.

## `crates/models/src/bin/bake_buildings.rs`

- `(module)`: Bakes a level's `buildings`, `farms`, `shops` and the spectator figures into <level>.buildings.bin (one triangle mesh each) and tools/levels/buildings_atlas.png. Usage: cargo run -p models --release --bin bake_buildings tools/levels/hafren_5km.json [out_dir] With out_dir, both files go there instead of beside the level and into tools/levels.
- `META`: Header JSON keys copied from a level building, in this order.
- `check_placed`: The game refuses to load a level whose building has no position or size, so the bake stops here and names the entry, before writing anything.
- `main`: UVs are written as they are, unlike positions, which are rounded to 3 decimals: that rounding would move an advert's edge by up to four texels.
- `main`: Each farmstead is one entry (one draw): its parts stand at their own heights in the mesh, and the header lists their footprints for the colliders.
- `solids`: The boxes a car hits, written only where one box over the footprint would be wrong (open-sided buildings and small farm things) and for every shop. They come from the generators, so change them with the mesh.
- `main`: Shops (`shops[i].model`) are baked without their ground pad or sign text, which the game draws itself.

## `crates/models/src/bin/farm_layout.rs`

- `(module)`: Prints a farmstead's layout for a seed as JSON (courtyard polygon, road, buildings with their footprints), for tools/geo/add_farms.py. Usage: cargo run -p models --release --bin farm_layout <seed>

## `crates/models/src/buildings.rs`

- `(module)`: Procedural Welsh-valley buildings as single low-poly meshes, plus the one painted atlas every building, shop and start line samples. The atlas is `ATLAS_W` wide: the left `STRIP_W` columns hold the strips, the right half the sponsor adverts (`adverts`). A port of the old `tools/buildings.js`: the same seed gives the same model and the atlas has the same pixels.
- `STRIP_W`: Width of the strip area: the left half of the atlas, where every strip is painted.
- `ATLAS_W`: Width of the whole atlas image, twice `STRIP_W`. UVs are fractions of this, so strips keep their texels when the image widens.
- `Cell`: A rectangle of atlas pixels, from its top-left corner.
- `cell_uv`: The UV at `fu` across a cell (0 at its left) and `fv` down it (0 at its top), half a texel in from the edges so filtering never reads the next cell.
- `detail`: Cut-out pieces in the "detail" strip: x, y, w, h in pixels.
- `strip_uv`: UV of a point `um`, `vm` metres along a strip (V counts from the bottom of the strip).
- `detail_uv`: UV of the centre of a detail cell (`"white"` is a plain white cell for untextured parts).
- `Atlas`: --- atlas painting ----------------------------------------------------------------------
- `Canvas`: A stand-in for the browser's 2D canvas with only what the atlas needs: rect fills with alpha, vertical gradients, one polygon clip.
- `rect`: Fills a rect, twice when it crosses the right edge so the strip tiles horizontally.
- `paint_atlas`: Paints the whole atlas: a stack of horizontal strips, each 16 m wide (wraps in U) and 8 m tall (V never wraps).
- `sash`: Chain-link mesh for shop fences: wires on a transparent strip, an 8 px diamond repeat so it tiles along and up.
- `sash`: Crop textures: light and nearly neutral, since a crop's colour comes from the vertex tint; each has its own repeating marks.
- `sash`: Sown soil for seeded crop plots, in the free space below the detail cut-outs: a drill of pale seeds every 0.5 m.
- `sash`: Fine per-pixel grain so flat colours don't read as plastic.
- `V3`: --- mesh building -----------------------------------------------------------------------
- `Builder`: Collects flat-shaded triangles. Faces are UV-mapped by projecting onto their own (a, b) axes in metres. `poly` cuts a face at every 16 m of `a` (where the strip repeats), because one triangle spanning the repeat would show the strip squashed and mirrored.
- `tint`: Colour multiplied into the faces added next; `None` is white.
- `poly`: `pts`: convex polygon, counter-clockwise seen from the front; `a` is the surface's right, `b` its up.
- `decal`: A cut-out from the detail strip (door, window...) laid 2 cm proud of a wall.
- `flat`: One upward-facing triangle on the plain white atlas cell, so its vertex-colour tint is all that shows.
- `append`: Adds another builder's faces turned by `yaw` about Y and moved to (x, y, z).
- `finish`: Bakes sun shading (`sunlight`) into vertex colours, for unlit materials, as if the model isn't turned; see `Mesh::lit_at_yaw`.
- `gabled`: A gabled box: ridge along X, footprint W x D centred on (ox, 0, 0), walls H high, ridge `rise` above the eaves.
- `gabled_roof`: The two roof slopes (and their fascia boards) of a gabled box, without walls.
- `front`: Puts a door/window centred at x on the front wall (z = +D/2).
- `Size`: Optional footprint from the map: `l` length along the ridge, `w` depth, `h` eaves-ish height, all metres.
- `build`: Builds one building of a named type, ridge along X, centred on the origin at ground level. `None` for an unknown type.

## `crates/models/src/crops.rs`

- `(module)`: A crop plot as one merged mesh: tilled soil with rows of plants, for any convex polygon and row direction (the level's `plots`). Uses the building atlas's white cell and vertex colours, so a plot is one material and one draw; `detail` 0..=2 gives its LODs.
- `CROPS`: "Empty" is bare tilled soil; "Seeded" has a grown crop's rows, sown but bare, for any crop still growing.
- `LOD_ERRORS_M`: Largest error against full detail, in metres, of detail levels 1 and 2. Level 1 makes each plant one simple shape (leaves and ears ~0.15 m, so from 85 m at 65 degrees); level 2 replaces plants by a solid strip per row (~0.3 m, from 170 m).
- `ALLEY_M`: Bare soil between one pair of rows and the next.
- `DRILL_M`: Width of one repeat of the seed drills in the atlas.
- `gap`: Distance between rows and between plants along a row (metres), height and colour of the crop.
- `texture`: The atlas strip holding a crop's repeating texture.
- `tri`: A triangle facing away from `inside`, textured from the atlas strip `tex` (tinted by the builder's colour).
- `face`: A triangle with outward normal `n`, its texture laid on the face's own plane in metres.
- `cone`: A `sides`-sided cone of base radius `r` and height `h` standing on (x, y, z), its tip leaning by `lean`.
- `leaf`: A flat leaf, seen from both sides, from a base `w` wide at `p` to a tip `out` along compass angle `turn` and `up` higher.
- `plant`: One close-up plant of `crop`, about `h` tall, standing at `p`.
- `plant`: Wheat and oilseed rape: a tuft of stalks, ending in ears or flower heads.
- `strip`: A box lying from `a` to `b`, `w` wide and `h` high, standing on the ground at height `ya` under `a` and `yb` under `b`.
- `row_strip`: A strip along a row from `a` to `b`, cut into pieces that each follow the ground.
- `drill`: A line of seed from `a` to `b` lying on a ridge: one drill's width of the sown soil texture.
- `soil`: The soil sheet over the polygon as rings of triangles from its middle outwards, so it can follow the ground.
- `soil`: Every triangle lays the texture the same way round, or the rings show up as circles in it.
- `span`: The parameter range along direction `d` where the line `n.x = o` lies inside the convex polygon.
- `build`: One plot of `crop` over the convex polygon `pts` (metres, x east, z south), rows running along compass `rows_deg` (0 north, 90 east). The mesh is centred on the polygon's middle, so it sits at the plot's centroid; `ground(x, z)` is the terrain height there (centred coordinates) relative to the middle, and the mesh follows it. `None` for an unknown crop, fewer than 3 points, or a polygon with no area (collinear points).
- `build`: Row shades, plant places with their heights, and plant shapes each have their own random sequence, so a field doesn't change colour or shuffle its plants when its level of detail switches.
- `build`: Close up, wheat and rape are tufts of stalks over a lower solid strip.
- `each_row_keeps_its_shade_and_each_plant_its_place_at_every_level_of_detail`: A cabbage's tip is the only high point shared by all six sides of its cone; outer leaf tips, and the points `Builder::poly` adds where it cuts a triangle at a texture repeat, are used fewer times.
- `build_with_lods`: The mesh the game draws: full detail with the coarser levels appended, and each of those as (first vertex, vertex count, error in metres). A level identical to the one before it is left out, so "Empty" and "Seeded" plots have none, and wheat and rape have one.
- `seed_drills_sample_only_below_the_cut_outs`: The detail strip lies above the soil strip in the atlas, so a larger v than soil's whole strip.

## `crates/models/src/farms.rs`

- `(module)`: A farmstead as one merged mesh: farm buildings and props arranged around a yard at varied angles. Uses the building atlas and builder, so a farm is one material and one draw; `detail` 0..=2 gives its LODs.
- `LOD_ERRORS_M`: Largest error against full detail, in metres, of detail levels 1 and 2. Level 1 drops small parts (~0.15 m, so from 85 m at 65 degrees); level 2 drops legs, wheels, posts and chimneys (~1.1 m, from 620 m).
- `yaw`: Turns the building about Y; its front then faces (sin yaw, cos yaw).
- `Rect`: A turned rectangle on the ground: half length along local X, half depth along local Z.
- `Layout`: A courtyard (a star-shaped ground polygon round the origin) with its buildings facing in and a road leading out of it.
- `entrance`: The strip kept clear from the road's mouth to the courtyard's centre.
- `road_rects`: The road as one turned rectangle per segment.
- `footprint`: Footprint of a farm building: length along its ridge (X) and depth, metres.
- `overlap`: Whether two rectangles, each grown by `margin`, touch.
- `layout`: A seeded farmstead: a courtyard whose shape depends on the style, a road leaving it, and buildings round its edge facing in.
- `build`: The whole farmstead merged into one mesh.
- `Part`: One building of a placed farmstead: `x`, `z` from the farmstead's origin, `rot` the ridge direction on the map, `dy` how far its base sits above the origin's ground.
- `build_farmstead`: A level's farmstead as one mesh (one draw), each part standing at its own height, and each part's tallest point.
- `build_building`: One farm building or prop on its own, centred on the origin with its front facing +Z.
- `noise`: Smooth value noise in 0..1, one lattice cell per 1/`freq` metres.
- `gravel_colour`: The game's gravel (`terrain.wgsl` `gravel`) as one flat colour: a rutted road when `half_w` > 0 (`a` is metres from its centre), else an even pad with moss towards `edge` (0..1).
- `ground`: The courtyard as a gravel pad (rings of cells round its centre) and the road as a gravel strip, both just above the terrain.
- `SKIRT_M`: How far a building's walls reach below its base, so ground that dips under it never shows a gap.
- `skirt`: Hidden walls under a building, down to `SKIRT_M` below its base.
- `ring`: A round wall of `segs` faces, radius `rad`, from y0 to y1.
- `cone`: A cone of `segs` faces from radius `rad` at height `y` up to a point at `top`.
- `lean_to`: A single-slope roof over a W x D footprint: low (`hf`) at the front, high (`hb`) at the back, open or walled.

## `crates/models/src/lib.rs`

- `Mesh`: Every generator returns one of these: flat triangles (3 vertices each, no index), one entry per vertex. `nrm` (3 floats per vertex) and `uv` (2 per vertex) stay empty when a generator has none (spectators). `col` is 3 floats per vertex, baked colour and sun shading.
- `sunlight`: How brightly the one baked sun lights a face with this normal (0.65 in shade to 1 facing it). Every baked model uses it.
- `lit_at_yaw`: Moves the baked sun shading to where it belongs once the model stands turned by `yaw` about Y, so all models are lit from the same side of the world. Positions and normals stay unturned.
- `Rng`: The small seeded generator (mulberry32) every model JS file used, so a seed gives the same numbers as before.
- `next`: Next value in [0, 1).

## `crates/models/src/prims.rs`

- `(module)`: The three.js pieces the shop and start-line generators were written with (boxes, cylinders, extruded outlines, group transforms), and the flattening the old bake did to them: sun shading, atlas UVs, text markers. Shared by every generator that builds from parts.
- `parse`: A colour string as three.js reads it: `#rgb` or `#rrggbb`, channels 0..1.
- `shade`: three.js `Color.multiplyScalar(k).getHexString()`, which truncates each channel rather than rounding. Channels are clamped to 0–255 first, so a brightened light colour stops at white instead of wrapping to dark.
- `shuf`: Fisher-Yates in the same order as the old `shuf`.
- `mul`: --- transforms (column-major, as three.js) -------------------------------------------------
- `compose`: Position, Euler XYZ rotation and uniform scale as one matrix.
- `group`: A group standing at (x, y, z) turned `ry` about the vertical, inside `parent`.
- `look_along`: Rotation that points a box's local +z along `dir` with y kept upright, as `Object3D.lookAt`.
- `compose_look`: A box rotated to look along `dir` is placed with this matrix instead of Euler angles.
- `world_quat`: Rotation of a world matrix as a quaternion x, y, z, w (scale divided out).
- `V`: --- geometry (non-indexed, as `toNonIndexed` leaves it) ------------------------------------
- `box_geo`: A box with the face order three.js uses (+x, -x, +y, -y, +z, -z); a face's `mat` is its index, so a six-colour box can be coloured per face.
- `cylinder_geo`: three.js `CylinderGeometry` with one height segment, capped; `ConeGeometry` is `radius_top` 0.
- `Outline`: --- outlines: the shape, its triangulation, and the shapes' extrusion ------------------------
- `Outline`: A 2D outline built like a three.js `Shape`: straight and quadratic segments, optionally closed.
- `quad_to`: A quadratic curve sampled at 12 steps, as `Shape.extractPoints(12)`.
- `triangulate`: Clockwise points with no repeated end point, and the triangles that fill them (indices into the points).
- `extrude_geo`: The outline extruded along z by `depth` and centred on z, as `ExtrudeGeometry` (no bevel) then `translate(0, 0, -depth / 2)`.
- `shape_geo`: The outline as a flat sheet facing +z, as `ShapeGeometry`.
- `Node`: --- ear clipping, ported from the earcut three.js ships (outlines without holes, under 80 points) ---
- `clip`: ponytail: the second filter-and-retry pass of earcut is kept; its last-resort passes (cure self-intersections, split) are not, no outline here needs them.
- `Text`: A label the game draws as its own 3D text: where it sits, which way it faces and how big.
- `emit`: Adds a mesh at world matrix `world`; vertex `mat` picks its colour. `chain` is the panel's position and yaw, for its see-through atlas cell.
- `emit`: normal matrix is the transposed inverse of the upper 3x3: multiply by the transpose of `inv`
- `emit_picture`: A plane that shows a picture cell: each vertex takes the cell's UV from where it sits on the plane, so the picture's top-left lands on the plane's top-left. Its colour is the sun shading only, so the picture keeps its colours. UVs are not rounded to 3 decimals like positions: 0.001 of the 4096 px atlas is four texels, enough to shift a picture's edge.
- `bx`: The part builders below mirror the old `box`, `cyl` and `tbox` helpers: size, position, colour, then optional Euler rotation.

## `crates/models/src/shops.rs`

- `(module)`: Seeded roadside car shops and tuning garages, flattened into the one mesh the game draws; port of the old `tools/shops.js`. Signs carry no baked text: each becomes a marker in `Shop::texts` that the game (or a lab) draws as its own label.
- `STYLES`: Style ids with their lab labels, in the order the seed picks from.
- `bounds`: Left, right, back, front and wall height of the building body, rounded to centimetres.
- `layer`: A flat panel whose front face sits `f` metres off the wall; layers on one wall are 6 cm apart so the depth buffer can tell them apart.
- `roof`: Roof over a w x d footprint whose walls end at height y; the ridge runs front to back so the gable faces the forecourt.
- `Slot`: A front-wall element, laid out left to right and squeezed to fit.
- `front`: Lays the slots out along a front wall and returns where the door ended up, so a doorstep can go under it.
- `lean_to`: A sloping lean-to against one side wall: falls from `high_y` at the wall to `low_y` at the outer posts.
- `A`: What a style reports back for the signs, pad and yard.
- `A::no_posts`: The fascia board stands on the roof edge itself (the showroom's parapet, the cabin's canopy) instead of on two posts bracketed to the wall.
- `A::bunting_at`: Half-spacing and height where the bunting is tied to the front, for a front that is not a full rectangle; unset means just inside the top corners. A Nissen hut's corners are open air, so its strings hang on the curve at 0.7 of its half width and height (0.7² + 0.7² < 1, so inside the ellipse).
- `part`: A part on show: a pallet, crate or frame as `makePart` drew it, in the shop's yard.
- `farm_gate`: A galvanised five-bar farm gate hung on a post, swung open by `open` radians.
- `bunting`: A sagging line of pennants between two points.
- `board`: The fascia or pole board: a trim-coloured box with an accent face, plus a marker for the sign text.
- `ink_on`: The lettering colour for a sign on `paint`: dark on light, cream on dark. The palette trim is not used because it vanishes on some accents (cream on yellow).
- `fence`: One run of yard fence between two points; `kind` picks the construction.
- `build`: Builds a shop from `seed` at the origin, front towards +z.

## `crates/models/src/spectators.rs`

- `(module)`: Procedural low-poly spectators: abstract faceless peg figures built from a handful of primitives, modelled once at 1.75 m and scaled per person, with random clothes, hats, body shape and pose. A port of the old `tools/spectators.js`. The primitives follow three.js (r128) vertex for vertex, so a seed gives the same people as before.
- `expand`: --- three.js primitives, non-indexed, in three's vertex order ---------------------------------
- `box_geo`: (u, v, w axes), u direction, v direction, plane width, height, depth
- `sphere`: A dome: the top `cover` of a sphere, `w` segments around and `h` rings.
- `M4`: --- matrices (column-major, like three.js) ----------------------------------------------------
- `quat_from_y`: Rotation taking +Y onto `to` (a unit vector).
- `spectator`: Appends one person into `out`, placed by `root` (a column-major 4x4: the person's transform, 16 numbers).
- `spectator`: Hats and hair are low-poly domes around the gem-shaped head; sized well past it so no head corner pokes through their flat faces.
- `POSE_NAMES`: The poses a person can be given. Only `camera` (a phone at chest height) and `umbrella` (a rain umbrella) change the limbless figure, since it has no arms; the others stand as `stand` does.
- `scale_root`: `scale` uniformly (the baked people are modelled at 1.75 m and scaled to their height).

## `crates/models/src/start_lines.rs`

- `(module)`: Seeded rally stage starts (arch, start control, gazebos, tape, sponsor adverts), flattened into the one mesh the game draws; port of the old `tools/start_lines.js`. The road runs along z and cars leave towards -z. Fence banners and gazebo valances show their sponsor's picture from the atlas (`adverts`) when one exists for the seed; other signs are flat colour plus a text marker.
- `SEEDS`: The seeds the game bakes (road 7 m wide, 50 m zone); each rally end draws one of these.
- `Sponsor`: A sponsor's advert identity, seeded once for `seed`; `seed` and `name` find its picture in `adverts`. The lab draws it onto a canvas; the game uses the name and colours only where no picture exists.
- `sponsor_face`: A sponsor's sign on a `w` by `h` plane: its picture when `adverts` has one at that shape, otherwise its flat colour with the name as a text marker. A picture carries its own name, so it gets no marker.
- `Ground`: The ground's height at (x, z), relative to the road under the middle of the line.
- `under`: The ground under point (x, z) of the object placed by `m`.
- `highest`: The highest ground under `feet`: the level an object with several feet stands at, so none of it is buried.
- `Face`: A sign face: a flat colour, with the text (and its colour) the game draws on it.
- `ink_on`: The text colour for a sign painted `paint`: dark on the light canopies, white on the rest.
- `sign2`: A sign readable from both faces: two planes back to back.
- `gazebo`: A pop-up gazebo whose open front (+z) faces the road, with a sponsor name on the front valance.
- `gazebo`: Legs reach down from the level canopy to the ground under each.
- `arch`: The start-line arch spanning the road, with the event banner hung from it.
- `arch`: Tilted so both ends of the tube sit on their own ground.
- `arch`: At most as many rungs as on the longest post of a flat line, so the vertex count has a ceiling.
- `board`: A post-mounted square board; time-control boards are plain colour, others carry text.
- `START_CLOCK_TEXT`: The start clock and start lights stand at the roadside facing the arriving car (+z). What the start clock's face says when baked; the game swaps it for the countdown while one runs and for GO while the stage is driven (`Game::start_clock_text`).
- `flag`: A feather flag: pole plus a tall banner curving off it.
- `FLAG_REACH_M`: The room a flag needs round its pole along the road: its banner can point either way.
- `turned_off_the_tape`: A flag whose banner would reach the tape or the fence banners `FLAG_TO_TAPE_M` behind its pole is mirrored to point at the road instead. It draws nothing from the seed, so the rest of the line stays the same.
- `nearest_clear`: The spot along the road edge nearest `z` that is in none of the `taken` stretches; `z` itself when it is free. It draws nothing from the seed, so moving a flag never changes the rest of the line.
- `tape`: Red and white tape strung between stakes along the crowd line, from z0 to z1 at x.
- `tape`: The tape runs straight from stake to stake. A run whose z1 is not past z0 (a short zone where a gap is larger than the road) draws nothing, so no stakes stand outside the zone.
- `banner`: A wire-mesh site fence panel with a sponsor banner on its face.
- `portaloo`: Blocks under the low side.
- `arch`: "truss", "inflatable", "none", or empty to pick from the seed.
- `event`: Banner text; empty picks one from the seed.
- `outer`: How far from the road's centre the dressing reaches.
- `build`: One start line at the origin on flat ground, cars leaving towards -z.
- `build_on`: `build` with every object set on the ground under it.
- `build_on`: Behind where the car waits, so it never hides the start clock from the driver.
- `everything_in_the_line_stands_on_the_ground_given`: A slope never adds vertices: the game reserves the flat line's room.

## `crates/models/src/trees.rs`

- `(module)`: The tree lab's procedural trees (recursive branches, leaf cards, snow), whose renders are the game's star-tree sheets. The maths follows the three.js calls the old page made, so a seed still grows the same tree.
- `DATA`: Slider ranges, presets and the game's tree table, as the lab reads them.
- `Part`: Indexed triangles; `col` is only filled for leaves.
- `snow`: Unindexed, flat-shaded.
- `reach`: How far the tree reaches sideways from its trunk, and its highest point: what the star sheets are framed on.
- `Settings`: The lab's slider values; anything missing takes the slider's default.
- `rs`: A random number in [-1, 1).
- `build`: The tree `seed` grows with the lab's settings (`state` uses the slider keys).
- `build`: Leaves are always grown, then dropped when hidden, so the random numbers after them, and the snow clumps, stay the same.
- `build`: Snow lies in flat clumps on top of the twigs, which is what makes a laden tree read white from the side.
- `offset_hsl`: three.js `Color.offsetHSL`.
- `paint_snow`: Snow settles on upward-facing leaves, so flatter leaf cards are more likely to be painted white.
- `snow_mesh`: Each snow clump is a squashed, flat-shaded icosahedron stretched along its twig.
- `bark_streaks`: The bark texture's streaks on its 128 x 256 canvas: x, y, grey, width, height for each.
- `leaf_art`: A leaf card's art on a 256 px canvas, origin at the leaf's base, as SVG paths to fill and to stroke. Drawn in light greys so each leaf's own colour tints it.
- `leaf_art`: Everything but needles gets a midrib, darker on the filled leaves.

## `crates/models/src/suspension.rs`

- `Spec::engine_z`: Where the engine's middle sits along the car; decides whether an axle gets a propshaft or a transaxle.
- `Corners`: Front then rear, each left then right.
- `Corner::mount_moved`: How far a crash has pushed this corner's mounts.
- `Piece`: One tube, drum, slab or coil as posed: from `at` to `at + along`, with `u` and `w` across it. `u` cross `w` must point along the piece; the shader gets its third direction that way.
- `Point`: `t` is how far along its piece (0 to 1); `offset` and `normal` are in the piece's `u`, `w` and along directions, in metres.
- `Shape`: Depends only on the `Spec`, never on the pose, and its points name their piece by number. So a pose must not skip, add or reorder a piece.
- `Skin`: What the drawing methods add to: always the pieces, and the `Shape` too only when `Rig::shape` asks for it.
- `Underside`: The lowest body surface, and the lowest one well above the hub, on a 5 cm grid round an axle. Bodies are symmetric, so only the right half is measured.
- `Underside::tail`: How far back the body reaches at `x`; leaf springs end `LEAF_TAIL_GAP_M` short of it.
- `low`, `high`: A body mount kept above the car's floor, or below its bodywork.
- `hub`: A point on the upright: `inboard` metres in from the tyre's inner face. It steers and leans but doesn't spin.
- `twin_i_beam`: Each beam pivots past the car's middle, and the two are offset along the car so they cross without touching.
- `Side::spring`: One colour for a car's springs and calipers.
- `half_shaft`: `Skin::tube` turns about its own direction, which points left on the left side, so the spin is mirrored there to match the wheel.
