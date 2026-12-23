//! The seeded RNG streams (`make_stream`, `hash01`) repeat for the same seed and name and differ otherwise, and draw the numbers Godot drew.

use gdcompat::hash::{hash, Value};
use gdcompat::streams::{hash01, make_stream};
use gdcompat::Rng;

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
        let h = hash01(i, i * 7, 1234, 3);
        assert!((0.0..1.0).contains(&h));
        assert_eq!(h, hash01(i, i * 7, 1234, 3));
    }
}

#[test]
fn a_seed_draws_the_numbers_godot_draws() {
    let mut r = Rng::new(1);
    assert_eq!([(); 6].map(|_| r.randi()), [1811587497, 683407368, 2033395789, 2375931748, 2873319489, 2189615729]);
    r.seed(1);
    assert_eq!([(); 4].map(|_| r.randf().to_bits()), [0x3EA8_BBF8, 0x3E8D_9DD7, 0x3F02_82E2, 0x3F3D_F522]);
    r.seed(1);
    assert_eq!([(); 8].map(|_| r.randi_range(-3, 4)), [-2, -3, 2, 1, -2, -2, 2, -2]);
}

#[test]
fn a_wide_integer_range_skips_the_draws_that_would_bias_it() {
    let mut r = Rng::new(1);
    let drawn = [(); 6].map(|_| r.randi_range(-1_500_000_000, 1_499_999_999));
    assert_eq!(drawn, [311587497, 533395789, 875931748, 1373319489, 689615729, -1108058075]);
}

#[test]
fn values_hash_as_godot_hashes_them() {
    assert_eq!(hash(&Value::Int(1)), 357654460);
    assert_eq!(hash(&Value::Int(-7)), 2605947647);
    assert_eq!(hash(&Value::Float(1.5)), 3990958085);
    assert_eq!(hash(&Value::Str("ab")), 5863208);
    assert_eq!(hash(&Value::Array(vec![Value::Int(1), Value::Str("ab"), Value::Float(1.5)])), 2168373802);
    assert_eq!(hash01(3, -4, 1234, 73), 77254.0 / 1000003.0);
}
