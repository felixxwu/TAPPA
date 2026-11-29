//! `LevelWeather`'s rules: the weighted pool, the seeded pick per hold slot, and rain turning to snow in the snow biome.

use gdcompat::streams::hash01;

pub const SNOW_AT: f64 = 0.5;
pub const DEFAULT_ID: &str = "dry";

/// A pool string ("dry:4,rain:1") as (id, weight) pairs, dropping unknown ids and empty weights.
pub fn parse_pool(text: &str, known: &dyn Fn(&str) -> bool) -> Vec<(String, f64)> {
    text.split(',')
        .filter(|p| !p.is_empty())
        .filter_map(|part| {
            let mut kv = part.trim().split(':');
            let id = kv.next().unwrap_or("").trim();
            let weight = kv.next().map_or(1.0, |w| w.trim().parse().unwrap_or(0.0));
            (weight > 0.0 && known(id)).then(|| (id.to_string(), weight))
        })
        .collect()
}

fn pick(pool: &[(String, f64)], seed: i64, slot: i64) -> String {
    let total: f64 = pool.iter().map(|e| e.1).sum();
    let mut x = hash01(slot, 0, seed, 919) * total;
    for (id, w) in pool {
        x -= w;
        if x < 0.0 {
            return id.clone();
        }
    }
    pool[pool.len() - 1].0.clone()
}

/// The weather for a hold slot: slot 0 is `first`, and each later slot is a weighted pick that never repeats the one before.
pub fn draw(pool_text: &str, known: &dyn Fn(&str) -> bool, seed: i64, slot: i64, first: &str) -> String {
    let pool = parse_pool(pool_text, known);
    if pool.is_empty() {
        return DEFAULT_ID.to_string();
    }
    let mut id = first.to_string();
    for s in 1..=slot {
        let others: Vec<(String, f64)> = pool.iter().filter(|e| e.0 != id).cloned().collect();
        id = pick(if others.is_empty() { &pool } else { &others }, seed, s);
    }
    id
}

/// Rain is snow inside the snow biome.
pub fn resolve(id: &str, snow: f64) -> String {
    if id == "rain" && snow > SNOW_AT { "snow".to_string() } else { id.to_string() }
}
