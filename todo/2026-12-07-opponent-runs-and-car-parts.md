# Opponent runs, levelled systems and per-car parts

**Status:** Design agreed with the user 2026-12-07 (sections 1–5). Open questions in section 7 need answers before implementing. Not started.
**Depends on:** nothing new. Replaces parts of the rally-run mode (`features/rally-runs.md`, `todo/2026-12-04-rally-run-mode.md`) and the convergent upgrades (`todo/2026-12-06-convergent-upgrades.md`, implemented) — see section 6 for what goes.

## Why

A playtester asked "what's the money for? Upgrades?" Today money only buys cars (`config/catalogue/cars.json` `price`), upgrades are cards drafted during a run, and progress is a class system (`Game::class_unlocked`, `run_unlock_next`, `Screen::Classes`) the player has to have explained to them. The new loop answers each question in one line:

- **Why race?** To win the opponent's car.
- **What's money for?** Parts for the cars you own.
- **What are the picks between stages?** Levels for this run only.

## 1. Runs: race an opponent, win their car

- A run is **6 stages** (`run_stages`, today 8) against **one opponent car**.
- Before a run the player picks from **2–3 offered opponents**. Each opponent card shows the car's base stats (hp, weight, layout) so the player can judge the challenge.
- **Gated by player level.** The existing XP level (`levels.rs`, `Game::add_xp`, profile `run_xp`) decides which cars can be offered: each car gets an unlock level. At level 1 (a new player) only the first opponent (e.g. the Twingo) is open, so the start is natural: the starter car (the Acty) against one rival. Higher levels open faster cars; the offer still lets the player choose a harder car than the easiest open one, but not anything beyond their level.
- **Win** = the same rule as today: beat the target time on every stage, with the run's retries (`run_retries`, `Run::retry`). Winning adds the opponent's car to the garage (reusing the gift screen, `pages/gift.rs`, `Screen::Gift`).
- **Replays allowed:** an opponent can be raced again after winning their car (for money and XP) or retried straight after a loss.
- **Opponents are always stock.**
- **The ghost is the opponent's car**, on the existing racing line and pace system (`run/target.rs`, `run/ghost.rs`, `Run::ghost_line`). Today the ghost is `run::game::reference_car`, a virtual car on the class ceiling in the class's middle car's body; it becomes the opponent car's own stock figures and model. The per-stage difficulty ramp (`Params::effort`, today `run_effort_class1..4`) needs a new key — see Q2.
- **Stages, damage, coins, stunts, roadmap, replay: unchanged.** Random routes with no repeated starts (`Run::is_new_start`), HP carrying over, Repair as a pick instead of an upgrade, retries, the results screen.
- **Pay scales with the opponent.** Today pay is `run_stage_pay_base × run_class_pay[class]`; the class multiplier becomes a per-opponent multiplier that grows with how fast the opponent car is, so the numbers grow as you play (the user's "bigger numbers the more you play" goal, as car prices do today). Sources of money stay the same: stage pay, fast bonus, coins, stunts, victory bonus.
- **The end goal** is owning every car. Nothing past that for now.

## 2. Levelled systems: picks between stages

Everything the player can level starts **at level 1 every run** and goes **up to level 3** (`run_level_max`). Between stages the draft offers **3 random options** (`run_cards`) from the levellable things on the car, plus Repair as today (`Screen::Draft`, Repair always last, taking it means no upgrade).

**Levelling is pure gain — never a drawback.** A level only raises the upside.

### Stock systems (every car)

| System | A level raises |
|---|---|
| Engine | Power |
| Tyres | Grip |
| Brakes | Braking force |
| Chassis | Max HP (general damage resistance) |

Brakes may prove too dull to pick: watch it in playtesting, cut it if nobody takes it.

### Parts (fitted with money, see section 3)

| Part | A level raises |
|---|---|
| Turbo | Boost |
| Supercharger | Boost |
| Nitrous | Tank size and power |
| Lightweight panels | Weight saved |
| Aero kit | Downforce |

**Each option says both the level and the real change**, e.g. "Turbo: level 1 → 2, +30 hp". The change part is the existing worked-out change line (`fitting::change_line`, `Game::part_change`: fields the car without and with the change and reads the difference).

## 3. Parts and the shop (money)

- **Money buys parts**, not cars (cars are won, section 1).
- **Each part has a fixed drawback, from fitting it.** The drawback changes the car's character and doesn't grow with level:

  | Part | Drawback |
  |---|---|
  | Turbo | Turbo lag (already simulated: `turbo_*` in `crates/config/src/car.rs`, `features/forced-induction.md`) |
  | Supercharger | Weight + engine drag |
  | Nitrous | Limited use, slow recharge |
  | Lightweight panels | Lower max HP |
  | Aero kit | Drag (lower top speed) |

- **3 slots per car.** Any mix of types, but **at most one of each type** (no double turbo).
- **Per-car inventory.** Parts bought for a car belong to that car. The player can swap freely between parts already bought for that car (fit/unfit at no cost), but can't move a part to another car. A newly won car starts with no parts.
- **Prices depend on the car**: faster or dearer cars' parts cost more, in step with the pay growing per opponent, so late-game numbers are bigger.
- Parts carry no level outside a run: a fitted part enters each run at level 1.

## 4. Starting out

- A new save starts with only the Acty and player level 1, with one open opponent.
- **Old saves are wiped** (the user agreed: no migration). Bump the profile's save version so an old profile is replaced cleanly rather than half-loaded (`crates/game/src/save.rs`, `profile.rs`).

## 5. Showing it

- **Opponent pick page** (replaces `Screen::Classes` and `Screen::Cars`): 2–3 opponent cards with the car's 3D preview, hp, weight, layout and what a stage pays; then choose which owned car to drive. Keyboard + gamepad navigation as every card page (`card_page`, `features/menu-navigation.md`) with a nav test.
- **Garage / parts page** (replaces the car shop): pick an owned car, see its 3 slots, buy parts for it, fit or remove parts it owns. Same navigation rule.
- **Draft cards**: "Engine: level 1 → 2, +18 hp".

## 6. What goes

Delete, don't hide:

- **The class system:** `class` and class pay in `config/catalogue/cars.json` / `config/game.toml` (`run_class_pay`), `Game::all_classes`, `Game::class_unlocked`, `CLASS_KEY` / `run_class_unlocked`, `run_unlock_next`, `systems.run_class`, `Screen::Classes`, the "Class locked" shop logic, `stage_pay_text`'s class wording.
- **Buying cars with money** (car `price` stops being a shop price; it may survive as the basis for part prices and pay, see Q5).
- **The old card pool:** `Game::run_pool`'s catalogue boosts and drivetrain kits as draft cards, `radiator`, `rollcage`, `gearbox` (quick shifter), `brakes` as a part (becomes the stock Brakes system). Chassis takes over the roll cage's job.
- **Class-based convergence** (`crates/game/src/convergence.rs`: ceilings, `run_ceiling_over_best`, `run_card_close`, `run_develop_share`, the class reference car): there are no classes to converge on. See Q3.
- Per-class effort tables `run_effort_class1..4` (see Q2).

Keep: stages, routes, target/racing line, ghost rendering, retries, damage, coins, stunts, roadmap, replay, results, XP and levels, free roam.

## 7. Open questions

1. **The skill tree** (`pages/skills.rs`, `run_skill_points`, `run_part_levels`, `run::PERKS`). It buys starting levels for cards and perks with skill points from levelling up. With levels now resetting to 1 every run and parts bought with money, the starting-level lines don't fit. Delete the skill tree (levels then only gate opponents), keep only the perks, or turn it into something else?
2. **Difficulty per stage.** Today the ghost's pace is the reference car scaled by a per-class effort table. With the opponent's stock car as the ghost: does each stage's effort ramp the same for every opponent (one `run_effort` table), and is the ghost a perfect driver at a fraction of grip/power as now? The balance report (`crates/bake/examples/run_balance.rs`) must be rebuilt to check "the player's car, with typical picks, can beat each open opponent", especially the starter against the first rival.
3. **Gap-closing upgrades.** Today a card closes a share of the gap to a class ceiling so slow cars catch up. Should the new levels be plain percentages of the car's own figure (+10% power per engine level), or keep some catch-up so a slow car can beat a faster opponent? Plain percentages are simpler and easier to read; the opponent offer then has to keep the gap winnable.
4. **Car unlock levels.** How is each car's unlock level set: authored per car in `cars.json`, or worked out from its stock performance?
5. **Pay and price scale.** One per-car number drives both opponent pay and part prices — derive it from performance (e.g. power-to-weight), or keep the existing `price` field as that number?
6. **Drivetrain kits and tyres in the catalogue** (`parts.json` `kits`, `tires`: AWD/RWD conversions, gravel/road/snow). Not in the new parts list: delete them, or leave them for free roam only?
7. **Free roam's Upgrades page** (`roam.rs`) lists every part at any level: keep it as a sandbox over the new parts and systems?

## Tests (logic only, per CLAUDE.md: no pinned values, synthetic catalogue)

- A new profile owns only the starter car and is offered only opponents at or below its level.
- Winning a run adds the opponent's car; losing doesn't; an owned opponent can be raced again.
- A car can fit at most 3 parts and at most one of each type; parts bought for one car can't be fitted to another.
- Every run starts every system and part at level 1; a pick raises exactly that item by one, never past the cap, never offers a maxed item.
- Taking Repair takes no upgrade.
- A level never makes any figure worse (power, grip, brake force, HP, weight, downforce).
- A part's drawback is present once fitted and the same at every level.
- The ghost of a run is the opponent's car.
- Pay and part price grow with the opponent's/car's performance figure (ordering checked on two synthetic cars, no values pinned).
- An old-version save is replaced by a fresh profile without crashing.
- Navigation tests for the opponent pick and garage pages.

## Files touched (expected)

`crates/game/src/world_systems/run/{mod,game}.rs` (run setup, pool, pay, reference/ghost car), `crates/game/src/fitting.rs` (levels, slots, per-car parts), `crates/game/src/convergence.rs` (removed or reduced), `crates/game/src/pages/{run,gift,skills}.rs`, `crates/game/src/yard.rs`, `crates/game/src/profile.rs`, `crates/game/src/save.rs`, `config/catalogue/{cars,parts}.json`, `config/game.toml` (`# Rally runs`), `crates/bake/examples/run_balance.rs`, `features/rally-runs.md`, `features/upgrade-catalogue.md`, tests in `crates/game/tests/{run,pages}.rs`.

## Sequencing

1. Answer section 7.
2. Opponent runs on today's cards: opponent pick page, opponent ghost, 6 stages, win-a-car, level gating, delete classes. Playable on its own.
3. Levelled systems and parts in the draft (section 2), delete the old pool.
4. Per-car parts shop, 3 slots, prices (section 3).
5. Save version bump (section 4), pay scale, balance report retune.
6. Tests, docs (`features/rally-runs.md`, `features/upgrade-catalogue.md`).
