//! Reads each tick what the car hit, scraped and did, and hands it to the rules that turn it into noises.

use super::car_noises::CarNow;
use super::falls::Falling;
use super::impacts::{ImpactIn, Material};
use super::rattle::RattleIn;
use super::scrape::ScrapeIn;
use crate::stage_replay::Fell;
use crate::tick::{TickInput, TICK_DT};
use crate::world_systems::run::{Phase, Reason};
use crate::Game;
use gdcompat::Vec3;
use physics::car::CarInput;
use physics::impact::Struck;
use physics::vehicle::{arr, WheelParams, WheelState};

fn material(struck: Struck) -> Material {
    match struck {
        Struck::Ground => Material::Ground,
        Struck::Stone => Material::Stone,
        Struck::Wood => Material::Wood,
        Struck::Metal => Material::Metal,
        Struck::Tree => Material::Tree,
        Struck::Fence => Material::Fence,
    }
}

fn into_stop(spring: &WheelParams, wheel: &WheelState) -> f64 {
    let start = spring.rest_length * spring.bump_start;
    let squeezed = spring.rest_length - wheel.suspension_length;
    ((squeezed - start) / (spring.rest_length - start).max(0.001)).min(1.0) as f64
}

fn height(fell: &Fell) -> f32 {
    fell.standing.basis.rows[1][1]
}

pub(crate) fn largest(fells: &[Fell]) -> Option<&Fell> {
    fells.iter().max_by(|a, b| height(a).total_cmp(&height(b)))
}

impl Game {
    pub(crate) fn hear_car(&mut self, input: &TickInput) {
        let hits = std::mem::take(&mut self.car.impacts);
        let hits: Vec<ImpactIn> = hits.iter().map(|i| ImpactIn { dv_ms: i.dv_ms, side: self.side_of(i.at), material: material(i.struck) }).collect();
        let touch = self.car.scrape.map(|s| ScrapeIn { speed_ms: s.speed_ms, side: self.side_of(s.at), material: material(s.struck) });
        let now = self.car_now(input);
        let shaken = self.rattle_in();
        let just_placed = self.car.suppress_impact_frames > 0 || self.systems.playback.as_ref().is_some_and(|p| p.at == 0);
        let (audio, cfg) = (&mut self.audio, &self.fitted);
        let mut noises = audio.falls.step(TICK_DT, cfg);
        if just_placed {
            audio.car_noises.settle(&now);
            audio.scraping.clear();
            audio.rattle.settle();
        } else {
            noises.extend(audio.impacts.step(&hits, TICK_DT, cfg));
            noises.extend(audio.car_noises.step(&now, TICK_DT, cfg));
            audio.scraping.step(touch, TICK_DT, cfg);
            noises.extend(audio.rattle.step(&shaken, TICK_DT, cfg));
        }
        for noise in noises {
            audio.note(noise);
        }
    }

    fn rattle_in(&self) -> RattleIn {
        let driving = self.driving_in(0.0);
        let damage = if self.systems.wrecked { 0.0 } else { self.car.damage.damage_fraction() };
        RattleIn { loads: driving.wheels.map(|w| w.load), right: driving.wheels.map(|w| w.right), damage, speed_ms: driving.speed_ms }
    }

    pub(crate) fn hear_warnings(&mut self) {
        let between_stages = self.systems.run.as_ref().is_some_and(|r| !matches!(r.phase, Phase::Countdown | Phase::Driving));
        if between_stages || self.systems.wrecked || self.systems.spectate.is_some() || self.car.suppress_impact_frames > 0 {
            self.audio.alerts = Default::default();
            return;
        }
        let rearm_s = self.config.f64("sfx_alert_rearm_s");
        let wrong = self.wrong_way().is_some();
        let low = self.car.damage.health_fraction() < self.config.f64("hud_low_hp_warn_frac");
        let hot = self.car.damage.is_overheating(&self.car.dcfg);
        let alerts = &mut self.audio.alerts;
        let started = [(&mut alerts.wrong_way, wrong, "wrong_way"), (&mut alerts.low_hp, low, "low_hp"), (&mut alerts.overheating, hot, "overheat")]
            .map(|(once, on, id)| once.step(on, TICK_DT, rearm_s).then_some(id));
        for id in started.into_iter().flatten() {
            self.hear_driving(id);
        }
    }

    pub(crate) fn hear_driving(&mut self, id: &str) {
        if !self.menu_up && !self.systems.wrecked {
            self.audio.play_message(id);
        }
    }

    pub(crate) fn hear_phase(&mut self, phase: Phase) {
        match phase {
            Phase::Cleared => {
                self.audio.play_message("finish");
            }
            Phase::Over(why) if why != Reason::Wrecked => self.hear_loss(),
            _ => {}
        }
    }

