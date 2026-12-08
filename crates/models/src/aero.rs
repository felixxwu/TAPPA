//! Bolt-on aero kits (rear wing with struts and end caps, front splitter) built to fit a car's body: the wing's feet stand on the
//! surface under them and the splitter follows the shape of the nose. Car space: +x right, +y up, -z forward. Shared by the aero lab and the game.

use crate::prims::{extrude_geo, Outline};
use crate::Mesh;
use serde_json::Value;

type P = [f64; 3];

/// The kit's pieces, in the order `build` returns them.
pub const PIECES: [&str; 4] = ["surface", "struts", "endcaps", "splitter"];

const SPAN_STEPS: usize = 16;
/// How far a foot sinks into the panel under it, so no gap shows on a curved surface.
const SINK: f64 = 0.01;
/// The furthest a lip's underside reaches down for the body, so it overhangs a tailgate or pickup bed without walling it off.
const LIP_DROP: f64 = 0.15;

/// The car body as bare triangles, nine numbers each.
pub struct Body<'a>(pub &'a [f32]);

impl Body<'_> {
    /// The furthest along `axis` (towards `sign`) the body reaches on the line through `at` parallel to that axis.
    fn cast(&self, axis: usize, sign: f64, at: P) -> Option<f64> {
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut best: Option<f64> = None;
        for t in self.0.chunks_exact(9) {
            let v = |i: usize, k: usize| t[i * 3 + k] as f64;
            let det = (v(1, b) - v(2, b)) * (v(0, a) - v(2, a)) + (v(2, a) - v(1, a)) * (v(0, b) - v(2, b));
            if det.abs() < 1e-12 {
                continue;
            }
            let l0 = ((v(1, b) - v(2, b)) * (at[a] - v(2, a)) + (v(2, a) - v(1, a)) * (at[b] - v(2, b))) / det;
            let l1 = ((v(2, b) - v(0, b)) * (at[a] - v(2, a)) + (v(0, a) - v(2, a)) * (at[b] - v(2, b))) / det;
            let l2 = 1.0 - l0 - l1;
            if l0 < -1e-9 || l1 < -1e-9 || l2 < -1e-9 {
                continue;
            }
            let h = l0 * v(0, axis) + l1 * v(1, axis) + l2 * v(2, axis);
            if best.map_or(true, |m| h * sign > m * sign) {
                best = Some(h);
            }
        }
        best
    }

    /// The height of the body's upper surface at (x, z).
    pub fn top(&self, x: f64, z: f64) -> Option<f64> {
        self.cast(1, 1.0, [x, 0.0, z])
    }

    /// The foremost point of the body at (x, y): the lowest z.
    pub fn nose(&self, x: f64, y: f64) -> Option<f64> {
        self.cast(2, -1.0, [x, y, 0.0])
    }
}

fn num(v: &Value, k: &str, d: f64) -> f64 {
    v[k].as_f64().unwrap_or(d)
}

fn color(v: &Value) -> [f32; 3] {
    let c = |i: usize| v["color"][i].as_f64().unwrap_or(0.08) as f32;
    [c(0), c(1), c(2)]
}

fn points(v: &Value) -> Vec<[f64; 2]> {
    v.as_array().into_iter().flatten().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect()
}

/// Appends one closed solid, turned so its faces point outwards, with flat normals.
fn solid(mesh: &mut Mesh, mut tris: Vec<[P; 3]>, col: [f32; 3]) {
    let sub = |a: P, b: P| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: P, b: P| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let Some(o) = tris.first().map(|t| t[0]) else { return };
    let volume: f64 = tris.iter().map(|t| {
        let c = cross(sub(t[1], o), sub(t[2], o));
        let a = sub(t[0], o);
        a[0] * c[0] + a[1] * c[1] + a[2] * c[2]
    }).sum();
    for t in &mut tris {
        if volume < 0.0 {
            t.swap(1, 2);
        }
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l < 1e-12 {
            continue;
        }
        for p in t.iter() {
            mesh.pos.extend(p.map(|v| v as f32));
            mesh.nrm.extend(n.map(|v| (v / l) as f32));
            mesh.col.extend(col);
        }
    }
}

