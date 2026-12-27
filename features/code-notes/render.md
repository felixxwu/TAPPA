# Code notes: `crates/render`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/render/shaders/blit.wgsl`

- `vs`: Fills the target whatever its size, nearest-neighbour, so a smaller logical frame scales up per axis.

## `crates/render/shaders/car_lamps.wgsl`

- `Flare`: The car's lamps: additive camera-facing flares. The light they cast is headlight.wgsl.
- `look`: core radius, halo, streak, depth bias in metres
- `(top level)`: pos: car-space centre and quad size; color: light colour and the way the lamp shines along the car's z (-1 head, +1 tail); level.x: brightness 0..1.

## `crates/render/shaders/car_shadow.wgsl`

- `shape`: xy footprint in metres, z soft edge in metres, w alpha
- `heights`: ground height at each grid point, row by row
- `CELLS`: SHADOW_CELLS in car.rs

## `crates/render/shaders/cover.wgsl`

- `(top level)`: Numbers laid out by params.rs: P[0] frame and snow, P[1] cover fade, P[3].w clock, P[6] world light, P[7] and P[8] fog.
- `bayer4`: Screen-door fade: the near and far tufts share one dither, so where one drops a pixel the other draws it.
- `SKY_AMBIENT`: The level has no light sources, so only the sky's ambient (the overcast panorama's mean colour) lights the tufts.
- `SNOW_FROST`: What tufts fade toward in the snow biome, so they read as frosted rather than green on white.
- `inside_a_car`: Whether a point is in one of the car body boxes at P[37] to P[48], which `Materials::set_body_boxes` writes. Such a vertex drops to the foot of its tuft.
- `CAR_CHECK_M`: Tufts farther from the camera than this skip the car check, so most of the grass pays nothing for it.
- `hash33`: A sin-free hash (Dave Hoskins' hash33): three random values per cell, cheap on phone GPUs.
- `cells`: Leafy bushes' clumps: the nearest of one random point per cell (distance, its brightness, how high on it we are). Points stay in their cell's middle half, so the 8 cells around `q` always hold the nearest one.

## `crates/render/shaders/cull.wgsl`

- `(top level)`: Five u32 per batch, laid out as a draw_indexed_indirect record; [1] is the instance count.

## `crates/render/shaders/effects.wgsl`

- `lamp`: Dust colour is already lit, so the headlights add a fixed share on top.
- `lamp`: Dust blobs stay opaque and dissolve with age (alpha carries the life fraction), so they need no sorting.

## `crates/render/shaders/gl_in.wgsl`

- `VertexIn`: What the GL variants of the level shaders read in place of storage buffers: the mesh vertex and the visible instance arrive as vertex attributes.

## `crates/render/shaders/headlight.wgsl`

- `Headlights`: The car's two headlights. Add the result to a surface's light, never to its finished colour.
- `apex`: xyz midpoint between the lamps, w strength (0 is off)
- `dir`: xyz aim, w range
- `right`: xyz car right, w distance between the lamps
- `color`: rgb light added, w cos of the inner angle
- `extra`: x cos of the outer angle
- `flash_pos`: xyz middle of the exhaust pipes, w range (0 is off). `flash_color` already holds strength, fade and darkness.
- `brake_pos`: xyz midpoint between the working tail lamps, w range (0 is off); `brake_half` runs from there to one lamp.

## `crates/render/shaders/labels.wgsl`

- `vs`: Reads the glyph atlas at the nearest texel and cuts out empty ones, so the pixel font stays crisp and needs no blending or sorting.

## `crates/render/shaders/prop.wgsl`

- `(top level)`: Numbers laid out by params.rs: P[0] frame and snow, P[1] cover fade, P[3].w clock, P[6] world light, P[7] and P[8] fog.

## `crates/render/shaders/props.wgsl`

- `SKY_AMBIENT`: The same leaf clumps and sky light as leafy bushes in cover.wgsl.
- `fs`: Props of kind 0 and 1 (fences and hedges), except hedges marked by `extra.x > 0`, have their vertex colour decoded from sRGB; nothing else does.
- `fs`: Sampled outside the branches: browsers reject textureSample behind a per-pixel condition.
- `fs`: The crowd and the for-sale cars use the car shading's defaults as they are, like everything else in the gamma-space pipeline.
- `fs`: Added onto what is behind it; the vertex colour is how much light it adds.
- `fs_beam`: The racing line: its own colour, see-through.

## `crates/render/shaders/ps1_models_lit.wgsl`

- `Frame`: The car's body and wheel pieces in one shader, told apart by `part.flags.x`.
- `light_dir`: xyz towards the sun, w light_amount
- `flags`: x 1 for a wheel, y opacity, z 1 for the suspension
- `pieces`: Where each suspension piece is now; `render::car::RigPiece`.
- `local`: the wheel's hub, steering and spin; identity for the body
- `(top level)`: a: position and u, b: normal and v, c: vertex colour and (wheels only) the normal's y before the part was posed.
- `vs`: Panels facing away from the lamps stay dark.

## `crates/render/shaders/ps1_post_process.wgsl`

- `a`: xy virtual resolution, z grade amount, w saturation
- `b`: x contrast, y vignette strength, z vignette radius
- `DITHER`: Columns of the PS1's 4x4 ordered dither matrix.
- `Motion`: `to_last` takes this frame's clip space to the last frame's, `share.x` is the part of the frame's move to blur over (0 = off).
- `LONGEST_BLUR`: The longest streak, as a share of the frame's height.
- `on_players_car`: The player's car and cockpit write alpha 0 (`PLAYERS_CAR_ALPHA` in `car.rs`), every other solid thing writes 1.
- `scene_colour`: Averages the scene along the way each pixel moved. Taps that land on the car are left out, so it does not smear onto the road.

- `Glare`: `lamps` is (screen uv, reversed depth, strength), `shapes` is (size, wide glow, haze); `sizes.w` and `tint.w` are the core and halo strengths.
- `uncovered`: Runs in the vertex shader, so a lamp's depth is tested 3 times a frame, not once per pixel.
- `light_over`: A screen blend, so overlapping lamps never clip flat.

## `crates/render/shaders/sky.wgsl`

- `fog`: The fog colour, and how far it covers the sky.
- `vs`: A panorama sky: longitude from atan(x, -z), latitude from the angle to straight up.

## `crates/render/shaders/terrain.wgsl`

- `(top level)`: Numbers laid out by params.rs: P[0] frame and snow, P[1] cover fade, P[3].w clock, P[6] world light, P[7] and P[8] fog.
- `finish`: The whole pipeline works in display (gamma) space with no sRGB decode or encode, so the ground is shaded in display space too.
- `terrain_at`: Where the chunk slots sit in the texture: gl.rs `TERRAIN_TEX_W` texels per row.
- `terrain_at`: A chunk's vertices sit in its slot of the level's buffer: three vec4 each (position and snow, colour, lift and tarmac weight).
- `gh`: A random number per whole-numbered cell. The cell repeats every `NOISE_PERIOD`, because the sum has no fraction digits left in an f32 for cells in the thousands and the noise turns into stripes (`tests/ground_noise.rs`). The level editor lab has a copy.
- `ao_at`: The ground AO map (level/src/ao.rs, same texel grid as the road frame) blended between the four texels round u, edges clamped.
- `tree_ao`: Each tree's patch sits in one texel (offset in G, radius in B); the 3x3 texels round the pixel are checked.
- `tree_ao`: The road frame (across, half-width, along, junction and tarmac weights) is read as four nearest texels blended by hand.

## `crates/render/shaders/tree.wgsl`

- `(top level)`: Numbers laid out by params.rs: P[0] frame and snow, P[1] cover fade, P[3].w clock, P[6] world light, P[7] and P[8] fog.
- `vs`: The tree's height in pixels of the target being drawn, and so the sheet nearest one texel per pixel.
- `vs`: WebGL2 cannot ask a texture for its mip count; `SHEET_LEVELS` in batches.rs is it.

## `crates/render/shaders/ui.wgsl`

- `(top level)`: One quad per instance, drawn as a 4-vertex strip: the whole UI is a single draw.
- `vs`: mode 0 glyph, 1 solid fill (uv.x == -1), 2 the image (uv.x <= -2, uv.y texels per pixel from texel uv.zw), 3 the portrait (uv.x <= -3) and 4 a car preview cell (uv.x <= -4), whose texels are read at the quad's own pixels (a cell starts at uv.y, uv.w).
- `vs`: A preview cell may be shown larger: uv.z texels per pixel (0 means 1).
- `vs`: The image starts at texel uv.zw (zero for the minimap); a preview cell at uv.y, uv.w.
- `vs`: Glyphs read the 18 px atlas's coverage at the nearest texel, so a scaled glyph stays a crisp pixel font.

## `crates/render/src/batches.rs`

- `Vertex`: Static-mesh vertex as the shaders read it from a storage buffer (three vec4 worth).
- `Pipe`: Which pipeline draws a batch: the placeholder shader, or one of the level's looks.
- `MeshSource`: A static mesh: shared vertices and one index list per level of detail, finest first.
- `coarse`: Lower levels that share the finest batch and its draw: (largest error in metres, indices), finest first. See `Renderer::set_places`.
- `TERRAIN_VERTEX_BYTES`: Bytes of one terrain vertex in a slot: three vec4 (position and snow, light colour, lift and tarmac weight).
- `SHEET_LEVELS`: 512 px tall down to 16.
- `Material`: What the level pipelines read: a table of numbers (see `params.rs`), seven 2D textures by slot (the seventh, the ground AO map, is binding 9) and the tree sheets.
- `layers`: One tree sheet per species at each size, each half the one before; the shader picks by size on screen.
- `TerrainLevel`: One terrain level of detail: every chunk has `vertex_count` vertices of `vertex_bytes` in total and shares `indices`.
- `Coarse`: The index ranges a mesh's one batch can switch between: (error, first index, count), full detail first.
- `build`: The batch table plus the merged vertex and index data every batch points into. With `bake_base` each mesh's indices already include its first vertex, for draws that cannot add a base vertex (WebGL2).
- `mesh_id`: The `Instance::mesh_id` that makes an instance step through all of mesh `mesh`'s levels of detail.
- `slot_vertices`: Vertices per slot of the terrain level that batch `b` draws; 0 for any other batch.
- `args`: The `draw_indexed_indirect` records, five u32 per batch, with every instance count zero.

## `crates/render/src/buffers.rs`

- `SlotPool`: Free slots of one terrain level of detail; streaming a chunk in takes one, out gives it back.
- `buffer`: The chunk slots as a storage buffer; a placeholder in the GL path, which reads `texture` instead.
- `bytes`: Bytes of all the slots together.
- `filled`: Uploads straight from the caller's bytes. `create_buffer_init` would hold another copy of them in the wasm heap, which never shrinks again.
- `gl_instances`: GL path only: the frame's visible instances, one run per batch (`gl::Culled`), read as vertex attributes. `instances`, `visible` and `args` are placeholders there.

## `crates/render/src/crumple.rs`

- `split`: Cuts triangles until no edge is over the limit. The choice depends only on an edge's length, so neighbours cut a shared edge at the same point and no cracks open.
- `Body`: One car part's undented triangles and the distinct places its corners stand. Neighbouring triangles repeat their shared corners, and a car scraping a wall is bent again every frame, so each place is bent once.
- `Body::dent`: The crease noise depends only on position, so vertices in the same place, and both layers of a double panel, move together. Bent triangles get flat normals, which is why `split` returns unshared vertices.
- `bent`: Where a dent leaves one spot of the drawn body, for things fixed to it (lamps, exhaust pipes).
- `beside_wheel`: 1 at a wheel and 0 a radius outside it: how much the body follows the wheel instead of the dent.

## `crates/render/src/car.rs`

- `players`: The player's own car (`bends`: its body is split so it can dent) and the cockpit. Its pixels carry `PLAYERS_CAR_ALPHA`, so the motion blur keeps them sharp; the lamp flares leave alpha as it is for the same reason. Other players' cars are split too (`ghost` with `bends`); the pace ghost keeps the authored triangles.
- `set_dents`: Rewrites the body vertices from the undented copy (`crumple::Body`); `None` puts it back.
- `CarPart`: One draw: every triangle of the car that shares a texture, colour and kind, already posed in car space. A wheel part keeps its pre-pose normal's y in `Vertex::color[3]`, which is how the shader finds the flat caps.
- `wheel_index`: Which `CarSource::wheels` entry a wheel part belongs to; its vertices sit around that wheel's hub.
- `points`: Every vertex in car space, with each wheel's moved out to its hub (a wheel part's own vertices sit around the hub, so reading them raw puts the tyres too high).
- `Rig`, `PoseRig`: Parts that follow the wheels (the suspension). `vertices` are relative to their piece: `u` is how far along it, `v` its number. `pose` takes the wheels, which it may lean, and how far each corner's mounts were pushed in a crash, both in `CarSource::wheels` order; it must return the same pieces in the same order every time.
- `RigPiece`: Two directions across the piece and its length along, with its start in the three w's.
- `MAX_RIG_PIECES`: The size of `pieces` in `ps1_models_lit.wgsl`; change both together. WebGL allows 16 KB, which is 341.
- `Slots`: Where each uniform sits in the car's one uniform buffer (frame, shadow, flare, one per part, then the suspension's pieces), so `upload` sends them all in a single write.
- `pose_rig`: Runs the rig only when a wheel has moved, and returns the wheels as the rig left them.
- `WheelMount`: Where one wheel's hub rests in car space and how big its tyre is. `room` is how far it can rise before it shows through the body (infinite until `fit_arches` measures it).
- `WheelSpec`: The car spec's wheel numbers: each wheel goes to (+-track/2, scene hub y + drop, +-wheelbase/2). `drop_*` is how far the hub rests below the scene's mount (spring travel less the static sag), per axle.
- `from_scene`: Builds the car for the body node `body` (e.g. `TheBeastBody`) and the four wheels sized and placed by `spec` with `wheel_texture` (the catalogue's) on their faces; `load` fetches a texture by its path under the asset root.
- `base_rgba`: Level-0 RGBA8 pixels of a texture (the file may hold RGB8 and a mip chain).
- `stock_model`: A car as one textured triangle list in car space (normals in `extra`) plus the atlas its uvs address: every distinct body texture stacked, then a row holding the wheel texture and a white cell. Tyre sides take the part colour from the white cell; hub caps take the wheel texture, as `ps1_models_lit.wgsl` does.
- `tyre_size`: A cylinder mesh's radius and height (its axis is y), so a tyre can be rescaled to the spec's.
- `Light`: The fake car lighting (colours as authored, sRGB); `Default` is `Config::defaults()`'s.
- `from_config`: `car_light_amount`, `sun_direction`, `sun_color`, `sky_color` and `ground_color` of a `config::Config`.
- `LampLook`: How the lamp flares look and what colour they are (the `lamp_*` config keys).
- `Lamps`: The lamps for this frame: where each sits in car space and its own glow 0..1 (a broken lamp's flicker), times the level for its end of the car (0 is off).
- `instances`: One instance per glowing lamp: (x, y, z, size), (colour, facing along car z), (level, 0, 0, 0).
- `Cone`: The fake headlight cone as the shaders read it, all in world space.
- `new`: `None` when `amount` is 0 (lights off). `pose` is the car's pose, `car_width` its body width in metres.
- `SHADOW_CELLS`: Cells across and along the shadow, small enough that the ground between two points stays under the lift.
- `Shadow`: The soft shadow, a grid draped over the ground: `x_axis` and `z_axis` are level and span all of it (footprint plus the blur on each side), `heights` is the ground at each grid point, row by row.
- `drape`: Drapes the shadow over the ground under the car and fades it with the car's height; `None` when it is invisible.
- `WheelPose`: One wheel as the car draws it this frame: the hub in car space, steering about y, lean about the car's forward axis (camber, already signed for the wheel's side: positive tips the top of the tyre towards -x) and spin about the axle (radians).
- `pose_matrix`: The car's pose in the world as the camera path stores it: three basis columns, then the origin.
- `body_hidden`: Draws only the wheels, so the debug view can show the collision hull.
- `wheels_hidden`: Leaves the wheels out too, keeping the lamps and shadow: the cockpit view sits inside the car.
- `width`: Car width in metres; the headlight pair is spaced by a fraction of it.
- `sides`: How much of the left and right headlight still works, 0 to 1.
- `cone`: The headlight cone for this frame, set by the game side before `upload`.
- `ghost`: A see-through copy (the stage's pace ghost) at this opacity; `None` for the player's solid car.
- `min_y`: The model's lowest point in car space, so a ghost can be stood on the ground.
- `label`: What the P overlay calls every part of this model, instead of car body / car wheels.
- `ghost`: The same model drawn see-through at `alpha`, with no shadow or lamps: the stage's pace ghost.
- `CarPipes`: Every pipeline a car can draw with, made once and shared by all cars, so a ghost, another player or a new look arriving mid-drive compiles nothing. `CarPreview` keeps its own set.
- `CarPipes::ghost`: A ghost first lays down depth alone, then colours only its nearest surface: see-through as one shape, not part by part.
- `upload`: Writes this frame's pose, light and shadow, lit by the given headlights (the player's); a car with its own `cone` is not lit by it, because the cone starts inside long bonnets. Call before `draw`.
- `headlights`: This frame's cone as `Headlights` in headlight.wgsl; all zero (off) without one.
- `stats`: A row for each part of the car that `draw` and `draw_flares` issue.
- `warm`: One triangle for every shared pipeline, solid and ghost, whichever kind of car it is called on.
- `draw_flares`: The lamp glows, drawn after the effects so tyre marks behind a lit lamp don't cut through its glow.

## `crates/render/src/cockpit.rs`

- `WHEEL_HUB`: Where the steering wheel's hub sits, from the driver's eye (looking along -z).
- `WHEEL_FACING`: The steering wheel is modelled facing along x and turned to face the driver, so its rim spins about its own column.
- `prism`: Six flat-shaded faces between a bottom ring `c[0..4]` and a top ring `c[4..8]`, each lit as facing out of the shape.
- `bar`: A square bar `w` thick from `a` to `b`.
- `interior`: The dash: its top slopes down towards the driver. The gauge housing stands 5 mm proud of the dash's front face, because two colours in one plane flicker as the car moves. A door each side runs from the dash to behind the eye, so its ends stay out of view on any screen width.
- `steering_wheel`: The steering wheel around its hub, rim in the y-z plane so it spins about x.
- `steering_wheel`: A coloured band at the top of the rim shows how far the wheel is turned.
- `source`: The cockpit as a car model in eye space: the still interior, and the steering wheel as wheel 0 for the renderer to turn.
- `wheel_pose`: The steering wheel's pose for road wheels turned `road_angle` radians left: the rim turns `ratio` times as far, the same way.

## `crates/render/src/cull.rs`

- `Instance`: One drawn thing: a 3x4 row-major transform (12 floats) plus per-instance data. `mesh_id`: low 24 bits are the batch of the finest level of detail, high 8 bits the number of coarser batches that follow it; with `lod_range > 0` the instance steps to the next batch every `lod_range` metres. `draw_distance <= 0` means unused.
- `Camera`: `planes` point inward (keep when `dot(n, c) + w >= -radius`).
- `info`: x: instance capacity, y: batch count, z: height in pixels of the target being drawn (the frame or the mirror inset). `Renderer` fills all three. Each batch's run in the visible list starts at `bases[b]` (`Batches::visible_bases`).
- `px_per_m`: Pixels a one-metre object covers at one metre, in a target `info.z` pixels tall.
- `sees`: Whether any of a sphere may be in view.
- `batch_of`: The batch `r` draws into, or `None` when it is unused or culled: the single source of the test in `shaders/cull.wgsl`.
- `cull_cpu`: Visible instance count per batch (a batch is a `mesh_id`); instances whose batch is past `info.y` are dropped, as `gl::Culled::run` does.

## `crates/render/src/debug.rs`

- `DebugVertex`: World position then RGBA.
- `stats`: The H overlay's arrows and shapes; its lines have no triangles.

## `crates/render/src/effects.rs`

- `(module)`: Driving effects drawn from the pure emitters in `emitters.rs`: dust and smoke blobs, debris, tyre marks, exhaust flames and weather, rebuilt as two vertex lists each frame (one opaque draw, one blended draw). Blended colours are premultiplied, so alpha 0 with a colour adds light (flames) and alpha with a colour covers (smoke, rain).
- `Weather`: Falling weather around the camera: a box of streaks or flakes that wraps as the camera moves.
- `spawn`: `kind` is "rain", "snow" or "sand"; `wind_deg` turns 0 toward +X and 90 toward +Z, `None` is no wind; `speed` 0 means the kind's own.
- `weather_id`: The condition `weather` was built for.
- `blob`: A lumpy icosahedron, one triangle per face, built from a fixed seed so every run has the same shape.
- `tick`: Advances every effect by `dt` seconds: one engine tick, emitters in a fixed order (dust, marks, debris, smoke, flames) so their random draws repeat.
- `BLOB_REACH`: The farthest a corner of `blob` lies from its centre, before a puff's own shape and size.
- `build`: Rebuilds the two vertex lists for one camera. Dust and weather out of its view are left out, so the main view and the mirror each need their own build.
- `build_weather`: Lit like a dust puff seen side-on, so drops outside the headlights darken with the scene.
- `nearest_ghost_m`: How far the camera is from the nearest see-through car in view (pace ghost or other player), `None` without one. `Renderer::upload_scene` sets it for each view.
- `split_blend_at_ghost`: Puts the blended triangles farther than that car first, so they are drawn before the ghosts and show through them, and the nearer ones after. Tyre marks always stay first. With several ghosts, effects between two of them are still painted over by the farther one.
- `wheel_layout`: Where the car's wheels rest in car space: one centre, radius and width per wheel mount.
- `EffectsPass`: The GPU half: two pipelines over one vertex buffer each.
- `warm`: One triangle per pipeline, as `draw` skips a list that is empty.
- `stats`: Rain, snow and dust share the blended draw, so their row adds no draw call.

## `crates/render/src/emitters.rs`

- `(module)`: The driving effects' logic with no GPU: when dust, tyre marks, wheel debris, engine smoke and exhaust flames are born and how they age. Each emitter draws from its own seeded stream (see features/determinism.md). Counters that decide when something is born are f64 and particle state is f32.
- `Params`: Every tunable the emitters read, copied out of `Config` once.
- `WheelIn`: What one wheel is doing this tick, as the drivetrain reports it.
- `pos`: The hub, in world space.
- `vel`: The car's velocity at the contact patch.
- `radius`: This wheel's own tyre radius. It sits here and not in `Params` because ghosts drive cars with other tyre sizes.
- `snowy`: Whether the ground is snowy now; it sits here and not in `Params` because the weather changes mid-drive.
- `forward`: The direction the tread rolls.
- `CarIn`: The car as the engine effects see it.
- `Ring`: A fixed ring of particles: when it is full the oldest one is overwritten.
- `emit`: Writes into the next slot and returns its index.
- `puff_size`: Puff radius at life fraction `t`: billows quickly, then hangs.
- `Dust`: Tyre dust: a puff every `dust_puff_spacing_m` of tread over the road.
- `Ribbon`: One wheel's ribbon: points along the ground, each bridged to the one before unless the ribbon was broken.
- `lay`: Lays a point at the wheel unless it has not moved `step` since the last one.
- `Marks`: Tyre marks: one ribbon per wheel.
- `tick`: Returns the points laid this tick, with their wheel.
- `WheelDebris`: Off-road debris: grass blades thrown by a driven wheel that has lost longitudinal grip.
- `EngineSmoke`: Engine smoke: puffs from the bonnet for every cylinder the engine cuts when it misfires.
- `tick`: `local` is the exhaust-side point on the car where the smoke leaves.
- `flame_frame`: One frame of the flame texture, `size` x `size` RGBA bytes, top row first.
- `Flames`: The flame at the tail pipes: lit for a moment after each rev-limiter cut, and while nitrous flows.

## `crates/render/src/frame.rs`

- `DEPTH`: Depth is reversed (1 at the near plane, 0 at the far one, compared with Greater) so a float depth buffer keeps its precision at distance and thin decals do not z-fight.
- `gl`: Cull on the CPU and draw without storage buffers, compute or indirect draws (`Gpu::gl`).
- `words`: GL path: the last frame's draw records (five words per batch, the second the visible count), standing in for the GPU's args buffer.
- `players`: Other players' cars, drawn see-through like the pace ghost.
- `cockpit`: The cockpit camera's interior, posed at the eye; hidden unless that camera is in use.
- `stats_on`: Set while the P overlay's perf page is up: each frame then copies the draw arguments for `poll_stats` when no read is in flight.
- `GHOST_REACH_M`: No part of a car is farther than this from its origin, so a ghost out of view by this much does not split the blended effects.
- `CLUSTER_GAP`: Instance slots closer than this go up in one copy, the gap re-sent from the mirror.
- `size`: WebGL needs uniforms in multiples of 16 bytes
- `warm`: One tiny offscreen draw, on a target of its own, so no driver compiles a pipeline mid-game. Every setter that builds pipelines warms them there and then, whatever order the setters run in; cars only borrow `CarPipes`, warmed once in `with_config`; debug shapes are the exception, as they are only made to be drawn at once.
- `warm_level`: The cull, mirror inset and level pipelines, which exist from the start. The GL path links its level pipelines when they are made and has no vertex-less draws to warm them with.
- `set_params`: Replaces the material numbers (see `params.rs`), e.g. the clock the tree sway reads. The numbers, headlights and car boxes share one table (`material.rs`, `Table`), sent once a frame and only from the first changed row to the last.
- `change`: Queues instance changes without copying them; `frame` takes a slice for callers that keep theirs.
- `set_sky`: Draws the panorama behind the level; call again to swap it (weather).
- `set_night_sky`: A second panorama that `set_sky_look` can swap in.
- `set_sky_look`: Which panorama the weather wants, and the fog colour and cover laid over it.
- `set_props`: Adds the hand-built props (fences, hedges, log piles) to every frame.
- `set_crowd`: Poses the spectators drawn from `PropsSource::crowd`; see `Props::set_crowd`.
- `set_stock_hidden`: Hides the for-sale cars of `PropsSource::stock` marked in `hidden`.
- `set_arrow`: Places the sat-nav arrow drawn from `PropsSource::arrow`, or hides it.
- `set_beam`: Stands the sat nav's column of light on the destination, or hides it.
- `set_racing_line`: Lays the racing line along `points`; empty hides it.
- `set_tape`: Stretches a tape between each pair of ground points and stands a coin at each coin point; empty hides them.
- `set_car`: Adds the car to every frame; pose it through `car_mut`.
- `set_ghost`: A see-through car drawn after everything solid (the stage's pace ghost); `None` removes it.
- `set_cockpit`: Builds the cockpit interior (`cockpit::source`), hidden until shown.
- `set_player_ghost`: Shows another player's car as a see-through ghost under `id`; `None` removes it.
- `set_signs`: Puts `signs` on the world as real text drawn with the scene; replaces the previous set.
- `set_debug`: The debug view's see-through triangles and lines for the coming frames; `None` draws nothing.
- `set_effects`: Adds dust, tyre marks and rain to every frame; feed it through `effects_mut`.
- `resize`: Re-makes the colour, depth and post targets at `size`; whoever shows `color_view` must rebind it.
- `set_post`: Runs the PS1 grade and dither over every frame; `virtual_resolution` is the dither grid, not a render size.
- `draw_over`: Hook for the UI: runs `draw` in a pass over the finished frame (after `Post`), at the renderer's logical size, keeping what is there.
- `read_color`: The last frame's colour as tightly packed RGBA8 rows. The copy is queued by the call itself, so awaiting it later still gives that frame.
- `pending`: Changes still waiting on the upload budget.
- `apply_all`: Applies one frame's changes; instance slots that sit side by side are one copy, and all copies share one staging buffer (`instance_changes`, kept between frames and replaced only when a frame needs more room), because on web every `write_buffer` and every new buffer has its own cost and hundreds of those cost far more than the bytes.
- `set_places`: Where each mesh with `coarse` levels stands, as (mesh, centre, radius); one not listed draws in full.
- `rewrite_mesh`: Replaces the vertices of a mesh built with room for them and with `coarse` levels: the first `full` are full detail, each of `coarse` is (error, first vertex, count). Its finest index list must count straight up from 0.
- `args_for`: The indirect args with each such mesh's index range set for its distance.
- `frame`: Records this frame's uploads, the cull pass and the main pass into `enc`; the caller submits it.
- `frame`: Smoke, flames and rain leave no depth, so anything solid drawn after them would paint over them.
- `frame`: Last of the solid things: nothing in the world stands between the eye and the dash.
- `poll_stats`: The stats of a frame drawn a few frames ago once its read-back lands, else `None`; call once a frame after the frame is submitted.
- `poll_stats`: Draws and triangles are summed over the rows, so the totals always match the table; `tally` adds the instance counts.
- `batch_rows`: Rows for what the batches draw. Trees and ground cover pick their level in the shader, so their split is worked out again here.
- `read_counts`: Visible instances per batch from the last submitted frame.

## `crates/render/src/gl.rs`

- `TERRAIN_TEX_W`: Texels per row of a terrain level's vertex texture; `terrain.wgsl` `terrain_at` reads the same width.
- `level_source`: The WGSL of a level shader as one module: the storage-buffer version, or (`gl`) the one that reads vertex attributes and a vertex texture.
- `variant`: Keeps the `//#if storage` lines when not `gl` and the `//#else` lines when `gl`.
- `GlInstance`: What a vertex shader reads per drawn instance: the 3x4 transform and `custom`.
- `Culled`: One frame's visible instances, grouped so each batch's are one run.
- `first`: Index into `instances` of each batch's first one.
- `run`: Culls `records[..used]` like `cull.wgsl` and sets the instance count (word 1) of each batch's record in `args`.
- `write_texels`: Writes `bytes` (whole RGBA32F texels) into `texture` starting at texel `start`, texels running along rows `TERRAIN_TEX_W` wide.
- `terrain_texture`: A level's vertex texture, big enough for `slots` chunks of `slot_bytes` each.

## `crates/render/src/gpu.rs`

- `gl`: True when the GPU has no compute shaders, storage buffers or indirect draws (WebGL2), or `TAPPA_GL` forces that path; the renderer then culls on the CPU.
- `with_surface`: The device plus the surface for a window or canvas; the adapter is chosen to be able to draw to it.
- `backends`: `WGPU_BACKEND=gl` picks desktop OpenGL here, which takes the same path as WebGL.

- `with_surface_timed`, `new_timed`: Also ask for timestamps where the adapter has them. Only the benchmark does, so a driver fault there can't reach players.

## `crates/render/src/gpu_timer.rs`

- `frame_start`: Copies out the previous frame's times before this frame overwrites them: on Metal, wgpu reads zeros when the copy is in the same submission as the passes it timed.
- `poll`: `None` until a read-back lands, and for a frame with only one end timed (Metal skips a pass that does nothing).

## `crates/render/src/labels.rs`

- `REACH_M`: Farthest a label is drawn, metres.
- `LIFT_M`: How far the text floats off the sign so it never fights the sign's own surface for depth.
- `Sign`: One piece of sign text: `pos` is its centre, `normal` the way it faces, `w` x `h` metres the room it fits in.
- `visible`: Whether the camera at `eye` should see `s`: in front of the sign's face and within reach.
- `glyph_quads`: Two triangles per glyph, laid out on the sign's plane at the 18 px font scaled to fit `w` x `h` and centred on `pos`; the sign's right-hand side is `cross(up, normal)`.
- `LabelPass`: The signs' mesh and its one draw. The pipeline and font atlas are made once; `set_signs` only replaces the glyph quads, because the start clock changes its text every second of the countdown. Each frame only the visible signs' vertices are copied up.
- `upload`: Copies up the camera and the vertices of the signs `eye` can see.
- `warm`: One triangle with no sign placed, so the mesh buffer always has room for three vertices.

## `crates/render/src/material.rs`

- `HEADLIGHT_VEC4S`: The headlights sit after the params (`Headlights` in headlight.wgsl).
- `MAX_BODY_BOXES`: How many cars, nearest the camera first, keep grass out of their bodies; each takes three rows after the headlights (the length of `P` in cover.wgsl).
- `NO_BODY_BOX`: Rows that put every point outside, for the places no car fills.
- `new`: `uploaded` is `assets.textures` already on the GPU, in the same order.

## `crates/render/src/params.rs`

- `Look`: Per-level inputs; everything else in the table is a tuning default of the game.
- `trees`: Per tree sheet in the array: tint, and the share of the padded width the sheet fills.
- `set_weather`: Writes the weather's world light, fog and tree sway into the table, plus the deep snow's height and road whitening.

## `crates/render/src/motion.rs`

- `Motion::between`: Works in f64, because world coordinates in the thousands of metres would make the blur shake.
- `Shutter::frame`: Gives no motion after a camera cut, a stall or a pause, so none of those smear the screen. `seconds` must be the time the camera was moved by, not the wall clock.

## `crates/render/src/glare.rs`

- `GlareLook`: The `lamp_glare_*` config keys; `sizes` are shares of the screen's height.
- `dazzles`: The lamp's depth is taken `lamp_depth_bias_m` toward the camera, so its own housing doesn't hide it.
- `each_of`: The share one lamp needs so that all of a car's lamps together, screen-blended, give the car's total.
- `uniform`: Keeps the `MAX_GLARES` strongest lamps.

## `crates/render/src/post.rs`

- `Grade`: The colour grade; `Default` is a hard-coded copy of the authored look, which the app overwrites from `Config`.
- `logical_size`: The frame is `design_height` tall and as wide as the window's aspect allows once its width is divided by `stretch`.
- `Post`: The scene is drawn into `view()`; `run` grades and dithers it onto the final colour texture.
- `resize`: Gives the scene a new size, keeping the pipeline and grade.

## `crates/render/src/present.rs`

- `configure`: Configures `surface` for `width` x `height` and returns the format to build `Present` for.
- `set_source`: Points the blit at a new source texture, after the renderer re-made its colour target.
- `draw`: Blits the frame to `target`, then lets `ui` draw in the same pass at the target's own pixels, so UI text lands on whole device pixels instead of being stretched with the scene.
- `picture`: The frame as RGBA8 pixels of what a window of that size shows, without the UI. The draw is queued by the call itself, so awaiting it later still gives that frame.

## `crates/render/src/bloom.rs`

- `Look`: The three `bloom_*` values; read once when a `Present` is built.
- `prepare`: Fills the small textures; must run before the pass that draws to the window.
- `add_glow`: Blends by the room left up to white, so bright areas are not clipped flat.

## `crates/render/src/preview.rs`

- `EYE_DIRECTION`: Where the camera sits relative to the car's centre; only the direction matters, the distance is derived from the car's size.
- `FRAME_RADIUS`: The biggest car's radius (m): every car is framed as if this big, so they look their size beside each other.
- `bounds`: The middle and the half-diagonal of the box around every vertex of `source` (a wheel's vertices sit around its hub).
- `new`: One texture of `size` pixels; `render` puts each car in the `cell_px` square at its spot.
- `view`: The strip's colour texture, for `UiPass::set_preview`.
- `ids`: The ids that can be drawn.
- `add`: Makes car `id` drawable from its loaded mesh; a second call for the same id does nothing.
- `render`: Draws car `cells[i]` into cell `i`, turned `yaw` radians, all in one pass; an id that is not added leaves its cell empty. The camera is a narrow lens (`fov_deg`) backed off until the biggest car, at any heading, fits a cell with `margin` to spare.

## `crates/render/src/probe.rs`

- `scene`: 1,000 unit cubes on a grid, spread over three batches, and a camera that sees part of it.
- `SceneBuffers::batch_base`: One uniform per batch, 256 bytes apart (WebGPU's default offset alignment).
- `read_back`: Natively `poll` blocks until the map is done; on web it is a no-op and the await does the waiting.

## `crates/render/src/props.rs`

- `tube`: The sat nav's column of light over the destination (`level_nav_beam_*`).
- `crowd`: One mesh per spectator model, feet at y 0; posed each frame by `Props::set_crowd`.
- `arrow`: The sat-nav arrow's mesh (one draw, one instance, posed by `Props::set_arrow`); empty for none.
- `stock`: For-sale cars in world space, one merged draw each; `Props::set_stock_hidden` drops the ones sold.
- `TAPE_VERTS`: Room for this many tape vertices (about 40 tapes of posts and sagging ribbon).
- `TAPE_HEIGHT_M`: Ribbon width, stripe length, the gap between posts, the post's height and thickness, and how far the ribbon droops mid-span, in metres.
- `tape_mesh`: Posts across each pair of ground points with a red and white ribbon drooping between them; no collision. Ground between the ends is taken as a straight line, fine for the few metres a junction road is wide.
- `LINE_VERTS`: Room for the chevrons of the racing line ahead of the car, and their colours.
- `CHEVRON_HALF_M`: A chevron's half width, length and the thickness of its arms in metres, and how far a braking one rears up.
- `Chevron`: One chevron of the racing line: where its back edge sits, the way along the road (slope included), and how much it says brake (0 to 1).
- `line_mesh`: A V pointing along each chevron's way; braking turns it red and lifts its front.
- `COIN_R_M`: A coin's radius and half thickness in metres, and its sides: 12 sides miss the circle by r × (1 − cos(π/12)) = 1.4 cm, under a pixel past 8 m.
- `COIN_SPIN_RAD_S`: How fast coins turn about their upright axis, in radians a second.
- `coin_mesh`: A standing gold disc at each point, turned `angle` radians about the upright from facing x; no collision.
- `with_mips`: Appends the box-filtered mip chain after the base level, as Image.generate_mipmaps.
- `lods`: Each lower level's error and vertex range in `vertices`, and the range to draw this frame.
- `new`: 24 sides near, 8 once their 1.5 m × (1 − cos(π/8)) = 11 cm error is under a pixel.
- `set_params`: Takes the world light, fog and clock from the shared params table (see `params.rs`).
- `upload`: Writes this frame's camera and fog and picks the meshes in range and view.
- `upload`: The nearest point of what the draw holds; a crowd model's one draw follows its nearest person.
- `upload`: A far level can be empty, and an empty draw still costs a draw call.
- `set_crowd`: Poses the crowd: `rows[model]` holds one 12-float affine row set per person of that model. A model whose people haven't moved is not sent again.
- `set_stock_hidden`: Hides the for-sale cars marked in `hidden` (by `PropsSource::stock` order).
- `set_arrow`: Places the sat-nav arrow (12 floats of affine rows), or hides it with `None`.
- `set_beam`: Stands the sat nav's column of light on `foot`, or hides it with `None`.
- `set_tape`: Stretches a tape between each pair of ground points (the junction roads a stage leaves untaken) and stands a coin at each coin point, spun by the clock `seconds`, all in one draw; empty hides them.
- `set_racing_line`: Lays the racing line's chevrons, in one draw; empty hides them.
- `warm`: One triangle per pipeline, whatever is showing: the beam and line have no instance until placed, and a draw with none warms nothing and makes Chrome warn.
- `draw`: See-through, so after everything solid here, and leaving no depth.
- `stats`: A row per kind of prop, from what the last `upload` chose to draw.

## `crates/render/src/sky.rs`

- `ray_matrix`: Turns a screen point (x, y, 1) into a world-space view direction. It uses only the rotation and projection in `view_proj`, never its translation, so a camera far from the origin gets no float rounding jitter.

## `crates/render/src/stats.rs`

- `FrameStats`: Draw calls and triangles over all rows, how many batch draws had anything in them, their visible instances, and the same split out for trees and ground cover (`[instances, triangles]`).
- `rows`: One line per kind of thing drawn, for the P overlay's list.
- `Row`: One kind of thing on screen: how many, how many at each level of detail (finest first; empty if it has none), triangles and draw calls.
- `add`: Adds to the row called `name`, making it if needed. `levels` is 0 for a thing with no levels of detail.
- `tally`: Folds one frame's indirect draw arguments (five words per batch, the second the visible instance count) into `FrameStats`; `rows` is everything drawn, batches included, and gives the draw and triangle totals.
- `tally`: The index count read back, not the batch's: a mesh with levels of detail changes it.
- `Readback`: A staging copy of the draw arguments that is mapped in the background and read a few frames later, so asking for stats never waits on the GPU.
- `take_copy_slot`: Whether a copy may be recorded now (nothing is in flight); recording one moves it on.
- `poll`: Steps the read along; call after the frame holding the copy was submitted. Returns the argument words once they arrive.

## `crates/render/src/stream.rs`

- `InstanceChange`: Applied in order: push a chunk's `TerrainVertices` before the `Set` that makes it visible.
- `take`: The oldest changes that fit this frame's budget. The first one always goes, so an oversized chunk can't stall the queue.

## `crates/render/src/target.rs`

- `pass`: A colour-only pass that clears to `clear`, or keeps what is there when it is `None`.
- `read`: The texture as tightly packed RGBA8 rows, for tests and screenshots.

## `crates/render/src/texture.rs`

- `upload_rgba8`: Block formats (S3TC, ETC2) come later per platform; for now every texture goes up as plain RGBA8.
- `upload_rgba8`: The neutral header's `format` key holds the file version, so RGB8 (JPG sources) is told apart by its byte count.

## `crates/render/src/ui.rs`

- `new`: `coverage` is the font atlas as one byte per texel, `width` x `height`; `format` is the target's.
- `set_image`: The picture that `DrawList::image` quads show (the live minimap), `width` x `height` RGBA texels drawn at one texel per pixel. The minimap changes every frame, so a picture of the same size is written into the existing texture.
- `set_preview`: The strip of car pictures that `DrawList::preview` quads show, drawn into by `CarPreview` (rebind it whenever that strip is recreated).
- `prepare`: Uploads this frame's quads, laid out for a target of `logical` pixels.
- `draw`: One draw for every quad given to `prepare`; nothing when there are none.

## `crates/render/tests/wgsl_valid.rs`

- `every_wgsl_parses_and_validates`: Both variants of every shader must validate, and every GL one (all but the compute-based cull and probe) must also translate to WebGL2's GLSL ES 3.00.
- `every_wgsl_parses_and_validates`: The renderer's own assembly of level shaders puts the shared code in front; the rest are built as they are.
