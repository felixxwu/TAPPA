# Rally runs: Roguelike Rally's gameplay loop on Hafren

**Status:** brainstorm draft 2026-12-04, no code yet. **Target: the Rust game** (`crates/game`,
`crates/config`, `crates/render`, `crates/app`), not Godot. The open questions at the bottom need the
user's answers before any code is written. Per CLAUDE.md ("Model posture"), this is architectural
work: whatever the user decides, have an Opus pass settle the stage-and-timing model (Phase 1 below)
before a Sonnet agent writes code.

**Source game:** `felixxwu/roguelike-rally` (RR), a 2D top-down TypeScript game. It is read only as a
design reference. No code is copied: RR's physics, track templates and sprite world all have better
counterparts in TAPPA already.

**Pitch:** drive to a rally HQ on Hafren and start a *run*: a chain of timed special stages on the
real forest roads. Beat each stage's target time to earn money and pick one temporary upgrade from a
hand of cards. Stages get longer, rougher and tighter. If you are too slow or wreck the car, the run is
over. What you keep between runs (money, parts, unlocked perks, lifetime stats) makes the next run
go further. The open world, deliveries and the farm stay as they are; a run is something you do *in*
that world.

---

## 1. RR's loop, as it actually works (read from the code)

| RR piece | Where | What it does |
|---|---|---|
| Run of stages | `constants.ts` `TOTAL_STAGES = 8`; `state.tracksCompleted` | 8 stages; finishing the last one shows `victory`. |
| Stage generation | `state/TrackGenerator.ts` `generateTrack` | Chains turn templates (`turns/*.ts`) without self-crossing. `NUM_TURNS + tracksCompleted × TURNS_ADDED_PER_TRACK_COMPLETED` turns, so each stage is longer. Returns the gravel path, pacenote spots, `segmentInfo`, and `totalTime`. |
| Target time | `generateTrack` → `totalTime`; `TARGET_TIME_REDUCTION_MULT = 0.97`, `TARGET_TIME_INITIAL_OFFSET_SECONDS = 20` | The sum of each template's authored time, tightened 3% for each stage done, plus 20 s of slack on stage 1. |
| Countdown and timer | `rules/index.ts` `updateCountdown`, `updateTimer` | A 3 s countdown, then the timer starts on the first throttle above `TIMER_START_SPEED_THRESHOLD`. |
| Progress | `state/progress.ts` `updateProgress` | The nearest gravel piece within `PROGRESS_PROXIMITY` moves progress forward. It never goes back and never jumps more than `PROGRESS_MAX_JUMP`, so you can't skip a corner. |
| Pacenotes | `progress.ts` `updatePacenote`, `objects/pacenote` | One upcoming corner sign at a time, its icon chosen by turn template (1–6, hairpin, square, chicane). |
| Section averages | `progress.ts` `updateSectionAverage`, `persistence.ts` `sectionAverages` | A lifetime average time for each turn type. Used only for display. |
| Win or lose | `rules/index.ts` `checkTrackCompletion`, `checkCarDamage` | At the finish: within the target (less `SPECTATOR_HIT_TIME_PENALTY_SECONDS` per spectator hit) → `stageCompleted`, else `gameOverTooSlow`. `damage ≥ durability` → `carDestroyed`. Either loss ends the run. |
| Stage pay | `checkTrackCompletion` | `LEVEL_WINNINGS_BASE × 1.5^stage` + seconds under target × `FAST_COMPLETION_BONUS_PER_SECOND` + coins × `COIN_VALUE` + drift and perk bonuses. |
| Upgrade draft | `ui/upgrades.ts` `getRandomUpgrades` | After each stage: **Repair** (`REPAIR_AMOUNT`, smaller each stage) is always offered, plus 3 random picks from the boosts, ABS and 4WD. Pick one. It lasts for the **current run only**. |
| Permanent boosts (meta) | `constants.ts` `BOOST_DEFINITIONS`, `getBoostPrice`, `getBoostedUpgradeValue`; shop menu | Money buys boost levels (0–5, `basePrice × 1.8^level`). A level does not change the car directly: it makes that stat's **in-run upgrade card** stronger (`base + perLevel × level`). |
| Perks (meta) | `PERK_DEFINITIONS`, `GLOBAL_STAT_DEFINITIONS`, `getPerkUnlockedButtons` | 9 perks. Each is unlocked when a lifetime stat reaches a threshold (e.g. "Drift for 60 s"), then bought, then equipped (at most `PERK_MAX_EQUIPPED = 3`). Coin Magnet, Self Healing, Tree Hugger, Drift Bonus, Nitrous (one burst per stage), Rubber Body, Trail Blazer, Lucky Coins, Crowd Pleaser. |
| Coins | `WorldSpawner.ts`, `checkCoinPickup` | Coins scattered near the track (`COIN_SPAWN_PROBABILITY`). The car pulls them in when close. |
| Difficulty scaling | `GRAVEL_COLLIDABLES_PER_PIECE`, `SPECTATOR_GROUP_COUNT`, `REPAIR_AMOUNT` (`createXYMap` over stage 0–7) | Later stages have more trees by the road and more spectators, and Repair heals less. |
| Cars | `carList.ts`, `boughtCars` | 3 cars, bought with money. |

