# Rally runs: Roguelike Rally's loop on Hafren

**Status:** draft 2026-12-04, no code yet. Target: the Rust game.

## The loop
1. Drive to a rally HQ and start a run.
2. Stage: countdown, timed drive from start line to finish line.
3. Beat the target time: get paid, pick 1 of 4 cards (Repair + 3 random upgrades, for this run only).
4. Next stage is longer, with a tighter target, more crowds and worse weather.
5. Too slow or wrecked: the run is over. Clear every stage: victory bonus.
6. Between runs: spend money on cars, part levels (stronger cards) and perks.

## Reuse
| Need | Already in TAPPA |
|---|---|
| Start and finish | `rallies` in the level JSON, `Game::set_rally`, baked start lines, crowds |
| Stage route and progress | `deliveries::route`, `route_arrow::nearest_point` / `ahead`, `Nav` |
| Upgrade cards | parts catalogue + `level` scaling (`fitting::magnitude`), card carousel |
| Applying upgrades | `fitting::field`: run parts merge into the car's parts, no new path |
| Wreck / repair | `Damage`, wreck page, heal |
| Perk triggers | `Stunts` (drift, near miss, bowling), nitrous |
| Money, shops, saves | `profile.money`, store pages, `profile.doc` |

## New
- `world_systems/run/`: run state, stage builder, target time (from route bends), pacenotes, card draw, perks.
- HUD: timer, target, split times, pacenote card.
- Pages: HQ, draft, result. All with keyboard/gamepad nav + tests.

## Phases
1. One timed stage on an authored rally, started from the Dev page.
2. Run of chained stages, pay, losing, save/resume.
3. Upgrade draft.
4. Pacenotes and checkpoints.
5. Stage variety and difficulty scaling.
6. Perks, part levels, lifetime stats.

## Rules
Synthetic data in tests, never pin `run_*` values. New drawn things get LODs and a P-overlay entry, and add no draw calls per instance. Update `features/` (new `rally-runs.md`).

## Decisions (2026-12-04)
- **Stages:** random route from a start point: at each junction pick left/right at random, using a DFS that backtracks so the route never crosses itself. Add more start/end points to the level as needed.
- **Between stages:** teleport to the next start.
- **Spectator hit:** time penalty during a stage.
- **Length:** 1–2 km at first, longer each stage.
- **Target time:** run a real car simulation (an AI driver along the route) and scale its time by a difficulty multiplier. This is its own piece of work and needs its own plan.
- **Car:** a stock car each run; progress between runs comes from perks and part levels.
- **Coins:** yes, as pickups along stages (one instanced draw, LODs, a P-overlay entry).
- **Farm story mode:** replaced by runs (`todo/2026-12-01-farm-story-mode.md` to be retired).
