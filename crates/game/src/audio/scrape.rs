//! The rasp of the car's body sliding along something.

use super::driving::heard;
use super::impacts::Material;
use super::skids::blend;
use super::sounds;
use config::Config;
use synth::layer::LayerFrame;

pub const SCRAPE: usize = 7;

const SLOWEST_MS: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrapeIn {
    pub speed_ms: f64,
    pub side: f32,
    pub material: Material,
}

#[derive(Default)]
pub struct Scraping {
    held: f64,
    quiet_s: f64,
    hard: f64,
    side: f64,
}

impl Scraping {
    pub fn step(&mut self, touch: Option<ScrapeIn>, dt_s: f64, cfg: &Config) {
        let hold_s = cfg.f64("sfx_scrape_hold_s").max(dt_s);
        let share = dt_s / hold_s;
        let now = self.level(cfg);
        match touch.filter(|t| t.speed_ms.is_finite() && t.speed_ms >= SLOWEST_MS) {
            Some(touch) => {
                let hard = f64::from(u8::from(matches!(touch.material, Material::Stone | Material::Metal)));
                self.hard = if now > 0.0 { self.hard + (hard - self.hard).clamp(-share, share) } else { hard };
                self.held = (touch.speed_ms / cfg.f64("sfx_scrape_full_ms")).min(1.0).max(now - share);
                self.quiet_s = 0.0;
                let side = f64::from(touch.side);
                self.side = if now > 0.0 { self.side + (side - self.side).clamp(-share, share) } else { side };
            }
            None => self.quiet_s = (self.quiet_s + dt_s).min(hold_s),
        }
    }

    pub fn layer(&self, volume_db: f64, cfg: &Config) -> LayerFrame {
        let [Some(hard), Some(soft)] = ["scrape_hard", "scrape_soft"].map(sounds::layer) else { return LayerFrame::default() };
        let rows = [(hard, self.hard as f32), (soft, 1.0 - self.hard as f32)];
        let amp: f32 = rows.iter().map(|(row, share)| row.amp * share).sum();
        let layer = LayerFrame { amp: amp * self.level(cfg) as f32, pan: (self.side * cfg.f64("sfx_side_pan")) as f32, ..blend(&rows) };
        heard(layer, volume_db, cfg)
    }

    pub fn clear(&mut self) {
        *self = Scraping::default();
    }

    fn level(&self, cfg: &Config) -> f64 {
        let gone = (self.quiet_s / cfg.f64("sfx_scrape_hold_s").max(f64::MIN_POSITIVE)).min(1.0);
        self.held * (1.0 - gone * gone)
    }
}
