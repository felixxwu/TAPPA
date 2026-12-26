//! The arms, springs, axles and driveshafts that visibly join a car's wheels to its body, rebuilt from the wheels' poses.

use crate::aero::Body;
use glam::{Quat, Vec3};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    DoubleWishbone,
    Macpherson,
    TwinIBeam,
    MultiLink,
    SemiTrailing,
    TorsionBeam,
    LeafAxle,
}

impl Kind {
    pub fn parse(name: &str) -> Option<Kind> {
        Some(match name {
            "double_wishbone" => Kind::DoubleWishbone,
            "macpherson" => Kind::Macpherson,
            "twin_i_beam" => Kind::TwinIBeam,
            "multi_link" => Kind::MultiLink,
            "semi_trailing" => Kind::SemiTrailing,
            "torsion_beam" => Kind::TorsionBeam,
            "leaf_axle" => Kind::LeafAxle,
            _ => return None,
        })
    }

    fn solid_axle(self) -> bool {
        self == Kind::LeafAxle
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AxleSpec {
    pub kind: Kind,
    pub hub: [f32; 3],
    pub wheel_width: f32,
    pub driven: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub axles: [AxleSpec; 2],
    pub wheel_radius: f32,
    pub engine_z: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corner {
    pub hub: Vec3,
    pub steer: f32,
    pub lean: f32,
    pub spin: f32,
    pub mount_moved: Vec3,
}

pub type Corners = [[Corner; 2]; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub at: Vec3,
    pub along: Vec3,
    pub u: Vec3,
    pub w: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub piece: u32,
    pub t: f32,
    pub offset: Vec3,
    pub normal: Vec3,
    pub color: [f32; 3],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub points: Vec<Point>,
    pub indices: Vec<u32>,
}

#[derive(Default)]
struct Skin {
    pieces: Vec<Piece>,
    shape: Option<Shape>,
}

type Rgb = [f32; 3];
const ARM: Rgb = [0.29, 0.29, 0.31];
const FRAME: Rgb = [0.15, 0.155, 0.17];
const SHAFT: Rgb = [0.23, 0.23, 0.25];
const DISC: Rgb = [0.36, 0.36, 0.36];
const RUBBER: Rgb = [0.07, 0.07, 0.075];
const DAMPER: Rgb = [0.27, 0.235, 0.09];
const ROD: Rgb = [0.45, 0.45, 0.47];
const LEAF: Rgb = [0.19, 0.175, 0.165];
const RED: Rgb = [0.5, 0.1, 0.08];
const BLUE: Rgb = [0.13, 0.23, 0.46];

const COIL_TURNS: usize = 4;
const COIL_STEPS: usize = 6;
const DAMPER_BODY_M: f32 = 0.24;
const BODY_CLEARANCE_M: f32 = 0.035;
const TRANSAXLE_REACH_M: f32 = 0.9;
const GEARBOX_M: f32 = 0.7;

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

fn across(along: Vec3) -> (Vec3, Vec3) {
    let up = if along.y.abs() > 0.9 { Vec3::Z } else { Vec3::Y };
    let side = up.cross(along).normalize_or(Vec3::X);
    (side, along.cross(side))
}

impl Shape {
    fn tube(&mut self, piece: u32, radii: [f32; 2], sides: usize, color: Rgb) {
        let base = self.points.len() as u32;
        for i in 0..sides {
            let (sin, cos) = (i as f32 / sides as f32 * TAU).sin_cos();
            let normal = v(cos, sin, 0.0);
            self.points.extend([0, 1].map(|end| Point { piece, t: end as f32, offset: normal * radii[end], normal, color }));
        }
        let ring = sides as u32 * 2;
        for i in (0..ring).step_by(2) {
            let next = (i + 2) % ring;
            self.indices.extend([i, next, next + 1, i, next + 1, i + 1].map(|k| base + k));
        }
    }

    fn cap(&mut self, piece: u32, end: f32, radius: f32, sides: usize, color: Rgb) {
        let facing = end * 2.0 - 1.0;
        let base = self.points.len() as u32;
        self.points.extend((0..sides).map(|i| {
            let (sin, cos) = (i as f32 / sides as f32 * TAU).sin_cos();
            Point { piece, t: end, offset: v(cos * facing, sin, 0.0) * radius, normal: Vec3::Z * facing, color }
        }));
        self.indices.extend((1..sides as u32 - 1).flat_map(|i| [base, base + i, base + i + 1]));
    }

    fn block(&mut self, piece: u32, size: [f32; 2], color: Rgb) {
        let (s, u) = (size[0] * 0.5, size[1] * 0.5);
        for k in [-1.0, 1.0] {
            let end = if k < 0.0 { 0.0 } else { 1.0 };
            let faces = [
                (Vec3::Y * k, [(0.0, -u, s * k), (0.0, u, s * k), (1.0, u, s * k), (1.0, -u, s * k)]),
                (Vec3::X * k, [(0.0, u * k, -s), (0.0, u * k, s), (1.0, u * k, s), (1.0, u * k, -s)]),
                (Vec3::Z * k, [(end, -u, -s), (end, -u, s), (end, u, s), (end, u, -s)]),
            ];
            for (normal, corners) in faces {
                let base = self.points.len() as u32;
                self.points.extend(corners.map(|(t, x, y)| Point { piece, t, offset: v(x, y, 0.0), normal, color }));
                self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
            }
        }
    }

    fn coil(&mut self, piece: u32, radius: f32, wire: f32, color: Rgb) {
        let steps = COIL_TURNS * COIL_STEPS;
        let base = self.points.len() as u32;
        for i in 0..=steps {
            let (sin, cos) = (i as f32 / COIL_STEPS as f32 * TAU).sin_cos();
            let out = v(cos, sin, 0.0);
            let round = [out, Vec3::Z * 0.87 - out * 0.5, -Vec3::Z * 0.87 - out * 0.5];
            self.points.extend(round.map(|normal| Point { piece, t: i as f32 / steps as f32, offset: out * radius + normal * wire, normal, color }));
        }
        for i in 0..steps as u32 {
            for k in 0..3 {
                let (p, q) = (base + i * 3 + k, base + i * 3 + (k + 1) % 3);
                self.indices.extend([p, q, q + 3, p, q + 3, p + 3]);
            }
        }
    }
}

impl Skin {
    fn piece(&mut self, piece: Piece, draw: impl FnOnce(&mut Shape, u32)) {
        if let Some(shape) = &mut self.shape {
            draw(shape, self.pieces.len() as u32);
        }
        self.pieces.push(piece);
    }

    fn tube(&mut self, a: Vec3, b: Vec3, radii: [f32; 2], sides: usize, turn: f32, color: Rgb) {
        let (u, w) = across((b - a).normalize_or(Vec3::Y));
        let (sin, cos) = turn.sin_cos();
        self.piece(Piece { at: a, along: b - a, u: u * cos + w * sin, w: w * cos - u * sin }, |s, i| s.tube(i, radii, sides, color));
    }

    fn rod(&mut self, a: Vec3, b: Vec3, radius: f32, color: Rgb) {
        self.tube(a, b, [radius; 2], 5, 0.0, color);
    }

    fn drum(&mut self, a: Vec3, b: Vec3, radius: f32, sides: usize, color: Rgb) {
        let (u, w) = across((b - a).normalize_or(Vec3::Y));
        self.piece(Piece { at: a, along: b - a, u, w }, |s, i| {
            s.tube(i, [radius; 2], sides, color);
            s.cap(i, 0.0, radius, sides, color);
            s.cap(i, 1.0, radius, sides, color);
        });
    }

    fn bush(&mut self, at: Vec3, axis: Vec3, radius: f32) {
        self.drum(at - axis * 0.025, at + axis * 0.025, radius, 6, RUBBER);
    }

    fn slab(&mut self, a: Vec3, b: Vec3, size: [f32; 2], up: Vec3, color: Rgb) {
        let along = (b - a).normalize_or(Vec3::Z);
        let side = along.cross(up).normalize_or(Vec3::X);
        self.piece(Piece { at: a, along: b - a, u: side.cross(along), w: side }, |s, i| s.block(i, size, color));
    }

    fn coil(&mut self, a: Vec3, b: Vec3, radius: f32, wire: f32, color: Rgb) {
        let (u, w) = across((b - a).normalize_or(Vec3::Y));
        self.piece(Piece { at: a, along: b - a, u, w }, |s, i| s.coil(i, radius, wire, color));
    }

    fn damper(&mut self, low: Vec3, high: Vec3, radius: f32) {
        let gap = high - low;
        let sleeve = low + gap.normalize_or(Vec3::Y) * DAMPER_BODY_M.min(gap.length() * 0.62);
        self.drum(low, sleeve, radius, 6, DAMPER);
        self.rod(sleeve, high, radius * 0.45, ROD);
    }

    fn coilover(&mut self, low: Vec3, high: Vec3, radius: f32, color: Rgb) {
        self.damper(low, high, radius * 0.48);
        self.coil(low.lerp(high, 0.3), low.lerp(high, 0.96), radius, 0.01, color);
        self.drum(low.lerp(high, 0.28), low.lerp(high, 0.31), radius + 0.012, 6, FRAME);
    }

    fn arm(&mut self, inner: &[Vec3], outer: Vec3, radius: f32) {
        for &p in inner {
            self.rod(p, outer, radius, ARM);
            self.bush(p, Vec3::Z, radius * 1.7);
        }
        self.bush(outer, Vec3::Y, radius * 1.5);
    }
}

const CELL_M: f32 = 0.05;
const ACROSS: usize = 22;
const ALONG: [f32; 2] = [-0.75, 1.0];
const ROWS: usize = 36;
const LEAF_HALVES_M: [f32; 2] = [0.62, 0.66];
const LEAF_TAIL_GAP_M: f32 = 0.08;

struct Underside {
    z: f32,
    hits: Vec<[Option<f32>; 2]>,
}

impl Underside {
    fn scan(body: &Body, hub: Vec3) -> Underside {
        let hits = (0..ROWS * ACROSS)
            .map(|i| {
                let (x, z) = ((i % ACROSS) as f32 * CELL_M, hub.z + ALONG[0] + (i / ACROSS) as f32 * CELL_M);
                let column = body.column(x as f64 + 7e-4, z as f64 + 7e-4);
                let first = column.iter().copied().reduce(f64::min).map(|y| y as f32);
                let over = column.iter().map(|&y| y as f32).filter(|y| *y > hub.y + 0.12).reduce(f32::min);
                [first, over]
            })
            .collect();
        Underside { z: hub.z + ALONG[0], hits }
    }

    fn at(&self, x: f32, z: f32) -> [Option<f32>; 2] {
        let cell = |d: f32, n: usize| ((d / CELL_M).round().max(0.0) as usize).min(n - 1);
        self.hits[cell(z - self.z, ROWS) * ACROSS + cell(x.abs(), ACROSS)]
    }

    fn tail(&self, x: f32) -> Option<f32> {
        (0..ROWS).rev().map(|i| self.z + i as f32 * CELL_M).find(|&z| self.at(x, z)[0].is_some())
    }
}

struct Axle {
    spec: AxleSpec,
    under: Underside,
}

struct Side<'a> {
    axle: &'a Axle,
    corner: Corner,
    side: f32,
    face: f32,
    radius: f32,
    spring: Rgb,
}

#[derive(Default)]
struct Mounts {
    frame: Vec<Vec3>,
    rack: Option<Vec3>,
    beam: Option<Vec3>,
}

impl Side<'_> {
    fn hub(&self, inboard: f32, y: f32, z: f32) -> Vec3 {
        let local = v(-self.side * (self.axle.spec.wheel_width * 0.5 + inboard), y, z);
        self.corner.hub + Quat::from_rotation_y(self.corner.steer) * Quat::from_rotation_z(self.corner.lean) * local
    }

    fn rest(&self, x: f32, y: f32, z: f32) -> Vec3 {
        let hub = self.axle.spec.hub;
        v(self.side * x, hub[1] + y, hub[2] + z)
    }

    fn low(&self, x: f32, y: f32, z: f32) -> Vec3 {
        let mut p = self.rest(x, y, z);
        if let Some(floor) = self.axle.under.at(p.x, p.z)[0].filter(|f| *f < self.axle.spec.hub[1] + 0.05) {
            p.y = p.y.max(floor + BODY_CLEARANCE_M);
        }
        p + self.corner.mount_moved
    }

    fn high(&self, x: f32, y: f32, z: f32) -> Vec3 {
        let mut p = self.rest(x, y, z);
        if let Some(roof) = self.axle.under.at(p.x, p.z)[1] {
            p.y = p.y.min(roof - 0.02);
        }
        p + self.corner.mount_moved
    }

    fn brake(&self, out: &mut Skin) {
        let (r, s) = (self.radius, self.side);
        out.drum(self.hub(-0.004, 0.0, 0.0), self.hub(0.016, 0.0, 0.0), r * 0.52, 12, DISC);
        out.slab(self.hub(0.006, r * 0.2, r * 0.38), self.hub(0.006, -r * 0.2, r * 0.42), [0.07, 0.05], Vec3::X * s, self.spring);
        if !self.axle.spec.kind.solid_axle() {
            out.slab(self.hub(0.045, -r * 0.4, 0.0), self.hub(0.045, r * 0.38, 0.0), [0.05, 0.075], Vec3::Z, FRAME);
        }
    }

    fn links(&self, out: &mut Skin) -> Mounts {
        let mut m = Mounts::default();
        match self.axle.spec.kind {
            Kind::DoubleWishbone => self.double_wishbone(out, &mut m),
            Kind::Macpherson => self.macpherson(out, &mut m),
            Kind::TwinIBeam => self.twin_i_beam(out),
            Kind::MultiLink => self.multi_link(out, &mut m),
            Kind::SemiTrailing => self.semi_trailing(out, &mut m),
            Kind::TorsionBeam => self.torsion_beam(out, &mut m),
            Kind::LeafAxle => self.leaf(out),
        }
        m
    }

    fn double_wishbone(&self, out: &mut Skin, m: &mut Mounts) {
        let (f, r) = (self.face, self.radius);
        let ball = self.hub(0.05, -r * 0.4, 0.0);
        let lower = [self.low(f * 0.46, -0.09, -0.17), self.low(f * 0.46, -0.09, 0.15)];
        let upper = [self.high(f * 0.58, 0.1, -0.11), self.high(f * 0.58, 0.1, 0.1)];
        out.arm(&lower, ball, 0.017);
        out.arm(&upper, self.hub(0.05, r * 0.4, 0.0), 0.013);
        let foot = lower[0].lerp(lower[1], 0.5).lerp(ball, 0.68) + Vec3::Y * 0.02;
        out.coilover(foot, self.high(f * 0.66, 0.4, 0.0), 0.046, self.spring);
        for (l, u) in lower.into_iter().zip(upper) {
            out.slab(l, u, [0.05, 0.022], Vec3::Y, FRAME);
        }
        m.frame.extend(lower);
    }

    fn macpherson(&self, out: &mut Skin, m: &mut Mounts) {
        let (f, r) = (self.face, self.radius);
        let inner = [self.low(f * 0.5, -0.09, -0.02), self.low(f * 0.5, -0.09, 0.24)];
        out.arm(&inner, self.hub(0.05, -r * 0.4, 0.0), 0.018);
        out.coilover(self.hub(0.06, r * 0.1, 0.0), self.high(f - 0.15, 0.72, 0.02), 0.06, self.spring);
        m.frame.extend(inner);
    }

    fn multi_link(&self, out: &mut Skin, m: &mut Mounts) {
        let (f, r) = (self.face, self.radius);
        let inner = [self.low(f * 0.42, -0.1, -0.16), self.low(f * 0.38, -0.09, 0.14)];
        let upper = self.high(f * 0.55, 0.1, 0.03);
        let carrier = self.hub(0.05, -r * 0.36, 0.09);
        out.arm(&inner[..1], self.hub(0.05, -r * 0.38, -0.07), 0.014);
        out.arm(&inner[1..], carrier, 0.02);
        out.arm(&[upper], self.hub(0.05, r * 0.4, 0.0), 0.013);
        out.arm(&[self.low(f * 0.5, 0.01, 0.2)], self.hub(0.05, 0.0, 0.13), 0.011);
        let blade = self.low(f - 0.09, 0.02, -0.52);
        out.slab(blade, self.hub(0.075, -0.02, -0.04), [0.022, 0.07], Vec3::Y, ARM);
        out.bush(blade, Vec3::X, 0.035);
        out.coil(inner[1].lerp(carrier, 0.6) + Vec3::Y * 0.02, self.high(f * 0.72, 0.27, 0.12), 0.048, 0.011, self.spring);
        out.damper(inner[1].lerp(carrier, 0.85), self.high(f - 0.1, 0.42, 0.15), 0.02);
        out.slab(inner[0], upper, [0.05, 0.022], Vec3::Y, FRAME);
        m.frame.extend(inner);
    }

    fn semi_trailing(&self, out: &mut Skin, m: &mut Mounts) {
        let f = self.face;
        let inner = [self.low(f * 0.35, -0.02, -0.26), self.low(f - 0.1, -0.02, -0.44)];
        let end = self.hub(0.07, -0.03, -0.02);
        for p in inner {
            out.slab(p, end, [0.045, 0.06], Vec3::Y, ARM);
            out.bush(p, Vec3::X, 0.036);
        }
        out.slab(inner[0].lerp(end, 0.55), inner[1].lerp(end, 0.55), [0.05, 0.05], Vec3::Y, ARM);
        out.coilover(self.hub(0.08, -0.03, 0.06), self.high(f - 0.13, 0.5, 0.05), 0.05, self.spring);
        m.frame.extend(inner);
    }

    fn torsion_beam(&self, out: &mut Skin, m: &mut Mounts) {
        let f = self.face;
        let (pivot, end) = (self.low(f - 0.1, 0.02, -0.42), self.hub(0.06, -0.02, 0.0));
        out.slab(pivot, end, [0.045, 0.07], Vec3::Y, ARM);
        out.bush(pivot, Vec3::X, 0.04);
        out.coil(pivot.lerp(end, 0.85) - Vec3::X * self.side * 0.07, self.high(f - 0.18, 0.3, -0.06), 0.052, 0.011, self.spring);
        out.damper(self.hub(0.05, -0.03, 0.08), self.high(f - 0.1, 0.5, 0.1), 0.02);
        m.beam = Some(pivot.lerp(end, 0.4));
    }

    fn twin_i_beam(&self, out: &mut Skin) {
        let (f, r, s) = (self.face, self.radius, self.side);
        let pivot = self.low(-0.14, -0.03, s * 0.045);
        let end = self.hub(0.05, -0.06, 0.0);
        out.slab(pivot, end, [0.045, 0.085], Vec3::Y, ARM);
        out.slab(end, self.hub(0.05, r * 0.3, 0.0), [0.05, 0.05], Vec3::Z, ARM);
        out.bush(pivot, Vec3::Z, 0.035);
        out.slab(pivot, pivot + Vec3::Y * 0.1, [0.05, 0.05], Vec3::Z, FRAME);
        let seat = pivot.lerp(end, 0.8);
        let back = self.low(f * 0.72, 0.04, 0.85);
        out.slab(seat, back, [0.035, 0.055], Vec3::Y, ARM);
        out.slab(back, self.hanger(back), [0.06, 0.06], Vec3::Z, FRAME);
        out.coil(seat + Vec3::Y * 0.05, self.high(f * 0.78, 0.42, 0.0), 0.066, 0.014, self.spring);
        out.damper(pivot.lerp(end, 0.86) + Vec3::Z * 0.09, self.high(f * 0.82, 0.45, 0.16), 0.024);
    }

    fn hanger(&self, p: Vec3) -> Vec3 {
        let body = self.axle.under.at(p.x, p.z)[0].map_or(p.y + 0.15, |y| y + 0.02);
        v(p.x, body.max(p.y + 0.05), p.z)
    }

    fn leaf(&self, out: &mut Skin) {
        let x = self.face - 0.13;
        let inboard = self.axle.spec.hub[0].abs() - x - self.axle.spec.wheel_width * 0.5;
        let seat = self.hub(inboard, -0.065, 0.0);
        let [front, back] = LEAF_HALVES_M;
        let room = self.axle.under.tail(x).map_or(back, |z| z - self.axle.spec.hub[2] - LEAF_TAIL_GAP_M);
        let fit = (room / back).clamp(0.3, 1.0);
        let eyes = [self.rest(x, 0.06, -front * fit) + self.corner.mount_moved, self.rest(x, 0.05, back * fit) + self.corner.mount_moved];
        let pull = seat * 2.0 - (eyes[0] + eyes[1]) * 0.5;
        let curve = |t: f32| eyes[0] * (1.0 - t).powi(2) + pull * (2.0 * t * (1.0 - t)) + eyes[1] * t * t;
        for (i, trim) in [0.0, 0.14, 0.27, 0.38f32].into_iter().enumerate() {
            let at = |n: usize| curve(trim + (1.0 - 2.0 * trim) * n as f32 / 6.0) - Vec3::Y * i as f32 * 0.013;
            for n in 0..6 {
                out.slab(at(n), at(n + 1), [0.062, 0.011], Vec3::Y, if i % 2 == 0 { ARM } else { LEAF });
            }
        }
        for eye in eyes {
            out.slab(eye, self.hanger(eye), [0.05, 0.03], Vec3::X, FRAME);
            out.bush(eye, Vec3::X, 0.025);
        }
        for dz in [-0.05, 0.05] {
            out.rod(seat + v(0.0, -0.05, dz), seat + v(0.0, 0.12, dz), 0.01, ROD);
        }
        out.slab(seat + v(0.0, -0.052, -0.08), seat + v(0.0, -0.052, 0.08), [0.1, 0.014], Vec3::Y, FRAME);
        out.damper(seat + v(-self.side * 0.09, 0.0, self.side * 0.06), self.high(x - 0.16, 0.34, self.side * 0.24), 0.024);
    }

    fn steering(&self, out: &mut Skin, m: &mut Mounts) {
        let (inner, outer) = (self.low(self.face * 0.5, 0.0, 0.15), self.hub(0.06, 0.0, 0.13));
        out.rod(inner, outer, 0.011, ROD);
        out.tube(inner, inner.lerp(outer, 0.3), [0.024, 0.014], 6, 0.0, RUBBER);
        m.rack = Some(inner);
    }

    fn half_shaft(&self, out: &mut Skin, diff: Vec3) {
        let (a, b, spin) = (diff + Vec3::X * self.side * 0.11, self.hub(0.04, 0.0, 0.0), self.corner.spin * self.side);
        out.tube(a, b, [0.018; 2], 5, spin, SHAFT);
        out.tube(a, a.lerp(b, 0.26), [0.05, 0.02], 7, spin, RUBBER);
        out.tube(a.lerp(b, 0.78), b, [0.02, 0.048], 7, spin, RUBBER);
    }
}

pub struct Rig {
    spec: Spec,
    axles: [Axle; 2],
}

impl Rig {
    pub fn new(spec: Spec, body: &Body) -> Rig {
        let axles = spec.axles.map(|a| Axle { spec: a, under: Underside::scan(body, Vec3::from(a.hub)) });
        Rig { spec, axles }
    }

