# Debug Tools

## Dev keys (exposed to every build)

| Key | Action | Does |
|-----|--------|------|
| **H** | `toggle_debug_arrows` | Per-wheel force arrows + the HUD dev readout (below) |

It is gated on `SettingsMenu.dev_tools_enabled()`, which defaults to **true** — release
exports (including the web build) get them too, same as the editor and debug exports. A config
value that starts a feature on still works in any build regardless of the switch.

**Tests:** `tests/headless/test_debug_arrows.gd`, `tests/headless/test_hud.gd`, `tests/headless/test_level_stats.gd`, `tests/headless/test_perf_log.gd`

## Wheel force visualization

**Source:** `scripts/wheel_force_debug.gd` (`class_name WheelForceDebug extends
MeshInstance3D`). Created by `car.gd` in `_ready()`.

Draws per-wheel and aero force arrows as an immediate mesh. Toggled with **H**
(`toggle_debug_arrows` input action). The **H** toggle responds whenever
`SettingsMenu.dev_tools_enabled()` is true (the default in every build, including
release exports such as the web build), so players can summon the dev arrows too.
A config that starts them visible (`debug_wheel_forces`) still works in any build.

The **H** toggle is handled in `car.gd._timed_physics_process`, **before** the
drivetrain step — not in the overlay. The car flips the overlay's `visible`, hides
the body, and sets `drivetrain.publish_readouts = <overlay visible>`. The drivetrain
only builds its per-wheel `readouts` dicts while `publish_readouts` is on (pure waste
otherwise). Deciding it before the step is essential: the overlay is a **child** of
the car, so it runs *after* the parent's step — if it flipped the gate itself the
readouts would lag a frame and the arrows would draw in empty the frame they're
toggled on. The overlay now just renders whatever visibility it's left in.

| Color | Force |
|-------|-------|
| Green | suspension normal force |
| Red | tire friction force (applied by drivetrain) |
| Blue | aero downforce (at axle midpoints) |
| Yellow | combined steer-assist torque (single arrow above the roof) |

The **yellow** arrow is a single helper for the two steering aids combined —
the understeer steer assist and the spin-protection torque, which are both yaw
torques about the car's up axis. `car.steer_assist_readout` sums them into one
signed scalar (positive = the aids are rotating the nose **left**), reset and
re-accumulated every physics tick. The overlay draws it above the roof pointing
**left/right** along the car's lateral axis, its length scaling with the total
torque (`debug_assist_arrow_scale`, m per N·m). A zero-length arrow (no assist
active) is skipped.

`_physics_process(delta)` rebuilds the mesh each frame from:
- `drivetrain.readouts` — per-wheel `{normal, demand, applied, grip}` data (the arrows
  use the first three; `grip` feeds the HUD grid below),
- `car.downforce_readouts` — `[global_point, force_vector]` pairs.

The same **H** toggle also reveals the HUD's numeric readout cluster — membership is
`hud.gd` → `DEBUG_READOUT_NODES`, read it there rather than from any prose list
(hidden by default — a dev diagnostic; see [hud.md](hud.md)). The boost line
reads the live boost pressure as a percentage of full boost (`hud.gd`'s pure
`boost_text` off `maxf(EngineSim.boost, EngineSim.sc_boost)`, so a supercharger's belt
boost shares the gauge), or `Boost N/A` on a naturally-aspirated engine (no turbo and
no blower gain) — see [forced-induction.md](forced-induction.md). A **seed**
line below it shows the current world seed (`Config.data.track_seed`, via the pure
`seed_text`) so a generated stage can be identified and reproduced. It also shows a transparent overlay of
the chassis collision hull (a chamfered octagon — see
[car-physics.md](car-physics.md) → "Hitbox shape"). It's a `MeshInstance3D` with an
`ArrayMesh`, parented under the car's `CollisionShape3D` so it inherits the shape's exact
transform; the prism is rebuilt from the `ConvexPolygonShape3D` points whenever they
change while visible (cars swap the hull at runtime via `apply_car`).

