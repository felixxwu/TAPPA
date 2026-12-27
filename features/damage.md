# Damage Model

**Source:** `crates/physics/src/damage.rs` (`Damage`, `DamageConfig`), owned by
`physics::car::Car` (`crates/physics/src/car.rs`) like the drivetrain. Soft contacts:
`crates/physics/src/bushes.rs`. The game's reactions (wreck, respawn, repair):
`crates/game/src/world_systems/mod.rs`, `crates/game/src/world_systems/run/game.rs`.

**Tests:** unit tests in `crates/physics/src/damage.rs`;
`crates/physics/tests/car_behaviour.rs` (`head_on_collision_costs_hp`,
`a_gentle_drive_costs_no_hp`, `a_car_jumping_clear_over_a_bush_is_not_slowed_by_it`,
`a_bush_drags_on_the_nose_and_tail_as_it_does_on_the_middle`); `crates/engine_sim/src/engine.rs`
(`misfire_rate_zero_when_healthy_and_rises_with_load`, `misfire_kills_crank_torque`,
`rev_limit_scale_lowers_redline_and_shift_points_and_is_clamped`); `crates/game/tests/game.rs`
(`a_car_at_zero_hp_wrecks_then_respawns_mended`), `level_scene.rs`
(`a_loaded_cars_engine_gives_up_at_zero_hp_and_a_swapped_in_car_is_not_wrecked`),
`run_level.rs` (`behind_a_menu_the_car_stays_braked_and_takes_no_damage`), `run.rs`
(wrecks and retries, `free_roam_mends_the_car_steadily`,
`nitrous_fires_only_while_held_and_a_higher_level_heats_the_engine_less`), `fitting.rs` (`the_indestructible_upgrade_stops_all_damage`),
`hud.rs` (`damage_drives_the_rim_flash_and_cooling_warning`).

Each car has a depleting **HP pool**. Impacts drain it, and the engine and handling degrade
as HP falls: a misfiring, rev-capped engine and bent wheels. The **thermal chain** is on for
the game's car (`Game::load` sets `Damage::thermal`): a hard hit on the nose breaks the
radiator, the engine overheats and slowly drains HP, and at 0 HP the car gives up and is wrecked.

## State (`Damage`)

| Field | Meaning |
|-------|---------|
| `max_hp` | the car's pool: `max_hp` in `config/catalogue/cars.json` times `max_hp_mult` |
| `hp` | working HP |
| `wheel_toe` | permanent per-wheel toe misalignment (rad), ordered like `WHEEL_NAMES` |
| `damper_wear` | per-wheel loss of damping (0..`damage_damper_wear_max`) |
| `thermal`, `cooling_broken`, `engine_temp`, `gave_up` | the thermal chain |
| `invulnerable` | the Indestructible run upgrade: no damage at all, and the car is always fully mended (`Damage::carry_hp`, which every place that carries HP over goes through) |

`Damage::field(max_hp, hp, toe)` configures it; `fitting::field` re-fields every car change
at full HP, keeping the current toe (a tuning slider, `fitting::set_tuning`, keeps the HP too). HP is not saved: a reload starts at full HP.

## Damage → HP loss (one deceleration rule)

HP loss is keyed to how much velocity the car sheds in a **single physics tick**, whatever
caused it: a tree, a wall, a nose-first drop, a brushed bush, a crowd. Nothing on the level
"knows" it deals damage; the car's own physics does.

`Car::after_step` measures `dv = |approach_velocity − velocity after the step|`, where
`approach_velocity` is cached before the step, so a collision's full velocity loss shows up
with no contact inspection. Tree plough-through runs first: felling a small tree restores
some forward speed (`react_to_trees`, [trees.md](trees.md)), so ploughing through yields a
small `dv` and a small loss automatically. Gravity, engine and drag move the velocity far
less per tick than the threshold, so only real impacts and the soft-drag impulses count. The
full vector catches glancing redirects and vertical face-plants alike.

`Damage::register_deceleration(dv, dt, point, cfg)`:

```
floor   = impact_threshold_g · g · dt        (below this nothing counts)
hp_loss = min(impact_ref_hp_loss · v² / impact_ref_speed_kmh², impact_max_loss)   (v in km/h)
```

