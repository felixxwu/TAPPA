# Configuration (`config::Config`)

Every gameplay and look tunable is a `key = value` line in `config/game.toml`. The authored
tables (cars, engines, parts, weather, firing orders) are JSON in
`config/catalogue/*.json`. Both are compiled into the binary, so changing a value means
editing the file and rebuilding.

- **Crate:** `crates/config` (`Config`, `Value`, `Catalogue`, `CarSetup`).
- **Tests:** `crates/config/tests/config.rs` (writing a field by name, unknown fields,
  `apply_car` on a synthetic car, the `Tunables` derive), `crates/config/tests/float_noise.rs`
  (no shipped value written as f32 noise like `0.699999988079071`).

## Reading and writing

- `Config::defaults()` parses `config::GAME_TOML` (`include_str!` of `config/game.toml`)
  with the small TOML-subset reader in `crates/config/src/toml.rs` (`key = value` lines,
  `#` comments, plain values, lists and inline tables). The keys keep their file order.
- Read with `c.f64("mass")`, `c.i64(..)`, `c.bool(..)` (these panic on a missing or
  wrongly typed key, so a typo fails loudly) or `c.get(..)` for an `Option<&Value>`.
- Write with `c.set(name, Value)` or `c.set_num(name, x)` (keeps an integer field an
  integer). Writing a key the file does not declare returns `UnknownField` and trips a
  debug assertion: every tunable must exist in `game.toml`.
- `c.to_json()` hands the whole config to the crates that take JSON:
  `engine_sim::drivetrain::DrivetrainConfig::from_json`, `engine_config_from_json`,
  `physics::car::Tuning::from_json`. They read with `engine_sim::config::num`, which panics naming a
  missing key; never fall back to a default there (`crates/physics/tests/required_settings.rs`).
- `#[derive(Tunables)]` (`crates/config_derive`) gives a struct `get`/`set` of its fields
  by name through `Value`.

## The three configs on `Game`

`Game` (`crates/game/src/lib.rs`) holds three `Config`s:

- `authored`: the file's values, never changed. Fitting reads it for values an engine or
  part may not author (`Catalogue::apply_engine`'s turbo fields, `max_hp_mult`), and the
  save layer reads its `level_car_id` as the default car.
- `config`: the game-wide base. It carries live state too: `level_car_id` (the driven
  car), `weather`, and the snow drag and depth (`Game::set_snow`).
- `fitted`: `config` with the driven car, its engine, parts and tuning applied, built by
  `fitting::field` and installed by `fitting::apply` (or by `Game::load`). The engine
  audio reads it.

Fitting always starts again from `config`, so nothing compounds between fittings.

## Catalogue and cars

`Catalogue::authored()` loads `config/catalogue/*.json` (`sounds.json`: the one-shot sounds, [sfx.md](sfx.md)). `Catalogue::apply_car`
(`crates/config/src/car.rs`) writes a car's mass, drag, wheels, tyres, downforce, brakes,
suspension and geometry (`GEOMETRY_KEYS`, per axle) onto a config, and `apply_engine` the
engine's torque curve, firing order (from `tables.json` `firing`), gear ratios, forced
induction and audio fields. It returns a `CarSetup`: the config plus the physics body
(`body`: mass, centre of mass, the chamfered hull from `hull_points`) and four wheels
(`wheels`). See [engine-and-transmission.md](engine-and-transmission.md) and
[engine-audio.md](engine-audio.md).

Values derived in `wheels`, per axle:

- spring rate `suspension_stiffness × 2 × axle weight share` (from `weight_front`; the
  `× 2` keeps the two axles' mean at the base rate);
- travel: `suspension_travel_front`/`_rear`, or `suspension_travel` when that is 0, plus
  `hidden_bump_travel`;
- damping: compression `√rate`, rebound `1.5 × √rate`.

## Where the values are

`config/game.toml` is the reference for every key and its value, grouped under `#`
headings with notes on units and meaning. Feature pages name the keys they use; this page
does not copy values, which would go stale.
