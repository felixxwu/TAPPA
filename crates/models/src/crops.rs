//! A crop plot as one merged mesh: tilled soil with rows of plants, for any convex polygon and row direction (the level's `plots`).
//! Uses the building atlas's white cell and vertex colours, so a plot is one material and one draw; `detail` 0..=2 gives its LODs.

use crate::buildings::{Builder, V3};
use crate::{Mesh, Rng};

/// "Empty" is bare tilled soil, no rows.
pub const CROPS: [&str; 7] = ["Wheat", "Maize", "Potatoes", "Cabbages", "Sunflowers", "Oilseed rape", "Empty"];

/// Largest error against full detail, in metres, of detail levels 1 and 2.
/// Level 1 replaces single plants by a solid strip per row (~0.3 m, so from 170 m at 65 degrees); level 2 drops the rows' colour variation and gaps (~0.75 m, from 420 m).
pub const LOD_ERRORS_M: [f64; 2] = [0.3, 0.75];

const SOIL: [f64; 3] = [0.30, 0.20, 0.13];
const RIDGE: [f64; 3] = [0.48, 0.33, 0.21];
const HEADLAND_M: f64 = 1.2;
const PIECE_M: f64 = 2.5;
const SOIL_CELL_M: f64 = 3.0;
const SOIL_LIFT: f64 = 0.06;
/// Bare soil between one pair of rows and the next.
const ALLEY_M: f64 = 1.8;

struct Spec {
    /// Distance between rows and between plants along a row (metres), height and colour of the crop.
    gap: f64,
    step: f64,
    height: f64,
    colour: [f64; 3],
}

/// The atlas strip holding a crop's repeating texture.
fn texture(crop: &str) -> &'static str {
    match crop {
        "Wheat" => "wheat",
        "Maize" => "maize",
        "Potatoes" => "potatoes",
        "Cabbages" => "cabbages",
        "Sunflowers" => "sunflowers",
        _ => "rape",
    }
}

fn spec(crop: &str) -> Option<Spec> {
    Some(match crop {
        "Wheat" => Spec { gap: 0.8, step: 0.0, height: 0.8, colour: [0.80, 0.66, 0.30] },
        "Maize" => Spec { gap: 1.1, step: 0.35, height: 2.0, colour: [0.30, 0.52, 0.17] },
        "Potatoes" => Spec { gap: 1.1, step: 0.4, height: 0.45, colour: [0.20, 0.42, 0.14] },
        "Cabbages" => Spec { gap: 1.0, step: 0.6, height: 0.3, colour: [0.50, 0.68, 0.38] },
        "Sunflowers" => Spec { gap: 1.1, step: 0.5, height: 1.8, colour: [0.28, 0.48, 0.15] },
        "Oilseed rape" => Spec { gap: 0.8, step: 0.0, height: 1.0, colour: [0.95, 0.84, 0.14] },
        "Empty" => Spec { gap: 1.0, step: 0.0, height: 0.0, colour: SOIL },
        _ => return None,
    })
}

/// A triangle facing away from `inside`, textured from the atlas strip `tex` (tinted by the builder's colour).
fn tri(m: &mut Builder, a: V3, b: V3, c: V3, inside: V3, tex: &str) {
    let n = b.plus(a, -1.0).cross(c.plus(a, -1.0)).norm();
    let centre = V3((a.0 + b.0 + c.0) / 3.0, (a.1 + b.1 + c.1) / 3.0, (a.2 + b.2 + c.2) / 3.0);
    let (b, c, n) = if n.dot(centre.plus(inside, -1.0)) < 0.0 { (c, b, n.neg()) } else { (b, c, n) };
    face(m, a, b, c, n, tex);
}

/// A triangle with outward normal `n`, its texture laid on the face's own plane in metres.
fn face(m: &mut Builder, a: V3, b: V3, c: V3, n: V3, tex: &str) {
    let u = b.plus(a, -1.0).norm();
    m.poly(&[a, b, c], u, n.cross(u), tex);
}

/// A `sides`-sided cone of base radius `r` and height `h` standing on (x, y, z), its tip leaning by `lean`.
fn cone(m: &mut Builder, p: V3, r: f64, h: f64, sides: usize, lean: (f64, f64), tex: &str) {
    let tip = V3(p.0 + lean.0, p.1 + h, p.2 + lean.1);
    let inside = V3(p.0, p.1 + h * 0.3, p.2);
    for i in 0..sides {
        let (a0, a1) = (i as f64 / sides as f64 * std::f64::consts::TAU, (i + 1) as f64 / sides as f64 * std::f64::consts::TAU);
        tri(m, V3(p.0 + r * a0.cos(), p.1, p.2 + r * a0.sin()), V3(p.0 + r * a1.cos(), p.1, p.2 + r * a1.sin()), tip, inside, tex);
    }
}

