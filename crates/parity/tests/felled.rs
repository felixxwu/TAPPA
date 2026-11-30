//! Which trees the car fells, and on which tick, against the recorded Hafren drive (`world.fallen_trees` in the car-step golden).

use parity::carrun::CarRun;

#[test]
fn trees_fall_on_the_ticks_godot_felled_them() {
    let Some(mut run) = CarRun::load() else { return };
    let n = run.rows.len() - 1;
    let mut felled_seen = 0;
    for i in 0..n {
        run.restore(i);
        run.pre_fell(i);
        let input = run.input(i);
        run.car.felled_trees.clear();
        run.tick(&input);
        let before = run.fallen_at(i);
        let mut want: Vec<u32> = run.fallen_at(i + 1).into_iter().filter(|t| !before.contains(t)).collect();
        let mut got = run.car.felled_trees.clone();
        want.sort_unstable();
        got.sort_unstable();
        felled_seen += want.len();
        assert_eq!(got, want, "tick {i}: trees felled");
    }
    assert!(felled_seen > 0, "the recorded drive fells at least one tree");
}