- **Braking-proof threshold** (`impact_threshold_g`): tyres and brakes cap deceleration near
  1–1.5 g and suspension spreads a clean landing over several ticks, so those cost nothing; a
  solid crash arrests the body in one tick (tens of g). A hard flat landing can chip a little.
- **Per-hit cap** (`impact_max_loss`, absolute HP): no single spike empties the pool, and a
  fragile car still reaches 0 in fewer capped hits than a tough one.
- **No cooldown.** A car pinned against a wall sheds ~0 per tick, so grinding self-limits; a
  real tumble is several spikes and can empty the pool. Drops are dangerous on purpose.
- **Resets don't count.** `Car::reset_to` sets `suppress_impact_frames` so the velocity jump
  of a teleport isn't read as a crash.
- **Behind a menu** the car is parked and its damage state is restored after the tick
  (`Game::step_car`), so it takes none.

A loss also **dents the body**, which bends the wheels (`Damage::dent`), and **wears the dampers**
(`wear_dampers`, its own RNG stream, scaled by `hp_loss / max_hp` and by how far this hit pushed that wheel's
corner in, reaching full wear at `damage_wheel_move_max_m`; an untouched corner loses nothing). A jolt with no
contact point wears all four.

## Body dents

`physics::dents::Dents` is a 5×3×9 grid of offsets over the body box in car space: how far each point
of the body has been pushed. It is the one record of the car's shape; the wheels and the drawn body
both follow it.

- **Where:** `Car::body_hit` averages the tick's contact points by impulse, and pushes along their
  normals into the car. A loss with no contact point dents nothing.
- **How deep:** `dent_depth_m × hp_loss / max_hp`, so every car takes the same total denting by 0 HP whatever its max HP, fading to nothing `dent_radius_m` from the
  hit. Repeated hits add up to at most `dent_deepest_m`.
- **Drawn:** `World::show_dents` (`crates/app/src/viewer/cars.rs`) hands the grid to `render::Car::set_dents`
  when a spot has moved 5 mm since the last time (`DENT_SEEN_M`), or the last dent is gone, so a car mending
  in free roam isn't rebuilt every frame. `crates/render/src/crumple.rs` splits long body triangles when the car loads, then
  moves the vertices, creases and scuffs them. The arch around a wheel moves with the wheel so they stay
  together. Lamp flares and exhaust flames move by the same bend (`crumple::bent`). No extra draw calls. The collision hull keeps its shape.
- **Lamps break.** A head or tail lamp whose spot on the body is pushed `lamp_breaks_at_m` flickers
  out over `lamp_fade_s` (`car_visual::LampWear`), and a headlight takes its side of the beam with it
  (see [car-lamps.md](car-lamps.md)).
  A repair brings them back.
- **Other players' cars** show the same dents, bent wheels and dead lamps (`Msg::Dents`, see
  [multiplayer.md](multiplayer.md)). The pace ghost never dents, glass doesn't break and no parts fall off.
- **How long:** dents and bent wheels stay until a repair, a respawn, a new run or a change of car. They carry over between
  stages, through a saved run (`SavedRun::dents`), a car body swapped in when its model loads or an upgrade rebuilds it (`Game::swap_car`) and
  F9 states.
- **Look check:** `viewer --game-shot=0 --car=<id> --wheel-scene=crash-corner` ([debug-tools.md](debug-tools.md)).

## Wheel misalignment

Each wheel goes where the body around it went (`Dents::bend`). Nothing about it is random:

- **Toe** (`wheel_toe`): how far the dent turns the hub's front relative to its back, up to `±damage_wheel_toe_max`.
- **Mount** (`Mount::moved`): the suspension's top moves with the body, up to `damage_wheel_move_max_m`. A raised
  mount makes that corner sit lower.
- **Direction** (`Mount::down`): the suspension points along the bent body, which also leans the wheel
  (`Mount::lean`, added to its camber).

The suspension ray starts at the moved mount and follows the bent direction
(`crates/physics/src/vehicle.rs`), so the handling comes from the geometry. A head-on hit
barely turns the wheels; one ahead of a wheel turns it hard.

`Car::pose_wheels` adds each wheel's toe to its steer angle (steered wheels get the
steering plus toe, the others just toe), and the tyre model reads that angle, so the pull
and crab come from the physics alone, and the bent wheels are visible. The steering assist
aims from the front wheels' measured slip, so it corrects part of a front bend the way a
driver holds a correction; rear toe and a front pair bent opposite ways survive it, so a
damaged car still crabs and scrubs.

