//! Roadside log piles: the level's `logPiles` list, stood beside the nearest road and made solid.
use level::Bake;
use physics::statics::{log_pile, StaticBody};
use props::{LogPile, RoadPoint};
use serde_json::Value;

pub fn piles(bake: &Bake, level: &Value) -> Vec<LogPile> {
    let height = |x: f64, z: f64| bake.height(x, z);
    let list = level["logPiles"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
    list.iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let at = [p["x"].as_f64()? as f32, p["z"].as_f64()? as f32];
            let pose = bake.road_pose(at, [0.0, 0.0, -1.0], &height);
            Some(LogPile::beside_road(i, at, &RoadPoint { xz: [pose.origin[0], pose.origin[2]], basis: pose.basis }, &height))
        })
        .collect()
}

pub fn bodies(bake: &Bake, level: &Value) -> Vec<StaticBody> {
    piles(bake, level).iter().map(log_pile).collect()
}
