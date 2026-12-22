//! Procedural low-poly spectators: faceless peg figures built from a handful of primitives.

use crate::{Mesh, Rng};
use std::f64::consts::PI;

const SKIN: [&str; 6] = ["#f3d2b8", "#e8b896", "#d29a72", "#b07650", "#87573a", "#5c3a26"];
const HAIR: [&str; 8] = ["#1c1714", "#3b2a1e", "#6b4a2e", "#7d6650", "#a8956f", "#7a5548", "#9a9a9a", "#cfcbc3"];
const JACKET: [&str; 18] = ["#24345a", "#24345a", "#1e1e22", "#1e1e22", "#4a4d55", "#7d8187", "#4f5a32", "#7f7456", "#a3906a", "#2f5a3a", "#44607e", "#5e3a3c", "#7a4a40", "#3e5578", "#7a3a3a", "#cfccc4", "#a8924a", "#4a6b6b"];
const TROUSERS: [&str; 11] = ["#44526a", "#44526a", "#29405e", "#6a7d96", "#1f2024", "#4d5156", "#24304a", "#7a6e55", "#38452f", "#5a4632", "#9c9580"];
const ACCENT: [&str; 6] = ["#d6d0bc", "#7a3a3a", "#b5a04e", "#4a6a4c", "#4a6080", "#111"];
const WIDTH: f64 = 1.265;
const MARSHAL: &str = "#ee6a12";
const STRIPE: &str = "#e6e8ea";

pub const POSE_NAMES: [&str; 3] = ["stand", "camera", "umbrella"];

type V3 = [f64; 3];

pub struct Opts {
    pub marshals: bool,
    pub rain: bool,
    pub pose: String,
    pub hair: String,
    pub jacket: String,
}

fn expand(vertices: &[V3], indices: &[usize]) -> Vec<V3> {
    indices.iter().map(|&i| vertices[i]).collect()
}

fn cylinder(radius_top: f64, radius_bottom: f64, height: f64, segs: usize, open: bool) -> Vec<V3> {
    let (mut vs, mut idx): (Vec<V3>, Vec<usize>) = (vec![], vec![]);
    let half = height / 2.0;
    let rows = [(radius_top, half), (radius_bottom, -half)];
    for (radius, y) in rows {
        for x in 0..=segs {
            let theta = x as f64 / segs as f64 * 2.0 * PI;
            vs.push([radius * theta.sin(), y, radius * theta.cos()]);
        }
    }
    let row = segs + 1;
    for x in 0..segs {
        let (a, b, c, d) = (x, row + x, row + x + 1, x + 1);
        idx.extend([a, b, d, b, c, d]);
    }
    if !open {
        for (top, radius) in [(true, radius_top), (false, radius_bottom)] {
            if radius <= 0.0 {
                continue;
            }
            let sign = if top { 1.0 } else { -1.0 };
            let centre = vs.len();
            for _ in 0..segs {
                vs.push([0.0, half * sign, 0.0]);
            }
            let ring = vs.len();
            for x in 0..=segs {
                let theta = x as f64 / segs as f64 * 2.0 * PI;
                vs.push([radius * theta.sin(), half * sign, radius * theta.cos()]);
            }
            for x in 0..segs {
                let (c, i) = (centre + x, ring + x);
                if top {
                    idx.extend([i, i + 1, c]);
                } else {
                    idx.extend([i + 1, i, c]);
                }
            }
        }
    }
    expand(&vs, &idx)
}

fn box_geo(w: f64, h: f64, d: f64) -> Vec<V3> {
    crate::prims::box_geo(w, h, d).into_iter().map(|v| v.p).collect()
}

