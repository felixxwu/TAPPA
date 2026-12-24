# Loading — the level-load pipeline

How the game loads Hafren Forest, when the loading cover lifts, and what the cover shows.
Start here before optimising load time.

Related: [level-streamer.md](level-streamer.md) (the tile streaming),
[testing.md](testing.md) (which tests need the baked level files).

**Tests:** `crates/game/tests/pages.rs` → `loading_dots_cycle_and_tips_rotate_unless_locked`; `crates/app/tests/loading_screen.rs` → `after_the_loading_screen_the_game_is_visible_and_not_black`; `crates/render/tests/wgsl_valid.rs` parses every shader including the rear-view mirror.

## The pipeline

`crates/app/src/play/startup.rs` drives it, behind the loading cover:

| step | where | what it does |
|---|---|---|
| Boot | `setup` | opens the GPU, loads the start car and the shell (fonts, UI) in parallel, then `Shell::begin_loading` puts the cover up |
| Fetch | `game_loop::load_game_on` (started on the second frame) | takes the level bake `load_car_as` already decoded for drawing (`Level::Baked`), and reads the level JSON, the buildings bake, the stage recording and the spectator models together (`platform::load_many`) |
| Build | `Game::load` (`crates/game/src/load.rs`) | builds the level, car and streamer around the spawn pose |
| Start | `start_play` | attaches audio, `World::settle_game` draws until the renderer has nothing pending, then `Persist::start_in` restores the saved profile |
| Settle | `lift_loading_when_settled` | waits until no streaming job, streamer queue or ground-cover change has happened for `SETTLED_FRAMES` frames in a row, then `Shell::end_loading` drops the cover |

`Shell::reboot` (after "new game" wipes the save, or the account page asks to reload) closes the menus and puts the cover back
up the same way.

## The cover

`crates/game/src/pages/loading.rs` holds the cover as plain state (`Loading`) stepped by
the frame time in `Shell::prepare`, and its UI tree (`build`, `sync`):

- **Tip line:** a random pick from `TIPS`, switched to a different tip every `TIP_CYCLE_S`
  seconds so a long load doesn't sit on one sentence. Each tip is a short, standalone fact
  about the game that must read correctly on its own, since the player sees one at a time.
- **`set_step`** replaces the tip with the caller's own status text and locks it, so the tip
  cycle never overwrites it.
- **`pin_title`** fixes the headline so later `set_title` calls leave it in place.
- **Dots:** the headline's trailing dots animate 0 → 3 every `DOT_STEP_S`. They are a
  separate label with a fixed minimum width, so the centred headline doesn't shift as dots
  come and go (Jersey 10 isn't monospace). `set_title` strips a trailing "…" so the static
  character and the dots don't stack.

While the cover is up `Shell::input` ignores input and the HUD is not drawn.

## Frame rate during the load

There is no separate loading cap: the player's frame cap (`crates/game/src/shell/fps.rs`, the
`target_fps*` keys in `config/game.toml`) applies throughout.

> When measuring load time in a browser, **keep the tab foregrounded**: Chrome suspends
> `requestAnimationFrame` in a background tab, which stalls the game loop.
