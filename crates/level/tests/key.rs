use serde_json::json;

fn key(save: &serde_json::Value) -> String {
    level::key::neutral_key(&serde_json::to_vec(save).unwrap()).unwrap()
}

#[test]
fn unbaked_fields_leave_the_key_alone() {
    let base = json!({"size": 5000, "roads": [[1, 2]]});
    let mut with_fences = base.clone();
    with_fences["fences"] = json!([{"kind": "fence", "pts": [[0, 0], [1, 1]]}]);
    assert_eq!(key(&base), key(&with_fences));
}

#[test]
fn a_baked_field_moves_the_key() {
    let base = json!({"size": 5000, "roads": [[1, 2]]});
    let mut moved = base.clone();
    moved["roads"] = json!([[1, 3]]);
    assert_ne!(key(&base), key(&moved));
}

#[test]
fn a_save_that_is_not_json_has_no_key() {
    assert!(level::key::neutral_key(b"not json").is_err());
}