fn icosahedron(radius: f64) -> Vec<V3> {
    let t = (1.0 + 5f64.sqrt()) / 2.0;
    let vs: [V3; 12] = [[-1.0, t, 0.0], [1.0, t, 0.0], [-1.0, -t, 0.0], [1.0, -t, 0.0], [0.0, -1.0, t], [0.0, 1.0, t], [0.0, -1.0, -t], [0.0, 1.0, -t], [t, 0.0, -1.0], [t, 0.0, 1.0], [-t, 0.0, -1.0], [-t, 0.0, 1.0]];
    let faces = [
        0, 11, 5, 0, 5, 1, 0, 1, 7, 0, 7, 10, 0, 10, 11, 1, 5, 9, 5, 11, 4, 11, 10, 2, 10, 7, 6, 7, 1, 8, 3, 9, 4, 3, 4, 2, 3, 2, 6, 3, 6, 8, 3, 8, 9, 4, 9, 5, 2, 4, 11, 6, 2, 10, 8, 6, 7, 9, 8, 1,
    ];
    let mut out = vec![];
    for f in faces.chunks(3) {
        for k in [f[1], f[2], f[0]] {
            let v = vs[k];
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            out.push([v[0] / l * radius, v[1] / l * radius, v[2] / l * radius]);
        }
    }
    out
}

fn hair_back(radius_top: f64, radius_bottom: f64, top_y: f64, bottom_y: f64, segs: usize) -> Vec<V3> {
    let at = |r: f64, y: f64, t: f64| [r * t.sin(), y, r * t.cos()];
    let mut out = vec![];
    for x in 0..segs {
        let a = PI / 2.0 + x as f64 / segs as f64 * PI;
        let b = PI / 2.0 + (x + 1) as f64 / segs as f64 * PI;
        out.extend([at(radius_top, top_y, a), at(radius_bottom, bottom_y, a), at(radius_top, top_y, b), at(radius_top, top_y, b), at(radius_bottom, bottom_y, a), at(radius_bottom, bottom_y, b)]);
    }
    out
}

fn wears_backpack(marshal: bool, roll: f64) -> bool {
    !marshal && roll < 0.25
}

fn jacket_front_gap(neck_to_hem: f64) -> f64 {
    0.35 + 0.6 * neck_to_hem
}

fn jacket_shell(radius_top: f64, radius_bottom: f64, top_y: f64, bottom_y: f64, depth: f64, segs: usize) -> Vec<V3> {
    let point = |r: f64, y: f64, t: f64| [r * t.sin(), y, r * t.cos() * depth];
    let (gap_top, gap_bottom) = (jacket_front_gap(1.0), jacket_front_gap(0.0));
    let span = |gap: f64, i: usize| gap + (2.0 * PI - 2.0 * gap) * i as f64 / segs as f64;
    let mut out = vec![];
    for i in 0..segs {
        let (ta, tb) = (span(gap_top, i), span(gap_top, i + 1));
        let (ba, bb) = (span(gap_bottom, i), span(gap_bottom, i + 1));
        out.extend([point(radius_top, top_y, ta), point(radius_bottom, bottom_y, ba), point(radius_top, top_y, tb), point(radius_top, top_y, tb), point(radius_bottom, bottom_y, ba), point(radius_bottom, bottom_y, bb)]);
    }
    out
}

fn sphere(radius: f64, w: usize, h: usize, cover: f64) -> Vec<V3> {
    let theta_len = PI * cover;
    let theta_end = theta_len.min(PI);
    let mut grid: Vec<Vec<usize>> = vec![];
    let mut vs: Vec<V3> = vec![];
    for iy in 0..=h {
        let v = iy as f64 / h as f64;
        let mut row = vec![];
        for ix in 0..=w {
            let u = ix as f64 / w as f64;
            let (phi, th) = (u * 2.0 * PI, v * theta_len);
            row.push(vs.len());
            vs.push([-radius * phi.cos() * th.sin(), radius * th.cos(), radius * phi.sin() * th.sin()]);
        }
        grid.push(row);
    }
    let mut idx = vec![];
    for iy in 0..h {
        for ix in 0..w {
            let (a, b, c, d) = (grid[iy][ix + 1], grid[iy][ix], grid[iy + 1][ix], grid[iy + 1][ix + 1]);
            if iy != 0 {
                idx.extend([a, b, d]);
            }
            if iy != h - 1 || theta_end < PI {
                idx.extend([b, c, d]);
            }
        }
    }
    expand(&vs, &idx)
}