/// A box lying from `a` to `b`, `w` wide and `h` high, standing on the ground at height `ya` under `a` and `yb` under `b`.
fn strip(m: &mut Builder, a: (f64, f64), b: (f64, f64), w: f64, h: f64, (ya, yb): (f64, f64), tex: &str) {
    let (dx, dz) = (b.0 - a.0, b.1 - a.1);
    let l = dx.hypot(dz);
    if l < 1e-6 {
        return;
    }
    let (nx, nz) = (-dz / l * w / 2.0, dx / l * w / 2.0);
    let c = |p: (f64, f64), s: f64, y: f64, up: f64| V3(p.0 + nx * s, y + up, p.1 + nz * s);
    let inside = V3((a.0 + b.0) / 2.0, (ya + yb) / 2.0 + h / 2.0, (a.1 + b.1) / 2.0);
    let top = [c(a, -1.0, ya, h), c(b, -1.0, yb, h), c(b, 1.0, yb, h), c(a, 1.0, ya, h)];
    let base = [c(a, -1.0, ya, 0.0), c(b, -1.0, yb, 0.0), c(b, 1.0, yb, 0.0), c(a, 1.0, ya, 0.0)];
    for i in 0..4 {
        let j = (i + 1) % 4;
        tri(m, top[i], top[j], base[i], inside, tex);
        tri(m, top[j], base[j], base[i], inside, tex);
    }
    tri(m, top[0], top[1], top[2], inside, tex);
    tri(m, top[0], top[2], top[3], inside, tex);
}

/// A strip along a row from `a` to `b`, cut into pieces that each follow the ground.
fn row_strip(m: &mut Builder, a: (f64, f64), b: (f64, f64), w: f64, h: f64, lift: f64, ground: &dyn Fn(f64, f64) -> f64, tex: &str) {
    let pieces = ((b.0 - a.0).hypot(b.1 - a.1) / PIECE_M).ceil().max(1.0) as usize;
    let at = |k: usize| (a.0 + (b.0 - a.0) * k as f64 / pieces as f64, a.1 + (b.1 - a.1) * k as f64 / pieces as f64);
    for k in 0..pieces {
        let (p, q) = (at(k), at(k + 1));
        strip(m, p, q, w, h, (ground(p.0, p.1) + lift, ground(q.0, q.1) + lift), tex);
    }
}

/// The soil sheet over the polygon as rings of triangles from its middle outwards, so it can follow the ground.
fn soil(m: &mut Builder, pts: &[(f64, f64)], ground: &dyn Fn(f64, f64) -> f64) {
    let reach = pts.iter().map(|p| p.0.hypot(p.1)).fold(0.0, f64::max);
    let rings = (reach / SOIL_CELL_M).ceil().max(1.0) as usize;
    let mut boundary = vec![];
    for (i, &p) in pts.iter().enumerate() {
        let q = pts[(i + 1) % pts.len()];
        let n = ((q.0 - p.0).hypot(q.1 - p.1) / SOIL_CELL_M).ceil().max(1.0) as usize;
        boundary.extend((0..n).map(|k| (p.0 + (q.0 - p.0) * k as f64 / n as f64, p.1 + (q.1 - p.1) * k as f64 / n as f64)));
    }
    let at = |k: usize, i: usize| {
        let b = boundary[i % boundary.len()];
        let f = k as f64 / rings as f64;
        V3(b.0 * f, ground(b.0 * f, b.1 * f) + SOIL_LIFT, b.1 * f)
    };
    let mut up = |a: V3, b: V3, c: V3| {
        let flip = b.plus(a, -1.0).cross(c.plus(a, -1.0)).1 < 0.0;
        let (b, c) = if flip { (c, b) } else { (b, c) };
        let n = b.plus(a, -1.0).cross(c.plus(a, -1.0)).norm();
        face(m, a, b, c, n, "soil");
    };
    for i in 0..boundary.len() {
        up(V3(0.0, ground(0.0, 0.0) + SOIL_LIFT, 0.0), at(1, i), at(1, i + 1));
        for k in 1..rings {
            up(at(k, i), at(k + 1, i), at(k + 1, i + 1));
            up(at(k, i), at(k + 1, i + 1), at(k, i + 1));
        }
    }
}

