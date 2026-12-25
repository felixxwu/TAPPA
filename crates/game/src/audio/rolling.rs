//! The tyres' rolling noise on each surface, one layer a side, and one for a whole lobby car.

use super::driving::{DrivingIn, WheelIn};
use config::Config;
use synth::layer::LayerFrame;

pub fn rolling(_input: &DrivingIn, _cfg: &Config) -> [LayerFrame; 2] {
    [LayerFrame::default(); 2]
}

pub fn remote_rolling(_speed_ms: f64, _wheel: WheelIn, _snowy: bool, _volume_db: f64, _pan: f32, _cfg: &Config) -> LayerFrame {
    LayerFrame::default()
}