type M4 = [f64; 16];

fn multiply(a: &M4, b: &M4) -> M4 {
    let mut o = [0.0; 16];
    for col in 0..4 {
        for row in 0..4 {
            o[col * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[col * 4 + k]).sum();
        }
    }
    o
}

fn compose(p: V3, q: [f64; 4], s: V3) -> M4 {
    let [x, y, z, w] = q;
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let (xx, xy, xz, yy, yz, zz) = (x * x2, x * y2, x * z2, y * y2, y * z2, z * z2);
    let (wx, wy, wz) = (w * x2, w * y2, w * z2);
    [
        (1.0 - (yy + zz)) * s[0], (xy + wz) * s[0], (xz - wy) * s[0], 0.0,
        (xy - wz) * s[1], (1.0 - (xx + zz)) * s[1], (yz + wx) * s[1], 0.0,
        (xz + wy) * s[2], (yz - wx) * s[2], (1.0 - (xx + yy)) * s[2], 0.0,
        p[0], p[1], p[2], 1.0,
    ]
}

fn quat_x(angle: f64) -> [f64; 4] {
    [(angle / 2.0).sin(), 0.0, 0.0, (angle / 2.0).cos()]
}

fn quat_from_y(to: V3) -> [f64; 4] {
    let r = to[1] + 1.0;
    let q = if r < 1e-6 { [0.0, 0.0, 1.0, 0.0] } else { [to[2], 0.0, -to[0], r] };
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    [q[0] / l, q[1] / l, q[2] / l, q[3] / l]
}

fn hex_linear(hex: &str) -> [f32; 3] {
    let h = &hex[1..];
    let full: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
    let n = u32::from_str_radix(&full, 16).unwrap();
    let lin = |c: f64| if c < 0.04045 { c * 0.0773993808 } else { (c * 0.9478672986 + 0.0521327014).powf(2.4) };
    [lin((n >> 16 & 255) as f64 / 255.0) as f32, lin((n >> 8 & 255) as f64 / 255.0) as f32, lin((n & 255) as f64 / 255.0) as f32]
}

fn add(out: &mut Mesh, geo: Vec<V3>, color: &str, m: &M4) {
    let c = hex_linear(color);
    for v in geo {
        for k in 0..3 {
            out.pos.push((m[k] * v[0] + m[4 + k] * v[1] + m[8 + k] * v[2] + m[12 + k]) as f32);
        }
        out.col.extend(c);
    }
}

fn pick<'a>(r: &mut Rng, list: &[&'a str]) -> &'a str {
    list[(r.next() * list.len() as f64).floor() as usize]
}

fn unit(v: V3) -> V3 {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let l = if l == 0.0 { 1.0 } else { l };
    [v[0] / l, v[1] / l, v[2] / l]
}

fn hair_style(u: f64) -> &'static str {
    if u < 0.25 {
        "long"
    } else if u < 0.4 {
        "helmet"
    } else if u < 0.5 {
        "bun"
    } else {
        "short"
    }
}