/// The parameter range along direction `d` where the line `n.x = o` lies inside the convex polygon.
fn span(pts: &[(f64, f64)], n: (f64, f64), d: (f64, f64), o: f64) -> Option<(f64, f64)> {
    let mut ts = vec![];
    for (i, &p) in pts.iter().enumerate() {
        let q = pts[(i + 1) % pts.len()];
        let (np, nq) = (n.0 * p.0 + n.1 * p.1, n.0 * q.0 + n.1 * q.1);
        if (nq - np).abs() < 1e-9 {
            continue;
        }
        let s = (o - np) / (nq - np);
        if (0.0..=1.0).contains(&s) {
            ts.push(d.0 * (p.0 + s * (q.0 - p.0)) + d.1 * (p.1 + s * (q.1 - p.1)));
        }
    }
    let lo = ts.iter().cloned().fold(f64::INFINITY, f64::min);
    let hi = ts.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    (ts.len() >= 2 && hi > lo).then_some((lo, hi))
}

/// One plot of `crop` over the convex polygon `pts` (metres, x east, z south), rows running along compass `rows_deg` (0 north, 90 east).
/// The mesh is centred on the polygon's middle, so it sits at the plot's centroid; `ground(x, z)` is the terrain height there (centred coordinates) relative to the middle, and the mesh follows it.
pub fn build(crop: &str, seed: u32, pts: &[(f64, f64)], rows_deg: f64, detail: u8, ground: &dyn Fn(f64, f64) -> f64) -> Option<Mesh> {
    let sp = spec(crop)?;
    if pts.len() < 3 {
        return None;
    }
    let mut rng = Rng::new(seed ^ 0x5eed);
    let (cx, cz) = (pts.iter().map(|p| p.0).sum::<f64>() / pts.len() as f64, pts.iter().map(|p| p.1).sum::<f64>() / pts.len() as f64);
    let pts: Vec<(f64, f64)> = pts.iter().map(|p| (p.0 - cx, p.1 - cz)).collect();
    let h = rows_deg.to_radians();
    let d = (h.sin(), -h.cos());
    let n = (-d.1, d.0);

    let mut m = Builder::default();
    m.tint = Some(SOIL);
    soil(&mut m, &pts, ground);
    if crop == "Empty" {
        return Some(m.finish());
    }
    let tex = texture(crop);

    let across: Vec<f64> = pts.iter().map(|p| p.0 * n.0 + p.1 * n.1).collect();
    let (lo, hi) = (across.iter().cloned().fold(f64::INFINITY, f64::min) + HEADLAND_M, across.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - HEADLAND_M);
    let mut i = 0usize;
    loop {
        let o = lo + (i / 2) as f64 * (sp.gap + ALLEY_M) + (i % 2) as f64 * sp.gap;
        if o > hi {
            break;
        }
        if let Some((t0, t1)) = span(&pts, n, d, o) {
            let (t0, t1) = (t0 + HEADLAND_M, t1 - HEADLAND_M);
            if t1 > t0 {
                let at = |t: f64| (n.0 * o + d.0 * t, n.1 * o + d.1 * t);
                let shade = 0.88 + rng.next() * 0.24;
                let tint = [sp.colour[0] * shade, sp.colour[1] * shade, sp.colour[2] * shade];
                m.tint = Some(RIDGE);
                row_strip(&mut m, at(t0 - 0.4), at(t1 + 0.4), sp.gap * 0.85, 0.15, SOIL_LIFT, ground, "soil");
                m.tint = Some(tint);
                if sp.step == 0.0 || detail >= 1 {
                    let w = sp.gap * 0.4;
                    let hgt = if sp.step == 0.0 { sp.height } else { sp.height * 0.7 } + 0.12;
                    row_strip(&mut m, at(t0), at(t1), w, hgt, SOIL_LIFT, ground, tex);
                } else {
                    let mut t = t0;
                    while t <= t1 {
                        let (x, z) = at(t);
                        let (x, z) = (x + (rng.next() - 0.5) * 0.1, z + (rng.next() - 0.5) * 0.1);
                        let g = ground(x, z) + SOIL_LIFT + 0.12;
                        let p = V3(x, g, z);
                        let k = 0.85 + rng.next() * 0.3;
                        match crop {
                            "Maize" => cone(&mut m, p, 0.2, sp.height * k, 4, ((rng.next() - 0.5) * 0.2, (rng.next() - 0.5) * 0.2), tex),
                            "Potatoes" => cone(&mut m, p, 0.24, sp.height * k, 5, (0.0, 0.0), tex),
                            "Cabbages" => cone(&mut m, p, 0.26, sp.height * k, 6, (0.0, 0.0), tex),
                            _ => {
                                cone(&mut m, p, 0.05, sp.height * k, 4, (0.0, 0.0), tex);
                                m.tint = Some([0.95, 0.75, 0.10]);
                                cone(&mut m, V3(x, g + sp.height * k, z), 0.24, 0.1, 6, (0.0, 0.0), tex);
                                m.tint = Some(tint);
                            }
                        }
                        t += sp.step;
                    }
                }
            }
        }
        i += 1;
    }
    Some(m.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAT: fn(f64, f64) -> f64 = |_, _| 0.0;
    const SQUARE: [(f64, f64); 4] = [(0.0, 0.0), (30.0, 0.0), (30.0, 20.0), (0.0, 20.0)];

    fn bounds(m: &Mesh) -> ([f32; 3], [f32; 3]) {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in m.pos.chunks(3) {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    }

    #[test]
    fn every_crop_builds_and_stays_inside_the_plot() {
        for c in CROPS {
            let m = build(c, 1, &SQUARE, 30.0, 0, &FLAT).unwrap_or_else(|| panic!("{c}"));
            assert!(m.tris() > 10, "{c}");
            let (lo, hi) = bounds(&m);
            assert!(lo[0] >= -15.5 && hi[0] <= 15.5 && lo[2] >= -10.5 && hi[2] <= 10.5, "{c} {lo:?} {hi:?}");
            assert!(lo[1] >= -1e-6, "{c}");
        }
        assert!(build("Turnips", 1, &SQUARE, 0.0, 0, &FLAT).is_none());
    }

    #[test]
    fn rows_run_along_the_given_direction() {
        let rows = |deg: f64| {
            let m = build("Wheat", 1, &SQUARE, deg, 2, &FLAT).unwrap();
            let up: Vec<_> = m.pos.chunks(9).filter(|t| t[1] > 0.5 && t[4] > 0.5 && t[7] > 0.5).collect();
            let (mut sx, mut sz) = (0.0f32, 0.0f32);
            for t in &up {
                sx += (t[0] - t[3]).abs() + (t[3] - t[6]).abs();
                sz += (t[2] - t[5]).abs() + (t[5] - t[8]).abs();
            }
            (sx, sz)
        };
        let (ew_x, ew_z) = rows(90.0);
        assert!(ew_x > ew_z, "east-west rows are mostly long in x");
        let (ns_x, ns_z) = rows(0.0);
        assert!(ns_z > ns_x, "north-south rows are mostly long in z");
    }

    #[test]
    fn coarser_detail_has_fewer_triangles() {
        for c in ["Maize", "Cabbages", "Sunflowers", "Potatoes"] {
            let full = build(c, 1, &SQUARE, 10.0, 0, &FLAT).unwrap().tris();
            assert!(build(c, 1, &SQUARE, 10.0, 1, &FLAT).unwrap().tris() < full, "{c}");
        }
    }

    #[test]
    fn the_polygon_may_be_wound_either_way_and_is_centred() {
        let rev: Vec<_> = SQUARE.iter().rev().cloned().collect();
        let a = build("Maize", 3, &SQUARE, 0.0, 1, &FLAT).unwrap();
        let b = build("Maize", 3, &rev, 0.0, 1, &FLAT).unwrap();
        assert_eq!(a.tris(), b.tris());
        let (lo, hi) = bounds(&a);
        assert!((lo[0] + hi[0]).abs() < 1.0 && (lo[2] + hi[2]).abs() < 1.0);
    }
}

#[cfg(test)]
mod slope_tests {
    use super::*;

    #[test]
    fn the_plot_follows_a_slope() {
        let square = [(0.0, 0.0), (30.0, 0.0), (30.0, 20.0), (0.0, 20.0)];
        let m = build("Maize", 1, &square, 0.0, 1, &|x, _| x * 0.2).unwrap();
        let ys: Vec<f32> = m.pos.chunks(3).map(|p| p[1]).collect();
        let (lo, hi) = (ys.iter().cloned().fold(f32::MAX, f32::min), ys.iter().cloned().fold(f32::MIN, f32::max));
        assert!(lo < -2.5 && hi > 2.5, "a 20% slope over 30 m spans about 6 m: {lo} {hi}");
    }
}
