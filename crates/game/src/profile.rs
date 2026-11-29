//! The player's saved state (money, owned cars and parts); the one place systems write it, and what `trace::read` snapshots.

use serde_json::Value;

/// Empty until the save systems (shops, deliveries, settings) land; they fill it, nothing else holds a copy.
#[derive(Default)]
pub struct Profile {
    pub money: i64,
    pub cars: Vec<Value>,
    pub parts: Value,
}
