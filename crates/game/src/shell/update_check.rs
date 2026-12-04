//! "A newer build is out" check for native builds (`update_check.gd`): version parsing, the prompt decision, and the fetch over the cloud `Transport`.

use crate::cloud::net::{Poller, Req, Transport};

pub const VERSION_URL: &str = "https://felixxwu.github.io/TAPPA/version.json";
pub const RELEASES_URL: &str = "https://github.com/felixxwu/TAPPA/releases/latest";
pub const PLAY_URL: &str = "https://play.google.com/store/apps/details?id=tappa.game";

/// The commit count in a stamped version ("0.61 (b154d5c)" gives 61), or -1 when there is none.
pub fn build_number(version: &str) -> i64 {
    let head = version.trim().split(' ').next().unwrap_or("");
    let tail = head.rsplit('.').next().unwrap_or("");
    match tail.parse::<i64>() {
        Ok(n) if n > 0 => n,
        _ => -1,
    }
}

/// The corner label's text for a raw version string, or "" to hide it.
pub fn display_version(raw: &str) -> String {
    if build_number(raw) > 0 { raw.trim().to_string() } else { String::new() }
}

/// Web is always current and iOS updates through the App Store; headless and unstamped builds skip the check.
pub fn applicable_on(headless: bool, web: bool, ios: bool, build: i64) -> bool {
    !(headless || web || ios) && build > 0
}

pub fn store_url(play: bool) -> &'static str {
    if play { PLAY_URL } else { RELEASES_URL }
}

pub fn store_label(play: bool) -> &'static str {
    if play { "Open Google Play" } else { "Get the update" }
}

/// Prompt only for a build newer than both the running one and the last one dismissed.
pub fn should_prompt(current: i64, latest: i64, dismissed: i64) -> bool {
    current > 0 && latest > 0 && latest > current && latest > dismissed
}

pub fn prompt_body(current: i64, latest: i64) -> String {
    format!("A newer version of TAPPA is available.\n\nYou have build {current} \u{2014} the latest is build {latest}.")
}

/// The `build` field of the published document, number or string; -1 for anything unusable.
pub fn parse_latest(body: &[u8]) -> i64 {
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(body) else { return -1 };
    match json.get("build") {
        Some(serde_json::Value::Number(n)) => n.as_f64().map(|f| f as i64).filter(|&n| n > 0).unwrap_or(-1),
        Some(serde_json::Value::String(s)) => s.trim().parse::<i64>().ok().filter(|&n| n > 0).unwrap_or(-1),
        _ => -1,
    }
}

/// Starts the version request over the app's `Transport`; poll the result with `Check::poll` each frame.
pub struct Check(Poller);

impl Check {
    pub fn start(transport: &dyn Transport, current_build: i64) -> Check {
        let url = format!("{VERSION_URL}?from={current_build}");
        Check(transport.start(Req {
            method: "GET".into(),
            url,
            headers: vec![("Accept".into(), "application/json".into())],
            body: None,
        }))
    }

    /// `None` while waiting; `Some(-1)` on any failure (offline, non-2xx, malformed).
    pub fn poll(&mut self) -> Option<i64> {
        (self.0)().map(|r| match r {
            Ok(reply) if (200..300).contains(&reply.status) => parse_latest(&reply.body),
            _ => -1,
        })
    }
}