    pub fn settle(&self, corners: &mut Corners) {
        for (axle, pair) in self.axles.iter().zip(corners) {
            if axle.spec.kind.solid_axle() {
                let across = pair[1].hub - pair[0].hub;
                let tilt = across.y.atan2(across.x);
                pair.iter_mut().for_each(|c| c.lean += tilt);
            }
        }
    }

    pub fn shape(&self) -> Shape {
        let rest = self.spec.axles.map(|a| [-1.0, 1.0].map(|side| Corner { hub: v(a.hub[0].abs() * side, a.hub[1], a.hub[2]), ..Corner::default() }));
        let mut out = Skin { shape: Some(Shape::default()), ..Skin::default() };
        self.build(&mut out, &rest);
        out.shape.unwrap_or_default()
    }

    pub fn pose(&self, corners: &Corners) -> Vec<Piece> {
        let mut out = Skin::default();
        self.build(&mut out, corners);
        out.pieces
    }

    fn build(&self, out: &mut Skin, corners: &Corners) {
        let spring = if self.axles[0].spec.kind == Kind::DoubleWishbone { RED } else { BLUE };
        for (i, (axle, pair)) in self.axles.iter().zip(corners).enumerate() {
            self.axle(out, axle, pair, i == 0, spring);
        }
    }

