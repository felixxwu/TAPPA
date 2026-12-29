# Stage replay (before the stage results)

**Sources:** `crates/game/src/stage_replay.rs` (`Tape`, `CarState`, `Playback`, `Director`), `Game::tick` (`tick.rs`:
`record_stage_tick` in `step_car`, `tick_playback` in place of the car while replaying, `view` → `replay_view`),
`run/game.rs` (`Screen::Replay`, `run_key`), `run/game/stage_end.rs`, `pages/run.rs` (`RunPage::replay`, `button_page`),
`pages/menus.rs` (`replay_up`, `pauses`), `app/src/shell.rs` (`run_step`, the HUD skipped while `replay_up`).
Config: `replay_*` in `config/game.toml`.

When a stage is cleared the car first runs on past the line (`Screen::Finish`): the game keeps running, `step_car`
replaces the player's input with full brake and handbrake (`run_finishing`; just the handbrake under 1 m/s, so the brake
pedal can't select reverse), and the page shows only a timing board (`pages/finish.rs`: you and the opponent, the faster on top, with the gap between them and any time penalty; in a lobby, a player who never finished
is last with DNF, why, and "Cleared by another player") and Continue. The run-off isn't recorded and does no damage (`step_car` puts the damage back after the tick), and the car is left where it stopped, never reset to the road (`tick_road_recovery`). Continue starts the replay: the stage just driven plays back on a loop under a director camera, with no HUD and only a
**Continue** button at the bottom. Continue puts the car back as it finished and opens the results (`Screen::Cleared`).

## Recording

`record_stage_tick` runs in `step_car` while `run_driving` (screen `Stage`, phase `Driving`: from the green light to the
finish). Each tick it stores a `Frame`: the physics body's state (`body_state`), the car's own transform and velocities
(`Vehicle::transform` / `linear_velocity` / `angular_velocity`, which can differ from the body's), the input the car
is given, and how it was steered (`direct_steering`, `steer_assist`), so changing the setting later doesn't change the
replay. Every `KEY_EVERY` (30) ticks, from the first, it also stores a `CarState` keyframe: body, vehicle pose, wheel
states, drivetrain, damage, steering and its eased request, the parking hold and the other per-tick car fields. `run_place_stage` and `run_retry` clear the
tape, so a retry records afresh. About 100 bytes a tick plus a keyframe each half second.

## Playback

`start_stage_replay` (Continue on the finish screen) saves the car as it finished and starts at frame 0. `Game::tick` then runs
`tick_playback` in place of `step_car`, road recovery and the run tick. It puts the frame's pose (no `Vehicle::sync`:
that would step the springs twice), then runs the real `Car::tick` on the recorded input. So the engine note, gear
changes, suspension, wheel spin, dust, tyre marks, exhaust flames and smoke all come out of the live simulation. On a
keyframe tick the keyframe is put first. The physics engine keeps state of its own that can't be copied (contact
caches), so this keeps the drive and replay in step: the test drive matches to about 1e-5 rpm. `CarState::put` leaves the
engine's unread sound cues (`bov_event`, `nitrous_event`) as they are: a keyframe can hold one the
drive had not yet drawn a frame for, and the tick before it has already played that one.

- The replay car takes no damage of its own: it wears the last keyframe's, so dents, bent wheels and a hurt engine show from
  within half a second of the hit (`a_car_damaged_on_the_stage_replays_with_the_same_damage`). It fells no trees: `Car::tick` isn't
  given the level's `Trees`, so a tree it touches keeps its hitbox.
- Each lap starts with every felled tree drawn standing and the crowds at the start line on their feet. `Tape` holds the
  trees felled on the stage (`Fell`, `record_stage_fell`) and each falls again on its tick; only the drawing changes, since
  the car follows recorded poses. Crowds aren't recorded: the replayed car knocks them over afresh. `stop_stage_replay`
  puts the felled trees back as they were at the finish and places the crowds there afresh.
- A run ended from outside while the replay plays (lobby host quits or drops) stops it in `Game::end_stage` (`StageEnd::Quit`).
- The replay is one of the run's views (`RunView::Replay`, [rally-runs.md](rally-runs.md), "What the player is doing"), so it can't play without a run or while watching another player.
- At the end it loops: frame 0 again and the camera cut back to its first shot. Each jump bumps `car_swaps`, so the
  renderer starts its dust and tyre marks afresh rather than streaking across the map.
- `in_cockpit` is false while replaying, so a player who drove from the cockpit sees the whole car and no cockpit.
- The game is not paused under the replay page (`Menus::pauses` is false while `replay_up`), the shell drops its
  menu orbit camera (`intro_cam`) and skips the HUD.

## Other cars

The stage's pace opponent runs beside the replayed car: `ghost_motion` reads the recorded stage clock (`Frame::clock`), so it
is back at its start on every loop. Trap stages have no opponent car. In a lobby each tick also stores where the other players
were drawn (`Other` in `Tape`), and `Game::other_cars` hands those out in place of the live tracks, for both drawing
(`pose_players`) and engine and tyre sound (`EngineMix::frame`). Their dents are not recorded: they wear their latest.

## Director camera (`Director`)

Five shots, in turn: **Orbit** (9 m, circling at 0.4 rad/s), **Flyby** (fixed
offset 6, 2, 6), **Wheel** (low at the front wheel, `half_width + replay_wheel_cam_clearance_m` out, looking 14 m down
the road), **HighWide** (0, 14, 16 helicopter), **Roadside** (planted 35 m up the smoothed travel line, 1.6 m above
the ground or the road if that is higher, held still until the car is 40 m past, three plants then back to the
rotation). Tracking shots hold `SHOT_DWELL_S` (4 s). Roadside and HighWide use the constant-subject-size zoom:
`2·tan(fov/2) = replay_frame_subject_size / (distance · replay_frame_screen_fraction)`, clamped to
`replay_frame_fov_min..max` and eased at `replay_fov_smoothing`, snapping on a cut. Every shot but Wheel keeps
`CLEARANCE_M` over the terrain (`bake.height`).

## Tests

`crates/game/tests/run.rs`: `the_replay_drives_the_stage_again_on_a_loop_and_puts_the_car_back_after` (pose and rpm
match the drive tick for tick, two laps, car restored), `the_replay_screen_comes_before_the_results_and_continue_leads_to_them`,
`past_the_line_the_car_brakes_to_a_stop_under_the_margin_and_continue_starts_the_replay`, `pages/finish.rs` `the_faster_one_is_on_top_and_a_stopped_player_is_last`,
`run_level.rs` `holding_the_throttle_past_the_finish_line_leaves_the_stopped_car_where_it_is`,
`a_replay_steers_like_the_drive_even_after_the_steering_assist_is_switched`,
`the_director_cuts_through_every_shot_and_frames_far_cars_with_a_longer_lens`; `clearing_a_stage_gives_its_pay_…` and
`run_level.rs` go through the replay; `the_replay_starts_with_the_trees_and_people_of_the_stage_standing` there. `run.rs` `the_replay_runs_the_opponent_alongside_from_the_start_of_every_lap`, `run_lobby.rs`
`the_replay_shows_the_other_players_where_they_were_during_the_stage`; `pages.rs`: `the_replay_page_continues_from_the_keyboard_or_pad`.
