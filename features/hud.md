# HUD

**Source:** `crates/game/src/hud/` (logic and quad painting: `dial.rs` `Dial`, `hud.rs` `Hud`,
`live.rs` `LiveHud`, `chrome.rs`, `banner.rs`, the minimap and sat nav files),
`crates/app/src/shell/hud_paint.rs` (`Shell::paint_hud`, `paint_debug`, `paint_menu_corner`: feeds the
game state in and paints it each frame).

**Tests:** `crates/game/tests/hud.rs` (dial scale and gauges, grip cells, damage rim / flash /
cooling warning, minimap redraws, route arrow, banner, off-road warning, distance left, yaw
readout), `crates/game/src/hud/live.rs` (`#[cfg(test)]`). `viewer --ui-shot=<name|all>`
(`crates/app/src/ui_shot.rs`, states in `benchmark/flows/hud_states.json`) renders the HUD in set states for
a visual check, with the game's own painting (`Hud::paint_flash`, `Hud::paint_dial`, `paint_top_stack`). A field
`HudState` doesn't know is an error, so a state can't ask for something the shot silently leaves out.

The drive screen's readouts, painted as quads over the 3D view. `paint_hud` runs while a game
is up and no photo mode or replay is showing; the dial, cooling text and touch controls are also
hidden while a menu is open, and the whole HUD yields to the full-screen map while it is open.

## Gauge cluster (`Dial`)

Every player-facing gauge lives on one rev-counter dial, `hud::dial::Dial`, placed in the
**bottom-right** corner (`dial::home_rect`), sized like the minimap: `min(screen w, h) ×
level_minimap_size_frac` (`Dial::paint` scales its drawn geometry by `size / SIZE`, and picks
the nearest whole font multiplier for the text so the pixel font stays crisp). When touch
controls are showing it lifts clear of
them together with the minimap, as one band, so the two always stay level
(`game::touch::bottom_band_lift`). `paint_hud` writes plain fields on it each frame; a
**negative** reading means "not shown".

| Reading | Drawn as | Source (`Game::own_car`) |
|---------|----------|--------------------|
| `rpm`, `scale_rpm`, `redline_rpm` | 270° scale, needle, red zone | `engine.rpm()`; `dial::scale_for(redline_rpm)` (the next whole thousand at least 1000 rpm past the redline); the engine config's `redline_rpm` |
| `gear_text` | big digit in the centre; at or past `redline_rpm` it turns red and pulses in alpha, otherwise ink | `hud::gear_text(engine.gear)`: `R`, `N` or the number |
| `speed_mph` | small `N MPH` under the gear; the number is right-aligned to a fixed edge so `mph` never moves | car velocity length × 2.237 |
| `hp`, `hp_color` | the segmented **rim**; segments go dark as HP drops | `Hud::update_health` → `Hud::update_damage`: `hp / max_hp`, hue-graded green → red via `gauge_color`, alpha-pulsed below `hud_low_hp_warn_frac`. `-1` when `hud_hp_enabled` is off |
| `temp`, `overheating` | the **face** glows red from the rim inward above half temperature; "X1000" becomes a blinking **HOT** while overheating | `Hud::update_temp`: `Damage::temp_fraction` / `is_overheating`. `-1` when the damage model has no `thermal` |
| `boost` | arc in the empty bottom quarter, labelled BOOST | `engine.boost_reading()` (the larger of turbo and supercharger, see [forced-induction.md](forced-induction.md)); `-1` unless `has_forced_induction()` |
| `abs` | small ABS icon (ringed dot between two brackets, the standard dashboard symbol) at the dial's lower right: amber while any wheel's ABS is releasing, dark otherwise; hidden when `abs_enabled` is off | `Drivetrain::abs_light()` (`None` without ABS) |

The HUD reads the car on screen only through `Game::shown_car`, never `game.car`
(`the_hud_reads_the_shown_car_never_the_players_own` in `crates/game/tests/spectate.rs`).
While spectating another player, rpm, redline (so the scale and red zone
too, `Hud::update_gauges`), gear, speed and HP come from that player's pose and boost / ABS light are hidden. The rim's colour and low-health pulse
follow the watched HP, and your own car's heat glow, **HOT** and cooling text are hidden
(`Hud::update_health`). The pace ghost target and the
watched player's target delta are drawn on that player's stage clock.

The boost colour is a fixed hue from the same `gauge_color` family as the health
grade (`BOOST_HUE`). Text is
Jersey 10 at `FONT_SIZE` (the gear at 3×) on whole pixels.

The text can't shrink with the dial, so on a small one (a 400 wide window, a split-screen pane) `Dial::labels` leaves out what would
cover something else. The speed, gear and ABS light always stay; then **HOT**, BOOST, the scale's numbers and X1000 are
added in that order, each only if it is clear of those before it.

