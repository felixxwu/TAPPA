//! Rain and blowing sand: one layer that eases from one weather's sound to the next, the same from every camera.

use super::driving::heard;
use super::skids::blend;
use super::sounds;
use config::Config;
use synth::layer::LayerFrame;

pub const WEATHER: usize = 9;

const NOISY: [(&str, &str); 2] = [("storm", "weather_rain"), ("sandstorm", "weather_sand")];

#[derive(Default)]
pub struct Weather {
    shares: [f64; 2],
}

impl Weather {
    pub fn step(&mut self, shown: &str, fade: f64, dt_s: f64, cfg: &Config) -> LayerFrame {
        let most = (dt_s / cfg.f64("level_weather_fade_s").max(0.01)).max(0.0);
        for (held, (weather, _)) in self.shares.iter_mut().zip(NOISY) {
            let target = if weather == shown && fade.is_finite() { fade.clamp(0.0, 1.0) } else { 0.0 };
            *held += (target - *held).clamp(-most, most);
        }
        let total: f64 = self.shares.iter().sum();
        let [Some(rain), Some(sand)] = NOISY.map(|(_, row)| sounds::layer(row)) else { return LayerFrame::default() };
        if total <= 0.0 {
            return LayerFrame::default();
        }
        let [wet, dry] = self.shares;
        let amp = rain.amp * wet as f32 + sand.amp * dry as f32;
        let mixed = blend(&[(rain, (wet / total) as f32), (sand, (dry / total) as f32)]);
        heard(LayerFrame { amp, ..mixed }, 0.0, cfg)
    }
}
