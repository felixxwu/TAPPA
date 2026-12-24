//! The level's fences and hedges as colliders: they stand exactly where the drawn ones do.

use physics::static_world::Fences;
use props::{clear_of_road, Surface};
use serde_json::json;
use std::collections::BTreeSet;

const ROAD_HALF_M: f32 = 2.5;

fn road_distance(x: f32, z: f32) -> f32 {
    (0.6 * x + 0.8 * z).abs()
}

fn lines(kind: &str) -> Vec<serde_json::Value> {
    (0..400)
        .map(|i| {
            let (s, c) = (i as f32 * 0.37).sin_cos();
            let at = |along: f32| [13.0 + i as f32 * 0.11 + c * along, 9.0 - i as f32 * 0.07 + s * along];
            json!({"kind": kind, "pts": [at(-41.3), at(-3.7), at(38.9)]})
        })
        .collect()
}

fn centimetres(a: f32, b: f32) -> i32 {
    ((a + b) * 50.0).round() as i32
}

fn solid(line: &serde_json::Value) -> BTreeSet<(i32, i32)> {
    let f = Fences::new(std::slice::from_ref(line), &|_, _| 0.0, &|x, z| (road_distance(x as f32, z as f32), ROAD_HALF_M));
    (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))).flat_map(|key| f.chunk(key).iter().map(|b| (centimetres(b.center[0], b.center[0]), centimetres(b.center[2], b.center[2]))).collect::<Vec<_>>()).collect()
}

fn points(line: &serde_json::Value) -> Vec<[f32; 2]> {
    serde_json::from_value(line["pts"].clone()).unwrap()
}

#[test]
fn a_fence_is_solid_exactly_where_its_netting_is_drawn() {
    for line in lines("fence") {
        let meshes = props::fences(&[(false, points(&line))], &|_, _| 0.0, &|x, z| clear_of_road(road_distance(x, z), ROAD_HALF_M), 500.0);
        let drawn: BTreeSet<_> = meshes
            .iter()
            .filter(|m| m.surface == Surface::Net)
            .flat_map(|m| m.vertices.chunks(12))
            .map(|span| (centimetres(span[0].pos[0], span[1].pos[0]), centimetres(span[0].pos[2], span[1].pos[2])))
            .collect();
        let solid = solid(&line);
        assert_eq!(solid.len(), drawn.len(), "{line}");
        assert!(solid.iter().all(|s| drawn.iter().any(|d| (s.0 - d.0).abs() <= 1 && (s.1 - d.1).abs() <= 1)), "{line}");
    }
}

#[test]
fn a_hedge_is_solid_on_both_sides_of_a_road_and_open_across_it() {
    for line in lines("hedge") {
        let solid = solid(&line);
        assert!(!solid.is_empty());
        assert!(solid.iter().all(|&(x, z)| clear_of_road(road_distance(x as f32 / 100.0, z as f32 / 100.0) + 0.02, ROAD_HALF_M)), "{line}");
    }
}