    fn axle(&self, out: &mut Skin, axle: &Axle, pair: &[Corner; 2], front: bool, spring: Rgb) {
        let hub = Vec3::from(axle.spec.hub);
        let face = hub.x.abs() - axle.spec.wheel_width * 0.5;
        let sides = [0, 1].map(|i| Side { axle, corner: pair[i], side: if i == 0 { -1.0 } else { 1.0 }, face, radius: self.spec.wheel_radius, spring });
        let mounts = sides.each_ref().map(|s| {
            s.brake(out);
            let mut m = s.links(out);
            if front {
                s.steering(out, &mut m);
            }
            m
        });
        for (l, r) in mounts[0].frame.iter().zip(&mounts[1].frame) {
            out.slab(*l, *r, [0.06, 0.05], Vec3::Y, FRAME);
        }
        for m in &mounts {
            if let [a, b] = m.frame[..] {
                out.slab(a, b, [0.05, 0.05], Vec3::Y, FRAME);
            }
        }
        for (l, r, size, color) in [(mounts[0].rack, mounts[1].rack, 0.044, FRAME), (mounts[0].beam, mounts[1].beam, 0.075, ARM)] {
            if let (Some(l), Some(r)) = (l, r) {
                out.slab(l, r, [size; 2], Vec3::Y, color);
            }
        }
        if axle.spec.kind == Kind::TwinIBeam {
            let [l, r] = [-1.0, 1.0].map(|s| v(s * face * 0.75, hub.y + 0.07, hub.z));
            out.slab(l, r, [0.12, 0.07], Vec3::Y, FRAME);
        }
        let sag = (pair[0].mount_moved + pair[1].mount_moved) * 0.5;
        let diff = if axle.spec.kind.solid_axle() { self.live_axle(out, &sides) } else { v(0.0, hub.y + 0.01, hub.z) + sag };
        if axle.spec.driven {
            if !axle.spec.kind.solid_axle() {
                out.slab(diff - Vec3::Z * 0.13, diff + Vec3::Z * 0.13, [0.24, 0.19], Vec3::Y, FRAME);
                sides.iter().for_each(|s| s.half_shaft(out, diff));
            }
            self.driveline(out, hub.z, diff, (pair[0].spin + pair[1].spin) * 0.5);
        }
    }

