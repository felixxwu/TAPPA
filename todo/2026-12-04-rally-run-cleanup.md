# Rally runs: clean-up

**Status:** 2026-12-04. Follows `todo/2026-12-04-rally-run-mode.md` (phases 0-3 and the tape are in). Depends on: nothing; do it before phases 4-7 so they build on a smaller code base.

## 1. Delete the unreachable free-roam code (rest of phase 0)
The entry points are cut (pause rows, map, shop and delivery-point prompts) but the code is still there. Remove, compile, and fix what breaks:
- Pages and their `Menus` views, effects and tests: `pages/{store,garage,rest_stop,tuning,deliveries}.rs`, `View::{Garage,Tune,Parts,Store,Deliveries}`, `Effect::{Buy,Drive,TogglePart,StockTires,FitEngine,Tune,StartDelivery,StartDeliveryHere,OpenMap}`, `open_store`, `open_service`, `store_up`, `service_up`, `set_parts`, `set_cars`, `set_tune`, `set_deliveries`; `crates/game/tests/pages.rs` (`store_tests`, `car_cards`, `rest_stop_back…`, `every_card_icon_file…` parts, the delivery-prompt test); registry entries.
- `PauseModel::level()` and its Map/Deliveries/Garage/Parts/Tune car rows (tests use it); `host_icon`.
- Shell: `shop`, `OpenShop`, the `Effect::Buy` and `Drive` handlers, `sync_parts`/`sync_deliveries`, `live` map page (`LiveHud.page`, `MapPage`, `map_touch`, `crate::map_input`), the `previews` strip if nothing else uses it.
- Game: `service_at`, `shop_at`, `offered_rows`, `delivery_info`, `start_delivery_at`, `buy_car_at`, `buy_part_at`, `stock_item`, `park_at_shop`, `shop_centre`, `trace_state.delivery` and `done`, `Nav` (sat nav: `hud/nav.rs`, `route_arrow.rs`, the beam and arrow draws in `props.rs`), cargo (`cargo_aboard`, `set_load`, `render/cargo*`), teleport points (`systems.points`, `last_point`, `names`, `respawn_name`; `respawn` goes to the spawn only), `yard` (for-sale cars on shop forecourts: scenery now, decide: keep or drop), `talk`/NPC dialogue, `profile.parts` (bought parts per car), `level_deliveries_done`, `level_delivery` in `persist.rs`.
- Level data and tools: `teleports`, `shops` stock, `farmSites`, `plots`, `farmCameras` in `hafren_5km.json` and the level editor; `tools/levels` readers.
- Docs: `features/` pages for deliveries, shops, garage, map, sat nav, loot/part shop (`loot.md`, `menu-navigation.md` parts and store bullets, `level-editor.md` teleports); delete what no longer exists, don't leave "removed" stubs.
- Keep: `rallies` start/finish points and crowds (stage starts), `fitting` (run cards), `deliveries::graph` (move it out of `deliveries.rs`, e.g. `roads.rs`, and delete the rest), baked shop and farm buildings as scenery.

## 2. Check what couldn't be checked here
- `crates/game/tests/run_level.rs` needs `tools/levels/hafren_5km.bake.bin` (fetch or `tools/bake_level.sh`; the local Rust bake took over 40 minutes without finishing here). Run it, fix what shows.
- Look at the run in the viewer: main screen over the orbit, stage start, countdown, delta HUD, tape and crowds at a junction, draft cards, result. Check the web build too (shader rules in `CLAUDE.md`).
- Run the font-based navigation tests (`crates/game/tests/pages.rs`, they skip without `build/neutral/fonts`) and the whole suite with `TAPPA_PARITY_REQUIRED=1`.
- P overlay: confirm the "junction tape" row shows and counts one draw.

## 3. Small fixes noticed
- The stage route can start on a rally point's nearest sample that is off the road graph's main part (3 of 40 starts failed per length in `stage_check`): retry already covers it, but log when all `START_TRIES` fail instead of ending the run.
- `Game::run_seed` mixes tick, stats and money; a fixed `--seed` for tests and replays would help.
- `Shell::run_step` pauses and unpauses the game by hand; fold it into `holds_pause`.
- `Menus::open_run` keeps the cursor only when the title matches; give `RunPage` an id instead.
- Run state is not saved: closing the tab mid-run loses it (intended, "crash = quit"), but the stage's forced weather and tape crowd are cleared only on the main screen. Clear them when the app boots.
- `crates/bake/examples/stage_check.rs` adds `game` as a dev-dependency of `bake`: move it to `crates/game/examples` with `bake` as the dev-dependency if the cycle ever matters, or turn it into a test on a small synthetic road set.
- `config/game.toml` `run_*` keys are placeholders (pay, speeds, class pay); tune after the AI-driver targets (plan phase 7).
