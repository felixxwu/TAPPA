//! Game configuration: the tunables, the catalogues and car setup (Phase 5 WP2).
//! `Config` is the flat name -> `Value` map read from `config/game.toml`; `Catalogue` holds the authored tables;
//! `apply_car` turns one catalogue car into a `CarSetup` for the physics crate.

mod car;
mod catalogue;
mod toml;
mod value;

pub use car::{CarSetup, GEOMETRY_KEYS};
pub use catalogue::Catalogue;
pub use config_derive::Tunables;
pub use value::{Tunable, Value};

use std::collections::HashMap;

pub const GAME_TOML: &str = include_str!("../../../config/game.toml");

#[derive(Debug, PartialEq)]
pub struct UnknownField(pub String);

/// Every `GameConfig` field by name, in the order `snapshot_values()` lists them.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    names: Vec<String>,
    values: Vec<Value>,
    index: HashMap<String, usize>,
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let mut c = Config { names: vec![], values: vec![], index: HashMap::new() };
        for (name, value) in toml::parse(text)? {
            c.index.insert(name.clone(), c.names.len());
            c.names.push(name);
            c.values.push(value);
        }
        Ok(c)
    }

    /// The authored defaults, i.e. a freshly constructed `GameConfig`.
    pub fn defaults() -> Config {
        Config::parse(GAME_TOML).expect("config/game.toml parses")
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.index.get(name).map(|&i| &self.values[i])
    }

    /// A numeric field. A missing or non-numeric name is a bug in the caller, so it panics naming the field.
    pub fn f64(&self, name: &str) -> f64 {
        self.get(name).and_then(Value::as_f64).unwrap_or_else(|| panic!("config field {name} is missing or not a number"))
    }

    pub fn i64(&self, name: &str) -> i64 {
        self.get(name).and_then(Value::as_i64).unwrap_or_else(|| panic!("config field {name} is missing or not an integer"))
    }

    pub fn bool(&self, name: &str) -> bool {
        self.get(name).and_then(Value::as_bool).unwrap_or_else(|| panic!("config field {name} is missing or not a bool"))
    }

    /// Writes a field. An unknown name is an error (and trips a debug assertion, like a typo in GDScript's `set`).
    pub fn set(&mut self, name: &str, value: Value) -> Result<(), UnknownField> {
        match self.index.get(name) {
            Some(&i) => {
                self.values[i] = value;
                Ok(())
            }
            None => {
                debug_assert!(false, "unknown config field {name}");
                Err(UnknownField(name.to_string()))
            }
        }
    }

    /// Writes a number, keeping the field's int/float kind the way GDScript's typed `var` coerces.
    pub fn set_num(&mut self, name: &str, x: f64) -> Result<(), UnknownField> {
        let v = match self.get(name) {
            Some(Value::Int(_)) => Value::Int(x as i64),
            _ => Value::Float(x),
        };
        self.set(name, v)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.names.iter().map(String::as_str).zip(&self.values)
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::Value::Object(self.iter().map(|(k, v)| (k.to_string(), v.to_json())).collect())
    }
}