/// A skin over rings of the same length, closed at both ends.
fn loft(rings: &[Vec<P>]) -> Vec<[P; 3]> {
    let mut out = Vec::new();
    for w in rings.windows(2) {
        let n = w[0].len();
        for i in 0..n {
            let j = (i + 1) % n;
            out.push([w[0][i], w[0][j], w[1][j]]);
            out.push([w[0][i], w[1][j], w[1][i]]);
        }
    }
    for (ring, flip) in [(&rings[0], true), (&rings[rings.len() - 1], false)] {
        let mid = ring.iter().fold([0.0; 3], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]).map(|v| v / ring.len() as f64);
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            out.push(if flip { [mid, b, a] } else { [mid, a, b] });
        }
    }
    out
}

/// A strut: a bar `thick` across through `path`, `depth.0` long (front to back) at its foot and `depth.1` at its head. `top` tilts its last face to run along (y, z).
fn bar(path: &[P], thick: f64, depth: (f64, f64), top: Option<(f64, f64)>) -> Vec<[P; 3]> {
    let rings: Vec<Vec<P>> = (0..path.len())
        .map(|i| {
            let (a, b) = (path[i.saturating_sub(1)], path[(i + 1).min(path.len() - 1)]);
            let (dy, dz) = (b[1] - a[1], b[2] - a[2]);
            let l = dy.hypot(dz).max(1e-9);
            // Across the bar in the car's side plane.
            let (mut uy, mut uz) = (-dz / l, dy / l);
            if let Some((ty, tz)) = top.filter(|_| i == path.len() - 1) {
                let flip = if ty * uy + tz * uz < 0.0 { -1.0 } else { 1.0 };
                (uy, uz) = (ty * flip, tz * flip);
            }
            let p = path[i];
            let depth = depth.0 + (depth.1 - depth.0) * i as f64 / (path.len() - 1) as f64;
            let at = |x: f64, u: f64| [p[0] + x * thick / 2.0, p[1] + u * uy * depth / 2.0, p[2] + u * uz * depth / 2.0];
            vec![at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)]
        })
        .collect();
    loft(&rings)
}

/// Where the wing sits: its cross-section at any point across the span, `s` from -1 (left tip) to 1 (right tip).
struct Wing<'a> {
    body: &'a Body<'a>,
    s: &'a Value,
    profile: Vec<[f64; 2]>,
    /// Height of the wing's middle at the strut line, unused when it lies on the body.
    height: f64,
    conform: bool,
}

impl Wing<'_> {
    fn ring(&self, s: f64) -> Vec<P> {
        let v = self.s;
        let span = num(v, "span", 1.2);
        let chord = num(v, "chord", 0.25) * (1.0 + (num(v, "taper", 1.0) - 1.0) * s.abs());
        let angle = num(v, "angle", 0.0).to_radians();
        let x = s * span / 2.0;
        let z = num(v, "z", 1.5) + num(v, "sweep", 0.0) * s.abs();
        let arch = num(v, "arch", 0.0) * (1.0 - s * s);
        let (sin, cos) = angle.sin_cos();
        // A wing that lies on the body hangs from its front edge; a raised one turns about its middle.
        let pivot = if self.conform { 0.0 } else { 0.5 };
        let local = |p: &[f64; 2]| {
            let (u, w) = ((p[0] - pivot) * chord, p[1] * chord);
            [(u * sin + w * cos), (u * cos - w * sin)]
        };
        let lead = z - chord * cos / 2.0;
        let rest = |at: f64| self.body.top(x, at).or_else(|| self.body.top(x * 0.8, at)).or_else(|| self.body.top(0.0, at)).unwrap_or(self.height);
        let base = if self.conform { rest(lead) } else { self.height };
        self.profile
            .iter()
            .map(|p| {
                let [dy, dz] = local(p);
                let at_z = if self.conform { lead + dz } else { z + dz };
                let mut y = base + dy + arch;
                // The underside of a lip drops to the panel below it.
                if self.conform && p[1] <= 0.0 {
                    y = (rest(at_z) - SINK).max(y - LIP_DROP);
                }
                [x, y, at_z]
            })
            .collect()
    }

    /// The underside and top of the cross-section at `s`, at distance `z` along the car.
    fn faces_at(&self, s: f64, z: f64) -> (f64, f64) {
        let ring = self.ring(s);
        let crossing = (0..ring.len()).filter_map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let t = (z - a[2]) / (b[2] - a[2]);
            (0.0..=1.0).contains(&t).then(|| a[1] + (b[1] - a[1]) * t)
        });
        let (lo, hi) = crossing.fold((f64::MAX, f64::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)));
        if lo <= hi { (lo, hi) } else { (self.height, self.height) }
    }
}

