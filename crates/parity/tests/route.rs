//! The sat-nav route (Roads.route_ids, is_junction) and the turn arrow's helpers against Godot (tools/parity/route.gd) on the real Hafren roads.

use assets::bake::LevelBake;
use game::hud::route_arrow::{ahead, next_junction, nearest_point, SHOW_M, EXIT_M};
use game::world_systems::deliveries::{graph, is_junction, route_ids};
use level::Bake;
use serde_json::Value;

fn pt(v: &Value) -> [f32; 2] {
    [(v[0].as_f64().unwrap() / 10.0) as f32, (v[1].as_f64().unwrap() / 10.0) as f32]
}

#[test]
fn routes_match_godot() {
    let Some(path) = parity::reference("route.json") else { return };
    let bake_file = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/levels/hafren_5km.bake.bin");
    if !bake_file.is_file() {
        assert!(!parity::required(), "{} is missing; run tools/fetch_bakes.sh", bake_file.display());
        return;
    }
    let bake = Bake::new(LevelBake::load(&std::fs::read(bake_file).unwrap()).unwrap());
    let roads = &bake.roads;
    let adj = graph(roads);
    let j: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let cases = j["cases"].as_array().unwrap();
    let mut with_junction = 0;
    for (n, c) in cases.iter().enumerate() {
        let (from, to, p) = (pt(&c["from"]), pt(&c["to"]), pt(&c["p"]));
        let ids = route_ids(roads, &adj, from, to);
        let want: Vec<usize> = c["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
        assert_eq!(ids, want, "case {n}: route ids");
        let junction: Vec<bool> = ids.iter().map(|&i| is_junction(&adj, i)).collect();
        let want_j: Vec<bool> = c["junction"].as_array().unwrap().iter().map(|v| v.as_i64() == Some(1)).collect();
        assert_eq!(junction, want_j, "case {n}: junction flags");
        let pts: Vec<[f32; 2]> = ids.iter().map(|&i| [roads.sx[i], roads.sz[i]]).collect();
        let at = nearest_point(&pts, p);
        assert_eq!(at.map(|i| i as i64).unwrap_or(-1), c["at"].as_i64().unwrap(), "case {n}: nearest point");
        let nj = next_junction(&pts, &junction, at, SHOW_M);
        assert_eq!(nj.map(|i| i as i64).unwrap_or(-1), c["next"].as_i64().unwrap(), "case {n}: next junction");
        if let Some(k) = nj {
            with_junction += 1;
            assert_eq!(ahead(&pts, k, EXIT_M) as i64, c["ahead"].as_i64().unwrap(), "case {n}: exit point");
        }
    }
    assert!(cases.len() > 100 && with_junction > 5, "too few cases exercised the arrow: {} cases, {with_junction} with a junction", cases.len());
}
