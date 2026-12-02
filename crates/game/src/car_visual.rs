//! Where each drawn wheel sits and how it is turned, read off the physics car the way `Drivetrain._update_visuals` poses Godot's wheel meshes.

use physics::car::Car;

/// One wheel as drawn: hub in car space, steering about y, and spin about the axle in the renderer's sign (forward driving is negative).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelPose {
    pub hub: [f32; 3],
    pub steer: f32,
    pub spin: f32,
}

/// One pose per physics wheel, in the car's wheel order. A tyre never draws above its authored mount: travel past it (`hidden_bump_travel`) is hidden.
/// Godot poses the mesh before its own wheel node turns by the ground roll of the tick, so what is drawn is the simulated spin minus that roll.
pub fn wheel_poses(car: &Car, hidden_bump_travel: f64) -> Vec<WheelPose> {
    let v = &car.vehicle;
    v.wheels
        .iter()
        .zip(&v.params)
        .zip(&car.drivetrain.spin_angle)
        .zip(car.wheel_roll.iter().copied().chain(std::iter::repeat(0.0)))
        .map(|(((state, params), &spin), roll)| {
            let visible_top = params.hardpoint.y - hidden_bump_travel as f32;
            let rise = (state.position.y - visible_top).max(0.0);
            let shown = spin - roll as f64;
            WheelPose { hub: [state.position.x, state.position.y - rise, state.position.z], steer: state.steering, spin: -(shown as f32) }
        })
        .collect()
}

fn vec_f32(v: &config::Value) -> Option<Vec<f32>> {
    v.as_list()?.iter().map(|x| x.as_f64().map(|x| x as f32)).collect()
}

/// Tail pipes as (x, y, z, yaw degrees) in car space: the car's authored `exhaust_offsets`, else two straight-back pipes at the rear axle (`GameConfig.exhaust_locals_for`).
pub fn exhaust_locals(config: &config::Config, id: &str, wheelbase: f64) -> Vec<[f32; 4]> {
    let authored: Vec<[f32; 4]> = config
        .get("exhaust_offsets")
        .and_then(|m| m.get(id))
        .and_then(|l| l.as_list())
        .map(|pipes| {
            pipes
                .iter()
                .filter_map(vec_f32)
                .filter(|v| v.len() >= 3)
                .map(|v| [v[0], v[1], v[2], v.get(3).copied().unwrap_or(0.0)])
                .collect()
        })
        .unwrap_or_default();
    if !authored.is_empty() {
        return authored;
    }
    let f = config.get("exhaust_offset_fallback").and_then(vec_f32).unwrap_or_else(|| vec![0.35, 0.28, 0.0]);
    let z = (wheelbase * 0.5) as f32;
    vec![[f[0].abs(), f[1], z, 0.0], [-f[0].abs(), f[1], z, 0.0]]
}

/// Where engine smoke leaves the car: lateral and height from `engine_smoke_offset`, length from the engine's place along the wheelbase (`Car._compute_engine_smoke_local`).
pub fn smoke_local(config: &config::Config, wheelbase: f64, engine_pos: f64) -> [f32; 3] {
    let base = config.get("engine_smoke_offset").and_then(vec_f32).unwrap_or_else(|| vec![0.0, 0.4, -1.2]);
    [base[0], base[1], (wheelbase * (0.5 - engine_pos)) as f32]
}

/// How bright the head and tail lamps glow, each 0..1 (`CarLamps.lamp_levels`): headlights follow the night cone strength; tail lamps run dim with it and light fully under the foot brake.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LampLevels {
    pub head: f32,
    pub tail: f32,
}

pub fn lamp_levels(night: f32, brake: f32, tail_running: f32) -> LampLevels {
    LampLevels { head: night, tail: (night * tail_running).max(brake.clamp(0.0, 1.0)) }
}

/// The headlight cone's strength for weather `id`, 0..1: the weather row's `headlights` field read from the config (`WeatherLibrary.headlight_amount`).
pub fn headlight_amount(config: &config::Config, rows: &[config::Value], id: &str) -> f32 {
    config::Catalogue::by_id(rows, id)
        .and_then(|r| r.get("headlights"))
        .and_then(|f| f.as_str())
        .and_then(|f| config.get(f))
        .and_then(|v| v.as_f64())
        .map_or(0.0, |a| a.clamp(0.0, 1.0) as f32)
}

