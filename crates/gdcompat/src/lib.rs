//! Godot 4.6's RNG, scalar helpers and f32 Vector3 / Basis / Transform3D / Color ops, bit for bit, because the level data, seeds and replays were made with them.

use std::ops::{Add, Div, Mul, Neg, Sub};

pub mod hash;
pub mod streams;

const CMP_EPSILON: f64 = 0.00001;
const PCG_MULT: u64 = 6364136223846793005;
const PCG_DEFAULT_INC: u64 = 1442695040888963407;

#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
    inc: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut r = Rng { state: 0, inc: PCG_DEFAULT_INC };
        r.seed(seed);
        r
    }

    pub fn seed(&mut self, seed: u64) {
        self.state = 0;
        self.inc = (PCG_DEFAULT_INC << 1) | 1;
        self.next_u32();
        self.state = self.state.wrapping_add(seed);
        self.next_u32();
    }

    pub fn state(&self) -> u64 {
        self.state
    }

    pub fn set_state(&mut self, state: u64) {
        self.state = state;
    }

    pub fn randi(&mut self) -> u32 {
        self.next_u32()
    }

    fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(PCG_MULT).wrapping_add(self.inc);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        xorshifted.rotate_right((old >> 59) as u32)
    }

    fn bounded(&mut self, bound: u32) -> u32 {
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let r = self.next_u32();
            if r >= threshold {
                return r % bound;
            }
        }
    }

    pub fn randf(&mut self) -> f32 {
        let proto = self.next_u32();
        if proto == 0 {
            return 0.0;
        }
        let significand = (self.next_u32() | 0x8000_0001) as f32;
        let exp = -32 - proto.leading_zeros() as i32;
        significand * f32::from_bits(((127 + exp) as u32) << 23)
    }

    pub fn randf_range(&mut self, from: f32, to: f32) -> f32 {
        self.randf() * (to - from) + from
    }

    pub fn randi_range(&mut self, from: i32, to: i32) -> i32 {
        if from == to {
            return from;
        }
        let min = from.min(to) as i64;
        let max = from.max(to) as i64;
        let diff = (max - min) as u32;
        if diff == u32::MAX {
            return (self.next_u32() as i64 + min) as i32;
        }
        (self.bounded(diff + 1) as i64 + min) as i32
    }
}

