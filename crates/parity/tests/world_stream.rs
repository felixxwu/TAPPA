//! The seeded `world` RNG stream (`RngStreams.make("world")`, what `WorldSession` seeds a new world from) is deterministic and matches Godot's draws.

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
fn the_world_stream_matches_godot() {
    let Some(path) = parity::reference("variant_hash.jsonl") else { return };
    let mut checked = 0;
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let c: serde_json::Value = serde_json::from_str(line).unwrap();
        if c["op"] != "stream" || c["name"] != "world" {
            continue;
        }
        let mut g = make_stream(c["seed"].as_str().unwrap().parse().unwrap(), "world", c["id"].as_i64().unwrap());
        let got: Vec<String> = (0..4).map(|_| format!("{:08x}", g.randi())).collect();
        let want: Vec<String> = c["out"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
        assert_eq!(got, want, "{line}");
        checked += 1;
    }
    assert!(checked > 0 || !parity::required(), "variant_hash.jsonl has no `world` stream cases; regenerate it with tools/parity/variant_hash.gd");
}