`Hud::cooling_text` sits in a box, right-aligned just above the dial. Past the overheat threshold it
reads "OVERHEATING — EASE OFF" while the cooling works, as lower revs bring the temperature down, and "OVERHEATING — LOSING HEALTH"
once it is broken, as easing off no longer cools it enough. A broken radiator below the threshold reads "RADIATOR DAMAGED".

## Impact flash

HP an impact took since the previous frame bumps `Hud::impact_flash` (sized to the loss, capped at
`IMPACT_FLASH_MAX`), drawn as a red full-screen overlay that fades out each frame. HP that is lower for
another reason, such as changing to a weaker car, doesn't flash (`Damage::impact_loss_total` has to rise too).
The HUD is laid out inside the phone's safe area, so the flash and the full-screen map's backdrop are drawn
with `chrome::past_edges`, which also covers the strips beside a notch or home bar.

## Top of the screen and the minimap

On a screen taller than wide (`minimap::upright`) the top is one header row: a square minimap in the left corner
(`minimap::Shape::Square`), the gap or speed trap in a block beside it (`hud/header.rs` `paint_gap`, `paint_trap`), and the pause
button, with fullscreen under it, in the right corner. With the mirror on, the block goes under the mirror. Every other label, and the
stunt text, stacks below the header (`live::paint_top_labels`), and so does the banner (`minimap::clear_of`), wrapped if it is
wider than the screen. While touch controls show, the dial gives way to the gauge strip over the buttons (`hud/dash.rs`;
[mobile-controls.md](mobile-controls.md)): its top edge turns red with temperature, "MPH" becomes a blinking "HOT" when overheating,
and the cooling warning joins the top labels (`LiveHud::warning`). Without touch the dial is centred at the bottom.

The rest of this section describes a wide screen.

`LiveHud::paint_top` stacks everything centred at the top, one item per row (`top_items`, `paint_top_stack`),
starting below the rear-view mirror when it is on: the spectating label, that player's gap to the ghost
(`Game::spectate_delta`) and the wait; or your own gap, time penalty and lap ("Lap 1/3"), or on a speed trap stage the trap panel; then the off-road warning and reset
countdown (`chrome::off_road_text`), the lobby wreck notice (`Game::lobby_wreck_hud`, red, "Player N wrecked")
and the lobby wait. The gap comes first so it doesn't jump when a warning appears. A banner ("Wrong way")
moves down below the stack when the two would meet (look check `--ui-shot=hud_top_full`). While spectating, the own run's delta is hidden
(`Game::run_hud` returns `None`), and so is the own car's off-road countdown, which a wreck
hides too (`Game::off_road_hud`). The gap
(`hud/gap.rs` `paint`; look check `--ui-shot=hud_ahead` / `hud_behind`) is the seconds in a black box with a
bar out of each side, ticked every second: green checks to the right when ahead, red to the left when behind, full at `gap::FULL_S`,
over an "Ahead of the ghost" / "Behind the ghost" tag in the same colour. In a window too narrow for half-length bars beside
the number, the whole bar goes under it. With the rear-view mirror on, the gap is instead a box on the mirror's right edge,
as tall as the mirror, with the number over an "Ahead" / "Behind" tag and no bar (`gap::paint_beside`, chosen in
`live::paint_top_labels`; look check `--ui-shot=hud_mirror`), so it takes no height below the mirror. Where that box would reach the corner
buttons or the mirror is too short for it, the usual gap goes under the mirror. On a speed trap stage the trap panel takes the same edge while approaching a trap (`trap::paint_beside`, look check `--ui-shot=hud_trap_mirror`): the speed over the target on the first line (speed in red or green, target in gold), then the distance to the trap on the second, with no lap or timer. The box is the mirror's height. After the trap is passed the same box shows the speed passed at and the verdict ("+1 ticket", "n mph too slow", "Trap skipped"). The box is as wide as its widest line for this trap (the speed over target, the distance and every verdict), so passing it does not resize it. With the mirror on, the full trap panel never paints under the mirror: if the box cannot fit, the trap panel goes in the top stack below the mirror. The top labels count toward the P overlay's "top labels" row. With the mirror off, the full trap panel stays in the top stack. Boss stages are unchanged. A number or label wide enough to reach the corner buttons starts below them
(`chrome::below_corner_buttons`). The pause and fullscreen
buttons sit top-right (`chrome::paint_pause_button`, `fullscreen_button`).

The minimap (bottom-left) turns with the camera (`LiveHud::paint_minimap_image`) and only its
car arrow follows the car (`minimap::on_map`), so a drift swings the arrow. Your car (or the one you are spectating) is green and every opponent,
the ghost and lobby players alike, is red (`minimap_paint::PLAYER`, `OPPONENT`). Speed traps are dots: red ahead, green beaten, grey missed (`trap::map_color`). During a stage
the distance left is a light tag at the bottom middle of the minimap
(`chrome::paint_minimap_readout`, `distance_text`); stunt messages sit just above the
minimap (`chrome::paint_stunt`). `banner.rs` draws the "State sent" / "Photo saved" band.

