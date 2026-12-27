# Code notes: `crates/props`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol (see CLAUDE.md, "Comments").

## `crates/props/src/bush.rs`

- `Bush`: One bush as it stands in the world, metres. `height` and `radius` already include `scale`; `scale` is kept for the drawn row, because the mesh is built at the recipe's size.
- `Bush::on_ground`: The foot is the lowest ground under the rim, so on a slope the bush sinks in rather than showing its underside, but at most a third of its height (`SINK_LIMIT`) below its centre so a steep bank doesn't swallow it.
- `standing_row`: The 3x4 instance matrix (rows first) of an upright, turned, evenly scaled mesh. Grass uses it too.
