//! The bake's neutral key: a hash of the save with the unbaked parts removed, so the key goes stale exactly when a rebake is needed.

use crate::build::BAKE_VERSION;
use assets::manifest::sha256;
use serde_json::Value;

const KEY_IGNORES: [&str; 13] = ["coverWebp", "coverKinds", "logPiles", "fences", "spectators", "teleports", "shops", "rallies", "biomeRle", "farms", "farmSites", "plots", "farmCameras"];

/// (source key, neutral key) for a level save's bytes; the neutral key is the name the `.bake.bin` is published under.
pub fn keys(save: &[u8]) -> Result<(String, String), String> {
    let mut d: Value = serde_json::from_slice(save).map_err(|e| format!("save isn't JSON: {e}"))?;
    if let Some(o) = d.as_object_mut() {
        for k in KEY_IGNORES {
            o.remove(k);
        }
        o.insert("level_road_flat_margin".into(), (*crate::ground::FLAT_MARGIN).into());
    }
    let hash = &sha256(&serde_json::to_vec(&d).map_err(|e| e.to_string())?)[..32];
    Ok((format!("{hash}/v{BAKE_VERSION}"), format!("{hash}-v{BAKE_VERSION}-n1")))
}
