//! The sat nav during a rally stage: the road route to the finish (for the minimap line), the arrow over the next junction and the beam at the finish.

use super::map::V;
use super::route_arrow::{ahead, nearest_point, next_junction, rows, BOB_M, EXIT_M, HEIGHT, SHOW_M};
use crate::world_systems::roads;
use crate::Game;

#[derive(Default)]
pub struct Nav {
    graph: Option<Vec<Vec<usize>>>,
    pts: Vec<V>,
    junction: Vec<bool>,
    /// The destination the route leads to; the minimap redraws its line when this changes.
    pub to: String,
    from: Option<V>,
    t: f32,
    pub line: Vec<V>,
    /// Metres still to drive along the route to the finish; None with no destination or no route.
    pub left_m: Option<f32>,
    arrow: Option<([f32; 3], V)>,
    /// The finish's spot on the ground, where the column of light stands.
    pub beam: Option<[f32; 3]>,
}

/// Length of the drive from `p` through `pts` to `dest`.
pub fn route_left(p: V, pts: &[V], dest: V) -> f32 {
    let mut prev = p;
    pts.iter().chain([&dest]).map(|q| {
        let d = (q[0] - prev[0]).hypot(q[1] - prev[1]);
        prev = *q;
        d
    }).sum()
}

/// Starts the route name while a rally stage is on.
const RUN_ROUTE: &str = "\0run";

impl Nav {
    pub fn update(&mut self, game: &Game, dt: f32) {
        self.t += dt;
        let o = game.car.vehicle.transform.origin;
        let p = [o.x, o.z];
        if let Some(st) = game.run_active().then(|| game.systems.run.as_ref().and_then(|r| r.stage.as_ref())).flatten() {
            let key = format!("{RUN_ROUTE}{:?}", st.line.first());
            if self.to != key {
                let Some(streamer) = game.streamer.as_ref() else { return };
                let adj = self.graph.get_or_insert_with(|| roads::graph(&streamer.terrain.bake.roads));
                let kept = crate::world_systems::run::target::cleaned(&st.line);
                self.pts = kept.iter().map(|&k| st.line[k]).collect();
                self.junction = kept.iter().map(|&k| roads::is_junction(adj, st.ids[k])).collect();
                self.line = self.pts.clone();
                self.beam = st.line.last().map(|d| [d[0], game.ground_height(d[0] as f64, d[1] as f64) as f32, d[1]]);
                self.to = key;
                self.from = Some(p);
            }
            self.follow(game, p);
            return;
        }
        *self = Nav { graph: self.graph.take(), t: self.t, ..Nav::default() };
    }

    /// Distance left and the junction arrow for the car at `p` on the current route.
    fn follow(&mut self, game: &Game, p: V) {
        let at = nearest_point(&self.pts, p);
        self.left_m = at.zip(self.line.last()).map(|(i, &d)| route_left(p, &self.pts[i..], d));
        self.arrow = next_junction(&self.pts, &self.junction, at, SHOW_M).map(|j| {
            let end = self.pts[ahead(&self.pts, j, EXIT_M)];
            let (dx, dz) = (end[0] - self.pts[j][0], end[1] - self.pts[j][1]);
            let len = dx.hypot(dz).max(1e-6);
            let y = game.ground_height(self.pts[j][0] as f64, self.pts[j][1] as f64) as f32 + HEIGHT + (self.t * std::f32::consts::PI).sin() * BOB_M;
            ([self.pts[j][0], y, self.pts[j][1]], [dx / len, dz / len])
        });
    }

    /// Instance rows placing the 3D arrow for a camera at `eye`; the renderer draws it (`App` hands them to `World::set_arrow`).
    pub fn arrow_rows(&self, eye: [f32; 3]) -> Option<[f32; 12]> {
        self.arrow.map(|(pos, dir)| rows(pos, dir, eye))
    }

    pub fn has_arrow(&self) -> bool {
        self.arrow.is_some()
    }
}
