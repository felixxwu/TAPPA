# Opponent runs, levelled systems and per-car parts

**Status:** Design agreed with the user 2026-12-07, decisions in section 7. Not started.
**Depends on:** nothing new. Replaces parts of the rally-run mode (`features/rally-runs.md`, `todo/2026-12-04-rally-run-mode.md`) and the convergent upgrades (`todo/2026-12-06-convergent-upgrades.md`, implemented) — see section 6 for what goes.

## Why

A playtester asked "what's the money for? Upgrades?" Today money only buys cars (`config/catalogue/cars.json` `price`), upgrades are cards drafted during a run, and progress is a class system (`Game::class_unlocked`, `run_unlock_next`, `Screen::Classes`) the player has to have explained to them. The new loop answers each question in one line:

- **Why race?** To win the opponent's car.
- **What's money for?** Parts for the cars you own.
- **What are the picks between stages?** Levels for this run only.

## 1. Runs: race an opponent, win their car

- A run is **6 stages** (`run_stages`, today 8) against **one opponent car**.
- Before a run the player picks an opponent from **every car unlocked at their level**. Each opponent card shows the car's base stats (hp, weight, layout) so the player can judge the challenge.
- **Gated by player level.** The existing XP level (`levels.rs`, `Game::add_xp`, profile `run_xp`) decides which cars can be offered: each car's `level` in `cars.json` is its unlock level. At level 1 (a new player) only the Twingo is open (its `level` goes from 2 to 1), so the start is natural: the starter car (the Acty) against one rival. Higher levels open faster cars; any open one can be chosen.
- **Win** = the same rule as today: beat the target time on every stage, with the run's retries (`run_retries`, `Run::retry`). Winning adds the opponent's car to the garage (reusing the gift screen, `pages/gift.rs`, `Screen::Gift`).
- **Replays allowed:** an opponent can be raced again after winning their car (for money and XP) or retried straight after a loss.
- **Opponents are always stock.**
- **The ghost is the opponent's car**, on the existing racing line and pace system (`run/target.rs`, `run/ghost.rs`, `Run::ghost_line`). Today the ghost is `run::game::reference_car`, a virtual car on the class ceiling in the class's middle car's body; it becomes the opponent car's own stock figures and model. The per-stage difficulty ramp (`Params::effort`, today `run_effort_class1..4`) becomes one shared `run_effort` table (section 7, decision 2).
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
| Drivetrain conversion | Nothing: it is never offered in the draft (see below) |

A drivetrain conversion (the existing `kits` in `config/catalogue/parts.json`, e.g. to AWD or RWD) is a part that changes the car's layout. It has no level and is never offered as a pick; it just uses a slot.

**Each option says both the level and the real change**, e.g. "Turbo: level 1 → 2, +30 hp". The change part is the existing worked-out change line (`fitting::change_line`, `Game::part_change`: fields the car without and with the change and reads the difference).

## 3. Parts and the shop (money)

- **Money buys parts**, not cars (cars are won, section 1).
- **Each part has a fixed drawback, from fitting it.** The drawback changes the car's character and doesn't grow with level:

  | Part | Drawback |
  |---|---|
  | Turbo | Turbo lag (already simulated: `turbo_*` in `crates/config/src/car.rs`, `features/forced-induction.md`) |
  | Supercharger | Weight + engine drag |
  | Nitrous | Limited use: one tank per stage, no recharge |
  | Lightweight panels | Lower max HP |
  | Aero kit | Drag (lower top speed) |
  | Drivetrain conversion | The kit's added weight (as today) |

- **3 slots per car.** Any mix of types, but **at most one of each type** (no double turbo). A turbo and a supercharger together are allowed, using two slots.
- **Per-car inventory.** Parts bought for a car belong to that car. The player can swap freely between parts already bought for that car (fit/unfit at no cost), but can't move a part to another car. A newly won car starts with no parts.
- **Prices depend on the car**: faster or dearer cars' parts cost more, in step with the pay growing per opponent, so late-game numbers are bigger.
- Parts carry no level outside a run: a fitted part enters each run at level 1.

## 4. Starting out

- A new save starts with only the Acty and player level 1, with one open opponent.
- **Old saves are wiped** (the user agreed: no migration). Bump the profile's save version so an old profile is replaced cleanly rather than half-loaded (`crates/game/src/save.rs`, `profile.rs`).

## 5. Showing it

