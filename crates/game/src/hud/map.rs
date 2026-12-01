//! The level map's screen maths and marker logic: zoom to fit, world/screen conversion, which markers are found and under the pointer, name placement (`level_map.gd`).

use super::discovery::Discovery;

pub type V = [f32; 2];

pub const PICK_PX: f32 = 20.0;
pub const NAME_GAP_PX: f32 = 12.0;
pub const NAME_PAD_PX: f32 = 3.0;
pub const REVEAL_TICK_S: f32 = 0.25;
pub const REVEAL_RADIUS_M: f64 = 250.0;
pub const REVEAL_FEATHER_M: f64 = 60.0;
pub const REVEAL_CELL_M: f64 = 10.0;
pub const FOG: [f32; 4] = [0.06, 0.058, 0.05, 1.0];
pub const ROUTE: [f32; 4] = [0.25, 0.8, 0.95, 1.0];

/// The map's pan and zoom: `size` is the screen rect it fills, `center` the world spot in the middle of it.
#[derive(Clone, Copy, Debug)]
pub struct MapView {
    pub size: V,
    pub center: V,
    pub zoom: f32,
    pub size_m: f32,
}

impl MapView {
    pub fn fit_zoom(&self) -> f32 {
        self.size[0].min(self.size[1]) / self.size_m
    }

    pub fn to_screen(&self, w: V) -> V {
        [self.size[0] / 2.0 + (w[0] - self.center[0]) * self.zoom, self.size[1] / 2.0 + (w[1] - self.center[1]) * self.zoom]
    }

    pub fn to_world(&self, s: V) -> V {
        [self.center[0] + (s[0] - self.size[0] / 2.0) / self.zoom, self.center[1] + (s[1] - self.size[1] / 2.0) / self.zoom]
    }

    /// The found teleport or shop (`points` are world spots) nearest screen spot `s` within `PICK_PX`.
    pub fn hovered(&self, found: &[V], s: V) -> Option<V> {
        let mut best: Option<(f32, V)> = None;
        for &p in found {
            let q = self.to_screen(p);
            let d = ((q[0] - s[0]).powi(2) + (q[1] - s[1]).powi(2)).sqrt();
            if d <= PICK_PX && best.map_or(true, |(bd, _)| d < bd) {
                best = Some((d, p));
            }
        }
        best.map(|b| b.1)
    }
}

/// The points the explored area reaches; only these show on the maps or can be teleported to.
pub fn known(d: &Discovery, points: &[V]) -> Vec<V> {
    points.iter().copied().filter(|&p| d.shown(p) > 0.0).collect()
}

pub fn nearest(points: &[V], w: V) -> Option<V> {
    let d2 = |p: &V| (p[0] - w[0]).powi(2) + (p[1] - w[1]).powi(2);
    points.iter().copied().min_by(|a, b| d2(a).total_cmp(&d2(b)))
}

/// True when the car should be stamped now rather than at the next tick: nothing stamped yet (fresh start) or it jumped far (teleport, saved pose).
pub fn reveal_now(revealed_at: Option<V>, at: V) -> bool {
    revealed_at.map_or(true, |r| ((at[0] - r[0]).powi(2) + (at[1] - r[1]).powi(2)).sqrt() > REVEAL_RADIUS_M as f32 * 0.5)
}

/// Stamps the car into the grid unless it has moved less than a cell since the last stamp; true if anything new showed.
pub fn reveal_at_car(d: &mut Discovery, revealed_at: &mut Option<V>, at: V) -> bool {
    if let Some(r) = *revealed_at {
        if ((at[0] - r[0]).powi(2) + (at[1] - r[1]).powi(2)).sqrt() < d.cell_m as f32 {
            return false;
        }
    }
    *revealed_at = Some(at);
    d.stamp(at, REVEAL_RADIUS_M, REVEAL_FEATHER_M)
}

/// Bounding box (x, y, w, h) of the points, grown by 10.
pub fn box_of(pts: &[V]) -> [f32; 4] {
    let Some(f) = pts.first() else { return [-10.0, -10.0, 20.0, 20.0] };
    let (mut lo, mut hi) = (*f, *f);
    for p in pts {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    [lo[0] - 10.0, lo[1] - 10.0, hi[0] - lo[0] + 20.0, hi[1] - lo[1] + 20.0]
}

fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
}

/// A name box (x, y, w, h) beside each marker: right of it, else left, else nudged up or down, so close names stack
/// rather than cover each other; `None` where no spot is free or the width is zero. `first` is placed before the rest.
pub fn place_names(anchors: &[V], widths: &[f32], line_h: f32, bounds: [f32; 4], first: Option<usize>) -> Vec<Option<[f32; 4]>> {
    let mut out = vec![None; anchors.len()];
    let mut taken: Vec<[f32; 4]> = anchors.iter().map(|a| [a[0] - 8.0, a[1] - 8.0, 16.0, 16.0]).collect();
    let mut order: Vec<usize> = (0..anchors.len()).collect();
    if let Some(f) = first.filter(|&f| f < anchors.len()) {
        order.retain(|&i| i != f);
        order.insert(0, f);
    }
    let step = line_h + NAME_PAD_PX * 2.0 + 2.0;
    for i in order {
        if widths[i] <= 0.0 {
            continue;
        }
        'spots: for k in [0.0f32, -1.0, 1.0, -2.0, 2.0, -3.0, 3.0] {
            let y = (anchors[i][1] - line_h / 2.0 + k * step).round();
            for x in [(anchors[i][0] + NAME_GAP_PX).round(), (anchors[i][0] - NAME_GAP_PX - widths[i]).round()] {
                let r = [x, y, widths[i].ceil(), line_h];
                let g = [r[0] - NAME_PAD_PX, r[1] - NAME_PAD_PX, r[2] + NAME_PAD_PX * 2.0, r[3] + NAME_PAD_PX * 2.0];
                let inside = g[0] >= bounds[0] && g[1] >= bounds[1] && g[0] + g[2] <= bounds[0] + bounds[2] && g[1] + g[3] <= bounds[1] + bounds[3];
                if !inside || taken.iter().any(|&o| overlaps(o, g)) {
                    continue;
                }
                out[i] = Some(r);
                taken.push(g);
                break 'spots;
            }
        }
    }
    out
}
