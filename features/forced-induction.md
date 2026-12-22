# Forced Induction (Turbo & Supercharger)

**Sources:** `crates/engine_sim/src/engine.rs` (`Engine::step`, `Engine::step_turbo`,
`boost_reading` and the pure helpers `turbo_exhaust_drive`, `turbo_shaft_accel`,
`boost_fraction`, `boost_torque_factor`, `supercharger_boost_fraction`,
`supercharger_parasitic`), `crates/engine_sim/src/config.rs` (`EngineConfig`,
`has_supercharger_physics`, `has_forced_induction`), `crates/config/src/car.rs`
(`Catalogue::apply_engine`: stock wiring), `config/catalogue/parts.json` (the `turbo` /
`supercharger` rows in `boosts`), `crates/game/src/fitting.rs` (`apply_part`, `field`: fitting a
part), `crates/game/src/audio/engine_feed.rs` and `crates/synth/src/lib.rs` (whistle / BOV /
anti-lag / whine audio).

**Tests:** `crates/engine_sim/src/engine.rs` (`turbo_spools_with_throttle_and_bleeds_without_it`,
`a_trigger_eased_shut_blows_off_once_like_a_snapped_one`),
`crates/game/tests/fitting.rs` (`a_supercharger_adds_pull_to_every_car`,
`an_engine_level_adds_the_same_share_of_power_with_or_without_a_turbo`),
`crates/synth/src/lib.rs` (`blow_off_adds_sound_after_lift`),
`crates/game/tests/audio.rs` (`engine_cues_fire_once_and_the_bov_flag_is_consumed`).

Turbo and supercharger are both properties of the **engine**, not the car, the same as the
torque curve and gearbox (see [engine-and-transmission.md](engine-and-transmission.md)).
Either can arrive two ways: baked into a stock engine in `config/catalogue/engines.json`, or
fitted as a **part** (`parts.json` `boosts` rows `turbo` and `supercharger`; how parts are
bought and levelled: [rally-runs.md](rally-runs.md), [upgrade-catalogue.md](upgrade-catalogue.md)).
The two stack: a car can run turbo and supercharger together (a twincharger).

[Nitrous](nitrous.md) is a third, separate power layer (the `nitrous` row, `system:
"nitrous"`): a torque multiplier in the live sim only, so it never changes a car's quoted
power (`fitting::power_w` counts only turbo and supercharger).

## Config fields (`config/game.toml`, copied into `EngineConfig`)

| Field | Meaning |
|-------|---------|
| `turbo_enabled` | Whether the turbo sim runs at all. `false` skips the shaft maths: boost stays 0. |
| `turbo_inertia` | Rotational inertia (kg·m²) of the turbo shaft: the physical source of lag. Bigger spools slower. |
| `turbo_omega_ref` | Shaft speed (rad/s) at which boost saturates at 1.0. |
| `turbo_boost_gain` | Torque multiplier at full boost: `delivered = na_torque × (1 + boost^turbo_boost_response × turbo_boost_gain)`. 0 = no gain. |
| `turbo_parasitic_friction` | Constant extra crank friction (N·m) the turbo adds (backpressure). **Always on, not gated on boost or rpm**, so it is a large share of a small engine's torque: a big turbo on a small motor struggles low down, then comes alive up top. |
| `turbo_boost_response` | Shaping exponent on `boost` for the **torque path only** (gauge and audio read raw `boost`). `> 1` makes part-spool deliver disproportionately little, so lag is felt more. Endpoints are unchanged for any value. |
| `turbo_drive_gain` | Couples exhaust flow (∝ throttle × rpm) into shaft drive torque. |
| `turbo_drag_coef` | Bearing/aero drag on the shaft (∝ ω²): sets steady-state speed and the off-throttle bleed rate. |
| `turbo_antilag`, `turbo_antilag_drive` | Anti-lag switch and the residual exhaust drive it keeps off-throttle. |
| `supercharger_enabled` | Belt-driven supercharger flag: switches the whine audio layer on. |
| `supercharger_boost_gain` | Torque multiplier at full belt boost: `delivered = na_torque × (1 + sc_boost × gain)`. **0 = no physics** (`has_supercharger_physics`). |
| `supercharger_rpm_ref` | Engine rpm at which belt boost saturates at 1.0. Boost is **linear in rpm** with no shaft state: nothing to spool. |
| `supercharger_parasitic_coef` | Belt drag on the crank, N·m **per 1000 rpm**. It grows with revs, so the top end pays for the instant bottom-end response. |
| `engine_turbo_whistle_gain` / `engine_turbo_bov_gain` / `engine_turbo_antilag_bang_gain` / `engine_supercharger_whine_gain` | Independent mix levels for the four forced-induction sound layers. |
| `engine_turbo_whistle_freq_min` / `_freq_max` / `_q` / `engine_turbo_air_mix` | Spool-whistle character: band-pass sweep range (Hz), resonance (airy ↔ tonal), and broadband air-rush blend. |

