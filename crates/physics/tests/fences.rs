//! The level's fences and hedges as colliders: they stand exactly where the drawn ones do.

use physics::static_world::Fences;
use physics::boxes_built_on_this_thread;
use physics::world::GameWorld;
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
fn a_fence_on_a_slope_is_solid_at_the_height_its_netting_is_drawn() {
    let line = json!({"kind": "fence", "pts": [[-20.0, 10.0], [20.0, 14.0]]});
    let slope = |x: f64, z: f64| x * 0.3 - z * 0.2;
    let solid = Fences::new(std::slice::from_ref(&line), &slope, &|_, _| (100.0, ROAD_HALF_M));
    let boxes: Vec<_> = (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))).flat_map(|key| solid.chunk(key).to_vec()).collect();
    let meshes = props::fences(&[(false, points(&line))], &|x, z| slope(x as f64, z as f64) as f32, &|_, _| true, 500.0);
    let spans: Vec<_> = meshes.iter().filter(|m| m.surface == Surface::Net).flat_map(|m| m.vertices.chunks(12)).collect();
    assert_eq!(spans.len(), boxes.len());
    for span in spans {
        let mean = |k: usize| span.iter().map(|v| v.pos[k]).sum::<f32>() / span.len() as f32;
        let b = boxes.iter().min_by(|a, b| (a.center[0] - mean(0)).abs().total_cmp(&(b.center[0] - mean(0)).abs())).unwrap();
        let (low, high) = span[..6].iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v.pos[1]), h.max(v.pos[1])));
        assert!((b.center[1] - (low + high) / 2.0).abs() < 0.1, "solid at {} but netting from {low} to {high}", b.center[1]);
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

#[test]
fn fences_are_solid_round_every_spot_asked_for_and_dropped_far_from_all_of_them() {
    let line = json!({"kind": "fence", "pts": [[-20.0, 10.0], [20.0, 10.0]]});
    let mut f = Fences::new(&[line], &|_, _| 0.0, &|_, _| (100.0, ROAD_HALF_M));
    let mut gw = GameWorld::new();
    let mut solid = |spots: &[[f32; 2]]| {
        f.update(&mut gw, spots);
        gw.world.step(1.0 / 60.0);
        gw.world.cast_ray([1.0, 0.5, 5.0], [1.0, 0.5, 15.0], 1, None).is_some()
    };
    assert!(solid(&[[5000.0, 0.0], [0.0, 0.0]]));
    assert!(!solid(&[[5000.0, 0.0]]));
}

#[test]
fn driving_past_fences_builds_no_shapes_because_loading_built_them_all() {
    let fences: Vec<_> = (0..8).map(|i| json!({"kind": "fence", "pts": [[i as f32 * 250.0 + 20.0, 10.0], [i as f32 * 250.0 + 220.0, 10.0]]})).collect();
    let mut f = Fences::new(&fences, &|_, _| 0.0, &|_, _| (100.0, ROAD_HALF_M));
    let mut gw = GameWorld::new();
    let loaded = boxes_built_on_this_thread();
    assert!(loaded > 0, "precondition: loading built the fences");
    let mut solid = 0;
    for x in (0..2000).step_by(10) {
        let x = x as f32;
        f.update(&mut gw, &[[x, 0.0]]);
        gw.world.step(1.0 / 60.0);
        solid += usize::from(gw.world.cast_ray([x, 0.5, 5.0], [x, 0.5, 15.0], 1, None).is_some());
    }
    assert!(solid > 100, "precondition: the fences driven past are solid ({solid})");
    assert_eq!(boxes_built_on_this_thread(), loaded);
}