/// A wing and its two uprights as one skin (the Charger Daytona's): the uprights turn into the wing through rounded corners.
/// The wing's `span` is the width between the feet; `struts.spacing` and the end caps are not used.
fn one_piece(surface: &mut Mesh, struts: &mut Mesh, body: &Body, s: &Value, st: &Value) {
    let profile = points(&s["profile"]);
    let (z, half, chord) = (num(s, "z", 1.5), num(s, "span", 1.2) / 2.0, num(s, "chord", 0.25));
    let (angle, arch) = (num(s, "angle", 0.0).to_radians(), num(s, "arch", 0.0));
    let (height, thick, depth) = (num(st, "height", 0.4), num(st, "thickness", 0.04), num(st, "depth", 0.2));
    let top_depth = num(st, "top_depth", depth);
    let foot_z = z + height * num(st, "lean", 0.0).to_radians().tan();
    let feet = [-half, half].map(|x| body.top(x, foot_z).or_else(|| body.top(0.0, foot_z)).unwrap_or(0.0));
    let wing_y = (feet[0] + feet[1]) / 2.0 + height;
    let radius = num(st, "radius", 0.1).min(height * 0.8).min(half * 0.5).max(0.005);
    // `half` is the feet; `top` is where the leaning uprights' lines cross the wing, and `trim` how far the corner starts short of that.
    let tilt = num(st, "tilt", 0.0).to_radians();
    let top = (half - height * tilt.tan()).max(radius * 2.0);
    let trim = radius * (1.0 - tilt.sin()) / tilt.cos();
    let (vmin, vmax) = profile.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    // The cross-section at (x, y) of the side-on outline, heading (tx, ty); `k` turns it from upright (0) into wing (1).
    let ring = |x: f64, y: f64, (tx, ty): (f64, f64), k: f64, upright: f64| -> Vec<P> {
        let rise = ((y - (wing_y - height)) / (height - radius)).clamp(0.0, 1.0);
        let up_depth = depth + (top_depth - depth) * rise;
        let long = up_depth + (chord - up_depth) * k;
        let (sin, cos) = (angle * k).sin_cos();
        let zc = if upright > 0.0 { foot_z + (z - foot_z) * rise } else { z };
        let lift = arch * (1.0 - (x / top).powi(2)).max(0.0) * k;
        profile
            .iter()
            .map(|p| {
                let u = (p[0] - 0.5) * long;
                let flat = ((p[1] - vmin) / (vmax - vmin).max(1e-9) - 0.5) * thick;
                let v = flat + ((p[1] - (vmin + vmax) / 2.0) * chord - flat) * k;
                // `v` runs outwards from the upright and upwards from the wing.
                let (nx, ny) = (-ty, tx);
                [x + nx * v, y + lift + ny * v * cos + u * sin, zc + u * cos - v * ny * sin]
            })
            .collect()
    };
    const BEND: usize = 6;
    let quarter = std::f64::consts::FRAC_PI_2;
    let corner = |side: f64, i: usize| {
        let k = i as f64 / BEND as f64;
        let (sin, cos) = ((1.0 - k) * (quarter - tilt)).sin_cos();
        ring(side * (top - trim + radius * sin), wing_y - radius + radius * cos, (cos, -side * sin), k, 1.0 - k)
    };
    let mut bow: Vec<Vec<P>> = (0..=BEND).map(|i| corner(-1.0, i)).collect();
    bow.extend((1..SPAN_STEPS).map(|i| ring((i as f64 / SPAN_STEPS as f64 * 2.0 - 1.0) * (top - trim), wing_y, (1.0, 0.0), 1.0, 0.0)));
    bow.extend((0..=BEND).rev().map(|i| corner(1.0, i)));
    solid(surface, loft(&bow), color(s));
    for (side, foot) in [-1.0, 1.0].into_iter().zip(feet) {
        let legs = [ring(side * half, foot - SINK, (tilt.sin(), -side * tilt.cos()), 0.0, 1.0), corner(side, 0)];
        solid(struts, loft(&legs), color(s));
    }
}

