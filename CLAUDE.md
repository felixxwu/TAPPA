# rally — project rules for Claude

The game is Rust in `crates/` (`game`, `ui`, `render`, `app`). Tests: `cargo test -p <crate>`. The Godot version was deleted; for old behaviour use `git log --all -- scripts/<file>.gd`.

The game is played on one authored level, Hafren Forest (`tools/levels/hafren_5km.json`, `level_path` in `config/game.toml`; see `features/level-editor.md`, `features/level-streamer.md`).

Read `features/README.md` first: it indexes every feature area and says where things live.

## Where things live

- Tuning values: `config/game.toml`. Catalogues: `config/catalogue/*.json`. Change values there, not in code.
- Art and import settings: `assets.json` lists every source file. Add a new asset by adding its line. Build with `cargo run --release -p import --bin import -- --out build/neutral` (`features/asset-importer.md`).
- Car physics geometry comes from `config::Catalogue::apply_car` (`crates/config/src/car.rs`).
- Input bindings: `crates/game/src/input/table.rs`.

## Checking visuals

- Render a state to PNG and look at it before reporting a visual change done (`features/debug-tools.md`).
- `./rust_start.sh` plays natively; `./web_start.sh` builds and serves the web build.
- A native render doesn't prove the web build works: browsers reject some shaders native accepts.

## Features and docs

- Update the relevant `features/` file in the same piece of work as any feature change.
- If `features/` is missing or wrong about something you looked up, fix it in the same piece of work.
- Cite code by file and symbol, not line number.

## Menus

- Every menu works with keyboard and gamepad (up, down, left, right, enter, back), not pointer only.
- A new or changed menu gets its navigation wired and a nav test (`crates/ui/src/nav.rs`, `crates/ui/tests`, `crates/game/tests/pages.rs`; `features/menu-navigation.md`).

## Comments (enforced by `crates/config/tests/no_comments.rs`)

- In `crates/`, the only comments allowed are `// SAFETY:` directly above `unsafe` code and one `//!` line at the top of a module. No other `//`, `///`, `/* */`, `#[doc]` or `reason = "..."`. No comments in `.wgsl` shaders; `//#if` directives are code.
- Put knowledge elsewhere: a test for a rule, a name or type for a unit or meaning, `features/code-notes/<crate>.md` for notes on a file (read it before changing the file), or `features/` for outside constraints. Otherwise delete it.
- Deliberate shortcuts (`ponytail:` notes) go in `todo/`.

## Draw calls and LOD

- Web is draw-call bound. Merge static parts into one mesh and one material, draw repeats as instances, and never ship draw-per-instance or mesh-per-part designs (`features/renderer.md`, "Draw-call budget").
- Everything in the world has LODs except cars. LODs must not add draw calls. Switch distances come from the maths in `features/renderer.md`, "Level of detail".
- Check any change that adds peak draw calls with the web replay benchmark (`features/benchmark.md`).

## P overlay

- Everything drawn on screen has a stats entry in the P overlay (count, per-LOD count, tris, draw calls). A new drawn object isn't finished without one. The overlay is `Perf` in `crates/app/src/shell.rs`; `features/rust-game.md`.

## Labs and generated models

- Labs (`tools/*_lab.html`) are Rust. Generation and rules live in crates shared with the game, reached through `crates/labs` (`tools/build_labs.sh`). The page's JavaScript is UI only.
- Generated models are never shipped as exported `.glb`. The generator goes in `crates/models`, and the bake writes it into the level's `.buildings.bin` (one material, shared atlas, vertex colours). See `features/shop-lab.md`.

## Images and UI text

- Shipped images are lossy WebP at quality 90 with lossless alpha, converted at build time (`features/asset-pipeline.md`). Keep source images untouched. Don't add lossless or PNG exceptions without asking.
- Jersey 10 is drawn only at `ui::theme::FONT_SIZE` or an exact multiple of it (titles are twice it). Never shrink the font; make the widget bigger or the text shorter. Keep text on whole pixels (`features/ui-design-system.md`).

## Plans and todos

- Before medium or large work, write a short plan in `plan/<topic>.md` and keep it updated. `plan/` is git-ignored scratch.
- `todo/` holds specs. Read the relevant spec before implementing, keep it in sync as items land, and check its dependencies first.
- Ground new specs in real code (files, symbols, config fields you have verified). Brainstorm with the user before committing to one.
- Ask before removing completed items from a spec, or deleting a spec whose items are all done.

## Testing

Rules and commands are in `features/testing.md`. The essentials:

- Strict TDD: a request becomes a failing test before any code.
- Never test tuning values or depend on a specific catalogue entry. Test logic with synthetic input (`physics::testing`).
- Subagents never run tests. The parent runs targeted tests after all subagents report.
- Run only targeted tests. The full workspace or a whole crate only when the user asks.
- Fix every failing test you see, including ones that were already failing.

## Models and subagents

- Sonnet drives by default. Opus plans up front only for architectural work: a new system, an unsettled design, or a broad change to shared physics, config or core setup.
- Escalate to Opus only when the same test fails twice after real fixes, or a result can't be diagnosed. Hand it the failure: what was tried, what broke, the symptom.
- After two wrong attempts at the same problem, stop and replan rather than trying a third variation.

## Shared checkout

- Assume other agents are editing this tree. Never `git stash`, `git checkout -- <file>`, `git restore` or `git reset --hard` to isolate a failure. Report the failure, with output, and leave the changes in place.
- Commit only your own paths. Never `git add -A` or `git commit -a` with unrelated changes present.
- Before editing shared files (physics, config, `config/game.toml`, core setup, `features/`, `todo/`) or running tests, use `ListAgents` and `SendMessage` to say which paths you are taking.
- In a remote cloud environment (`CLAUDE_CODE_REMOTE` is `true`), don't check in with peers: skip that `ListAgents` and `SendMessage` announcement.

## Environment

- Rust comes from rustup (`~/.cargo/bin`); the toolchain is pinned in `rust-toolchain.toml`.
- Work directly in this checkout: no worktrees, and no new branch without the user's consent.
- After every push, watch CI with `gh run watch <id> --exit-status` in the background, and fix any failure the push caused.
- Only in a remote environment (`CLAUDE_CODE_REMOTE` is `true`): develop on the harness-assigned branch, then merge it into `main` and push `main` as the last step. Locally, never merge to `main`.
