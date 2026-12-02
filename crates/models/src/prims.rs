//! The three.js pieces the shop and start-line generators were written with (boxes, cylinders, extruded outlines, group transforms),
//! and the flattening the old bake did to them: sun shading, atlas UVs, text markers. Shared by every generator that builds from parts.

use crate::buildings::{detail_uv, strip_uv};
use crate::Mesh;

pub type Rgb = [f64; 3];
pub type M4 = [f64; 16];
pub const IDENTITY: M4 = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

pub fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// A colour string as three.js reads it: `#rgb` or `#rrggbb`, channels 0..1.
pub fn parse(c: &str) -> Rgb {
    let h = &c[1..];
    let n = if h.len() == 3 {
        let d = |i: usize| u32::from_str_radix(&h[i..i + 1], 16).unwrap() * 17;
        d(0) << 16 | d(1) << 8 | d(2)
    } else {
        u32::from_str_radix(h, 16).unwrap()
    };
    [(n >> 16 & 255) as f64 / 255.0, (n >> 8 & 255) as f64 / 255.0, (n & 255) as f64 / 255.0]
}

/// three.js `Color.multiplyScalar(k).getHexString()`, which truncates each channel rather than rounding.
pub fn shade(c: &str, k: f64) -> String {
    let [r, g, b] = parse(c);
    let q = |v: f64| (v * k * 255.0) as i32;
    format!("#{:06x}", ((q(r) << 16) ^ (q(g) << 8) ^ q(b)) as u32 & 0xffffff)
}

pub fn lum(c: &str) -> f64 {
    let [r, g, b] = parse(c);
    0.3 * r + 0.59 * g + 0.11 * b
}

pub fn pick<'a, T>(r: &mut crate::Rng, a: &'a [T]) -> &'a T {
    &a[(r.next() * a.len() as f64).floor() as usize]
}

/// Fisher-Yates in the same order as the old `shuf`.
pub fn shuf<T>(r: &mut crate::Rng, a: &mut [T]) {
    for i in (1..a.len()).rev() {
        let j = (r.next() * (i + 1) as f64).floor() as usize;
        a.swap(i, j);
    }
}

// --- transforms (column-major, as three.js) -------------------------------------------------

pub fn mul(a: &M4, b: &M4) -> M4 {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}

/// Position, Euler XYZ rotation and uniform scale as one matrix.
pub fn compose(p: [f64; 3], rot: [f64; 3], s: f64) -> M4 {
    let (a, b) = (rot[0].cos(), rot[0].sin());
    let (c, d) = (rot[1].cos(), rot[1].sin());
    let (e, f) = (rot[2].cos(), rot[2].sin());
    let (ae, af, be, bf) = (a * e, a * f, b * e, b * f);
    [
        c * e * s, (af + be * d) * s, (bf - ae * d) * s, 0.,
        -c * f * s, (ae - bf * d) * s, (be + af * d) * s, 0.,
        d * s, -b * c * s, a * c * s, 0.,
        p[0], p[1], p[2], 1.,
    ]
}

/// A group standing at (x, y, z) turned `ry` about the vertical, inside `parent`.
pub fn group(parent: &M4, x: f64, y: f64, z: f64, ry: f64) -> M4 {
    mul(parent, &compose([x, y, z], [0., ry, 0.], 1.))
}

/// Rotation that points a box's local +z along `dir` with y kept upright, as `Object3D.lookAt`.
pub fn look_along(dir: [f64; 3]) -> [f64; 9] {
    let mut z = dir;
    let len = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let norm = |v: [f64; 3]| {
        let l = len(v);
        [v[0] / l, v[1] / l, v[2] / l]
    };
    if len(z) == 0.0 {
        z[2] = 1.0;
    }
    z = norm(z);
    let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let mut x = cross([0., 1., 0.], z);
    if len(x) == 0.0 {
        z[0] += 0.0001;
        z = norm(z);
        x = cross([0., 1., 0.], z);
    }
    x = norm(x);
    let y = cross(z, x);
    [x, y, z].concat().try_into().unwrap()
}

