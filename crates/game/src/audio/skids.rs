//! The noise of tyres sliding, spinning or locked, one layer a wheel.

use super::driving::DrivingIn;
use config::Config;
use synth::layer::LayerFrame;

pub fn skids(_input: &DrivingIn, _cfg: &Config) -> [LayerFrame; 4] {
    [LayerFrame::default(); 4]
}