`damper_wear` scales each wheel's compression and rebound damping by `1 − wear`
(`crates/physics/src/vehicle.rs`). Neither shows on the drive HUD; the H overlay lists each
corner's wheel angle and damper loss (`Shell::paint_debug`).

## Soft contacts — bushes and spectators

Bushes and spectators are pass-through, so they can't arrest the car; instead they apply a
speed-scaled drag impulse (`physics::bushes::soft_drag`), shedding a fraction of horizontal
speed, and the resulting deceleration feeds the rule above for a light chip.

- **Bushes** (`Bushes`, `BushField`, kept for the cover tiles round the car by
  `Bushes::request` or, without workers, `Bushes::stream`, called from `Game::stream_world_at`,
  `crates/game/src/load.rs`; small trees under `level_tree_min_hitbox_height_m` join as
  saplings via `Saplings::in_square`). Entering a bush above `bush_min_speed_kmh` (one-shot,
  re-arms on leaving) applies `bush_drag_strength` and a yaw torque from `drag_torque` that
  swings the nose toward the bush (zero head-on, strongest side-on). The hit radius is
  `bush_hit_radius_frac` of the radius that bush is drawn at (`props::Bush`, the one record the drawn bush is placed from too; test `every_bush_is_drawn_over_exactly_the_space_the_car_meets` in `crates/terrain/src/cover.rs`), so clipping the edge is forgiven, and is measured
  from the line down the middle of the car (`CarSpine`), so the nose and tail count too. A car
  jumping clear over a bush (its `lowest_point` is above the top of the bush as drawn, sunk into a slope) isn't touched.
- **Spectators**: each one knocked over applies `spectator_drag_strength`
  (`Game::step_spectators`, `crates/game/src/tick.rs`). No torque.

## Effects on the engine

Both engine effects hang off **one ramp**, `Damage::damage_ramp`: 0 while `hp/max_hp` is at
or above `damage_misfire_health_threshold`, rising linearly to 1 at 0 HP (or the overheat
ramp, whichever is larger). The stumble and the lower rev ceiling start together and peak
together, so "the car is hurt" reads as one state. Each tick `Car` feeds:

- **Misfire** (`misfire_level` = ramp × `damage_misfire_level_max` → `Engine::misfire_level`).
  The cap is below 1 on purpose: even a flattened engine fires often enough to pull away and
  finish. In `engine_sim::engine` a cut fires at `misfire_rate(level, load,
  damage_misfire_rate_max, damage_misfire_load_bias)` per substep and lasts
  `damage_misfire_duration_min..max`; while cut, crank torque drops to friction and the
  synth's firing voice ducks, so the engine audibly sputters (no exhaust crackle; that is
  the limiter's). Each cut also puffs bonnet smoke ([engine-smoke.md](engine-smoke.md)).
- **Rev cap** (`rev_limit_fraction`, 1 → `damage_rev_limit_min_fraction` →
  `Engine::set_rev_limit_scale`). Every gear runs out early, which the player hears as a
  lower limiter. The torque curve still keys off the real redline; only the limiter moves.
  Every consumer reads `Engine::redline_omega()` (limiter, clutch over-rev gate, crank clamp,
  auto-box upshift speeds, which `set_rev_limit_scale` recomputes when the value moves).
  `MIN_REDLINE_IDLE_RATIO` floors the capped redline at 1.5× idle so the engine always keeps
  a usable rev range. See [engine-and-transmission.md](engine-and-transmission.md).

## The thermal chain

1. **Cooling failure:** a caved-in nose breaks the radiator, whatever HP is left.
   `Damage::dent` sets `cooling_broken` once the dents have pushed the middle of the nose back
   `radiator_breaks_at_m` (`Dents::nose_pushed_back`). Only the backwards part of the push counts, so side
   and rear hits, rolls and landings don't break it, and a hit on a front corner does less than one on the grille.
   Small hits add up as their dents do, and a car with more max HP dents less, so its radiator takes more.
   It is a flag, not read live from the dents, so easing dents don't mend it. It stays broken until `repair()`, or until free roam heals the car to full.
