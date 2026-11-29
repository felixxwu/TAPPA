use game::world_systems::{deliveries, loot, rallies, weather};
use serde_json::json;

fn known(id: &str) -> bool {
    ["a", "b", "c"].contains(&id)
}

#[test]
fn pool_drops_unknown_ids_and_empty_weights() {
    let pool = weather::parse_pool("a:2, x:1, b:0, c", &known);
    assert_eq!(pool, vec![("a".to_string(), 2.0), ("c".to_string(), 1.0)]);
}

#[test]
fn draw_is_deterministic_never_repeats_and_starts_at_first() {
    assert_eq!(weather::draw("a,b,c", &known, 7, 0, "b"), "b");
    let seq: Vec<String> = (0..40).map(|s| weather::draw("a,b,c", &known, 7, s, "a")).collect();
    assert_eq!(seq, (0..40).map(|s| weather::draw("a,b,c", &known, 7, s, "a")).collect::<Vec<_>>());
    assert!(seq.windows(2).all(|w| w[0] != w[1]));
    assert_eq!(weather::draw("", &known, 7, 3, "a"), weather::DEFAULT_ID);
}

#[test]
fn rain_turns_to_snow_only_in_the_snow_biome() {
    assert_eq!(weather::resolve("rain", 1.0), "snow");
    assert_eq!(weather::resolve("rain", 0.0), "rain");
    assert_eq!(weather::resolve("fog", 1.0), "fog");
}

#[test]
fn cargo_and_key_follow_the_level_or_a_stable_hash() {
    let t = json!({"name": "A"});
    let named = json!({"to": "B", "cargo": "logs"});
    assert_eq!(deliveries::cargo_of(&t, &named), "logs");
    let plain = json!({"to": "B"});
    assert_eq!(deliveries::cargo_of(&t, &plain), deliveries::cargo_of(&t, &plain));
    assert!(deliveries::key(&t, &plain).starts_with("A>B>"));
    let info = deliveries::info(&t, &json!({"to": "B", "kg": 50.0, "pay": 120.0}), 3.0, 500.0);
    assert_eq!((info["kg"].as_f64(), info["pay"].as_i64()), (Some(50.0), Some(120)));
}

#[test]
fn line_km_adds_segments() {
    assert!((deliveries::line_km(&[[0.0, 0.0], [300.0, 400.0], [300.0, 1400.0]]) - 1.5).abs() < 1e-9);
}

#[test]
fn toggling_a_part_turns_its_slot_mates_off() {
    let parts = vec![json!({"id": "t1", "kind": "part", "on": true}), json!({"id": "t2", "kind": "part", "on": false})];
    let slot = |_: &str| "boost".to_string();
    let out = loot::toggled(&parts, 1, &slot);
    assert!(loot::is_on(&out[1]));
    assert!(!loot::is_on(&out[0]));
    let back = loot::toggled(&out, 1, &slot);
    assert!(!loot::is_on(&back[1]));
}

#[test]
fn engine_swap_conserves_mass_and_balance() {
    assert_eq!(loot::recompute_mass(1000.0, 100.0, 100.0), 1000.0);
    assert_eq!(loot::recompute_weight_front(1000.0, 0.5, 100.0, 100.0, 0.8), 0.5);
    assert!(loot::recompute_weight_front(1000.0, 0.5, 100.0, 200.0, 0.8) > 0.5);
}

#[test]
fn crowd_groups_leave_the_start_control_and_turn_with_the_line() {
    let a = rallies::crowd_groups(0.0, 0.0, 0.0);
    assert!(!a.is_empty());
    let b = rallies::crowd_groups(10.0, 20.0, 0.0);
    assert_eq!(a.len(), b.len());
    assert!(a.iter().zip(&b).all(|(p, q)| (q.0 - p.0 - 10.0).abs() < 1e-9 && (q.1 - p.1 - 20.0).abs() < 1e-9));
}

#[test]
fn variant_pick_is_stable_and_from_the_seeds() {
    assert_eq!(rallies::variant_for("r", "start", &[]), None);
    let v = rallies::variant_for("r", "start", &[9, 3, 5]);
    assert!([3, 5, 9].contains(&v.unwrap()));
    assert_eq!(v, rallies::variant_for("r", "start", &[5, 9, 3]));
}
