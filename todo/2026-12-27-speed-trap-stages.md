# Speed trap stages and boss loops

**Status:** 2026-12-28. Built; sections 2, 3 and 5 were then changed by Felix (see "Changed on 2026-12-28"). The speed log it builds on is in the working tree (`run/speed_traps.rs`, `features/debug-tools.md`, "Speed log").

**Depends on:** nothing.

Points marked *(assumed)* were not put to Felix; the rest are Felix's decisions or follow from them. New numbers go in `config/game.toml`. Paths are under `crates/game/src/world_systems/` unless they start with `crates/`.

## The run

| Stage | Kind | Ends the rally? |
|---|---|---|
| 1, 2, 4, 5 | Speed traps: 10 traps, a speeding ticket for each one beaten | Only by quitting |
| 3, 6 | Boss: laps of a 1-3 km loop against the opponent | Yes, if lost with no retry left |

- Tickets buy upgrades between stages, from three random cards.
- Unspent tickets carry over to the next stage and are lost when the rally ends *(assumed)*.
- Beating the boss on stage 6 wins the rally and the car, as the last stage does today.

## Changed on 2026-12-28

Felix played it and asked for this. It replaces what the sections below say.

- **Upgrade cards are back**, with the slot-machine spin, each a whole level of one system. The 5% steps, the list page, undo and the split gearbox are gone.
- **Tickets pay for them.** Price by the share of the stock PI a card adds (`run_card_pi_share`), so about one good card a stage. Buy any or all of the three. A bought card shows Sold.
- **Reroll** deals three new cards for 1 ticket, 1 more each further time on a visit. **Repair** (3 tickets, or all you have when the page opens if fewer) is beside it.
- **PI range to enter a rally**, 80% to 93% of the prize car's stock PI (`run_entry_min`, `run_entry_max`). The first always lets the starter car in. Tune by playing.
- **The boss's difficulty is fixed** (2026-12-29): the middle of the range times `run_boss_pi_mult`, whatever the player drives. Nothing grows stage by stage.
- **Trap limits follow the player's car** (2026-12-29), upgrades and parts included, from 60% of a perfect driver to 100% (`run_trap_skill`, `run_trap_skill_last`). The spots are the same for everyone.
- **Garage parts cost less** (`run_part_price_per_pi` 300 to 120), so players can tune a car into range.
- **Multiplayer:** the same cards, limits and boss for everyone; tickets, purchases and rerolls are each player's own.
- **Traps stand at corners** (2026-12-30): one per corner exit, ranked by the share of speed a sloppy driver loses, none on the finish line for its own sake, and the stage grows until it holds all 10. This replaces "Place" in section 1 (`features/rally-runs.md`, "Speed trap stages").
- **5 stages, one boss** (2026-12-29): stages 1 to 4 are speed traps and stage 5 is the only lap race (`run_stages` 5, `run_boss_every` 5). Where the text below says stages 3 and 6, it is the old layout.

## 1. The traps

**Target.** The speed at that spot of a simulated driver using a share of the car's grip and brakes and all of its power, on the racing line. The share rises evenly from 70% at the first trap (`run_trap_skill`) to 95% at the last (`run_trap_skill_last`).

- The car is the player's car without garage parts or bought upgrades, in the stage's weather and on its road surface (`Game::trap_car`). Always healthy, without nitrous, and with the car's default tuning, so detuning cannot lower a target *(assumed)*.
- The target is rounded to a whole mph and fixed when the stage is built. Reaching it exactly counts, compared with the same rounded speed the dial shows.
- It is made as fast as it would be after spending 5 tickets for every trap stage so far (`run_boss_tickets_per_stage`), so upgrades always make traps easier.

**Place.** `StageLog::trap_spots` already picks spots where the car is gaining speed, after the first braking point, where a perfect and a sloppy driver differ most. Move it out of `StageLog` into a function the log and the game share.

- Exactly 10, the last on the finish line, at least 60 m apart. If a route has fewer, try the next route, as `run_place_stage` does for other rules.
- Stages are 1.5 to 2 km *(assumed)*. Measured on 12 random routes per length with three cars: at 1.5 km 34 of 36 held all 10 traps (the slowest car had 7 and 9 on two of them), at 2 km all did, and at today's 750 m many did not. Trap stages have their own length keys (`run_trap_stage_m` 1500, `run_trap_stage_step_m` 100 more for each stage), because `run_stage_first_m` also sets the timed stages and lobbies.
- If no route in `run_trap_route_tries` holds 10, the one with the most is used, so a rally can always go on.

**Counting.**

- Only the first pass of a trap counts, as in `FirstPass`. Read the speed where the car crosses the trap, not at the nearest route sample.
- The car must be on the route (`stage::on_route`).
- Cutting loses the traps skipped and the next one. What counts as a cut is what costs time on a timed stage (`Run::cut_penalty`), so running a little wide is free. A reset loses the next one, so nobody can back up for a second run-up.
- No clock, target time or ghost on these stages, so no cut or reset time penalty and no speed bonus *(assumed)*. Stage pay, coins and stunts stay.
- Nitrous works as everywhere else. The targets leave it out, so a burst helps at a trap, and its heat limits how often.