2. **Temperature** (`thermal_step`, each tick): adds `engine_heat_c_per_s` × rpm/redline
   (plus the fitted level's `nitrous_heat_c_per_s` while nitrous delivers, in `Car::after_step`, [nitrous.md](nitrous.md)); working
   cooling multiplies it by `engine_cooling_retain_per_s ^ (dt × air)`, where `air` runs from
   `engine_cooling_still_share` standing still to 1 at `engine_cooling_ref_mps` and upwards,
   so it settles where heat in matches heat out. In snow (`car.weather == SNOW_WEATHER`) that
   `air` is multiplied by `snow_cooling_mult`. A broken radiator gets no airflow cooling at all: it
   multiplies by `ambient_cooling_retain(weather) ^ dt`, a fixed rate per weather
   (`snow_ambient_cooling_retain_per_s` in snow, `storm_ambient_cooling_retain_per_s` in a storm,
   1 otherwise), so in dry weather it only climbs. Capped at `engine_temp_max_c`.
3. **Drain:** above `overheat_temp_threshold_c`, HP drains at `overheat_hp_drain_per_s`, and
   the overheat ramp feeds the misfire / rev cap.
4. **Giving up:** reaching 0 HP sets `gave_up` and bumps `gave_up_count` once (re-armed when HP
   is back above 0). `Game` sees the count change, marks the car wrecked and kills the engine.
   For `wreck_page_delay_s` the car crashes on, still steerable but with a dead engine, watched from outside
   ([camera.md](camera.md)), and nothing else happens (on a stage the clock and ghost run on, and rolling over the finish in time still clears it;
   a car then upgraded instead of repaired starts the next stage on 1 HP, so its next hit wrecks it). Then:
   off a stage the Wrecked page offers Respawn (`Game::respawn`: back to the level spawn,
   repaired, engine cold); on a stage the run's retry/over rules apply
   ([rally-runs.md](rally-runs.md)); in a multiplayer lobby the player spectates.
5. **`repair()`** restores HP, fixes the cooling, straightens the body and wheels, clears damper wear
   and re-arms `gave_up`; it leaves the temperature for the fixed cooling to bring down. The
   respawn, the damage report's Repair and a new stage's mend (`respawn_mend`) also zero the
   temperature.

In free roam damage lands but never takes HP below `ROAM_MIN_HP` (1, `Damage::min_hp`, set in
`Game::step_car`), so the car never wrecks there, and `Game::roam_tick` mends it at
`free_roam_heal_hp_per_s` through `Damage::heal`: dents, bent wheels and damper wear ease with the
HP, and a broken radiator works again once HP is back to full. The engine
heats and overheats as usual. Teleporting or changing car still mends it outright.

With `thermal` off (unit tests), HP bottoms out at 0 without signalling anything and the car
keeps driving at the worst misfire and rev cap.

## The self-heal trickle (`Damage::regen`)

`regen` adds `damage_regen_hp_per_s × dt` (capped at `max_hp`) every tick, outside the
reset suppression. `heal` scales the dents and damper wear by missing-HP-after over
missing-HP-before, then bends the wheels to the eased dents, so all are straight exactly when HP is full.
A wheel bent to its limit starts to straighten once the body around it is back within that limit. A given-up car doesn't heal.
The authored rate is 0, so this is a no-op unless retuned.

## HP is not a damage oracle

**Never derive "did the player take damage" from HP.** Repairs and healing mean a crashed car
can read pristine. If a feature needs "was this drive clean?", latch the fact when a loss is
applied; `Damage::impact_loss_total` counts every impact loss (the game uses it for crash
stats and stunt resets).

## HUD

`game::hud::Hud::update_damage` reads HP each frame: the segmented rim of the gauge dial is
health, losing segments as `hp / max_hp` drops; a warning pulse below `hud_low_hp_warn_frac`;
and a red impact flash sized to each loss. The rim hides when `hud_hp_enabled` is off.
Engine temperature and the cooling warning show on the dial. See [hud.md](hud.md).

## Damage report

After a cleared stage's pay (and, in a lobby, the leaderboard), `Screen::Damage` (`pages/damage.rs`)
paints two panels. The top bar and the stage strip are the shared frame's:

- **Car**: the car drawn from above. The engine block is the car's total health: it takes the health's colour, with the same % as the panel beside it, and sits where the car carries it between the axles (`engine_pos` in `cars.json`, read by `config::engine_pos`). The radiator is red once `Damage::cooling_broken` trips, and each wheel turns the way it is bent (`DamageReport::nose_left`), by how far its alignment is off, and takes the colour of its state.
  Beside each wheel its alignment (`wheel_toe`) and damper wear (`damper_wear`) are words only: Straight / Slightly off /
  Misaligned / Very misaligned, and OK / Lightly damaged / Damaged / Very damaged. `DamageReport::new` grades the raw values
  with `Grading`: a value reads light, heavy or severe once it reaches `damage_report_light_frac`,
  `damage_report_heavy_frac` or `damage_report_severe_frac` of its limit (`damage_wheel_toe_max`,
  `damage_damper_wear_max`). No angle or wear number is shown. The drawing shrinks to fit a phone held sideways (`car_scale`); below `DRAWN_MIN`, as on an upright phone, it becomes a table of the same words.
- **Engine health**: the **% health** to the nearest whole number, counting up (`health_percent`, which the cards below use too: only an
  unhurt car reads 100% and only a wrecked one 0%), and the stage's HP over time as bars. `Run::hp_history` is
  captured in `Game::pay_stage` from the stage tape's `CarState` keyframes (`stage_replay::Tape::hp_timeline`), ending at
  the car's final HP and falling back to the current HP when there is no tape.

Under them, in place of a bottom bar, are two equal cards (`common::choice_card`, filled by `run/game/run_pages.rs` `damage_choices`):
**Repair to 100%** on the left and **Upgrade car** on the right, which is focused on open. Each has one gold line saying what it costs. A wreck that rolled over the line reads the 1 HP it starts the next stage on (`LIMPING_HP`).

**Repair** (`Damage::repair`, engine cooled) advances straight to the next stage, skipping the draft;
when the car is above 50% HP a confirm modal reminds the player that repairing means no upgrade this
stage (`Popup::Repair` in `WorldSystems::popup`, Cancel / Repair, opening on Repair; back cancels);
**Upgrade car** opens the draft with Back returning to the report, so the damage carries into the next
stage unless repaired. The last stage goes straight to Victory. Tests: `crates/game/tests/run.rs`
(damage report flow, timeline, final percentage and per-corner grades), `crates/game/tests/damage_report.rs`
(the panels fit the frame and every word fits its place), `crates/game/tests/shell.rs` (the orbit
keeps its radius), `run_level.rs`, `run_lobby.rs`, `pages.rs` (layout) and `pages_mp.rs` (keyboard/pad
navigation).

## Config knobs (`config/game.toml`, read by `damage_config_from_json`)

`impact_threshold_g`, `impact_ref_speed_kmh`, `impact_ref_hp_loss`, `impact_max_loss`,
`damage_regen_hp_per_s`, `free_roam_heal_hp_per_s`, `damage_misfire_health_threshold`, `damage_misfire_level_max`,
`damage_rev_limit_min_fraction`, `damage_misfire_rate_max`, `damage_misfire_load_bias`,
`damage_misfire_duration_min` / `_max`, `dent_depth_m`, `dent_radius_m`,
`dent_deepest_m`, `damage_wheel_toe_max`, `damage_wheel_move_max_m`,
`damage_damper_wear_gain` / `_max`; the thermal chain's `radiator_breaks_at_m`,
`engine_heat_c_per_s`, `engine_cooling_retain_per_s`,
`engine_cooling_still_share`, `engine_cooling_ref_mps`, `snow_cooling_mult`,
`snow_ambient_cooling_retain_per_s`, `storm_ambient_cooling_retain_per_s`, `overheat_temp_threshold_c`,
`engine_temp_max_c`, `overheat_hp_drain_per_s`; soft contacts `bush_drag_strength`,
`bush_drag_torque`, `bush_min_speed_kmh`, `bush_hit_radius_frac`, `spectator_drag_strength`;
HUD `hud_hp_enabled`, `hud_low_hp_warn_frac`. Per-car `max_hp` is catalogue data. Menus never show HP: they show **Durability**, 1 to 10,
which is `max_hp / durability_hp_per_point` (`compare::durability`).

**Snapshot:** `Damage::snapshot` / `restore` carry HP, dents, toe, mounts, damper wear, the thermal chain
and the damper RNG stream, `wear_rng_state`
(`snapshot_restore_round_trips_including_the_rng`).
