//! The rustle of leaves from the trees standing near the car, quieter the faster it goes.

use super::driving::heard;
use super::sounds;
use config::Config;
use synth::layer::LayerFrame;

pub const FOREST: usize = 10;

#[derive(Default)]
pub struct Forest {
    trees: usize,
    wait_s: f64,
    level: f64,
}

impl Forest {
    pub fn step(&mut self, count: impl FnOnce() -> usize, speed_ms: f64, dt_s: f64, cfg: &Config) -> LayerFrame {
        let dt_s = if dt_s.is_finite() { dt_s.max(0.0) } else { 0.0 };
        self.wait_s -= dt_s;
        if self.wait_s <= 0.0 {
            self.wait_s = cfg.f64("sfx_forest_look_s");
            self.trees = count();
        }
        let share = (self.trees as f64 / cfg.f64("sfx_forest_full_trees").max(1.0)).min(1.0);
        let fast = speed_ms / cfg.f64("sfx_forest_half_ms");
        let target = if fast.is_finite() { share / (1.0 + fast * fast) } else { 0.0 };
        let most = dt_s / cfg.f64("sfx_forest_ease_s").max(0.01);
        self.level += (target - self.level).clamp(-most, most);
        let Some(row) = sounds::layer("forest") else { return LayerFrame::default() };
        heard(LayerFrame { amp: row.amp * self.level as f32, ..row }, 0.0, cfg)
    }
}
