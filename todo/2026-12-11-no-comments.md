# Remove comments from crates/

The rule is in `CLAUDE.md`, "Comments (enforced)". `crates/config/tests/no_comments.rs` fails until
every crate below is converted. Convert one crate at a time: each comment becomes a test, a name or
type, a `features/` entry, or is deleted. Then `cargo test -p <crate>` (and its dependants' builds).

Status: every crate is converted and the lint passes. Small crates (config_derive, gdcompat, level, props,
net, import, config, synth, assets) got real tests, names and types; the rest went into
`features/code-notes/<crate>.md` verbatim. On 2026-12-27 the notes that only restated a name, and those whose
code was gone, were deleted (340 of 2,944), and `crates/config/tests/code_notes.rs` now fails when a note names a file
or symbol that no longer exists. Remaining: when a file is changed for another reason, turn the notes on it that
state a rule into tests, and delete them.

Crates by comment count, smallest first. Tick each when its comments are gone and it builds and passes:

- [x] config_derive (1), gdcompat (8), level (16), props (16), net (17), import (18)
- [x] config (25), synth (29), assets (32)
- [x] bake (47), labs (48), terrain (51)
- [x] platform (63), engine_sim (71), ui (75)
- [x] physics (206), models (214)
- [x] app (311), render (358 + 98 lines in `.wgsl`)
- [x] game (1326)

Open: `ponytail:` notes (game) move here as items when their crate is converted.

After stripping a crate, check every changed file still opens with a complete one-line `//!` summary: a multi-line header loses its later lines.

## Known shortcuts moved out of comments

- `net/signaller.rs` `send` and `next_message`: a failed signal write or poll is dropped, not retried at once; the guest's connect timeout reports a write that never landed. Add retries if handshakes fail on flaky networks.
- `game` `tick_stunts`: the car counts as a circle, so a tree off a corner reads a little far; use the hull if that shows.
- `game` `lobby_now`: the lobby clock is game ticks, so it stops while paused; swap for a host clock if the wait must run behind a menu.
- Done: `game` `half_length` (spectating) reads the watched car's length from its catalogue row.
- `models` `clip` (earcut): only the second filter-and-retry pass is kept; add the last-resort passes (cure self-intersections, split) if an outline ever needs them.
