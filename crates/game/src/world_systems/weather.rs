//! `LevelWeather`'s rules: the weighted pool, the seeded pick per hold slot, and a storm turning to snow in the snow biome.

use gdcompat::streams::hash01;

pub const SNOW_AT: f64 = 0.5;
pub const DEFAULT_ID: &str = "dry";

/// What the sky and light look like under one condition, or part-way between two.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub fog: [f32; 3],
    pub fog_end: f32,
    /// How far the sky is tinted toward the fog colour, 0..1.
    pub sky_affect: f32,
    pub light: f32,
    /// How far trees sway, as a fraction of their height.
    pub sway: f32,
    pub night_sky: bool,
}

// The fog closes in this much while the sky is swapped, to hide the jump.
const SWAP_FOG_SWELL: f32 = 2.5;
// How far through a fade the driver switches the headlights to suit the new weather.
pub const LIGHTS_AT: f32 = 0.85;

/// The look `t` (0..1) of the way from one condition to the next.
pub fn blend(from: &Look, to: &Look, t: f32) -> Look {
    let k = t * t * (3.0 - 2.0 * t);
    let mix = |a: f32, b: f32| a + (b - a) * k;
    let swapping = from.night_sky != to.night_sky;
    let swell = if swapping { 1.0 + (SWAP_FOG_SWELL - 1.0) * (std::f32::consts::PI * k).sin() } else { 1.0 };
    Look {
        fog: std::array::from_fn(|i| mix(from.fog[i], to.fog[i])),
        fog_end: mix(from.fog_end, to.fog_end) / swell,
        sky_affect: mix(from.sky_affect, to.sky_affect),
        light: mix(from.light, to.light),
        sway: mix(from.sway, to.sway),
        night_sky: if k < 0.5 { from.night_sky } else { to.night_sky },
    }
}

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

/// A storm is snow inside the snow biome.
pub fn resolve(id: &str, snow: f64) -> String {
    if id == "storm" && snow > SNOW_AT { "snow".to_string() } else { id.to_string() }
}