pub fn spectator(out: &mut Mesh, root: &[f64; 16], seed: u32, opts: &Opts) {
    let mut r = Rng::new(seed);
    let at = |x: f64, y: f64, z: f64, rx: f64, sx: f64, sy: f64, sz: f64| multiply(root, &compose([x, y, z], quat_x(rx), [sx, sy, sz]));
    let at0 = |x: f64, y: f64, z: f64| at(x, y, z, 0.0, 1.0, 1.0, 1.0);
    let limb = |out: &mut Mesh, a: V3, b: V3, r0: f64, r1: f64, color: &str, sides: usize| {
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() + 0.02;
        let m = multiply(root, &compose([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (a[2] + b[2]) / 2.0], quat_from_y(unit(d)), [1.0, 1.0, 1.0]));
        add(out, cylinder(r1, r0, len, sides, true), color, &m);
    };

    let marshal = r.next() < 0.08 && opts.marshals;
    let skin = pick(&mut r, &SKIN);
    let hair = pick(&mut r, &HAIR);
    let jacket = if marshal { MARSHAL } else { pick(&mut r, &JACKET) };
    let trousers = pick(&mut r, &TROUSERS);
    let accent = pick(&mut r, &ACCENT);
    let bw = (0.85 + r.next() * 0.35) * WIDTH;
    let belly = if r.next() < 0.25 { 1.15 + r.next() * 0.15 } else { 1.0 };
    let depth = 0.55 + r.next() * 0.25;
    let coat = r.next() < 0.3;
    let jacket_roll = r.next();
    let open_front = match opts.jacket.as_str() {
        "open" => true,
        "closed" => false,
        _ => jacket_roll < 0.3,
    } && !marshal;
    let random = opts.pose == "random";
    let mut pose_name = if random { pick(&mut r, &["stand", "stand", "stand", "stand", "stand", "stand", "stand", "camera", "camera"]) } else { opts.pose.as_str() };
    if random && opts.rain && r.next() < 0.35 {
        pose_name = "umbrella";
    }
    let hat = if opts.rain && r.next() < 0.4 { "hood" } else { pick(&mut r, &["none", "none", "none", "beanie", "cap", "bucket", "beanie"]) };

    add(out, cylinder(0.15 * bw * belly, 0.12 * bw, 0.84, 6, false), trousers, &at(0.0, 0.42, 0.0, 0.0, 1.0, 1.0, 0.65));

    let torso_bottom = if coat { 0.62 } else { 0.8 };
    let torso_top = 1.42;
    let bottom_r = if coat { 0.19 * bw } else { 0.15 * bw * belly };
    let torso_colour = if open_front { accent } else { jacket };
    add(out, cylinder(0.2 * bw, bottom_r, torso_top - torso_bottom, 6, false), torso_colour, &at(0.0, (torso_top + torso_bottom) / 2.0, 0.0, 0.0, 1.0, 1.0, depth));
    if open_front {
        add(out, jacket_shell(0.2 * bw + 0.012, bottom_r + 0.012, torso_top, torso_bottom, depth, 8), jacket, &at0(0.0, 0.0, 0.0));
    }
    if marshal {
        let torso_r = |y: f64| bottom_r + (0.2 * bw - bottom_r) * ((y - torso_bottom) / (torso_top - torso_bottom)).clamp(0.0, 1.0);
        for y in [1.0, 1.12] {
            add(out, cylinder(torso_r(y + 0.025) + 0.006, torso_r(y - 0.025) + 0.006, 0.05, 6, false), STRIPE, &at(0.0, y, 0.0, 0.0, 1.0, 1.0, depth));
        }
    }
    if wears_backpack(marshal, r.next()) {
        let other = pick(&mut r, &JACKET);
        let col = pick(&mut r, &[accent, other]);
        add(out, box_geo(0.26 * bw, 0.32, 0.14), col, &at0(0.0, 1.13, -0.13 * bw * belly - 0.06));
    }
    let camera = |out: &mut Mesh, y: f64, z: f64| {
        add(out, box_geo(0.14, 0.09, 0.07), "#1a1a1a", &at0(0.0, y, z));
        add(out, cylinder(0.03, 0.03, 0.06, 6, false), "#3a3a3e", &at(0.0, y, z + 0.06, PI / 2.0, 1.0, 1.0, 1.0));
    };
    if pose_name == "camera" {
        camera(out, 1.53, 0.26);
    }
    if pose_name == "umbrella" {
        limb(out, [0.12, 1.1, 0.14], [0.12, 2.05, 0.14], 0.012, 0.012, "#222", 3);
        add(out, cylinder(0.0, 0.55, 0.22, 6, true), accent, &at0(0.12, 2.01, 0.14));
    }

    let (head_y, head_r) = (1.56, 0.14);
    add(out, icosahedron(head_r), skin, &at0(0.0, head_y, 0.0));

    let bald = r.next() < 0.15;
    let other = pick(&mut r, &JACKET);
    let hat_color = pick(&mut r, &[accent, jacket, other]);
    let hair_roll = r.next();
    let style = if opts.hair == "random" { hair_style(hair_roll) } else { opts.hair.as_str() };
    let styled = !bald && hat != "hood";
    let dome = |out: &mut Mesh, scale: f64, color: &str, tilt: f64, cover: f64| add(out, sphere(head_r * scale, 6, 3, cover), color, &at(0.0, head_y, 0.0, tilt, 1.0, 1.0, 1.0));
    if hat == "none" && !bald {
        dome(out, 1.25, hair, -0.35, 0.55);
    }
    if styled && style == "long" {
        add(out, hair_back(0.13, 0.2, 1.56, 1.36, 8), hair, &at0(0.0, 0.0, 0.0));
    }
    if styled && style == "helmet" {
        add(out, hair_back(0.13, 0.185, 1.56, 1.44, 8), hair, &at0(0.0, 0.0, 0.0));
    }
    if styled && hat == "none" && style == "bun" {
        add(out, icosahedron(0.075), hair, &at0(0.0, 1.58, -0.14));
    }
    match hat {
        "beanie" => {
            dome(out, 1.3, hat_color, 0.0, 0.5);
            if r.next() < 0.5 {
                add(out, icosahedron(0.04), accent, &at0(0.0, head_y + head_r * 1.3 + 0.02, 0.0));
            }
        }
        "cap" => {
            dome(out, 1.28, hat_color, 0.0, 0.5);
            add(out, box_geo(0.2, 0.02, 0.14), hat_color, &at(0.0, head_y + 0.02, 0.19, 0.12, 1.0, 1.0, 1.0));
        }
        "bucket" => {
            add(out, cylinder(0.12, 0.155, 0.13, 6, false), hat_color, &at0(0.0, 1.7, 0.0));
            add(out, cylinder(0.24, 0.24, 0.015, 6, false), hat_color, &at0(0.0, 1.64, 0.0));
        }
        "hood" => dome(out, 1.4, jacket, -0.55, 0.62),
        _ => {}
    }
}

