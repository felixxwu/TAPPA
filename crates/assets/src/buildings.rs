//! The level's `.buildings.bin`: the merged building, shop and start-line mesh the bake writes.

use crate::container::u32_at;
use crate::bytes::f32s;
use serde_json::Value;

pub struct Building {
    pub head: Value,
    pub p: Vec<f32>,
    pub n: Vec<f32>,
    pub uv: Vec<f32>,
    pub c: Vec<f32>,
}

pub fn parse_bin(bytes: &[u8]) -> Result<Vec<Building>, String> {
    let head_end = 4 + u32_at(bytes, 0)? as usize;
    let list: Value = serde_json::from_slice(bytes.get(4..head_end).ok_or("header runs past the end")?)
        .map_err(|e| format!("bad building bake: {e}"))?;
    let floats = f32s(&bytes[head_end..]);
    let mut at = 0;
    let mut out = Vec::new();
    for b in list.as_array().ok_or("building bake isn't a list")? {
        let np = b["np"].as_f64().ok_or("building has no np")? as usize;
        if np % 3 != 0 {
            return Err(format!("building np {np} isn't a whole number of vertices"));
        }
        let nuv = np / 3 * 2;
        let part = |from: usize, to: usize| floats.get(at + from..at + to).map(<[f32]>::to_vec).ok_or("floats end early");
        out.push(Building { head: b.clone(), p: part(0, np)?, n: part(np, np * 2)?, uv: part(np * 2, np * 2 + nuv)?, c: part(np * 2 + nuv, np * 3 + nuv)? });
        at += np * 3 + nuv;
    }
    if head_end + at * 4 != bytes.len() {
        return Err("building bake has bytes after its last entry".into());
    }
    Ok(out)
}

pub struct Foot {
    pub x: f64,
    pub z: f64,
    pub rot: f64,
    pub l: f64,
    pub w: f64,
    pub h: f64,
}

pub fn footprints(head: &Value) -> Vec<Foot> {
    let f = |h: &Value, k: &str| h[k].as_f64().unwrap_or(0.0);
    match head["kind"].as_str().unwrap_or("") {
        "shop" | "start_line" | "plot" | "spectator" => vec![],
        "farm" => head["parts"].as_array().into_iter().flatten().map(|p| Foot { x: f(p, "x"), z: f(p, "z"), rot: f(p, "rot"), l: f(p, "L"), w: f(p, "W"), h: f(p, "h") }).collect(),
        _ => vec![Foot { x: f(head, "x"), z: f(head, "z"), rot: f(head, "rot"), l: f(head, "L"), w: f(head, "W"), h: 0.0 }],
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_farmstead_has_a_footprint_per_part_and_a_shop_has_none() {
        let farm = serde_json::json!({"kind": "farm", "x": 0, "z": 0, "parts": [{"x": 1, "z": 2, "rot": 0.5, "L": 10, "W": 7, "h": 6}, {"x": 20, "z": 2, "rot": 0, "L": 4, "W": 4, "h": 3}]});
        let feet = footprints(&farm);
        assert_eq!((feet.len(), feet[0].l, feet[1].h), (2, 10.0, 3.0));
        assert!(footprints(&serde_json::json!({"kind": "shop"})).is_empty());
        assert!(footprints(&serde_json::json!({"kind": "spectator"})).is_empty());
        assert_eq!(footprints(&serde_json::json!({"x": 3, "z": 4, "rot": 1, "L": 8, "W": 6}))[0].x, 3.0);
    }

    #[test]
    fn splits_each_entry_into_p_n_uv_c() {
        let head = br#"[{"np":3},{"np":3}]"#;
        let mut bytes = (head.len() as u32).to_le_bytes().to_vec();
        bytes.extend(head);
        for i in 0..2 * (3 * 3 + 2) {
            bytes.extend((i as f32).to_le_bytes());
        }
        let list = parse_bin(&bytes).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].p, [0.0, 1.0, 2.0]);
        assert_eq!(list[0].uv, [6.0, 7.0]);
        assert_eq!(list[1].p, [11.0, 12.0, 13.0]);
        assert_eq!(list[1].c, [19.0, 20.0, 21.0]);
    }

    #[test]
    fn rejects_an_entry_whose_position_count_is_not_whole_vertices() {
        let head = br#"[{"np":4}]"#;
        let mut bytes = (head.len() as u32).to_le_bytes().to_vec();
        bytes.extend(head);
        assert!(parse_bin(&bytes).is_err());
    }
}