While the overlay is shown the **car body is hidden** (`Car.set_body_hidden(true)` —
procedural chassis/cabin boxes and any glb model body), because the hull is drawn a
little smaller than the visible body and would otherwise be obscured by it. Dismissing
the overlay restores the body by re-running the normal per-spec visibility
(`_apply_model_visibility`). Wheels stay visible either way.

## Per-tire grip grid

**Source:** `hud.gd` → `_build_grip_grid` / `_update_grip_grid`, plus the pure
`grip_text` / `grip_color` / `corner_index` statics. Revealed by the **same H toggle**
as everything else above (`GripGrid`, a code-built `GridContainer`, stacked under the
seed label).

Four readouts laid out as the car's **plan view** — front axle on the top row, left
wheel in the left column — so a number maps onto a corner of the car without being read
off its label:

```
FL 62%   FR 118%
RL 41%   RR  38%
```

Each cell is how far up its grip curve that tire is — its combined slip over the slip
it peaks at (`Drivetrain.grip_fraction`, recorded per contact as `WheelContact.slip_use`
and published as `readouts[wheel].grip`). **100% = exactly on the limit**, and readings
**climb past 100%** while the tire slides; they are deliberately not clamped, because
that's the part worth seeing. Tinted neutral with grip in reserve, **gold** approaching
the limit, **red** at or past it. `--` means no reading: the wheel is off the ground (no
contact, or zero normal force), which is deliberately distinguished from `0%`.

**Why slip and not force.** The obvious metric — force generated over the `μN` limit —
**cannot exceed 100%**, because `_tire_force`'s force *is* `μN * _grip_curve(s)` and the
curve is capped at `1.0` at peak. Worse, past peak the curve *falls* toward the sliding
plateau (`sliding_grip_ratio`), so a force-based reading comes back **down** as the tire
lets go: "70%" would mean either "30% of the grip still in reserve" or "already sliding,
grip has collapsed to 70%" — opposite situations behind one number. Slip rises
monotonically through the limit, so it separates them.

The slip is the combined magnitude in `_tire_force`'s **scaled** slip space, with the
longitudinal component weighted by `traction_ellipse_ratio`. That's what lets one number
cover combined braking-and-cornering: the traction budget is an **ellipse**, not a
circle, and the weighting puts both axes on the same scale. The divisor is the contact's
own `slip_peak`, which is surface-dependent (gravel peaks at a larger slip angle than
tarmac), so the same reading means the same thing on any surface.

**This readout is now load-bearing, not just diagnostic.** The same per-wheel slip state
drives grip-servo steering (`Drivetrain.front_axle_state()` →
[car-physics.md](car-physics.md) → Steering), and the choice of a **slip** basis over a force
basis is what makes that servo stable. If you change `grip_fraction`, you change how the car
steers — see `tests/headless/test_grip_servo_steering.gd`.

Unlike the other H-gated readouts, this one does **not** keep
refreshing while hidden — `Drivetrain.readouts` is only populated while
`publish_readouts` is on, which the car ties to the force-arrow overlay's visibility
(the same H toggle), so there is nothing to read when it's down.

## PerfLog autoload (per-second log lines + per-script timing)

**Source:** `scripts/perf_log.gd`, registered as the `PerfLog` autoload. Gated on
`OS.is_debug_build()`, so release builds don't log. Once per second it
prints to stdout (and therefore the Godot log at
`user://logs/godot.log`):

- `[perf] fps=… process=… physics=… draw_calls=… mem=…` — the headline
  `Performance` monitors, so a play session leaves a CPU/GPU cost trail that can
  be analyzed after the fact.
- `[perf-scripts] ms/frame: engine_audio=0.956 car=0.189 …` — average
  main-thread cost per rendered frame of each instrumented script, sorted
  descending, summed across all instances of the script (e.g. every AI car).

The per-script numbers come from a timing wrapper pattern: each per-frame
script keeps its real body in `_timed_process` / `_timed_physics_process`, and
the public `_process` / `_physics_process` callback times that call and reports
it via `PerfLog.track(&"<script name>", usec)`. When adding a NEW script with a
per-frame callback, follow the same pattern so it shows up in the table (and
note tests may call the public callback directly — keep its signature).

