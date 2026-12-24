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
        .enumerate()
        .map(|(i, ((state, params), &spin))| {
            let visible_top = params.hardpoint.y + state.mount.moved.y - hidden_bump_travel as f32;
            let rise = (state.position.y - visible_top).max(0.0);
            let frame = wheel_frame(&params.geometry, params.side, v.geometry_travel(i), state.steering, params.radius as f64, params.steers);
            WheelPose {
                hub: [state.position.x + frame.hub_offset.x, state.position.y - rise + frame.hub_offset.y, state.position.z + frame.hub_offset.z],
                steer: frame.yaw,
                lean: lean_for(params.side, frame.camber) - state.mount.lean(),
                spin: -(spin as f32),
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

pub fn dented_pipes(pipes: &[[f32; 4]], dents: &physics::dents::Dents) -> Vec<[f32; 4]> {
    pipes
        .iter()
        .map(|&[x, y, z, yaw]| {
            let at = gdcompat::Vec3::new(x, y, z);
            let [x, y, z] = physics::vehicle::arr(at + dents.sample(at));
            [x, y, z, yaw]
        })
        .collect()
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

#[derive(Clone, Copy, Debug)]
pub struct LampBreaking {
    pub at_m: f32,
    pub fade_s: f64,
    pub flicker_step_s: f64,
}

impl LampBreaking {
    pub fn from_config(c: &config::Config) -> LampBreaking {
        LampBreaking { at_m: c.f64("lamp_breaks_at_m") as f32, fade_s: c.f64("lamp_fade_s"), flicker_step_s: c.f64("lamp_flicker_step_s") }
    }

    fn glow(&self, broken_for_s: f64, lamp: usize) -> f32 {
        let faded = broken_for_s / self.fade_s.max(1e-6);
        if faded <= 0.0 {
            return 1.0;
        }
        if faded >= 1.0 {
            return 0.0;
        }
        let step = (broken_for_s / self.flicker_step_s.max(1e-3)) as i64;
        if gdcompat::streams::hash01(step, lamp as i64, 0, 0) >= faded { 1.0 } else { 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShownLamps {
    pub head: Vec<[f32; 4]>,
    pub tail: Vec<[f32; 4]>,
    pub beam_sides: [f32; 2],
}

#[derive(Clone, Debug, Default)]
pub struct LampWear {
    broke_at_s: Vec<f64>,
}

impl LampWear {
    pub fn show(&mut self, (head, tail): (&[[f32; 3]], &[[f32; 3]]), dents: &physics::dents::Dents, breaking: &LampBreaking, now_s: f64) -> ShownLamps {
        let count = head.len() + tail.len();
        let first_look = self.broke_at_s.len() != count;
        self.broke_at_s.resize(count, f64::INFINITY);
        let mut lamps: Vec<[f32; 4]> = head
            .iter()
            .chain(tail)
            .zip(&mut self.broke_at_s)
            .enumerate()
            .map(|(i, (&[x, y, z], broke_at_s))| {
                let at = gdcompat::Vec3::new(x, y, z);
                let pushed = dents.sample(at);
                *broke_at_s = match pushed.length() >= breaking.at_m {
                    false => f64::INFINITY,
                    true if first_look => f64::NEG_INFINITY,
                    true => broke_at_s.min(now_s),
                };
                let [x, y, z] = physics::vehicle::arr(at + pushed);
                [x, y, z, breaking.glow(now_s - *broke_at_s, i)]
            })
            .collect();
        let tail = lamps.split_off(head.len());
        let beam_sides = [-1.0, 1.0].map(|side: f32| {
            let here: Vec<f32> = head.iter().zip(&lamps).filter(|(p, _)| p[0] * side > 0.0).map(|(_, l)| l[3]).collect();
            if here.is_empty() { 1.0 } else { here.iter().sum::<f32>() / here.len() as f32 }
        });
        ShownLamps { head: lamps, tail, beam_sides }
    }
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

    const HEAD: [[f32; 3]; 2] = [[-0.6, 0.0, -1.9], [0.6, 0.0, -1.9]];
    const BREAKING: LampBreaking = LampBreaking { at_m: 0.1, fade_s: 10.0, flicker_step_s: 0.1 };

    fn dented(depth_m: f32) -> physics::dents::Dents {
        let v = gdcompat::Vec3::new;
        let mut dents = physics::dents::Dents::new(v(-0.8, -0.4, -2.0), v(0.8, 0.4, 2.0));
        if depth_m > 0.0 {
            dents.push(physics::dents::Hit { at: v(-0.8, 0.0, -2.0), push: v(0.0, 0.0, 1.0) }, depth_m, 0.9, 1.0);
        }
        dents
    }

    #[test]
    fn a_light_knock_moves_a_lamp_but_leaves_it_lit() {
        let mut wear = LampWear::default();
        let clean = wear.show((&HEAD, &[]), &dented(0.0), &BREAKING, 0.0);
        let nudged = wear.show((&HEAD, &[]), &dented(0.05), &BREAKING, 60.0);
        assert!(nudged.head[0][2] > clean.head[0][2]);
        assert_eq!((nudged.head[0][3], nudged.beam_sides), (1.0, [1.0, 1.0]));
    }

    #[test]
    fn a_crushed_lamp_flickers_off_more_and_more_until_it_is_dead_and_so_does_its_side_of_the_beam() {
        let mut wear = LampWear::default();
        wear.show((&HEAD, &[]), &dented(0.0), &BREAKING, 5.0);
        let crushed = dented(0.5);
        let glows: Vec<f32> = (0..=1200)
            .map(|tick| {
                let shown = wear.show((&HEAD, &[]), &crushed, &BREAKING, 5.0 + tick as f64 / 60.0);
                assert_eq!((shown.head[1][3], shown.beam_sides), (1.0, [shown.head[0][3], 1.0]));
                shown.head[0][3]
            })
            .collect();
        assert_eq!(glows[0], 1.0, "still on the moment it breaks");
        let lit = |from: usize| glows[from..from + 200].iter().sum::<f32>() / 200.0;
        let (early, middle, late) = (lit(0), lit(200), lit(400));
        assert!(early > middle && middle > late && early < 1.0 && late > 0.0, "{early} {middle} {late}");
        assert!(glows[601..].iter().all(|g| *g == 0.0));
        let mended = wear.show((&HEAD, &[]), &dented(0.0), &BREAKING, 30.0);
        assert_eq!(mended.head[0][3], 1.0);
        assert_eq!(wear.show((&HEAD, &[]), &crushed, &BREAKING, 31.0).head[0][3], 1.0, "a mended lamp fades afresh");
    }

    #[test]
    fn a_lamp_already_broken_when_first_seen_is_dead_at_once() {
        let shown = LampWear::default().show((&HEAD, &HEAD), &dented(0.5), &BREAKING, 0.0);
        assert_eq!((shown.head[0][3], shown.head[1][3], shown.tail[0][3]), (0.0, 1.0, 0.0));
        assert_eq!(LampWear::default().show((&[], &[]), &dented(0.5), &BREAKING, 0.0).beam_sides, [1.0, 1.0]);
    }

    #[test]
    fn a_crushed_tail_carries_the_exhaust_pipe_in_with_it_and_leaves_the_far_one() {
        let v = gdcompat::Vec3::new;
        let pipes = [[-0.7, -0.2, 2.1, 30.0], [0.7, -0.2, 2.1, -30.0]];
        let mut dents = physics::dents::Dents::new(v(-0.8, -0.4, -2.0), v(0.8, 0.4, 2.0));
        assert_eq!(dented_pipes(&pipes, &dents), pipes);
        dents.push(physics::dents::Hit { at: v(-0.8, -0.2, 2.0), push: v(0.0, 0.0, -1.0) }, 0.5, 0.9, 1.0);
        let moved = dented_pipes(&pipes, &dents);
        assert!(moved[0][2] < pipes[0][2] - 0.2, "{moved:?}");
        assert_eq!(moved[0][3], pipes[0][3]);
        assert_eq!(moved[1], pipes[1]);
    }

    #[test]
    fn a_bent_wheel_is_drawn_at_its_moved_mount_and_tipped_with_it() {
        let mut world = physics::world::GameWorld::new();
        let mut car = Car::spawn(&mut world, &physics::testing::synthetic_setup(&physics::testing::baseline_car(), &physics::testing::template()), [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0);
        let straight = wheel_poses(&car, 0.0)[0];
        let angle = 0.2f32;
        let w = &mut car.vehicle.wheels[0];
        w.mount = physics::dents::Mount { moved: gdcompat::Vec3::new(0.1, 0.05, 0.0), down: gdcompat::Vec3::new(-angle.sin(), -angle.cos(), 0.0) };
        w.position = w.position + w.mount.moved;
        let bent = wheel_poses(&car, 0.0)[0];
        assert!((bent.hub[0] - straight.hub[0] - 0.1).abs() < 1e-5 && (bent.hub[1] - straight.hub[1] - 0.05).abs() < 1e-5);
        assert!((straight.lean - bent.lean - angle).abs() < 1e-5, "{} {}", straight.lean, bent.lean);
    }

    #[test]
    fn a_wheel_the_handbrake_has_locked_is_drawn_still_while_the_car_slides_to_a_stop() {
        let mut world = physics::world::GameWorld::new();
        world.add_static(&physics::Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
        let mut car = Car::spawn(&mut world, &physics::testing::synthetic_setup(&physics::testing::baseline_car(), &physics::testing::template()), [0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0], 0);
        let tick = |car: &mut Car, world: &mut physics::world::GameWorld| car.tick(world, &physics::car::CarInput::default(), None, None, None);
        (0..120).for_each(|_| tick(&mut car, &mut world));
        let state = world.world.body_state(car.id);
        world.world.set_body_state(car.id, [state[0], state[1], state[2]], [state[3], state[4], state[5], state[6]], [0.0, 0.0, -20.0], [0.0; 3]);
        car.vehicle.sync(&mut world);
        car.handbrake_locked = true;
        (0..10).for_each(|_| tick(&mut car, &mut world));
        let rear = car.vehicle.params.iter().position(|p| p.traction).unwrap();
        assert_eq!(car.drivetrain.wheel_omega(rear), 0.0, "precondition: locked");
        let (speed, spin) = (car.vehicle.linear_velocity.length(), wheel_poses(&car, 0.0)[rear].spin);
        (0..30).for_each(|_| tick(&mut car, &mut world));
        assert!(car.vehicle.linear_velocity.length() < speed - 1.0, "precondition: slowing down");
        assert_eq!(car.drivetrain.wheel_omega(rear), 0.0, "precondition: still locked");
        assert_eq!(wheel_poses(&car, 0.0)[rear].spin, spin);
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