`Catalogue::apply_engine` writes these per car from the engine row, zeroing every gain and
flag the row doesn't author (`turbo_inertia`, `turbo_omega_ref`, `supercharger_rpm_ref`
keep the base value; `turbo_drive_gain`, `turbo_drag_coef` fall back to the authored
default). Parts then add on top in `fitting::field`.

## The turbo shaft sim (`Engine::step_turbo`)

Called once per `Engine::step` substep, before crank torque is built:

- exhaust throttle = the throttle, or **0 while a shift is in progress** (`shift_timer > 0`:
  fuel is cut, so nothing spins the shaft);
- `turbo_exhaust_drive(rpm, throttle, drive_gain, antilag, antilag_drive)` =
  `drive_gain × throttle × rpm`, floored at `antilag_drive` when anti-lag is on;
- `turbo_shaft_accel(drive, ω, drag_coef, inertia)` = `(drive − drag_coef·ω²) / inertia`,
  integrated into `omega_turbo` (never below 0);
- `boost_fraction(ω, ω_ref)` = `clamp((ω/ω_ref)², 0, 1)`: compressor pressure rises with
  the square of shaft speed.

`Engine::step` multiplies the throttle torque by `boost_torque_factor(boost, gain, response)`
= `1 + boost^response × gain`.

**Lag, boost threshold, mid-range surge and off-throttle bleed-down all emerge** from this
one integrator; there is no separate lag constant. Lifting off drops the drive to (near)
zero and the shaft decays under drag alone. **A gear shift bleeds boost the same way a lift
does**, since the exhaust throttle is zero mid-shift; otherwise an automatic upshift would
keep spooling on a throttle that isn't burning anything. Anti-lag still holds boost through
a shift: its drive floor is independent of throttle.

`omega_turbo` and `boost` are reset in `Engine::reset` and by a killed engine
(`step_killed`), and stay 0 while `turbo_enabled` is false.

## Anti-lag

Modelled as a **drive floor** in `turbo_exhaust_drive`, so the shaft keeps spinning at
zero throttle. `antilag_active` is true while anti-lag is on, the driver has lifted
(`throttle ≤ 0.05`) and boost is above 0.05. It drives the anti-lag bang audio only: no
extra torque, fuel cost or wear.

## Blow-off valve (BOV)

`bov_event` is set when boost is above `BOV_BOOST_THRESHOLD` (0.3) and either the throttle
closes or a gear shift starts. Closing means falling to `BOV_CLOSED_THROTTLE` (0.05) after being
above `BOV_OPEN_THROTTLE` (0.1), however many ticks a trigger or pedal spends in between
(`bov_armed` remembers it was open). It stays set until the audio
feed takes it (`EngineFeed::frame`, `std::mem::take`), so a blow-off is never missed between
audio frames. No effect on the physics.

## Supercharger (belt drive)

- **Stock, on a catalogue engine**: the row's `supercharger_enabled` with no gain only
  turns the whine on; the power is already in its `peak_torque`. (No shipped engine has
  one today.)
