# Code notes: `crates/terrain`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/terrain/src/cover.rs`

- `decode_cover`: a level without cover gives an empty grid; cover that is there but cannot be read is an error.
- `tufts_in_cell`: where one cover layer's tufts stand in a 1 m cell, how they are turned and their size (`scale`, 0.7 to 1.3 of the recipe). The drawn tufts (`placement::placements`) and the bushes the car hits (`bush_spots`) both come from it, so they match.
- `bush_spots`: the bushes of one 32 m (`COVER_TILE`) cover tile as `[x, top, z, radius]`, at the size each is drawn; `top` is a world height, from the same `placement::bush_foot` the drawn bush stands on.

## `crates/terrain/src/lib.rs`

- `Job`: One square to build: a near tile, a mid or far chunk, or a horizon block.
- `snow`: The whole map is snowy (the snow weather) or not: no part of it is snowy on its own.
- `new`: `cover` is the decoded grid (`cover::decode_cover`), empty for bare ground; `kinds` is the level JSON's `coverKinds`.
- `HALO`: Every height grid reaches this many samples past its square on each side, so a border vertex gets its slope from the ground on both sides. Without it, neighbouring chunks shade their shared edge differently.
- `heights`: The (n + 2·`HALO`)² height grid of a job, row-major.
- `build`: The finished vertex arrays of a job (skirts included); `mask` is the near tile's stitch mask and is ignored for other jobs. The snow switch is read once, so a chunk built while the weather changes still matches the snow state it is cached under.
- `pack_vertex`: Sun shading and the cover's tint into the colour, uprightness into alpha, snow and its lift into UV.
- `snow_at`: 1 everywhere while the map is snowy, else 0. Chunks built before a change keep the old look: the streamer rebuilds them.
- `stitch`: Pulls a near tile's masked edge vertices onto the straight line between the mid grid's samples, fading out over `STITCH_BLEND_M`.
- `restitch`: Gives a built near tile the edges of a new stitch mask from the heights it carries: the same tile `build` would make, without sampling the ground or shading it again.
- `collision_tile`: The collision samples of near tile `t` cut from the heights `ground` was built with: its own near mesh, or its chunk's mid mesh while it has none, as `planner::Planner::collide_tile` picks.

## `crates/terrain/src/mesh.rs`

- `perimeter`: Grid indices of an n x n vertex chunk walking its border: the skirt vertices come after the n * n grid in this order.
- `indices_for`: Two triangles per cell, then a double-sided skirt strip along the border.
- `covered`: Whether grid cell (cx, cz) of a chunk lies in a tile set in `mask`.
- `tile_samples`: The n x n collision samples of one tile, cut out of an m x m height grid that carries a one-sample border.
- `stitch_mask`: Bit per tile edge (west, east, south, north) set where the neighbouring tile has no near mesh coming.
- `Chunk::drawn_height`: Height of the ground as the shader draws it: the stitched vertices plus the snow raised by `snow_visual_depth_m` off the road (`terrain.wgsl` does the same sum).
- `mesh_height`: Height on a square's grid (corner `origin`, side `size`), interpolated across the same two triangles per cell the mesh uses.

## `crates/terrain/src/placement.rs`

- `Layers`: instance buffers (12 floats per tuft, a 3x4 transform) per "<id>:<layer>" key, in the order the keys were first met.
- `sunk_height`: Ground height a bush of base `radius` stands at: the lowest point under its rim, so on a slope it sinks in rather than showing its underside, but at most `deepest` below its centre so a steep bank doesn't swallow it.
- `bush_foot`: World height a bush tuft stands at, sunk by at most a third of its height.
- `placements`: `placements`: tufts for every cover cell within `reach` of `centre`, or for the cells of `tile` (position, end in metres) when given. With `far_reach > 0`, bush layers out to that distance also go to `far`, at the same transforms.
- `Tuft`: A tuft's mesh arrays; empty `idx` means the recipe has no geometry.
- `vert`: Vertex colours are rounded to 8 bits per channel, the precision a stored vertex colour has.
- `build_tuft`: `build_tuft(1, recipe)`: blades or a bush dome, plus flowers.
- `build_far_bush`: The far bush: the same dome with fewer sides, rows and no flowers.
- `add_leafy_bush`: The leafy bush (`groundcover_tufts.js` `addLeafyBush`): a star-shaped dome whose vertices alternate in and out so the outline is ragged, peaks lit and hollows shadowed in the vertex colours (the cover shader has no lights), plus leaf spikes poking out. Its negative uv.x asks `cover.wgsl` for round leaf clumps instead of the blocky noise.

## `crates/terrain/src/planner.rs`

- `CAR_REACH_M`: How far from its centre a car can touch the ground, so a car across a tile edge has ground under every wheel.
- `PlanSettings`: the terrain `Settings` plus the planner's ring and lead values (`near_lead_s` = `terrain_near_lead_s`) and `full_detail`.
- `Change`: What the streamer must do to its stored meshes because the planner dropped them.
- `HoleCut`: A coarse mesh to recut: the chunk's finest mesh (mid or far) with the near tiles in `mask` left out.
- `Completed`: What finishing a job changed: the level of mesh now attached (none when its square was dropped meanwhile) and the collision bodies built.
- `collision_block_of`: The 2x2 chunks that carry collision: the four round the chunk corner nearest `p`.
- `squashed_distance`: Distance as the mid band measures it: true ahead of the car, stretched to the sides and behind as the car speeds up.
- `near_tiles_of`: The near tiles drawn at full detail: those whose closest point is within `near_reach` of `p`.
- `wanted_near_tiles`: The near tiles wanted now with the seconds until the car reaches each (infinity for tiles it isn't heading onto).
- `guarded`: The tiles `guard_collision` covered since the last plan; `plan` leaves their collision alone, even when their chunk goes.
- `drop_collision`: The chunk's collision and any queued collision build go (it left the collision block), but for guarded tiles.
- `plan`: Decides what should exist around `here` (measured from it and from where it will be in 1.5 s) and queues jobs for what is missing.
- `plan_horizon`: Every block whose nearest point is within `horizon_radius_m` of `here` gets a horizon mesh; one goes again a block further out.
- `apply_rings`: Changes the mid and far rings live; a shrink frees what now lies outside them at once.
- `rush_collision`: Collision under `t` built at once from a grid already there, else its chunk's mid build raised to run now.
- `guard_collision`: The safety net under the car: every tile within `CAR_REACH_M` of it, and of where it will be in `collision_rush_s`, gets collision now if it has none.
- `collide_tile`: Tile `t`'s collision from the finest grid there; `None` when it already has one at least as fine or no grid exists.
- `horizon_cut`: The horizon cells whose chunk draws its own far or mid mesh (1 at `cz * blocks + cx`), or empty.
- `run_due`: Recuts everything the planner and finished jobs marked: holes first, then horizon blocks.
- `complete`: A finished build is attached once: its square's state gains the mesh, and its collision is built if the job carried it. A second result for the same job is ignored.
- `settle`: Finishes every queued job in queue order and recuts what that touched, so a test sees the finished state at once.
