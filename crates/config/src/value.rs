//! The one dynamic value type `Config` and the catalogues share.

use serde_json::Value as Json;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Value>),
    Map(Vec<(String, Value)>),
}

impl Value {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(l) => Some(l),
            _ => None,
        }
    }

    /// The entry of a `Map` under `key`.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn from_json(j: &Json) -> Value {
        match j {
            Json::Null => panic!("null has no Value"),
            Json::Bool(b) => Value::Bool(*b),
            Json::Number(n) => n.as_i64().filter(|_| !n.is_f64()).map(Value::Int).unwrap_or_else(|| Value::Float(n.as_f64().unwrap())),
            Json::String(s) => Value::Str(s.clone()),
            Json::Array(a) => Value::List(a.iter().map(Value::from_json).collect()),
            Json::Object(o) => Value::Map(o.iter().map(|(k, v)| (k.clone(), Value::from_json(v))).collect()),
        }
    }

    pub fn to_json(&self) -> Json {
        match self {
            Value::Bool(b) => Json::Bool(*b),
            Value::Int(i) => Json::from(*i),
            Value::Float(f) => Json::from(*f),
            Value::Str(s) => Json::String(s.clone()),
            Value::List(l) => Json::Array(l.iter().map(Value::to_json).collect()),
            Value::Map(m) => Json::Object(m.iter().map(|(k, v)| (k.clone(), v.to_json())).collect()),
        }
    }
}

/// What `#[derive(Tunables)]` needs from a field's type.
pub trait Tunable: Sized {
    fn to_value(&self) -> Value;
    fn from_value(v: &Value) -> Option<Self>;
}

macro_rules! tunable {
    ($t:ty, $to:expr, $from:expr) => {
        impl Tunable for $t {
            fn to_value(&self) -> Value {
                $to(self)
            }
            fn from_value(v: &Value) -> Option<Self> {
                $from(v)
            }
        }
    };
}

tunable!(f64, |x: &f64| Value::Float(*x), Value::as_f64);
tunable!(i64, |x: &i64| Value::Int(*x), Value::as_i64);
tunable!(bool, |x: &bool| Value::Bool(*x), Value::as_bool);
tunable!(String, |x: &String| Value::Str(x.clone()), |v: &Value| v.as_str().map(str::to_string));