pub fn scale_root(scale: f64) -> [f64; 16] {
    compose([0.0; 3], [0.0, 0.0, 0.0, 1.0], [scale; 3])
}

pub fn figures() -> Vec<Mesh> {
    (0..40)
        .map(|i| {
            let height = 1.35 + 0.6 * ((i as f64 * 0.618_034) % 1.0);
            let pose = if i < 20 { "random" } else { "umbrella" };
            let opts = Opts { marshals: true, rain: false, pose: pose.into(), hair: "random".into(), jacket: "random".into() };
            let mut m = Mesh::default();
            spectator(&mut m, &scale_root(height / 1.75), i as u32 + 1, &opts);
            m.nrm = flat_normals(&m.pos);
            m.uv = vec![0.0; m.pos.len() / 3 * 2];
            m
        })
        .collect()
}

fn flat_normals(pos: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(pos.len());
    for t in pos.chunks(9) {
        let a: Vec<f64> = t.iter().map(|v| *v as f64).collect();
        let (e1, e2) = ([a[3] - a[0], a[4] - a[1], a[5] - a[2]], [a[6] - a[0], a[7] - a[1], a[8] - a[2]]);
        let c = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
        let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        let l = if l == 0.0 { 1.0 } else { l };
        for _ in 0..3 {
            out.extend([(c[0] / l) as f32, (c[1] / l) as f32, (c[2] / l) as f32]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(pose: &str) -> Opts {
        Opts { marshals: true, rain: false, pose: pose.into(), hair: "random".into(), jacket: "random".into() }
    }

    #[test]
    fn torsos_differ_in_depth_from_person_to_person() {
        let root = scale_root(1.0);
        let mut ratios = std::collections::BTreeSet::new();
        for seed in 1..=20 {
            let mut m = Mesh::default();
            spectator(&mut m, &root, seed, &opts("stand"));
            let (mut x, mut z) = (0.0f32, 0.0f32);
            for p in m.pos.chunks(3) {
                if p[1] > 1.41 && p[1] < 1.43 {
                    x = x.max(p[0].abs());
                    z = z.max(p[2].abs());
                }
            }
            ratios.insert((z / x * 100.0).round() as i32);
        }
        assert!(ratios.len() >= 5);
    }

    fn stripe_rings(m: &Mesh) -> Vec<(f32, f32)> {
        let stripe = hex_linear(STRIPE);
        let mut rings = std::collections::BTreeMap::new();
        for (p, c) in m.pos.chunks(3).zip(m.col.chunks(3)) {
            if c[0] == stripe[0] && c[1] == stripe[1] && c[2] == stripe[2] {
                let ring = rings.entry((p[1] * 1e4).round() as i64).or_insert((p[1], 0.0f32));
                ring.1 = ring.1.max(p[0].abs());
            }
        }
        rings.values().copied().collect()
    }

    #[test]
    fn marshal_stripes_are_two_bands_that_follow_the_torso_taper() {
        let root = scale_root(1.0);
        let mut checked = 0;
        for seed in 1..=200 {
            let mut m = Mesh::default();
            spectator(&mut m, &root, seed, &opts("stand"));
            let rings = stripe_rings(&m);
            if rings.is_empty() {
                continue;
            }
            checked += 1;
            assert!(rings.len() >= 4, "seed {seed}: marshal stripe has {} rings, want two bands", rings.len());
            for w in rings.windows(2) {
                assert!(w[1].1 >= w[0].1, "seed {seed}: marshal stripe flares out going down");
            }
        }
        assert!(checked >= 5);
    }

    #[test]
    fn an_open_jacket_opening_is_wider_at_the_neck_than_at_the_hem() {
        let hem = jacket_front_gap(0.0);
        let neck = jacket_front_gap(1.0);
        assert!(hem > 0.0, "the hem opening has no width");
        assert!(neck > hem, "the neck opening is not wider than the hem");
        assert!(neck < PI, "the opening wraps past the back");
    }

    #[test]
    fn a_marshal_never_wears_a_backpack() {
        for step in 0..=10 {
            assert!(!wears_backpack(true, step as f64 / 10.0));
        }
    }

    #[test]
    fn an_open_jacket_shows_a_shirt_under_the_front_opening() {
        let root = scale_root(1.0);
        let tris = |seed: u32, jacket: &str| {
            let mut m = Mesh::default();
            spectator(&mut m, &root, seed, &Opts { jacket: jacket.into(), ..opts("stand") });
            m.tris()
        };
        for seed in 1..=10 {
            let mut m = Mesh::default();
            spectator(&mut m, &root, seed, &opts("stand"));
            if !stripe_rings(&m).is_empty() {
                continue;
            }
            assert!(tris(seed, "open") > tris(seed, "closed"), "seed {seed} has no shirt under an open jacket");
        }
    }

    #[test]
    fn fixing_the_jacket_or_turning_marshals_off_leaves_the_rest_of_each_person_alone() {
        let build = |seed: u32, jacket: &str, marshals: bool| {
            let mut m = Mesh::default();
            spectator(&mut m, &scale_root(1.0), seed, &Opts { jacket: jacket.into(), marshals, ..opts("random") });
            m
        };
        for seed in 1..=40 {
            let person = build(seed, "random", true);
            assert!([build(seed, "open", true), build(seed, "closed", true)].iter().any(|m| m.pos == person.pos && m.col == person.col), "seed {seed}: fixing the jacket made someone else");
            if stripe_rings(&person).is_empty() {
                assert_eq!(build(seed, "random", false).pos, person.pos, "seed {seed}: turning marshals off made someone else");
            }
        }
    }

    #[test]
    fn a_bun_shows_only_on_a_bare_head() {
        let root = scale_root(1.0);
        let verts = |seed: u32, hair: &str| {
            let mut m = Mesh::default();
            let o = Opts { hair: hair.into(), ..opts("stand") };
            spectator(&mut m, &root, seed, &o);
            m.pos.chunks(3).map(|p| [p[0], p[1], p[2]]).collect::<Vec<[f32; 3]>>()
        };
        let mut buns = 0;
        for seed in 1..=40 {
            let base = verts(seed, "short");
            let bun: Vec<[f32; 3]> = verts(seed, "bun").into_iter().filter(|v| !base.contains(v)).collect();
            if bun.is_empty() {
                continue;
            }
            buns += 1;
            let bare = base.iter().any(|v| ((v[0] * v[0] + (v[1] - 1.56) * (v[1] - 1.56) + v[2] * v[2]).sqrt() - 0.175).abs() < 1e-3);
            assert!(bare, "bun on seed {seed} sits on a hat");
        }
        assert!(buns >= 5);
    }

    #[test]
    fn hair_styles_grow_out_of_the_skull() {
        let root = scale_root(1.0);
        let verts = |seed: u32, hair: &str| {
            let mut m = Mesh::default();
            let o = Opts { hair: hair.into(), ..opts("stand") };
            spectator(&mut m, &root, seed, &o);
            m.pos.chunks(3).map(|p| [p[0], p[1], p[2]]).collect::<Vec<[f32; 3]>>()
        };
        for style in ["long", "helmet", "bun"] {
            let mut styled = 0;
            for seed in 1..=20 {
                let base = verts(seed, "short");
                let added: Vec<[f32; 3]> = verts(seed, style).into_iter().filter(|v| !base.contains(v)).collect();
                if added.is_empty() {
                    continue;
                }
                styled += 1;
                let touches = added.iter().any(|v| (v[0] * v[0] + (v[1] - 1.56) * (v[1] - 1.56) + v[2] * v[2]).sqrt() <= 0.145);
                assert!(touches, "{style} hair on seed {seed} floats off the head");
            }
            let needed = if style == "bun" { 5 } else { 10 };
            assert!(styled >= needed, "{style} hair shows on only {styled} of 20 seeds");
        }
    }

    #[test]
    fn same_seed_same_person_and_every_pose_builds() {
        let root = scale_root(1.0);
        for pose in POSE_NAMES.iter().chain(&["random"]) {
            let (mut a, mut b) = (Mesh::default(), Mesh::default());
            spectator(&mut a, &root, 4, &opts(pose));
            spectator(&mut b, &root, 4, &opts(pose));
            assert_eq!(a.pos, b.pos);
            assert!(a.tris() > 0);
            assert_eq!(a.pos.len(), a.col.len());
        }
    }

    #[test]
    fn root_scales_the_person() {
        let (mut a, mut b) = (Mesh::default(), Mesh::default());
        spectator(&mut a, &scale_root(1.0), 9, &opts("stand"));
        spectator(&mut b, &scale_root(2.0), 9, &opts("stand"));
        let top = |m: &Mesh| m.pos.chunks(3).map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!((top(&b) / top(&a) - 2.0).abs() < 1e-4);
    }

    #[test]
    fn figures_carry_one_normal_and_colour_per_vertex() {
        let figs = figures();
        assert_eq!(figs.len(), 40);
        for m in &figs {
            assert_eq!(m.nrm.len(), m.pos.len());
            assert_eq!(m.col.len(), m.pos.len());
            assert_eq!(m.uv.len(), m.pos.len() / 3 * 2);
        }
    }
}
