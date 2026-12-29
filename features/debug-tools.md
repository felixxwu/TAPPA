# Debug Tools

## The H debug view

**H** cycles `Game::debug_overlay` (off, readouts, readouts with ground tiles, off) in every build (handled in `Shell::input` in
`crates/app/src/shell.rs`, no settings gate). In photo mode H instead hides the photo legend.
While it is on:

- a line graph of the last 240 frames of wheel force feedback output (-1..1, green, zero line in white) sits under the readouts (`Shell::paint_ffb`, fed by `Shell::feed_ffb` from `play/wheel.rs`; flat with no wheel);
- the car body is hidden (`car.body_hidden` in `app::viewer`), so the collision hull shows;
- force arrows and the see-through collision hull are drawn, plus on the second press the
  ground tile borders and fills
  (`crates/game/src/debug_draw.rs`, drawn over the scene ignoring depth by
  `crates/render/src/debug.rs`);
- the dev readouts and the per-tyre curves are painted top-left (`Shell::paint_debug`),
  with the yaw readout (`hud::chrome::paint_yaw`).

### Force arrows and shapes

`debug_draw::arrows` draws, per live wheel contact and per downforce point:

| Color | Force |
|-------|-------|
| Green | suspension normal force |
| Red | tyre friction force (the impulses the drivetrain applied) |
| Blue | aero downforce (`Car::downforce`) |
| Yellow | combined steer-assist torque (one arrow above the roof) |

The yellow arrow is `Car::steer_assist_readout`, the understeer steer assist and
spin-protection yaw torques summed into one signed number; it points left along the car's
side axis when the aids turn the nose left. Lengths are `METRES_PER_N` / `METRES_PER_NM`;
an arrow under 1 cm is skipped.

`debug_draw::hull` fills the chassis collision hull (see [car-physics.md](car-physics.md),
"Hitbox shape"). `tile_borders` / `tile_fills` outline the streamed ground tiles and lay a
see-through fill over them: white near 24 m tiles, orange mid and magenta far chunks. The
hull and arrows move with the drawn car between physics steps (`smooth::carry`); the tiles
stay on the ground.

### Dev readouts

`paint_debug` lists speed, gear, rpm, boost (`hud::boost_text`: percent of full boost, or
`Boost N/A` without forced induction, see [forced-induction.md](forced-induction.md)), the
world seed (`seed_text`, from `track_seed`, so a stage can be reproduced), then the tyre
curves, then each wheel's toe change and damper wear from damage.

### Per-tyre curves

Four plots laid out as the car's plan view, front axle on top, left wheel on the left
(`hud::corner_index`, `GRIP_CORNERS`), drawn by `hud::chrome::paint_tyre_curves`. The
force-feedback trace sits to their right.

Each plot is that tyre's live curve (`engine_sim::tire::grip_curve`): combined slip across,
force up. Its height is μN (all four share one full scale,
`TYRE_PLOT_FULL_SCALE_N_PER_KG` × car mass), so load transfer and surface raise and lower it;
its peak moves sideways with surface and with load per width (`peak_slip_scale`). The marker,
upright and level lines show the slip the tyre is at and the force the curve gives there.
The curve leaves out camber loss, low-speed boost, the traction ellipse and the force caps.
The label reads grip used and slip angle, e.g. `FL 62% 4 deg`; `--` and an empty plot mean
no contact. A sample render is `--ui-shot=hud_yaw`. An unknown `--ui` page is an error.

The percentage is how far up its grip curve the tyre is: its combined slip over the slip it
peaks at (`engine_sim::tire::grip_fraction`, stored per contact as `slip_use`, read with
`Drivetrain::wheel_grip_usage`). **100% is exactly on the limit**, and readings climb past
100% while the tyre slides; they are not clamped. `grip_color` tints it neutral, **gold**
approaching the limit (`GRIP_WARN_FRAC`) and **red** at or past it (`GRIP_LIMIT_FRAC`).
`--` means the wheel has no contact, distinguished from `0%`.

**Why slip and not force.** Force over the `μN` limit cannot exceed 100%, and past the peak
the curve falls toward the sliding plateau (`sliding_grip_ratio`), so a force reading comes
back down as the tyre lets go: "70%" could mean grip in reserve or already sliding. Slip
rises steadily through the limit, so it separates the two.

The slip is the combined magnitude with the longitudinal part weighted by
`traction_ellipse_ratio`, so one number covers braking and cornering together, and the
divisor is the contact's own surface-dependent `slip_peak`, so a reading means the same on
any surface. `slip_use` is not only a readout: it also sets the pneumatic trail in the
steering feel (`Car` in `crates/physics/src/car.rs`) and feeds the front-axle state the
steering reads (`Drivetrain::front_axle_state`, [car-physics.md](car-physics.md)), so
changing `grip_fraction` changes how the car steers.

