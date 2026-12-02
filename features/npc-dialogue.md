# Character dialogue

`NpcDialogue` (`scripts/npc_dialogue.gd`) is a character talking to the player: a portrait leaning out over a black box at
the bottom of the screen, each page typing out letter by letter (`GameConfig.npc_text_chars_per_s`). Confirm / Back / a
click or tap shows the rest of the page, then turns it; after the last page it frees itself and emits `finished`. It sits on
CanvasLayer 100 with `PROCESS_MODE_ALWAYS` and swallows every input in `_input` while open, so a menu or the paused game under
it waits (keyboard, gamepad, mouse and touch all work). `NpcDialogue.open(parent, portrait_path, pages)`.

## The lines

Every line the characters say lives in `scripts/npc_lines.gd` (`NpcLines`): one const list per conversation, one string per
page. A `%d` in a page is filled with a number from the game by `NpcLines.fill` (the comment beside it says which).

## Portraits

`tools/render_npc.sh <name> <seed> [pose]` renders one limbless spectator from `crates/models` (`spectators.rs`, via `build/labs/labs.js`) (the same figures the game's
crowds use) head and shoulders on a transparent background via headless Chrome (`tools/npc_portrait.html`), and writes
`textures/npc/<name>.webp` (lossy with alpha, via `cwebp`). Render characters as they're needed.

| Character | Seed | Used |
|---|---|---|
| `tutorial` | 7578 | `LevelView.TUTOR` |
| `dispatcher` | 9042 | `LevelView.DISPATCHER` |
| `recipient` | 20288 | `LevelView.RECIPIENT` |

## The new player's welcome (Hafren level)

- No car (a new game): `LevelView._start_without_car` opens him while the camera circles the start shop, and the shop menu only once he is done: your money and what to spend it on.
- The first car bought sets `LevelView._tutor_on_drive`; after the reload onto the road `_ready` pauses the game and he says
  a delivery is waiting nearby. Driving resumes on dismissal, with the sat nav already leading to the pick-up point.
- Stopping there, once the Enter prompt shows (`_check_delivery` waits for `service_at()` while `_greet_at_pickup` is set), the dispatcher says how many deliveries the point has on
  offer (`_offered_at`) and that they pay on completion, and sets `_greet_at_drop`.
- The first real delivery completed: its recipient thanks the player and says how many jobs their own point has. No more
  delivery tutorial after that. The road talks go through `LevelView._talk`, which pauses the game.
- The flags are static vars, not saved: quitting mid-tutorial skips the rest of it.

Tests: `tests/headless/test_npc_dialogue.gd`.

## Rust game

The same tutorial runs in the Rust game: lines in `crates/game/src/pages/npc_lines.rs`, the speech box in `pages/npc_dialogue.rs`
(`Dialogue`, `build`, `sync`), the flags and queue in `world_systems/tutorial.rs` (`Tutorial`, `Talk`, `Game::begin_tutorial`,
`tutor_first_car`, `tutor_drive_off`, `greet_at_pickup`, `thank_at_drop`) and the box itself in `crates/app/src/shell.rs`
(`Shell::talk`, `drive_tutorial`, `end_talk`, `dialogue_go`). The game queues `Talk`s; the shell shows one when no menu is up,
pauses the game, and swallows all input (Enter / Space / Esc / pad South, East / click / tap turn a page).

- Intro: `begin_tutorial` fires once per run while the profile owns no car; the tutor says `WELCOME`, then the start shop's stock opens.
  It first settles the streamer at the shop (as `place_car_on`), so the shop's near ground is built before the intro camera shows it; without that, a fresh load (no saved pose) drew the shop over the coarse mid mesh and it floated.
- First car bought (`store::buy_in_game`, `first`): the sat nav delivery to `level_spawn_teleport` is set, and when the shop menu
  closes the tutor says `FIRST_DRIVE`.
- `check_delivery`: at that point the dispatcher greets once the car is under `level_service_max_speed` and a shop was opened
  since driving off; then the recipient thanks the first real delivery.
- Portraits: `Shell::load` reads `textures/npc/<name>.webp.tapn` (`Speaker::portrait`) and shrinks each to 288 px (`npc_dialogue::fit_square`);
  the speaker's is uploaded to the UI pass's second picture slot (`UiPass::set_portrait`, shader mode 3, `DrawList::portrait`) and drawn at
  `npc_dialogue::portrait_rect` before the box, so the box covers the bottom fifth (as `npc_dialogue.gd`). Still one UI draw call.
- Intro camera: when the welcome talk (the one with `then_store`) starts, the shell makes an `IntroCam` (`shell/orbit.rs` `Orbit` around
  `Game::shop_centre`, started from the chase camera's position) and `Shell::photo_eye` hands the renderer its eye every frame, like photo mode.
  It keeps circling while the shop menu is open, and when neither talk nor menu is up it is dropped so the chase camera returns. The HUD is hidden meanwhile.
- Shops: stopping at one (`Game::shop_at`, like `service_at`; `WorldSystems::shop_points`) paints the "SHOP" prompt and Enter / pad A
  opens it (`Shell::open_shop`, local). It counts for the dispatcher (`Game::entered_shop`) and circles the camera; a shop picked on the
  map (`open_shop(.., remote)`) does neither: its cards are drawn over the still-open map, Esc / Back / Start close them back to it (no
  pause menu), and a car bought there is driven once it closes (`OpenShop::swap`). A car bought at a
  local shop is driven at once; on leaving a local shop the car is put on its point (`Game::park_at_shop`, `_menu_point`).
- Dispatcher: `check_delivery` -> `pickup_waits(i)`: it greets only once the car has stopped at the point (`service_at() == i`) and a local shop was entered since driving off.
- Intro: `begin_tutorial` parks the car 50 m under the start shop; `IntroCam::hides_hud` hides the HUD while there is no car. With no car
  the stock page cannot be left: `shop_step` reopens it, and Esc / Start puts the pause menu over it (`OpenShop::paused`), reopening the
  stock when that closes (also while shopping after the first car, until Drive). Esc in a normal local shop opens the pause menu.
- Dialogue turns on Enter, Space, Esc, pad A / B, click, tap (`dialogue_go`); not Backspace or pad Start (swallowed), as `npc_dialogue.gd`.
- Not ported: Godot's engine-swap card in a local shop; cars bought from the map take effect on closing without a level reload; touch controls (Rust has none to hide).

Tests: `npc_dialogue.rs` unit tests (`portrait_rect`, `fit_square`), `shell.rs` (`dialogue_go`), `tests/game.rs` (`shop_at`, `pickup_waits`), `tests/pages.rs` (`store_up`).
