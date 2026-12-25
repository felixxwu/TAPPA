//! What a hit sounds like: how hard it was and what the car's body struck.

use super::noise::Noise;
use config::Config;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Ground,
    Stone,
    Wood,
    Metal,
    Tree,
    Fence,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImpactIn {
    pub dv_ms: f64,
    pub side: f32,
    pub material: Material,
}

impl Material {
    fn row(self) -> &'static str {
        match self {
            Material::Ground => "struck_ground",
            Material::Stone => "struck_stone",
            Material::Wood => "struck_wood",
            Material::Metal => "struck_metal",
            Material::Tree => "struck_tree",
            Material::Fence => "struck_fence",
        }
    }
}

#[derive(Default)]
pub struct Impacts {
    since_s: f64,
    last_ms: f64,
}

impl Impacts {
    pub fn step(&mut self, hits: &[ImpactIn], dt_s: f64, cfg: &Config) -> Vec<Noise> {
        self.since_s += dt_s;
        let floor = cfg.f64("sfx_impact_min_ms");
        let heard = hits.iter().filter(|h| h.dv_ms.is_finite() && h.dv_ms >= floor);
        let Some(hit) = heard.max_by(|a, b| a.dv_ms.total_cmp(&b.dv_ms)) else { return Vec::new() };
        if self.since_s < cfg.f64("sfx_impact_gap_s") && hit.dv_ms < 2.0 * self.last_ms {
            return Vec::new();
        }
        (self.since_s, self.last_ms) = (0.0, hit.dv_ms);
        let body = if hit.dv_ms >= cfg.f64("sfx_impact_big_ms") {
            "hit_big"
        } else if hit.dv_ms >= cfg.f64("sfx_impact_medium_ms") {
            "hit_medium"
        } else {
            "hit_small"
        };
        let gain_db = -20.0 * (1.0 - (hit.dv_ms / cfg.f64("sfx_impact_full_ms")).min(1.0).sqrt());
        let pan = hit.side * cfg.f64("sfx_side_pan") as f32;
        [body, hit.material.row()].map(|id| Noise { id, gain_db, pan, at: None }).to_vec()
    }
}
