# Tire marks (gravel ruts + tarmac skids)

**Source:** `crates/render/src/emitters.rs` (`Marks`, `Ribbon`), `crates/render/src/effects.rs`
(`Effects::build_marks`, `EffectsPass`), `crates/app/src/viewer/effects.rs` (`game_effect_inputs`,
`run_game_effects`).

**Tests:** `crates/render/src/effects.rs` (`driving_on_gravel_lays_marks_and_dust_but_standing_still_does_not`),
`crates/render/src/emitters.rs` (`a_clean_wheel_on_the_grassy_edge_of_a_tarmac_road_leaves_no_gravel_rut`),
`crates/render/tests/renderer.rs` (`a_tyre_mark_stays_darker_than_the_ground_in_the_headlight_beam`).

`Marks` lays tyre marks behind the player's car's wheels while it drives on the road, one `Ribbon` per
wheel. The mark depends on the surface under each wheel:

- **Gravel**: a **rut**, laid whenever moving, whose opacity tracks the tyre **force** (newtons).
- **Tarmac**: a **skid**, laid only near the limit, whose opacity tracks **grip usage** across a narrow
  high band; a cleanly rolling wheel on tarmac leaves nothing.

Both marks are pure black; only their opacity differs (see *Colour*). Ground off the road never marks.
Opponents and ghosts leave no marks.

## Opacity: how hard the tyre is working

Every ribbon point carries its own alpha, so a mark deepens through a corner.

| | Signal | Range | Why |
|---|---|---|---|
| **Gravel** | tyre force (`Drivetrain::wheel_force_n`) | linear, 0 → `tire_mark_gravel_full_force_n` | A rut is shear work, not closeness to the limit: a heavy car tracking straight still scuffs a line, a light car at the limit in a slow corner barely disturbs the surface. |
| **Tarmac** | grip usage (`Drivetrain::wheel_grip_usage`) | `tire_mark_tarmac_grip_min` → `_max` | Paved road takes no mark from normal driving, however heavy the car. A skid is the tyre giving up, which is what usage measures (1.0 = on the limit). |

- A strength at or below `tire_mark_min_alpha` lays nothing and breaks the ribbon. That is what keeps a
  normally driven tarmac road clean.
- Because the gate is grip usage, not wheelspin, an undriven wheel at the limit marks too (a locked
  front under braking, the outside front in a hard corner).
- The colour's own alpha multiplies the strength: it is the surface's ceiling, how dark a fully worked
  tyre can ever get there. `tire_mark_alpha_enabled` off lays every mark at the ceiling (no fade); the
  set of points laid is the same either way, since the min-alpha cut uses the raw strength.

## Surface

`game_effect_inputs` reads each wheel's surface mix from `Game::surface` (`surface_at`). A wheel marks
only where the road weight is above `MARK_ROAD_MIN`; tarmac or gravel is
whichever makes up more of the road under it (`WheelIn::on_tarmac`), so the grassy edge of a tarmac road
still counts as tarmac.

## Width and direction

A point is the tyre's contact centre, spread half the mark's width either side (`Ribbon::lay`).

- **The spread is perpendicular to travel, never to the car's heading** (`Ribbon::across`): this
  wheel's own travel since its last point, else the car's velocity, else the car's right axis. Spread
  along the heading, the two edges run along the ribbon in a slide or spin and the mark collapses to a
  sliver exactly when it should mark most.
- **The width is the tyre's width**: `wheel_width_front` for steering wheels, `wheel_width_rear` for the
  rest, so a staggered car leaves wider rear marks. `tire_mark_width_m` is the fallback when a width is 0.
  The effects take them from the fitted car's config (`viewer/effects.rs` `run_game_effects`).
- **Height** is the contact patch, `wheel.pos.y - wheel.radius + tire_mark_ground_offset_m`, not the ground
  height, which can sit under the road surface the car rides on.

## Per-tick logic (`Marks::tick`)

- Nothing when `tire_marks_enabled` is off.
- **Speed gate:** below `tire_mark_min_speed_mps` every ribbon is cut.
- **Per wheel:** out of contact, off the road or under the strength floor cuts the ribbon (a fresh strip
  starts later, no line across the gap). Otherwise, once the wheel has moved at least
  `tire_mark_segment_step_m` since its last point, a new point is laid.
- **Cap:** each ribbon keeps `tire_mark_max_segments` points (oldest dropped), so the trail is
  `tire_mark_max_segments × tire_mark_segment_step_m` long behind each wheel. A mark's opacity is set
  once when laid; trails don't fade with age.
- `run_game_effects` ticks the effects on the game's ticks and rebuilds them (`Effects::new`, so all
  ribbons start empty) on a car swap or a gap of more than 8 ticks.

## Drawing and colour

`Effects::build_marks` turns each connected pair of points into a quad in the effects' blended vertex
list. All blended effects (marks, dust, smoke, flames, weather) go out in one draw
(`EffectsPass`, premultiplied alpha, no depth write), or two while a ghost car is in view, where marks are
always in the first, so they show through the ghost. Marks add no draw calls. With depth write off,
crossing ribbons (four trails through a hairpin, a trail over itself in a spin) don't fight in the
depth buffer. In the P overlay they are part of the "fx blended" row.

Both colours, `tire_mark_color` (gravel) and `tire_mark_tarmac_color` (tarmac), are black; the alpha is
the ceiling, and gravel's is the lower one (a rut is displaced surface, a skid is deposited rubber).
Black at partial opacity darkens whatever ground is under it, so the mark follows night, fog, snow and
every region with no per-weather plumbing, where a grey mark would read as paint on top of the world.
`fs_blend` in `effects.wgsl` gives pure black no headlight light, unlike smoke and weather; with it, marks
would glow brighter than the road in the beam.

## Configuration

`config/game.toml`, read by `render::emitters::Params::from_config`: `tire_marks_enabled`,
`tire_mark_color`, `tire_mark_tarmac_color`, `tire_mark_width_m`, `tire_mark_min_speed_mps`,
`tire_mark_segment_step_m`, `tire_mark_max_segments`, `tire_mark_ground_offset_m`,
`tire_mark_alpha_enabled`, `tire_mark_gravel_full_force_n`, `tire_mark_tarmac_grip_min` /
`tire_mark_tarmac_grip_max`, `tire_mark_min_alpha`.
