//! Seeded rally stage starts (arch, start control, gazebos, tape, sponsor adverts), flattened into the one mesh the game draws.

use crate::adverts;
use crate::prims::*;
use crate::{Mesh, Rng};
use std::f64::consts::PI;

pub const SEEDS: [u32; 5] = [5, 8, 12, 15, 21];
pub const WIDTH: f64 = 7.0;
pub const LEN: f64 = 50.0;

const SPONSORS: [&str; 12] = ["Severn Motors", "Clywedog Tyres", "Mid-Wales Fuels", "Dylife Quarry", "Cwm Coffee", "Gethin Autos", "Valley Radio", "Hafren Hire", "Draig Oils", "Kite Brakes", "Llyn Water", "Maesnant Tuning"];
const BRANDS: [[&str; 3]; 10] = [
    ["#c8302a", "#fff", "#f0c419"], ["#0f2a5a", "#fff", "#e83a2a"], ["#f0c419", "#111", "#c8302a"], ["#111", "#f0c419", "#fff"], ["#1f6a3a", "#fff", "#e8e4dc"],
    ["#fff", "#0f2a5a", "#2a9ad8"], ["#e06a1a", "#fff", "#111"], ["#2a9ad8", "#fff", "#0f2a5a"], ["#5b2a78", "#fff", "#f0c419"], ["#e8e4dc", "#7a2f2f", "#1f6a3a"],
];
const FONTS: [&str; 5] = ["italic 900 {}px Arial Black, sans-serif", "900 {}px Impact, sans-serif", "bold {}px Georgia, serif", "italic bold {}px sans-serif", "bold {}px Courier New, monospace"];
const TAGS: [&str; 6] = ["Official Partner", "Since 1974", "Proud to support rallying", "Llanidloes", "Fuel for the stages", "Made in Wales"];
const EMBLEMS: [&str; 7] = ["roundel", "chevrons", "tyre", "flame", "peak", "star", "none"];
const CANOPY: [&str; 7] = ["#c8302a", "#2a5aa8", "#e8e4dc", "#1f6a3a", "#e0b030", "#1e1e22", "#e06a1a"];
const LIGHT_CANOPY: [&str; 2] = ["#e8e4dc", "#e0b030"];
const EVENTS: [&str; 5] = ["Hafren Rally", "Severn Stages", "Cambrian Rally", "Plynlimon Stages", "Clywedog Sprint"];

#[derive(Clone, Debug)]
pub struct Sponsor {
    pub seed: u32,
    pub name: String,
    pub bg: String,
    pub fg: String,
    pub ac: String,
    pub font: String,
    pub emblem: String,
    pub back: String,
    pub tag: String,
    pub caps: bool,
}

fn make_sponsor(name: &str, seed: u32, r: &mut Rng) -> Sponsor {
    let [bg, fg, ac] = *pick(r, &BRANDS);
    let font = *pick(r, &FONTS);
    let emblem = *pick(r, &EMBLEMS);
    let back = *pick(r, &["plain", "stripe", "split", "fade"]);
    let tag = *pick(r, &TAGS);
    let caps = r.next() < 0.5;
    Sponsor { seed, name: name.into(), bg: bg.into(), fg: fg.into(), ac: ac.into(), font: font.into(), emblem: emblem.into(), back: back.into(), tag: tag.into(), caps }
}

type Ground<'a> = &'a dyn Fn(f64, f64) -> f64;

fn under(h: Ground, m: &M4, x: f64, z: f64) -> f64 {
    h(m[0] * x + m[8] * z + m[12], m[2] * x + m[10] * z + m[14])
}

fn highest(h: Ground, m: &M4, feet: &[(f64, f64)]) -> f64 {
    feet.iter().map(|f| under(h, m, f.0, f.1)).fold(f64::MIN, f64::max)
}

struct Face<'a> {
    flat: &'a str,
    text: Option<(&'a str, &'a str)>,
}

fn plane(s: &mut Scene, g: &M4, w: f64, h: f64, f: &Face, x: f64, y: f64, z: f64, ry: f64) {
    let m = group(g, x, y, z, ry);
    s.emit(&plane_geo(w, h), &m, &[f.flat], None);
    if let Some((text, fg)) = f.text {
        s.mark(&mul(&m, &compose([0.0, 0.0, 0.003], [0.0; 3], 1.0)), text, fg, w * 0.9, h * 0.6);
    }
}

