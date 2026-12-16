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

#[test]
fn a_shipped_save_keeps_the_key_of_the_save_it_was_cut_from() {
    let full = json!({"size": 5000, "roads": [[1, 2]], "heightWebp": "AAAA", "treesBin": "BBBB"});
    let mut shipped = full.clone();
    shipped.as_object_mut().unwrap().remove("heightWebp");
    shipped.as_object_mut().unwrap().remove("treesBin");
    shipped["neutralKey"] = json!(key(&full));
    assert_eq!(level::key::level_key(&serde_json::to_vec(&shipped).unwrap()).unwrap(), key(&full));
}

#[test]
fn a_save_without_a_stamp_keys_itself() {
    let base = json!({"size": 5000, "roads": [[1, 2]]});
    assert_eq!(level::key::level_key(&serde_json::to_vec(&base).unwrap()).unwrap(), key(&base));
}

#[test]
fn the_stamp_does_not_move_the_key() {
    let base = json!({"size": 5000, "roads": [[1, 2]]});
    let mut stamped = base.clone();
    stamped["neutralKey"] = json!("anything");
    assert_eq!(key(&base), key(&stamped));
}
