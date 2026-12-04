# Rally runs: Roguelike Rally's loop on Hafren

**Status:** 2026-12-04. Phases 1-3 are in (see `features/rally-runs.md`): stages, chained runs, pay, losing, draft, menus, delta HUD. Phase 0 is half done: the farm mode is deleted and the delivery, shop and map entry points are cut, but the old pages' code (`pages/{store,garage,rest_stop,tuning,deliveries}.rs`, the map page, `Menus` views for them) is still there, unreachable. Open: junction tape (phase 1), phases 4-7. Target: the Rust game.

## The loop
1. Start a run from a menu (title or pause).
2. Stage: countdown, timed drive from start line to finish line.
3. Beat the target time: get paid, pick 1 of 4 cards (Repair + 3 random upgrades, for this run only).
4. Next stage is longer, with a tighter target, more crowds and worse weather.
5. Too slow or wrecked: the run is over. Clear every stage: victory bonus.
6. Between runs: spend money on cars, part levels (stronger cards) and perks.

## Reuse
| Need | Already in TAPPA |
|---|---|
| Start and finish | `rallies` in the level JSON, `Game::set_rally`, baked start lines, crowds |
| Stage route and progress | road `graph` (keep it when deliveries go), `route_arrow::nearest_point` / `ahead`, `Nav` |
| Upgrade cards | parts catalogue + `level` scaling (`fitting::magnitude`), card carousel |
| Applying upgrades | `fitting::field`: run parts merge into the car's parts, no new path |
| Wreck / repair | `Damage`, wreck page, heal |
| Perk triggers | `Stunts` (drift, near miss, bowling), nitrous |
| Money, shops, saves | `profile.money`, store pages, `profile.doc` |

## New
- `world_systems/run/`: run state, stage builder, target time, card draw, perks.
- Junction tape: when a stage is set up, every junction exit the route doesn't take gets a tape barrier across it (no hitbox) with a spectator group behind it. The tape is one instanced draw with LODs and a P-overlay entry. Spectators go through `Spectators::set_extra`; cleared when the stage ends.
- HUD: only a live delta against the target pace (no running stage time) at your point on the route (green ahead, red behind), no split pop-ups, plus the existing minimap (distance to finish in its box) and gauge dial. No pacenotes.
- Menu backdrop: every menu page draws over an orbiting camera (reuse `shell/orbit.rs` `IdleOrbit`, `features/camera.md` "Idle orbit"). Before a run (main menu, class and car select, shop, perks): orbit a random scenic spot on Hafren, picked from a list of spots. After a run (run over, victory): orbit the car where it ended. Stage cleared and the draft: orbit the car too.
- Pages: run start (with shop), draft, result. All with keyboard/gamepad nav + tests.

## Phases
0. Remove the farm story mode, deliveries and world shop visits (code, docs, tests). Farm buildings stay in the level as scenery.
1. One timed stage on a random DFS route, started from the Dev page, with junction tape and spectators.
2. Run of chained stages, pay, losing.
3. Upgrade draft.
4. Checkpoints (respawn points).
5. Stage variety, difficulty scaling, coins.
6. Perks, part levels, lifetime stats.
7. Target time from an AI-driver simulation (own plan). Until then: a simple time per km.

## Rules
Synthetic data in tests, never pin `run_*` values. New drawn things get LODs and a P-overlay entry, and add no draw calls per instance. Update `features/` (new `rally-runs.md`).

## Decisions (2026-12-04)
- **Stages:** start at an existing rally start or finish point (any of them, turned to face the way the route leaves). From there, a random walk picks left or right at each junction and backs up at dead ends so the route never crosses itself (or comes back near itself). The finish line goes mid-road at exactly the target length, on plain road with no gravel pad. Checked 2026-12-04: Hafren has 89 km of road and 107 junctions; a 2 km stage passes about 4 junctions (0–12), and 400 tries gave 354 different routes.
- **Between stages:** teleport to the next start.
- **Spectator hit:** time penalty during a stage.
- **Length:** at least 2 km for the first stage, longer each stage.
- **Target time:** run a real car simulation (an AI driver along the route) and scale its time by a difficulty multiplier. This is its own piece of work and needs its own plan.
- **Car:** a stock car each run; progress between runs comes from perks and part levels.
- **Coins:** yes, as pickups along stages (one instanced draw, LODs, a P-overlay entry).
- **Farm story mode and deliveries:** removed first (Phase 0), before any run code. Retire `todo/2026-12-01-farm-story-mode.md`.
- **Starting a run:** from a menu, no driving to an HQ.
- **Shops:** cars, parts and perks are bought in the run menu, not at world shops. Shop buildings stay as scenery.
- **Run:** 8 stages, then victory.
- **Too slow:** over the target at the finish ends the run.
- **Between runs:** menu only, no free roam. Phase 0 also removes free roam (map teleports, service points).
- **Quitting:** quitting a run loses it; no resume.
- **Upgrade pool:** Repair + the catalogue's boosts (Lightweight, turbos, supercharger, nitrous, quick shifter, brakes, ABS, aero, radiator, roll cage) and drivetrain kits. Tyres are not in the pool.
- **Car classes:** every car has a `class` (1, 2 or 3) in `config/catalogue/cars.json`. A run is entered in one class with a car of that class. Each class's target times come from one reference car per class (so a better car within a class makes the run easier). Higher classes pay more per stage. A class's runs become available once you own a car in it. Tests never assert which car is in which class.
- **Class split:** 1: Acty, Twingo, Focus. 2: MX-5, 911, F150. 3: XJ-S, Charger, Viper. The Beast is class 4 on its own and sets its own targets. The reference car for a class's targets is the middle one of the class, so the stock slowest car needs upgrades to finish a run.
