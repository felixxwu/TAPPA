//! Engine audio sample generator and its publish/render latch, ported from `engine_audio_synth.gd` and `engine_audio_feed.gd`.
//!
//! Floats are `f64` like GDScript's; the tables and the output buffer are `f32` like Godot's packed arrays.

use std::f64::consts::{PI, TAU};

const RPM_TO_REV_PER_SEC: f64 = 1.0 / 60.0;
const CUT_SMOOTH_RATE: f64 = 1500.0;
const CRACKLE_DECAY: f64 = 0.99;
const DC_BLOCK_R: f64 = 0.995;
const VOICE_TABLE_SIZE: usize = 2048;
const VOICE_LOAD_TABLES: usize = 8;
const WHISTLE_TABLE_SIZE: usize = 1024;
const TURBO_WHISTLE_LEVEL: f64 = 0.5;
const TURBO_TONE_LEVEL: f64 = 0.12;
const TURBO_AIR_LP_HZ: f64 = 1800.0;
const SUPERCHARGER_BELT_HZ_PER_RPM: f64 = 0.12;
const GEAR_WHINE_FADE_MPS: f64 = 5.0;
const ANTILAG_BANG_INTERVAL: f64 = 0.08;
const NITROUS_HISS_LEVEL: f64 = 0.4;
const NITROUS_CRACK_LEVEL: f64 = 0.45;
const NITROUS_HISS_LP_HZ: f64 = 3600.0;
const NITROUS_TAIL_LP_HZ: f64 = 450.0;
const NITROUS_HISS_ATTACK_RATE: f64 = 60.0;
const NITROUS_TAIL_DECAY_MS: f64 = 180.0;
const NITROUS_CRACK_DECAY_MS: f64 = 70.0;
const NITROUS_CRACK_ATTACK_RATE: f64 = 500.0;
pub const NOISE_TABLE_SIZE: usize = 4096;
const NOISE_TABLE_MASK: usize = NOISE_TABLE_SIZE - 1;

