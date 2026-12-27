use game::cover::{build_tile, Cover};
use serde_json::json;

const GRID: i64 = 64;

fn kinds() -> serde_json::Value {
    json!({"1": [[{"shape": "blades"}, 3.0], [{"shape": "bush", "bushRadius": 0.7}, 1.0]]})
}

fn tile(t: [i64; 2]) -> Vec<game::cover::Layer> {
    build_tile(GRID, &vec![1u8; (GRID * GRID) as usize], &kinds(), t, &|_, _| 2.0)
}

fn stream(c: &mut Cover, at: [f64; 2], far: f64) {
    c.stream(at, far, GRID, tile);
}

#[test]
fn the_tiles_around_the_car_build_at_once_with_tufts_on_the_ground() {
    let mut c = Cover::default();
    stream(&mut c, [0.0, 0.0], 60.0);
    assert!(c.tiles.len() >= 9);
    let layers = &c.tiles[&[0, 0]];
    assert!(layers.iter().any(|l| !l.far && !l.data.is_empty()));
    assert!(layers.iter().any(|l| l.far), "bush layers also carry the far set");
    for l in layers {
        assert_eq!(l.data.len() % 12, 0);
        assert!(l.data.chunks(12).all(|t| t[7] == 2.0 && (0.0..32.0).contains(&t[3]) && (0.0..32.0).contains(&t[11])));
    }
}

#[test]
fn outer_tiles_come_a_few_per_tick_and_far_ones_are_dropped() {
    let mut c = Cover::default();
    stream(&mut c, [0.0, 0.0], 400.0);
    let first = c.tiles.len();
    stream(&mut c, [0.0, 0.0], 400.0);
    assert!(c.tiles.len() > first && c.tiles.len() <= first + 2);
    stream(&mut c, [0.0, 0.0], 400.0);
    let full = c.tiles.len();
    stream(&mut c, [0.0, 0.0], 10.0);
    assert!(c.tiles.len() < full);
}

#[test]
fn tiles_are_asked_for_once_and_one_left_behind_while_building_is_not_kept() {
    let mut c = Cover::default();
    let asked = c.request([0.0, 0.0], 60.0, GRID);
    assert!(asked.len() >= 9 && c.tiles.is_empty());
    assert!(c.request([0.0, 0.0], 60.0, GRID).iter().all(|t| !asked.contains(t)));
    c.attach(asked[0], tile(asked[0]));
    assert_eq!(c.tiles.keys().copied().collect::<Vec<_>>(), [asked[0]]);
    c.request([5000.0, 0.0], 60.0, GRID);
    c.attach(asked[1], tile(asked[1]));
    assert!(c.tiles.is_empty());
}
