//! The racing-line lab: builds a rally-run stage on the level's roads with the game's own stage builder and smooths its racing line, for `tools/racing_line_lab.html`.

use bake::ground::{chains, parse_patches, parse_yards, Ground, Terrain};
use rng::Rng;
use wasm_bindgen::prelude::*;

#[path = "../../game/src/world_systems/roads.rs"]
#[allow(dead_code)]
mod roads;
#[path = "../../game/src/world_systems/run/rng.rs"]
#[allow(dead_code)]
mod rng;
#[path = "../../game/src/world_systems/run/stage.rs"]
#[allow(dead_code)]
mod stage;
#[path = "../../game/src/world_systems/run/target.rs"]
#[allow(dead_code)]
mod target;
use roads::graph;
const TRIES: usize = 400;

#[wasm_bindgen]
pub struct StageLab {
    ground: Ground,
    adj: Vec<Vec<usize>>,
    pos: Vec<[f32; 2]>,
    height: Vec<f32>,
    config: config::Config,
    route: Option<stage::Stage>,
}

#[wasm_bindgen]
impl StageLab {
    #[wasm_bindgen(constructor)]
    pub fn new(json: &str) -> StageLab {
        let d: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
        let size = d["size"].as_f64().unwrap_or(600.0);
        let ground = Ground::build(Terrain::new(size, assets::level_json::decode_height(&d).unwrap_or_default()), &chains(&d), parse_patches(&d), parse_yards(&d));
        let adj = graph(&ground.roads);
        let pos: Vec<[f32; 2]> = ground.roads.sx.iter().zip(&ground.roads.sz).map(|(x, z)| [*x, *z]).collect();
        let height = pos.iter().map(|p| ground.ground(p[0] as f64, p[1] as f64) as f32).collect();
        StageLab { ground, adj, pos, height, config: config::Config::defaults(), route: None }
    }

    pub fn roads(&self) -> Vec<f32> {
        let r = &self.ground.roads;
        let mut out = Vec::new();
        for i in 0..r.sx.len() {
            if i > 0 && r.sc[i] != r.sc[i - 1] {
                out.extend([f32::NAN; 3]);
            }
            out.extend([r.sx[i], r.sz[i], r.sw[i]]);
        }
        out
    }

    pub fn build(&mut self, seed: u32, length_m: f32) -> bool {
        let mut rng = Rng::new(seed as u64 + 1);
        let g = stage::Graph { pos: &self.pos, adj: &self.adj, height: &self.height };
        let (clear_m, tail_m) = (self.config.f64("run_route_clear_m") as f32, self.config.f64("run_route_tail_m") as f32);
        self.route = (0..TRIES).find_map(|_| {
            let s = rng.below(self.pos.len());
            stage::build(&g, s, None, length_m + models::start_lines::LEN as f32, clear_m, tail_m, &Default::default(), &mut rng).and_then(|st| stage::start_on_straight(&g, st))
        });
        self.route.is_some()
    }

    pub fn centre(&self) -> Vec<f32> {
        let Some(s) = &self.route else { return Vec::new() };
        s.line.iter().zip(&s.ids).flat_map(|(p, &i)| [p[0], p[1], self.ground.roads.sw[i]]).collect()
    }

    pub fn line(&self, margin_m: f32, iters: u32, shortness: f32) -> Vec<f32> {
        self.raced(margin_m, iters, shortness).iter().flatten().copied().collect()
    }

    fn raced(&self, margin_m: f32, iters: u32, shortness: f32) -> Vec<[f32; 2]> {
        let Some(s) = &self.route else { return Vec::new() };
        let roads = &self.ground.roads;
        target::racing_line(&s.line, &s.ids.iter().map(|&i| roads.sw[i]).collect::<Vec<_>>(), target::Line { margin_m, iters: iters as usize, shortness })
    }

    pub fn line_settings(&self) -> Vec<f64> {
        ["run_line_margin_m", "run_line_iters", "run_line_shortness"].map(|name| self.config.f64(name)).to_vec()
    }

    pub fn corridor_m() -> f32 {
        target::CORRIDOR_M
    }