fn clampf(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

fn maxf(a: f64, b: f64) -> f64 {
    if a > b {
        a
    } else {
        b
    }
}

fn minf(a: f64, b: f64) -> f64 {
    if a < b {
        a
    } else {
        b
    }
}

fn lerpf(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn fposmod(x: f64, y: f64) -> f64 {
    let mut v = x % y;
    if (v < 0.0 && y > 0.0) || (v > 0.0 && y < 0.0) {
        v += y;
    }
    v + 0.0
}

fn db_to_linear(db: f64) -> f64 {
    libm::exp(db * 0.115_129_254_649_702_28)
}

/// Godot's `RandomPCG` (PCG32, default increment), only what the noise table needs.
struct Pcg {
    state: u64,
    inc: u64,
}

impl Pcg {
    const MULT: u64 = 6_364_136_223_846_793_005;
    const DEFAULT_INC: u64 = 1_442_695_040_888_963_407;

    fn seeded(seed: u64) -> Self {
        let mut p = Pcg { state: 0, inc: (Self::DEFAULT_INC << 1) | 1 };
        p.rand();
        p.state = p.state.wrapping_add(seed);
        p.rand();
        p
    }

    fn rand(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(Self::MULT).wrapping_add(self.inc);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        (xorshifted >> rot) | (xorshifted << (rot.wrapping_neg() & 31))
    }

    fn randf(&mut self) -> f32 {
        let proto = self.rand();
        if proto == 0 {
            return 0.0;
        }
        let sig = (self.rand() | 0x8000_0001) as f32;
        libm::ldexpf(sig, -32 - proto.leading_zeros() as i32)
    }
}

/// The fields of `GameConfig` that `EngineAudioSynth._init` reads.
#[derive(Clone, Debug)]
pub struct SynthConfig {
    pub engine_cylinders: i64,
    pub engine_firing_angles: Vec<f64>,
    pub engine_harmonics: i64,
    pub engine_idle_gain: f64,
    pub engine_noise_level: f64,
    pub engine_volume_db: f64,
    pub engine_master_volume_db: f64,
    pub engine_smoothing_rate: f64,
    pub engine_low_octave_mix: f64,
    pub engine_limiter_cut_level: f64,
    pub engine_limiter_crackle: f64,
    pub engine_soft_clip_drive: f64,
    pub engine_soft_clip_post_gain: f64,
    pub engine_turbo_whistle_gain: f64,
    pub engine_turbo_whistle_freq_min: f64,
    pub engine_turbo_whistle_freq_max: f64,
    pub engine_turbo_whistle_q: f64,
    pub engine_turbo_air_mix: f64,
    pub engine_turbo_bov_gain: f64,
    pub engine_turbo_bov_decay_ms: f64,
    pub engine_turbo_bov_flutter_amount: f64,
    pub engine_turbo_bov_flutter_hz: f64,
    pub engine_turbo_antilag_bang_gain: f64,
    pub engine_turbo_antilag_decay_ms: f64,
    pub supercharger_enabled: bool,
    pub engine_supercharger_whine_gain: f64,
    pub engine_nitrous_hiss_gain: f64,
    pub engine_gear_whine_gain: f64,
    pub engine_gear_whine_hz_per_mps: f64,
}

impl Default for SynthConfig {
    fn default() -> Self {
        SynthConfig {
            engine_cylinders: 4,
            engine_firing_angles: vec![0.0, 180.0, 360.0, 540.0],
            engine_harmonics: 6,
            engine_idle_gain: 1.0,
            engine_noise_level: 0.001,
            engine_volume_db: -6.0,
            engine_master_volume_db: 20.0,
            engine_smoothing_rate: 1000.0,
            engine_low_octave_mix: 0.0,
            engine_limiter_cut_level: 0.18,
            engine_limiter_crackle: 0.015,
            engine_soft_clip_drive: 30.0,
            engine_soft_clip_post_gain: 0.2,
            engine_turbo_whistle_gain: 0.0,
            engine_turbo_whistle_freq_min: 350.0,
            engine_turbo_whistle_freq_max: 2500.0,
            engine_turbo_whistle_q: 2.0,
            engine_turbo_air_mix: 0.45,
            engine_turbo_bov_gain: 0.0,
            engine_turbo_bov_decay_ms: 300.0,
            engine_turbo_bov_flutter_amount: 0.5,
            engine_turbo_bov_flutter_hz: 15.0,
            engine_turbo_antilag_bang_gain: 0.0,
            engine_turbo_antilag_decay_ms: 12.0,
            supercharger_enabled: false,
            engine_supercharger_whine_gain: 0.0,
            engine_nitrous_hiss_gain: 0.02,
            engine_gear_whine_gain: 0.0,
            engine_gear_whine_hz_per_mps: 40.0,
        }
    }
}

impl SynthConfig {
    /// `GameConfig.engine_firing_phases()`.
    pub fn firing_phases(&self) -> Vec<f64> {
        if self.engine_firing_angles.is_empty() {
            let n = self.engine_cylinders.max(1);
            return (0..n).map(|i| i as f64 / n as f64).collect();
        }
        self.engine_firing_angles.iter().map(|a| fposmod(a / 720.0, 1.0)).collect()
    }
}

/// Everything one `fill` call reads besides the frame count. The three one-shot cues (`bov`,
/// `nitrous_trigger`, `nitrous_empty`) are edges: set for one call, then clear.
#[derive(Clone, Copy, Debug, Default)]
pub struct Inputs {
    pub rpm: f64,
    pub throttle: f64,
    pub shift_cut: bool,
    pub fuel_cut: bool,
    pub limiting: bool,
    pub boost: f64,
    pub turbo_spin: f64,
    pub bov: bool,
    pub antilag: bool,
    pub nitrous_on: bool,
    pub nitrous_trigger: bool,
    pub nitrous_empty: bool,
    pub wheel_speed: f64,
}

/// Volume in dB (<= 0) for a car `dist_sq` m squared from the camera: 1/d law beyond `ref_dist`, floored at `floor_db`.
pub fn attenuation_db(dist_sq: f64, ref_dist: f64, floor_db: f64) -> f64 {
    let ref_sq = ref_dist * ref_dist;
    if dist_sq <= ref_sq {
        return 0.0;
    }
    maxf(4.342945 * libm::log(ref_sq / dist_sq), floor_db)
}

pub struct Synth {
    mix_rate: f64,
    idle_gain: f64,
    noise_level: f64,
    master_gain: f64,
    engine_master_gain: f64,
    smooth_rate: f64,
    low_octave_mix: f64,
    cut_level: f64,
    crackle: f64,
    soft_clip_drive: f64,
    soft_clip_post_gain: f64,
    crank_phase: f64,
    crank_phase_low: f64,
    sm_rpm: f64,
    sm_throttle: f64,
    cut_gain: f64,
    prev_crackle_cut: bool,
    crackle_env: f64,
    dc_x_prev: f64,
    dc_y_prev: f64,
    noise_table: Vec<f32>,
    ni_noise: usize,
    ni_crackle: usize,
    ni_whistle: usize,
    ni_bov: usize,
    ni_antilag: usize,
    ni_nitrous: usize,
    voice_bank: Vec<Vec<f32>>,
    turbo_whistle_gain: f64,
    turbo_whistle_freq_min: f64,
    turbo_whistle_freq_max: f64,
    turbo_whistle_q: f64,
    turbo_air_mix: f64,
    svf_ic1: f64,
    svf_ic2: f64,
    air_lp: f64,
    air_lp_coeff: f64,
    turbo_bov_gain: f64,
    bov_decay: f64,
    bov_flutter_amount: f64,
    bov_flutter_hz: f64,
    bov_flutter_phase: f64,
    turbo_antilag_bang_gain: f64,
    antilag_decay: f64,
    supercharger: bool,
    supercharger_whine_gain: f64,
    nitrous_hiss_gain: f64,
    whistle_table: Vec<f32>,
    whine_phase: f64,
    gear_whine_gain: f64,
    gear_whine_hz_per_mps: f64,
    gear_phase: f64,
    bov_env: f64,
    antilag_env: f64,
    antilag_timer: f64,
    prev_bov: bool,
    n2o_hiss: f64,
    n2o_tail: f64,
    n2o_crack: f64,
    n2o_crack_attack: f64,
    n2o_lp: f64,
    n2o_lp_coeff_hi: f64,
    n2o_lp_coeff_lo: f64,
    n2o_tail_decay: f64,
    n2o_crack_decay: f64,
    prev_nitrous: bool,
}

impl Synth {
    pub fn new(cfg: &SynthConfig, mix_rate: f64) -> Self {
        let mut s = Synth {
            mix_rate,
            idle_gain: cfg.engine_idle_gain,
            noise_level: cfg.engine_noise_level,
            master_gain: db_to_linear(cfg.engine_volume_db),
            engine_master_gain: db_to_linear(cfg.engine_master_volume_db),
            smooth_rate: cfg.engine_smoothing_rate,
            low_octave_mix: clampf(cfg.engine_low_octave_mix, 0.0, 1.0),
            cut_level: clampf(cfg.engine_limiter_cut_level, 0.0, 1.0),
            crackle: cfg.engine_limiter_crackle,
            soft_clip_drive: maxf(cfg.engine_soft_clip_drive, 0.001),
            soft_clip_post_gain: cfg.engine_soft_clip_post_gain,
            crank_phase: 0.0,
            crank_phase_low: 0.0,
            sm_rpm: 0.0,
            sm_throttle: 0.0,
            cut_gain: 1.0,
            prev_crackle_cut: false,
            crackle_env: 0.0,
            dc_x_prev: 0.0,
            dc_y_prev: 0.0,
            noise_table: Vec::new(),
            ni_noise: 0,
            ni_crackle: 1013,
            ni_whistle: 2039,
            ni_bov: 3067,
            ni_antilag: 601,
            ni_nitrous: 1523,
            voice_bank: Vec::new(),
            turbo_whistle_gain: cfg.engine_turbo_whistle_gain,
            turbo_whistle_freq_min: cfg.engine_turbo_whistle_freq_min,
            turbo_whistle_freq_max: cfg.engine_turbo_whistle_freq_max,
            turbo_whistle_q: maxf(cfg.engine_turbo_whistle_q, 0.5),
            turbo_air_mix: clampf(cfg.engine_turbo_air_mix, 0.0, 1.0),
            svf_ic1: 0.0,
            svf_ic2: 0.0,
            air_lp: 0.0,
            air_lp_coeff: 1.0 - libm::exp(-TAU * TURBO_AIR_LP_HZ / mix_rate),
            turbo_bov_gain: cfg.engine_turbo_bov_gain,
            bov_decay: decay_factor(cfg.engine_turbo_bov_decay_ms, mix_rate),
            bov_flutter_amount: clampf(cfg.engine_turbo_bov_flutter_amount, 0.0, 1.0),
            bov_flutter_hz: cfg.engine_turbo_bov_flutter_hz,
            bov_flutter_phase: 0.0,
            turbo_antilag_bang_gain: cfg.engine_turbo_antilag_bang_gain,
            antilag_decay: decay_factor(cfg.engine_turbo_antilag_decay_ms, mix_rate),
            supercharger: cfg.supercharger_enabled,
            supercharger_whine_gain: cfg.engine_supercharger_whine_gain,
            nitrous_hiss_gain: cfg.engine_nitrous_hiss_gain,
            whistle_table: Vec::new(),
            whine_phase: 0.0,
            gear_whine_gain: cfg.engine_gear_whine_gain,
            gear_whine_hz_per_mps: cfg.engine_gear_whine_hz_per_mps,
            gear_phase: 0.0,
            bov_env: 0.0,
            antilag_env: 0.0,
            antilag_timer: 0.0,
            prev_bov: false,
            n2o_hiss: 0.0,
            n2o_tail: 0.0,
            n2o_crack: 0.0,
            n2o_crack_attack: 0.0,
            n2o_lp: 0.0,
            n2o_lp_coeff_hi: 1.0 - libm::exp(-TAU * NITROUS_HISS_LP_HZ / mix_rate),
            n2o_lp_coeff_lo: 1.0 - libm::exp(-TAU * NITROUS_TAIL_LP_HZ / mix_rate),
            n2o_tail_decay: decay_factor(NITROUS_TAIL_DECAY_MS, mix_rate),
            n2o_crack_decay: decay_factor(NITROUS_CRACK_DECAY_MS, mix_rate),
            prev_nitrous: false,
        };
        s.build_whistle_table();
        let mut rng = Pcg::seeded(1);
        s.noise_table = (0..NOISE_TABLE_SIZE).map(|_| (rng.randf() as f64 * 2.0 - 1.0) as f32).collect();
        s.build_voice_bank(&cfg.firing_phases(), cfg.engine_harmonics.max(0) as usize);
        s
    }

    pub fn noise_table(&self) -> &[f32] {
        &self.noise_table
    }

    pub fn fill(&mut self, buffer: &mut [[f32; 2]], n_frames: usize, inp: &Inputs) {
        let dt = 1.0 / self.mix_rate;
        let smooth = clampf(self.smooth_rate * dt, 0.0, 1.0);
        let target_throttle = if inp.shift_cut { 0.0 } else { clampf(inp.throttle, 0.0, 1.0) };
        let cut = if inp.shift_cut { 0.8 } else { 1.0 };
        let cut_target = if inp.fuel_cut { self.cut_level } else { 1.0 };
        let cut_smooth = clampf(CUT_SMOOTH_RATE * dt, 0.0, 1.0);
        if inp.limiting && !self.prev_crackle_cut {
            self.crackle_env = self.crackle;
        }
        self.prev_crackle_cut = inp.limiting;
        if inp.throttle > 0.1 && !inp.shift_cut {
            self.bov_env = 0.0;
        }
        if inp.bov && !self.prev_bov {
            self.bov_env = self.turbo_bov_gain * clampf(inp.boost, 0.0, 1.0);
            self.bov_flutter_phase = 0.0;
        }
        self.prev_bov = inp.bov;
        let n2o_attack = clampf(NITROUS_HISS_ATTACK_RATE * dt, 0.0, 1.0);
        let n2o_crack_attack = clampf(NITROUS_CRACK_ATTACK_RATE * dt, 0.0, 1.0);
        if inp.nitrous_trigger {
            self.n2o_crack = NITROUS_CRACK_LEVEL;
            self.n2o_crack_attack = 0.0;
        }
        if inp.nitrous_empty || (self.prev_nitrous && !inp.nitrous_on) {
            self.n2o_tail = maxf(self.n2o_tail, if inp.nitrous_empty { 1.0 } else { self.n2o_hiss });
            self.n2o_hiss = 0.0;
        }
        self.prev_nitrous = inp.nitrous_on;
        let n2o_active =
            inp.nitrous_on || self.n2o_hiss > 0.0001 || self.n2o_tail > 0.0001 || self.n2o_crack > 0.0001;
        let n2o_level = self.nitrous_hiss_gain * NITROUS_HISS_LEVEL;
        let n2o_crack_gain = self.nitrous_hiss_gain;
        let n2o_lp_span = self.n2o_lp_coeff_hi - self.n2o_lp_coeff_lo;
        let whistle_active = self.turbo_whistle_gain != 0.0 && inp.boost > 0.0;
        let gear_speed = inp.wheel_speed.abs();
        let gear_hz = gear_speed * self.gear_whine_hz_per_mps;
        let gear_level =
            self.gear_whine_gain * TURBO_TONE_LEVEL * minf(gear_speed / GEAR_WHINE_FADE_MPS, 1.0);
        let (mut svf_a1, mut svf_a2, mut svf_a3, mut svf_k) = (0.0, 0.0, 0.0, 0.0);
        if whistle_active {
            let fc = lerpf(
                self.turbo_whistle_freq_min,
                self.turbo_whistle_freq_max,
                clampf(inp.turbo_spin, 0.0, 1.0),
            );
            let g = libm::tan(PI * fc / self.mix_rate);
            svf_k = 1.0 / self.turbo_whistle_q;
            svf_a1 = 1.0 / (1.0 + g * (g + svf_k));
            svf_a2 = g * svf_a1;
            svf_a3 = g * svf_a2;
        }
        for out in buffer.iter_mut().take(n_frames) {
            self.sm_rpm = lerpf(self.sm_rpm, inp.rpm, smooth);
            self.sm_throttle = lerpf(self.sm_throttle, target_throttle, smooth);
            self.cut_gain = lerpf(self.cut_gain, cut_target, cut_smooth);
            self.crackle_env *= CRACKLE_DECAY;
            let cycles_per_sec = self.sm_rpm * RPM_TO_REV_PER_SEC * 0.5;
            self.crank_phase = fposmod(self.crank_phase + cycles_per_sec * dt, 1.0);
            self.crank_phase_low = fposmod(self.crank_phase_low + cycles_per_sec * 0.5 * dt, 1.0);
            let mut sample = self.read_voice(self.crank_phase, self.sm_throttle);
            if self.low_octave_mix > 0.0 {
                let low = self.read_voice(self.crank_phase_low, self.sm_throttle);
                sample = lerpf(sample, low, self.low_octave_mix);
            }
            let mut voice = sample * self.master_gain * self.cut_gain;
            let mut noise = 0.0;
            if self.noise_level != 0.0 {
                self.ni_noise = (self.ni_noise + 1) & NOISE_TABLE_MASK;
                noise = self.noise_table[self.ni_noise] as f64
                    * self.noise_level
                    * (0.2 + 0.8 * self.sm_throttle);
            }
            if self.crackle_env > 0.0 {
                self.ni_crackle = (self.ni_crackle + 3) & NOISE_TABLE_MASK;
                noise += self.noise_table[self.ni_crackle] as f64 * self.crackle_env;
            }
            if whistle_active {
                self.ni_whistle = (self.ni_whistle + 5) & NOISE_TABLE_MASK;
                let wn = self.noise_table[self.ni_whistle] as f64;
                let v3 = wn - self.svf_ic2;
                let v1 = svf_a1 * self.svf_ic1 + svf_a2 * v3;
                let v2 = self.svf_ic2 + svf_a2 * self.svf_ic1 + svf_a3 * v3;
                self.svf_ic1 = 2.0 * v1 - self.svf_ic1;
                self.svf_ic2 = 2.0 * v2 - self.svf_ic2;
                self.air_lp += self.air_lp_coeff * (wn - self.air_lp);
                let spool = lerpf(v1 * svf_k, self.air_lp, self.turbo_air_mix);
                voice += spool * inp.boost * self.turbo_whistle_gain * TURBO_WHISTLE_LEVEL;
            }
            if self.supercharger && self.supercharger_whine_gain != 0.0 {
                let whine_hz = self.sm_rpm * SUPERCHARGER_BELT_HZ_PER_RPM;
                self.whine_phase = fposmod(self.whine_phase + whine_hz * dt, 1.0);
                voice += self.read_whistle(self.whine_phase)
                    * (0.3 + 0.7 * self.sm_throttle)
                    * self.supercharger_whine_gain
                    * TURBO_TONE_LEVEL;
            }
            if gear_level != 0.0 {
                self.gear_phase = fposmod(self.gear_phase + gear_hz * dt, 1.0);
                voice += self.read_whistle(self.gear_phase) * (0.5 + 0.5 * self.sm_throttle) * gear_level;
            }
            self.bov_env *= self.bov_decay;
            let mut bov_lfo = 1.0;
            if self.bov_flutter_amount > 0.0 && self.bov_env > 0.0 {
                self.bov_flutter_phase = fposmod(self.bov_flutter_phase + self.bov_flutter_hz * dt, 1.0);
                bov_lfo = 1.0
                    - self.bov_flutter_amount * (0.5 + 0.5 * libm::sin(TAU * self.bov_flutter_phase));
            }
            if self.bov_env > 0.0 {
                self.ni_bov = (self.ni_bov + 7) & NOISE_TABLE_MASK;
                noise += self.noise_table[self.ni_bov] as f64 * self.bov_env * bov_lfo;
            }
            if inp.antilag {
                self.antilag_timer -= dt;
                if self.antilag_timer <= 0.0 {
                    self.antilag_env = self.turbo_antilag_bang_gain;
                    self.antilag_timer = ANTILAG_BANG_INTERVAL;
                }
            }
            self.antilag_env *= self.antilag_decay;
            if self.antilag_env > 0.0 {
                self.ni_antilag = (self.ni_antilag + 11) & NOISE_TABLE_MASK;
                noise += self.noise_table[self.ni_antilag] as f64 * self.antilag_env;
            }
            if n2o_active {
                if inp.nitrous_on {
                    self.n2o_hiss = lerpf(self.n2o_hiss, 1.0, n2o_attack);
                }
                self.n2o_tail *= self.n2o_tail_decay;
                self.n2o_crack *= self.n2o_crack_decay;
                let n2o_amp = self.n2o_hiss + self.n2o_tail;
                if n2o_amp > 0.0001 || self.n2o_crack > 0.0001 {
                    self.ni_nitrous = (self.ni_nitrous + 13) & NOISE_TABLE_MASK;
                    let nn = self.noise_table[self.ni_nitrous] as f64;
                    let bright = minf(n2o_amp, 1.0);
                    self.n2o_lp += (self.n2o_lp_coeff_lo + n2o_lp_span * bright) * (nn - self.n2o_lp);
                    noise += self.n2o_lp * n2o_amp * n2o_level;
                    if self.n2o_crack > 0.0001 {
                        self.n2o_crack_attack = lerpf(self.n2o_crack_attack, 1.0, n2o_crack_attack);
                        noise += nn * self.n2o_crack * self.n2o_crack_attack * n2o_crack_gain;
                    }
                }
            }
            let env = lerpf(self.idle_gain, 1.0, self.sm_throttle) * cut;
            let combined = (voice + noise) * env;
            let blocked = combined - self.dc_x_prev + DC_BLOCK_R * self.dc_y_prev;
            self.dc_x_prev = combined;
            self.dc_y_prev = blocked;
            sample = clampf(self.soft_clip(blocked) * self.engine_master_gain, -1.0, 1.0);
            *out = [sample as f32; 2];
        }
    }

    pub fn soft_clip(&self, x: f64) -> f64 {
        let shaped = libm::sin((PI * 0.5) * clampf(x * self.soft_clip_drive, -1.0, 1.0));
        clampf(shaped * self.soft_clip_post_gain, -1.0, 1.0)
    }

    fn build_voice_bank(&mut self, firing_phases: &[f64], harmonics: usize) {
        self.voice_bank = (0..VOICE_LOAD_TABLES)
            .map(|k| {
                let load = k as f64 / (VOICE_LOAD_TABLES - 1) as f64;
                (0..VOICE_TABLE_SIZE)
                    .map(|i| voice(i as f64 / VOICE_TABLE_SIZE as f64, load, firing_phases, harmonics) as f32)
                    .collect()
            })
            .collect();
    }

    fn build_whistle_table(&mut self) {
        self.whistle_table = (0..WHISTLE_TABLE_SIZE)
            .map(|i| {
                let ph = TAU * i as f64 / WHISTLE_TABLE_SIZE as f64;
                (0.8 * libm::sin(ph) + 0.2 * libm::sin(2.0 * ph)) as f32
            })
            .collect();
    }

    fn read_whistle(&self, phase: f64) -> f64 {
        let p = phase * WHISTLE_TABLE_SIZE as f64;
        let i0 = (p as usize) % WHISTLE_TABLE_SIZE;
        let i1 = (i0 + 1) % WHISTLE_TABLE_SIZE;
        lerpf(self.whistle_table[i0] as f64, self.whistle_table[i1] as f64, p - libm::floor(p))
    }

    fn read_voice(&self, phase: f64, load: f64) -> f64 {
        let lf = clampf(load, 0.0, 1.0) * (VOICE_LOAD_TABLES - 1) as f64;
        let k0 = lf as usize;
        let k1 = (k0 + 1).min(VOICE_LOAD_TABLES - 1);
        let kfrac = lf - k0 as f64;
        let p = phase * VOICE_TABLE_SIZE as f64;
        let i0 = (p as usize).min(VOICE_TABLE_SIZE - 1);
        let i1 = (i0 + 1) % VOICE_TABLE_SIZE;
        let pfrac = p - i0 as f64;
        let (t0, t1) = (&self.voice_bank[k0], &self.voice_bank[k1]);
        let v0 = lerpf(t0[i0] as f64, t0[i1] as f64, pfrac);
        let v1 = lerpf(t1[i0] as f64, t1[i1] as f64, pfrac);
        lerpf(v0, v1, kfrac)
    }
}

fn decay_factor(decay_ms: f64, mix_rate: f64) -> f64 {
    let tau_samples = maxf(decay_ms / 1000.0 * mix_rate, 1.0);
    libm::exp(-1.0 / tau_samples)
}

fn voice(phase: f64, load_factor: f64, firing_phases: &[f64], harmonics: usize) -> f64 {
    let base = 0.6 + 0.4 * load_factor;
    let weights: Vec<f64> = (1..=harmonics).map(|h| libm::pow(base, h as f64) / h as f64).collect();
    let mut out = 0.0;
    for fp in firing_phases {
        let d = fposmod(phase - fp, 1.0);
        let window = libm::exp(-d * 18.0);
        let local = d * TAU;
        let mut pulse = 0.0;
        for h in 1..=harmonics {
            pulse += libm::sin(local * h as f64) * weights[h - 1];
        }
        out += pulse * window;
    }
    out / firing_phases.len().max(1) as f64
}

/// Hands the latest engine state to the synth. One-shot cues are counted so each fires on exactly one render.
pub struct Feed {
    pub synth: Synth,
    latest: Inputs,
    silent: bool,
    bov_seq: u64,
    trigger_seq: u64,
    empty_seq: u64,
    bov_seen: u64,
    trigger_seen: u64,
    empty_seen: u64,
}

impl Feed {
    pub fn new(synth: Synth) -> Self {
        Feed {
            synth,
            latest: Inputs::default(),
            silent: false,
            bov_seq: 0,
            trigger_seq: 0,
            empty_seq: 0,
            bov_seen: 0,
            trigger_seen: 0,
            empty_seen: 0,
        }
    }

    pub fn publish(&mut self, inp: &Inputs) {
        self.latest = *inp;
        self.silent = false;
        self.bov_seq += inp.bov as u64;
        self.trigger_seq += inp.nitrous_trigger as u64;
        self.empty_seq += inp.nitrous_empty as u64;
    }

    pub fn set_silent(&mut self, silent: bool) {
        self.silent = silent;
    }

    pub fn render(&mut self, buffer: &mut [[f32; 2]], n: usize) {
        if self.silent {
            buffer.iter_mut().for_each(|f| *f = [0.0; 2]);
            return;
        }
        let mut inp = self.latest;
        inp.bov = self.bov_seq != self.bov_seen;
        inp.nitrous_trigger = self.trigger_seq != self.trigger_seen;
        inp.nitrous_empty = self.empty_seq != self.empty_seen;
        self.bov_seen = self.bov_seq;
        self.trigger_seen = self.trigger_seq;
        self.empty_seen = self.empty_seq;
        self.synth.fill(buffer, n, &inp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 22050.0;

    fn clean() -> SynthConfig {
        SynthConfig { engine_noise_level: 0.0, engine_limiter_crackle: 0.0, ..Default::default() }
    }

    fn run(s: &mut Synth, n: usize, inp: &Inputs) -> Vec<f32> {
        let mut buf = vec![[0.0f32; 2]; n];
        s.fill(&mut buf, n, inp);
        buf.iter().map(|f| f[0]).collect()
    }

    fn rms(v: &[f32]) -> f64 {
        (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    }

    fn revving() -> Inputs {
        Inputs { rpm: 3000.0, throttle: 1.0, ..Default::default() }
    }

    #[test]
    fn firing_phases_follow_angles_or_cylinders() {
        let cfg = SynthConfig { engine_firing_angles: vec![], engine_cylinders: 4, ..Default::default() };
        assert_eq!(cfg.firing_phases(), vec![0.0, 0.25, 0.5, 0.75]);
        let cfg = SynthConfig { engine_firing_angles: vec![0.0, 90.0, 810.0], ..Default::default() };
        assert_eq!(cfg.firing_phases(), vec![0.0, 0.125, 0.125]);
    }

    #[test]
    fn same_inputs_give_identical_samples() {
        let a = run(&mut Synth::new(&SynthConfig::default(), RATE), 2048, &revving());
        let b = run(&mut Synth::new(&SynthConfig::default(), RATE), 2048, &revving());
        assert_eq!(a, b);
    }

    #[test]
    fn output_is_audible_and_within_rails() {
        let out = run(&mut Synth::new(&clean(), RATE), 4096, &revving());
        assert!(rms(&out) > 0.01);
        assert!(out.iter().all(|x| x.abs() <= 1.0));
    }

    #[test]
    fn noise_table_is_in_range() {
        let s = Synth::new(&SynthConfig::default(), RATE);
        assert_eq!(s.noise_table().len(), NOISE_TABLE_SIZE);
        assert!(s.noise_table().iter().all(|x| (-1.0..=1.0).contains(x)));
    }

    #[test]
    fn fuel_cut_ducks_the_voice() {
        let mut open = Synth::new(&clean(), RATE);
        let mut cut = Synth::new(&clean(), RATE);
        let a = run(&mut open, 8192, &revving());
        let b = run(&mut cut, 8192, &Inputs { fuel_cut: true, ..revving() });
        assert!(rms(&b[4096..]) < rms(&a[4096..]));
    }

    #[test]
    fn blow_off_adds_sound_after_lift() {
        let cfg = SynthConfig { engine_turbo_bov_gain: 1.0, engine_noise_level: 0.0, ..Default::default() };
        let lift = Inputs { rpm: 3000.0, throttle: 0.0, boost: 1.0, ..Default::default() };
        let mut quiet = Synth::new(&cfg, RATE);
        let mut vent = Synth::new(&cfg, RATE);
        let a = run(&mut quiet, 2048, &lift);
        let b = run(&mut vent, 2048, &Inputs { bov: true, ..lift });
        assert_ne!(a, b);
    }

    #[test]
    fn silent_nitrous_stays_silent_until_delivering() {
        let cfg = SynthConfig { engine_nitrous_hiss_gain: 1.0, ..clean() };
        let idle = Inputs { rpm: 1000.0, ..Default::default() };
        let mut plain = Synth::new(&cfg, RATE);
        let mut spraying = Synth::new(&cfg, RATE);
        let a = run(&mut plain, 2048, &idle);
        let b = run(&mut spraying, 2048, &Inputs { nitrous_on: true, ..idle });
        assert_ne!(a, b);
    }

    #[test]
    fn attenuation_is_zero_inside_ref_and_floors_far_away() {
        assert_eq!(attenuation_db(0.0, 8.0, -60.0), 0.0);
        assert_eq!(attenuation_db(64.0, 8.0, -60.0), 0.0);
        let near = attenuation_db(16.0 * 16.0, 8.0, -60.0);
        assert!((near + 6.0206).abs() < 0.01);
        assert_eq!(attenuation_db(1.0e12, 8.0, -60.0), -60.0);
    }

    #[test]
    fn feed_fires_a_blow_off_once() {
        let cfg = SynthConfig { engine_turbo_bov_gain: 1.0, engine_noise_level: 0.0, ..Default::default() };
        let lift = Inputs { rpm: 3000.0, boost: 1.0, ..Default::default() };
        let mut feed = Feed::new(Synth::new(&cfg, RATE));
        let mut reference = Synth::new(&cfg, RATE);
        feed.publish(&Inputs { bov: true, ..lift });
        let mut first = vec![[0.0f32; 2]; 512];
        let mut second = vec![[0.0f32; 2]; 512];
        feed.render(&mut first, 512);
        feed.render(&mut second, 512);
        let mut r1 = vec![[0.0f32; 2]; 512];
        let mut r2 = vec![[0.0f32; 2]; 512];
        reference.fill(&mut r1, 512, &Inputs { bov: true, ..lift });
        reference.fill(&mut r2, 512, &lift);
        assert_eq!(first, r1);
        assert_eq!(second, r2);
    }

    #[test]
    fn feed_silent_renders_zeros_and_keeps_cues_pending() {
        let cfg = SynthConfig { engine_turbo_bov_gain: 1.0, ..Default::default() };
        let mut feed = Feed::new(Synth::new(&cfg, RATE));
        feed.publish(&Inputs { rpm: 3000.0, boost: 1.0, bov: true, ..Default::default() });
        feed.set_silent(true);
        let mut buf = vec![[1.0f32; 2]; 64];
        feed.render(&mut buf, 64);
        assert!(buf.iter().all(|f| *f == [0.0; 2]));
        assert_eq!(feed.bov_seq, feed.bov_seen + 1);
    }
}