- **As the `supercharger` part**: it stamps a non-zero `supercharger_boost_gain` plus
  `supercharger_rpm_ref` and `supercharger_parasitic_coef`, which turns on the belt sim.
  `fitting::field` scales the belt drag by engine size (`peak_torque /
  run_boost_supercharger_torque_ref`, capped at 1), so a small engine isn't crushed by it.

The belt sim is **stateless**. Each substep, gated on `has_supercharger_physics()`:
`sc_boost = supercharger_boost_fraction(rpm, rpm_ref)` (linear, saturating) and
`supercharger_parasitic(rpm, coef)` joins the friction sum beside `turbo_parasitic_friction`.
The torque line multiplies both factors:

`crank += throttle × peak_torque × global_torque_scale × torque_fraction(rpm) × boost_torque_factor(boost, …) × (1 + sc_boost × supercharger_boost_gain) × nitrous`

Against a turbo the blower's advantage is the *shape*: full boost the instant the revs are
there, no threshold and no bleed-down. The cost is drag proportional to rpm.

`Engine::boost_reading()` = `max(boost, sc_boost)` is the single 0..1 forced-induction
reading; the HUD dial and the H readout both use it together with `has_forced_induction()`
([hud.md](hud.md)). **The audio deliberately does not**: the feed passes the raw turbo
`boost`, because it drives the whistle and BOV, which only a turbo has.

## Fitting a part (`fitting::apply_part`)

A `boosts` row with `enable` names the flag it switches on, `levelled` the fields that grow
with the part's level (`× (1 + (level − 1) × run_part_level_step`), `set` the fields stamped
once (including the part's own audio gains, from `run_boost_*_gain`, so a part on an
ordinary engine is never silent), and `follows: "engine"` makes its level follow the engine
upgrade's. On an engine that already has that induction (a stock turbo), the part's gain
compounds with the stock one and the `set` fields are left alone. The engine upgrade's
torque step is corrected for the boost multiplier, so an engine level adds the same share
of power with or without a turbo.

## Audio (`crates/synth/src/lib.rs`, fed by `crates/game/src/audio/engine_feed.rs`)

Four independently gained layers on top of the cylinder voice; zero gain = silent:

- **Spool whistle**: white noise through a state-variable band-pass whose centre sweeps
  from `engine_turbo_whistle_freq_min` to `_max` with `turbo_spin` (`omega_turbo /
  turbo_omega_ref`), resonance `engine_turbo_whistle_q`, blended with broadband air by
  `engine_turbo_air_mix`. Amplitude tracks `boost`; only while `boost > 0`. Filter
  coefficients are computed once per buffer.
- **Blow-off burst**: a decaying noise burst on the `bov` rising edge, scaled by
  `engine_turbo_bov_gain` × boost at the lift, with a flutter
  (`engine_turbo_bov_flutter_amount` / `_hz`).
- **Anti-lag bang**: a short decaying burst retriggered every `ANTILAG_BANG_INTERVAL`
  while `antilag_active`, scaled by `engine_turbo_antilag_bang_gain`.
- **Supercharger whine**: a wavetable tone whose pitch tracks rpm
  (`SUPERCHARGER_BELT_HZ_PER_RPM`), always on while `supercharger_enabled`, scaled by
  `engine_supercharger_whine_gain`.

See [engine-audio.md](engine-audio.md) for the rest of the synth.

## Stock wiring

`porsche_30_flat6` and `audi_20t_i4` in `config/catalogue/engines.json` carry `turbo_enabled`
plus their own gain, inertia, shaft reference, parasitic friction and whistle / BOV gains, so a
stock car has a turbo without any part. `peak_torque` is the torque before boost.

## Related config

The fields above, plus `run_boost_turbo_*` / `run_boost_supercharger_*` (the parts' values)
and `run_part_level_step`. See [configuration.md](configuration.md),
[engine-and-transmission.md](engine-and-transmission.md), [engine-audio.md](engine-audio.md)
and [upgrade-catalogue.md](upgrade-catalogue.md).