## Performance numbers

The **P** key cycles the per-object stats overlay (`Perf` in `crates/app/src/shell/perf_overlay.rs`,
see [rust-game.md](rust-game.md)). Replay timing reports for the benchmark come from
`crates/app/src/perf.rs` ([benchmark.md](benchmark.md)).

## Tests

- `crates/game/src/debug_draw.rs` → `an_arrow_is_a_shaft_and_two_barbs_and_a_tiny_force_draws_nothing`
- `crates/game/tests/hud.rs` → `grip_cells_map_to_corners_and_colour_by_limit`,
  `the_yaw_readout_draws_left_turns_right_of_the_middle_and_right_turns_left_of_it`

## Saved game state (look-only)

Reproduces one frame (`crates/app/src/state.rs`): car, wheels, camera, spectators (including fallen), felled trees, weather, brake lamp and tick. Ground and scenery are rebuilt from the level. Nothing keeps simulating; tyre marks, smoke and the HUD are not saved, and the fitted profile is not saved (only the car id).

- Save: F9 in the game. Native writes `snapshots/<time>/state.json`; web posts it to the dev server (`tools/bench_collector.py`), which keeps it in `build/rust-web/state.json`. `--game-shot` also writes `state-<tick>.json` beside each PNG.
- Draw natively: `viewer --state=path/state.json [--out=dir] [--size=WxH]` writes `state.png`. A state holds six numbers per wheel (hub x y z, steer, spin, lean = camber); older files with five load with lean 0.
- **Looking round** (`--game-shot=<tick> --look=<degrees to the left>`): the shot as with the right stick held at that angle (180 looks back), in whichever `--cam` is picked ([camera.md](camera.md), "Free look").
- **From a chosen spot** (`--game-shot=0 --eye=ex,ez,tx,tz[,h,fov[,ty]]`): the camera at `ex,ez`, `h` metres above the ground, looking at `tx,tz` (`World::aim_at_crowd`).
- **Speed camera** (`--game-shot=0 --trap=<number>[,back,right,height,fov,target height] [--flash]`): starts a run's first stage and looks at that trap's camera from `back` metres before it. `--flash` shows it just beaten; `--ui=hud` adds the trap panel (`World::aim_at_trap`).
- **Driving a stage** (`--game-shot=<ticks> --stage=traps|race [--nitrous] --ui=hud`): starts a run whose first stage is of that kind and holds the throttle, and the nitrous with `--nitrous`, for that many ticks (`viewer::drive_first_stage`).
- **Ticket photos** (`--game-shot=0 --trap=1 --ui=tickets`): parks the car past each trap of the stage in turn, takes its photo and draws the results page of tickets with all ten (`World::photograph_traps`). Every `--game-shot` with `--ui` is laid out as the game lays out a window of `--size` pixels (`Shell::lay_out_for_window`), so use a real window's size, like 3024x1964 or 2400x1080.
- **Recording a stage intro** (`--game-shot=<frames> --film=traps|boss|start --size=1280x720`): runs the game's own screens and writes one PNG every `--every` ticks (4, so 15 frames a second); join them with ffmpeg. `traps` is the camera flight, `boss` the versus card, `start` the boss driving off and the countdown. Menu cameras that run on wall-clock time (the orbit and the fly-in) are left out, so `start` is seen from the driving camera.
- **Motion blur** (`--game-shot=<tick> --blur`): draws the shot with blur, which is left out otherwise ([rendering.md](rendering.md), "Motion blur").
- **Wheel close-ups** (`--game-shot=0` plus one of these, optionally `--car=<id>`; needs a GPU: in a container without one install `mesa-vulkan-drivers` and set `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`, `XDG_RUNTIME_DIR` to a private dir): `--wheel-rig="<travel mm from ride height list>;<rack degree list>"` overwrites the front-left wheel's suspension length and steering (nothing is ticked) and writes `rig-c<mm>-s<deg>-{front,side,quarter,front_axle,rear_axle,low_side}.png` (the last three look along and across the axles from hub height, for the [visible suspension](suspension-visuals.md)); add `--rig-geometry=key=value,...` to try geometry numbers (any field name `geometry::AxleGeometry::set` accepts, e.g. `caster_deg`, on both axles) without touching a car. `--wheel-scene=rest|dive|corner|slide|air|landing|flipped` drives the real physics into a situation and writes `scene-<name>-<label>-{front,side,quarter}.png`, printing a `STAT` line per shot (travel of all four wheels, rack angle, camber, trail, rack torque). `--wheel-scene=crash-front|crash-corner|crash-side|crash-rear|crash-wreck` drives the car into a wall or post at `CRASH_KMH` (default 50), lets it settle (`crash-wreck` instead spreads `CRASH_HITS` equal hits, default 3, around the body until 0 HP, prints a `WRECK` line with the dent depths and saves the game's own view of the wreck, at the cut and later in its orbit, as `scene-crash-wreck-{cut,orbit}.png`), prints a `CRASH` line (HP, toe, mounts, damper wear) and also writes whole-car views `scene-<name>-{left,right,nose,tail,above}.png` and `state-<scene>.json`; `CRASH_WEATHER=night` sets the weather and `CRASH_FRIEND=1` draws a copy of the car beside it as another player's. `--wheel-scene=lights` stops the recorded run at night (or `CRASH_WEATHER`) and writes `scene-lights-{oncoming,oncoming-near,oncoming-far,oncoming-edge,coast,brake,backfire,nitrous}.png`: the headlights from in front, and the brake glow and exhaust flash from behind. The driving scenes start from the recorded run (`WHEEL_REPLAY_TICK`), the others settle in the yard (`WHEEL_SETTLE` ticks).
- Draw on web: `http://localhost:8080/?state=state.json` (any URL the server serves works).