fn sign2(s: &mut Scene, g: &M4, w: f64, h: f64, f: &Face, x: f64, y: f64, z: f64, ry: f64) {
    plane(s, g, w, h, f, x, y, z + 0.01, ry);
    plane(s, g, w, h, f, x, y, z - 0.01, ry + PI);
}

fn sponsor_face(s: &mut Scene, g: &M4, w: f64, h: f64, ad: &Sponsor, x: f64, y: f64, z: f64, ry: f64) {
    match adverts::cell(ad.seed, &ad.name, w / h) {
        Some(cell) => s.emit_picture(&plane_geo(w, h), &group(g, x, y, z, ry), cell, w, h),
        None => plane(s, g, w, h, &Face { flat: &ad.bg, text: Some((&ad.name, &ad.fg)) }, x, y, z, ry),
    }
}

fn bx(s: &mut Scene, g: &M4, w: f64, h: f64, d: f64, x: f64, y: f64, z: f64, c: &str) {
    s.bx(g, (w, h, d), (x, y, z), c);
}
fn cy(s: &mut Scene, g: &M4, r: f64, h: f64, x: f64, y: f64, z: f64, c: &str, seg: usize) {
    s.cyl(g, r, h, (x, y, z), c, seg, [0.0; 3]);
}

enum Ad<'a> {
    None,
    Text(&'a str),
    Sponsor(&'a Sponsor),
}

fn ink_on(paint: &str) -> &'static str {
    if LIGHT_CANOPY.contains(&paint) { "#111" } else { "#fff" }
}

fn gazebo(s: &mut Scene, g: &M4, ground: Ground, x: f64, z: f64, ry: f64, r: &mut Rng, col: &str, ad: Ad, size: f64) {
    let (h, hs) = (2.1, size / 2.0);
    let leg = hs - 0.05;
    let flat = group(g, x, 0.0, z, ry);
    let base = highest(ground, &flat, &[(-leg, -leg), (-leg, leg), (leg, -leg), (leg, leg), (0.0, 0.0)]);
    let t = group(g, x, base, z, ry);
    let foot = |lx: f64, lz: f64| under(ground, &flat, lx, lz) - base;
    for sx in [-1.0, 1.0] {
        for sz in [-1.0, 1.0] {
            let y = foot(sx * leg, sz * leg);
            cy(s, &t, 0.03, h - y, sx * leg, (h + y) / 2.0, sz * leg, "#bbb", 5);
        }
    }
    for sd in [-1.0, 1.0] {
        bx(s, &t, size, 0.28, 0.02, 0.0, h - 0.12, sd * hs, col);
        bx(s, &t, 0.02, 0.28, size, sd * hs, h - 0.12, 0.0, col);
    }
    s.emit(&cylinder_geo(0.0, hs * 2f64.sqrt(), 0.8, 4), &mul(&t, &compose([0.0, h + 0.4, 0.0], [0.0, PI / 4.0, 0.0], 1.0)), &[col], None);
    if r.next() < 0.5 {
        let y = foot(-hs, -hs).min(foot(hs, -hs));
        bx(s, &t, size, h - y, 0.02, 0.0, (h + y) / 2.0, -hs, &shade(col, 0.85));
    }
    match ad {
        Ad::Text(text) => {
            let fg = ink_on(col);
            plane(s, &t, size * 0.9, 0.24, &Face { flat: col, text: Some((text, fg)) }, 0.0, h - 0.12, hs + 0.015, 0.0);
        }
        Ad::Sponsor(a) => sponsor_face(s, &t, size * 0.96, 0.26, a, 0.0, h - 0.12, hs + 0.015, 0.0),
        Ad::None => {}
    }
    if r.next() < 0.7 {
        bx(s, &t, 1.8, 0.05, 0.7, 0.0, 0.75, hs - 0.6, "#ddd");
        for sx in [-0.8, 0.8] {
            let y = foot(sx, hs - 0.9).min(foot(sx, hs - 0.3));
            bx(s, &t, 0.04, 0.73 - y, 0.6, sx, (0.73 + y) / 2.0, hs - 0.6, "#888");
        }
    }
}

