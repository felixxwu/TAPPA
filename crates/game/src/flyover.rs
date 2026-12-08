//! The backdrop camera of the menus between runs: it flies along a random road at a steady pace, easing its position and aim so corners stay smooth.

use crate::camera::View;
use crate::world_systems::roads;
use crate::world_systems::run::{rng::Rng, stage, stage::Graph};
use crate::Game;
use gdcompat::Vec3;
use std::collections::HashSet;

/// Metres of road each new leg asks for; a leg is appended before the camera's look-ahead runs out.
const LEG_M: f32 = 1500.0;
const LEG_TRIES: usize = 20;

pub struct Flyover {
    ids: Vec<usize>,
    line: Vec<Vec3>,
    cum: Vec<f32>,
    s: f32,
    eye: Vec3,
    look: Vec3,
    fresh: bool,
    rng: Rng,
    fov: f32,
}

/// The tuning the flyover reads from `config/game.toml`.
struct Tuning {
    speed: f32,
    height: f32,
    ahead: f32,
    smooth_s: f32,
}

impl Tuning {
    fn of(c: &config::Config) -> Tuning {
        let f = |k: &str| c.f64(k) as f32;
        Tuning { speed: f("menu_fly_speed_mps"), height: f("menu_fly_height_m"), ahead: f("menu_fly_ahead_m"), smooth_s: f("menu_fly_smooth_s") }
    }
}

impl Flyover {
    /// The point `d` metres along the line, between its samples.
    fn at(&self, d: f32) -> Vec3 {
        let k = self.cum.partition_point(|&c| c <= d).clamp(1, self.line.len() - 1);
        let (a, b) = (self.cum[k - 1], self.cum[k]);
        let t = ((d - a) / (b - a).max(1e-4)).clamp(0.0, 1.0);
        self.line[k - 1].lerp(self.line[k], t)
    }

    fn push(&mut self, ids: &[usize], pos: &[[f32; 2]], ground: &dyn Fn(f32, f32) -> f32) {
        for &i in ids {
            let p = Vec3::new(pos[i][0], ground(pos[i][0], pos[i][1]), pos[i][1]);
            let d = self.line.last().map_or(0.0, |q| self.cum[self.cum.len() - 1] + (p - *q).length());
            self.ids.push(i);
            self.line.push(p);
            self.cum.push(d);
        }
    }

    /// Moves the camera on by `dt` seconds; `false` when the road ran out and no new leg was found.
    fn step(&mut self, t: &Tuning, dt: f32, extend: &mut dyn FnMut(&mut Flyover) -> bool, ground: &dyn Fn(f32, f32) -> f32) -> bool {
        if (self.s + t.ahead * 2.0 >= *self.cum.last().unwrap_or(&0.0) && !extend(self)) || self.line.len() < 2 {
            return false;
        }
        self.s += t.speed * dt;
        let up = Vec3::new(0.0, t.height, 0.0);
        let (eye, look) = (self.at(self.s) + up, self.at(self.s + t.ahead) + up * 0.3);
        let w = if self.fresh { 1.0 } else { 1.0 - (-dt / t.smooth_s.max(0.01)).exp() };
        self.fresh = false;
        self.eye = self.eye.lerp(eye, w);
        self.look = self.look.lerp(look, w);
        // The eased eye can cut a corner over a bank, so it is kept above the ground under it.
        self.eye.y = self.eye.y.max(ground(self.eye.x, self.eye.z) + t.height * 0.5);
        true
    }

    pub fn view(&self) -> View {
        View { transform: crate::stage_replay::looking_at(self.eye, self.look), fov: self.fov }
    }
}

impl Game {
    /// Whether the menus between runs are up (main screen, rally pick, garage, …), so their backdrop flies along the roads.
    pub fn flyover_wanted(&self) -> bool {
        self.systems.run_booted && self.systems.run.is_none() && self.systems.roam.is_none() && !self.replaying()
    }

    /// The flyover's camera, while it is on.
    pub fn flyover_view(&self) -> Option<View> {
        self.systems.flyover.as_ref().filter(|_| self.flyover_wanted()).map(Flyover::view)
    }

    /// Moves the main screen's flyover on one tick; the world then streams around it (`focus`).
    pub(crate) fn step_flyover(&mut self) {
        if !self.flyover_wanted() {
            self.systems.flyover = None;
            return;
        }
        let Some(terrain) = self.streamer.as_ref().map(|s| s.terrain.clone()) else { return };
        let roads = &terrain.bake.roads;
        let adj = self.systems.graph.get_or_insert_with(|| roads::graph(roads)).clone();
        let pos: Vec<[f32; 2]> = roads.sx.iter().zip(&roads.sz).map(|(x, z)| [*x, *z]).collect();
        if pos.len() < 2 {
            return;
        }
        let ground = |x: f32, z: f32| terrain.bake.height(x as f64, z as f64) as f32;
        let g = Graph { pos: &pos, adj: &adj, height: &[] };
        let (clear, tail) = (self.config.f64("run_route_clear_m") as f32, self.config.f64("run_route_tail_m") as f32);
        let mut extend = |f: &mut Flyover| {
            let from = f.ids.last().copied();
            // Every sample already flown, but the last, is closed, so a new leg never turns straight back.
            let spent: HashSet<usize> = f.ids[..f.ids.len().saturating_sub(1)].iter().copied().collect();
            for _ in 0..LEG_TRIES {
                let start = from.unwrap_or_else(|| f.rng.below(pos.len()));
                if let Some(leg) = stage::build(&g, start, None, LEG_M, clear, tail, &spent, &mut f.rng) {
                    let skip = usize::from(from.is_some());
                    f.push(&leg.ids[skip..], &pos, &ground);
                    return true;
                }
                if from.is_some() {
                    break;
                }
            }
            false
        };
        let t = Tuning::of(&self.config);
        let fov = self.config.f64("chase_fov") as f32;
        let seed = self.run_seed();
        let f = self.systems.flyover.get_or_insert_with(|| Flyover { ids: Vec::new(), line: Vec::new(), cum: Vec::new(), s: 0.0, eye: Vec3::ZERO, look: Vec3::ZERO, fresh: true, rng: Rng::new(seed), fov });
        if !f.step(&t, 1.0 / 60.0, &mut extend, &ground) {
            // A dead end: start again somewhere else next tick, with a cut.
            (f.ids, f.line, f.cum, f.s, f.fresh) = (Vec::new(), Vec::new(), Vec::new(), 0.0, true);
        }
    }
}
