//! Turns the car's engine state into what the audio thread reads: an engine frame for the latest-value slot and one-shot cues.

use crate::world_systems::run::lobby::Pose;
use config::Config;
use engine_sim::engine::Engine;
use synth::mix::{Cue, EngineFrame};
use synth::{attenuation_db, Inputs};

pub use super::synth_config::synth_config;

pub fn distance_db(dist_sq: Option<f64>, cfg: &Config) -> f64 {
    dist_sq.map_or(0.0, |d| attenuation_db(d, cfg.f64("engine_audio_ref_distance_m"), cfg.f64("engine_audio_max_attenuation_db")))
}

pub fn local_frame(engine: &mut Engine, cfg: &Config, wheel_speed: f64, dist_sq: Option<f64>) -> (EngineFrame, Vec<Cue>) {
    let floor = cfg.f64("engine_audio_max_attenuation_db");
    let volume_db = distance_db(dist_sq, cfg);
    let bov = std::mem::take(&mut engine.bov_event);
    let trigger = std::mem::take(&mut engine.nitrous_event);
    let empty = std::mem::take(&mut engine.nitrous_emptied);
    if engine.killed || volume_db <= floor + 0.001 {
        return (EngineFrame { volume_db, silent: true, ..Default::default() }, Vec::new());
    }
    let ref_omega = cfg.f64("turbo_omega_ref");
    let turbo_spin = if ref_omega > 0.0 { engine.omega_turbo / ref_omega } else { 0.0 };
    let inputs = Inputs {
        rpm: engine.rpm(),
        throttle: engine.throttle,
        shift_cut: engine.shift_timer > 0.0,
        fuel_cut: engine.fuel_cut,
        limiting: engine.limiting,
        boost: engine.boost,
        turbo_spin,
        antilag: engine.antilag_active,
        nitrous_on: engine.nitrous_delivering,
        wheel_speed,
        ..Default::default()
    };
    let cues = [(bov, Cue::BlowOff), (trigger, Cue::NitrousTrigger), (empty, Cue::NitrousEmpty)].into_iter().filter(|c| c.0).map(|c| c.1).collect();
    (EngineFrame { inputs, volume_db, silent: false }, cues)
}

pub fn remote_frame(pose: &Pose, cfg: &Config, cameras: &[[f32; 3]]) -> EngineFrame {
    let floor = cfg.f64("engine_audio_max_attenuation_db");
    let Pose { id: _, car: _, stage: _, t: _, pos: p, rot: _, speed, steer: _, rpm, redline: _, throttle, gear: _, hp: _, brake: _, misfires: _, limiter_cuts: _, nitrous, engine_from: _, along_m: _ } = pose;
    let dist_sq = cameras.iter().map(|c| ((c[0] - p[0]) as f64).powi(2) + ((c[1] - p[1]) as f64).powi(2) + ((c[2] - p[2]) as f64).powi(2)).reduce(f64::min);
    let volume_db = distance_db(dist_sq, cfg);
    let silent = volume_db <= floor + 0.001 || *rpm <= 1.0;
    EngineFrame {
        inputs: Inputs { rpm: *rpm as f64, throttle: (*throttle as f64).clamp(0.0, 1.0), wheel_speed: *speed as f64, nitrous_on: *nitrous, ..Default::default() },
        volume_db,
        silent,
    }
}
