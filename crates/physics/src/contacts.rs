//! `car.gd _record_contacts`: the last step's body contacts of one body, in the shape the replay goldens store them.
use crate::world::GodotWorld;
use serde_json::{json, Value};

/// Each contact as `{collider, shape, local_pos, normal, impulse}`. The normal points from the other body toward `id`; the shim reports no impulses, so they are zero.
pub fn last_contacts(gw: &GodotWorld, id: u32) -> Value {
    let list: Vec<Value> = gw
        .world
        .contacts()
        .into_iter()
        .filter_map(|c| {
            let (other, sub, sign) = if c.a == id {
                (c.b, c.sub_b, -1.0)
            } else if c.b == id {
                (c.a, c.sub_a, 1.0)
            } else {
                return None;
            };
            let n = c.normal.map(|v| v * sign);
            Some(json!({
                "collider": gw.name_of(other),
                "shape": sub,
                "local_pos": c.point,
                "normal": n,
                "impulse": [0.0, 0.0, 0.0],
            }))
        })
        .collect();
    Value::Array(list)
}
