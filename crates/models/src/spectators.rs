//! Procedural low-poly spectators: abstract faceless peg figures built from a handful of primitives, modelled once at 1.75 m
//! and scaled per person, with random clothes, hats, body shape and pose. A port of the old `tools/spectators.js`.
//! The primitives follow three.js (r128) vertex for vertex, so a seed gives the same people as before.

use crate::{Mesh, Rng};
use std::f64::consts::PI;

const SKIN: [&str; 6] = ["#f3d2b8", "#e8b896", "#d29a72", "#b07650", "#87573a", "#5c3a26"];
const HAIR: [&str; 7] = ["#1c1714", "#3b2a1e", "#6b4a2e", "#c9a35e", "#a3502a", "#9a9a9a", "#d8d4cc"];
const JACKET: [&str; 12] = ["#24345a", "#a8262c", "#2f5a3a", "#d9b42a", "#1e1e22", "#6c7078", "#2d7f86", "#5b3a78", "#8a7a52", "#c8c4bc", "#3f6fb0", "#7a2f2f"];
const TROUSERS: [&str; 6] = ["#3a4f73", "#29405e", "#1f2024", "#7a6e55", "#4d5156", "#38452f"];
const ACCENT: [&str; 6] = ["#e8e2d0", "#c22", "#f0c419", "#1a8a4a", "#2a62c8", "#111"];
const MARSHAL: &str = "#ee6a12";
const STRIPE: &str = "#e6e8ea";

pub const POSE_NAMES: [&str; 7] = ["stand", "pockets", "folded", "wave", "cheer", "camera", "umbrella"];

type V3 = [f64; 3];

struct Pose {
    upper: V3,
    fore: V3,
    right: Option<(V3, V3)>,
}

/// Upper-arm and forearm directions for the right arm; the left arm mirrors x. `right` overrides the right arm only.
fn pose(name: &str) -> Pose {
    let (upper, fore, right) = match name {
        "pockets" => ([0.25, -1.0, -0.15], [-0.45, -0.55, 0.55], None),
        "folded" => ([0.08, -1.0, 0.2], [-1.0, 0.25, 0.35], None),
        "wave" => ([0.12, -1.0, 0.0], [0.05, -1.0, 0.12], Some(([0.7, 0.5, 0.0], [0.15, 1.0, 0.1]))),
        "cheer" => ([0.45, 0.9, 0.1], [0.1, 1.0, 0.0], None),
        "camera" => ([0.03, -0.17, 0.18], [-0.15, 0.32, 0.1], None),
        "umbrella" => ([0.12, -1.0, 0.0], [0.05, -1.0, 0.12], Some(([0.1, -0.8, 0.5], [-0.2, 0.7, 0.6]))),
        _ => ([0.12, -1.0, 0.0], [0.05, -1.0, 0.12], None),
    };
    Pose { upper, fore, right }
}

pub struct Opts {
    pub marshals: bool,
    pub rain: bool,
    pub limbless: bool,
    /// A name from `POSE_NAMES`, or "random".
    pub pose: String,
}

// --- three.js primitives, non-indexed, in three's vertex order ---------------------------------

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
    // (u, v, w axes), u direction, v direction, plane width, height, depth
    let planes: [([usize; 3], f64, f64, f64, f64, f64); 6] = [
        ([2, 1, 0], -1.0, -1.0, d, h, w),
        ([2, 1, 0], 1.0, -1.0, d, h, -w),
        ([0, 2, 1], 1.0, 1.0, w, d, h),
        ([0, 2, 1], 1.0, -1.0, w, d, -h),
        ([0, 1, 2], 1.0, -1.0, w, h, d),
        ([0, 1, 2], -1.0, -1.0, w, h, -d),
    ];
    let mut out = vec![];
    for ([u, v, wa], udir, vdir, width, height, depth) in planes {
        let mut vs = vec![];
        for iy in 0..2 {
            for ix in 0..2 {
                let mut p = [0.0; 3];
                p[u] = (ix as f64 * width - width / 2.0) * udir;
                p[v] = (iy as f64 * height - height / 2.0) * vdir;
                p[wa] = depth / 2.0;
                vs.push(p);
            }
        }
        out.extend(expand(&vs, &[0, 2, 1, 2, 3, 1]));
    }
    out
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