fn splitter(mesh: &mut Mesh, body: &Body, v: &Value) {
    let width = num(v, "width", 0.0);
    if width <= 0.0 {
        return;
    }
    let (y, thick, protrude, depth, corner) = (num(v, "y", -0.2), num(v, "thickness", 0.025), num(v, "protrude", 0.08), num(v, "depth", 0.2), num(v, "corner", 0.0));
    // Tipping the plate about the line where it meets the nose; positive lifts the front edge.
    let slope = num(v, "angle", 0.0).to_radians().tan();
    const STEPS: usize = 24;
    // The nose at each station: the foremost bodywork in the band just above the plate.
    let found: Vec<Option<f64>> = (0..=STEPS)
        .map(|i| {
            let x = (i as f64 / STEPS as f64 - 0.5) * width;
            (0..8).filter_map(|k| body.nose(x, y + k as f64 * 0.04)).reduce(f64::min)
        })
        .collect();
    let nose: Vec<f64> = (0..=STEPS)
        .map(|i| (0..=STEPS).find_map(|d| [i.checked_sub(d), Some(i + d)].into_iter().flatten().find_map(|j| found.get(j).copied().flatten())).unwrap_or(0.0))
        .collect();
    let rings: Vec<Vec<P>> = (0..=STEPS)
        .map(|i| {
            let s = i as f64 / STEPS as f64 * 2.0 - 1.0;
            let x = s * width / 2.0;
            let front = nose[i] - protrude + corner * s.abs().powi(4);
            let back = nose[i] + depth;
            let (yf, yb) = (y + (nose[i] - front) * slope, y + (nose[i] - back) * slope);
            vec![[x, yf, front], [x, yb, back], [x, yb - thick, back], [x, yf - thick, front]]
        })
        .collect();
    solid(mesh, loft(&rings), color(v));
    if v["rods"].as_bool() == Some(true) {
        for side in [-1.0, 1.0] {
            let i = (STEPS as f64 * (0.5 + side * 0.3)).round() as usize;
            let x = (i as f64 / STEPS as f64 - 0.5) * width;
            let rise = num(v, "rod_height", 0.18);
            let foot = [x, y + protrude * 0.7 * slope, nose[i] - protrude * 0.7];
            let head = [x, y + rise, body.nose(x, y + rise).unwrap_or(nose[i]) + SINK];
            solid(mesh, bar(&[foot, head], 0.012, (0.012, 0.012), None), [0.6, 0.62, 0.65]);
        }
    }
}

/// Car `id`'s kit as the aero lab saved it; null for a car without one.
pub fn kit(id: &str) -> Value {
    serde_json::from_str::<Value>(include_str!("../../../config/catalogue/aero_kits.json")).map_or(Value::Null, |mut all| all["cars"][id].take())
}

