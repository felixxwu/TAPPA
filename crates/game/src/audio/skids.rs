//! The noise of tyres sliding, spinning or locked, one layer a wheel.

use super::driving::{heard, DrivingIn, WheelIn};
use super::sounds;
use config::Config;
use synth::layer::LayerFrame;

const ICE_LEVEL: f64 = 1.0 / 3.0;
const HEAVIEST_LOAD: f64 = 2.25;
const HISS_GRAINS_HZ: f32 = 8000.0;

pub fn skids(input: &DrivingIn, cfg: &Config) -> [LayerFrame; 4] {
    std::array::from_fn(|i| skid(&input.wheels[i], input, cfg))
}

fn skid(wheel: &WheelIn, input: &DrivingIn, cfg: &Config) -> LayerFrame {
    let [Some(tarmac), Some(loose), Some(snow)] = ["skid_tarmac", "skid_loose", "skid_snow"].map(sounds::layer) else { return LayerFrame::default() };
    if !wheel.live {
        return LayerFrame::default();
    }
    let ice = if input.snowy { wheel.ice } else { 0.0 };
    let shares = if input.snowy { [0.0, 0.0, 1.0 - ice] } else { [wheel.tarmac, 1.0 - wheel.tarmac, 0.0] };
    let rows = [(tarmac, shares[0], shares[0]), (loose, shares[1], shares[1]), (snow, shares[2] + ice, shares[2] + ice * ICE_LEVEL)];
    let full_amp: f64 = rows.iter().map(|(row, _, level)| row.amp as f64 * level).sum();

    let slip = wheel.slip_ms();
    let past_limit = smoothstep(cfg.f64("sfx_skid_start_use"), cfg.f64("sfx_skid_full_use"), wheel.slip_use);
    let speed = (slip / cfg.f64("sfx_skid_full_ms")).clamp(0.0, 1.0).sqrt() * smoothstep(cfg.f64("sfx_skid_fade_from_ms"), cfg.f64("sfx_skid_fade_to_ms"), slip);
    let weight = wheel.load.clamp(0.0, HEAVIEST_LOAD).sqrt();
    let side = cfg.f64("sfx_side_pan") as f32;

    let layer = LayerFrame {
        amp: (full_amp * past_limit * speed * weight / 2.0) as f32,
        pan: if wheel.right { side } else { -side },
        ..blend(&rows.map(|(row, share, _)| (row, share as f32)))
    };
    heard(layer, input.volume_db, cfg)
}

pub fn blend(rows: &[(LayerFrame, f32)]) -> LayerFrame {
    let blend = |value: fn(&LayerFrame) -> f32| rows.iter().map(|(row, share)| value(row) * share).sum();
    LayerFrame {
        hz: blend(|row| row.hz),
        q: blend(|row| row.q),
        grain_hz: blend(|row| if row.grain_hz > 0.0 { row.grain_hz } else { HISS_GRAINS_HZ }),
        grain_attack_ms: blend(|row| row.grain_attack_ms),
        grain_release_ms: blend(|row| row.grain_release_ms),
        peaks: LayerFrame::blend_peaks(rows.iter().copied()),
        ..Default::default()
    }
}

fn smoothstep(from: f64, to: f64, x: f64) -> f64 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
