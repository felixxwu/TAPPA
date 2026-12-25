//! The tyres' rolling noise on each surface, one layer a side, and one for a whole lobby car.

use super::driving::{heard, DrivingIn, WheelIn};
use super::sounds;
use config::Config;
use synth::layer::LayerFrame;

const MOST: f64 = 1.5;
const LOWEST_PITCH: f64 = 0.7;
const HISS_GRAINS_HZ: f32 = 8000.0;

pub fn rolling(input: &DrivingIn, cfg: &Config) -> [LayerFrame; 2] {
    let wheels = input.wheels.map(|wheel| tyre(&wheel, input.snowy, cfg));
    let pan = cfg.f64("sfx_side_pan") as f32;
    [(false, -pan), (true, pan)].map(|(right, pan)| {
        let side = std::array::from_fn::<_, 4, _>(|i| if input.wheels[i].right == right { wheels[i] } else { LayerFrame::default() });
        heard(LayerFrame { pan, ..mix(&side) }, input.volume_db, cfg)
    })
}

pub fn remote_rolling(speed_ms: f64, wheel: WheelIn, snowy: bool, volume_db: f64, pan: f32, cfg: &Config) -> LayerFrame {
    let each = tyre(&WheelIn { ground_ms: speed_ms, tread_ms: speed_ms, load: 1.0, ..wheel }, snowy, cfg);
    heard(LayerFrame { pan, ..mix(&[each, each]) }, volume_db, cfg)
}

pub fn mix(layers: &[LayerFrame]) -> LayerFrame {
    let amp: f32 = layers.iter().map(|l| l.amp).sum();
    if amp == 0.0 {
        return LayerFrame::default();
    }
    let blend = |field: fn(&LayerFrame) -> f32| layers.iter().map(|l| l.amp / amp * field(l)).sum();
    LayerFrame {
        amp,
        hz: blend(|l| l.hz),
        q: blend(|l| l.q),
        grain_hz: blend(|l| if l.grain_hz > 0.0 { l.grain_hz } else { HISS_GRAINS_HZ }),
        grain_attack_ms: blend(|l| l.grain_attack_ms),
        grain_release_ms: blend(|l| l.grain_release_ms),
        pan: 0.0,
        peaks: LayerFrame::blend_peaks(layers.iter().map(|l| (*l, l.amp / amp))),
    }
}

fn tyre(wheel: &WheelIn, snowy: bool, cfg: &Config) -> LayerFrame {
    let turns_with_ground = wheel.ground_ms * wheel.tread_ms > 0.0;
    if !wheel.live || !turns_with_ground {
        return LayerFrame::default();
    }
    let share = wheel.ground_ms.abs().min(wheel.tread_ms.abs()) / cfg.f64("sfx_roll_full_ms");
    let level = (share * share.sqrt()).clamp(0.0, MOST) * wheel.load.sqrt().clamp(0.0, MOST) / 2.0;
    let ground = ground(wheel, snowy);
    LayerFrame {
        amp: ground.amp * level as f32,
        hz: ground.hz * (LOWEST_PITCH + (1.0 - LOWEST_PITCH) * share) as f32,
        grain_hz: ground.grain_hz * share as f32,
        ..ground
    }
}

fn ground(wheel: &WheelIn, snowy: bool) -> LayerFrame {
    let part = |id: &str, weight: f64| {
        let row = sounds::layer(id).unwrap_or_default();
        LayerFrame { amp: row.amp * weight as f32, ..row }
    };
    if snowy {
        mix(&[part("roll_snow", 1.0 - wheel.ice), part("roll_ice", wheel.ice)])
    } else {
        mix(&[part("roll_gravel", wheel.road - wheel.tarmac), part("roll_tarmac", wheel.tarmac), part("roll_grass", 1.0 - wheel.road)])
    }
}
