//! The seeded `world` RNG stream (`RngStreams.make("world")`, what `WorldSession` seeds a new world from) is deterministic.

use gdcompat::streams::make_stream;

fn draws(seed: i64, id: i64) -> Vec<u32> {
    let mut g = make_stream(seed, "world", id);
    (0..8).map(|_| g.randi()).collect()
}

#[test]
fn the_world_stream_repeats_for_a_seed_and_differs_by_seed_and_name() {
    assert_eq!(draws(42, 0), draws(42, 0));
    assert_ne!(draws(42, 0), draws(43, 0));
    assert_ne!(draws(42, 0), draws(42, 1));
    let mut other = make_stream(42, "level", 0);
    assert_ne!(draws(42, 0), (0..8).map(|_| other.randi()).collect::<Vec<_>>());
}

#[test]
fn hash01_is_in_the_unit_interval_and_repeats() {
    for i in -50..50 {
        let h = gdcompat::streams::hash01(i, i * 7, 1234, 3);
        assert!((0.0..1.0).contains(&h));
        assert_eq!(h, gdcompat::streams::hash01(i, i * 7, 1234, 3));
    }
}
