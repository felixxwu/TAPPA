//! The weather look, and what the wheels and engine feed the dust, smoke, flames and tyre marks.

use super::cars::on_body;
use super::World;
use game::Game;
use glam::{Mat3, Vec3, Vec4};
use render::params;

const GHOST_WHEEL_REACH_M: f64 = 0.25;

fn weather_particles(game: &Game, id: &str) -> Option<render::effects::Weather> {
    let rows = config::Catalogue::authored().weather;
    let row = config::Catalogue::by_id(&rows, id)?;
    let num = |key: &str| row.get(key).and_then(config::Value::as_str).and_then(|f| game.config.get(f)).and_then(config::Value::as_f64);
    let kind = row.get("particles").and_then(config::Value::as_str)?;
    render::effects::Weather::spawn(kind, num("particle_count").unwrap_or(0.0) as usize, num("wind_dir").map(|deg| deg as f32), num("particle_speed").unwrap_or(0.0) as f32)
}

fn snowy(game: &Game) -> bool {
    game.config.f64("deep_snow_depth_m") > 0.0
}

fn wheel_ice(game: &Game, x: f32, z: f32, road: f32) -> f32 {
    let c = &game.config;
    engine_sim::surface::ice_weight(snowy(game), road, x as f64, z as f64, c.f64("ice_noise_freq_per_m"), c.f64("ice_noise_cutoff")) as f32
}

pub(super) fn ghost_wheel_inputs(game: &Game, basis: Mat3, origin: Vec3, mounts: &[render::car::WheelMount], speed: f32) -> Vec<render::emitters::WheelIn> {
    let fwd = (-basis.z_axis).normalize_or_zero();
    let vel = fwd * speed;
    mounts
        .iter()
        .map(|m| {
            let pos = origin + basis * Vec3::from(m.hub);
            let radius = m.radius.max(0.05) as f64;
            let surf = game.surface.as_ref().map_or(level::SurfaceMix::GRAVEL, |s| s.surface_at(pos.x as f64, pos.z as f64));
            let gap = pos.y as f64 - radius - game.ground_height(pos.x as f64, pos.z as f64);
            render::emitters::WheelIn {
                contact: gap <= GHOST_WHEEL_REACH_M,
                radius,
                pos,
                vel,
                forward: fwd,
                omega: speed as f64 / radius,
                grip_usage: 0.0,
                long_grip_usage: 0.0,
                force_n: 0.0,
                driven: false,
                front: m.front,
                road_weight: surf.road,
                tarmac_weight: surf.tarmac,
                ice_weight: wheel_ice(game, pos.x, pos.z, surf.road),
                snowy: snowy(game),
            }
        })
        .collect()
}

fn game_effect_inputs(game: &Game) -> (Vec<render::emitters::WheelIn>, render::emitters::CarIn) {
    let car = &game.car;
    let (v, dt) = (&car.vehicle, &car.drivetrain);
    let g = |p: gdcompat::Vec3| Vec3::new(p.x, p.y, p.z);
    let radius = game.fitted.f64("wheel_radius");
    let r = radius as f32;
    let xf = v.transform;
    let wheels = (0..v.wheels.len())
        .map(|i| {
            let c = &dt.contacts[i];
            let mut pos = xf.xform(v.wheels[i].position);
            if v.wheels[i].in_contact {
                pos.y = v.wheels[i].contact_point.y + r;
            }
            let cp = gdcompat::Vec3::new(pos.x, pos.y - r, pos.z);
            let vel = v.linear_velocity + v.angular_velocity.cross(cp - xf.origin);
            let surf = game.surface.as_ref().map_or(level::SurfaceMix::GRAVEL, |s| s.surface_at(pos.x as f64, pos.z as f64));
            render::emitters::WheelIn {
                contact: c.live,
                radius,
                pos: g(pos),
                vel: g(vel),
                forward: g(c.fwd),
                omega: dt.wheel_omega(i),
                grip_usage: dt.wheel_grip_usage(i),
                long_grip_usage: dt.wheel_long_grip_usage(i),
                force_n: dt.wheel_force_n(i),
                driven: dt.is_wheel_driven(i),
                front: dt.specs[i].use_as_steering,
                road_weight: surf.road,
                tarmac_weight: surf.tarmac,
                ice_weight: wheel_ice(game, pos.x as f32, pos.z as f32, surf.road),
                snowy: snowy(game),
            }
        })
        .collect();
    let e = &dt.engine;
    let basis = glam::Mat3::from_cols(g(xf.basis.column(0)), g(xf.basis.column(1)), g(xf.basis.column(2)));
    (wheels, render::emitters::CarIn { basis, origin: g(xf.origin), vel: g(v.linear_velocity), misfires: e.misfire_count, limiter_cuts: e.limiter_cut_count, nitrous: e.nitrous_delivering })
}

impl World {
    pub(super) fn apply_weather(&mut self, game: &Game) {
        let look = game.weather_look();
        params::set_weather(&mut self.params, look.fog, look.fog_end, look.light, look.sway, &game.config);
        self.renderer.set_sky_look(look.night_sky, [look.fog[0], look.fog[1], look.fog[2], look.sky_affect]);
        if let Some(car) = self.renderer.car_mut() {
            car.light.world = [look.light; 3];
        }
        let id = game.systems.shown.as_str();
        if let Some(fx) = self.renderer.effects_mut() {
            if fx.fx.weather_id != id {
                fx.fx.weather_id = id.to_string();
                fx.fx.set_weather(weather_particles(game, id));
            }
        }
    }

