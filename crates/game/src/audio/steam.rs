//! The hiss of steam from an engine whose cooling is broken, louder the hotter it runs.

use super::driving::heard;
use super::sounds;
use config::Config;
use synth::layer::LayerFrame;

pub const STEAM: usize = 8;

const COLD_SHARE: f64 = 0.35;

pub fn steam(cooling_broken: bool, heat: f64, volume_db: f64, cfg: &Config) -> LayerFrame {
    let Some(row) = sounds::layer("steam").filter(|_| cooling_broken) else { return LayerFrame::default() };
    let level = COLD_SHARE + (1.0 - COLD_SHARE) * heat.clamp(0.0, 1.0);
    heard(LayerFrame { amp: row.amp * level as f32, ..row }, volume_db, cfg)
}