fn arch(s: &mut Scene, g: &M4, ground: Ground, kind: &str, span: f64, r: &mut Rng, text: &str, col: &str) {
    if kind == "none" {
        return;
    }
    let ends = [-1.0, 1.0].map(|sd| under(ground, g, sd * span / 2.0, 0.0));
    if kind == "inflatable" {
        let rad = span / 2.0;
        let mid = (ends[0] + ends[1]) / 2.0;
        s.emit(&torus_geo(rad, 0.55, 8, 24, PI), &mul(g, &compose([0.0, 0.3 + mid, 0.0], [0.0, 0.0, (ends[1] - ends[0]).atan2(span)], 1.0)), &[col], None);
        let g = &group(g, 0.0, mid, 0.0, 0.0);
        sign2(s, g, (span * 0.7).min(9.0), 1.0, &Face { flat: "#fff", text: Some((text, "#111")) }, 0.0, rad * 0.82, 0.0, 0.0);
        return;
    }
    let h = 4.6 + r.next() * 0.8;
    let (q, c) = (0.15, "#c8ccd0");
    let top = h + ends[0].max(ends[1]);
    for (sd, y0) in [(-1.0, ends[0]), (1.0, ends[1])] {
        for dx in [-q, q] {
            for dz in [-q, q] {
                cy(s, g, 0.03, top - y0, sd * span / 2.0 + dx, (top + y0) / 2.0, dz, c, 5);
            }
        }
        for i in 0..(h / 0.5) as usize {
            let y = y0 + 0.3 + i as f64 * (top - y0) / h * 0.5;
            bx(s, g, 2.0 * q, 0.03, 0.03, sd * span / 2.0, y, q, c);
            bx(s, g, 2.0 * q, 0.03, 0.03, sd * span / 2.0, y, -q, c);
        }
        bx(s, g, 0.6, 0.06, 0.6, sd * span / 2.0, y0 + 0.03, 0.0, "#555");
    }
    for dy in [-q, q] {
        for dz in [-q, q] {
            bx(s, g, span + 2.0 * q, 0.06, 0.06, 0.0, top + dy, dz, c);
        }
    }
    let mut x = -span / 2.0;
    while x < span / 2.0 {
        bx(s, g, 0.03, 2.0 * q, 0.03, x, top, q, c);
        bx(s, g, 0.03, 2.0 * q, 0.03, x, top, -q, c);
        x += 0.5;
    }
    sign2(s, g, span * 0.8, 1.1, &Face { flat: col, text: Some((text, ink_on(col))) }, 0.0, top - 0.85, 0.0, 0.0);
}

fn board(s: &mut Scene, g: &M4, ground: Ground, x: f64, z: f64, ry: f64, f: &Face, size: f64) {
    let g = &group(g, 0.0, under(ground, g, x, z), 0.0, 0.0);
    let h = 1.6;
    cy(s, g, 0.04, h, x, h / 2.0, z, "#444", 6);
    s.bxr(g, (size + 0.04, size + 0.04, 0.03), (x, h + size / 2.0 - 0.1, z - 0.02 * ry.cos()), "#222", [0.0, ry, 0.0]);
    plane(s, g, size, size, f, x + 0.005 * ry.sin(), h + size / 2.0 - 0.1, z + 0.005 * ry.cos(), ry);
}

pub const START_CLOCK_TEXT: &str = "00:30";

fn start_clock(s: &mut Scene, g: &M4, ground: Ground, x: f64, z: f64) {
    let base = highest(ground, g, &[(x - 0.35, z), (x + 0.35, z)]);
    let feet = [-0.35, 0.35].map(|dx| (dx, under(ground, g, x + dx, z) - base));
    let g = &group(g, 0.0, base, 0.0, 0.0);
    for (dx, y) in feet {
        cy(s, g, 0.04, 1.6 - y, x + dx, (1.6 + y) / 2.0, z, "#333", 6);
    }
    bx(s, g, 1.3, 0.7, 0.2, x, 1.9, z, "#111");
    plane(s, g, 1.2, 0.5, &Face { flat: "#111", text: Some((START_CLOCK_TEXT, "#ff3020")) }, x, 1.9, z + 0.105, 0.0);
    for (i, col) in ["#e02020", "#e02020", "#e0c020", "#20c040"].iter().enumerate() {
        s.cyl(g, 0.08, 0.06, (x - 0.45 + i as f64 * 0.3, 2.45, z + 0.1), col, 10, [PI / 2.0, 0.0, 0.0]);
    }
    bx(s, g, 1.4, 0.3, 0.15, x, 2.45, z, "#222");
}

