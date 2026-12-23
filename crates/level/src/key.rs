//! The bake's neutral key: a hash of the save with the unbaked parts removed, so the key goes stale exactly when a rebake is needed.

use assets::bytes::sha256;
use config::Config;
use serde_json::Value;
use std::sync::LazyLock;

pub const BAKE_VERSION: i64 = 15;
pub static FLAT_MARGIN: LazyLock<f64> = LazyLock::new(|| Config::defaults().f64("level_road_flat_margin"));
pub static MAX_BEND_DEG: LazyLock<f64> = LazyLock::new(|| Config::defaults().f64("level_road_max_bend_deg"));

const KEY_IGNORES: [&str; 14] = ["coverWebp", "coverKinds", "logPiles", "fences", "spectators", "teleports", "shops", "rallies", "biomeRle", "farms", "farmSites", "plots", "farmCameras", "neutralKey"];

fn parse(save: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(save).map_err(|e| format!("save isn't JSON: {e}"))
}

pub fn keys(save: &[u8]) -> Result<(String, String), String> {
    keys_of(parse(save)?)
}

fn keys_of(mut d: Value) -> Result<(String, String), String> {
    if let Some(o) = d.as_object_mut() {
        for k in KEY_IGNORES {
            o.remove(k);
        }
        o.insert("level_road_flat_margin".into(), (*FLAT_MARGIN).into());
        o.insert("level_road_max_bend_deg".into(), (*MAX_BEND_DEG).into());
    }
    let hash = &sha256(&serde_json::to_vec(&d).map_err(|e| e.to_string())?)[..32];
    Ok((format!("{hash}/v{BAKE_VERSION}"), format!("{hash}-v{BAKE_VERSION}-n1")))
}

pub fn neutral_key(save: &[u8]) -> Result<String, String> {
    keys(save).map(|(_, neutral)| neutral)
}

pub fn level_key(save: &[u8]) -> Result<String, String> {
    let d = parse(save)?;
    if let Some(stamped) = d.get("neutralKey").and_then(Value::as_str) {
        return Ok(stamped.to_string());
    }
    keys_of(d).map(|(_, neutral)| neutral)
}
