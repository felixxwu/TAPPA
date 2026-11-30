//! The sat nav while a delivery is on: the road route to the drop-off (for the minimap line) and the arrow over the next junction (`route_arrow.gd`).

use super::map::V;
use super::route_arrow::{ahead, corners, fill_triangle, needs_reroute, nearest_point, next_junction, project, BOB_M, EXIT_M, HEIGHT, SHOW_M};
use crate::world_systems::deliveries;
use crate::Game;
use ui::DrawList;

#[derive(Default)]
pub struct Nav {
    graph: Option<Vec<Vec<usize>>>,
    pts: Vec<V>,
    junction: Vec<bool>,
    to: String,
    from: Option<V>,
    t: f32,
    pub line: Vec<V>,
    arrow: Option<([f32; 3], V)>,
}

impl Nav {
    pub fn target(game: &Game) -> &str {
        game.trace_state.delivery.get("to").and_then(|t| t.as_str()).unwrap_or("")
    }

    pub fn update(&mut self, game: &Game, dt: f32) {
        self.t += dt;
        let to = Self::target(game);
        let Some(streamer) = game.streamer.as_ref().filter(|_| !to.is_empty()) else {
            *self = Nav { graph: self.graph.take(), t: self.t, ..Nav::default() };
            return;
        };
        let o = game.car.vehicle.transform.origin;
        let p = [o.x, o.z];
        let stuck = self.pts.is_empty() && self.to == to && self.from.is_some_and(|f| (f[0] - p[0]).hypot(f[1] - p[1]) < super::route_arrow::REROUTE_M);
        if !stuck && needs_reroute(&self.pts, self.from, self.to == to, p) {
            let dest = game.level.as_ref().and_then(|l| l.json["teleports"].as_array()?.iter().find(|t| t["name"] == to).map(|t| [t["x"].as_f64().unwrap_or(0.0) as f32, t["z"].as_f64().unwrap_or(0.0) as f32]));
            let roads = &streamer.terrain.bake.roads;
            let adj = self.graph.get_or_insert_with(|| deliveries::graph(roads));
            let ids = dest.map(|d| deliveries::route_ids(roads, adj, p, d)).unwrap_or_default();
            self.pts = ids.iter().map(|&i| [roads.sx[i], roads.sz[i]]).collect();
            self.junction = ids.iter().map(|&i| deliveries::is_junction(adj, i)).collect();
            self.line = dest.filter(|_| !ids.is_empty()).map_or_else(Vec::new, |d| std::iter::once(p).chain(self.pts.iter().copied()).chain([d]).collect());
            self.to = to.to_string();
            self.from = Some(p);
        }
        let at = nearest_point(&self.pts, p);
        self.arrow = next_junction(&self.pts, &self.junction, at, SHOW_M).map(|j| {
            let end = self.pts[ahead(&self.pts, j, EXIT_M)];
            let (dx, dz) = (end[0] - self.pts[j][0], end[1] - self.pts[j][1]);
            let len = dx.hypot(dz).max(1e-6);
            let y = game.ground_height(self.pts[j][0] as f64, self.pts[j][1] as f64) as f32 + HEIGHT + (self.t * std::f32::consts::PI).sin() * BOB_M;
            ([self.pts[j][0], y, self.pts[j][1]], [dx / len, dz / len])
        });
    }

    /// Draws the arrow flattened onto the screen through the game's camera (it ignores buildings in front of it).
    pub fn paint_arrow(&self, game: &Game, screen: V, out: &mut DrawList) {
        let (Some((pos, dir)), Some(view)) = (self.arrow, game.view()) else { return };
        let (b, o) = (&view.transform.basis, view.transform.origin);
        let cols = [0, 1, 2].map(|i| [b.column(i).x, b.column(i).y, b.column(i).z]);
        let tris = corners(pos, dir, [o.x, o.y, o.z]);
        let pts: Vec<Option<V>> = tris.iter().map(|&p| project(cols, [o.x, o.y, o.z], view.fov, screen, p)).collect();
        for t in pts.chunks(3) {
            if let [Some(a), Some(b), Some(c)] = t {
                fill_triangle(out, [*a, *b, *c], super::map::ROUTE);
            }
        }
    }

    pub fn has_arrow(&self) -> bool {
        self.arrow.is_some()
    }
}
