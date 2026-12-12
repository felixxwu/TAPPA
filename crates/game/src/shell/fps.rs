//! The frame-rate cap choice: the saved value, else the platform default.

pub const SETTING_KEY: &str = "fps_cap";
pub const UNCAPPED: i64 = 0;
pub const AUTO: i64 = -1;
pub const OPTIONS: [i64; 4] = [AUTO, 30, 60, UNCAPPED];
pub const AUTO_FALLBACK: i64 = 60;

pub fn resolve_auto(cap: i64, monitor_millihertz: Option<u32>) -> i64 {
    if cap != AUTO {
        return cap;
    }
    monitor_millihertz.map_or(AUTO_FALLBACK, |mhz| ((mhz as f64 / 1000.0).floor() as i64).max(24))
}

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
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(cap) = std::env::var("TAPPA_FPS_CAP").ok().and_then(|v| v.parse::<i64>().ok()) {
        return cap;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_follows_the_monitor_rounded_down_and_every_other_choice_is_left_alone() {
        assert_eq!(resolve_auto(AUTO, Some(59_940)), 59);
        assert_eq!(resolve_auto(AUTO, Some(144_000)), 144);
        assert_eq!(resolve_auto(AUTO, Some(165_001)), 165);
        assert_eq!(resolve_auto(AUTO, None), AUTO_FALLBACK);
        for cap in [30, 60, UNCAPPED] {
            assert_eq!(resolve_auto(cap, Some(144_000)), cap);
        }
    }

    #[test]
    fn auto_never_resolves_to_uncapped_or_a_silly_rate() {
        for mhz in [0, 1, 500, 59_940, 360_000] {
            assert!(resolve_auto(AUTO, Some(mhz)) >= 24);
        }
    }
}
