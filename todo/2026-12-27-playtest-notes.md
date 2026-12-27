# Play test notes

**Status:** 2026-12-27, all 13 items built, as described below. Only "Later" is left.

**Depends on:** nothing.

Answers marked *(assumed)* were not put to Felix; the rest are Felix's decisions. New numbers go in `config/game.toml`.

## 1. One restart per stage

Today a run has `run_retries` (3) shared over its 6 stages.

- Every stage gives one restart, spent by Restart stage in the pause menu or by Retry after a wreck or a slow finish.
- An unused one is lost at the next stage. Failing with none left ends the run.
- **Where:** `run_retries` becomes 1 and means per stage; `Run::retries_left` goes back to it when the run moves to its next stage (`Game::run_next_stage`). Wording: the pause row, `Screen::Failed` ("Free retries left") and the roadmap facts say it is for this stage.
- Who may restart in a lobby does not change *(assumed)*. A saved run from before the change is capped at 1 *(assumed)*.
- **Test:** a restart spent on one stage is back on the next, and an unused one does not add up.

## 2. Reset to road costs the wait it skips

Today a manual reset is free, so it beats waiting for the automatic one.

- A manual reset adds the time left on the automatic reset. Off the road with 2 s left adds 2 s.
- Stuck or flipped: what is left of `recovery_timeout_s` (3 s). If both countdowns run, the shorter one left *(assumed)*.
- On the road with neither running: the full `off_road_reset_timeout_s` (10 s).
- The automatic reset adds nothing, as the wait was already served. Resets stay unlimited.
- Free during the countdown and in free roam *(assumed)*. It counts in lobbies.
- The stage time and the gap to the ghost jump at once, with "+2.0 s reset" on the HUD.
- **Where:** `Game::reset_to_road` is called by both the player and `Game::tick_road_recovery`, so the two need telling apart; read `attempt.off_road_s` and `attempt.stuck_s` before it clears them. Add to `Run::penalty_s`, which `Run::total_s` already counts.
- `penalty_s` is worded as a cut penalty in `run::game::penalty_text`, `pages/finish.rs` and `pages/results.rs`. Those become "time penalty" *(assumed)*.
- **Test:** the penalty for each case above, and none for an automatic reset.

## 3. Racing line setting: four choices

Today it is on or off.

| Choice | Drawn |
|---|---|
| Off | nothing |
| Braking only | only the chevrons that are turning red |
| Line only | the whole line, always white and flat |
| Full (default) | the whole line, red where you must brake, as today |

The options show their names only, with no description under them (Felix, 2026-12-27).

- **Where:** `RACING_LINE_KEY`, `racing_line_on` and `racing_line_chevrons` (`run/game.rs`), `Effect::RacingLine`, and the Display page row (`pages/settings.rs`). A saved `true` reads as Full and `false` as Off.
- **Test:** which chevrons each choice gives, the old saved values, and the settings nav test.

## 4. Dimmer headlight beam

- The player's beam on the ground and trees is about 15% dimmer at night and in storms. Same reach (`headlight_range_m`) and shape.
- The glow on the lamps and the glare from cars facing the camera stay as they are.
- **Where:** `headlight_color`. Check first that nothing but the beam reads it.
- **Check:** render night and storm before and after.

## 5. Nitrous: unlimited, limited by heat

Today level 2 adds a tank, level 3 removes the heat, level 4 is unlimited, heatless and fires by itself.

- No tank at any level. Hold the button to fire; it never fires by itself.
- Levels differ only in heat. From normal driving temperature, holding it overheats the engine after about **5 s, 8 s and 12 s** for the first, second and third pick.
- Power gain stays `run_nitrous_gain` at every level.
- Starting values, worked out from `Damage::thermal_step` at about 62 °C and 21 m/s: 13, 9 and 6.5 °C/s of extra heat (today 8). Tune by driving.
- Overheating itself does not change: misfires and `overheat_hp_drain_per_s`.
- **Goes:** `nitrous_tank_seconds`, `nitrous_unlimited`, `nitrous_heatless`, `run_nitrous_level_tank_s`, the charge, drain and empty cue in `Engine`, the violet pips on the dial (the red face already shows the heat), and keeping the charge over a reset.
- **Changes:** `fitting::apply_part`, `EngineConfig::has_nitrous`, `Car::physics_process`, and the touch layout, which hides the NOS button at the top level today.
- **Card text:** first pick "+N hp, heats the engine"; later picks "Less nitrous heat" *(assumed)*. Fix the shop text "one tank a stage".
- **PI and predicted times:** `nitrous_share` used the tank size. It becomes the share of the time nitrous can fire without overheating, roughly 0.23, 0.33 and 0.46 with the values above *(assumed)*. The before-and-after table shows how long it can be held: "+N hp for N s".
- **Test:** a higher level takes longer to overheat, and nitrous fires only while the button is held.

## 6. Next stage's weather before you choose

