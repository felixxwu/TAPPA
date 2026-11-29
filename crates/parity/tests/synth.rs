use serde_json::Value;
use synth::{Feed, Inputs, Synth, SynthConfig};

fn f64_of(v: &Value) -> f64 {
    let s = v.as_str().expect("hex string");
    let mut b = [0u8; 8];
    for (i, byte) in b.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap();
    }
    f64::from_le_bytes(b)
}

fn f32s_of_hex(s: &str) -> Vec<f32> {
    (0..s.len() / 8)
        .map(|i| {
            let mut b = [0u8; 4];
            for (j, byte) in b.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&s[i * 8 + j * 2..i * 8 + j * 2 + 2], 16).unwrap();
            }
            f32::from_le_bytes(b)
        })
        .collect()
}

fn config_of(c: &Value) -> SynthConfig {
    let f = |k: &str| f64_of(&c[k]);
    SynthConfig {
        engine_cylinders: c["engine_cylinders"].as_i64().unwrap(),
        engine_firing_angles: c["engine_firing_angles"].as_array().unwrap().iter().map(f64_of).collect(),
        engine_harmonics: c["engine_harmonics"].as_i64().unwrap(),
        engine_idle_gain: f("engine_idle_gain"),
        engine_noise_level: f("engine_noise_level"),
        engine_volume_db: f("engine_volume_db"),
        engine_master_volume_db: f("engine_master_volume_db"),
        engine_smoothing_rate: f("engine_smoothing_rate"),
        engine_low_octave_mix: f("engine_low_octave_mix"),
        engine_limiter_cut_level: f("engine_limiter_cut_level"),
        engine_limiter_crackle: f("engine_limiter_crackle"),
        engine_soft_clip_drive: f("engine_soft_clip_drive"),
        engine_soft_clip_post_gain: f("engine_soft_clip_post_gain"),
        engine_turbo_whistle_gain: f("engine_turbo_whistle_gain"),
        engine_turbo_whistle_freq_min: f("engine_turbo_whistle_freq_min"),
        engine_turbo_whistle_freq_max: f("engine_turbo_whistle_freq_max"),
        engine_turbo_whistle_q: f("engine_turbo_whistle_q"),
        engine_turbo_air_mix: f("engine_turbo_air_mix"),
        engine_turbo_bov_gain: f("engine_turbo_bov_gain"),
        engine_turbo_bov_decay_ms: f("engine_turbo_bov_decay_ms"),
        engine_turbo_bov_flutter_amount: f("engine_turbo_bov_flutter_amount"),
        engine_turbo_bov_flutter_hz: f("engine_turbo_bov_flutter_hz"),
        engine_turbo_antilag_bang_gain: f("engine_turbo_antilag_bang_gain"),
        engine_turbo_antilag_decay_ms: f("engine_turbo_antilag_decay_ms"),
        supercharger_enabled: c["supercharger_enabled"].as_bool().unwrap(),
        engine_supercharger_whine_gain: f("engine_supercharger_whine_gain"),
        engine_nitrous_hiss_gain: f("engine_nitrous_hiss_gain"),
        engine_gear_whine_gain: f("engine_gear_whine_gain"),
        engine_gear_whine_hz_per_mps: f("engine_gear_whine_hz_per_mps"),
    }
}

fn inputs_of(r: &Value) -> Inputs {
    let b = |k: &str| r[k].as_bool().unwrap();
    Inputs {
        rpm: f64_of(&r["rpm"]),
        throttle: f64_of(&r["throttle"]),
        shift_cut: b("shift_cut"),
        fuel_cut: b("fuel_cut"),
        limiting: b("limiting"),
        boost: f64_of(&r["boost"]),
        turbo_spin: f64_of(&r["turbo_spin"]),
        bov: b("bov"),
        antilag: b("antilag"),
        nitrous_on: b("nitrous_on"),
        nitrous_trigger: b("nitrous_trigger"),
        nitrous_empty: b("nitrous_empty"),
        wheel_speed: f64_of(&r["wheel_speed"]),
    }
}

#[test]
fn synth_matches_godot() {
    let Some(path) = parity::reference("synth.tapn") else {
        println!("skipped: no reference");
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let head_len = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
    let header: Value = serde_json::from_slice(&bytes[4..4 + head_len]).unwrap();
    let mut samples = bytes[4 + head_len..].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap()));
    let mix_rate = f64_of(&header["mix_rate"]);
    let godot_noise = f32s_of_hex(header["noise_table"].as_str().unwrap());

    let mut worst = 0.0f64;
    for case in header["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let cfg = config_of(&case["config"]);
        let phases: Vec<f64> = case["firing_phases"].as_array().unwrap().iter().map(f64_of).collect();
        assert_eq!(cfg.firing_phases(), phases, "{name}: firing phases");

        let mut feed = Feed::new(Synth::new(&cfg, mix_rate));
        let noise = feed.synth.noise_table();
        assert!(
            noise.iter().zip(&godot_noise).all(|(a, b)| a.to_bits() == b.to_bits()),
            "{name}: noise table differs from Godot's"
        );

        let mut index = 0usize;
        let mut first_bad: Option<(usize, f32, f32)> = None;
        let mut case_worst = 0.0f64;
        for block in case["blocks"].as_array().unwrap() {
            let n = block[0].as_u64().unwrap() as usize;
            feed.publish(&inputs_of(&block[1]));
            let mut buf = vec![[0.0f32; 2]; n];
            feed.render(&mut buf, n);
            for frame in buf {
                let expect = samples.next().expect("reference is too short");
                assert_eq!(frame[0], frame[1]);
                let diff = (frame[0] as f64 - expect as f64).abs();
                case_worst = case_worst.max(diff);
                if diff > 1e-5 && first_bad.is_none() {
                    first_bad = Some((index, frame[0], expect));
                }
                index += 1;
            }
        }
        assert_eq!(index as u64, case["frames"].as_u64().unwrap(), "{name}: frame count");
        println!("synth {name}: {index} frames, max abs diff {case_worst:e}");
        worst = worst.max(case_worst);
        assert!(first_bad.is_none(), "{name}: first sample off the 1e-5 bound (index, rust, godot): {first_bad:?}");
    }
    assert!(samples.next().is_none(), "reference has trailing samples");
    println!("synth: worst abs diff {worst:e}");
}