    fn live_axle(&self, out: &mut Skin, sides: &[Side; 2]) -> Vec3 {
        let [l, r] = sides.each_ref().map(|s| s.hub(0.0, 0.0, 0.0));
        let (mid, half) = (l.lerp(r, 0.5), (r - l).normalize_or(Vec3::X) * 0.15);
        out.tube(l, r, [0.042; 2], 7, 0.0, SHAFT);
        if sides[0].axle.spec.driven {
            out.tube(mid - half, mid, [0.05, 0.135], 8, 0.0, FRAME);
            out.tube(mid, mid + half, [0.135, 0.05], 8, 0.0, FRAME);
        }
        mid
    }

    fn driveline(&self, out: &mut Skin, rest_z: f32, diff: Vec3, spin: f32) {
        let gap = rest_z - self.spec.engine_z;
        let (toward, engine) = (gap.signum(), self.spec.engine_z);
        if gap.abs() < TRANSAXLE_REACH_M {
            out.slab(diff + Vec3::Y * 0.02, v(0.0, diff.y + 0.06, engine), [0.3, 0.2], Vec3::Y, FRAME);
            return;
        }
        let rest_y = self.axles[1].spec.hub[1].max(self.axles[0].spec.hub[1]);
        let (bell, tail) = (v(0.0, rest_y + 0.1, engine), v(0.0, rest_y + 0.07, engine + toward * GEARBOX_M));
        out.slab(bell - Vec3::Z * toward * 0.35, bell, [0.3, 0.24], Vec3::Y, FRAME);
        out.tube(bell, bell.lerp(tail, 0.35), [0.17, 0.1], 8, 0.0, SHAFT);
        out.drum(bell.lerp(tail, 0.35), tail, 0.085, 8, SHAFT);
        let nose = diff - Vec3::Z * toward * 0.26;
        out.tube(nose, diff, [0.045, 0.085], 7, 0.0, FRAME);
        out.tube(tail, nose, [0.036; 2], 6, spin * 3.0, ARM);
        for joint in [tail, nose] {
            out.bush(joint, Vec3::Z, 0.052);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [Kind; 7] = [Kind::DoubleWishbone, Kind::Macpherson, Kind::TwinIBeam, Kind::MultiLink, Kind::SemiTrailing, Kind::TorsionBeam, Kind::LeafAxle];
    const HUB: Vec3 = Vec3::new(0.75, -0.28, 1.35);

    fn spec(front: Kind, rear: Kind, driven: [bool; 2]) -> Spec {
        let axle = |kind, z: f32, driven| AxleSpec { kind, hub: [HUB.x, HUB.y, z], wheel_width: 0.2, driven };
        Spec { axles: [axle(front, -HUB.z, driven[0]), axle(rear, HUB.z, driven[1])], wheel_radius: 0.32, engine_z: -1.0 }
    }

    fn corners(travel: [f32; 4], steer: f32) -> Corners {
        [0, 1].map(|a| {
            [0, 1].map(|s| Corner {
                hub: v([-HUB.x, HUB.x][s], HUB.y + travel[a * 2 + s], [-HUB.z, HUB.z][a]),
                steer: if a == 0 { steer } else { 0.0 },
                ..Corner::default()
            })
        })
    }

    fn rig(spec: Spec) -> Rig {
        Rig::new(spec, &Body(&[]))
    }

    #[derive(Debug)]
    struct Placed {
        pos: Vec3,
        normal: Vec3,
        color: Rgb,
    }

    struct Posed {
        points: Vec<Placed>,
        indices: Vec<u32>,
    }

    fn placed(pieces: &[Piece], shape: Shape) -> Posed {
        let points = shape.points.iter().map(|p| {
            let piece = pieces[p.piece as usize];
            let turn = glam::Mat3::from_cols(piece.u, piece.w, piece.u.cross(piece.w));
            Placed { pos: piece.at + piece.along * p.t + turn * p.offset, normal: turn * p.normal, color: p.color }
        });
        Posed { points: points.collect(), indices: shape.indices }
    }

    impl Rig {
        fn posed(&self, corners: &Corners) -> Posed {
            placed(&self.pose(corners), self.shape())
        }
    }

    fn nearest(skin: &Posed, at: Vec3) -> f32 {
        skin.points.iter().map(|p| p.pos.distance(at)).fold(f32::MAX, f32::min)
    }

    #[test]
    fn every_kind_keeps_its_pieces_and_stays_finite_through_travel_steering_and_another_cars_wheelbase() {
        for kind in KINDS {
            let rig = rig(spec(kind, kind, [true; 2]));
            let shape = rig.shape();
            let pieces = shape.points.iter().map(|p| p.piece as usize + 1).max().unwrap();
            assert!(shape.indices.iter().all(|i| (*i as usize) < shape.points.len()));
            let mut poses: Vec<Corners> = [-2.0, -1.0, 1.0, 2.0].map(|dz| corners([0.0; 4], 0.0).map(|pair| pair.map(|c| Corner { hub: c.hub + Vec3::Z * dz, mount_moved: Vec3::Z * dz, ..c }))).to_vec();
            for travel in [[-0.3; 4], [0.2; 4], [0.2, -0.3, -0.3, 0.2]] {
                poses.extend([-0.6, 0.0, 0.6].map(|steer| corners(travel, steer)));
            }
            for at in poses {
                assert_eq!(rig.pose(&at).len(), pieces, "{kind:?} {at:?}");
                assert!(rig.posed(&at).points.iter().all(|p| p.pos.is_finite() && (p.normal.length() - 1.0).abs() < 0.02), "{kind:?} {at:?}");
            }
        }
    }

    #[test]
    fn something_reaches_every_wheel_wherever_it_has_travelled_to() {
        for kind in KINDS {
            let rig = rig(spec(kind, kind, [false; 2]));
            for travel in [-0.3, 0.0, 0.2] {
                let at = corners([travel; 4], 0.3);
                let skin = rig.posed(&at);
                for c in at.iter().flatten() {
                    let inner_face = c.hub - v(c.hub.x.signum() * 0.1, 0.0, 0.0);
                    assert!(nearest(&skin, inner_face) < 0.2, "{kind:?} at {travel}");
                }
            }
        }
    }

    #[test]
    fn the_left_side_mirrors_the_right_apart_from_coils_crossed_beams_and_staggered_dampers() {
        for kind in KINDS.into_iter().filter(|k| !matches!(k, Kind::TwinIBeam | Kind::LeafAxle)) {
            let skin = rig(spec(kind, kind, [false; 2])).posed(&corners([0.05; 4], 0.0));
            for p in skin.points.iter().filter(|p| ![RED, BLUE].contains(&p.color)) {
                assert!(nearest(&skin, p.pos * v(-1.0, 1.0, 1.0)) < 0.03, "{kind:?} {p:?}");
            }
        }
    }

    #[test]
    fn a_solid_axle_leans_both_its_wheels_and_leaves_the_others_alone() {
        let rig = rig(spec(Kind::Macpherson, Kind::LeafAxle, [false, true]));
        let mut at = corners([0.1, -0.1, 0.1, -0.1], 0.0);
        let front = at[0];
        rig.settle(&mut at);
        assert_eq!(at[0], front);
        assert!(at[1][0].lean < -0.1 && at[1][0].lean == at[1][1].lean, "{:?}", at[1]);
    }

    #[test]
    fn a_wheel_bent_on_a_solid_axle_keeps_its_own_lean_on_top_of_the_axles() {
        let rig = rig(spec(Kind::Macpherson, Kind::LeafAxle, [false, true]));
        let mut straight = corners([0.0, 0.0, 0.1, -0.1], 0.0);
        let mut bent = straight;
        bent[1][0].lean = 0.2;
        rig.settle(&mut straight);
        rig.settle(&mut bent);
        assert!((bent[1][0].lean - straight[1][0].lean - 0.2).abs() < 1e-6, "{:?}", bent[1]);
        assert_eq!(bent[1][1], straight[1][1]);
    }

    #[test]
    fn a_damper_sleeve_keeps_its_length_while_the_rod_slides() {
        let sleeve = |gap: f32| {
            let mut s = Skin { shape: Some(Shape::default()), ..Skin::default() };
            s.damper(Vec3::ZERO, Vec3::Y * gap, 0.02);
            placed(&s.pieces, s.shape.unwrap()).points.iter().filter(|p| p.color == DAMPER).map(|p| p.pos.y).fold(0.0, f32::max)
        };
        assert!((sleeve(0.42) - sleeve(0.6)).abs() < 1e-6);
    }

    #[test]
    fn a_propshaft_runs_unbroken_from_the_gearbox_to_the_axle_it_drives() {
        for kind in [Kind::LeafAxle, Kind::MultiLink] {
            let undriven = rig(spec(Kind::TwinIBeam, kind, [false; 2]));
            let driven = rig(spec(Kind::TwinIBeam, kind, [false, true]));
            for travel in [-0.3, 0.0, 0.2] {
                let at = corners([travel; 4], 0.0);
                assert!(driven.posed(&at).points.len() > undriven.posed(&at).points.len());
                let skin = driven.posed(&at);
                let mut spans: Vec<(f32, f32)> = skin.indices.chunks_exact(3).filter_map(|t| {
                    let p = [0, 1, 2].map(|i| skin.points[t[i] as usize].pos);
                    p.iter().all(|p| p.x.abs() < 0.2).then(|| (p.iter().map(|p| p.z).fold(f32::MAX, f32::min), p.iter().map(|p| p.z).fold(f32::MIN, f32::max)))
                }).collect();
                spans.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut reached = -1.0;
                for (from, to) in spans {
                    if from <= reached + 1e-3 {
                        reached = f32::max(reached, to);
                    }
                }
                assert!(reached >= HUB.z - 0.15, "{kind:?} at {travel}: the driveline stops at {reached}");
            }
        }
    }

    #[test]
    fn both_half_shafts_turn_the_same_way_as_their_wheels() {
        let rig = rig(spec(Kind::Macpherson, Kind::MultiLink, [true; 2]));
        let still = corners([0.0; 4], 0.0);
        let turned = still.map(|pair| pair.map(|c| Corner { spin: 0.1, ..c }));
        let (a, b) = (rig.posed(&still), rig.posed(&turned));
        for hub in still.iter().flatten().map(|c| c.hub) {
            let on_shaft = |p: &Placed| p.pos.x * hub.x.signum() > 0.1 && p.pos.z * hub.z > 0.0;
            let turn: f32 = a.points.iter().zip(&b.points).filter(|(p, _)| on_shaft(p)).map(|(p, q)| (p.pos - hub).cross(q.pos - p.pos).x).sum();
            assert!(turn > 1e-4, "the shaft at {hub} turns {turn} about x, its wheel the other way");
        }
    }

    #[test]
    fn inner_mounts_stay_above_the_floor_of_the_body() {
        let floor = HUB.y - 0.02;
        let body: Vec<f32> = [[-3.0, floor, -4.0], [3.0, floor, -4.0], [0.0, floor, 9.0]].concat();
        let axle = spec(Kind::DoubleWishbone, Kind::DoubleWishbone, [false; 2]);
        let bare = rig(axle);
        let floored = Rig::new(axle, &Body(&body));
        let lowest = |r: &Rig| r.posed(&corners([0.0; 4], 0.0)).points.iter().filter(|p| p.pos.x.abs() < 0.36).map(|p| p.pos.y).fold(f32::MAX, f32::min);
        assert!(lowest(&bare) < floor);
        assert!(lowest(&floored) >= floor);
    }

    #[test]
    fn leaf_springs_end_under_the_body_and_keep_their_length_when_there_is_room() {
        let axle = spec(Kind::Macpherson, Kind::LeafAxle, [false; 2]);
        let reach = |tail: f32| {
            let y = HUB.y + 0.2;
            let body = [[-3.0, y, -4.0], [3.0, y, -4.0], [3.0, y, tail], [-3.0, y, -4.0], [3.0, y, tail], [-3.0, y, tail]].concat();
            let skin = Rig::new(axle, &Body(&body)).posed(&corners([0.0; 4], 0.0));
            skin.points.iter().map(|p| p.pos.z).fold(f32::MIN, f32::max)
        };
        for overhang in [0.35, 0.5, 0.65] {
            let tail = HUB.z + overhang;
            assert!(reach(tail) < tail, "a spring reaches {} past a tail at {tail}", reach(tail));
        }
        assert_eq!(reach(HUB.z + 0.9), reach(HUB.z + 3.0));
    }

    #[test]
    fn a_crushed_corner_carries_its_mounts_with_it_and_leaves_the_other_side() {
        let rig = rig(spec(Kind::DoubleWishbone, Kind::MultiLink, [false; 2]));
        let straight = corners([0.0; 4], 0.0);
        let mut bent = straight;
        bent[0][0].mount_moved = v(0.1, 0.0, 0.0);
        let (a, b) = (rig.posed(&straight), rig.posed(&bent));
        let moved = |left: bool| a.points.iter().zip(&b.points).filter(|(p, _)| p.pos.z < 0.0 && (p.pos.x < 0.0) == left).any(|(p, q)| p.pos.distance(q.pos) > 0.05);
        assert!(moved(true) && !moved(false));
    }
}