pub fn fnv1a32(text: &str) -> u32 {
    text.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

pub fn is_equal_approx(a: f64, b: f64) -> bool {
    if a == b {
        return true;
    }
    let tolerance = (CMP_EPSILON * a.abs()).max(CMP_EPSILON);
    (a - b).abs() < tolerance
}

pub fn is_zero_approx(v: f64) -> bool {
    v.abs() < CMP_EPSILON
}

pub fn clampf(v: f64, min: f64, max: f64) -> f64 {
    if v < min {
        min
    } else if v > max {
        max
    } else {
        v
    }
}

pub fn lerpf(from: f64, to: f64, weight: f64) -> f64 {
    from + (to - from) * weight
}

pub fn smoothstep(from: f64, to: f64, s: f64) -> f64 {
    if is_equal_approx(from, to) {
        return if from <= to {
            if s <= from { 0.0 } else { 1.0 }
        } else if s <= to {
            1.0
        } else {
            0.0
        };
    }
    let s = clampf((s - from) / (to - from), 0.0, 1.0);
    s * s * (3.0 - 2.0 * s)
}

pub fn move_toward(from: f64, to: f64, delta: f64) -> f64 {
    if (to - from).abs() <= delta {
        return to;
    }
    let d = to - from;
    let sign = if d > 0.0 { 1.0 } else if d < 0.0 { -1.0 } else { 0.0 };
    from + sign * delta
}

pub fn fposmod(x: f64, y: f64) -> f64 {
    let mut v = x % y;
    if (v < 0.0 && y > 0.0) || (v > 0.0 && y < 0.0) {
        v += y;
    }
    v + 0.0
}

pub fn wrapf(value: f64, min: f64, max: f64) -> f64 {
    let range = max - min;
    if is_zero_approx(range) {
        return min;
    }
    let result = value - range * ((value - min) / range).floor();
    if is_equal_approx(result, max) {
        return min;
    }
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
    pub const UP: Vec3 = Vec3 { x: 0.0, y: 1.0, z: 0.0 };
    pub const RIGHT: Vec3 = Vec3 { x: 1.0, y: 0.0, z: 0.0 };

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Vec3 { x, y, z }
    }

    pub fn dot(self, o: Vec3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Vec3) -> Vec3 {
        Vec3::new(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }

    pub fn length_squared(self) -> f32 {
        let (x2, y2, z2) = (self.x * self.x, self.y * self.y, self.z * self.z);
        x2 + y2 + z2
    }

    pub fn length(self) -> f32 {
        self.length_squared().sqrt()
    }

    pub fn normalized(self) -> Vec3 {
        let lsq = self.length_squared();
        if lsq == 0.0 {
            return Vec3::ZERO;
        }
        let l = lsq.sqrt();
        Vec3::new(self.x / l, self.y / l, self.z / l)
    }

    pub fn limit_length(self, len: f32) -> Vec3 {
        let l = self.length();
        if l > 0.0 && len < l {
            return self / l * len;
        }
        self
    }

    pub fn lerp(self, to: Vec3, w: f32) -> Vec3 {
        let f = |a: f32, b: f32| a + (b - a) * w;
        Vec3::new(f(self.x, to.x), f(self.y, to.y), f(self.z, to.z))
    }

    pub fn distance_to(self, to: Vec3) -> f32 {
        (to - self).length()
    }

    pub fn is_zero_approx(self) -> bool {
        [self.x, self.y, self.z].iter().all(|v| v.abs() < CMP_EPSILON as f32)
    }

    pub fn rotated(self, axis: Vec3, angle: f32) -> Vec3 {
        Basis::axis_angle(axis, angle).xform(self)
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Vec3;
    fn mul(self, s: f32) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}

impl Mul<Vec3> for Vec3 {
    type Output = Vec3;
    fn mul(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x * o.x, self.y * o.y, self.z * o.z)
    }
}

impl Div<f32> for Vec3 {
    type Output = Vec3;
    fn div(self, s: f32) -> Vec3 {
        Vec3::new(self.x / s, self.y / s, self.z / s)
    }
}

impl Neg for Vec3 {
    type Output = Vec3;
    fn neg(self) -> Vec3 {
        Vec3::new(-self.x, -self.y, -self.z)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Basis {
    pub rows: [[f32; 3]; 3],
}

impl Basis {
    pub const IDENTITY: Basis = Basis { rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] };

    pub fn from_columns(x: Vec3, y: Vec3, z: Vec3) -> Basis {
        Basis { rows: [[x.x, y.x, z.x], [x.y, y.y, z.y], [x.z, y.z, z.z]] }
    }

    pub fn column(&self, i: usize) -> Vec3 {
        Vec3::new(self.rows[0][i], self.rows[1][i], self.rows[2][i])
    }

    fn row(&self, i: usize) -> Vec3 {
        Vec3::new(self.rows[i][0], self.rows[i][1], self.rows[i][2])
    }

    pub fn axis_angle(axis: Vec3, angle: f32) -> Basis {
        let mut r = [[0.0f32; 3]; 3];
        let sq = Vec3::new(axis.x * axis.x, axis.y * axis.y, axis.z * axis.z);
        let cosine = libm::cosf(angle);
        r[0][0] = sq.x + cosine * (1.0 - sq.x);
        r[1][1] = sq.y + cosine * (1.0 - sq.y);
        r[2][2] = sq.z + cosine * (1.0 - sq.z);

        let sine = libm::sinf(angle);
        let t = 1.0 - cosine;

        let mut xyzt = axis.x * axis.y * t;
        let mut zyxs = axis.z * sine;
        r[0][1] = xyzt - zyxs;
        r[1][0] = xyzt + zyxs;

        xyzt = axis.x * axis.z * t;
        zyxs = axis.y * sine;
        r[0][2] = xyzt + zyxs;
        r[2][0] = xyzt - zyxs;

        xyzt = axis.y * axis.z * t;
        zyxs = axis.x * sine;
        r[1][2] = xyzt - zyxs;
        r[2][1] = xyzt + zyxs;
        Basis { rows: r }
    }

    pub fn xform(&self, v: Vec3) -> Vec3 {
        Vec3::new(self.row(0).dot(v), self.row(1).dot(v), self.row(2).dot(v))
    }

    pub fn xform_inv(&self, v: Vec3) -> Vec3 {
        Vec3::new(self.tdot(0, v), self.tdot(1, v), self.tdot(2, v))
    }

    pub fn transposed(&self) -> Basis {
        let r = &self.rows;
        Basis { rows: [[r[0][0], r[1][0], r[2][0]], [r[0][1], r[1][1], r[2][1]], [r[0][2], r[1][2], r[2][2]]] }
    }

    pub fn scaled(&self, s: Vec3) -> Basis {
        let r = &self.rows;
        Basis {
            rows: [
                [r[0][0] * s.x, r[0][1] * s.x, r[0][2] * s.x],
                [r[1][0] * s.y, r[1][1] * s.y, r[1][2] * s.y],
                [r[2][0] * s.z, r[2][1] * s.z, r[2][2] * s.z],
            ],
        }
    }

    pub fn determinant(&self) -> f32 {
        let r = &self.rows;
        r[0][0] * (r[1][1] * r[2][2] - r[2][1] * r[1][2]) - r[1][0] * (r[0][1] * r[2][2] - r[2][1] * r[0][2])
            + r[2][0] * (r[0][1] * r[1][2] - r[1][1] * r[0][2])
    }

    pub fn inverse(&self) -> Basis {
        let r = &self.rows;
        let cofac = |r1: usize, c1: usize, r2: usize, c2: usize| r[r1][c1] * r[r2][c2] - r[r1][c2] * r[r2][c1];
        let co = [cofac(1, 1, 2, 2), cofac(1, 2, 2, 0), cofac(1, 0, 2, 1)];
        let det = r[0][0] * co[0] + r[0][1] * co[1] + r[0][2] * co[2];
        let s = 1.0f32 / det;
        Basis {
            rows: [
                [co[0] * s, cofac(0, 2, 2, 1) * s, cofac(0, 1, 1, 2) * s],
                [co[1] * s, cofac(0, 0, 2, 2) * s, cofac(0, 2, 1, 0) * s],
                [co[2] * s, cofac(0, 1, 2, 0) * s, cofac(0, 0, 1, 1) * s],
            ],
        }
    }

    fn tdot(&self, col: usize, v: Vec3) -> f32 {
        self.rows[0][col] * v.x + self.rows[1][col] * v.y + self.rows[2][col] * v.z
    }
}

impl Mul for Basis {
    type Output = Basis;
    fn mul(self, m: Basis) -> Basis {
        let mut rows = [[0.0f32; 3]; 3];
        for (i, row) in rows.iter_mut().enumerate() {
            let a = self.row(i);
            *row = [m.tdot(0, a), m.tdot(1, a), m.tdot(2, a)];
        }
        Basis { rows }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform3D {
    pub basis: Basis,
    pub origin: Vec3,
}

impl Transform3D {
    pub const IDENTITY: Transform3D = Transform3D { basis: Basis::IDENTITY, origin: Vec3::ZERO };

    pub fn new(basis: Basis, origin: Vec3) -> Self {
        Transform3D { basis, origin }
    }

    pub fn xform(&self, v: Vec3) -> Vec3 {
        let b = &self.basis;
        Vec3::new(b.row(0).dot(v) + self.origin.x, b.row(1).dot(v) + self.origin.y, b.row(2).dot(v) + self.origin.z)
    }

    pub fn xform_inv(&self, v: Vec3) -> Vec3 {
        self.basis.xform_inv(v - self.origin)
    }

    pub fn affine_inverse(&self) -> Transform3D {
        let basis = self.basis.inverse();
        Transform3D { basis, origin: basis.xform(-self.origin) }
    }

    pub fn inverse(&self) -> Transform3D {
        let basis = self.basis.transposed();
        Transform3D { basis, origin: basis.xform(-self.origin) }
    }
}

impl Mul for Transform3D {
    type Output = Transform3D;
    fn mul(self, t: Transform3D) -> Transform3D {
        Transform3D { origin: self.xform(t.origin), basis: self.basis * t.basis }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const BLACK: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };

    pub fn html(s: &str) -> Color {
        if s.is_empty() {
            return Color::BLACK;
        }
        let bytes = s.as_bytes();
        let pos = usize::from(bytes[0] == b'#');
        let digits = bytes.len() - pos;
        let col4 = |ofs: usize| -> i32 {
            match bytes.get(ofs) {
                Some(c @ b'0'..=b'9') => (c - b'0') as i32,
                Some(c @ b'a'..=b'f') => (c - b'a') as i32 + 10,
                Some(c @ b'A'..=b'F') => (c - b'A') as i32 + 10,
                _ => -1,
            }
        };
        let col8 = |ofs: usize| match (col4(ofs), col4(ofs + 1)) {
            (hi, lo) if hi >= 0 && lo >= 0 => hi * 16 + lo,
            _ => -1,
        };
        let (r, g, b, mut a);
        a = 1.0f32;
        match digits {
            3 | 4 => {
                r = col4(pos) as f32 / 15.0;
                g = col4(pos + 1) as f32 / 15.0;
                b = col4(pos + 2) as f32 / 15.0;
                if digits == 4 {
                    a = col4(pos + 3) as f32 / 15.0;
                }
            }
            6 | 8 => {
                r = col8(pos) as f32 / 255.0;
                g = col8(pos + 2) as f32 / 255.0;
                b = col8(pos + 4) as f32 / 255.0;
                if digits == 8 {
                    a = col8(pos + 6) as f32 / 255.0;
                }
            }
            _ => return Color::BLACK,
        }
        if r < 0.0 || g < 0.0 || b < 0.0 || a < 0.0 {
            return Color::BLACK;
        }
        Color { r, g, b, a }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_state_round_trip_reproduces() {
        let mut a = Rng::new(1);
        for _ in 0..5 {
            a.randi();
        }
        let saved = a.state();
        let first: Vec<u32> = (0..8).map(|_| a.randi()).collect();
        a.set_state(saved);
        let again: Vec<u32> = (0..8).map(|_| a.randi()).collect();
        assert_eq!(first, again);
        let mut b = Rng::new(1);
        for _ in 0..5 {
            b.randi();
        }
        assert_eq!(b.state(), saved);
    }

    #[test]
    fn randf_is_unit_interval_and_ranges_bounded() {
        let mut r = Rng::new(7);
        for _ in 0..1000 {
            let f = r.randf();
            assert!((0.0..=1.0).contains(&f));
            let i = r.randi_range(-3, 4);
            assert!((-3..=4).contains(&i));
        }
        assert_eq!(r.randi_range(5, 5), 5);
    }

    #[test]
    fn fnv_of_empty_is_offset_basis() {
        assert_eq!(fnv1a32(""), 0x811C_9DC5);
        assert_eq!(fnv1a32("a"), 0xE40C_292C);
    }

    #[test]
    fn smoothstep_equal_bounds_is_a_step() {
        assert_eq!(smoothstep(2.0, 2.0, 1.0), 0.0);
        assert_eq!(smoothstep(2.0, 2.0, 2.0), 0.0);
        assert_eq!(smoothstep(2.0, 2.0, 3.0), 1.0);
        assert_eq!(smoothstep(0.0, 1.0, 0.5), 0.5);
    }

    #[test]
    fn color_html_forms() {
        assert_eq!(Color::html("#fff"), Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
        assert_eq!(Color::html("ff000080").a, 128.0 / 255.0);
        assert_eq!(Color::html("#zzz"), Color::BLACK);
    }

    #[test]
    fn color_html_rejects_a_non_hex_digit_in_any_pair() {
        assert_eq!(Color::html("#ff001z"), Color::BLACK);
        assert_eq!(Color::html("#z01200"), Color::BLACK);
    }

    #[test]
    fn basis_xform_inv_is_transposed_xform() {
        let b = Basis::axis_angle(Vec3::new(1.0, 2.0, 3.0).normalized(), 0.4);
        let v = Vec3::new(4.0, -5.0, 6.0);
        assert!(b.xform_inv(v).distance_to(b.transposed().xform(v)) < 1e-5);
    }

    #[test]
    fn transform_inverse_round_trips() {
        let t = Transform3D::new(Basis::axis_angle(Vec3::UP, 0.7), Vec3::new(1.0, 2.0, 3.0));
        let p = Vec3::new(4.0, -5.0, 6.0);
        let q = t.affine_inverse().xform(t.xform(p));
        assert!(q.distance_to(p) < 1e-4);
    }
}
