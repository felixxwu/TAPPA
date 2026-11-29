//! Roadside log piles (`LevelView._log_pile`): the level's `logPiles` list as static log boxes.
use level::Bake;
use physics::statics::{log_pile, StaticBody};
use serde_json::Value;

pub fn bodies(bake: &Bake, level: &Value) -> Vec<StaticBody> {
    let height = |x: f64, z: f64| bake.height(x, z);
    let piles = level["logPiles"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
    piles
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let at = [p["x"].as_f64().unwrap() as f32, p["z"].as_f64().unwrap() as f32];
            let pose = bake.road_pose(at, [0.0, 0.0, -1.0], &height);
            log_pile(i, at, pose.basis, [pose.origin[0], pose.origin[2]], &height).0
        })
        .collect()
}
