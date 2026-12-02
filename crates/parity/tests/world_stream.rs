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