The core loop, then: **stage → pass/fail against the clock → pay → draft one temporary upgrade →
harder stage → … → victory or game over → spend money on permanent boosts / perks / cars → new run.**

## 2. What TAPPA already has (build on it, don't duplicate)

| RR need | TAPPA piece (Rust) | Fit |
|---|---|---|
| Stage start and finish | Level `rallies` (5 authored, 5–7 km, `{start, finish}` as `{x, z, yaw}`); `world::rally_lines`, `Game::set_rally` / `show_rally`; baked start lines (`crates/models/src/start_lines.rs`) with colliders and sign text (`rallies::line_labels`); crowds at the lines (`rallies::crowd_defs` → `Spectators::set_extra`). See `features/rallies.md`. | Strong. The lines, pads and crowds exist; there is **no timing or race logic** yet. `set_rally` only shows them. |
| Stage path and progress | `world_systems/deliveries.rs` road `graph` / `route` / `route_ids` / `is_junction` (A* over the level's road polylines); `hud/nav.rs` `Nav` (`route_left`); `hud/route_arrow.rs` (`nearest_point`, `next_junction`, `ahead`, `needs_reroute`). | Strong. A route between a rally's start and finish is a stage. `nearest_point`/`ahead` give monotonic progress, like RR's `updateProgress`. |
| Pacenotes | `route_arrow.rs` turn arrow over the next junction; the minimap route line (`chrome::paint_minimap_readout`). | Partial. Corner calls (severity from route curvature) are new. The arrow pass and the HUD banner (`hud/banner.rs`) are where they would draw. |
| Upgrade cards | `config/catalogue/parts.json` `boosts` (already wired to `run_boost_*` config fields, left over from the deleted Godot run mode), `tires`, `kits`; `fitting.rs` `field` / `magnitude` (a part's `level` scales it by `boost_level_magnitude_step`). The card carousel (`features/card-carousel.md`) and `pages/rest_stop.rs` / `pages/store.rs` card pages. | Very strong. A part's **level** is already RR's "boost level". A temporary run upgrade is "a part with a level, fielded for this run only". |
| The effects funnel | `fitting::field(cat, authored, base, owned)`: the owned car's `parts` → `Config`. `features/upgrade-catalogue.md` says a new source of effects WRITES the car's parts/boosts. It does not build a parallel path. | Run upgrades are a second list merged in at fielding time. No new modifier path. |
| Durability and wreck | `physics/src/damage.rs` `Damage` (HP, misfire, rev cap, thermal); `after_car` → `systems.wrecked` → `pages/wreck.rs`; heal at service points (`tick_level_view`). | Strong. A wreck during a stage = RR's `carDestroyed`. "Repair" card = heal N HP. |
| Bonus money / perks | `world_systems/stunts.rs` `Stunts`: Drift, Speed, Jump, Reverse entry, tree **Near miss** (= RR Tree Hugger), spectator **Bowling** (opposite of RR's hit penalty); `stunt_*` in `config/game.toml`. | Strong. Most of RR's perk *detectors* already exist. Perks become multipliers or modifiers on them. |
| Nitrous perk | `features/nitrous.md`: nitrous part, tank, HUD gauge, input. | Exists as a part. RR's "one burst per stage" becomes a run rule on the tank. |
| Spectators | `spectators.rs`, `crowd.rs`, ragdolls; `Spectators::set_extra`. | Exists. More crowds along later stages = RR's `SPECTATOR_GROUP_COUNT`. |
| Money, cars, shops | `profile.money`, `profile.cars`; shops sell cars and parts (`buy_car_at`, `buy_part_at`, `pages/store.rs`). | The meta shop already exists in the world. |
| Off-route / stuck | `node_road_recovery` (`off_road_s`, `reset_to_road`, `off_road_reset_timeout_s`). | Reuse it as the stage's reset (with a time penalty). |
| Weather / night | `world_systems/weather.rs`, `WeatherLibrary`. | New difficulty lever RR never had: later stages in rain, fog or night. |
| Persistence | `profile.doc` settings (`set_setting` / `get_setting`), `persist.rs` (e.g. `level_rally`). | A `run` block in the profile, the same way `level_rally` is stored. |
| Replays / traces | `trace.rs`, `replay.rs`, golden replays. | A run must be traceable (seeded draft, deterministic timing on sim ticks). |

What is **not** there and is genuinely new: stage timing and finish detection, a stage-path model
(start → finish along roads) with checkpoints, target times, pacenote calls, the draft page, the
run state machine, perk unlocks and lifetime stats, and coins (if wanted: §8 Q7).

## 3. The proposed loop on Hafren

1. **Enter:** drive to a rally HQ (a teleport point or shop flagged `rally_hq` in the level JSON; see
   Q2) and pick "Start run" from its service menu. Choose a car from the garage. The run's seed is
   drawn and saved.
2. **Stage k:** the game shows stage k's start line (`set_rally`-style placement), puts the car on it,
   and does a 3 s countdown with the car held. The timer starts at "GO" (not on first throttle as in
   RR: a held start is fairer with real engine sim and launch).
3. **Driving:** progress follows the stage route (monotonic nearest point, max jump, as in RR).
   Pacenotes call the corners ahead. Leaving the route for too long → recovery reset to the last
   checkpoint + a time penalty. Hitting spectators costs time (RR) or pays (TAPPA bowling): Q6.
4. **Finish:** cross the finish line. Under target → pay (base × growth^k + seconds under target ×
   rate + stunt money earned on the stage) → **draft page**. Over target → run over. Wreck (0 HP) at
   any time → run over.
5. **Draft:** Repair (heals a set HP, shrinking each stage) + 3 random run upgrades from the parts
   catalogue the car can take (`fitting::block_reason` empty). Pick one; it is fielded at once
   (`fitting::apply`) and lasts until the run ends.
6. **Next stage:** longer, tighter target, more crowds and roadside obstacles, harsher weather/time
   of day. Between stages: either teleport straight to the next start, or a timed *liaison* drive to
   it on public roads (Q4).
7. **End:** victory after N stages (bonus) or game over. Results page: stages, money, best stage,
   lifetime stats, newly unlocked perks. Back to the open world at the HQ, car healed, run upgrades
   removed.
8. **Between runs:** money buys cars and parts at the world's shops, as now. Part **levels**
   (permanent) raise the strength of that part's run card, like RR's boost levels. Perks unlock from
   lifetime stats and are equipped (max 3) at the HQ.

## 4. Design mapping, piece by piece

### 4.1 Stages: authored, generated, or both (Q1)

- **A. Authored rallies only.** Use the 5 `rallies` as they are, routed with `deliveries::route`
  from start to finish. Cheap and looks best (baked pads, cleared trees, crowds). But 5 stages of
  5–7 km is roughly 4–6 min each, far longer than RR's ~1 min, and every run is the same.
- **B. Generated from the road graph.** From the run seed, pick a start node and walk `graph` for a
  target length (stage k gets longer), avoiding repeated edges and preferring twisty edges. The
  finish is at the far end. Start lines are placed at any road point with `place_start_line` (the
  colliders are not tied to the baked pads). The pads (ground gravel, cleared trees) only exist at
  authored spots, so a generated line would stand on plain road. Needs a check like
  `tools/rally_spots.gd` (road width, slope, no junction) ported to Rust at run start.
- **C. Hybrid (recommended to discuss).** Split the authored rallies at checkpoints into ~1–2 km
  *sections*. A run's stage k is a chain of sections (stage 1 = 1 section, later stages longer),
  drawn from the seed, always starting and finishing on a baked pad or a checked spot. This keeps the
  baked dressing and gives variety.

Whichever is chosen, the stage is one data type (`Stage { route: Vec<[f32; 2]>, checkpoints, start,
finish, target_s, k }`) built by a pure function in `crates/game/src/world_systems/run/stage.rs` and
tested on a synthetic road graph (CLAUDE.md: never depend on Hafren's authored data in a logic test).

### 4.2 Target time (Q3)

RR sums authored per-template times. TAPPA has no templates, so the target needs a model:

- **Curvature model (recommended):** walk the route and give each point a speed limit from its
  radius (`v = sqrt(μ g r)` with a config `run_target_grip`, capped at `run_target_vmax`), accelerate
  and brake between them (forward/backward pass with `run_target_accel` / `run_target_brake`), then
  integrate the time. Then `target = model_time × run_target_slack × run_target_tighten^k`. This is
  deterministic, pure, and fast to test with synthetic polylines ("a straight is faster than a
  hairpin of the same length", "the target tightens with k").
- **Ghost-calibrated:** record the time of a reference AI/replay per stage. Most accurate, but needs an
  AI driver TAPPA doesn't have. Not for v1.
- Tuning values go in `config/game.toml` as `run_*` fields. Tests never pin them.

### 4.3 Progress, checkpoints, finish

- Progress = `route_arrow::nearest_point` on the stage route. It only moves forward and never jumps
  more than `run_progress_max_jump_m` (RR's `PROGRESS_MAX_JUMP`). The finish counts when progress
  reaches the last point *and* the car crosses the finish line's plane.
- Checkpoints every ~500 m: a split time on the HUD (green or red against the target pace) and the
  respawn point for a recovery reset (`reset_to_road` already finds the road; it is given the
  checkpoint pose instead).
- Timer counts in **sim ticks** (as RR uses `physicsFrameCount`), so it is deterministic in replays.

### 4.4 Pacenotes

- Corner calls are computed from the route's curvature at "look-ahead distance ∝ speed": severity
  1–6 + hairpin (RR's icon set, mapped from the radius), direction, and "into" chains for corners close
  together. Pure function `run/pacenotes.rs`, tested on synthetic arcs.
- Display: a HUD card top-centre (`hud/banner.rs` pattern, 18 px multiples), and optionally the
  existing `route_arrow` pass reused as an in-world corner arrow. Audio co-driver calls are a later
  stretch (`features/sfx.md`).

### 4.5 Run upgrades (the draft)

- Run state holds `run_parts: Vec<Value>`, each item shaped like an owned-car part (`{"id", "level",
  "on": true}`).
- At fielding, the car's parts + `run_parts` go through the **same** `fitting::field` (merged list;
  a run part beats an owned part of the same slot). This is the "a new source WRITES the key" rule
  in `features/upgrade-catalogue.md`. There is no second funnel.
- Card pool = every catalogue boost/tire/kit the car can take right now (`fitting::block_reason`
  empty, counting run parts). Repair is always offered. 3 random from the seeded run RNG (not
  `rand`) so traces replay.
- Card strength = the catalogue magnitude at the player's **permanent part level** for that id
  (RR's `getBoostedUpgradeValue`). Picking the same run card twice raises its run level by 1 (RR
  multiplies again on a repeat pick; this keeps one entry per id).
- The page: a card carousel (`features/card-carousel.md`) titled "Stage k cleared". Keyboard and
  gamepad nav + a nav test (CLAUDE.md menus rule). It shows the delta on the car's stats
  (`fitting::stats`) for the focused card.

### 4.6 Meta progression

- **Money:** the same `profile.money` as the open world. Run pay and delivery/farm pay are one
  economy (Q5).
- **Permanent part levels:** RR's shop boosts. TAPPA's shops already sell parts. Add "level up"
  (price × growth^level) to a part you own. The level both makes the fitted part stronger in free
  roam and makes its run card stronger. Or keep them apart (Q5).
- **Perks:** a `config/catalogue/perks.json` table (single source of truth), each row `{id, label,
  blurb, price, unlock: {stat, threshold, label}, …effect fields}`. Lifetime stats in the profile
  (`run_stats` block: stages cleared, drift seconds, near misses, damage taken, crashes, fast-finish
  money, money spent, spectators missed). The unlock check runs after each stage; new unlocks show a
  notice page before the draft (RR `perkUnlocked`). Equip up to `run_perk_slots` at the HQ.
- **Perk ideas on TAPPA's systems** (RR name → TAPPA effect):
  - Tree Hugger → `Stunts` near-miss pay × m.
  - Drift Bonus → drift pay × m.
  - Crowd Pleaser → a new near-miss-spectator streak in `Stunts`.
  - Rubber Body → impact damage × (1 − r) (a `Damage` config field).
  - Self Healing → `damage_regen_hp_per_s` > 0 during stages (the field already exists).
  - Nitrous → a full nitrous tank at each stage start, even without the part.
  - Trail Blazer → fast-finish pay × m.
  - New, TAPPA-only: Night Owl (brighter headlights), Mudlark (less grip loss on wet or snow), Pit
    Crew (Repair card heals more).
- Every perk effect is an effect key written through the funnel, or a `Stunts`/run multiplier read
  from config. No perk checks scattered through physics.

### 4.7 Difficulty per stage

A `run_curve` table in `config/game.toml` (stage index → value, like RR's `createXYMap`), keyed by
stage k:

- stage length (or section count)
- target tightening
- Repair HP
- extra crowd groups along the route (`Spectators::set_extra`, the same path the start lines use)
- roadside obstacles (log piles / cones, §7 LOD and stats rules)
- weather pool (dry → rain → fog/night)
- pay growth

## 5. Architecture sketch (for the Opus planning pass to confirm)

- `crates/game/src/world_systems/run/` (new, headless, pure where possible):
  - `mod.rs`: `Run` state (`seed`, `rng`, `stage_k`, `phase: Idle | Countdown | Driving | Finished |
    Draft | Over | Victory`, `run_parts`, `stage: Stage`, `timer_ticks`, `penalty_ticks`,
    `progress`, `splits`, `stage_money`) and `Game::tick_run`, called from the world-systems tick
    order beside `tick_stunts`.
  - `stage.rs`: build a `Stage` from (road graph, rallies, seed, k). Pure.
  - `target.rs`: curvature-to-time model. Pure.
  - `pacenotes.rs`: corner calls. Pure.
  - `draft.rs`: card pool and the seeded draw. Pure over `Catalogue` + owned car.
  - `perks.rs`: unlock checks and active modifiers. Pure.
- Rally lines: generalise `Game::set_rally` / `show_rally` to show *a run stage's* start and finish
  (`LevelState::active` holds both poses already). Spectator crowds via `Spectators::set_extra`.
- Fielding: `fitting::field` takes the extra run parts (one new argument, or merged into the
  `owned` duplicate before the call, which is what `LootRules.fielded` did in Godot).
- HUD (`crates/game/src/hud/`): `run.rs` paints stage timer, target, delta, split flash, pacenote card,
  countdown. Stage progress is shown on the minimap route line (reuse `Nav` with the stage route
  instead of a delivery route).
- Pages (`crates/game/src/pages/`): `run_hq.rs` (start run, equip perks, lifetime stats), `draft.rs`
  (cards), `run_result.rs` (stage cleared / too slow / wrecked / victory). Each with nav tests in
  `crates/game/tests/pages.rs`.
- Persistence: a `run` block in `profile.doc` (seed, k, run_parts, money so far), so a reload resumes
  at the start of the current stage (as deliveries resume: commit `2959e36`). Lifetime `run_stats`
  and `perks` blocks. `profile::undeclared_keys` must know them.
- Mutual exclusion: starting a run drops any delivery (with the existing cargo confirm). Map teleport,
  car swap and shop pages are refused during a stage (the `wrecked` refusal pattern).
- Trace / replay: `trace_state.run` diffs to events, so golden replays cover a run.

## 6. Phases

Each phase ends playable and tested (`cargo test -p game -p config`, plus a viewer render of any new
visual, per CLAUDE.md "Looking at the game"). After each push, monitor CI.

1. **Timed single stage (no run yet).** `Stage` from one authored rally (routed with
   `deliveries::route`), countdown, sim-tick timer, monotonic progress, finish detection, target from
   the curvature model, HUD timer/target/delta, result page (pass/fail). Started from the Dev
   page's Rally button. *Proves the core loop feels right on Hafren before anything else is built.*
2. **Run state machine.** HQ service-menu entry, `Run` with seed and k, chaining stages, too-slow
   and wreck losses, stage pay, victory, saved/resumed run block.
3. **Draft.** Run parts through `fitting::field`, Repair card, seeded 3-card draw, card page with nav
   test, stat delta.
4. **Pacenotes and checkpoints.** Corner calls, splits, checkpoint recovery reset with penalty.
5. **Stage variety and difficulty.** Hybrid/generated stages (per Q1), `run_curve` table, crowds,
   weather per stage.
6. **Meta.** Part levels at shops, lifetime stats, perks table + unlock notice + equip page, perk
   effects through the funnel and `Stunts`.
7. **Polish (optional).** Coins/pickups, co-driver audio, liaison sections, leaderboard per seed
   (cloud save exists: `features/cloud-save.md`).

Docs in the same work: a new `features/rally-runs.md` (indexed in `features/README.md`), and
updates to `features/rallies.md`, `features/upgrade-catalogue.md`, `features/loot.md` (stunts),
`features/hud.md`, `features/menus.md`, `features/rust-game.md`.

## 7. Rules from CLAUDE.md this work must keep

- Everything new that is drawn (pacenote card, split flash, checkpoint markers, coins, extra roadside
  obstacles) gets an entry in the **P overlay** (`crates/render/src/stats.rs`, `Perf` in
  `crates/app/src/shell.rs`), and world objects get **LODs** with switch distances from the
  `565 × e` rule. **No added draw calls per instance:** checkpoint markers and coins come from one
  shared instanced draw each.
- HUD text only at 18 px multiples, on whole pixels.
- Every new page: keyboard + gamepad nav + a nav test.
- Tests: logic on synthetic stages, catalogues and roads, never on Hafren's authored rallies or a
  named catalogue part. Never pin `run_*` tuning values (no test of "stage 3's target is X s"; test
  "the target tightens as k grows" and "a wreck ends the run").
- Generated stage props, if any, are built in `crates/models` and baked, never `.glb` exports.

## 8. Open questions (need the user's call)

1. **Stage source:** A (authored rallies only), B (generated from the road graph) or C (hybrid
   sections of authored rallies)? How long should a stage be: RR-short (~1 min) or real-rally
   (3–6 min)?
2. **Where runs start:** one rally HQ (which site?), a flag on several teleport points, or every
   authored rally's start line?
3. **Target time:** is a curvature model acceptable for v1, or do you want hand-authored targets on
   the 5 rallies?
4. **Between stages:** teleport straight to the next start (RR-like, fast), or a timed liaison drive
   on public roads (real-rally-like, uses the open world more)?
5. **Economy:** do run pay and delivery/farm pay share `profile.money`? Do permanent part levels
   affect free-roam driving too, or only run cards? Is the run's car your owned car (keeps its
   parts) or a run-only stock car?
6. **Spectators:** a hit costs time (RR) or pays bowling money (TAPPA stunts)? Or a hit costs time
   during a stage and pays in free roam?
7. **Coins:** bring RR's coins back as stage pickups (new instanced object, LODs, P overlay), or drop
   them in favour of stunt money?
8. **Failure:** is "too slow" an instant run end (RR), or a lost life / money penalty?
9. **Farm story mode** (`todo/2026-12-01-farm-story-mode.md`) is in progress. Is the run a side
   activity in the story, a separate menu mode, or the new main loop? Should either wait for the
   other?
10. **Nitrous perk:** RR gives one burst per stage. TAPPA has a full nitrous system. Does the perk
    give a free tank per stage, or is nitrous only a draftable part?

## Dependencies

- Rust port of world systems, damage, stunts, shops and the card pages: done (`features/rust-game.md`).
- `deliveries::route` over the road graph: done. Phase 1 depends on it.
- No dependency on the farm story mode, but Q9 decides how the two share the HQ / service-menu
  entry points and the money economy.
