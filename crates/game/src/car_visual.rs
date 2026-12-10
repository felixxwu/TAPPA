//! Where each drawn wheel sits and how it is turned, read off the physics car the way `Drivetrain._update_visuals` poses Godot's wheel meshes.

use engine_sim::geometry::wheel_frame;
use physics::car::Car;

/// One wheel as drawn: hub in car space, steering about y, and spin about the axle in the renderer's sign (forward driving is negative).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelPose {
    pub hub: [f32; 3],
    pub steer: f32,
    /// Camber as a lean about the car's forward axis, signed for the wheel's side (positive tips the top towards -x).
    pub lean: f32,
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
            // The same frame the tyre's heading comes from, so the drawn wheel and the simulated one agree.
            let frame = wheel_frame(&params.geometry, params.side, params.travel_from_ride(state.suspension_length), state.steering, params.radius as f64, params.steers);
            WheelPose {
                hub: [state.position.x + frame.hub_offset.x, state.position.y - rise + frame.hub_offset.y, state.position.z + frame.hub_offset.z],
                steer: frame.yaw,
                lean: lean_for(params.side, frame.camber),
                spin: -(shown as f32),
            }
        })
        .collect()
}

/// The drawn lean (rotation about the car's forward axis) for a camber: negative camber (top in) tips a right wheel's top towards -x and a left wheel's towards +x.
pub fn lean_for(side: f32, camber: f32) -> f32 {
    -side * camber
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

impl crate::Game {
    /// The lamp brightness this tick: the shown weather's headlight strength and the car's brake lamp.
    pub fn lamp_levels(&self) -> LampLevels {
        lamp_levels(self.headlight_amount(), self.car.brake_lamp as f32, self.config.f64("lamp_tail_running") as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rotation about the car's forward axis by `lean` takes the point straight above the hub to (-sin, cos).
    fn top_x(side: f32, camber: f32) -> f32 {
        -lean_for(side, camber).sin()
    }

    #[test]
    fn negative_camber_tips_the_top_of_either_wheel_towards_the_car_and_positive_away() {
        // +x is the car's right: a right wheel's top going to -x is inwards, a left wheel's going to +x is inwards.
        assert!(top_x(1.0, -0.1) < -0.05 && top_x(-1.0, -0.1) > 0.05);
        assert!(top_x(1.0, 0.1) > 0.05 && top_x(-1.0, 0.1) < -0.05);
        assert_eq!(top_x(1.0, 0.0), 0.0);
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
