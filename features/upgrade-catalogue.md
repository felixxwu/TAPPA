# Parts and upgrades: how they reach the config (`fitting::field`)

**Source:** `config/catalogue/parts.json` (the rows), `crates/game/src/fitting.rs` (`field`, `apply_part`,
`apply`, `push`, and the row lookups `shop_items`, `shop_parts`, `systems`, `ticket_systems`, `with_steps`, `steps_on`, `part_label`, `max_level`, `follows`).

**Tests:** `crates/game/tests/fitting.rs` (synthetic `parts.json` rows: `parts_change_the_driven_car`,
`a_supercharger_adds_pull_to_every_car`, `an_engine_level_adds_the_same_share_of_power_with_or_without_a_turbo`,
`the_indestructible_upgrade_stops_all_damage`,
`the_gearbox_adds_a_gear_and_spaces_them_closer_towards_top_and_streamlining_keeps_the_gearing`,
`stock_systems_are_sold_in_the_garage_and_take_a_part_slot`,
`a_bought_system_enters_a_run_at_its_first_upgrade_and_can_be_levelled_further`).

This page is the mechanism: how a car's record turns into its live config. Which parts and upgrades
the player meets, and when, is in [rally-runs.md](rally-runs.md) (tickets, garage, free roam).

## The car record

The driven car is `Profile::owned` ([save-persistence.md](save-persistence.md)):
`{"model_id", "parts": [{"id", "level"}], "tuning": {…}}`. Every part and upgrade is
one entry in `parts` with a level (missing means 1). A system's stored level 1 is stock, and tickets store a fraction between levels (`fitting::with_steps`, `steps_on`); the screens count upgrades instead, so they show it as level 0. A run's ticket upgrades and the garage's bought parts
both end up there (`Game::run_record`); `fitting::record` builds a fresh one. A bought system in the
garage starts at its first upgrade step (level 2, one above stock), and tickets add on top up to its
full effect.

## `parts.json`

- **`boosts`**: one row per part or upgrade, looked up by `id`. Shown with `label` and `icon` on the upgrade page; the garage, part confirm and sandbox use `shop_label` when set, and only the part confirm shows the `blurb` (or `shop_blurb`) (`fitting::shop_label`); `sold: false` keeps a row out of the garage and, for a plain part, out of free roam (`fitting::off_sale`), while tickets still buy a system, and a car that already bought it has it taken off and refunded at today's price when the save loads (`Game::refund_off_sale_parts`);
  prices are worked out from PI gain (or from `price_pi` where a row sets it) and the car's stock PI ([rally-runs.md](rally-runs.md), Garage); `max` caps its level (default `run_level_max`).
  - A row with a **`system`** is a stock upgrade every car has and is also sold in
    the Garage at its first upgrade level, using a part slot like a bought part (`fitting::shop_items`
    returns every system plus `shop_parts`). `step` names the
    `config/game.toml` key for its per-level strength. `apply_part` knows each system:
    `power` (scales `peak_torque`), `grip` (both `wheel_friction_slip_*`), `brake` (`brake_torque`,
    and `brake_grip_mult` from level 2), `weight` (`mass`), `drag` (`drag_coefficient`),
    `downforce` (adds to both `downforce_*`), `gearbox` (quicker `shift_time`, one extra gear and new spacing via
    `close_ratios`, [rally-runs.md](rally-runs.md) "Gearing", gear whine, and the limited-slip diffs: `fitting::field` raises the stock diff locks to the `diff_lock_*` values of the car's drivetrain, [drivetrain-and-tires.md](drivetrain-and-tires.md)), `nitrous` (gain, and less heat per level, [nitrous.md](nitrous.md)) and
    `hp` (makes the car take no damage, `Fielded::invulnerable`).
  - A row without one is a bought part. `mass_kg` is added to the car; `enable` names the config
    flag it switches on (`turbo_enabled`, `supercharger_enabled`); `set` writes fields once when it
    switches that flag on; `levelled` writes fields that grow by `run_part_level_step` per level
    (`mass_saved` and `downforce` are special names: a mass share taken off and downforce added);
    `mult` multiplies fields. Every value is the NAME of a `config/game.toml` key, never a number,
    so all strengths are tuned in one place. `follows` names the system whose level the part takes
    (turbo with engine, and so on), so it isn't bought by itself.
  - **Speeding tickets** buy a system in small steps (`crates/game/src/world_systems/run/tickets.rs`, `Offer`). A row's
    `ticket_levels` is what its full effect is worth in levels above stock (default `max` - 1), `ticket_steps` sets the
    number of steps by hand for a system the pace model can't see, and `tickets` is the price of a part bought whole
    (also on a kit). `part_of` marks half of a garage part (`shifts` and `diff` of `gearbox`): only tickets buy the
    halves, and a car with the garage part already has both.
- **`category`** (on every `boosts` row and `swap`; **`kit_category`** for the kits): the group the part sits in on the garage and free-roam upgrade menus, in the order of `CATEGORIES` in `fitting.rs`, which also gives each group its icon (`fitting::groups`); a row without a known one goes in a last group, Other.
- **`kits`**: the drivetrain conversions, one per `mode` (0 RWD, 1 AWD, 2 FWD) with its `mass_kg`.
  In a record a kit is the part id `drivetrain:<mode>` (`kit_mode`); its mass counts against the
  stock layout's kit.

A part row names its config fields as data, and nothing checks them: an unknown field in `set` or
`levelled` is dropped without a word (`put` ignores the error), while an unknown key in `mult`, or
an unknown `step`/value key, panics when the part is fitted.

- **`swap`**: the engine swap's label, blurb and icon. It is one part to buy; the fitted id `swap:<donor car>` says which engine ([engine-swap.md](engine-swap.md)).

## The order (`fitting::field`)

`field(catalogue, authored, base, owned)` builds the fitted config from scratch every time, so effects
never stack across calls:

1. The car's catalogue baseline (`Catalogue::apply_car`, `crates/config/src/car.rs`).
2. The engine swap, if a `swap:<car>` part is fitted ([engine-swap.md](engine-swap.md)).
3. Every part in `parts`: kits set the drive mode, rows go through `apply_part` at their steps above level 1, whole or a fraction
   (a `follows` row at its system's level). A turbo or supercharger grows with engine levels, and
   `field` then takes base torque back so an engine level adds the same share of power with or
   without one, never dropping below stock.
4. Supercharger engine drag shrinks for engines under `run_boost_supercharger_torque_ref`; part mass
   is added.
5. Tuning: grip, brake and aero balance and `engine_detune` ([tuning.md](tuning.md)).
6. The drive mode (kit or stock) and the final drive for the car's top speed (`gear_for_top_speed`,
   which ignores Streamlining so the gearing stays the same).

Damage is not part of the config: `push` hands `max_hp` and `invulnerable` to the car's `Damage`
([damage.md](damage.md)).

`fitting::apply(game)` runs `field` on `game.profile.owned` and `push`es the result onto the live
car: `game.fitted`, the drivetrain config, a new `Engine` (keeping revs and gear), tuning, damage
config, drive mode and body mass (`Car::set_mass`, which also rescales the inertia).

Per CLAUDE.md, the tests author their own rows and never pin a shipped strength.