Except during a run (`Game::can_open_map`), M / Select or the pause menu's Map row replaces the HUD with the full-screen map
(`LiveHud::paint_map`; [rust-game.md](rust-game.md)): the level picture at screen resolution
with margins, the car arrow, the teleport target ring on the nearest road point, a pointer
dot or centre crosshair, and the menus' top and bottom bars (`chrome::paint_map_frame`) with a tip, the fullscreen button and `< Back`. A press on
a bar never teleports (`chrome::on_map_bars`). Look check: `--ui-shot=map`. The game pauses and touch
controls are hidden while it is up.

Both maps are painted by `hud/minimap_paint.rs` in the menus' look: near-black ground, trees as green dots
(`Picture::dotted_disc`, big enough (`DOT`) and far enough apart (`DOT_PITCH`) that turning and tilting the picture draws no bands and hides none; `pixel_centre` keeps them on the same ground at every redraw), pale dirt roads, grey tarmac and gold building outlines. The minimap has a thin light ring.
During a stage every road that is not part of it is a faint dark grey (`CLOSED_ROAD`), so only the stage's own road
keeps its colour (`during_a_stage_only_the_stages_own_road_keeps_its_colour`); free roam and the full-screen map show
every road.

## Money (menus only)

While a menu is open, `paint_menu_corner` draws the money (`chrome::paint_money`; not on the upgrade page), the run
level and, in a lobby, the room code and player count as boxes left of the fullscreen button, centred in the menu's top bar
(`chrome::menu_corner`).

## H debug readouts

**H** cycles `Game::debug_overlay`; in either on stage, `paint_debug` lists speed (km/h), gear, rpm,
`hud::boost_text` (`Boost NN%` or `Boost N/A`) and `hud::seed_text` (the world seed, to
reproduce a run) top-left, then a **2×2** set of per-tyre curves (`chrome::paint_tyre_curves`;
label `grip_text` plus slip angle, `grip_color`: gold from `GRIP_WARN_FRAC`, red at the limit,
`--` for a wheel off the ground), then each corner's
toe and damper wear; `chrome::paint_yaw` adds the yaw readout. See
[debug-tools.md](debug-tools.md).

## Layout

The **top-right corner is the pause button's** (see [menus.md](menus.md)). The dial sits
bottom-right; on touch screens it shares that corner with the gas pedal of
[mobile-controls.md](mobile-controls.md).

## Related config

`hud_hp_enabled`, `hud_low_hp_warn_frac`, `off_road_warning_after_s`,
`off_road_reset_timeout_s`. See [configuration.md](configuration.md) and [damage.md](damage.md).

## Numbers on screen

Every number the player reads that can reach four digits goes through `crates/ui/src/number.rs`: `grouped` ("12,500"),
`signed` ("+1,200", for change lines and gains) and `money` ("£950", "£1.12K", "£240K", "-£1.19M": at most three digits, cut toward zero so it never shows more than there is; balances stay exact). Money (purse, prices, pay, coins, stunts,
results count-up), the upgrade change lines (hp, kg, downforce), the car picker's cards and the upgrade page's figures
(hp, kg), engine-swap torque, the debug rpm and the cloud profile's minutes all use it.
Don't write `format!("£{n}")` or `{n:+}` for a player-facing number.

## Speed trap panel

`hud/trap.rs` (`TrapPanel`, from `Game::trap_hud`) takes the ghost gap's place on a speed trap stage ([rally-runs.md](rally-runs.md)). With the mirror on, `trap::paint_beside` draws it as a rail on the mirror's right edge (speed over target, then the distance or the verdict, digits in fixed-width slots, box as wide as its widest line); if the rail doesn't fit it falls back to the top stack below the mirror. The full panel: the next trap's limit in large figures, green when you are fast enough and red when not, the distance to it, a bar of your speed against it, "Trap n of 10" and a box per trap (filled beaten, hatched missed). After a trap it shows the speed you passed at and "+1 ticket", "n mph too slow" or "Trap skipped" for `run_trap_result_s`. A beaten trap also whites out the screen (`Hud::camera_flash`, from `Game::trap_flash`). Look check: `--ui-shot=hud_trap`, `hud_trap_beaten`, `hud_trap_missed`, and the mirror versions `hud_trap_mirror`, `hud_trap_mirror_beaten`, `hud_trap_mirror_missed`.

## Stage start

Once the ready screen has slid away, the driving screen slides in from its edges (`hud/arrival.rs` `Arrival`, held by `Shell::arrivals`):
minimap, dial and touch controls from the bottom, corner buttons and top labels from the top. Each group starts when it first has something to
show, so the mirror comes in after the camera's flight and the gap when the countdown ends. The mirror is drawn by the renderer, which
gets its offset as `render::mirror::Config::away`. The countdown number and the damage flash don't move. Unpausing doesn't replay it.
Tests: `the_driving_screen_waits_off_its_edges_for_the_ready_screen_then_slides_in` (`crates/app/src/shell.rs`), `hud/arrival.rs`,
`crates/render/tests/renderer.rs`.