- The draft and the damage report both show the next stage's weather, as an icon and its name. Only the next stage.
- The weather is already drawn for the whole run (`Params::weather_for`), so nothing new is decided.
- **Where:** `pages/run.rs` (Draft), `pages/damage.rs`, `run/game/run_pages.rs`. Use the roadmap's name for each condition.
- **Check:** UI shots of both pages, wide and narrow.

## 7. 360 stunt

- A full 360° turn in one direction pays £1,000, on the ground or spinning flat in the air. A 720 pays £2,000.
- The car must keep moving. The limit is `stunt_drift_min_speed_mps` (10 m/s) *(assumed)*.
- A damaging hit or being placed cancels it. A jump's landing counts as a hit but must not cancel a spin made in the air *(assumed)*.
- The same spin does not also pay as a drift or a reverse entry. A jump still pays for its air time *(assumed)*.
- Turning back the other way starts the count again. Ordinary cornering must not count: measure the turn of the body against the direction of travel, not the heading.
- **Where:** `Stunts::step` and its `Reading` (`world_systems/stunts.rs`), a new `stunt_spin_money`, and a count in the Stats page. Message: "360 +£1,000", "720 +£2,000".
- **Test:** one spin, two spins, a spin undone halfway, a long bend that turns 360°, a spin with a hit, and no double pay.

## 8. Paler snowy gravel

- In snow, gravel roads are clearly paler than now, still easy to tell from the verge, with ice patches still visible. Other weathers do not change.
- **Where:** `level_snow_road_lighten` (0.45). It lightens tarmac too: if tarmac then looks wrong, split them in the terrain shader.
- **Check:** render snow before and after, on gravel, tarmac and ice.

## 9. Durability from 1 to 10

Today cars have 600 to 1,700 HP, and the comparison shows "Health" and "15 mph crash damage".

- One "Durability" row, 1 to 10, replaces both, everywhere cars or upgrades are compared. The Indestructible upgrade still reads "Indestructible".
- No HP numbers in menus. The dial's rim still drains as it does today.
- Cars stay exactly as tough as now: `max_hp` stays in `cars.json` and only the display changes.
- **Rating** *(assumed)*: `max_hp / 170`, rounded and kept within 1 to 10, so a 10 takes twice what a 5 does. XJS 4; Beast and 911 4; Viper, Twingo, Yaris and Clio 5; Acty and MX-5 6; Focus 7; Charger and A6 8; F-150 10.
- **Where:** `run/compare.rs` (`CRASH_DAMAGE`, "Health") and the HP part of `fitting::change_line`.
- **Test:** the rating is clamped at both ends and rises with `max_hp`.

## 10. Aero grip slider greyed out without downforce

- When the car makes no downforce, the slider cannot be moved and says "Aero grip: needs the Aero kit or a Downforce upgrade." It keeps its saved value.
- **Where:** `pages/tune.rs` `build`, the same way as `Split::Locked`.
- **Test:** locked without downforce, open with it, and the nav test.

## 11. Outside view of a wreck

- The moment the car is wrecked (0 HP), the view cuts from any camera to a slow orbit round it as it crashes on. Smaller hits and rollovers do not change the view.
- The wreck page comes after 3 s: `wreck_page_delay_s` goes from 2 to 3.
- The saved camera choice comes back on the next stage or respawn. The camera must not go under the ground, and nothing may stand between it and the car: the orbit starts at an angle with a clear view, and moves in when something still gets in the way.
- Rolling over the finish in time while wrecked still clears the stage, as now.
- **Where:** `Game::view` (`tick.rs`), on while `attempt.wreck_s` is set, reusing the orbit in `crates/game/src/shell/orbit.rs`. The bodywork must be drawn when the view leaves the cockpit.
- **Test:** the view leaves the cockpit on the tick of the wreck and returns after a retry.

## 12. Closed roads on the minimap

- During a stage, every road that is not part of the stage is a faint dark grey, gravel and tarmac alike. The stage's own road keeps today's colours.
- Free roam and the full-screen map do not change.
- **Where:** `minimap_paint::paint_picture`, which draws all of `MapData::chains` in `ROAD` or `TARMAC` and has the `route`.
- **Check:** renders in dry and in snow.

## 13. Settings from every run page

- A gear button in the top bar of: Roadmap, Ready, Finish, Replay, Cleared, Leaderboard, Damage, Draft, Failed, Over and Victory. Not on garage, car choice or lobby set-up pages.
- Back returns to the same page as it was: same cards, selection and scroll.
- The button is reached with up from the page, like anything else on it, with no new key *(assumed)*.
- In a lobby the others are not paused, and a page that changes meanwhile shows its new state on Back.
- **Where:** `Menus::run_key` already opens settings for the key `settings` and returns through `Menus::from_run`; the pages only need the button.
- **Test:** the nav test for every page listed, and Back landing where it left.

## Later, not part of this

- **Pacenotes.** Form not decided (icons, voice or both).
- **Boss stages.** Lap races on closed loops: a mini boss on stage 3 and the boss on the last stage. Routes today never touch themselves (`stage::build`), so loops need their own route finder.

## Docs

The `features/` files are updated for all 13.