/// A box rotated to look along `dir` is placed with this matrix instead of Euler angles.
pub fn compose_look(p: [f64; 3], dir: [f64; 3]) -> M4 {
    let r = look_along(dir);
    [r[0], r[1], r[2], 0., r[3], r[4], r[5], 0., r[6], r[7], r[8], 0., p[0], p[1], p[2], 1.]
}

fn quat_of(m: &M4) -> [f64; 4] {
    let (m11, m12, m13, m21, m22, m23, m31, m32, m33) = (m[0], m[4], m[8], m[1], m[5], m[9], m[2], m[6], m[10]);
    let tr = m11 + m22 + m33;
    if tr > 0.0 {
        let s = 0.5 / (tr + 1.0).sqrt();
        [(m32 - m23) * s, (m13 - m31) * s, (m21 - m12) * s, 0.25 / s]
    } else if m11 > m22 && m11 > m33 {
        let s = 2.0 * (1.0 + m11 - m22 - m33).sqrt();
        [0.25 * s, (m12 + m21) / s, (m13 + m31) / s, (m32 - m23) / s]
    } else if m22 > m33 {
        let s = 2.0 * (1.0 + m22 - m11 - m33).sqrt();
        [(m12 + m21) / s, 0.25 * s, (m23 + m32) / s, (m13 - m31) / s]
    } else {
        let s = 2.0 * (1.0 + m33 - m11 - m22).sqrt();
        [(m13 + m31) / s, (m23 + m32) / s, 0.25 * s, (m21 - m12) / s]
    }
}

/// Rotation of a world matrix as a quaternion x, y, z, w (scale divided out).
fn world_quat(m: &M4) -> [f64; 4] {
    let mut r = *m;
    for c in 0..3 {
        let l = (m[c * 4].powi(2) + m[c * 4 + 1].powi(2) + m[c * 4 + 2].powi(2)).sqrt();
        for k in 0..3 {
            r[c * 4 + k] /= l;
        }
    }
    quat_of(&r)
}

// --- geometry (non-indexed, as `toNonIndexed` leaves it) ------------------------------------

#[derive(Clone, Copy)]
pub struct V {
    pub p: [f64; 3],
    pub n: [f64; 3],
    pub mat: usize,
}

fn norm3(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let l = if l == 0.0 { 1.0 } else { l };
    [v[0] / l, v[1] / l, v[2] / l]
}

fn expand(verts: &[V], idx: &[usize]) -> Vec<V> {
    idx.iter().map(|&i| verts[i]).collect()
}

/// A box with the face order three.js uses (+x, -x, +y, -y, +z, -z); a face's `mat` is its index, so a six-colour box can be coloured per face.
pub fn box_geo(w: f64, h: f64, d: f64) -> Vec<V> {
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    let planes: [(usize, usize, usize, f64, f64, f64, f64, f64); 6] = [
        (2, 1, 0, -1., -1., d, h, w),
        (2, 1, 0, 1., -1., d, h, -w),
        (0, 2, 1, 1., 1., w, d, h),
        (0, 2, 1, 1., -1., w, d, -h),
        (0, 1, 2, 1., -1., w, h, d),
        (0, 1, 2, -1., -1., w, h, -d),
    ];
    for (face, &(u, v, wi, udir, vdir, width, height, depth)) in planes.iter().enumerate() {
        let base = verts.len();
        for iy in 0..2 {
            let y = iy as f64 * height - height / 2.0;
            for ix in 0..2 {
                let x = ix as f64 * width - width / 2.0;
                let mut p = [0.0; 3];
                p[u] = x * udir;
                p[v] = y * vdir;
                p[wi] = depth / 2.0;
                let mut n = [0.0; 3];
                n[wi] = if depth > 0.0 { 1.0 } else { -1.0 };
                verts.push(V { p, n, mat: face });
            }
        }
        let (a, b, c, dd) = (base, base + 2, base + 3, base + 1);
        idx.extend([a, b, dd, b, c, dd]);
    }
    expand(&verts, &idx)
}

