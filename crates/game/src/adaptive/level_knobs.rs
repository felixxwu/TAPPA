//! The level view's adaptive settings: each one's levels, starting guess and how much its steps matter to the look (`level_knobs.gd`, the part that needs no scene).

use super::knob::Knob;
use config::{Config, Value};

const MIN_FAR_RADIUS: i64 = 3;

/// The authored values and scene facts the knobs are shaped by.
#[derive(Clone, Copy, Debug)]
pub struct LevelInputs {
    pub fog_end_m: f64,
    pub tree_draw_m: f64,
    pub cover_reach_m: f64,
    pub cover_far_reach_m: f64,
    pub far_radius: i64,
}

/// Share of the authored distance a distance knob draws at `level`.
pub fn share(c: &Config, level: i64) -> f64 {
    let floor = c.f64("adaptive_distance_floor");
    let levels = c.i64("adaptive_distance_levels");
    floor + (1.0 - floor) * level as f64 / ((levels - 1).max(1)) as f64
}

pub fn build(c: &Config, inp: &LevelInputs) -> Vec<Knob> {
    let mut out = vec![
        distance(c, "trees", "Trees", inp.fog_end_m, inp.tree_draw_m),
        distance(c, "cover_near", "Grass near", inp.fog_end_m, inp.cover_reach_m),
        distance(c, "cover_far", "Grass far", inp.fog_end_m, inp.cover_far_reach_m),
    ];
    let mut terrain = knob(c, "terrain", "Terrain detail", (inp.far_radius - MIN_FAR_RADIUS).max(0) + 1);
    terrain.miss_target = true;
    out.push(terrain);
    out.push(knob(c, "surface_fx", "Dust & tyre marks", 5));
    out.push(knob(c, "smoke", "Engine smoke", 3));
    out.push(knob(c, "flames", "Exhaust flames", 2));
    out.push(knob(c, "spectators", "Spectators", 2));
    out.push(knob(c, "weather", "Rain & snow", 3));
    let mut res = knob(c, "resolution", "Resolution", 4);
    res.last_resort = true;
    res.level = res.top();
    out.push(res);
    out
}

fn lookup(c: &Config, field: &str, id: &str, default: f64) -> f64 {
    match c.get(field) {
        Some(Value::Map(m)) => m.iter().find(|(k, _)| k == id).and_then(|(_, v)| v.as_f64()).unwrap_or(default),
        _ => default,
    }
}

fn knob(c: &Config, id: &str, name: &str, levels: i64) -> Knob {
    let mut k = Knob::new(id, name, levels);
    k.level = (k.top() + 1) / 2;
    let w = lookup(c, "adaptive_weights", id, 1.0);
    k.weights = vec![w; levels as usize];
    k.prior_ms = lookup(c, "adaptive_priors_ms", id, 0.3);
    k.cost_ms = k.prior_ms;
    k
}

/// A step that only adds what lies beyond the fog is worth nothing to the look.
fn distance(c: &Config, id: &str, name: &str, fog_end_m: f64, authored_m: f64) -> Knob {
    let mut k = knob(c, id, name, c.i64("adaptive_distance_levels"));
    let w = lookup(c, "adaptive_weights", id, 1.0);
    k.weights = (0..k.levels)
        .map(|at| if fog_end_m > 0.0 && authored_m * share(c, at - 1) >= fog_end_m { 0.0 } else { w })
        .collect();
    k
}