    pub(crate) fn hear_loss(&mut self) {
        if !self.systems.wrecked {
            self.audio.play_message("lost");
        }
    }

    pub(crate) fn hear_tree(&mut self, fell: &Fell) {
        let v = self.car.approach_velocity;
        let tree = Falling {
            size: (height(fell) as f64 / self.fitted.f64("level_tree_full_height_m")).clamp(0.0, 1.0),
            speed_ms: v.x.hypot(v.z) as f64,
            at: arr(fell.standing.origin),
            lands_in_s: crate::fall_curve::landing_s(fell.duration),
        };
        let crack = self.audio.falls.start(tree, &self.fitted);
        self.audio.note(crack);
    }

    fn side_of(&self, at: Vec3) -> f32 {
        if self.half_width > 0.0 { (at.x / self.half_width).clamp(-1.0, 1.0) } else { 0.0 }
    }

    pub(crate) fn car_now(&self, input: &TickInput) -> CarNow {
        let v = &self.car.vehicle;
        let down = v.wheels.iter().filter(|w| w.in_contact);
        CarNow {
            wheels_down: v.wheels_in_contact(),
            fall_ms: down.map(|w| -self.car.approach_velocity.dot(w.contact_normal) as f64).fold(0.0, f64::max),
            into_stop: std::array::from_fn(|i| v.params.get(i).zip(v.wheels.get(i)).map_or(-1.0, |(p, w)| into_stop(p, w))),
            right: std::array::from_fn(|i| v.params.get(i).is_some_and(|p| p.hardpoint.x > 0.0)),
            gear: self.car.drivetrain.engine.gear,
            handbrake: input.strength(CarInput::HANDBRAKE) > 0.0 || input.just_pressed(CarInput::HANDBRAKE),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gdcompat::{Basis, Transform3D};
    use physics::car::Car;
    use physics::testing::{baseline_car, synthetic_setup};
    use physics::world::GameWorld;
    use physics::Shape;

    fn dropped_from(height: f32) -> Game {
        let mut gw = GameWorld::new();
        gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
        let setup = synthetic_setup(&baseline_car(), &physics::testing::template());
        let car = Car::spawn(&mut gw, &setup, [0.0, height, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        Game::new(gw, car)
    }

    fn deepest(now: &CarNow) -> f64 {
        now.into_stop.into_iter().fold(f64::MIN, f64::max)
    }

    #[test]
    fn a_dropped_car_is_in_the_air_then_falls_onto_its_wheels_and_into_its_stops() {
        let idle = TickInput::default();
        let mut g = dropped_from(4.0);
        g.tick(&idle);
        let air = g.car_now(&idle);
        assert_eq!((air.wheels_down, air.fall_ms), (0, 0.0));
        assert!(deepest(&air) < 0.0, "{air:?}");
        let mut landing = (0..120).map(|_| {
            g.tick(&idle);
            g.car_now(&idle)
        });
        let touched = landing.find(|now| now.wheels_down > 0).expect("it lands");
        assert!((5.0..10.0).contains(&touched.fall_ms), "{touched:?}");
        let deep = landing.map(|now| deepest(&now)).fold(f64::MIN, f64::max);
        assert!(deep > 0.0 && deep <= 1.0, "{deep}");
    }

    #[test]
    fn the_handbrake_and_the_sides_are_read_off_the_car() {
        let g = dropped_from(0.8);
        let held = TickInput::pack(&[0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
        assert!(g.car_now(&held).handbrake && !g.car_now(&TickInput::default()).handbrake);
        assert_eq!(g.car_now(&held).right.iter().filter(|r| **r).count(), 2);
    }

    #[test]
    fn a_place_on_the_car_is_a_share_of_its_half_width() {
        let mut g = dropped_from(0.8);
        g.half_width = 1.0;
        let side = |x: f32| g.side_of(Vec3::new(x, 0.0, -2.0));
        assert_eq!([side(-0.5), side(0.0), side(3.0)], [-0.5, 0.0, 1.0]);
    }

    #[test]
    fn only_the_largest_of_several_felled_trees_is_heard() {
        let tree = |id: u32, height: f32| {
            let basis = Basis { rows: [[1.0, 0.0, 0.0], [0.0, height, 0.0], [0.0, 0.0, 1.0]] };
            Fell { id, standing: Transform3D::new(basis, Vec3::ZERO), dir: Vec3::ZERO, duration: 1.0 }
        };
        assert_eq!(largest(&[tree(1, 3.0), tree(2, 9.0), tree(3, 5.0)]).map(|f| f.id), Some(2));
        assert!(largest(&[]).is_none());
    }
}
