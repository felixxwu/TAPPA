//! The frame-rate cap choice: the saved value, else the platform default.

pub const SETTING_KEY: &str = "fps_cap";
pub const UNCAPPED: i64 = 0;
pub const OPTIONS: [i64; 3] = [30, 60, UNCAPPED];

pub fn default_cap(c: &config::Config, mobile_or_web: bool, web: bool, touch: bool) -> i64 {
    let field = if web {
        if touch { "target_fps_web" } else { "target_fps" }
    } else if mobile_or_web {
        "target_fps_mobile"
    } else {
        "target_fps"
    };
    c.i64(field)
}

pub fn resolve(saved: Option<i64>, default: i64) -> i64 {
    saved.unwrap_or(default)
}

pub fn saved_or_default(profile: &crate::profile::Profile, c: &config::Config, touch: bool) -> i64 {
    let (web, mobile) = (cfg!(target_arch = "wasm32"), cfg!(any(target_os = "ios", target_os = "android")));
    resolve(profile.get_setting(SETTING_KEY).and_then(serde_json::Value::as_i64), default_cap(c, mobile || web, web, touch))
}

pub fn wait_ms(cap: i64, since_last_frame_ms: f64) -> f64 {
    if cap <= 0 {
        return 0.0;
    }
    (budget_ms(cap) * FRAME_SLACK - since_last_frame_ms).max(0.0)
}

const FRAME_SLACK: f64 = 0.9;

pub fn budget_ms(cap: i64) -> f64 {
    1000.0 / if cap > 0 { cap as f64 } else { 60.0 }
}

pub fn cost_of(busy_ms: f64, load_ms: f64) -> f64 {
    (busy_ms - load_ms).max(0.0)
}
