//! The one-shot sounds of `config/catalogue/sounds.json`, read once, and which of them the countdown calls for.

use config::{Catalogue, Value};
use std::sync::LazyLock;
use synth::shot::Shot;

static SOUNDS: LazyLock<Vec<(String, Shot)>> = LazyLock::new(|| read(&Catalogue::authored().sounds).expect("config/catalogue/sounds.json"));

pub fn read(rows: &[Value]) -> Result<Vec<(String, Shot)>, String> {
    let sound = |row: &Value| {
        let json = row.to_json();
        let id = json["id"].as_str().ok_or_else(|| format!("a sound has no id: {json}"))?;
        let shot = Shot::read(|field| json.pointer(&format!("/{field}")).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32);
        if shot.gain > 0.0 {
            Ok((id.to_string(), shot))
        } else {
            Err(format!("sound {id} needs a gain above 0 to be heard"))
        }
    };
    rows.iter().map(sound).collect()
}

pub fn shot(id: &str) -> Option<Shot> {
    SOUNDS.iter().find(|s| s.0 == id).map(|s| s.1)
}

pub fn countdown_sound(before_s: f64, after_s: f64, full_s: f64) -> Option<&'static str> {
    if before_s <= 0.0 {
        None
    } else if after_s <= 0.0 {
        Some("go")
    } else {
        (before_s == full_s || before_s.ceil() != after_s.ceil()).then_some("countdown")
    }
}
