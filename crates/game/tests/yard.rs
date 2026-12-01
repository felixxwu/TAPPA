use assets::buildings::Building;
use game::yard::{park_stock, yard_layout, CarSize, YardCar};
use serde_json::json;
use std::collections::BTreeMap;

fn size(w: f32, l: f32) -> CarSize {
    CarSize { lo: [-w / 2.0, 0.1, -l / 2.0], hi: [w / 2.0, 1.5, l / 2.0] }
}

fn shop(index: usize, yaw: f64) -> Building {
    let head = json!({"kind": "shop", "shop": index, "x": 100.0, "z": 50.0, "yaw": yaw, "box": [-5.0, 5.0, -3.0, 3.0, 4.0]});
    Building { head, p: vec![], n: vec![], uv: vec![], c: vec![] }
}

fn level(stock: &[&str]) -> serde_json::Value {
    json!({"shops": [{"stock": stock.iter().map(|c| json!({"car": c, "price": 1})).chain([json!({"part": "turbo", "price": 1})]).collect::<Vec<_>>()}]})
}

#[test]
fn cars_stand_in_rows_of_four_in_front_of_the_building_without_overlapping() {
    let sizes = vec![[2.0, 4.0]; 6];
    let spots = yard_layout(&sizes, Some([-5.0, 5.0, -3.0, 3.0, 4.0]));
    assert_eq!(spots.len(), 6);
    assert!(spots.iter().all(|s| s[1] > 3.0), "all in front (+z) of the building");
    assert_eq!(spots[0][1], spots[3][1], "a row shares its depth");
    assert!(spots[4][1] > spots[0][1] + 4.0, "the next row is behind the first");
    let mean = spots[..4].iter().map(|s| s[0]).sum::<f32>() / 4.0;
    assert!(mean.abs() < 1e-4, "a row is centred on the building");
    for w in spots[..4].windows(2) {
        assert!(w[1][0] - w[0][0] >= 2.0, "neighbours do not overlap");
    }
}

#[test]
fn a_missing_box_still_gives_a_row() {
    assert_eq!(yard_layout(&[[2.0, 4.0]], None).len(), 1);
    assert!(yard_layout(&[], None).is_empty());
}

#[test]
fn stock_is_parked_per_shop_skipping_parts_and_cars_with_no_size() {
    let sizes: BTreeMap<String, CarSize> = [("a".to_string(), size(2.0, 4.0)), ("b".to_string(), size(2.0, 4.5))].into();
    let cars = park_stock(&level(&["a", "ghost", "b"]), &[shop(0, 0.0)], &sizes, &|_, _| 7.0);
    assert_eq!(cars.iter().map(|c| c.car.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    for c in &cars {
        assert!((c.to_world([0.0, size(2.0, 4.0).lo[1], 0.0])[1] - 7.0).abs() < 1e-4, "wheels on the ground");
        assert_eq!(c.shop, 0);
    }
}

#[test]
fn a_turned_shop_turns_its_yard_and_the_cars_still_face_the_road() {
    let sizes: BTreeMap<String, CarSize> = [("a".to_string(), size(2.0, 4.0))].into();
    let straight = &park_stock(&level(&["a"]), &[shop(0, 0.0)], &sizes, &|_, _| 0.0)[0];
    let turned = &park_stock(&level(&["a"]), &[shop(0, 1.0)], &sizes, &|_, _| 0.0)[0];
    let d = |c: &YardCar| ((c.pos[0] - 100.0).powi(2) + (c.pos[2] - 50.0).powi(2)).sqrt();
    assert!((d(straight) - d(turned)).abs() < 1e-3, "turning keeps the distance from the shop");
    let nose = |c: &YardCar| {
        let (a, b) = (c.to_world([0.0, 0.0, 0.0]), c.to_world([0.0, 0.0, -1.0]));
        [b[0] - a[0], b[2] - a[2]]
    };
    let out = |c: &YardCar| [c.pos[0] - 100.0, c.pos[2] - 50.0];
    for c in [straight, turned] {
        let (n, o) = (nose(c), out(c));
        assert!(n[0] * o[0] + n[1] * o[1] > 0.0, "the nose points away from the shop");
    }
}

#[test]
fn the_solid_box_covers_the_visible_bounds() {
    let sizes: BTreeMap<String, CarSize> = [("a".to_string(), size(2.0, 4.0))].into();
    let car = &park_stock(&level(&["a"]), &[shop(0, 0.4)], &sizes, &|_, _| 0.0)[0];
    let b = &car.body().boxes[0];
    assert!((b.half[0] - 1.0).abs() < 1e-5 && (b.half[2] - 2.0).abs() < 1e-5);
    assert!((b.center[1] - (0.8 + car.pos[1])).abs() < 1e-4, "centred on the car's own height");
}