/// three.js `CylinderGeometry` with one height segment, capped; `ConeGeometry` is `radius_top` 0.
pub fn cylinder_geo(rt: f64, rb: f64, h: f64, seg: usize) -> Vec<V> {
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    let half = h / 2.0;
    let slope = (rb - rt) / h;
    let tau = std::f64::consts::PI * 2.0;
    for y in 0..2 {
        let v = y as f64;
        let r = v * (rb - rt) + rt;
        for x in 0..=seg {
            let th = x as f64 / seg as f64 * tau;
            let (s, c) = (th.sin(), th.cos());
            verts.push(V { p: [r * s, -v * h + half, r * c], n: norm3([s, slope, c]), mat: 0 });
        }
    }
    let row = seg + 1;
    for x in 0..seg {
        let (a, b, c, d) = (x, row + x, row + x + 1, x + 1);
        idx.extend([a, b, d, b, c, d]);
    }
    let mut out = expand(&verts, &idx);
    for top in [true, false] {
        let radius = if top { rt } else { rb };
        if radius <= 0.0 {
            continue;
        }
        let sign = if top { 1.0 } else { -1.0 };
        let mut cv = Vec::new();
        for _ in 0..seg {
            cv.push(V { p: [0., half * sign, 0.], n: [0., sign, 0.], mat: 0 });
        }
        for x in 0..=seg {
            let th = x as f64 / seg as f64 * tau;
            cv.push(V { p: [radius * th.sin(), half * sign, radius * th.cos()], n: [0., sign, 0.], mat: 0 });
        }
        for x in 0..seg {
            let (c, i) = (x, seg + x);
            let t = if top { [i, i + 1, c] } else { [i + 1, i, c] };
            out.extend(t.iter().map(|&k| cv[k]));
        }
    }
    out
}

pub fn torus_geo(radius: f64, tube: f64, radial: usize, tubular: usize, arc: f64) -> Vec<V> {
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    for j in 0..=radial {
        for i in 0..=tubular {
            let u = i as f64 / tubular as f64 * arc;
            let v = j as f64 / radial as f64 * std::f64::consts::PI * 2.0;
            let p = [(radius + tube * v.cos()) * u.cos(), (radius + tube * v.cos()) * u.sin(), tube * v.sin()];
            let n = norm3([p[0] - radius * u.cos(), p[1] - radius * u.sin(), p[2]]);
            verts.push(V { p, n, mat: 0 });
        }
    }
    for j in 1..=radial {
        for i in 1..=tubular {
            let a = (tubular + 1) * j + i - 1;
            let b = (tubular + 1) * (j - 1) + i - 1;
            let c = (tubular + 1) * (j - 1) + i;
            let d = (tubular + 1) * j + i;
            idx.extend([a, b, d, b, c, d]);
        }
    }
    expand(&verts, &idx)
}

pub fn circle_geo(radius: f64, seg: usize) -> Vec<V> {
    let mut verts = vec![V { p: [0.; 3], n: [0., 0., 1.], mat: 0 }];
    for s in 0..=seg {
        let a = s as f64 / seg as f64 * std::f64::consts::PI * 2.0;
        verts.push(V { p: [radius * a.cos(), radius * a.sin(), 0.], n: [0., 0., 1.], mat: 0 });
    }
    let idx: Vec<usize> = (1..=seg).flat_map(|i| [i, i + 1, 0]).collect();
    expand(&verts, &idx)
}