fn cone(s: &mut Scene, g: &M4, ground: Ground, x: f64, z: f64) {
    let g = &group(g, 0.0, under(ground, g, x, z), 0.0, 0.0);
    s.emit(&cylinder_geo(0.0, 0.18, 0.7, 8), &mul(g, &compose([x, 0.35, z], [0.0; 3], 1.0)), &["#ee6a12"], None);
    cy(s, g, 0.11, 0.1, x, 0.4, z, "#eee", 8);
}

const FLAG_POLE_M: f64 = 3.4;
const FLAG_REACH_M: f64 = 0.8;
const FLAG_TO_TAPE_M: f64 = 0.3;

fn around(from: f64, to: f64) -> (f64, f64) {
    (from - FLAG_REACH_M, to + FLAG_REACH_M)
}

fn nearest_clear(z: f64, taken: &[(f64, f64)]) -> f64 {
    let clear = |z: &f64| taken.iter().all(|t| *z <= t.0 || *z >= t.1);
    let edges = taken.iter().flat_map(|t| [t.0, t.1]);
    std::iter::once(z).chain(edges).filter(clear).min_by(|a, b| (a - z).abs().total_cmp(&(b - z).abs())).unwrap_or(z)
}

fn turned_off_the_tape(ry: f64, side: f64) -> f64 {
    let towards_tape = side * ry.cos() * FLAG_REACH_M;
    if towards_tape > FLAG_TO_TAPE_M { PI - ry } else { ry }
}

fn flag(s: &mut Scene, g: &M4, ground: Ground, x: f64, z: f64, ry: f64, col: &str) {
    let t = group(g, x, under(ground, g, x, z), z, ry);
    cy(s, &t, 0.025, FLAG_POLE_M, 0.0, FLAG_POLE_M / 2.0, 0.0, "#ccc", 5);
    let mut o = Outline::default();
    o.line_to(0.0, 0.6);
    o.line_to(0.6, 0.7);
    o.quad_to(0.75, 2.8, 0.0, 3.35);
    o.close();
    s.emit(&shape_geo(o), &t, &[col], None);
}

fn tape(s: &mut Scene, g: &M4, ground: Ground, x: f64, z0: f64, z1: f64) {
    if z1 <= z0 {
        return;
    }
    let n = (1.0f64).max(js_round((z1 - z0) / 3.0)) as usize;
    let step = (z1 - z0) / n as f64;
    let stake = |i: usize| under(ground, g, x, z0 + i as f64 * step);
    for i in 0..=n {
        cy(s, g, 0.025, 1.0, x, 0.5 + stake(i), z0 + i as f64 * step, "#ddd", 5);
    }
    for i in 0..n * 3 {
        let (a, b) = (stake(i / 3), stake(i / 3 + 1));
        let y = 0.92 + a + (b - a) * ((i % 3) as f64 + 0.5) / 3.0;
        let long = (step / 3.0).hypot((b - a) / 3.0);
        s.bxr(g, (0.01, 0.06, long), (x, y, z0 + (i as f64 + 0.5) * step / 3.0), if i % 2 == 1 { "#eee" } else { "#d02020" }, [-(b - a).atan2(step), 0.0, 0.0]);
    }
}

const BALE_SIZE: (f64, f64, f64) = (1.2, 0.5, 0.48);
const BALE_Z: f64 = 0.75;
const BALES_END_M: f64 = BALE_Z + BALE_SIZE.0 / 2.0;
const BANNER_HALF_M: f64 = 1.175;

fn banner(s: &mut Scene, g: &M4, ground: Ground, x: f64, z: f64, ry: f64, ad: &Sponsor) {
    let flat = group(g, x, 0.0, z, ry);
    let base = highest(ground, &flat, &[(-1.15, 0.0), (1.15, 0.0)]);
    let t = group(g, x, base, z, ry);
    for sx in [-1.15, 1.15] {
        let y = under(ground, &flat, sx, 0.0) - base;
        bx(s, &t, 0.05, 2.0 - y, 0.05, sx, (2.0 + y) / 2.0, 0.0, "#999");
        bx(s, &t, 0.5, 0.12, 0.25, sx, y + 0.06, 0.0, "#333");
    }
    bx(s, &t, 2.3, 0.05, 0.05, 0.0, 1.97, 0.0, "#999");
    sponsor_face(s, &t, 2.2, 0.8, ad, 0.0, 1.3, 0.03, 0.0);
}

