# Code notes: `crates/level`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/level/src/key.rs`

- `BAKE_VERSION`: Bump when the bake's maths changes; it is part of the key, so every published bake name changes with it.
- `FLAT_MARGIN`: Metres of ground past a road or gravel patch edge kept flat at its height. Part of the key (it shapes the bake), read from `level_road_flat_margin`.
- `MAX_BEND_DEG`: The bend limit, in degrees, that `bake::ground`'s `limit_bends` enforces on the road's height profile, keeping the pinned junction heights. Part of the key, read from `level_road_max_bend_deg`.
- `KEY_IGNORES`: Save fields the bake doesn't read (cover, fences, log piles, spectators, teleports, shops, rallies, plots, farms, farm cameras) and `neutralKey` (the stamp below); editing them does not stale a bake.
- `keys`: (source key, neutral key) for a level save's bytes; the neutral key is the name the `.bake.bin` is published under and the `neutral_key` the bake header records.
- `neutral_key`: `keys`' second half, for callers that only compare against a bake header.
- `level_key`: the key the game's stale-bake check compares with the bake header: the save's `neutralKey` stamp when it has one, else `neutral_key` of the save. A shipped save has its heights and trees stripped (`tools/ship_levels.sh`), so its own key would never match; the stamp carries the full save's key instead.

## `crates/level/src/roads.rs`

- `REACH`: Each road segment is listed in every bucket within this many metres of it, so a bucket's answer is only sure to be the nearest road up to this distance.
- `nearest_sample`: Uses the bucket when its best segment is within `REACH`, else scans every segment: further out, a bucket can hold a far road and miss a nearer one.
