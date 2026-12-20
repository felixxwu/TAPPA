//! Where each drawn wheel sits and how it is turned, read off the physics car.

use engine_sim::geometry::wheel_frame;
use physics::car::Car;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelPose {
    pub hub: [f32; 3],
    pub steer: f32,
    pub lean: f32,
    pub spin: f32,
}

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

pub fn lean_for(side: f32, camber: f32) -> f32 {
    -side * camber
}

fn vec_f32(v: &config::Value) -> Option<Vec<f32>> {
    v.as_list()?.iter().map(|x| x.as_f64().map(|x| x as f32)).collect()
}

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
    let f = config.get("exhaust_offset_fallback").and_then(vec_f32).filter(|v| v.len() >= 3).unwrap_or_else(|| vec![0.35, 0.28, 0.0]);
    let z = (wheelbase * 0.5) as f32;
    vec![[f[0].abs(), f[1], z, 0.0], [-f[0].abs(), f[1], z, 0.0]]
}

pub fn smoke_local(config: &config::Config, wheelbase: f64, engine_pos: f64) -> [f32; 3] {
    let base = config.get("engine_smoke_offset").and_then(vec_f32).filter(|v| v.len() >= 3).unwrap_or_else(|| vec![0.0, 0.4, -1.2]);
    [base[0], base[1], (wheelbase * (0.5 - engine_pos)) as f32]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LampLevels {
    pub head: f32,
    pub tail: f32,
}

pub fn lamp_levels(night: f32, brake: f32, tail_running: f32) -> LampLevels {
    LampLevels { head: night, tail: (night * tail_running).max(brake.clamp(0.0, 1.0)) }
}

pub fn headlight_amount(config: &config::Config, rows: &[config::Value], id: &str) -> f32 {
    config::Catalogue::by_id(rows, id)
        .and_then(|r| r.get("headlights"))
        .and_then(|f| f.as_str())
        .and_then(|f| config.get(f))
        .and_then(|v| v.as_f64())
        .map_or(0.0, |a| a.clamp(0.0, 1.0) as f32)
}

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
    pub fn lamp_levels(&self) -> LampLevels {
        lamp_levels(self.headlight_amount(), self.car.brake_lamp as f32, self.config.f64("lamp_tail_running") as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top_x(side: f32, camber: f32) -> f32 {
        -lean_for(side, camber).sin()
    }

    #[test]
    fn negative_camber_tips_the_top_of_either_wheel_towards_the_car_and_positive_away() {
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
    fn a_fallback_pipe_with_too_few_numbers_is_ignored_rather_than_read_out_of_bounds() {
        let cfg = config::Config::parse("exhaust_offset_fallback = [0.35]").unwrap();
        let pipes = exhaust_locals(&cfg, "no_such_car", 2.5);
        assert_eq!(pipes.len(), 2);
        assert!(pipes.iter().all(|p| p[2] > 0.0));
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
