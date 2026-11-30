//! The ground AO map against Godot's `LevelAO` stamped with the same boxes and trees (`tools/parity/ao.gd` -> build/parity/ao.json).

use level::{Ao, Footprint};
use serde_json::Value;

fn f(v: &Value) -> f32 {
    f32::from_bits(u32::from_str_radix(v.as_str().unwrap(), 16).unwrap())
}

fn floats(v: &Value) -> Vec<f32> {
    v.as_array().unwrap().iter().map(f).collect()
}

fn bytes(v: &Value) -> Vec<u8> {
    v.as_array().unwrap().iter().map(|b| b.as_u64().unwrap() as u8).collect()
}

#[test]
fn ao_maps_match_godot() {
    let Some(path) = parity::reference("ao.json") else { return };
    let j: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut ao = Ao::new(j["size"].as_f64().unwrap(), j["n"].as_u64().unwrap() as usize);
    ao.stamp_trees(&floats(&j["trees"]), 0.3);
    for b in j["boxes"].as_array().unwrap() {
        let b = floats(b);
        ao.stamp_box(&Footprint::building(b[0], b[1], b[2], b[3], b[4]), 3.0, 0.5);
    }
    let s = &j["shop"];
    let b = floats(&s["box"]);
    let shop = Footprint::shop(f(&s["x"]), f(&s["z"]), f(&s["yaw"]), [b[0], b[1], b[2], b[3], b[4]]);
    for (got, want) in [(shop.centre.to_vec(), floats(&s["centre"])), (shop.axis.to_vec(), floats(&s["axis"])), (shop.half.to_vec(), floats(&s["half"]))] {
        for (g, w) in got.iter().zip(&want) {
            assert!((g - w).abs() < 1e-5, "shop footprint {got:?} vs {want:?}");
        }
    }
    ao.stamp_box(&shop, 1.5, 0.45);
    let (g, t) = (bytes(&j["ground"]), bytes(&j["tree_bytes"]));
    let off = |a: &[u8], b: &[u8]| a.iter().zip(b).filter(|(x, y)| x.abs_diff(**y) > 1).count();
    assert_eq!(off(ao.ground(), &g), 0, "ground map differs from Godot by more than 1");
    assert_eq!(off(ao.trees(), &t), 0, "tree map differs from Godot");
}
