//! The rasp of the car's body sliding along something.

use super::impacts::Material;
use config::Config;
use synth::layer::LayerFrame;

pub const SCRAPE: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrapeIn {
    pub speed_ms: f64,
    pub side: f32,
    pub material: Material,
}

#[derive(Default)]
pub struct Scraping {}

impl Scraping {
    pub fn step(&mut self, _touch: Option<ScrapeIn>, _dt_s: f64, _cfg: &Config) {}

    pub fn layer(&self, _volume_db: f64, _cfg: &Config) -> LayerFrame {
        LayerFrame::default()
    }

    pub fn clear(&mut self) {}
}
