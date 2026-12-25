//! The sounds that go on while driving: turns what the car is doing into its block of mixer layers. The sound lab compiles this file in too.

use super::rolling::rolling;
use super::skids::skids;
use super::sounds;
use config::Config;
use synth::db_to_linear;
use synth::layer::LayerFrame;
use synth::mix::LAYERS_PER_CAR;

pub const ROLL_LEFT: usize = 0;
pub const ROLL_RIGHT: usize = 1;
pub const SKID: usize = 2;
pub const WIND: usize = 6;

const LOUDEST_WIND: f64 = 1.5;
const WIND_HZ_PER_MS: f64 = 6.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelIn {
    pub live: bool,
    pub right: bool,
    pub ground_ms: f64,
    pub tread_ms: f64,
    pub side_ms: f64,
    pub slip_use: f64,
    pub load: f64,
    pub road: f64,
    pub tarmac: f64,
    pub ice: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrivingIn {
    pub speed_ms: f64,
    pub snowy: bool,
    pub volume_db: f64,
    pub wheels: [WheelIn; 4],
}

impl WheelIn {
    pub fn slip_ms(&self) -> f64 {
        (self.tread_ms - self.ground_ms).hypot(self.side_ms)
    }
}

pub fn layers(input: &DrivingIn, cfg: &Config) -> [LayerFrame; LAYERS_PER_CAR] {
    let mut out = [LayerFrame::default(); LAYERS_PER_CAR];
    out[ROLL_LEFT..=ROLL_RIGHT].copy_from_slice(&rolling(input, cfg));
    out[SKID..WIND].copy_from_slice(&skids(input, cfg));
    out[WIND] = wind(input, cfg);
    out
}

pub fn heard(layer: LayerFrame, volume_db: f64, cfg: &Config) -> LayerFrame {
    let amp = layer.amp * db_to_linear(volume_db) as f32;
    let LayerFrame { hz, q, grain_hz, grain_attack_ms, grain_release_ms, pan, .. } = layer;
    let finite = [amp, hz, q, grain_hz, grain_attack_ms, grain_release_ms, pan].iter().all(|x| x.is_finite());
    let near = volume_db > cfg.f64("engine_audio_max_attenuation_db");
    let audible = amp >= db_to_linear(cfg.f64("sfx_layer_floor_db")) as f32;
    if finite && near && audible && cfg.bool("sfx_enabled") {
        LayerFrame { amp, ..layer }
    } else {
        LayerFrame::default()
    }
}

fn wind(input: &DrivingIn, cfg: &Config) -> LayerFrame {
    let Some(row) = sounds::layer("wind") else { return LayerFrame::default() };
    let share = input.speed_ms / cfg.f64("sfx_wind_full_ms");
    let level = (share * share).clamp(0.0, LOUDEST_WIND);
    let layer = LayerFrame { amp: row.amp * level as f32, hz: row.hz + (WIND_HZ_PER_MS * input.speed_ms) as f32, ..row };
    heard(layer, input.volume_db, cfg)
}
