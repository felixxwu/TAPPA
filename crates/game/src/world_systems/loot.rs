//! The pure part of `LootRules` and `EngineSwap`: part ids, the on/off slots and the engine-swap mass maths.

use serde_json::{json, Value};

fn id(item: &Value) -> &str {
    item.get("id").and_then(Value::as_str).unwrap_or("")
}

pub fn item_key(item: &Value) -> String {
    let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
    if kind == "part" {
        format!("part:{}:{}", id(item), item.get("level").and_then(Value::as_i64).unwrap_or(0))
    } else {
        format!("{kind}:{}", id(item))
    }
}

pub fn is_engine(item: &Value) -> bool {
    id(item).starts_with("engine_swap:")
}

pub fn is_drivetrain(item: &Value) -> bool {
    id(item).starts_with("drivetrain:")
}

pub fn is_tire(item: &Value) -> bool {
    id(item).starts_with("tire:")
}

pub fn is_upgrade(item: &Value) -> bool {
    item.get("kind").and_then(Value::as_str) == Some("part") && !is_tire(item) && !is_engine(item) && !is_drivetrain(item)
}

pub fn is_on(part: &Value) -> bool {
    part.get("on").and_then(Value::as_bool).unwrap_or(true)
}

/// `parts` with the one at `index` switched; switching on a part with a slot switches off the other part in that slot. `boost_slot` names a boost's slot ("" for none).
pub fn toggled(parts: &[Value], index: usize, boost_slot: &dyn Fn(&str) -> String) -> Vec<Value> {
    let slot = |p: &Value| {
        if is_drivetrain(p) {
            "drivetrain".to_string()
        } else if is_tire(p) {
            "tire".to_string()
        } else {
            boost_slot(id(p))
        }
    };
    let mut out = parts.to_vec();
    let on = !is_on(&out[index]);
    out[index]["on"] = json!(on);
    let mine = slot(&out[index]);
    if on && !mine.is_empty() {
        for i in (0..out.len()).filter(|&i| i != index) {
            if slot(&out[i]) == mine {
                out[i]["on"] = json!(false);
            }
        }
    }
    out
}

pub fn on_stock_tires(parts: &[Value]) -> Vec<Value> {
    let mut out = parts.to_vec();
    for p in out.iter_mut().filter(|p| is_tire(p)) {
        p["on"] = json!(false);
    }
    out
}

pub fn recompute_mass(m_total: f64, m_stock_engine: f64, m_new_engine: f64) -> f64 {
    m_total - m_stock_engine + m_new_engine
}

/// The front-axle weight share after the engine (a point mass `engine_pos` of its weight on the front axle) is swapped.
pub fn recompute_weight_front(m_total: f64, wf: f64, m_stock_engine: f64, m_new_engine: f64, engine_pos: f64) -> f64 {
    let new_total = recompute_mass(m_total, m_stock_engine, m_new_engine);
    if new_total <= 0.0 {
        return wf;
    }
    (wf * m_total - m_stock_engine * engine_pos + m_new_engine * engine_pos) / new_total
}
