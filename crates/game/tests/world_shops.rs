use game::world::shop_body;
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
fn a_shop_with_a_short_box_is_an_error_not_a_panic() {
    let head = json!({"kind": "shop", "x": 100.0, "z": 50.0, "yaw": 0.0, "box": [-5.0, 5.0]});
    assert!(shop_body(&head, &flat).is_err());
}
