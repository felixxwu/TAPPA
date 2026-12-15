//! Turns the car's engine state into what the audio thread reads: an engine frame for the latest-value slot and one-shot cues.

use config::Config;
use engine_sim::engine::Engine;
use synth::mix::{Cue, EngineFrame};
use synth::{attenuation_db, Inputs, SynthConfig};

#[derive(Default)]
pub struct EngineAudio {
    prev_nitrous_on: bool,
    prev_nitrous_empty: bool,
    voice: Option<SynthConfig>,
}

impl EngineAudio {
    pub fn new_voice(&mut self, cfg: &Config) -> Option<SynthConfig> {
        let voice = Some(synth_config(cfg));
        if voice == self.voice {
            return None;
        }
        self.voice = voice;
        self.voice.clone()
    }

    pub fn frame(&mut self, engine: &mut Engine, cfg: &Config, wheel_speed: f64, dist_sq: Option<f64>) -> (EngineFrame, Vec<Cue>) {
        let floor = cfg.f64("engine_audio_max_attenuation_db");
        let volume_db = dist_sq.map_or(0.0, |d| attenuation_db(d, cfg.f64("engine_audio_ref_distance_m"), floor));
        if engine.killed || volume_db <= floor + 0.001 {
            engine.bov_event = false;
            return (EngineFrame { volume_db, silent: true, ..Default::default() }, Vec::new());
        }
        let ref_omega = cfg.f64("turbo_omega_ref");
        let turbo_spin = if ref_omega > 0.0 { engine.omega_turbo / ref_omega } else { 0.0 };
        let bov = std::mem::take(&mut engine.bov_event);
        let on = engine.nitrous_delivering;
        let trigger = engine.nitrous_event || (on && !self.prev_nitrous_on);
        let empty = engine.nitrous_emptied || (self.prev_nitrous_on && !self.prev_nitrous_empty && engine.nitrous_fraction() <= 0.0);
        self.prev_nitrous_empty = empty;
        self.prev_nitrous_on = on;
        let inputs = Inputs {
            rpm: engine.rpm(),
            throttle: engine.throttle,
            shift_cut: engine.shift_timer > 0.0,
            fuel_cut: engine.fuel_cut,
            limiting: engine.limiting,
            boost: engine.boost,
            turbo_spin,
            antilag: engine.antilag_active,
            nitrous_on: on,
            wheel_speed,
            ..Default::default()
        };
        let cues = [(bov, Cue::BlowOff), (trigger, Cue::NitrousTrigger), (empty, Cue::NitrousEmpty)].into_iter().filter(|c| c.0).map(|c| c.1).collect();
        (EngineFrame { inputs, volume_db, silent: false }, cues)
    }
}

pub fn remote_frame(pose: &crate::world_systems::run::lobby::Pose, cfg: &Config, cameras: &[[f32; 3]]) -> EngineFrame {
    let floor = cfg.f64("engine_audio_max_attenuation_db");
    let p = pose.pos;
    let dist_sq = cameras.iter().map(|c| ((c[0] - p[0]) as f64).powi(2) + ((c[1] - p[1]) as f64).powi(2) + ((c[2] - p[2]) as f64).powi(2)).reduce(f64::min);
    let volume_db = dist_sq.map_or(0.0, |d| attenuation_db(d, cfg.f64("engine_audio_ref_distance_m"), floor));
    let silent = volume_db <= floor + 0.001 || pose.rpm <= 1.0;
    EngineFrame {
        inputs: Inputs { rpm: pose.rpm as f64, throttle: (pose.throttle as f64).clamp(0.0, 1.0), wheel_speed: pose.speed as f64, ..Default::default() },
        volume_db,
        silent,
    }
}

pub fn synth_config(c: &Config) -> SynthConfig {
    let angles = match c.get("engine_firing_angles") {
        Some(config::Value::List(a)) => a.iter().filter_map(|x| x.as_f64()).collect(),
        _ => Vec::new(),
    };
    SynthConfig {
        engine_cylinders: c.i64("engine_cylinders"),
        engine_firing_angles: angles,
        engine_harmonics: c.i64("engine_harmonics"),
        engine_idle_gain: c.f64("engine_idle_gain"),
        engine_noise_level: c.f64("engine_noise_level"),
        engine_volume_db: c.f64("engine_volume_db"),
        engine_master_volume_db: c.f64("engine_master_volume_db"),
        engine_smoothing_rate: c.f64("engine_smoothing_rate"),
        engine_low_octave_mix: c.f64("engine_low_octave_mix"),
        engine_limiter_cut_level: c.f64("engine_limiter_cut_level"),
        engine_limiter_crackle: c.f64("engine_limiter_crackle"),
        engine_soft_clip_drive: c.f64("engine_soft_clip_drive"),
        engine_soft_clip_post_gain: c.f64("engine_soft_clip_post_gain"),
        engine_turbo_whistle_gain: c.f64("engine_turbo_whistle_gain"),
        engine_turbo_whistle_freq_min: c.f64("engine_turbo_whistle_freq_min"),
        engine_turbo_whistle_freq_max: c.f64("engine_turbo_whistle_freq_max"),
        engine_turbo_whistle_q: c.f64("engine_turbo_whistle_q"),
        engine_turbo_air_mix: c.f64("engine_turbo_air_mix"),
        engine_turbo_bov_gain: c.f64("engine_turbo_bov_gain"),
        engine_turbo_bov_decay_ms: c.f64("engine_turbo_bov_decay_ms"),
        engine_turbo_bov_flutter_amount: c.f64("engine_turbo_bov_flutter_amount"),
        engine_turbo_bov_flutter_hz: c.f64("engine_turbo_bov_flutter_hz"),
        engine_turbo_antilag_bang_gain: c.f64("engine_turbo_antilag_bang_gain"),
        engine_turbo_antilag_decay_ms: c.f64("engine_turbo_antilag_decay_ms"),
        supercharger_enabled: c.bool("supercharger_enabled"),
        engine_supercharger_whine_gain: c.f64("engine_supercharger_whine_gain"),
        engine_nitrous_hiss_gain: c.f64("engine_nitrous_hiss_gain"),
        engine_gear_whine_gain: c.f64("engine_gear_whine_gain"),
        engine_gear_whine_hz_per_mps: c.f64("engine_gear_whine_hz_per_mps"),
    }
}