pub fn plane_geo(w: f64, h: f64) -> Vec<V> {
    let v = |x: f64, y: f64| V { p: [x, y, 0.], n: [0., 0., 1.], mat: 0 };
    let verts = [v(-w / 2., h / 2.), v(w / 2., h / 2.), v(-w / 2., -h / 2.), v(w / 2., -h / 2.)];
    expand(&verts, &[0, 2, 1, 2, 3, 1])
}

// --- outlines: the shape, its triangulation, and the shapes' extrusion ------------------------

/// A 2D outline built like a three.js `Shape`: straight and quadratic segments, optionally closed.
#[derive(Default)]
pub struct Outline {
    pts: Vec<[f64; 2]>,
}

impl Outline {
    pub fn from_points(p: &[[f64; 2]]) -> Self {
        let mut o = Outline::default();
        for &q in p {
            o.push(q);
        }
        o
    }

    fn push(&mut self, p: [f64; 2]) {
        if self.pts.last() != Some(&p) {
            self.pts.push(p);
        }
    }

    pub fn line_to(&mut self, x: f64, y: f64) {
        self.push([x, y]);
    }

    /// A quadratic curve sampled at 12 steps, as `Shape.extractPoints(12)`.
    pub fn quad_to(&mut self, cx: f64, cy: f64, x: f64, y: f64) {
        let p0 = *self.pts.last().unwrap();
        let f = |t: f64, a: f64, b: f64, c: f64| (1.0 - t) * (1.0 - t) * a + 2.0 * (1.0 - t) * t * b + t * t * c;
        for d in 0..=12 {
            let t = d as f64 / 12.0;
            self.push([f(t, p0[0], cx, x), f(t, p0[1], cy, y)]);
        }
    }

    pub fn close(&mut self) {
        let first = self.pts[0];
        self.push(first);
    }

    /// Clockwise points with no repeated end point, and the triangles that fill them (indices into the points).
    fn triangulate(mut self) -> (Vec<[f64; 2]>, Vec<[usize; 3]>) {
        let mut v = std::mem::take(&mut self.pts);
        let area = |v: &[[f64; 2]]| {
            let n = v.len();
            (0..n).map(|q| { let p = (q + n - 1) % n; v[p][0] * v[q][1] - v[q][0] * v[p][1] }).sum::<f64>() * 0.5
        };
        if area(&v) >= 0.0 {
            v.reverse();
        }
        if v.len() > 2 && v[v.len() - 1] == v[0] {
            v.pop();
        }
        let tris = earcut(&v);
        (v, tris)
    }
}

/// The outline extruded along z by `depth` and centred on z, as `ExtrudeGeometry` (no bevel) then `translate(0, 0, -depth / 2)`.
pub fn extrude_geo(o: Outline, depth: f64) -> Vec<V> {
    let (v, faces) = o.triangulate();
    let n = v.len();
    let (z0, z1) = (-depth / 2.0, depth - depth / 2.0);
    let at = |i: usize| -> [f64; 3] { if i < n { [v[i][0], v[i][1], z0] } else { [v[i - n][0], v[i - n][1], z1] } };
    let mut idx: Vec<usize> = Vec::new();
    for f in &faces {
        idx.extend([f[2], f[1], f[0]]);
    }
    for f in &faces {
        idx.extend([f[0] + n, f[1] + n, f[2] + n]);
    }
    for i in (0..n).rev() {
        let (a, b, c, d) = (i, if i == 0 { n - 1 } else { i - 1 }, (if i == 0 { n - 1 } else { i - 1 }) + n, i + n);
        idx.extend([a, b, d, b, c, d]);
    }
    let mut out = Vec::with_capacity(idx.len());
    for t in idx.chunks(3) {
        let (pa, pb, pc) = (at(t[0]), at(t[1]), at(t[2]));
        let e1 = [pc[0] - pb[0], pc[1] - pb[1], pc[2] - pb[2]];
        let e2 = [pa[0] - pb[0], pa[1] - pb[1], pa[2] - pb[2]];
        let nrm = norm3([e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]]);
        out.extend([pa, pb, pc].map(|p| V { p, n: nrm, mat: 0 }));
    }
    out
}