`PerfLog` also exposes a **benchmark capture window** (`begin_capture()` /
`end_capture(frame_count)`) that `track()` feeds regardless of
`OS.is_debug_build()`, so the benchmark's report can carry a per-script CPU
breakdown from the representative *release* web build. See [benchmark.md](benchmark.md) → "Feedback loop".

## Standalone dev scenes

These scenes exist purely as dev rigs. None is the project's main scene and nothing in
the game links to them — **run them directly from the editor** (F6 / Run Current Scene),
or with `Godot res://<scene>.tscn`. Being editor-only, they sit outside the "every menu is
keyboard + gamepad navigable" rule in `CLAUDE.md`.

| Scene | Script | What it's for |
|-------|--------|---------------|
| `log_pile_lab.tscn` | `log_pile_lab.gd` | Previews procedural roadside timber piles from `LogPile.build` (`log_pile.gd`) — reseed, cycle style (stack / tapered / loose), tweak rows/width/length/radius/sections, and copy the printed call into the game.|


## Tests

`tests/headless/test_debug_arrows.gd` — verifies the force-arrow overlay updates
from the force readouts. `tests/headless/test_hud.gd` — the grip grid's 2x2 layout, H
gate, corner mapping and cell formatting; `tests/headless/test_drivetrain.gd` —
`grip_fraction` against the friction ellipse (and its zero-load guard).

## Rust version

**H** toggles `Game::debug_overlay` (handled in `app/src/shell.rs`): force arrows, the collision hull and ground tile borders with a see-through fill over the drawn ground (white near 24 m tiles, orange mid and magenta far chunks) (`game/src/debug_draw.rs`, drawn by `render/src/debug.rs`), the car body hidden, and the dev readouts with the per-tyre grip grid (`Shell::paint_debug`). In photo mode H still hides the legend.

## Saved game state (look-only)

Reproduces one frame (`crates/app/src/state.rs`): car, wheels, camera, spectators (including fallen), felled trees, parked cars, weather, brake lamp, cargo and tick. Ground and scenery are rebuilt from the level. Nothing keeps simulating; tyre marks, smoke and the HUD are not saved, and the fitted profile is not saved (only the car id).

- Save: F9 in the game. Native writes `snapshots/<time>/state.json`; web posts it to the dev server (`tools/bench_collector.py`), which keeps it in `build/rust-web/state.json`. `--game-shot` also writes `state-<tick>.json` beside each PNG.
- Draw natively: `viewer --state=path/state.json [--out=dir] [--size=WxH]` writes `state.png`. A state holds six numbers per wheel (hub x y z, steer, spin, lean = camber); older files with five load with lean 0.
- **Wheel close-ups** (`--game-shot=0` plus one of these; `--car-setup=web/game/data/car_setup.json`, and a GPU: in a container without one install `mesa-vulkan-drivers` and set `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`, `XDG_RUNTIME_DIR` to a private dir): `--wheel-rig="<travel mm from ride height list>;<rack degree list>"` overwrites the front-left wheel's suspension length and steering (nothing is ticked) and writes `rig-c<mm>-s<deg>-{front,side,quarter}.png`; add `--rig-geometry=key=value,...` to try geometry numbers (any `geometry::AXLE_KEYS` name, both axles) without touching a car. `--wheel-scene=rest|dive|corner|slide|air|landing|flipped` drives the real physics into a situation and writes `scene-<name>-<label>-{front,side,quarter}.png`, printing a `STAT` line per shot (travel of all four wheels, rack angle, camber, trail, rack torque). The driving scenes start from the recorded run (`WHEEL_REPLAY_TICK`), the others settle in the yard (`WHEEL_SETTLE` ticks).
- Draw on web: `http://localhost:8080/?state=state.json` (any URL the server serves works).

## Controller inspector

`viewer --pads[=seconds]` lists connected controllers and their raw axes/buttons; see [wheel-input.md](wheel-input.md).
