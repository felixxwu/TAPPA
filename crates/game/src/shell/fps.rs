//! The frame-rate cap choice (`fps_setting.gd`): the saved value, else the platform default.

pub const SETTING_KEY: &str = "fps_cap";
pub const UNCAPPED: i64 = 0;
pub const OPTIONS: [i64; 3] = [30, 60, UNCAPPED];

/// Config's cap for this platform: web gives touch its own cap, native mobile has one, else desktop.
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

/// Milliseconds one frame may take under `cap` (0 means a 60 fps budget).
pub fn budget_ms(cap: i64) -> f64 {
    1000.0 / if cap > 0 { cap as f64 } else { 60.0 }
}

/// Main-thread cost of a frame once its loading work is taken out.
pub fn cost_of(busy_ms: f64, load_ms: f64) -> f64 {
    (busy_ms - load_ms).max(0.0)
}