/// The outline as a flat sheet facing +z, as `ShapeGeometry`.
pub fn shape_geo(o: Outline) -> Vec<V> {
    let (v, faces) = o.triangulate();
    faces.iter().flatten().map(|&i| V { p: [v[i][0], v[i][1], 0.], n: [0., 0., 1.], mat: 0 }).collect()
}

// --- ear clipping, ported from the earcut three.js ships (outlines without holes, under 80 points) ---

struct Node {
    i: usize,
    x: f64,
    y: f64,
    prev: usize,
    next: usize,
}

fn earcut(pts: &[[f64; 2]]) -> Vec<[usize; 3]> {
    let mut ns: Vec<Node> = Vec::new();
    let signed: f64 = {
        let mut sum = 0.0;
        let mut j = pts.len() - 1;
        for i in 0..pts.len() {
            sum += (pts[j][0] - pts[i][0]) * (pts[i][1] + pts[j][1]);
            j = i;
        }
        sum
    };
    let order: Vec<usize> = if signed > 0.0 { (0..pts.len()).collect() } else { (0..pts.len()).rev().collect() };
    let mut last: Option<usize> = None;
    for i in order {
        let id = ns.len();
        match last {
            None => ns.push(Node { i, x: pts[i][0], y: pts[i][1], prev: id, next: id }),
            Some(l) => {
                let next = ns[l].next;
                ns.push(Node { i, x: pts[i][0], y: pts[i][1], prev: l, next });
                ns[next].prev = id;
                ns[l].next = id;
            }
        }
        last = Some(id);
    }
    let mut out = Vec::new();
    let Some(mut last) = last else { return out };
    let nx = ns[last].next;
    if equals(&ns, last, nx) {
        remove(&mut ns, last);
        last = ns[last].next;
    }
    if ns[last].next == ns[last].prev {
        return out;
    }
    clip(&mut ns, last, &mut out, 0);
    out
}

fn area(ns: &[Node], p: usize, q: usize, r: usize) -> f64 {
    (ns[q].y - ns[p].y) * (ns[r].x - ns[q].x) - (ns[q].x - ns[p].x) * (ns[r].y - ns[q].y)
}

fn equals(ns: &[Node], a: usize, b: usize) -> bool {
    ns[a].x == ns[b].x && ns[a].y == ns[b].y
}

fn remove(ns: &mut [Node], p: usize) {
    let (n, pr) = (ns[p].next, ns[p].prev);
    ns[n].prev = pr;
    ns[pr].next = n;
}

fn in_tri(a: &Node, b: &Node, c: &Node, p: &Node) -> bool {
    (c.x - p.x) * (a.y - p.y) - (a.x - p.x) * (c.y - p.y) >= 0.0
        && (a.x - p.x) * (b.y - p.y) - (b.x - p.x) * (a.y - p.y) >= 0.0
        && (b.x - p.x) * (c.y - p.y) - (c.x - p.x) * (b.y - p.y) >= 0.0
}

fn is_ear(ns: &[Node], ear: usize) -> bool {
    let (a, b, c) = (ns[ear].prev, ear, ns[ear].next);
    if area(ns, a, b, c) >= 0.0 {
        return false;
    }
    let mut p = ns[c].next;
    while p != a {
        if in_tri(&ns[a], &ns[b], &ns[c], &ns[p]) && area(ns, ns[p].prev, p, ns[p].next) >= 0.0 {
            return false;
        }
        p = ns[p].next;
    }
    true
}