fn portaloo(s: &mut Scene, g: &M4, ground: Ground, x: f64, z: f64, ry: f64, col: &str) {
    let flat = group(g, x, 0.0, z, ry);
    let corners = [(-0.55, -0.55), (-0.55, 0.55), (0.55, -0.55), (0.55, 0.55)];
    let base = highest(ground, &flat, &corners);
    let low = corners.iter().map(|c| under(ground, &flat, c.0, c.1)).fold(base, f64::min);
    let t = group(g, x, base, z, ry);
    bx(s, &t, 1.0, base - low, 1.0, 0.0, (low - base) / 2.0, 0.0, "#555");
    bx(s, &t, 1.1, 2.2, 1.1, 0.0, 1.1, 0.0, col);
    bx(s, &t, 1.2, 0.1, 1.2, 0.0, 2.25, 0.0, &shade(col, 0.8));
    bx(s, &t, 0.8, 1.9, 0.02, 0.0, 1.0, 0.56, &shade(col, 0.9));
}

#[derive(Default)]
pub struct Options {
    pub width: f64,
    pub len: f64,
    pub arch: String,
    pub event: String,
    pub stage: Option<usize>,
}

pub struct StartLine {
    pub mesh: Mesh,
    pub texts: Vec<Text>,
    pub event: String,
    pub arch: String,
    pub canopy: String,
    pub control_left: bool,
    pub gazebos: usize,
    pub ads: Vec<Sponsor>,
    pub outer: f64,
}

pub fn build(seed: u32, o: &Options) -> StartLine {
    build_on(seed, o, &|_, _| 0.0)
}