**Ending.** Crossing the finish ends the stage. A wreck ends it too: tickets already earned are kept, there is no stage pay *(assumed)*, and the rally goes on. The car must be repaired, which costs `run_ticket_repair` tickets, or what there are. A solo player with the stage's free restart left can instead restart the stage, which takes back that stage's tickets.

**How hard is 70% to 95%?** The gap between skill levels is small, so check by playing that a consistent driver does not swing between few and nearly all tickets:

| Car | 70% | 80% | 90% | Perfect |
|---|---|---|---|---|
| Acty | 43 mph | 46 | 48 | 50 |
| MX-5 | 60 | 64 | 67 | 70 |
| Beast | 76 | 81 | 86 | 90 |

Averages over the traps of 1.5 km stages, 60 m apart, dry.

## 2. Tickets and upgrades

**Size of a step.** One ticket raises one system by whatever share of its full effect adds `run_ticket_pi_share` (0.05) to that car's PI, worked out per car, because the same part is worth very different amounts:

| PI gain today, first level / most | Acty | MX-5 | Beast |
|---|---|---|---|
| Engine | 81% / 151% | 23% / 34% | 4% / 4% |
| Tyres | 11 / 20 | 21 / 40 | 31 / 63 |
| Weight | 28 / 67 | 16 / 35 | 10 / 19 |
| Downforce | 10 / 17 | 27 / 52 | 28 / 60 |
| Brakes | 3 | 6 | 11 |
| Streamlining | 24 | 5 | 2 |
| Gearbox | 5 | 5 | 2 |
| Nitrous | 40 / 77 | 14 / 22 | 3 / 3 |

- At most 12 steps per system (`run_ticket_steps_max`), fewer where the full effect runs out first *(assumed)*.
- Find the step on the stock car with `perf::raw`, the way `perf::effort_for` searches, and keep it with the stock PI. Every later step of that system is the same size.
- **Gearbox** splits in two: quicker shifts with closer ratios, and the **limited-slip diff** (`diff_lock_axle`) as its own system. The pace model does not see a diff, so its steps are set by hand in `parts.json`, like `price_pi`: one step, straight to the full `diff_lock_*` value.
- **Streamlining** gets a stronger full effect, so fast cars have more than one step to buy.
- **Indestructible** and the **AWD conversion** are not small steps. They cost several tickets: 5 and 6. AWD is offered only where it is today (`Game::run_pool`).
- Garage parts work as now. Tickets add on top of them.

**Where:** `Run::taken` counts tickets per system. `fitting::apply_part` takes a whole level today and needs a share of the full effect instead. `follows` parts (turbo, aero kit) grow with the same share.

**Upgrade page.** Replaces `Screen::Draft`. It lists every system with its steps bought and left, the price and "+n PI", and the tickets in hand. Buy as many as you like, then Continue. A purchase can be undone until Continue *(assumed)*.

- **Repair** is on the same page and costs 3 tickets for a full repair *(assumed)*. There is no damage report: health is a figure on this page.
- Works with keyboard and gamepad, with a nav test (`features/menu-navigation.md`).
- Save & quit moves here, and a solo run also saves itself after each cleared stage and each purchase. `SavedRun` gains the tickets in hand and drops the offer and rerolls. A save from before the change is ended as a quit run, as `discard_saved_run` does *(assumed)*.

## 3. Boss stages

**Loops.** `stage::build` never lets a route touch itself, so loops need their own finder. A trial search found 35 loops of 1 to 3 km. 20 of them never pass within 14 m of themselves, have no turn over 120° and have a 40 m straight for the start line. Eight share less than half their road with each other:

| Length | Height range | Near (x, z) |
|---|---|---|
| 1.12 km | 22 m | -1367, 1631 |
| 1.24 km | 37 m | 478, 2468 |
| 1.48 km | 77 m | -1355, -2357 |
| 1.54 km | 57 m | 1195, -1963 |
| 2.06 km | 57 m | -1988, 1845 |
| 2.33 km | 67 m | -1987, 1842 |
| 2.65 km | 50 m | 55, 10 |
| 2.90 km | 51 m | -1724, 1824 |

- Method: join junction samples less than 25 m apart, treat the roads between junctions as edges, and list every simple cycle by depth-first search (about 3,200 steps, so it can run when the road map is built). The trial code is `plan/speed-trap-probe.rs`.
- Sort the loops before picking one with `Run::stage_rng`, so every player in a lobby gets the same loop. A loop may use roads in `Run::spent`, and the two bosses of a rally get different loops.
- Drive all eight before choosing which stay. Junction turns of 95° to 120° may be too tight in a race.

