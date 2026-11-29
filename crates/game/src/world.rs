//! The level's static solid scenery as physics bodies: buildings, shops, log piles and the wall round the map's edge.
use level::Bake;
use physics::statics::{self, StaticBody};
use serde_json::Value;

/// Everything solid that isn't trees, fences or bushes, in the order the Godot level adds it (buildings and shops, then piles, then the edge wall). `buildings_bin` is the level's `.buildings.bin`.
pub fn scenery(bake: &Bake, level: &Value, buildings_bin: &[u8]) -> Result<Vec<StaticBody>, String> {
    let height = |x: f64, z: f64| bake.height(x, z);
    let mut out = Vec::new();
    for b in assets::buildings::parse_bin(buildings_bin)? {
        let h = &b.head;
        let f = |k: &str| h[k].as_f64().ok_or_else(|| format!("building has no {k}"));
        match h["kind"].as_str().unwrap_or("") {
            "shop" => {
                let bx: Vec<f32> = h["box"].as_array().ok_or("shop has no box")?.iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect();
                out.push(statics::shop(f("x")?, f("z")?, f("yaw")?, [bx[0], bx[1], bx[2], bx[3], bx[4]], &height));
            }
            "start_line" => {}
            _ => {
                let top = b.p.chunks(3).map(|v| v[1]).fold(0.0f32, f32::max);
                out.push(statics::building(f("x")?, f("z")?, f("rot")?, f("L")?, f("W")?, top, &height));
            }
        }
    }
    out.extend(crate::log_piles::bodies(bake, level));
    out.push(statics::edge_wall(bake.raw.size as f32));
    Ok(out)
}
