# Convergent upgrades: every car in a class can win stage 8

**Status:** Implemented 2026-12-06 (see `features/rally-runs.md`, "Upgrades close the gap"). What is left is play-testing the difficulty by hand: the report times a perfect driver.
**Depends on:** nothing. Builds on the rally-run mode (`todo/2026-12-04-rally-run-mode.md`, `features/rally-runs.md`).

## The problem

The weakest car in class 1, the Acty, can hardly clear stage 3. The player has to save up for a faster car before a run is winnable. The goal: whichever car of a class the player enters with, by stage 8 it should be near the same performance as every other car of that class, so any car can win a run.

**But buying a better car must not be pointless.** A faster car should make a run *slightly easier* to win at every stage, stage 8 included, without making the slow cars impossible. The convergence is therefore **partial by design**: the gap between cars shrinks a lot but never closes. That is a target the balance report checks (section 3), not an accident of tuning.

Why it happens today, from the code:

- **The gap between cars is large, and upgrades keep it.** Class 1 stock figures (`config/catalogue/cars.json`, engine `peak_torque × redline_rpm`):

  | car | mass kg | ~peak kW | W/kg | tyre |
  |---|---|---|---|---|
  | acty | 780 | 44 | 56 | 0.80 |
  | twingo | 950 | 75 | 79 | 0.85 |
  | focus | 1190 | 130 | 109 | 0.88 |

  Upgrade cards scale the car's own stock figure. `fitting::magnitude` multiplies by `1 + level × boost_level_magnitude_step`. The power cards multiply engine torque (`turbo_boost_gain` 0.28, `big_turbo` 0.65, `supercharger` 0.4, `nitrous` 0.25, applied in `engine_sim/src/engine.rs` as `(1 + gain)` factors), and `lightweight` multiplies mass (`run_boost_mass_mult` 0.8). So a turbo gives the Focus 3× the kW it gives the Acty, and the ratio between the cars never closes.
- **The target doesn't depend on the player's car.** `Game::run_reference` uses the class's middle car by price (the Twingo), stock. `Params::effort` then scales its grip and power by `run_effort_class1` (0.4 → 1.1 over the 8 stages) in `run_place_stage`. The ramp stands in for "the player has taken upgrades by now", but it is measured against the Twingo. A car below the Twingo starts behind and its cards pull it further behind in absolute terms.

## Proposed approach

### 1. Upgrade cards close a share of the gap to a class ceiling

Each class gets a **ceiling** on each performance axis: the figures a fully developed car of that class reaches by stage 8. A performance card no longer scales the stock figure by a fixed amount. It **closes a share of the remaining gap** between the car's current figure and the ceiling (`run_card_close`, e.g. 0.35).

| axis | cards | car figure | ceiling key (per class) |
|---|---|---|---|
| power-to-weight | turbo, big turbo, supercharger, nitrous, lightweight | (peak torque × redline) / mass | `run_ceiling_w_per_kg_class<n>` |
| grip | aero kit (and later grippier tyres, if offered) | `tire_compound` × downforce | `run_ceiling_grip_class<n>` |
| braking | big brakes, ABS | `brake_torque` / mass | `run_ceiling_brake_class<n>` |

Worked example: power ceiling 140 W/kg, close share 0.35, two power cards.

- Acty: 56 → 85 → 104 W/kg (+86 %)
- Focus: 109 → 120 → 127 W/kg (+17 %)

The gap between the two goes from 53 to 23 W/kg. With three or four cards on that axis it is under 10.

- **Each card keeps its character.** A turbo is still laggy boost with whistle and BOV, a supercharger still whines, nitrous is still a button. Only the size is computed per car: `fitting::magnitude` works out the boost gain that lands the car on its new power-to-weight figure, using the car's own `peak_torque`, `redline_rpm` and fielded `mass` from the baseline `Config` it already receives.
- **Several power cards stack on one axis.** They share the axis's progress. Each fitted card's gain is computed in fitting order (stock → after card 1 → after card 2…), so order matters only for which part carries which share.
- **Skill-tree card levels** (`run_part_levels`) raise the close share instead of the magnitude: `run_card_close × (1 + level × boost_level_magnitude_step)`, capped below 1.
- **Utility cards don't change:** radiator, roll cage, quick shifter.