fn filter(ns: &mut [Node], start: usize) -> usize {
    let mut end = start;
    let mut p = start;
    loop {
        let mut again = false;
        let nx = ns[p].next;
        if equals(ns, p, nx) || area(ns, ns[p].prev, p, nx) == 0.0 {
            remove(ns, p);
            p = ns[p].prev;
            end = p;
            if p == ns[p].next {
                break;
            }
            again = true;
        } else {
            p = nx;
        }
        if !(again || p != end) {
            break;
        }
    }
    end
}

// ponytail: the second filter-and-retry pass of earcut is kept; its last-resort passes (cure self-intersections, split) are not, no outline here needs them.
fn clip(ns: &mut Vec<Node>, mut ear: usize, out: &mut Vec<[usize; 3]>, pass: u8) {
    let mut stop = ear;
    while ns[ear].prev != ns[ear].next {
        let (prev, next) = (ns[ear].prev, ns[ear].next);
        if is_ear(ns, ear) {
            out.push([ns[prev].i, ns[ear].i, ns[next].i]);
            remove(ns, ear);
            ear = ns[next].next;
            stop = ear;
            continue;
        }
        ear = next;
        if ear == stop {
            if pass == 0 {
                let f = filter(ns, ear);
                clip(ns, f, out, 1);
            }
            break;
        }
    }
}

// --- the scene: every mesh flattened into the one Mesh the game draws --------------------------

pub const SUN: [f64; 3] = [0.4, 0.8, 0.45];

/// A label the game draws as its own 3D text: where it sits, which way it faces and how big.
#[derive(Clone, Debug)]
pub struct Text {
    pub text: String,
    pub color: String,
    pub w: f64,
    pub h: f64,
    pub p: [f64; 3],
    pub q: [f64; 4],
}

pub fn r3(v: f64) -> f64 {
    js_round(v * 1000.0) / 1000.0
}

#[derive(Default)]
pub struct Scene {
    pub mesh: Mesh,
    pub texts: Vec<Text>,
}

impl Scene {
    /// Adds a mesh at world matrix `world`; vertex `mat` picks its colour. `chain` is the panel's position and yaw, for its see-through atlas cell.
    pub fn emit(&mut self, geo: &[V], world: &M4, mats: &[&str], chain: Option<([f64; 3], f64)>) {
        let m = world;
        let (a, b, c, d, e, f, g, h, i) = (m[0], m[4], m[8], m[1], m[5], m[9], m[2], m[6], m[10]);
        let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
        let inv = [[e * i - f * h, c * h - b * i, b * f - c * e], [f * g - d * i, a * i - c * g, c * d - a * f], [d * h - e * g, b * g - a * h, a * e - b * d]];
        let white = detail_uv("white");
        let cols: Vec<Rgb> = mats.iter().map(|c| parse(c)).collect();
        for v in geo {
            let p = [
                m[0] * v.p[0] + m[4] * v.p[1] + m[8] * v.p[2] + m[12],
                m[1] * v.p[0] + m[5] * v.p[1] + m[9] * v.p[2] + m[13],
                m[2] * v.p[0] + m[6] * v.p[1] + m[10] * v.p[2] + m[14],
            ];
            // normal matrix is the transposed inverse of the upper 3x3: multiply by the transpose of `inv`
            let n = norm3([
                (inv[0][0] * v.n[0] + inv[1][0] * v.n[1] + inv[2][0] * v.n[2]) / det,
                (inv[0][1] * v.n[0] + inv[1][1] * v.n[1] + inv[2][1] * v.n[2]) / det,
                (inv[0][2] * v.n[0] + inv[1][2] * v.n[1] + inv[2][2] * v.n[2]) / det,
            ]);
            let uv = match chain {
                Some((pos, ry)) => {
                    let u = strip_uv("chain", (p[0] - pos[0]) * ry.sin() + (p[2] - pos[2]) * ry.cos(), p[1]);
                    [u[0] as f64, u[1] as f64]
                }
                None => [white[0] as f64, white[1] as f64],
            };
            let sun_len = (SUN[0] * SUN[0] + SUN[1] * SUN[1] + SUN[2] * SUN[2]).sqrt();
            let k = 0.65 + 0.35 * ((n[0] * SUN[0] + n[1] * SUN[1] + n[2] * SUN[2]) / sun_len).max(0.0);
            let col = cols[if cols.len() == 1 { 0 } else { v.mat }];
            self.mesh.pos.extend(p.map(|x| r3(x) as f32));
            self.mesh.nrm.extend(n.map(|x| r3(x) as f32));
            self.mesh.uv.extend(uv.map(|x| r3(x) as f32));
            self.mesh.col.extend(col.map(|x| r3(x * k) as f32));
        }
    }

