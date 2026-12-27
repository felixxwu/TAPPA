//! Look-only game state: what one frame shows, saved as JSON (F9) and drawn again natively (`--state=`) or on web (`?state=`).

use crate::game_loop::{self, GameFiles, Level};
use crate::viewer::{self, Paths, World};
use gdcompat::{Basis, Transform3D, Vec3};
use game::Game;
use render::Gpu;
use serde_json::Value;

pub fn xf_to_list(t: &Transform3D) -> [f32; 12] {
    let (x, y, z, o) = (t.basis.column(0), t.basis.column(1), t.basis.column(2), t.origin);
    [x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z, o.x, o.y, o.z]
}

pub fn xf_from_list(f: &[f32; 12]) -> Transform3D {
    let v = |i: usize| Vec3::new(f[i], f[i + 1], f[i + 2]);
    Transform3D::new(Basis::from_columns(v(0), v(3), v(6)), v(9))
}

fn floats<const N: usize>(v: &Value) -> Result<[f32; N], String> {
    let list: Vec<f32> = v.as_array().into_iter().flatten().filter_map(|n| n.as_f64().map(|n| n as f32)).collect();
    list.try_into().map_err(|_| format!("state: expected {N} numbers, got {v}"))
}

pub struct Frozen {
    pub wheels: Vec<([f32; 3], f32, f32, f32)>,
    pub crowd: Vec<Vec<f32>>,
    pub yard_hidden: Vec<bool>,
    pub seconds: f32,
}

pub fn apply(world: &mut World, game: &mut Game, state: &Value) -> Result<(), String> {
    let pose = xf_from_list(&floats(&state["car_pose"])?);
    let camera: [f32; 15] = floats(&state["camera"])?;
    game.replay = None;
    game.pose_feed = false;
    let facing = pose.basis.column(2);
    game.place_car_at(pose.origin.x as f64, pose.origin.z as f64, facing.x.atan2(facing.z));
    for _ in 0..180 {
        game.tick(&game::TickInput::default());
    }
    if let Some(weather) = state["weather"].as_str().filter(|w| !w.is_empty()) {
        game.systems.forced_weather = weather.to_string();
        game.show_weather(weather);
    }
    game.tick_no = state["tick"].as_i64().unwrap_or(0);
    game.car.vehicle.transform = pose;
    game.car.vehicle.linear_velocity = Vec3::ZERO;
    game.car.brake_lamp = state["brake"].as_f64().unwrap_or(0.0);
    let dents: Vec<f32> = state["dents"].as_array().into_iter().flatten().filter_map(|v| v.as_f64().map(|v| v as f32)).collect();
    let physics::car::Car { damage, dcfg, .. } = &mut game.car;
    damage.load_dents(&dents, dcfg);
    let mut felled = Vec::new();
    for tree in state["felled"].as_array().into_iter().flatten() {
        let id = tree[0].as_u64().ok_or_else(|| format!("state felled: bad tree id {}", tree[0]))?;
        felled.push((id as u32, xf_from_list(&floats(&tree[1])?)));
    }
    game.felled.restore(felled);

    let mut wheels = Vec::new();
    for w in state["wheels"].as_array().into_iter().flatten() {
        let (x, y, z, steer, spin, lean) = match floats::<6>(w) {
            Ok([x, y, z, steer, spin, lean]) => (x, y, z, steer, spin, lean),
            Err(_) => {
                let [x, y, z, steer, spin] = floats(w)?;
                (x, y, z, steer, spin, 0.0)
            }
        };
        wheels.push(([x, y, z], steer, spin, lean));
    }
    let crowd = serde_json::from_value(state["crowd"].clone()).map_err(|e| format!("state crowd: {e}"))?;
    let yard_hidden = serde_json::from_value(state["yard_hidden"].clone()).map_err(|e| format!("state yard: {e}"))?;
    world.eye = Some(camera);
    world.frozen = Some(Frozen { wheels, crowd, yard_hidden, seconds: state["seconds"].as_f64().unwrap_or(0.0) as f32 });
    Ok(())
}

pub async fn load(gpu: &Gpu, paths: &Paths, files: &GameFiles, path: &str, size: (u32, u32)) -> Result<(World, Game), String> {
    let bytes = platform::load(path).await?;
    let state: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))?;
    let car = state["car"].as_str().filter(|c| !c.is_empty()).map(str::to_string);
    let mut files = files.clone();
    files.car = car.clone();
    let mut world = World::new(gpu, viewer::load_car_as(paths, state["model"].as_str().or(car.as_deref())).await?, size.0, size.1)?;
    let mut game = game_loop::load_game_on(&files, Level::Baked(world.bake())).await?;
    game.set_yard(world.yard().to_vec());
    apply(&mut world, &mut game, &state)?;
    Ok((world, game))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pose_survives_the_trip_through_a_state_file() {
        let list = [0.0, 0.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 5.0, 6.0, 7.0];
        assert_eq!(xf_to_list(&xf_from_list(&list)), list);
    }
}
