# Code notes: `crates/bake`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/bake/examples/run_balance.rs`

- `(module)`: Balance report for rally runs on sample Hafren stages. Fits the `run_effort` table (how the lead over the ghost shrinks stage by stage, from the starter car against the first opponent) and each opponent's `ghost_effort` (so the fastest car a player could own by then, with no bought parts, has the same lead), assuming the player always takes the upgrade that saves the most time. Timed by the target pace's own speed profile, so it compares cars with each other and with the ghost, not with a human. `cargo run --release -p bake --example run_balance`.
- `DRAFTS`: Random drafts per car for the typical run, and the share of picks the player spends on Repair (one in this many).
- `FIRST_LEAD`: The starter car's lead over the first opponent's ghost on stage 1 (a perfect driver against the ghost), and the share of it left on the last stage. A player who just beats stage 1 can't drive much closer to perfect by the end.
- `picked_levels`: One run's system levels after `picks` drafts, taking the offer `seconds` likes best.
- `main`: The tables are a perfect driver's; the game multiplies `run_effort_scale` on top.
- `main`: Racing lines of a few stages of each length.
- `main`: The average time of car `id` on stage `k` over random drafts.
- `main`: A conversion counts only once taken.
- `main`: The starter against the first opponent sets the lead every other rally is matched to.
- `main`: What the player could own by then: the starter and every opponent before it in PI order, each already won.

## `crates/bake/examples/stage_check.rs`

- `main`: No visibility bake here, so no ground heights: only the finish's straightness is checked.

## `crates/bake/src/build.rs`

- `tree_transform`: a turn of `rot` degrees about up, scaled (w, h, w), as 12 f32s: the three basis rows, each followed by one origin component (the layout `LevelBake::tree_xf` stores and `physics` `Trees::new` reads).
- `set_visibility`: stores the sorted tree ids each viewpoint row sees as differences from the row before, restarting from empty every `VIS_KEY` rows.

## `crates/bake/src/compare.rs`

- `compare`: Prints every difference; true when nothing differs.

## `crates/bake/src/ground.rs`

- `chains`: a save's road chains; an older save's single `road` is one chain.
- `parse_yards`: The save's `gravelYards`: gravel polygons that leave the terrain under them as it is (a farm's courtyard).
- `seg` (field of `Ground` and its samples): Index of the spline segment (node i to i+1 of its chain) each road sample lies on.
- `junctions`: Where roads meet: (x, z, half-width).
- `returns_to_end`: a chain's own nodes that come back to one of its ends after leaving it; the nodes still beside the end don't count.
- `Visit`: one pass of a chain within `JUNCTION_REACH` of a junction. A chain that loops back has several, and each must be brought to the junction's level, or the road has a step where it meets itself.
- `junction_at`: (weight, junction half-width).
- `Ground::build`: each chain's Hermite spline, smoothed level, bend flattening, junction and patch levelling. A sample no further along than the one before it (two nodes on one spot) is skipped, since a zero-length step has no slope.
- `ease_yard_ends`: A road that ends inside a gravel yard comes down to the terrain's own height there over `YARD_EASE_SLOPE` of climb, since the ground past the road's end keeps its natural height and would otherwise stop at a ledge. The ease ends before the first pinned sample (a junction or a levelled patch), however short that makes it: moving one road of a junction would leave a step between the roads that meet there.
- `level_patches`: each patch's level, and the roads easing onto it.

## `crates/bake/src/key.rs`

- `(module)`: Re-exports `level::key::keys`, which computes the key (see `features/code-notes/level.md`).

## `crates/bake/src/main.rs`

- `(module)`: `bake <save.json>` writes the bake, `bake --key <save.json>` prints its neutral key, `bake --compare A B` diffs two bakes' decoded bytes, `bake --ui-palette` prints the graded UI palette (`ui_palette.rs`).

## `crates/bake/src/visibility.rs`

- `GROUND_SLACK_M`: The ground hides trees as if it were this much lower, so a tree it only just covers is still drawn.
- `AlphaMask`: A tree sheet's alpha channel, row-major, top row first.
- `windows`: Which ground window each row is drawn in: the ground mesh is rebuilt, on a grid starting at the window's corner, once the viewpoint is `WINDOW_M` from the last rebuild or a new road starts. Windows never depend on how many rows other roads have, so editing one road leaves the others' windows alone.
- `height_blocks`: One hash per BLOCK² square of the height grid, so a window's key can cover thousands of cells by hashing a few dozen block hashes.
- `render_cached`: `render`, but each ground window (a run of rows drawn on the same ground) is reused from `dir` when nothing it can see has changed; otherwise it is rendered and saved there. A window's key covers its viewpoints, the ground heights within reach and the trees within reach (by content, not id, so adding a tree elsewhere keeps it valid), and this file's source. It doesn't cover `LevelBake::height` (`crates/assets/src/bake.rs`), so delete `target/bake-cache` after changing how that reads the ground.
- `encode_rows`: Rows as positions in `candidates` (ascending tree ids), so the file stays valid when ids elsewhere shift.
