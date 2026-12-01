use game::cover::Cover;
use serde_json::json;

const GRID: i64 = 64;

fn kinds() -> serde_json::Value {
    json!({"1": [[{"shape": "blades"}, 3.0], [{"shape": "bush", "bushRadius": 0.7}, 1.0]]})
}

fn stream(c: &mut Cover, at: [f64; 2], far: f64) {
    c.stream(at, far, GRID, &vec![1u8; (GRID * GRID) as usize], &kinds(), &|_, _| 2.0);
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
    let rev = c.rev();
    stream(&mut c, [0.0, 0.0], 400.0);
    assert_ne!(c.rev(), rev);
    c.stream([0.0, 0.0], 400.0, GRID, &vec![1u8; (GRID * GRID) as usize], &kinds(), &|_, _| 0.0);
    let (full, settled) = (c.tiles.len(), c.rev());
    stream(&mut c, [0.0, 0.0], 10.0);
    assert!(c.tiles.len() < full && c.rev() != settled);
}

#[test]
fn no_cover_data_builds_nothing() {
    let mut c = Cover::default();
    c.stream([0.0, 0.0], 100.0, GRID, &[], &kinds(), &|_, _| 0.0);
    assert!(c.tiles.is_empty());
}
