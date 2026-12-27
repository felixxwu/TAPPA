use assets::buildings::Building;
use game::world::{building_footprints, shop_body};
use serde_json::json;

fn flat(_: f64, _: f64) -> f64 {
    0.0
}

#[test]
fn a_shop_with_a_five_value_box_becomes_one_solid() {
    let head = json!({"kind": "shop", "x": 100.0, "z": 50.0, "yaw": 0.0, "box": [-5.0, 5.0, -3.0, 3.0, 4.0]});
    assert_eq!(shop_body(&head, &flat).unwrap().boxes.len(), 1);
}

#[test]
fn a_shop_with_listed_solids_is_those_and_a_bad_row_is_an_error() {
    let mut head = json!({"kind": "shop", "x": 100.0, "z": 50.0, "yaw": 0.0, "box": [-5.0, 5.0, -3.0, 3.0, 4.0]});
    head["solids"] = json!([[-1.0, 0.0, 8.0, 6.0, 0.0, 4.0, 0.0], [4.9, 2.9, 0.1, 0.1, 0.0, 2.0, 0.0]]);
    let boxes = shop_body(&head, &flat).unwrap().boxes;
    assert_eq!((boxes.len(), boxes[0].center, boxes[0].half), (2, [99.0, 2.0, 50.0], [4.0, 2.0, 3.0]));
    head["solids"] = json!([[1.0, 2.0]]);
    assert!(shop_body(&head, &flat).is_err());
}

#[test]
fn a_shop_with_a_short_box_is_an_error_not_a_panic() {
    let head = json!({"kind": "shop", "x": 100.0, "z": 50.0, "yaw": 0.0, "box": [-5.0, 5.0]});
    assert!(shop_body(&head, &flat).is_err());
}

#[test]
fn the_map_and_ground_shade_get_every_building_farm_part_and_shop_where_it_is_solid() {
    let baked = |head| Building { head, p: vec![], n: vec![], uv: vec![], c: vec![] };
    let shop = json!({"kind": "shop", "x": 100.0, "z": 50.0, "yaw": 0.7, "box": [-5.0, 9.0, -3.0, 4.0, 4.0]});
    let feet = building_footprints(&[
        baked(json!({"x": 1.0, "z": 2.0, "rot": 0.5, "L": 10.0, "W": 6.0})),
        baked(json!({"kind": "farm", "parts": [{"x": 20.0, "z": 3.0, "rot": 0.0, "L": 8.0, "W": 4.0}, {"x": 40.0, "z": 5.0, "rot": 1.0, "L": 4.0, "W": 4.0}]})),
        baked(json!({"kind": "spectator", "box": [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]})),
        baked(json!({"kind": "plot", "x": 7.0, "z": 7.0})),
        baked(json!({"kind": "shop", "x": 0.0, "z": 0.0, "box": [1.0]})),
        baked(shop.clone()),
    ]);
    let solid = &shop_body(&shop, &flat).unwrap().boxes[0];
    assert_eq!(feet.iter().map(|f| f.half_length_width).collect::<Vec<_>>(), [[5.0, 3.0], [4.0, 2.0], [2.0, 2.0], [7.0, 3.5]]);
    assert_eq!([feet[1].centre, feet[2].centre], [[20.0, 3.0], [40.0, 5.0]]);
    let c = feet[3].centre;
    assert!((c[0] - solid.center[0]).hypot(c[1] - solid.center[2]) < 0.01, "{c:?} is not the shop's solid box");
}
