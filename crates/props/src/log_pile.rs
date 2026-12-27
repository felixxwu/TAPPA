//! A roadside log pile: its size, where it stands and its mesh, read by the collider, the drawn pile and the level editor so all three agree.

use crate::{stacked_logs, PropVertex, Stacks};

const LOG_RADIUS_M: f32 = 0.16;
const LOG_LENGTH_M: f32 = 4.0;
const SOLID_LENGTH_M: f32 = 4.15;
const ROAD_GAP_M: f32 = 7.0;
const SUNK_M: f32 = 0.1;

pub struct RoadPoint {
    pub xz: [f32; 2],
    pub basis: [[f32; 3]; 3],
}

pub struct LogPile {
    pub index: usize,
    pub foot: [f32; 3],
    pub columns: [[f32; 3]; 3],
    stacks: Stacks,
}

impl LogPile {
    pub fn beside_road(index: usize, at: [f32; 2], road: &RoadPoint, height_at: &dyn Fn(f64, f64) -> f64) -> LogPile {
        let away = [at[0] - road.xz[0], at[1] - road.xz[1]];
        let len = (away[0] * away[0] + away[1] * away[1]).sqrt();
        let dir = if len > 0.0 { [away[0] / len, away[1] / len] } else { [1.0, 0.0] };
        let at = if len < ROAD_GAP_M { [road.xz[0] + dir[0] * ROAD_GAP_M, road.xz[1] + dir[1] * ROAD_GAP_M] } else { at };
        let (s, c) = (std::f32::consts::PI / 2.0).sin_cos();
        let turn = |v: [f32; 3]| [c * v[0] + s * v[2], v[1], -s * v[0] + c * v[2]];
        let stacks = Stacks {
            tapered: index % 2 == 1,
            rows: 4 + (index % 3) as i32,
            base: 7 + (index % 4) as i32,
            sections: 1 + (index % 2) as i32,
            length: LOG_LENGTH_M,
            r: LOG_RADIUS_M,
        };
        let level = LogPile { index, foot: [at[0], 0.0, at[1]], columns: orthonormalized(road.basis).map(turn), stacks };
        level.laid_on(height_at)
    }

    fn laid_on(mut self, height_at: &dyn Fn(f64, f64) -> f64) -> LogPile {
        let [width, _, length] = self.size();
        let ([x, _, z], [across, _, along]) = (self.foot, self.columns);
        let ends = |dir: [f32; 3], reach: f32| {
            let flat = (dir[0] * dir[0] + dir[2] * dir[2]).sqrt();
            let dir = [dir[0] / flat, dir[2] / flat];
            let at = |d: f32| height_at((x + dir[0] * d) as f64, (z + dir[1] * d) as f64) as f32;
            let (low, high) = (at(-reach), at(reach));
            ([dir[0], (high - low) / (2.0 * reach), dir[1]], (low + high) / 2.0)
        };
        let ((across, a), (along, b)) = (ends(across, width / 2.0), ends(along, length / 2.0));
        let up = cross(along, across);
        self.columns = orthonormalized([across, up, along]);
        self.foot[1] = (a + b) / 2.0 - SUNK_M;
        self
    }

    pub fn size(&self) -> [f32; 3] {
        let s = &self.stacks;
        [s.sections as f32 * s.section_width(), s.r * (2.0 + (s.rows - 1) as f32 * 1.75), SOLID_LENGTH_M]
    }

    pub fn mesh(&self, detail: usize) -> Vec<PropVertex> {
        let c = &self.columns;
        let rows = [0, 1, 2].map(|r| [c[0][r], c[1][r], c[2][r], self.foot[r]]);
        stacked_logs(self.index as i64 + 1, &self.stacks, &rows, detail)
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

fn sub_scaled(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] - b[0] * k, a[1] - b[1] * k, a[2] - b[2] * k]
}

fn orthonormalized(c: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let x = norm(c[0]);
    let y = norm(sub_scaled(c[1], x, dot(x, c[1])));
    let z = norm(sub_scaled(sub_scaled(c[2], x, dot(x, c[2])), y, dot(y, c[2])));
    [x, y, z]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pile_on_a_slope_lies_along_it_with_no_corner_in_the_air() {
        for slope in [[0.0, 0.0], [0.4, 0.0], [0.0, -0.4], [0.3, 0.25]] {
            let ground = move |x: f64, z: f64| 10.0 + x * slope[0] + z * slope[1];
            for index in 0..12 {
                let p = LogPile::beside_road(index, [20.0, 6.0], &RoadPoint { xz: [0.0, 0.0], basis: NORTH }, &ground);
                let size = p.size();
                for (a, b) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
                    let at = [0, 1, 2].map(|k| p.foot[k] + p.columns[0][k] * size[0] * a + p.columns[2][k] * size[2] * b);
                    let above = at[1] - ground(at[0] as f64, at[2] as f64) as f32;
                    assert!((-0.2..0.0).contains(&above), "pile {index} on {slope:?}: a corner is {above} m above the ground");
                }
                assert!(p.columns[1][1] > 0.8, "the pile still stands the right way up");
            }
        }
    }

    const NORTH: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn pile(index: usize, at: [f32; 2]) -> LogPile {
        LogPile::beside_road(index, at, &RoadPoint { xz: [0.0, 0.0], basis: NORTH }, &|_, _| 10.0)
    }

    #[test]
    fn a_pile_too_near_the_road_is_pushed_straight_away_from_it() {
        for (at, want) in [([0.0, 0.0], [ROAD_GAP_M, 0.0]), ([2.0, 0.0], [ROAD_GAP_M, 0.0]), ([0.0, -3.0], [0.0, -ROAD_GAP_M]), ([20.0, 5.0], [20.0, 5.0])] {
            let foot = pile(1, at).foot;
            assert!((foot[0] - want[0]).abs() < 1e-5 && (foot[2] - want[1]).abs() < 1e-5, "{at:?}: {foot:?}");
        }
    }

    #[test]
    fn the_logs_lie_across_the_road_heading() {
        let along = pile(0, [20.0, 0.0]).columns[2];
        assert!(along[0].abs() > 0.999 && along[2].abs() < 1e-6, "{along:?}");
    }

    #[test]
    fn the_solid_box_fits_the_drawn_logs() {
        for index in 0..12 {
            let p = pile(index, [20.0, 0.0]);
            let mut low = [f32::INFINITY; 3];
            let mut high = [f32::NEG_INFINITY; 3];
            for v in p.mesh(0) {
                let d = [v.pos[0] - p.foot[0], v.pos[1] - p.foot[1], v.pos[2] - p.foot[2]];
                for k in 0..3 {
                    low[k] = low[k].min(dot(d, p.columns[k]));
                    high[k] = high[k].max(dot(d, p.columns[k]));
                }
            }
            let size = p.size();
            for k in 0..3 {
                let drawn = high[k] - low[k];
                assert!((drawn - size[k]).abs() < 0.6, "pile {index} axis {k}: drawn {drawn}, solid {}", size[k]);
            }
        }
    }
}
