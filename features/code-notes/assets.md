# Code notes: `crates/assets`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/assets/src/level_json.rs`

- `mark_lossless_as_having_alpha`: `image-webp` always decodes lossless WebP as RGBA. For an image without alpha it does so in a buffer of its own and copies RGB out, so Hafren's 25 MB cover grid needed 167 MiB while it was decoded. With the header's alpha bit set it decodes straight into our buffer (95 MiB). The bit changes no pixel values. This is only for the level's lossless rasters; a lossy one is decoded as before.
- `first_channel`: works inside the decoded buffer, so the grid never exists beside it as a second allocation.
