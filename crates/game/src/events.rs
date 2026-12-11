//! The game-state event list a replay records, so two runs of the same recording can be compared exactly.

use serde_json::{Map, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct GameEvent {
    pub tick: i64,
    pub kind: String,
    pub data: Map<String, Value>,
}

impl GameEvent {
    pub fn new(tick: i64, kind: &str, data: Value) -> GameEvent {
        let data = match data {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        GameEvent { tick, kind: kind.into(), data }
    }

    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("tick".into(), self.tick.into());
        m.insert("kind".into(), self.kind.clone().into());
        m.extend(self.data.clone());
        Value::Object(m)
    }
}

pub fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.as_f64() == y.as_f64(),
        (Some(Value::Array(x)), Some(Value::Array(y))) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(Some(p), Some(q))),
        (Some(Value::Object(x)), Some(Value::Object(y))) => x.len() == y.len() && x.iter().all(|(k, v)| same(Some(v), y.get(k))),
        _ => a == b,
    }
}