    pub fn mark(&mut self, world: &M4, text: &str, color: &str, w: f64, h: f64) {
        self.texts.push(Text { text: text.into(), color: color.into(), w, h, p: [m_x(world), world[13], world[14]], q: world_quat(world) });
    }

    pub fn finish_texts(&mut self) {
        for t in &mut self.texts {
            t.w = r3(t.w);
            t.h = r3(t.h);
            t.p = t.p.map(r3);
            t.q = t.q.map(r3);
        }
    }

    // The part builders below mirror the old `box`, `cyl` and `tbox` helpers: size, position, colour, then optional Euler rotation.

    pub fn bx(&mut self, g: &M4, (w, h, d): (f64, f64, f64), (x, y, z): (f64, f64, f64), c: &str) {
        self.bxr(g, (w, h, d), (x, y, z), c, [0.; 3]);
    }

    pub fn bxr(&mut self, g: &M4, (w, h, d): (f64, f64, f64), (x, y, z): (f64, f64, f64), c: &str, rot: [f64; 3]) {
        self.emit(&box_geo(w, h, d), &mul(g, &compose([x, y, z], rot, 1.0)), &[c], None);
    }

    pub fn cyl(&mut self, g: &M4, r: f64, h: f64, (x, y, z): (f64, f64, f64), c: &str, seg: usize, rot: [f64; 3]) {
        self.emit(&cylinder_geo(r, r, h, seg), &mul(g, &compose([x, y, z], rot, 1.0)), &[c], None);
    }

    pub fn extrude(&mut self, g: &M4, o: Outline, depth: f64, (x, y, z): (f64, f64, f64), c: &str, ry: f64) {
        self.emit(&extrude_geo(o, depth), &mul(g, &compose([x, y, z], [0., ry, 0.], 1.0)), &[c], None);
    }
}

fn m_x(m: &M4) -> f64 {
    m[12]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convex_outline_fills_with_n_minus_2_triangles() {
        let arch: Vec<[f64; 2]> = (0..=14).map(|i| { let a = std::f64::consts::PI * i as f64 / 14.0; [a.cos() * 4.0, a.sin() * 2.0] }).collect();
        let (v, t) = Outline::from_points(&arch).triangulate();
        assert_eq!(t.len(), v.len() - 2);
    }

    #[test]
    fn box_has_twelve_triangles_with_unit_normals() {
        let g = box_geo(1.0, 2.0, 3.0);
        assert_eq!(g.len(), 36);
        for v in g {
            assert!((v.n.iter().map(|x| x * x).sum::<f64>() - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn shade_darkens_and_truncates() {
        assert_eq!(shade("#808080", 0.5), "#404040");
        assert_eq!(shade("#fff", 1.0), "#ffffff");
    }

    #[test]
    fn rotated_marker_keeps_a_unit_quaternion() {
        let mut s = Scene::default();
        s.mark(&group(&IDENTITY, 1., 2., 3., 0.7), "x", "#fff", 1., 1.);
        let q = s.texts[0].q;
        assert!((q.iter().map(|x| x * x).sum::<f64>() - 1.0).abs() < 1e-9);
        assert_eq!(s.texts[0].p, [1., 2., 3.]);
    }
}