**Laps.** As many as bring the boss's own time closest to 5 minutes on stage 3 (`run_boss_race_min`) and 8 minutes on stage 6 (`run_boss_race_step_min` more per boss), at least 2. The stage's line is the lap repeated end to end, so `stage::progress`, the pace, checkpoints and the distance left work as they do now. Exits, tapes, coins and the minimap line come from a single lap. The HUD adds "Lap 1/3".

- `stage::progress` looks only `run_progress_window` samples ahead, so a car cannot jump a lap. Test it where the line meets itself.

**The opponent** stays a ghost you can drive through, starting alongside as today *(assumed)*. Cut and reset penalties, the gap to the ghost, the racing line, nitrous and the free retry all work as on today's stages.

**The boss's pace** is set by your own car as stock, as if 5 tickets (`run_boss_tickets_per_stage`) had been spent on every trap stage so far. In a lobby it starts from the slowest stock car that may enter:

`boss PI = PI of that stock car x (1 + run_ticket_pi_share) ^ (5 x trap stages driven)`

- Two trap stages come before the first boss (about +63%) and four before the second (about +165%).
- It never looks at the player's upgrades or garage parts, so every one of them puts you further ahead.
- `perf::effort_for` turns that PI into a pace, and `run_ghost_grip` still applies. `run_catch_up`, `run_effort_start` and `Game::rival_catches_up` go away.

## 4. What you see

Look: `plan/speed-trap-mockups/gatso.png` and `results.png`. Felix approved the results page, the Gatso camera and the road marks.

- **Camera:** yellow and orange Gatso on a cranked arm and a square post, on the verge and clear of the racing line. The car passes through it *(assumed)*.
- **Sign:** a round limit sign with the target, beside the camera.
- **Road marks:** short, widely spaced ticks along the lane by the camera, every fifth one longer.
- **Flash** when a trap is beaten: at the camera and over the whole screen, with an off switch in Settings.
- **Minimap:** every trap, red ahead and green beaten.
- **HUD panel** in place of the ghost gap (`crates/game/src/hud/gap.rs`): target, distance to the trap, your speed against it, and 10 boxes for beaten and missed. After a trap: "+1 ticket" or "5 mph too slow".
- **Results page:** 10 tickets, each with a photo and speed, or a "No photo" frame for a miss. The header reads "7 speeding tickets", the footer "14 tickets to spend" and Upgrade car.
- **Photos** are taken while driving, just after the car beats a trap: one extra small scene pass into one small shared texture. A miss shows "No photo".

**Drawing:** the camera and sign generators go in `crates/models`. All cameras, signs and marks of a stage are merged into one mesh with one material, sign digits from a shared atlas: one draw in all. LODs must not add draws. Add a P overlay row and run the web replay benchmark (`CLAUDE.md`, "Draw calls and LOD").

## 5. Multiplayer

- Everyone gets the same trap spots and their own targets, tickets and upgrades. Spots depend on the car, so they are placed from the opponent's stock car.
- A trap stage is always cleared for everyone. The leaderboard ranks by tickets *(assumed)*.
- A boss is cleared for everyone if anyone beats it, as now.
- The shared draft (`Msg::Draft`, `Run::shared_draft`) and shared catch-up (`Msg::Picked`, `Msg::AveragePi`) go away. Raise `PROTOCOL`.

## Order of work

Each step can be played before the next.

1. **Traps you can drive:** the two stage kinds, trap placing and counting, endings, a plain HUD panel and a plain results list. Tickets are counted but not spent. **Play it here and settle the trap targets.**
2. **Tickets and upgrades:** step sizes, the upgrade page, repair, saving.
3. **Boss loops:** the finder, laps, the boss's pace.
4. **The look:** camera, sign, marks, flash, HUD panel, photos and results page.
5. **Multiplayer.**

Between steps 1 and 3, stages 3 and 6 stay ordinary timed stages. Until step 5, lobbies keep today's rally (every stage counts as a boss there: `Params::boss_every` 1).

## Tests

- **Traps:** a drive simulated above the target skill beats all 10 and one below beats none. First pass only. A cut and a reset lose the right traps. Changing the tuning does not move a target. Never fewer than 10 traps.
- **Endings:** a wreck keeps the tickets and the rally goes on. New rows in `every_way_a_stage_ends_pays_counts_and_shows_the_same_for_a_solo_player_a_host_and_a_guest` (`crates/game/tests/run_lobby.rs`).
- **Upgrades:** a step adds the asked share of PI on a synthetic car, steps stop at the limit, tickets never go below zero, and a saved run keeps them.
- **Boss:** on a synthetic graph, only closed loops of the right length are found, always in the same order. A lap cannot be skipped. The pace ignores the player's upgrades.
- `run_balance` (`crates/bake/examples/run_balance.rs`) models drafts and catch-up. Rework it to report the lead over each boss for 3, 5 and 8 tickets a stage.

## Docs

`features/rally-runs.md`, `upgrade-catalogue.md`, `hud.md`, `multiplayer.md`, `damage.md`, `nitrous.md`, `menu-navigation.md` and `debug-tools.md`. "Boss stages" under "Later" in `todo/2026-12-27-playtest-notes.md` points here.
