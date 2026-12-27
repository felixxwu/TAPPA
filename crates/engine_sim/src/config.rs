//! The slice of `config::Config` the engine reads, as a plain struct the engine owns a copy of.

pub fn num(config: &serde_json::Value, key: &str) -> f64 {
    config[key].as_f64().unwrap_or_else(|| panic!("config key {key} missing"))
}

#[derive(Clone, Debug)]
pub struct EngineConfig {
    pub idle_rpm: f64,
    pub redline_rpm: f64,
    pub peak_torque: f64,
    pub peak_torque_rpm: f64,
    pub gear_ratios: Vec<f64>,
    pub reverse_ratio: f64,
    pub final_drive: f64,
    pub wheel_radius: f64,
    pub auto_gearbox: bool,
    pub shift_time: f64,
    pub shift_hysteresis: f64,
    pub upshift_redline_fraction: f64,
    pub engine_inertia: f64,
    pub axle_inertia: f64,
    pub clutch_max_torque: f64,
    pub clutch_engage_speed: f64,
    pub engine_friction_base: f64,
    pub engine_friction_slope: f64,
    pub rev_limiter_cut_time: f64,
    pub global_torque_scale: f64,
    pub turbo_enabled: bool,
    pub turbo_inertia: f64,
    pub turbo_omega_ref: f64,
    pub turbo_boost_gain: f64,
    pub turbo_boost_response: f64,
    pub turbo_parasitic_friction: f64,
    pub turbo_drive_gain: f64,
    pub turbo_drag_coef: f64,
    pub turbo_antilag: bool,
    pub turbo_antilag_drive: f64,
    pub supercharger_boost_gain: f64,
    pub supercharger_rpm_ref: f64,
    pub supercharger_parasitic_coef: f64,
    pub nitrous_boost_gain: f64,
    pub nitrous_tank_seconds: f64,
    pub nitrous_unlimited: bool,
    pub nitrous_heatless: bool,
    pub damage_misfire_rate_max: f64,
    pub damage_misfire_load_bias: f64,
    pub damage_misfire_duration_min: f64,
    pub damage_misfire_duration_max: f64,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            idle_rpm: 900.0,
            redline_rpm: 8000.0,
            peak_torque: 211.6,
            peak_torque_rpm: 4500.0,
            gear_ratios: vec![6.0, 4.0, 2.9, 2.4, 2.0],
            reverse_ratio: 6.0,
            final_drive: 3.0,
            wheel_radius: 0.35,
            auto_gearbox: true,
            shift_time: 0.25,
            shift_hysteresis: 0.15,
            upshift_redline_fraction: 0.7,
            engine_inertia: 0.15,
            axle_inertia: 2.645,
            clutch_max_torque: 100000.0,
            clutch_engage_speed: 4.0,
            engine_friction_base: 20.0,
            engine_friction_slope: 1.0,
            rev_limiter_cut_time: 0.07,
            global_torque_scale: 1.0,
            turbo_enabled: false,
            turbo_inertia: 1.0e-2,
            turbo_omega_ref: 12000.0,
            turbo_boost_gain: 0.0,
            turbo_boost_response: 3.0,
            turbo_parasitic_friction: 0.0,
            turbo_drive_gain: 0.024,
            turbo_drag_coef: 1.0e-6,
            turbo_antilag: false,
            turbo_antilag_drive: 0.0,
            supercharger_boost_gain: 0.0,
            supercharger_rpm_ref: 4000.0,
            supercharger_parasitic_coef: 0.0,
            nitrous_boost_gain: 0.0,
            nitrous_tank_seconds: 0.0,
            nitrous_unlimited: false,
            nitrous_heatless: false,
            damage_misfire_rate_max: 6.0,
            damage_misfire_load_bias: 0.35,
            damage_misfire_duration_min: 0.04,
            damage_misfire_duration_max: 0.16,
        }
    }
}

impl EngineConfig {
    pub fn has_supercharger_physics(&self) -> bool {
        self.supercharger_boost_gain > 0.0
    }

    pub fn has_forced_induction(&self) -> bool {
        self.turbo_enabled || self.has_supercharger_physics()
    }

    pub fn has_nitrous(&self) -> bool {
        self.nitrous_boost_gain > 0.0 && self.nitrous_tank_seconds > 0.0
    }
}
