//! The engine voice a fitted car gets, read from its config, in a file of its own so the sound lab can compile it in.

use config::Config;
use synth::SynthConfig;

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