## Gear graph

`cargo run --release -p game --example gear_graph -- [car ids]` (`crates/game/examples/gear_graph.rs`) draws rpm against speed in each gear, stock and with the Gearbox upgrade, for the named cars or all of them. It reads the config as `fitting::field` fits it, writes `build/gear_graph.html` (open it in a browser) and prints each gear's top speed. The dashed line is where the automatic gearbox changes up (`upshift_redline_fraction`).

## Speed log

For setting speed-trap targets from real driving. `TAPPA_SPEED_LOG=build/speed_log.jsonl ./rust_start.sh` adds one JSON line per stage driven to its end (cleared, too slow or wrecked) to that file (`WorldSystems::speed_log`, `Game::write_speed_log`); without the variable nothing is written. A line holds the player's speed the first time each point of the stage was reached, and the speeds of simulated drivers in the same car (`run/speed_traps.rs`, `StageLog`). A simulated driver's skill is the share of the car's grip and brakes they use: 1 is the perfect drive the braking chevrons are drawn from. They count upgrades, tuning, weather and road surface, but never nitrous.

`cargo run --release -p game --example speed_report -- [file]` picks up to 10 likely trap spots on each stage (`StageLog::trap_spots`: where the car gains speed and a perfect and a sloppy driver differ most, after the first braking point) and prints the player's speed, the perfect one and the skill the player's speed equals there, then how many points the drive would earn with every target set at a given skill.

## Controller inspector

`viewer --pads[=seconds]` lists connected controllers and their raw axes/buttons; see [wheel-input.md](wheel-input.md).

## Drive to WAV

Driving sounds as files, without a window, sound card or graphics (`crates/app/examples/drive_wav.rs`):

`cargo run --release -p app --example drive_wav -- <out dir> [--car id] [--scene name] [--mute engine,rolling,skids,wind,stones,impacts,scrape,car,weather,steam,forest,rattle] [--master 0..1] [--no-abs] [--cockpit]`

Each scene (`scenes`) drives the real car (the MX-5 unless `--car` says otherwise) on flat ground from a script, through
`Game::tick`, `EngineMix::frame` and the real `Mixer`, and writes a 16-bit stereo WAV at 48 kHz. The scenes are
`accelerate_lift`, `gravel_tarmac_gravel`, `hard_slide`, `wheelspin_start`, `locked_wheel_stop`, `jump_landing`,
`mixed_drive`, and for crashes `wall_hits` (stone on the left, wood on the right, then stone head-on, each faster), `wall_slide`,
`tree_fall` (three trees, each larger and hit faster), `drop` (from three heights), `gears_and_handbrake` and `weather_and_damage` (a hurt, boiling car over a ramp between trees, in rain then a sandstorm). The clips are at the game's level with default volumes; `--master` moves the Master slider.

For each it prints what the car did (top speed, most tyre slip, time with all wheels off the ground or locked, when the
ground changes), then each group rendered alone against the engine over the moments it is due: rolling while moving on the
ground, skids in the scene's own slide, spin or lock (elsewhere while a tyre slips fast), wind above 20 m/s, stones while
moving on gravel, scraping while its layer is on, and impacts (hits, trees, the wreck) the car's own noises and rattles for half a second after each, and weather, steam and forest while their layers are on. It ends with the engine and mix over the whole clip, how far the limiter turned the mix down, and any
full-scale or broken samples, ending in an error if there are any. The same build and arguments write the same files.
`--no-abs` turns off the anti-lock brakes, which the game has no setting for. `--cockpit` listens from the cockpit camera, muffled,
and ends the file names in `-cockpit`, so both versions of a scene can sit in one folder.

It differs from the game in that the ground is a flat box (a wedge in `jump_landing` and `mixed_drive`), walls are plain boxes, there is no level or music,
the crash scenes put the repaired car down at speed instead of driving it there, and the camera is taken to be at the car.