/// A dome: the top `cover` of a sphere, `w` segments around and `h` rings.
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

// --- matrices (column-major, like three.js) ----------------------------------------------------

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

/// Rotation taking +Y onto `to` (a unit vector).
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

/// Appends one person into `out`, placed by `root` (a column-major 4x4: the person's transform, 16 numbers).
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

    let marshal = opts.marshals && r.next() < 0.08;
    let skin = pick(&mut r, &SKIN);
    let hair = pick(&mut r, &HAIR);
    let jacket = if marshal { MARSHAL } else { pick(&mut r, &JACKET) };
    let trousers = pick(&mut r, &TROUSERS);
    let accent = pick(&mut r, &ACCENT);
    let bw = 0.85 + r.next() * 0.35;
    let belly = if r.next() < 0.25 { 1.15 + r.next() * 0.15 } else { 1.0 };
    let coat = r.next() < 0.3;
    let tshirt = !opts.rain && !coat && r.next() < 0.15;
    let random = opts.pose == "random";
    let mut pose_name = if random { pick(&mut r, &["stand", "stand", "pockets", "pockets", "folded", "wave", "cheer", "camera", "camera"]) } else { opts.pose.as_str() };
    if random && opts.rain && r.next() < 0.35 {
        pose_name = "umbrella";
    }
    let hat = if opts.rain && r.next() < 0.4 { "hood" } else { pick(&mut r, &["none", "none", "none", "beanie", "cap", "bucket", "beanie"]) };

    let hip_x = 0.085 * bw;
    if opts.limbless {
        add(out, cylinder(0.15 * bw * belly, 0.12 * bw, 0.84, 6, false), trousers, &at(0.0, 0.42, 0.0, 0.0, 1.0, 1.0, 0.65));
    } else {
        for s in [-1.0, 1.0] {
            limb(out, [s * hip_x, 0.86, 0.0], [s * (hip_x + 0.01), 0.0, 0.0], 0.075 * bw, 0.05 * bw, trousers, 4);
        }
    }

    let torso_bottom = if coat { 0.62 } else { 0.8 };
    let torso_top = 1.42;
    let bottom_r = (if coat { 0.19 } else { 0.15 }) * bw * belly;
    add(out, cylinder(0.2 * bw, bottom_r, torso_top - torso_bottom, 6, false), jacket, &at(0.0, (torso_top + torso_bottom) / 2.0, 0.0, 0.0, 1.0, 1.0, 0.65));
    if marshal {
        add(out, cylinder(0.192 * bw, 0.18 * bw * belly, 0.07, 6, false), STRIPE, &at(0.0, 1.08, 0.0, 0.0, 1.03, 1.0, 0.68));
    }
    if r.next() < 0.25 {
        let other = pick(&mut r, &JACKET);
        let col = pick(&mut r, &[accent, other]);
        add(out, box_geo(0.26 * bw, 0.32, 0.14), col, &at0(0.0, 1.13, -0.13 * bw * belly - 0.06));
    }
    let camera = |out: &mut Mesh, y: f64, z: f64| {
        add(out, box_geo(0.14, 0.09, 0.07), "#1a1a1a", &at0(0.0, y, z));
        add(out, cylinder(0.03, 0.03, 0.06, 6, false), "#3a3a3e", &at(0.0, y, z + 0.06, PI / 2.0, 1.0, 1.0, 1.0));
    };
    if opts.limbless && pose_name == "camera" {
        camera(out, 1.53, 0.26);
    }

    let p = pose(pose_name);
    if opts.limbless && pose_name == "umbrella" {
        limb(out, [0.12, 1.1, 0.14], [0.12, 2.05, 0.14], 0.012, 0.012, "#222", 3);
        add(out, cylinder(0.0, 0.55, 0.22, 6, true), accent, &at0(0.12, 2.01, 0.14));
    }
    if !opts.limbless {
        for s in [-1.0, 1.0] {
            let (upper, fore) = match (s > 0.0, p.right) {
                (true, Some(r)) => r,
                _ => (p.upper, p.fore),
            };
            let mirror = |d: V3| unit([d[0] * s, d[1], d[2]]);
            let shoulder = [s * 0.2 * bw, 1.36, 0.0];
            let (u, f) = (mirror(upper), mirror(fore));
            let elbow = [shoulder[0] + u[0] * 0.28, shoulder[1] + u[1] * 0.28, shoulder[2] + u[2] * 0.28];
            let hand = [elbow[0] + f[0] * 0.3, elbow[1] + f[1] * 0.3, elbow[2] + f[2] * 0.3];
            limb(out, shoulder, elbow, 0.06 * bw, 0.05 * bw, jacket, 4);
            limb(out, elbow, hand, 0.05 * bw, 0.035 * bw, if tshirt { skin } else { jacket }, 4);
            if pose_name == "umbrella" && s > 0.0 {
                limb(out, hand, [hand[0], 2.05, hand[2]], 0.012, 0.012, "#222", 3);
                add(out, cylinder(0.0, 0.55, 0.22, 6, true), accent, &at0(hand[0], 2.01, hand[2]));
            }
            if pose_name == "camera" && s > 0.0 {
                camera(out, hand[1], hand[2] + 0.02);
            }
        }
    }

    // Hats and hair are low-poly domes around the gem-shaped head; sized well past it so no head corner pokes through their flat faces.
    let (head_y, head_r) = (1.56, 0.14);
    add(out, icosahedron(head_r), skin, &at0(0.0, head_y, 0.0));

    let bald = r.next() < 0.15;
    let other = pick(&mut r, &JACKET);
    let hat_color = pick(&mut r, &[accent, jacket, other]);
    let dome = |out: &mut Mesh, scale: f64, color: &str, tilt: f64, cover: f64| add(out, sphere(head_r * scale, 6, 3, cover), color, &at(0.0, head_y, 0.0, tilt, 1.0, 1.0, 1.0));
    if hat == "none" && !bald {
        dome(out, 1.25, hair, -0.35, 0.55);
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

/// `scale` uniformly (the baked people are modelled at 1.75 m and scaled to their height).
pub fn scale_root(scale: f64) -> [f64; 16] {
    compose([0.0; 3], [0.0, 0.0, 0.0, 1.0], [scale; 3])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(pose: &str, limbless: bool) -> Opts {
        Opts { marshals: true, rain: false, limbless, pose: pose.into() }
    }

    #[test]
    fn same_seed_same_person_and_every_pose_builds() {
        let root = scale_root(1.0);
        for limbless in [true, false] {
            for pose in POSE_NAMES.iter().chain(&["random"]) {
                let (mut a, mut b) = (Mesh::default(), Mesh::default());
                spectator(&mut a, &root, 4, &opts(pose, limbless));
                spectator(&mut b, &root, 4, &opts(pose, limbless));
                assert_eq!(a.pos, b.pos);
                assert!(a.tris() > 0);
                assert_eq!(a.pos.len(), a.col.len());
            }
        }
    }

    #[test]
    fn root_scales_the_person() {
        let (mut a, mut b) = (Mesh::default(), Mesh::default());
        spectator(&mut a, &scale_root(1.0), 9, &opts("stand", true));
        spectator(&mut b, &scale_root(2.0), 9, &opts("stand", true));
        let top = |m: &Mesh| m.pos.chunks(3).map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!((top(&b) / top(&a) - 2.0).abs() < 1e-4);
    }
}