### 1b. The car also develops on its own (agreed: "both")

After every cleared stage, before the draft, each performance axis also closes `run_develop_share` of its remaining gap to the ceiling, whatever the player picks. Cards close more on top (`run_card_close`). So picks still matter, but a run with poor picks (Repair, radiators) isn't hopeless. The development is held on the `Run` (per-axis progress) and fielded through the same per-car gain maths as the cards, so it needs no part in `profile.owned["parts"]`.

### 1c. The ceiling sits above the best car (agreed)

A class's ceiling on each axis is **the best car of the class on that axis × `run_ceiling_over_best`** (e.g. 1.25), worked out from the catalogue at run start, not hand-written per class. So every car still gains from every card, the Focus included, and a new or retuned car moves the ceiling with it.

### 1d. A faster car keeps a small edge (agreed)

Gap-closing never reaches the ceiling, so a car that starts nearer it stays a little ahead after the same draft. The intended shape at stage 8, after a typical draft:

- the spread between the class's fastest and slowest car is about **a quarter of their stock spread** (the slow car isn't equal, just close);
- the **slowest** car beats the stage-8 target with a small margin when driven well (about 1–3 %);
- the **fastest** car has a comfortable margin (about 5–8 %) and earns more fast bonus along the way.

These figures are the balance targets for `run_develop_share`, `run_card_close`, `run_ceiling_over_best` and the effort tables. They are checked by the report below, never pinned in tests.

### 1e. One turbo card (agreed 2026-12-06)

"Small turbo" (`turbo`) and "Big turbo" (`big_turbo`) become one **Turbo** card. Since a card's size is now worked out per car, a separate big one adds nothing.

- Drop `big_turbo` from `config/catalogue/parts.json` boosts and its `run_boost_big_turbo_*` keys from `config/game.toml`. The remaining `turbo` takes a lag between today's two: `omega_ref` and `inertia` between the small and big values, an open tuning choice. Its gain comes from the gap maths, not `run_boost_turbo_boost_gain`.
- The `slot: "turbo"` exclusivity (only one turbo at a time) has nothing left to choose between. Remove the slot handling if nothing else uses it.
- **Old saves:** a profile may hold `big_turbo` in `run_part_levels` (skill-tree levels bought) or in free roam parts. On load, fold its skill-tree level into `turbo`: keep the higher of the two and refund the other's points as skill points. Drop it from any parts list. A missing catalogue id must never crash fielding.
- The free roam Upgrades page (`roam.rs`, from `fitting::parts_for`) loses the big turbo row by itself.

### 1f. Each card says exactly what it changes (agreed 2026-12-06)

Every upgrade card's description becomes one short line with the real change to *this* car right now: `Turbo: +50 hp`, `Lightweight: -100 kg`. The numbers are worked out, not authored. The draft page (`run_page`, `Screen::Draft`) fields the car as it is and again with the card (or its next level), then shows the difference (`Game::card_change_text(key)`). That way the line is right for every car, every level and every gap-closing step. The free roam Upgrades page and the skill tree's tiles use the same function. A skill-tree tile shows the change on the car the player last drove.