    pub(super) fn run_game_effects(&mut self, game: &Game) {
        let tick = game.tick_no;
        let fresh = std::mem::replace(&mut self.fx_swaps, game.car_swaps) != game.car_swaps;
        let active: Vec<String> = self.pace_fx.iter().chain(self.player_fx.iter()).map(|c| c.id.clone()).collect();
        if let Some(fx) = self.renderer.effects_mut() {
            fx.fx.retain_others(&active);
        }
        match self.game_fx.replace((tick, [0.0; 12])).filter(|_| !fresh) {
            Some((t0, _)) if tick > t0 && tick - t0 <= 8 => {
                let (wheels, car) = game_effect_inputs(game);
                let mut others: Vec<render::effects::OtherCar> = self.pace_fx.iter().cloned().collect();
                others.extend(self.player_fx.iter().cloned());
                let pipes = on_body(&game.exhaust, &game.car.damage.dents, &self.own_wheels_moved(game));
                if let Some(fx) = self.renderer.effects_mut() {
                    fx.fx.pipes = pipes.into_iter().map(Vec4::from).collect();
                    fx.fx.smoke_local = Vec3::from(game.smoke_local);
                    let wet = game.weather_is_wet();
                    let dt = (tick - t0) as f64 / 60.0;
                    fx.fx.tick(dt, &wheels, &car, wet);
                    fx.fx.tick_others(dt, &others, wet);
                }
            }
            Some((t0, _)) if tick == t0 => {}
            _ => {
                if let Some(fx) = self.renderer.effects_mut() {
                    fx.fx = render::Effects::with(render::emitters::Params::from_config(&game.fitted), game.config.i64("track_seed"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct RoadEdge;

    impl engine_sim::surface::Surface for RoadEdge {
        fn surface_at(&self, _: f64, _: f64) -> level::SurfaceMix {
            level::SurfaceMix { road: 0.7, tarmac: 0.0 }
        }
    }

    #[test]
    fn wheel_effects_start_at_the_contact_point_of_the_fitted_tyre() {
        use physics::testing::{baseline_car, synthetic_setup, template};
        let mut gw = physics::world::GameWorld::new();
        let car = physics::car::Car::spawn(&mut gw, &synthetic_setup(&baseline_car(), &template()), [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        let mut game = Game::new(gw, car);
        game.config.set_num("wheel_radius", 0.35).unwrap();
        game.fitted.set_num("wheel_radius", 0.25).unwrap();
        for w in &mut game.car.vehicle.wheels {
            w.in_contact = true;
            w.contact_point.y = 2.0;
        }
        for w in game_effect_inputs(&game).0 {
            assert_eq!(w.radius, 0.25);
            assert!((w.pos.y as f64 - w.radius - 2.0).abs() < 1e-6, "{w:?}");
        }
    }

    #[test]
    fn another_players_wheels_raise_dust_only_near_the_ground() {
        use physics::testing::{baseline_car, synthetic_setup, template};
        let mut gw = physics::world::GameWorld::new();
        let car = physics::car::Car::spawn(&mut gw, &synthetic_setup(&baseline_car(), &template()), [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        let game = Game::new(gw, car);
        let wheel = |z: f32| render::car::WheelMount { hub: [0.0, 0.3, z], radius: 0.3, width: 0.2, front: z < 0.0, room: f32::INFINITY };
        let touching = |height: f32, nose_up: f32| -> Vec<bool> {
            let wheels = ghost_wheel_inputs(&game, Mat3::from_rotation_x(nose_up), Vec3::new(0.0, height, 0.0), &[wheel(-1.3), wheel(1.3)], 20.0);
            wheels.iter().map(|w| w.contact).collect()
        };
        assert_eq!(touching(0.0, 0.0), [true, true]);
        assert_eq!(touching(1.0, 0.0), [false, false], "a car in a jump");
        assert_eq!(touching(0.5, 0.4), [false, true], "a car landing on its back wheels");
    }

    #[test]
    fn road_edge_dust_turns_white_when_snow_falls_and_brown_again_when_it_goes() {
        use physics::testing::{baseline_car, synthetic_setup, template};
        let mut gw = physics::world::GameWorld::new();
        gw.add_static(&physics::Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
        let car = physics::car::Car::spawn(&mut gw, &synthetic_setup(&baseline_car(), &template()), [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        let mut game = Game::new(gw, car);
        game.surface = Some(Box::new(RoadEdge));
        let _ = game.config.set_num("ice_noise_cutoff", 2.0);
        let mut params = render::emitters::Params::from_config(&game.fitted);
        (params.dust_color, params.dust_snow_color, params.dust_jitter) = ([0.5, 0.25, 0.0, 1.0], [1.0; 4], 0.0);
        let mut dust = render::emitters::Dust::new(&params, 0);
        let mut colour = |snow: f64| {
            game.set_snow(snow);
            let (mut wheels, _) = game_effect_inputs(&game);
            for w in &mut wheels {
                (w.contact, w.vel) = (true, Vec3::new(0.0, 0.0, -20.0));
            }
            let born = dust.tick(&params, 0.5, &wheels);
            dust.pool.items[*born.last().expect("a moving wheel on the road raises dust")].color
        };
        let brown = Vec3::new(0.5, 0.25, 0.0);
        assert_eq!([colour(0.0), colour(1.0), colour(0.0)], [brown, Vec3::ONE, brown]);
    }
}
