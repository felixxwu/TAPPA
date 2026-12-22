//! Seeded RNG streams and the order-independent scatter hash.

use crate::hash::{hash, Value};
use crate::{fnv1a32, Rng};

pub fn make_stream(game_seed: i64, name: &str, id: i64) -> Rng {
    Rng::new(fnv1a32(&format!("{game_seed}/{name}/{id}")) as u64)
}

pub fn hash01(cx: i64, cz: i64, seed: i64, salt: i64) -> f64 {
    let h = hash(&Value::Array(vec![Value::Int(cx), Value::Int(cz), Value::Int(seed), Value::Int(salt)]));
    (h as i64 % 1000003) as f64 / 1000003.0
}