    pub fn line_checks(&self, margin_m: f32, iters: u32, shortness: f32) -> Vec<f32> {
        let Some(s) = &self.route else { return Vec::new() };
        let mut pts = self.raced(margin_m, iters, shortness);
        let c: Vec<[f32; 3]> = s.line.iter().zip(&s.ids).map(|(p, &i)| [p[0], p[1], self.ground.roads.sw[i]]).collect();
        let room = pts
            .iter()
            .map(|p| {
                c.windows(2)
                    .map(|w| {
                        let (a, b) = (w[0], w[1]);
                        let (ux, uz) = (b[0] - a[0], b[1] - a[1]);
                        let t = (((p[0] - a[0]) * ux + (p[1] - a[1]) * uz) / (ux * ux + uz * uz).max(1e-9)).clamp(0.0, 1.0);
                        a[2] + (b[2] - a[2]) * t - (p[0] - a[0] - ux * t).hypot(p[1] - a[1] - uz * t)
                    })
                    .fold(f32::MIN, f32::max)
            })
            .fold(f32::MAX, f32::min);
        pts.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.3);
        let sharpest = pts
            .windows(3)
            .map(|w| {
                let (u, v) = ([w[1][0] - w[0][0], w[1][1] - w[0][1]], [w[2][0] - w[1][0], w[2][1] - w[1][1]]);
                ((u[0] * v[0] + u[1] * v[1]) / (u[0].hypot(u[1]) * v[0].hypot(v[1])).max(1e-6)).clamp(-1.0, 1.0).acos().to_degrees()
            })
            .fold(0.0, f32::max);
        vec![sharpest, room]
    }

    pub fn times(&self, margin_m: f32, iters: u32, shortness: f32) -> Vec<f64> {
        let Some(s) = &self.route else { return Vec::new() };
        let car = target::Car { mass_kg: 1200.0, power_w: 100_000.0, drag: 0.4, grip: 0.9, driven: 0.5, top_mps: 55.0, roll: 0.0, downforce: 0.0, load_sens: 0.0, brake_n: f64::INFINITY, brake_grip: 1.0, pull: Vec::new(), shift_s: 0.0, balance: None };
        let raced = self.raced(margin_m, iters, shortness);
        let last = |t: Vec<f64>| t.last().copied().unwrap_or(0.0);
        vec![last(target::times(&s.line, &[], &[], &car)), last(target::times(&raced, &[], &[], &car)), s.length_m as f64]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stage_on_the_level_gives_a_centre_and_a_line_of_the_same_length() {
        let json = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/levels/hafren_5km.json")).unwrap();
        let mut lab = StageLab::new(&json);
        assert!(!lab.roads().is_empty());
        assert!((1..20).any(|seed| lab.build(seed, 2000.0)), "some seed gives a stage");
        assert_eq!(lab.centre().len() / 3, lab.line(1.0, 200, 0.0).len() / 2);
        assert_eq!(lab.times(1.0, 200, 0.0).len(), 3);
        assert_eq!(lab.line_checks(1.0, 200, 0.0).len(), 2);
    }

    #[test]
    fn the_lab_follows_the_games_line_settings_and_route_clearances() {
        let road: Vec<[f32; 2]> = (0..400).map(|i| [i as f32 * 2.0, 0.0]).collect();
        let mut lab = StageLab::new("{}");
        lab.adj = (0..road.len()).map(|i| [i.checked_sub(1), (i + 1 < road.len()).then_some(i + 1)].into_iter().flatten().collect()).collect();
        (lab.height, lab.pos) = (vec![0.0; road.len()], road);
        for (name, x) in [("run_line_margin_m", 0.7), ("run_line_iters", 30.0), ("run_line_shortness", 0.4), ("run_route_clear_m", 5.0), ("run_route_tail_m", 20.0)] {
            lab.config.set_num(name, x).unwrap();
        }
        assert_eq!(lab.line_settings(), [0.7, 30.0, 0.4]);
        assert!(lab.build(1, 200.0), "a straight road gives a stage");
        lab.config.set_num("run_route_clear_m", 50.0).unwrap();
        lab.config.set_num("run_route_tail_m", 0.0).unwrap();
        assert!(!lab.build(1, 200.0), "every step is too close to the road just driven");
    }
}