pub fn build_on(seed: u32, o: &Options, ground: Ground) -> StartLine {
    let event = if o.event.is_empty() { (*pick(&mut Rng::new(seed.wrapping_add(7)), &EVENTS)).to_uppercase() } else { o.event.to_uppercase() };
    let mut r = Rng::new(seed);
    let mut s = Scene::default();
    let g = IDENTITY;
    let (w, l, edge) = (o.width, o.len, o.width / 2.0);
    let mut pool: Vec<&str> = SPONSORS.to_vec();
    shuf(&mut r, &mut pool);
    let ads: Vec<Sponsor> = pool.iter().take(5).map(|n| make_sponsor(n, seed, &mut r)).collect();
    let arch_kind = if o.arch.is_empty() { (*pick(&mut r, &["truss", "truss", "inflatable"])).to_string() } else { o.arch.clone() };
    let brand = *pick(&mut r, &CANOPY);
    let tape_off = 0.8 + r.next() * 0.4;
    let crowd_band = 2.2;
    let back = edge + tape_off + crowd_band;
    let cs = if r.next() < 0.5 { -1.0 } else { 1.0 };
    let (ctl_lo, ctl_hi) = (-4.0, 12.0);

    arch(&mut s, &g, ground, &arch_kind, w + 1.6, &mut r, &event, brand);
    for sd in [-1.0, 1.0] {
        let x = sd * (edge + 1.3);
        let (a, b) = (ground(x, BALE_Z), ground(x, -BALE_Z));
        for (y, z) in [(0.25 + a, BALE_Z), (0.25 + b, -BALE_Z), (0.75 + a.max(b), 0.0)] {
            s.bxr(&g, BALE_SIZE, (x, y, z), "#c8a858", [0.0, PI / 2.0, 0.0]);
        }
    }

    start_clock(&mut s, &g, ground, cs * (edge + 0.9), 1.9);
    gazebo(&mut s, &g, ground, cs * (edge + 2.0), 5.0, -cs * PI / 2.0, &mut r, brand, Ad::Text("START CONTROL"), 3.0);
    board(&mut s, &g, ground, cs * (edge + 0.5), l * 0.35, 0.0, &Face { flat: "#f0c419", text: None }, 0.7);
    board(&mut s, &g, ground, cs * (edge + 0.5), 7.0, 0.0, &Face { flat: "#d02020", text: None }, 0.7);
    board(&mut s, &g, ground, cs * (edge + 0.5), -l * 0.3, 0.0, &Face { flat: "#d8ccb0", text: None }, 0.7);
    let any_stage = 1 + (r.next() * 9.0).floor() as usize;
    let ss = format!("SS{}", o.stage.unwrap_or(any_stage));
    board(&mut s, &g, ground, -cs * (edge + 0.5), 6.0, 0.0, &Face { flat: "#fff", text: Some((&ss, "#111")) }, 0.8);
    let mut z = 1.5;
    while z < 9.0 {
        cone(&mut s, &g, ground, cs * (edge + 0.25), z);
        z += 2.5;
    }

    let bz = 12.0;
    let nb = (bz * 2.0 / 2.4f64).floor() as usize;
    for i in 0..nb {
        let ad = pick(&mut r, &ads);
        let z = -bz + 1.2 + i as f64 * 2.4;
        if z.abs() - BANNER_HALF_M > BALES_END_M {
            banner(&mut s, &g, ground, -cs * (edge + tape_off), z, cs * PI / 2.0, ad);
        }
    }
    for sd in [-1.0, 1.0] {
        let x = sd * (edge + tape_off);
        let skip = if sd == cs { [ctl_lo, ctl_hi] } else { [-bz, bz] };
        tape(&mut s, &g, ground, x, -l / 2.0, skip[0]);
        tape(&mut s, &g, ground, x, skip[1], l / 2.0);
    }
    let on_control_side = vec![around(-0.55, 0.55), around(1.8, 2.0), around(3.5, 6.5), around(7.0, 7.0), around(l * 0.35, l * 0.35), around(-l * 0.3, -l * 0.3)];
    let opposite = vec![around(-0.55, 0.55), around(6.0, 6.0)];
    let mut taken = if cs < 0.0 { [on_control_side, opposite] } else { [opposite, on_control_side] };
    let mut i = 0.0;
    while i < 2.0 + r.next() * 3.0 {
        let sd = if r.next() < 0.5 { -1.0 } else { 1.0 };
        let taken = &mut taken[(sd > 0.0) as usize];
        let fz = nearest_clear((r.next() - 0.3) * l * 0.4, taken);
        taken.push((fz - 2.0 * FLAG_REACH_M, fz + 2.0 * FLAG_REACH_M));
        let ry = turned_off_the_tape(r.next() * 6.0, sd);
        let col = *pick(&mut r, &CANOPY);
        flag(&mut s, &g, ground, sd * (edge + tape_off - FLAG_TO_TAPE_M), fz, ry, col);
        i += 1.0;
    }

    let ps = if r.next() < 0.5 { -1.0 } else { 1.0 };
    let pz = (if r.next() < 0.5 { -1.0 } else { 1.0 }) * l * 0.4;
    let lc = *pick(&mut r, &["#2a5aa8", "#1f6a3a", "#2a8a9a"]);
    let n_loo = 2 + (r.next() * 3.0).floor() as usize;
    for i in 0..n_loo {
        portaloo(&mut s, &g, ground, ps * (back + 0.6), pz + i as f64 * 1.3, -ps * PI / 2.0, lc);
    }
    let mut n_gaz = 0;
    let mut outer = back + 1.2;
    for sd in [-1.0, 1.0] {
        let mut z = -l / 2.0 + 2.0;
        while z < l / 2.0 - 2.0 {
            'body: {
                if sd == cs && z > ctl_lo - 3.0 && z < ctl_hi + 1.0 {
                    break 'body;
                }
                if sd == ps && z > pz - 3.0 && z < pz + n_loo as f64 * 1.3 + 1.5 {
                    break 'body;
                }
                if r.next() < 0.45 {
                    break 'body;
                }
                let big = r.next() < 0.25;
                let size = if big { 4.0 } else { 3.0 };
                let gx = sd * (back + size / 2.0 + r.next() * 0.3);
                let col = *pick(&mut r, &CANOPY);
                let ad = if r.next() < 0.7 { Ad::Sponsor(pick(&mut r, &ads)) } else { Ad::None };
                gazebo(&mut s, &g, ground, gx, z, -sd * PI / 2.0, &mut r, col, ad, size);
                n_gaz += 1;
                if big {
                    z += 1.0;
                }
                outer = outer.max(back + size + 0.3);
            }
            z += 3.6 + r.next() * 6.0;
        }
    }
    s.finish_texts();
    StartLine { mesh: s.mesh, texts: s.texts, event, arch: arch_kind, canopy: brand.into(), control_left: cs < 0.0, gazebos: n_gaz + 1, ads, outer }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prims::testing::contrast;

    fn opts() -> Options {
        Options { width: WIDTH, len: LEN, ..Options::default() }
    }

    #[test]
    fn same_seed_same_start_line() {
        assert_eq!(build(5, &opts()).mesh.pos, build(5, &opts()).mesh.pos);
    }

    #[test]
    fn every_baked_seed_has_labels_and_five_sponsors() {
        for seed in SEEDS {
            let b = build(seed, &opts());
            assert!(b.mesh.tris() > 100);
            assert_eq!(b.ads.len(), 5);
            assert!(b.texts.iter().any(|t| t.text == b.event));
        }
    }

    #[test]
    fn everything_in_the_line_stands_on_the_ground_given() {
        for seed in SEEDS {
            let flat = build(seed, &opts()).mesh.pos;
            let raised = build_on(seed, &opts(), &|_, _| 3.0).mesh.pos;
            assert_eq!(flat.len(), raised.len());
            for (a, b) in flat.chunks(3).zip(raised.chunks(3)) {
                assert!((b[1] - a[1] - 3.0).abs() < 0.01, "left behind at {a:?}");
            }
            assert!(build_on(seed, &opts(), &|x, z| x * 0.6 + z * 0.1).mesh.pos.len() <= flat.len());
        }
    }

    #[test]
    fn everything_that_touches_flat_ground_also_reaches_the_ground_on_a_slope() {
        let slope = |x: f64, z: f64| x * 0.15 + z * 0.1;
        for seed in SEEDS {
            let flat = build(seed, &opts()).mesh.pos;
            let sloped = build_on(seed, &opts(), &slope).mesh.pos;
            for foot in flat.chunks(3).filter(|p| p[1] < 0.02) {
                let near = sloped.chunks(3).filter(|p| (p[0] - foot[0]).hypot(p[2] - foot[2]) < 0.4);
                let lowest = near.map(|p| p[1] as f64 - slope(p[0] as f64, p[2] as f64)).fold(f64::MAX, f64::min);
                assert!(lowest < 0.1, "seed {seed}: what stood at {foot:?} hangs {lowest} m up");
            }
        }
    }

    #[test]
    fn every_sponsor_advert_a_baked_line_draws_is_a_picture() {
        for seed in SEEDS {
            let b = build(seed, &opts());
            for ad in &b.ads {
                assert!(!b.texts.iter().any(|t| t.text == ad.name), "seed {seed}: {} is painted as text", ad.name);
            }
        }
    }

    #[test]
    fn a_chosen_arch_and_event_are_kept() {
        let b = build(5, &Options { arch: "inflatable".into(), event: "my rally".into(), ..opts() });
        assert_eq!((b.arch.as_str(), b.event.as_str()), ("inflatable", "MY RALLY"));
    }

    #[test]
    fn the_board_names_the_stage_given_and_nothing_else_moves() {
        for seed in SEEDS {
            let any = build(seed, &opts());
            for stage in [1, 6, 12] {
                let b = build(seed, &Options { stage: Some(stage), ..opts() });
                let boards: Vec<&str> = b.texts.iter().map(|t| t.text.as_str()).filter(|t| t.starts_with("SS")).collect();
                assert_eq!(boards, [format!("SS{stage}")]);
                assert_eq!(b.mesh.pos, any.mesh.pos);
            }
        }
    }

    #[test]
    fn the_arch_sign_text_stays_readable_on_every_canopy() {
        for seed in 0..64 {
            let b = build(seed, &Options { arch: "truss".into(), ..opts() });
            let sign = b.texts.iter().find(|t| t.text == b.event).unwrap();
            assert!(contrast(&sign.color, &b.canopy) >= 3.0, "seed {seed}: {} on {}", sign.color, b.canopy);
        }
    }

    fn flag_poles(line: &StartLine) -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = Vec::new();
        for v in line.mesh.pos.chunks(3).filter(|v| (v[1] - FLAG_POLE_M as f32).abs() < 1e-4) {
            let p = (v[0] as f64, v[2] as f64);
            if !out.iter().any(|o| (o.0 - p.0).hypot(o.1 - p.1) < 0.06) {
                out.push(p);
            }
        }
        out
    }

    #[test]
    fn flags_stand_clear_of_the_arch_the_start_control_the_boards_and_each_other() {
        let mut seen = 0;
        for seed in 0..64 {
            for arch in ["truss", "inflatable"] {
                let line = build(seed, &Options { arch: arch.into(), ..opts() });
                let poles = flag_poles(&line);
                assert!(poles.len() >= 2, "seed {seed}: {poles:?}");
                seen += poles.len();
                for (i, &(x, z)) in poles.iter().enumerate() {
                    let solid: &[(f64, f64)] = if (x < 0.0) == line.control_left { &[(-0.55, 0.55), (1.8, 2.0), (3.5, 6.5), (7.0, 7.0)] } else { &[(-0.55, 0.55), (6.0, 6.0)] };
                    for &(a, b) in solid {
                        assert!(z < a - 0.7 || z > b + 0.7, "seed {seed}: a flag at {z} in what stands from {a} to {b}");
                    }
                    assert!(poles[i + 1..].iter().all(|o| o.0 * x < 0.0 || (o.1 - z).abs() > 1.4), "seed {seed}: flags cross {poles:?}");
                }
            }
        }
        assert!(seen > 256);
    }

    #[test]
    fn a_flag_never_hangs_through_the_tape_or_banners_behind_it() {
        let mut bad = Vec::new();
        for seed in SEEDS.into_iter().chain(0..64) {
            let line = build(seed, &opts());
            for (x, z) in flag_poles(&line) {
                let blade: Vec<f64> = line.mesh.pos.chunks(3).filter(|v| (v[1] - 0.7).abs() < 1e-3 && ((v[0] as f64 - x).hypot(v[2] as f64 - z) - 0.6).abs() < 0.04).map(|v| v[0] as f64).collect();
                assert!(!blade.is_empty(), "seed {seed}: no flag on the pole at {x}, {z}");
                let past = blade.iter().map(|b| (b - x) * x.signum()).fold(f64::MIN, f64::max);
                if past > FLAG_TO_TAPE_M {
                    bad.push(format!("seed {seed} at z {z:.1}: {past:.2} m"));
                }
            }
        }
        assert!(bad.is_empty(), "{} flags cross the line: {}", bad.len(), bad.join(", "));
    }

    #[test]
    fn no_sponsor_banner_runs_through_the_foot_of_the_arch_or_its_hay_bales() {
        let rail_top = 1.995f32;
        let bales_end = BALES_END_M as f32;
        let mut bad = Vec::new();
        for seed in SEEDS.into_iter().chain(0..64) {
            let line = build(seed, &opts());
            let fence_side = if line.control_left { 1.0 } else { -1.0 };
            let edge = WIDTH as f32 / 2.0;
            let rails: Vec<(f32, f32)> = line
                .mesh
                .pos
                .chunks(9)
                .filter(|t| t.chunks(3).all(|v| (v[1] - rail_top).abs() < 1e-3 && (edge + 0.7..edge + 1.3).contains(&(v[0] * fence_side))))
                .map(|t| (t[2].min(t[5]).min(t[8]), t[2].max(t[5]).max(t[8])))
                .collect();
            assert!(rails.iter().any(|r| r.1 < 0.0) && rails.iter().any(|r| r.0 > 0.0), "seed {seed}: banners are missing on one side of the arch");
            for (from, to) in rails {
                if from < bales_end && to > -bales_end {
                    bad.push(format!("seed {seed}: {from:.2} to {to:.2}"));
                }
            }
        }
        assert!(bad.is_empty(), "{} banner rails cross the arch: {}", bad.len(), bad.join(", "));
    }

    #[test]
    fn a_tape_run_that_ends_before_it_starts_draws_nothing() {
        let mut s = Scene::default();
        tape(&mut s, &IDENTITY, &|_, _| 0.0, 1.0, 5.0, 2.0);
        assert!(s.mesh.pos.is_empty());
    }
}
