//! `car.gd _record_contacts`: the last step's body contacts of one body, in the shape the car-step trace stores them.
use crate::world::GodotWorld;
use serde_json::{json, Value};

/// Each manifold point as `{collider, shape, local_pos, normal, impulse}`, like Godot's `get_contact_*`. The normal points from the other body toward `id`; the impulse is Jolt's `EstimateCollisionResponse` for that point, as Godot's contact listener stores it.
pub fn last_contacts(gw: &GodotWorld, id: u32) -> Value {
    let list: Vec<Value> = gw
        .world
        .contact_points()
        .into_iter()
        .filter_map(|p| {
            let (other, sub, sign, pos) = if p.a == id {
                (p.b, p.sub_b, -1.0, p.point_a)
            } else if p.b == id {
                (p.a, p.sub_a, 1.0, p.point_b)
            } else {
                return None;
            };
            Some(json!({
                "collider": gw.name_of(other),
                "shape": sub,
                "local_pos": pos,
                "normal": p.normal.map(|v| v * sign),
                "impulse": p.impulse_on_b.map(|v| v * sign),
            }))
        })
        .collect();
    Value::Array(list)
}