- **Opponent pick page** (replaces `Screen::Classes` and `Screen::Cars`): a card per unlocked opponent with the car's 3D preview, hp, weight, layout and what a stage pays; then choose which owned car to drive. Keyboard + gamepad navigation as every card page (`card_page`, `features/menu-navigation.md`) with a nav test.
- **Garage / parts page** (replaces the car shop): pick an owned car, see its 3 slots, buy parts for it, fit or remove parts it owns. Same navigation rule.
- **Draft cards**: "Engine: level 1 → 2, +18 hp".

## 5b. Menu flow (agreed 2026-12-07)

The full screen map, each screen drawn as a mock-up with its buttons, notes and links: `todo/2026-12-07-opponent-runs-menu-flow.html` (open it in a browser; also published as the "Rally menu flow" artifact, https://claude.ai/artifact/ThvrSHVb6Cm7Kx3MbGTsjn). The numbers on the mock-ups are samples. Update the map along with this spec if a screen changes.

| Screen | Status | Code | Reached from → leads to |
|---|---|---|---|
| Main screen | Changed: Car shop → Garage, Skill tree card deleted, header shows level and cars won | `Screen::Main` | → Race (Pick an opponent), Garage, Free roam, Stats, Settings, Quit game |
| Pick an opponent | New (replaces Pick a class) | new `Screen::Opponents` | Main → Pick your car |
| Pick your car | New (reworks `Screen::Cars`): every owned car with its 3 slots | `Screen::Cars` | Pick an opponent → Roadmap; "fit parts" → Car parts |
| Roadmap | Changed: 6 stops, names the opponent | `Screen::Roadmap` | → Stage |
| Stage | Changed: ghost is the opponent's car | `Screen::Stage` | → Finish, Failed, Pause (Esc) |
| Pause | Changed: same rows, drawn on the list page (5c) | `pages/pause.rs` | Quit run → Run over |
| Stage failed | Kept | `Screen::Failed` | Retry → Stage; Give up → Run over |
| Run over | Kept | `Screen::Over` | → Main |
| Finish, Replay | Kept | `Screen::Finish`, `Screen::Replay` | → Stage cleared |
| Stage cleared | Changed: pay from the opponent; level-up says which opponents it opens (no skill points) | `Screen::Cleared` | → Pick an upgrade; after stage 6 → Victory |
| Pick an upgrade | Changed: "Level a → b" + real change, from systems and fitted parts; Repair last | `Screen::Draft` | → Roadmap |
| Victory | Changed: "You beat the <car>"; Claim your prize if the car is new, else Main menu | `Screen::Victory` | → Your new car / Main |
| Your new car | Changed: the opponent's car; buttons Garage and Main menu | `Screen::Gift` | → Garage, Main |
| Garage | New (replaces Car shop): owned cars and their slots | new `Screen::Garage` | Main, Your new car → Car parts |
| Car parts | New: one car's parts, fit/unfit owned ones free, buy new ones; drawback on each row | new `Screen::Parts` | Garage, Pick your car → Buy part? |
| Buy part? | New: confirm popup (`pages/confirm.rs`) | — | Buy / Back → Car parts |
| Stats | Changed: adds "Cars won n of 10" | `Screen::Stats` | Main |
| Settings | Kept | `pages/settings.rs` | Main, Pause |
| Free roam pause, Change car, Teleport | Kept | `Screen::Roam`, `RoamCars`, `RoamMap` | |
| Free roam upgrades | Changed: 4 systems + every part, any level; no tyre types | `Screen::RoamParts` | |
| Pick a class, Class car pick, Car shop, Skill tree | Deleted | `Screen::Classes`, old `Cars`, `Shop`, `Skills` | |

Every new or changed page keeps keyboard + gamepad navigation (card pages via `card_page`; Car parts and the other list screens on the shared list page, section 5c) with a nav test (`crates/game/tests/pages.rs`, `pages::registry()`).

## 5c. Phase 0: a shared list page (agreed 2026-12-07)

The menu map uses two layouts. **Cards** (`common::card_page`, `CardSpec`, `Entry`): the existing horizontal carousel with big previews, used by every run screen today through `pages/run.rs` `build`. **Lists**: a simpler vertical list of rows. Today every vertical list is built by hand (Settings in `pages/settings.rs` `build`: a `Kind::Scroll` holding a `VBox` of `back_button`s, its own `Nav::attach` order; the run's `button_page` for one-button screens). The list becomes its own shared component, as robust and reusable as the card page, built and tested **before** any screen in this spec uses it.

### What it is

`common::list_page(tree, &ListSpec) -> Page`, next to `card_page` in `crates/game/src/pages/common.rs`, drawn in the same style (black panels, Jersey 10 at `FONT_SIZE` / `TITLE_FONT_SIZE` only, hard shadow, `PANEL_DIM` backdrop when asked).

- **Title** and **header lines**, each with a colour role (`theme::Role`: ink, gold for money, red for warnings, green), so "Too slow: 2:14.3" and "£4,200" read as they should.
- **Sections**: optional small headings between groups of rows ("Fitted", "Not bought").
- **Rows**: a key, a left label, a right-hand value (text with its own role: "Fitted", "£1,800", "Level 2"), an optional second line (the drawback, the change), and a greyed state. Row kinds:
  - *press*: enter sends the key (buy, fit, open);
  - *step*: left/right send `<key>:-` / `<key>:+` and the value updates in place (free-roam levels; later Settings options);
  - *info*: shown but not focusable (Stats lines).
- **Footer buttons** along the bottom, outside the scroll (Back, Continue, Main menu), each with its key; `back_key` says which one Back means, or `None`.
- **Scrolling**: rows sit in a `Kind::Scroll { follow_focus: true }`, so the cursor moving past the edge scrolls the list; touch/mouse drag and the wheel scroll it (`Menus::scroll_at` / `set_scroll`); the scroll thumb already drawn by `ui::draw` shows when the list is longer than its box. The footer and title never scroll away.
- **Selection**: opens on `selected` (clamped), keeps the cursor's key across a rebuild (like `Menus::open_run` does for cards), skips greyed/info rows, and a tap selects then a second tap presses (the card page's rule).
- **Navigation**: up/down through rows then into the footer, left/right along the footer or on a *step* row, enter, back, on keyboard and gamepad (CLAUDE.md, `features/menu-navigation.md`), through `ui::nav::Nav::attach` with an explicit `order`.
- **Sizing**: width fits the screen with the frame's margins; rows are `MENU_ROW_H` (two-line rows taller); long text is shortened by the caller, never by a smaller font.

### How screens pick it

`RunPage` (`pages/run.rs`) gains `layout: Layout::{Cards, List}` plus the list's extra fields (sections, row values, footer). `build` sends `List` pages to `list_page`. `Game::run_page` chooses per screen.

From the map, the list screens are: **Car parts**, **Free roam upgrades**, **Stats**, **Stage failed**, **Run over**, **Victory**, **Free roam pause**, and the **Pause** menu (`pages/pause.rs`, today a card page; agreed 2026-12-07: it becomes a list, keeping its rows and its Back = Resume). Settings can move onto it later (out of scope here).

### Tests (logic, no pinned layout numbers)

In `crates/game/tests/pages.rs` and unit tests in `common.rs`:
- the list page is in `pages::registry()` and passes `ui::nav::verify_pages`;
- down from the last row reaches the footer, up from the footer returns to the rows, Back sends `back_key`;
- with more rows than fit, moving to the last row scrolls it into view, and the first row is in view again after moving back up;
- dragging scrolls without pressing; a tap selects, a second tap presses;
- greyed and info rows are skipped by the cursor;
- a step row sends `:-` / `:+` on left/right and nothing on enter;
- a rebuild with the same rows keeps the cursor's key.

Add a UI shot (`viewer --ui-shot=list`, a long sample list) and look at it before calling the phase done. Document it in `features/menu-navigation.md` (beside the card page) and in `features/rust-game.md`'s page list.

## 6. What goes

Delete, don't hide:

- **The class system:** `class` and class pay in `config/catalogue/cars.json` / `config/game.toml` (`run_class_pay`), `Game::all_classes`, `Game::class_unlocked`, `CLASS_KEY` / `run_class_unlocked`, `run_unlock_next`, `systems.run_class`, `Screen::Classes`, the "Class locked" shop logic, `stage_pay_text`'s class wording.
- **Buying cars with money** (car `price` stops being a shop price; it becomes the scale for part prices and pay, decision 5).
- **The old card pool:** `Game::run_pool`'s catalogue boosts and drivetrain kits as draft cards (kits become a shop part, section 3), `radiator`, `rollcage`, `gearbox` (quick shifter), `brakes` as a part (becomes the stock Brakes system). Chassis takes over the roll cage's job.
- **Class-based convergence** (`crates/game/src/convergence.rs`: ceilings, `run_ceiling_over_best`, `run_card_close`, `run_develop_share`, the class reference car): there are no classes to converge on (decision 3).
- Per-class effort tables `run_effort_class1..4`, replaced by one `run_effort` table.
- **The skill tree:** `pages/skills.rs`, `Screen::Skills`, `Game::skill_tree`, `Game::run_skill_buy`, `run_skill_points`, `run_skill_points_per_level`, `run_part_levels`, `run::PERKS` and `run_perk_*`, `Game::migrate_merged_parts`, the main screen's Skill tree card, and the level-up "+N skill points" line on the results screen. The player level stays and only gates opponents.
- **Tyre types:** `tires` in `config/catalogue/parts.json` (gravel/road/snow) and their fitting. The Tyres system's grip levels replace them.

Keep: stages, routes, target/racing line, ghost rendering, retries, damage, coins, stunts, roadmap, replay, results, XP and levels, free roam.

## 7. Decisions (2026-12-07)

1. **Skill tree:** deleted (section 6). Player level only unlocks opponents.
2. **Stage difficulty:** one shared effort table `run_effort` (6 values) for every opponent, applied to the opponent's stock car as the ghost, a perfect driver at that share of grip and power, times `run_effort_scale` as now. Rebuild `crates/bake/examples/run_balance.rs` to check the starter car with typical picks just beats the first opponent, and that every open opponent is beatable by a car the player could own at that level.
3. **Levels are plain percentages** of the car's own figure (e.g. +10% power per engine level), not gap-closing. `crates/game/src/convergence.rs` goes. Keeping runs winnable is the job of the level gating and the effort table.
4. **Unlock levels are authored per car** (the existing `level` in `config/catalogue/cars.json`; the Twingo becomes 1).
5. **The existing car `price`** is the per-car scale for opponent pay and part prices (no longer a shop price). The Acty stays at 0; give it a floor so its parts aren't free.
6. **Drivetrain conversions stay, as a shop part** (section 3). **Tyre types are deleted** (section 6).
7. **Free roam's Upgrades page stays** as a sandbox, updated to the new parts and systems: any part fitted, any system or part at any level.
8. **Stage weather** (`run_stage_weather`): `dry,dry,storm,fog,storm,snow`. Stage lengths unchanged.

## Tests (logic only, per CLAUDE.md: no pinned values, synthetic catalogue)

- A new profile owns only the starter car and is offered only opponents at or below its level.
- Winning a run adds the opponent's car; losing doesn't; an owned opponent can be raced again.
- A car can fit at most 3 parts and at most one of each type; parts bought for one car can't be fitted to another.
- Every run starts every system and part at level 1; a pick raises exactly that item by one, never past the cap, never offers a maxed item.
- Taking Repair takes no upgrade.
- A level never makes any figure worse (power, grip, brake force, HP, weight, downforce).
- A part's drawback is present once fitted and the same at every level.
- The ghost of a run is the opponent's car.
- Drivetrain conversion is a shop part using a slot and never offered as a pick.
- Pay and part price grow with the opponent's/car's performance figure (ordering checked on two synthetic cars, no values pinned).
- An old-version save is replaced by a fresh profile without crashing.
- Navigation tests for the opponent pick and garage pages.

## Files touched (expected)

`crates/game/src/world_systems/run/{mod,game}.rs` (run setup, pool, pay, reference/ghost car), `crates/game/src/fitting.rs` (levels, slots, per-car parts), `crates/game/src/convergence.rs` (removed or reduced), `crates/game/src/pages/{run,gift,skills}.rs`, `crates/game/src/yard.rs`, `crates/game/src/profile.rs`, `crates/game/src/save.rs`, `config/catalogue/{cars,parts}.json`, `config/game.toml` (`# Rally runs`), `crates/bake/examples/run_balance.rs`, `features/rally-runs.md`, `features/upgrade-catalogue.md`, tests in `crates/game/tests/{run,pages}.rs`.

## Sequencing

0. The shared list page (section 5c), with its tests. Nothing else in this spec uses a vertical list until it lands.
1. Save version bump (section 4). Opponent runs on today's cards: opponent pick page, opponent ghost, 6 stages, win-a-car, level gating, delete classes and the skill tree. Playable on its own.
2. Levelled systems and parts in the draft (section 2), delete the old pool.
3. Per-car parts shop, 3 slots, prices (section 3).
4. Pay scale, balance report retune.
5. Tests, docs (`features/rally-runs.md`, `features/upgrade-catalogue.md`).
