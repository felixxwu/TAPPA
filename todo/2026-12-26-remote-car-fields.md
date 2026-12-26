# Nothing about another player's car gets forgotten

**Status:** 2026-12-26. Done. Watching nitrous now widens the camera's view. The camera shake stays off while spectating (`Game::spectate_tick` sets it to zero), and the HUD light stays blank because the bottle's level isn't sent.

**Depends on:** nothing.

## 1. Why

What a player's car does goes out in a `Pose` (`crates/game/src/world_systems/run/lobby.rs`) and is read in several places. When a field is added, or a place leaves one out, nothing complains: the other car just looks or sounds wrong. Found one by one: `e254516`, `e25ab3b`, `5ff6951`, `6e3e67f`, `a82757b`, `1405ea1`.

One is probably still there. `Game::watched_car` (`run/game/spectate.rs`) sets `nitrous_delivering: false`, although `Pose::nitrous` is sent (`own_pose` in `crates/app/src/multiplayer.rs`) and drives the flames. So watching a player use nitrous should show no camera widening or shake and no HUD light. This was found by reading the code and hasn't been checked in the game.

## 2. The change

1. Write a failing test in `crates/game/tests/spectate.rs`: a watched player on nitrous shows it in `shown_car().body.nitrous_delivering`. Then use `pose.nitrous`.
2. `watched_car` unpacks the pose with every field named and no `..`, as `Car::stop_driving` (`crates/physics/src/car.rs`) does. Fields it doesn't need are written `field: _`. A new `Pose` field then doesn't compile until someone decides.
3. Do the same in the two other readers: the sound (`EngineMix::frame`, `remote_frame` and `lobby_tyres` in `crates/app/src/link.rs`) and the drawing (`player_fx` and `ghost_lamps` in `crates/app/src/viewer/cars.rs`).
4. `ShownCar` fields a pose can't fill stay `None`. Give each a line in the test, so it is a choice and not an oversight: `boost`, `nitrous` (the bottle's level), `abs`, `damage`.

This catches a forgotten field. It doesn't catch a field used wrongly, such as a wheel rolling the wrong way (`e25ab3b`); that still needs a test.

## 3. Also check

`own_pose` builds the `Pose` with every field named, so a new field can't be forgotten there. Keep it that way: no `..Default::default()`.

## 4. Docs

`features/multiplayer.md` (spectating) and `features/code-notes/game.md` (`run/game/spectate.rs`).