/// Where a car's head and tail lamps sit in car space (`GameConfig.lamp_locals_for`); a car with no authored entry has none.
pub fn lamp_locals(config: &config::Config, id: &str) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let entry = config.get("lamp_offsets").and_then(|m| m.get(id));
    let list = |kind: &str| -> Vec<[f32; 3]> {
        entry
            .and_then(|e| e.get(kind))
            .and_then(|l| l.as_list())
            .map(|pts| pts.iter().filter_map(vec_f32).filter(|v| v.len() >= 3).map(|v| [v[0], v[1], v[2]]).collect())
            .unwrap_or_default()
    };
    (list("head"), list("tail"))
}

/// Whether a delivery's cargo is aboard: a job in progress that has been picked up carries a `cargo_hp` (`LevelView.delivery.has("cargo_hp")`).
pub fn cargo_aboard(delivery: &serde_json::Value) -> bool {
    delivery.get("cargo_hp").is_some()
}

const CARGO_LAYOUTS: &str = include_str!("../../../models/car_cargo.json");

/// Where car `id`'s cargo boxes sit, as `[x, y, z, volume]` at each box's middle; empty when it has no layout.
pub fn cargo_spots(id: &str) -> Vec<[f32; 4]> {
    let all: serde_json::Value = serde_json::from_str(CARGO_LAYOUTS).expect("car_cargo.json");
    let boxes = all[id]["boxes"].as_array().cloned().unwrap_or_default();
    let spot = |b: &serde_json::Value| {
        let n = |k: &str| b[k].as_f64().unwrap_or(0.0) as f32;
        [n("x"), n("y") + n("h") * 0.5, n("z"), n("w") * n("h") * n("d")]
    };
    boxes.iter().map(spot).collect()
}

impl crate::Game {
    pub fn cargo_aboard(&self) -> bool {
        cargo_aboard(&self.trace_state.delivery)
    }

    /// The lamp brightness this tick: the shown weather's headlight strength and the car's brake lamp.
    pub fn lamp_levels(&self) -> LampLevels {
        lamp_levels(self.headlight_amount(), self.car.brake_lamp as f32, self.config.f64("lamp_tail_running") as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_shows_only_while_a_picked_up_delivery_is_active() {
        assert!(!cargo_aboard(&serde_json::json!({})));
        assert!(!cargo_aboard(&serde_json::json!({"from": "a", "to": "b"})));
        assert!(cargo_aboard(&serde_json::json!({"to": "b", "cargo": "Post", "cargo_hp": 100.0})));
    }

    #[test]
    fn tail_lamps_follow_the_brake_or_run_dim_at_night() {
        assert_eq!(lamp_levels(0.0, 0.0, 0.35), LampLevels { head: 0.0, tail: 0.0 });
        assert_eq!(lamp_levels(0.0, 0.7, 0.35).tail, 0.7);
        assert_eq!(lamp_levels(1.0, 0.0, 0.35), LampLevels { head: 1.0, tail: 0.35 });
        assert_eq!(lamp_levels(1.0, 2.0, 0.35).tail, 1.0);
    }

    #[test]
    fn headlight_amount_reads_the_rows_named_field() {
        let cfg = config::Config::defaults();
        let rows = config::Catalogue::authored().weather;
        assert_eq!(headlight_amount(&cfg, &rows, "dry"), 0.0);
        assert!(headlight_amount(&cfg, &rows, "night") > 0.0);
        assert_eq!(headlight_amount(&cfg, &rows, "no_such_weather"), 0.0);
    }

    #[test]
    fn lamps_are_read_per_car_and_absent_cars_have_none() {
        let cfg = config::Config::defaults();
        let (head, tail) = lamp_locals(&cfg, "mx5");
        assert!(!head.is_empty() && !tail.is_empty());
        assert!(head.iter().all(|p| p[2] < 0.0) && tail.iter().all(|p| p[2] > 0.0));
        assert_eq!(lamp_locals(&cfg, "no_such_car"), (vec![], vec![]));
    }
}