| card | line (example) | read from |
|---|---|---|
| Turbo | `+50 hp` | peak power with boost |
| Supercharger | `+40 hp, no lag` | peak power with boost |
| Nitrous | `+35 hp for 30 s` | power with nitrous on, tank seconds |
| Lightweight | `-100 kg` | fielded mass |
| Aero kit | `+40 kg downforce at 100 km/h` | `downforce_*` at 27.8 m/s |
| Big brakes | `+30% braking` | `brake_torque` |
| ABS | `Wheels don't lock when braking` | fixed text (on/off) |
| Quick shifter | `Gear changes 0.25 s faster` | shift time |
| Radiator | `Overheats 40% later` | `cooling_failure_mult` |
| Roll cage | `+30% toughness` | `max_hp` (called toughness, so it isn't confused with horsepower) |
| Repair | `Fully repair the car` | unchanged |

hp is mechanical horsepower (`kW × 1.341`), rounded to whole numbers. Kg and percentages are whole numbers too. Each line fits one card row at 18 px (CLAUDE.md, UI text); shorten the wording, never the font. The authored `blurb` in `parts.json` stays only as a fallback for a part whose change reads as zero.

### 2. The ghost is the class ceiling, not the middle car

`run_reference` builds a virtual `target::Car` from the class's ceiling figures (power from W/kg × a nominal class mass, grip, drag from the middle car). `Params::effort` keeps its role as the stage-by-stage curve. The effort tables are then **re-expressed against the ceiling**. They are set so the slowest car with a typical draft just beats stage 8 and the fastest beats it comfortably (section 1d). Stage 1 sits below the weakest stock car. The ghost's *model* stays the middle car (looks only).

### 3. A balance report to check it, not guesswork

A dev tool (`cargo run --release -p bake --example run_balance`, next to `stage_check`) builds sample stages and uses `target::times` to time:

- the ghost on stage k;
- every car of each class, stock and after a typical draft (k cards, a mix of power and grip picks).

It prints the margin per car per stage. The criterion is the shape in section 1d: at stage 8 the class's spread is about a quarter of its stock spread, the slowest car is just ahead of the target and the fastest comfortably ahead. This needs a `sim_car` that reads a *fielded* config (stock `sim_car` reads only the catalogue spec): power including the boost gains, mass after lightweight, grip after aero.

### 4. Tests (logic only, per CLAUDE.md, no pinned values)

- A gap-closing card moves a weak synthetic car further, in absolute terms, than a strong one, and never past the ceiling.
- Two synthetic cars of one class given the same N cards end closer together than they started, and the faster one is still ahead, for any ceiling and close share.
- Development after a cleared stage moves every axis towards the ceiling with no card picked.
- A card's change line matches the difference between the car fielded with and without it: the sign and unit for power and mass, a synthetic catalogue, no exact numbers.
- A profile holding `big_turbo` loads, fields, and keeps the skill points it spent.
- The ghost of a class is built from the ceiling, not from any catalogue car's stats.

## Files touched

`crates/game/src/fitting.rs` (`magnitude`, `field`), `crates/game/src/world_systems/run/game.rs` (`run_reference`, `sim_car`, `run_give_part`), `crates/game/src/world_systems/run/mod.rs` (`Params`), `config/game.toml` (ceilings, `run_card_close`, effort tables), `config/catalogue/parts.json` (axis per boost, `big_turbo` removed), `crates/game/src/world_systems/run/game/roam.rs` (change lines), `crates/game/src/pages/skills.rs` (tile text), the profile load path (`big_turbo` migration), `crates/bake/examples/run_balance.rs` (new), `features/rally-runs.md`, `features/upgrade-catalogue.md`, tests in `crates/game/src/fitting.rs` and `crates/game/tests/run.rs`.

## Decisions (2026-12-06)

1. **Convergence:** both. The car develops a little after every cleared stage, and cards close the rest (section 1b).
2. **Ceiling:** above the best car of the class (section 1c).
3. **Card identities:** kept. Turbo, big turbo, supercharger and nitrous stay separate cards, sized per car.
4. **A dearer car:** keeps a small edge all the way to stage 8 (section 1d). It earns more fast bonus, spends fewer retries, and opens higher-paying classes, but it isn't needed to win.

## Sequencing

1. Balance report on today's rules (section 3), to measure the current Acty/Twingo/Focus margins as a baseline.
2. Gap-closing cards in `fitting::magnitude` (section 1), with the ceiling from the catalogue (1c).
3. Per-stage development on `Run` (1b).
4. One turbo card, with save migration (1e), and the computed change lines (1f).
5. Ghost from the ceiling, and the effort tables retuned against the report until the 1d shape holds for every class.
6. Tests, docs (`features/rally-runs.md`, `features/upgrade-catalogue.md`).