/// The kit `kit` (a car's entry in `aero_kits.json`) fitted to `body`: one mesh per entry of `PIECES`.
pub fn build(body: &Body, kit: &Value) -> [Mesh; 4] {
    let mut out: [Mesh; 4] = Default::default();
    let [surface, struts, caps, split] = &mut out;
    let (s, st, ec) = (&kit["surface"], &kit["struts"], &kit["endcaps"]);
    let profile = points(&s["profile"]);
    let wing = profile.len() >= 3 && num(s, "span", 0.0) > 0.0;
    let joined = st["shape"] == "blend" && s["conform"] != true;
    if wing && joined {
        one_piece(surface, struts, body, s, st);
    } else if wing {
        let conform = s["conform"].as_bool() == Some(true);
        let (z, span) = (num(s, "z", 1.5), num(s, "span", 1.2));
        let shape = if conform { "none" } else { st["shape"].as_str().unwrap_or("none") };
        let (height, spacing, lean) = (num(st, "height", 0.2), num(st, "spacing", 0.8).min(span), num(st, "lean", 0.0).to_radians());
        let foot_z = z + height * lean.tan() - if shape == "swan" { num(s, "chord", 0.25) * 0.7 } else { 0.0 };
        let foot = |x: f64| body.top(x, foot_z).or_else(|| body.top(0.0, foot_z)).unwrap_or(0.0);
        let ground = (foot(-spacing / 2.0) + foot(spacing / 2.0)) / 2.0;
        let wing = Wing { body, s, profile, height: ground + height, conform };
        let rings: Vec<Vec<P>> = (0..=SPAN_STEPS).map(|i| wing.ring(i as f64 / SPAN_STEPS as f64 * 2.0 - 1.0)).collect();
        solid(surface, loft(&rings), color(s));
        if shape != "none" {
            let (thick, depth) = (num(st, "thickness", 0.03), num(st, "depth", 0.1));
            let depth = (depth, num(st, "top_depth", depth));
            // Where each strut's head ends up once it leans in towards the other.
            let head = (spacing / 2.0 - height * num(st, "tilt", 0.0).to_radians().tan()).max(0.02);
            for side in [-1.0, 1.0] {
                let x = side * spacing / 2.0;
                let top_x = side * head;
                let k = 2.0 * top_x / span;
                let attach_z = z + num(s, "sweep", 0.0) * k.abs();
                let (low, high) = wing.faces_at(k, attach_z);
                let start = [x, foot(x) - SINK, foot_z];
                // A swan neck rises in front of the wing and hangs it from above.
                let path = if shape == "swan" {
                    let over = high + 0.07;
                    vec![start, [x + (top_x - x) * 0.7, start[1] + (over - start[1]) * 0.7, foot_z], [top_x, over, foot_z + (attach_z - foot_z) * 0.45], [top_x, over - 0.01, attach_z - (attach_z - foot_z) * 0.15], [top_x, high - SINK, attach_z]]
                } else {
                    vec![start, [top_x, (low + high) / 2.0, attach_z]]
                };
                let chord = num(s, "angle", 0.0).to_radians().sin_cos();
                solid(struts, bar(&path, thick, depth, Some(chord)), color(st));
            }
        }
        let outline = points(&ec["outline"]);
        if outline.len() >= 3 {
            let (h, len, thick) = (num(ec, "height", 0.15), num(ec, "length", 0.3), num(ec, "thickness", 0.015));
            for side in [-1.0, 1.0] {
                let ring = wing.ring(side);
                let n = ring.len() as f64;
                let mid = ring.iter().fold([0.0; 2], |a, p| [a[0] + p[1] / n, a[1] + p[2] / n]);
                let pts: Vec<[f64; 2]> = outline.iter().map(|p| [p[0] * len, p[1] * h]).collect();
                let geo = extrude_geo(Outline::from_points(&pts), thick);
                let tris = geo.chunks_exact(3).map(|t| [0, 1, 2].map(|i| [side * span / 2.0 + t[i].p[2], mid[0] + t[i].p[1], mid[1] + t[i].p[0]])).collect();
                solid(caps, tris, color(ec));
            }
        }
    }
    splitter(split, body, &kit["splitter"]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A block car whose deck is at y = 1 and whose nose is a point: further back the further from the middle.
    fn wedge() -> Vec<f32> {
        let (nose, side, tail) = (-2.0, -1.5, 2.0);
        let mut out = Vec::new();
        let mut quad = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]| [a, b, c, a, c, d].iter().for_each(|p| out.extend(p));
        for x in [-1.0f32, 1.0] {
            quad([0.0, 0.0, nose], [x, 0.0, side], [x, 1.0, side], [0.0, 1.0, nose]);
            quad([0.0, 1.0, nose], [x, 1.0, side], [x, 1.0, tail], [0.0, 1.0, tail]);
        }
        out
    }

    fn low(m: &Mesh, k: usize) -> f64 {
        m.pos.chunks_exact(3).map(|p| p[k] as f64).fold(f64::MAX, f64::min)
    }

    #[test]
    fn struts_stand_on_the_body_and_a_taller_strut_lifts_the_wing() {
        let car = wedge();
        let kit = |h: f64| json!({"surface": {"profile": [[0, 0], [1, 0], [0.5, 0.1]], "z": 1.5, "span": 1.2}, "struts": {"shape": "post", "height": h}});
        let (short, tall) = (build(&Body(&car), &kit(0.2)), build(&Body(&car), &kit(0.5)));
        assert!((low(&short[1], 1) - (1.0 - SINK)).abs() < 0.05);
        assert!(low(&tall[0], 1) > low(&short[0], 1) + 0.2);
    }

    #[test]
    fn the_top_of_a_strut_lies_along_the_wing() {
        let car = wedge();
        let kit = json!({"surface": {"profile": [[0, 0], [1, 0], [0.5, 0.1]], "z": 1.5, "span": 1.2, "angle": 20}, "struts": {"shape": "post", "height": 0.3}});
        let m = &build(&Body(&car), &kit)[1];
        let mut top: Vec<&[f32]> = m.pos.chunks_exact(3).filter(|p| p[0] > 0.0).collect();
        top.sort_by(|a, b| b[1].total_cmp(&a[1]));
        let first = top[0];
        let next = top.iter().find(|p| p[0] == first[0] && (p[2] - first[2]).abs() > 0.01).unwrap();
        assert!(((first[1] - next[1]) / (first[2] - next[2]) - 20f32.to_radians().tan()).abs() < 0.01);
    }

    #[test]
    fn a_lip_hanging_over_a_drop_does_not_reach_down_to_it() {
        // A deck at y = 1 that ends at z = 0, with a floor far below behind it.
        let car: Vec<f32> = [[-1.0, 1.0, -2.0], [1.0, 1.0, -2.0], [0.0, 1.0, 0.0], [-3.0, 0.0, -2.0], [3.0, 0.0, -2.0], [0.0, 0.0, 6.0]].concat();
        let kit = json!({"surface": {"profile": [[0, 0], [1, 0], [1, 0.3]], "z": 0.0, "span": 0.2, "chord": 0.4, "conform": true}});
        assert!(low(&build(&Body(&car), &kit)[0], 1) > 0.8);
    }

    #[test]
    fn a_blended_wing_is_one_piece_from_the_body_to_its_full_width() {
        let car = wedge();
        let kit = json!({"surface": {"profile": [[0, 0], [1, 0], [0.5, 0.1]], "z": 1.5, "span": 1.2, "chord": 0.2}, "struts": {"shape": "blend", "height": 0.4, "radius": 0.1}});
        let m = build(&Body(&car), &kit);
        let high = |m: &Mesh, k: usize| m.pos.chunks_exact(3).map(|p| p[k] as f64).fold(f64::MIN, f64::max);
        // The uprights end where the wing's corners start.
        assert!((high(&m[1], 1) - low(&m[0], 1)).abs() < 0.03);
        assert!(low(&m[1], 1) < 1.0 && (high(&m[0], 0) - 0.6).abs() < 0.05 && m[2].pos.is_empty());
    }

    #[test]
    fn leaning_struts_in_narrows_their_heads_and_not_their_feet() {
        let car = wedge();
        for shape in ["post", "swan", "blend"] {
            let kit = |tilt: f64| json!({"surface": {"profile": [[0, 0], [1, 0], [0.5, 0.1]], "z": 1.5, "span": 1.2}, "struts": {"shape": shape, "height": 0.4, "spacing": 1.0, "tilt": tilt}});
            // The widest the struts are near the body and near the wing.
            let width = |tilt: f64, low: bool| build(&Body(&car), &kit(tilt))[1].pos.chunks_exact(3).filter(|p| if low { p[1] < 1.05 } else { p[1] > 1.2 }).map(|p| p[0].abs()).fold(0.0, f32::max);
            assert!(width(20.0, false) < width(0.0, false) - 0.05, "{shape}");
            assert!((width(20.0, true) - width(0.0, true)).abs() < 0.03, "{shape}");
        }
    }

    #[test]
    fn a_splitter_angle_lifts_its_front_edge() {
        let car = wedge();
        let front_y = |angle: f64| {
            let m = &build(&Body(&car), &json!({"splitter": {"width": 1.0, "y": 0.2, "protrude": 0.2, "angle": angle}}))[3];
            m.pos.chunks_exact(3).min_by(|a, b| a[2].total_cmp(&b[2])).unwrap()[1]
        };
        assert!(front_y(10.0) > front_y(0.0) + 0.02);
    }

    #[test]
    fn the_splitter_follows_the_nose() {
        let car = wedge();
        let m = &build(&Body(&car), &json!({"splitter": {"width": 1.6, "y": 0.2, "protrude": 0.1}}))[3];
        let front = |x: f64| m.pos.chunks_exact(3).filter(|p| (p[0] as f64 - x).abs() < 1e-3).map(|p| p[2] as f64).fold(f64::MAX, f64::min);
        assert!(front(0.0) < front(0.8) - 0.3);
    }
}
