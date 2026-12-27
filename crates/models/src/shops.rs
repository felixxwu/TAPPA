//! Seeded roadside car shops and tuning garages, flattened into the one mesh the game draws.

use crate::prims::*;
use crate::{Mesh, Rng, Solid, WALL_M};
use std::f64::consts::PI;

pub struct Palette {
    pub wall: &'static str,
    pub roof: &'static str,
    pub trim: &'static str,
    pub door: &'static str,
    pub pad: &'static str,
    pub accent: &'static str,
}

pub const PALETTES: [(&str, Palette); 4] = [
    ("Rusty tin", Palette { wall: "#8a4a2c", roof: "#6d6f70", trim: "#e8e0cc", door: "#4d5a63", pad: "#7d7a72", accent: "#c8402a" }),
    ("Green shed", Palette { wall: "#4d6a4a", roof: "#555a58", trim: "#dfd9c4", door: "#8a8f90", pad: "#807d74", accent: "#e0b030" }),
    ("Whitewash", Palette { wall: "#d8d4c6", roof: "#5a4a44", trim: "#2f3a4a", door: "#a33a2a", pad: "#8a867c", accent: "#2f6aa8" }),
    ("Blue garage", Palette { wall: "#486a88", roof: "#47494c", trim: "#e8e8e0", door: "#c9cdd0", pad: "#76746e", accent: "#e8d030" }),
];

pub const STYLES: [(&str, &str); 6] = [
    ("tin", "Corrugated tin workshop"),
    ("barn", "Stone barn, slate roof"),
    ("nissen", "Nissen hut"),
    ("showroom", "Glass-fronted showroom"),
    ("cabin", "Portakabin + steel canopy"),
    ("timber", "Timber-clad shed"),
];

const DISPLAY_PARTS: [&str; 5] = ["turbo", "lightweight", "radiator", "gearbox", "rollcage"];
const NAMES: [&str; 6] = ["Garage", "Motors", "Autos", "Tuning", "Breakers", "Car Sales"];
const PRE: [&str; 6] = ["Gwyn's", "Hafren", "Dai's", "Valley", "Cwm", "Mid-Wales"];
const PLACES: [&str; 6] = ["Hafren", "Cwmbiga", "Llanidloes", "Staylittle", "Dylife", "Clywedog"];

pub struct Options {
    pub pal: String,
    pub size: f64,
    pub sign: String,
    pub bunting: bool,
    pub style: String,
    pub no_pad: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { pal: PALETTES[0].0.into(), size: 1.0, sign: String::new(), bunting: true, style: String::new(), no_pad: false }
    }
}

pub struct Info {
    pub style: String,
    pub desc: String,
    pub sign_style: String,
    pub fence: String,
    pub pad_w: f64,
    pub z_back: f64,
    pub z_front: f64,
    pub ext_l: f64,
    pub ext_r: f64,
    pub bd: f64,
    pub wh: f64,
}

pub struct Shop {
    pub mesh: Mesh,
    pub texts: Vec<Text>,
    pub bounds: [f64; 5],
    pub solids: Vec<Solid>,
    pub fence: Vec<Solid>,
    pub sign: String,
    pub info: Info,
}

pub fn default_sign(seed: u32) -> String {
    let mut r = Rng::new(seed.wrapping_add(7));
    if r.next() < 0.25 {
        format!("Garej {}", pick(&mut r, &PLACES))
    } else {
        let p = pick(&mut r, &PRE);
        format!("{} {}", p, pick(&mut r, &NAMES))
    }
}

type Pal = &'static Palette;

fn bx(s: &mut Scene, g: &M4, w: f64, h: f64, d: f64, x: f64, y: f64, z: f64, c: &str) {
    s.bx(g, (w, h, d), (x, y, z), c);
}
fn bxr(s: &mut Scene, g: &M4, w: f64, h: f64, d: f64, x: f64, y: f64, z: f64, c: &str, rot: [f64; 3]) {
    s.bxr(g, (w, h, d), (x, y, z), c, rot);
}
fn cy(s: &mut Scene, g: &M4, r: f64, h: f64, x: f64, y: f64, z: f64, c: &str, seg: usize) {
    s.cyl(g, r, h, (x, y, z), c, seg, [0.; 3]);
}
fn cyr(s: &mut Scene, g: &M4, r: f64, h: f64, x: f64, y: f64, z: f64, c: &str, seg: usize, rot: [f64; 3]) {
    s.cyl(g, r, h, (x, y, z), c, seg, rot);
}

fn layer(s: &mut Scene, g: &M4, w: f64, h: f64, x: f64, y: f64, z: f64, f: f64, c: &str) {
    bx(s, g, w, h, f + 0.02, x, y, z + (f - 0.02) / 2.0, c);
}

fn poly(s: &mut Scene, g: &M4, pts: &[[f64; 2]], d: f64, c: &str, x: f64, y: f64, z: f64) {
    s.extrude(g, Outline::from_points(pts), d, (x, y, z), c, 0.0);
}

fn arch(w: f64, h: f64, n: usize) -> Vec<[f64; 2]> {
    (0..=n).map(|i| { let a = PI * i as f64 / n as f64; [a.cos() * w / 2.0, a.sin() * h] }).collect()
}

fn ribs(s: &mut Scene, g: &M4, w: f64, h: f64, z: f64, c: &str, step: f64) {
    let mut x = -w / 2.0 + step / 2.0;
    while x < w / 2.0 {
        bx(s, g, 0.07, h, 0.05, x, h / 2.0, z, c);
        x += step;
    }
}

fn roof_h(k: &str, w: f64, h: f64, x: f64, dir: f64) -> f64 {
    match k {
        "gable" => h * (1.0 - 2.0 * x.abs() / w),
        "mono" => h * (0.5 + dir * x / w),
        "curved" => h * (1.0 - (2.0 * x / w).powi(2)).max(0.0).sqrt(),
        _ => 0.2,
    }
}

fn roof(s: &mut Scene, g: &M4, kind: &str, w: f64, d: f64, h: f64, y: f64, c: &str, wall_c: &str, dir: f64) {
    match kind {
        "gable" => {
            poly(s, g, &[[-w / 2.0, 0.0], [w / 2.0, 0.0], [0.0, h]], d, wall_c, 0.0, y, 0.0);
            let a = h.atan2(w / 2.0);
            let len = (w / 2.0).hypot(h) + 0.4;
            for sd in [-1.0, 1.0] {
                bxr(s, g, len, 0.12, d + 0.6, sd * w / 4.0, y + h / 2.0 + 0.07, 0.0, c, [0.0, 0.0, -sd * a]);
            }
        }
        "mono" => {
            poly(s, g, &[[-w / 2.0, 0.0], [w / 2.0, 0.0], [dir * w / 2.0, h]], d, wall_c, 0.0, y, 0.0);
            bxr(s, g, w.hypot(h) + 0.4, 0.12, d + 0.6, 0.0, y + h / 2.0 + 0.07, 0.0, c, [0.0, 0.0, dir * h.atan2(w)]);
        }
        "curved" => poly(s, g, &arch(w + 0.2, h, 14), d + 0.4, c, 0.0, y, 0.0),
        _ => {
            bx(s, g, w + 0.3, 0.2, d + 0.3, 0.0, y + 0.1, 0.0, c);
            let p = shade(wall_c, 0.9);
            for sd in [-1.0, 1.0] {
                bx(s, g, w + 0.3, 0.45, 0.18, 0.0, y + 0.22, sd * (d / 2.0 + 0.06), &p);
                bx(s, g, 0.18, 0.45, d + 0.3, sd * (w / 2.0 + 0.06), y + 0.22, 0.0, &p);
            }
        }
    }
}

const WIN_Y: f64 = 1.7;

enum Slot {
    Roller(f64, f64),
    Door(&'static str),
    Win(f64, f64),
    Barn(f64, f64, String),
}

impl Slot {
    fn w(&self) -> f64 {
        match self {
            Slot::Roller(w, _) | Slot::Win(w, _) | Slot::Barn(w, _, _) => *w,
            Slot::Door(_) => 1.0,
        }
    }

    fn draw(&self, s: &mut Scene, g: &M4, pal: Pal, x: f64, ww: f64, z: f64) {
        match self {
            Slot::Roller(_, h) => {
                layer(s, g, ww + 0.2, h + 0.1, x, h / 2.0 + 0.05, z, 0.08, pal.trim);
                layer(s, g, ww, *h, x, h / 2.0, z, 0.14, pal.door);
                let dark = shade(pal.door, 0.7);
                for k in 1..7 {
                    layer(s, g, ww - 0.02, 0.03, x, k as f64 * h / 7.0, z, 0.20, &dark);
                }
            }
            Slot::Door(c) => {
                layer(s, g, ww, 2.0, x, 1.0, z, 0.08, pal.trim);
                layer(s, g, ww - 0.2, 1.9, x, 0.95, z, 0.14, c);
            }
            Slot::Win(_, y) => win(s, g, x, *y, z, ww, 0.9, pal.trim),
            Slot::Barn(_, h, c) => {
                layer(s, g, ww + 0.3, h + 0.15, x, h / 2.0 + 0.07, z, 0.08, "#2a1e14");
                for sd in [-1.0, 1.0] {
                    layer(s, g, ww / 2.0 - 0.03, *h, x + sd * ww / 4.0, h / 2.0, z, 0.14, c);
                }
                layer(s, g, 0.05, h - 0.02, x, h / 2.0, z, 0.20, "#222");
            }
        }
    }
}

fn front(s: &mut Scene, g: &M4, pal: Pal, bw: f64, slots: &[Slot], z: f64, cx: f64) -> Option<f64> {
    let gap = 0.5;
    let mut tot = slots.iter().map(Slot::w).sum::<f64>() + gap * (slots.len() as f64 - 1.0);
    let k = (1.0f64).min((bw - 1.2) / tot);
    tot *= k;
    let mut x = -tot / 2.0;
    let mut door_x = None;
    for sl in slots {
        let w = sl.w() * k;
        let mid = cx + x + w / 2.0;
        sl.draw(s, g, pal, mid, w, z);
        if matches!(sl, Slot::Door(_)) {
            door_x = Some(mid);
        }
        x += w + gap * k;
    }
    door_x
}

fn win(s: &mut Scene, g: &M4, x: f64, y: f64, z: f64, w: f64, h: f64, tc: &str) {
    layer(s, g, w + 0.16, h + 0.16, x, y, z, 0.08, tc);
    layer(s, g, w, h, x, y, z, 0.14, "#9fc4d8");
    layer(s, g, 0.05, h - 0.02, x, y, z, 0.20, tc);
    layer(s, g, w - 0.02, 0.05, x, y, z, 0.20, tc);
}

fn flue(s: &mut Scene, g: &M4, x: f64, y: f64, z: f64, c: &str) {
    cy(s, g, 0.2, 1.3, x, y + 0.65, z, c, 8);
    cy(s, g, 0.28, 0.12, x, y + 1.35, z, c, 8);
}

fn stack(s: &mut Scene, g: &M4, x: f64, y: f64, z: f64, c: &str) {
    bx(s, g, 0.7, 1.8, 0.7, x, y + 0.9, z, c);
    bx(s, g, 0.85, 0.12, 0.85, x, y + 1.85, z, &shade(c, 0.7));
    for sd in [-1.0, 1.0] {
        cy(s, g, 0.1, 0.35, x + sd * 0.18, y + 2.1, z, "#8a4a2c", 6);
    }
}

fn lean_to(s: &mut Scene, g: &M4, side: f64, half: f64, bd: f64, lw: f64, low_y: f64, high_y: f64, c: &str, wall_c: &str, walls: bool) -> Vec<Solid> {
    let mut solids = vec![Solid { bottom: low_y, ..Solid::standing(side * (half + lw / 2.0), 0.0, lw, bd, high_y) }];
    bxr(s, g, lw.hypot(high_y - low_y) + 0.4, 0.1, bd + 0.4, side * (half + lw / 2.0), (low_y + high_y) / 2.0, 0.0, c, [0.0, 0.0, -side * (high_y - low_y).atan2(lw)]);
    for sz in [-1.0, 1.0] {
        cy(s, g, 0.06, low_y, side * (half + lw - 0.1), low_y / 2.0, sz * (bd / 2.0 - 0.1), "#555", 6);
        solids.push(Solid::standing(side * (half + lw - 0.1), sz * (bd / 2.0 - 0.1), 0.12, 0.12, low_y));
    }
    if walls {
        solids.push(Solid::standing(side * (half + lw), 0.0, WALL_M, bd, low_y));
        bx(s, g, 0.1, low_y, bd, side * (half + lw), low_y / 2.0, 0.0, wall_c);
    }
    solids
}

struct A {
    bw: f64,
    bd: f64,
    wh: f64,
    ext_l: f64,
    ext_r: f64,
    fz: f64,
    fy: f64,
    py: f64,
    pz: Option<f64>,
    sw: f64,
    wall_c: String,
    signs: &'static [&'static str],
    desc: String,
    no_posts: bool,
    body_x: Option<[f64; 2]>,
    lean: Vec<Solid>,
    bunting_at: Option<[f64; 2]>,
}

fn sign_of(r: &mut Rng) -> f64 {
    if r.next() < 0.5 { -1.0 } else { 1.0 }
}

fn fixed1(v: f64) -> String {
    format!("{:.1}", js_round(v * 10.0) / 10.0)
}

fn arch_fn(style: &str, s: &mut Scene, g: &M4, r: &mut Rng, pal: Pal, sz: f64, clear: f64) -> A {
    let (n, per_row, row_l) = (3.0f64, 3.0f64, 4.8f64);
    match style {
        "tin" => {
            let bw = (9.5f64).max(5.0 + (3.0f64).min(n.max(1.0)) * 2.4 + r.next() * 2.0) * sz;
            let bd = (6.0 + r.next() * 3.0) * sz;
            let wh = (3.2 + r.next() * 0.8) * sz;
            let kind = *pick(r, &["gable", "gable", "mono", "curved", "flat"]);
            let dir = -sign_of(r);
            let rh = if kind == "flat" { 0.2 } else { (if kind == "mono" { 1.0 } else { 1.4 }) * sz };
            bx(s, g, bw, wh, bd, 0.0, wh / 2.0, 0.0, pal.wall);
            ribs(s, g, bw, wh, bd / 2.0 + 0.01, &shade(pal.wall, 0.82), 0.55);
            roof(s, g, kind, bw, bd, rh, wh, pal.roof, pal.wall, dir);
            let mut slots = Vec::new();
            let rh2 = (2.8 * sz).min(wh - 1.0);
            let mut i = 1 + (r.next() * (3.0f64).min(n.max(1.0))).floor() as i32;
            while i > 0 {
                slots.push(Slot::Roller(3.2 * sz, rh2));
                i -= 1;
            }
            slots.push(Slot::Door("#5a3a22"));
            let mut i = (r.next() * 3.0).floor() as i32;
            while i > 0 {
                slots.push(Slot::Win(1.3, WIN_Y));
                i -= 1;
            }
            shuf(r, &mut slots);
            front(s, g, pal, bw, &slots, bd / 2.0, 0.0);
            let fx = sign_of(r) * (bw / 2.0 - 1.2);
            flue(s, g, fx, wh + roof_h(kind, bw, rh, fx, dir), -bd / 4.0, "#555");
            let (mut ext_l, mut ext_r, mut lean, mut open) = (bw / 2.0, bw / 2.0, "", Vec::new());
            if r.next() < 0.5 {
                let sd = sign_of(r);
                let lw = 2.6 * sz;
                let walls = r.next() < 0.5;
                open = lean_to(s, g, sd, bw / 2.0, bd, lw, 2.3 * sz, wh - 0.3, pal.roof, pal.wall, walls);
                if sd < 0.0 { ext_l += lw } else { ext_r += lw }
                lean = " + lean-to";
            }
            A { bw, bd, wh, ext_l, ext_r, fz: bd / 2.0, fy: wh + 0.9, py: if kind == "gable" { wh + 0.25 * sz } else { wh - 0.5 }, pz: None, sw: (bw * 0.55).min(5.6), wall_c: pal.wall.into(), signs: &["fascia", "fascia", "pole", "painted"], desc: format!("{kind} roof, {}m roller doors{lean}", fixed1(rh2)), no_posts: false, body_x: None, lean: open, bunting_at: None }
        }
        "barn" => {
            let bw = (9.5 + r.next() * 3.0) * sz;
            let bd = (7.0 + r.next() * 2.0) * sz;
            let wh = 3.3 * sz;
            let stone = *pick(r, &["#8a8478", "#9c9078", "#7a7a74", "#a39a84"]);
            let slate = *pick(r, &["#454c54", "#5a5048", "#3e444a"]);
            let kind = if r.next() < 0.8 { "gable" } else { "mono" };
            let dir = -sign_of(r);
            let rh = (if kind == "gable" { 2.0 } else { 1.2 }) * sz;
            bx(s, g, bw, wh, bd, 0.0, wh / 2.0, 0.0, stone);
            for _ in 0..26 {
                let w = 0.4 + r.next() * 0.5;
                let h = 0.22 + r.next() * 0.15;
                let x = (r.next() - 0.5) * (bw - 0.6);
                let y = 0.2 + r.next() * (wh - 0.4);
                let k = 0.75 + r.next() * 0.5;
                bx(s, g, w, h, 0.05, x, y, bd / 2.0 + 0.01, &shade(stone, k));
            }
            roof(s, g, kind, bw, bd, rh, wh, slate, stone, dir);
            let door_c = pick(r, &["#6a4a2c", "#3a4a5a", "#7a3a2a"]).to_string();
            let mut slots = vec![Slot::Barn(3.4 * sz, wh - 0.8, door_c), Slot::Door("#5a3a22"), Slot::Win(0.9, WIN_Y)];
            if r.next() < 0.6 {
                slots.push(Slot::Win(0.9, WIN_Y));
            }
            shuf(r, &mut slots);
            front(s, g, pal, bw, &slots, bd / 2.0, 0.0);
            let sx = sign_of(r) * (bw / 2.0 - 1.0);
            stack(s, g, sx, wh + roof_h(kind, bw, rh, sx, dir) - 0.2, -bd / 4.0, stone);
            let (mut ext_l, mut ext_r, mut lean, mut open) = (bw / 2.0, bw / 2.0, "", Vec::new());
            if r.next() < 0.55 {
                let sd = sign_of(r);
                let lw = 3.0 * sz;
                open = lean_to(s, g, sd, bw / 2.0, bd, lw, 2.3 * sz, wh - 0.4, slate, stone, true);
                if sd < 0.0 { ext_l += lw } else { ext_r += lw }
                lean = " + stone lean-to";
            }
            A { bw, bd, wh, ext_l, ext_r, fz: bd / 2.0, fy: wh + 0.9, py: if kind == "gable" { wh + 0.55 } else { wh - 0.4 }, pz: None, sw: (bw * 0.5).min(5.0), wall_c: stone.into(), signs: &["painted", "painted", "fascia", "pole"], desc: format!("{kind} slate roof, stone chimney{lean}"), no_posts: false, body_x: None, lean: open, bunting_at: None }
        }
        "nissen" => {
            let bw = (8.0 + r.next() * 2.0) * sz;
            let bd = (8.0 + r.next() * 3.0) * sz;
            let h = bw * 0.42;
            let rc = *pick(r, &["#7a8080", "#5a6648", "#8a5a3a", "#6a6e72"]);
            let end_c = *pick(r, &["#8a4a3a", "#bdb8a8", "#6a4a2c", "#8a8f90"]);
            poly(s, g, &arch(bw, h, 14), bd, rc, 0.0, 0.0, 0.0);
            poly(s, g, &arch(bw, h, 14), 0.1, end_c, 0.0, 0.0, bd / 2.0 + 0.04);
            let rib = shade(rc, 0.8);
            let mut z = -bd / 2.0 + 0.5;
            while z < bd / 2.0 - 0.2 {
                poly(s, g, &arch(bw + 0.14, h + 0.07, 14), 0.1, &rib, 0.0, 0.0, z);
                z += 1.0;
            }
            let mut slots = vec![Slot::Roller(3.4 * sz, 2.4 * sz), Slot::Door("#5a3a22")];
            if r.next() < 0.6 {
                slots.push(Slot::Win(1.3, WIN_Y.min(1.7 * sz)));
            }
            shuf(r, &mut slots);
            front(s, g, pal, bw * 0.75, &slots, bd / 2.0 + 0.06, 0.0);
            let fx = sign_of(r) * 1.5;
            flue(s, g, fx, h * 0.9, -bd / 4.0, "#444");
            A { bw, bd, wh: h, ext_l: bw / 2.0, ext_r: bw / 2.0, fz: bd / 2.0, fy: h, py: (h - 0.7 * sz).min(2.4 * sz + 0.6), pz: Some(bd / 2.0 + 0.12), sw: 3.6 * sz, wall_c: end_c.into(), signs: &["painted", "painted", "pole"], desc: format!("curved corrugated vault, {} end wall", if end_c == "#8a4a3a" { "brick" } else { "plain" }), no_posts: false, body_x: None, lean: Vec::new(), bunting_at: Some([0.7 * bw / 2.0, 0.7 * h]) }
        }
        "showroom" => {
            let bw = (14.0f64).min(9.0 + n * 0.8 + r.next() * 2.0) * sz;
            let bd = 6.0 * sz;
            let wh = 3.4 * sz;
            let wall_c = *pick(r, &["#d8d4c6", "#c9ccce", "#8a8f94", "#e8e4d8"]);
            bx(s, g, bw, wh, bd, 0.0, wh / 2.0, 0.0, wall_c);
            let gw = bw - 2.6;
            let gx = sign_of(r) * 0.4;
            let cnt = js_round(gw / 1.6).max(1.0) as usize;
            bx(s, g, gw, 2.7 * sz, 0.1, gx, 1.5 * sz, bd / 2.0 + 0.05, "#9fc4d8");
            for i in 0..=cnt {
                bx(s, g, 0.07, 2.8 * sz, 0.17, gx - gw / 2.0 + i as f64 * gw / cnt as f64, 1.45 * sz, bd / 2.0 + 0.075, "#333");
            }
            bx(s, g, gw, 0.07, 0.17, gx, 2.85 * sz, bd / 2.0 + 0.075, "#333");
            bx(s, g, gw, 0.2, 0.17, gx, 0.1, bd / 2.0 + 0.075, "#333");
            let dx = gx + (if gx < 0.0 { 1.0 } else { -1.0 }) * (gw / 2.0 - 1.1);
            bx(s, g, 1.3, 2.3, 0.17, dx, 1.15, bd / 2.0 + 0.075, "#222");
            bx(s, g, 1.1, 2.1, 0.22, dx, 1.1, bd / 2.0 + 0.11, "#9fc4d8");
            bx(s, g, 2.2, 0.9, 0.7, gx, 0.45, bd / 2.0 - 1.0, "#6a4a2c");
            roof(s, g, "flat", bw, bd, 0.2, wh, &shade(wall_c, 0.6), wall_c, 1.0);
            bx(s, g, bw + 0.4, 0.18, 1.6, 0.0, wh - 0.25, bd / 2.0 + 0.8, pal.accent);
            bx(s, g, 1.2, 0.6, 0.9, -gx * 4.0, wh + 0.5, -bd / 4.0, "#9a9ea0");
            let (mut ext_l, mut ext_r) = (bw / 2.0, bw / 2.0);
            let sd = sign_of(r);
            let aw = 4.2 * sz;
            let ad = bd * 0.85;
            let az = -bd / 2.0 + ad;
            bx(s, g, aw, 2.9 * sz, ad, sd * (bw / 2.0 + aw / 2.0), 1.45 * sz, az - ad / 2.0, &shade(wall_c, 0.9));
            bx(s, g, aw + 0.2, 0.15, ad + 0.2, sd * (bw / 2.0 + aw / 2.0), 2.95 * sz, az - ad / 2.0, pal.roof);
            front(s, g, pal, aw, &[Slot::Roller(aw - 1.2, 2.4 * sz)], az, sd * (bw / 2.0 + aw / 2.0));
            if sd < 0.0 { ext_l += aw } else { ext_r += aw }
            let sw = (bw * 0.5).min(5.5);
            A { bw, bd, wh, ext_l, ext_r, fz: bd / 2.0 - 0.1, fy: wh + 0.44 + sw / 8.0, py: 0.0, pz: None, sw, wall_c: wall_c.into(), signs: &["fascia", "fascia", "pole"], desc: "flat roof with parapet, glass front, side service bay".into(), no_posts: true, body_x: None, lean: Vec::new(), bunting_at: None }
        }
        "cabin" => {
            let cw = (5.4 + r.next() * 1.6) * sz;
            let bd = 3.2 * sz;
            let ch = 2.7 * sz;
            let cc = *pick(r, &["#5a6b5a", "#8a9a9e", "#c8c4b4", "#3a5a78"]);
            let w = (cw + 3.0).max(per_row * 3.1 + 1.4);
            let cd = clear + row_l + 0.8;
            let cx = -w / 2.0 + cw / 2.0 + 0.2;
            let cg = group(g, cx, 0.0, 0.0, 0.0);
            bx(s, &cg, cw, ch, bd, 0.0, ch / 2.0, 0.0, cc);
            ribs(s, &cg, cw, ch, bd / 2.0 + 0.01, &shade(cc, 0.85), 1.2);
            roof(s, &cg, "mono", cw, bd, 0.25, ch, &shade(cc, 0.8), cc, 1.0);
            let mut slots = vec![Slot::Door("#3a3a3a"), Slot::Win(1.8, WIN_Y), Slot::Win(1.2, WIN_Y)];
            shuf(r, &mut slots);
            if let Some(door_x) = front(s, &cg, pal, cw, &slots, bd / 2.0, 0.0) {
                bx(s, &cg, 1.4, 0.3, 0.9, door_x, 0.15, bd / 2.0 + 0.5, "#777");
            }
            flue(s, &cg, cw / 2.0 - 0.8, ch + 0.2, -bd / 4.0, "#444");
            let top = 3.6;
            let za = bd / 2.0 + clear - 0.6;
            let zb = bd / 2.0 + cd;
            let m = (2.0f64).max(js_round(w / 3.5) + 1.0) as usize;
            bx(s, g, w + 0.6, 0.14, zb - za + 0.4, 0.0, top, (za + zb) / 2.0, &shade(pal.roof, 0.85));
            for z in [za, zb - 0.1] {
                for i in 0..m {
                    cy(s, g, 0.08, top, -w / 2.0 + 0.2 + i as f64 * (w - 0.4) / (m as f64 - 1.0), top / 2.0, z, "#555", 8);
                }
            }
            for i in 0..=3 {
                bx(s, g, w + 0.4, 0.2, 0.1, 0.0, top - 0.17, za + (zb - za) * i as f64 / 3.0, "#444");
            }
            bx(s, g, w + 0.6, 0.4, 0.15, 0.0, top - 0.1, bd / 2.0 + cd + 0.1, pal.accent);
            let sw = (w * 0.6).min(5.2);
            A { bw: w, bd, wh: ch, ext_l: w / 2.0, ext_r: w / 2.0, fz: bd / 2.0 + cd, fy: top + 0.1 + sw / 8.0, py: 0.0, pz: None, sw, wall_c: String::new(), signs: &["fascia", "fascia", "pole"], desc: "cabin office, open steel canopy over the bays".into(), no_posts: true, body_x: Some([cx - cw / 2.0, cx + cw / 2.0]), lean: Vec::new(), bunting_at: None }
        }
        _ => {
            let bw = (8.5 + r.next() * 3.0) * sz;
            let bd = (6.5 + r.next() * 2.0) * sz;
            let wh = 3.2 * sz;
            let tc = *pick(r, &["#6a4a2c", "#2a2a2a", "#7a2a22", "#5a6a58", "#8a7a58"]);
            let rc = *pick(r, &["#6d6f70", "#4a3a30", "#3a3a3a"]);
            let kind = if r.next() < 0.7 { "gable" } else { "mono" };
            let dir = -sign_of(r);
            let rh = (if kind == "gable" { 1.5 } else { 1.0 }) * sz;
            bx(s, g, bw, wh, bd, 0.0, wh / 2.0, 0.0, tc);
            ribs(s, g, bw, wh, bd / 2.0 + 0.01, &shade(tc, 0.75), 0.3);
            roof(s, g, kind, bw, bd, rh, wh, rc, tc, dir);
            let mut slots = vec![Slot::Barn(3.0 * sz, wh - 0.8, shade(tc, 1.2)), Slot::Win(1.3, WIN_Y)];
            if r.next() < 0.5 {
                slots.push(Slot::Door("#5a3a22"));
            }
            if r.next() < 0.5 {
                slots.push(Slot::Win(1.3, WIN_Y));
            }
            shuf(r, &mut slots);
            front(s, g, pal, bw, &slots, bd / 2.0, 0.0);
            let sd = sign_of(r);
            let lw = 3.0 * sz;
            let mut open = lean_to(s, g, sd, bw / 2.0, bd, lw, 2.2 * sz, wh - 0.3, rc, tc, false);
            for i in 0..3 {
                bx(s, g, 0.9, 0.5, 0.5, sd * (bw / 2.0 + lw / 2.0 + (i as f64 - 1.0) * 0.9), 0.25 + if i == 1 { 0.5 } else { 0.0 }, -bd / 2.0 + 0.5, "#8a6a3a");
            }
            open.push(Solid::standing(sd * (bw / 2.0 + lw / 2.0), 0.5 - bd / 2.0, 2.7, 0.5, 0.5));
            cy(s, g, 0.1, wh + 0.8, -sd * (bw / 2.0 + 0.1), (wh + 0.8) / 2.0, -bd / 4.0, "#444", 6);
            cy(s, g, 0.16, 0.1, -sd * (bw / 2.0 + 0.1), wh + 0.85, -bd / 4.0, "#333", 8);
            A { bw, bd, wh, ext_l: bw / 2.0 + if sd < 0.0 { lw } else { 0.0 }, ext_r: bw / 2.0 + if sd > 0.0 { lw } else { 0.0 }, fz: bd / 2.0, fy: wh + 0.9, py: if kind == "gable" { wh + 0.45 * sz } else { wh - 0.4 }, pz: None, sw: (bw * 0.5).min(5.0), wall_c: tc.into(), signs: &["fascia", "painted", "painted", "pole"], desc: format!("{kind} roof, battened timber, open lean-to"), no_posts: false, body_x: None, lean: open, bunting_at: None }
        }
    }
}

fn clear_of(style: &str) -> f64 {
    if style == "cabin" { 2.4 } else { 3.0 }
}

fn part(s: &mut Scene, g: &M4, id: &str) {
    let pallet = |s: &mut Scene| bx(s, g, 1.1, 0.14, 1.1, 0.0, 0.07, 0.0, "#9a7a4a");
    match id {
        "turbo" => {
            pallet(s);
            let t = mul(g, &compose([0.0, 0.45, 0.0], [0.0; 3], 1.0));
            cyr(s, &t, 0.3, 0.3, 0.0, 0.0, 0.0, "#8a8f90", 10, [0.0, 0.0, PI / 2.0]);
            cy(s, &t, 0.22, 0.4, 0.3, 0.0, 0.0, "#c8402a", 10);
            cy(s, &t, 0.14, 0.4, 0.0, 0.3, 0.0, "#555", 8);
        }
        "lightweight" => {
            for i in 0..4 {
                bx(s, g, 0.9, 0.04, 0.9, 0.0, 0.05 + i as f64 * 0.07, 0.0, if i % 2 == 1 { "#b8bcc0" } else { "#7a7e82" });
            }
            bx(s, g, 0.1, 0.5, 0.1, 0.3, 0.3, 0.3, "#e0b030");
        }
        "radiator" => {
            pallet(s);
            bx(s, g, 0.9, 0.7, 0.12, 0.0, 0.5, 0.0, "#5a5f64");
            bx(s, g, 0.8, 0.6, 0.14, 0.0, 0.5, 0.0, "#2a2d30");
        }
        "rollcage" => {
            for sx in [-0.5, 0.5] {
                cy(s, g, 0.04, 1.3, sx, 0.65, -0.5, "#d9d9d9", 8);
                cy(s, g, 0.04, 1.3, sx, 0.65, 0.5, "#d9d9d9", 8);
                cyr(s, g, 0.04, 1.0, sx, 1.3, 0.0, "#d9d9d9", 6, [PI / 2.0, 0.0, 0.0]);
            }
            cyr(s, g, 0.04, 1.0, 0.0, 1.3, -0.5, "#d9d9d9", 6, [0.0, 0.0, PI / 2.0]);
            cyr(s, g, 0.04, 1.0, 0.0, 1.3, 0.5, "#d9d9d9", 6, [0.0, 0.0, PI / 2.0]);
        }
        "gearbox" => {
            pallet(s);
            bx(s, g, 0.5, 0.4, 0.9, 0.0, 0.35, 0.0, "#6a6e72");
            cyr(s, g, 0.22, 0.5, 0.0, 0.35, 0.6, "#4a4d50", 8, [PI / 2.0, 0.0, 0.0]);
        }
        _ => {}
    }
}

fn display(s: &mut Scene, g: &M4, id: &str, x: f64, z: f64, ry: f64) {
    let d = group(g, x, 0.0, z, ry);
    let tall = id == "rollcage";
    let top = if tall { 0.04 } else { 0.8 };
    if !tall {
        bx(s, &d, 1.3, 0.08, 0.9, 0.0, 0.76, 0.0, "#7a5a38");
        for sx in [-0.55, 0.55] {
            for sz in [-0.35, 0.35] {
                bx(s, &d, 0.07, 0.74, 0.07, sx, 0.37, sz, "#4a3a28");
            }
        }
    }
    let p = mul(&d, &compose([0.0, top, 0.0], [0.0; 3], if tall { 1.0 } else { 0.85 }));
    part(s, &p, id);
}

fn farm_gate(s: &mut Scene, g: &M4, x: f64, z: f64, len: f64, dir: f64, open: f64) -> Solid {
    let h = group(g, x, 0.0, z, -dir * open);
    let c = "#b4b8bc";
    for i in 0..5 {
        bx(s, &h, len, 0.05, 0.05, dir * len / 2.0, 0.25 + i as f64 * 0.25, 0.0, c);
    }
    for t in [0.05, len - 0.05] {
        bx(s, &h, 0.07, 1.25, 0.07, dir * t, 0.66, 0.0, c);
    }
    let dl = len.hypot(1.0);
    bxr(s, &h, dl, 0.05, 0.05, dir * len / 2.0, 0.75, 0.0, c, [0.0, 0.0, dir * (1.0f64).atan2(len)]);
    let yaw = -dir * open;
    let half = dir * len / 2.0;
    Solid { yaw, ..Solid::standing(x + yaw.cos() * half, z - yaw.sin() * half, len, WALL_M, 1.3) }
}

fn bunting(s: &mut Scene, g: &M4, a: [f64; 3], b: [f64; 3], cols: &[&str], sag: f64) {
    let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
    let l = (dx * dx + dz * dz + (b[1] - a[1]).powi(2)).sqrt();
    let n = (4.0f64).max(js_round(l / 0.45)) as usize;
    let yaw = dx.atan2(dz) + PI / 2.0;
    let mut prev: Option<[f64; 3]> = None;
    for i in 0..=n {
        let t = i as f64 / n as f64;
        let pt = [a[0] + dx * t, a[1] + (b[1] - a[1]) * t - (t * PI).sin() * sag, a[2] + dz * t];
        if let Some(pr) = prev {
            let d = [pt[0] - pr[0], pt[1] - pr[1], pt[2] - pr[2]];
            let mid = [(pr[0] + pt[0]) / 2.0, (pr[1] + pt[1]) / 2.0, (pr[2] + pt[2]) / 2.0];
            let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let look = [pt[0] - mid[0], pt[1] - mid[1], pt[2] - mid[2]];
            s.emit(&box_geo(0.015, 0.015, dist), &mul(g, &compose_look(mid, look)), &["#222"], None);
        }
        if i > 0 && i < n {
            let mut o = Outline::default();
            o.line_to(-0.13, 0.0);
            o.line_to(0.13, 0.0);
            o.line_to(0.0, -0.28);
            o.close();
            s.emit(&shape_geo(o), &mul(g, &compose(pt, [0.0, yaw, 0.0], 1.0)), &[cols[i % cols.len()]], None);
        }
        prev = Some(pt);
    }
}

fn stain(s: &mut Scene, g: &M4, x: f64, z: f64, r: f64) {
    s.emit(&circle_geo(r, 10), &mul(g, &compose([x, 0.065, z], [-PI / 2.0, 0.0, 0.0], 1.0)), &["#3a3a3a"], None);
}

fn pumps(s: &mut Scene, g: &M4, x: f64, z: f64, pal: Pal) {
    bx(s, g, 2.6, 0.15, 1.0, x, 0.08, z, "#9a968c");
    for sx in [-0.65, 0.65] {
        bx(s, g, 0.55, 1.5, 0.4, x + sx, 0.9, z, pal.accent);
        bx(s, g, 0.45, 0.35, 0.42, x + sx, 1.35, z, "#eee");
        cyr(s, g, 0.2, 0.08, x + sx, 1.85, z, "#f2ead6", 10, [PI / 2.0, 0.0, 0.0]);
    }
}

fn floodlight(s: &mut Scene, g: &M4, x: f64, z: f64) {
    cy(s, g, 0.08, 6.0, x, 3.0, z, "#666", 6);
    bxr(s, g, 0.6, 0.3, 0.35, x, 6.0, z - 0.2, "#333", [0.5, 0.0, 0.0]);
}

fn tyre_stack(s: &mut Scene, g: &M4, x: f64, z: f64, n: usize) {
    for i in 0..n {
        s.emit(&torus_geo(0.28, 0.13, 5, 9, PI * 2.0), &mul(g, &compose([x, 0.14 + i as f64 * 0.26, z], [PI / 2.0, 0.0, 0.0], 1.0)), &["#1c1c1c"], None);
    }
}

fn ink_on(paint: &str) -> &'static str {
    if lum(paint) > 0.5 { "#222222" } else { "#f2ead6" }
}

fn board(s: &mut Scene, g: &M4, w: f64, x: f64, y: f64, z: f64, pal: Pal, text: &str) {
    let m = mul(g, &compose([x, y, z], [0.0; 3], 1.0));
    s.emit(&box_geo(w, w / 4.0, 0.15), &m, &[pal.trim, pal.trim, pal.trim, pal.trim, pal.accent, pal.trim], None);
    let tm = mul(g, &compose([x, y, z + 0.08], [0.0; 3], 1.0));
    s.mark(&tm, text, ink_on(pal.accent), w * 0.9, w / 4.0 * 0.55);
}

const STONE_FENCE_M: [f64; 2] = [0.45, 0.9];

fn fence(s: &mut Scene, g: &M4, kind: &str, pal: Pal, x0: f64, z0: f64, x1: f64, z1: f64) -> Option<Solid> {
    if kind == "none" {
        return None;
    }
    let l = (x1 - x0).hypot(z1 - z0);
    let n = (1.0f64).max(js_round(l / 2.2)) as usize;
    let th = (x1 - x0).atan2(z1 - z0);
    let (mx, mz) = ((x0 + x1) / 2.0, (z0 + z1) / 2.0);
    let post = match kind {
        "wire" => Some((1.2, "#6a5a40")),
        "chain" => Some((2.0, "#777")),
        "tin" => Some((1.9, "#555")),
        "rail" => Some((1.1, "#7a5a38")),
        _ => None,
    };
    if let Some((ph, pc)) = post {
        for i in 0..=n {
            let f = i as f64 / n as f64;
            bx(s, g, 0.1, ph, 0.1, x0 + (x1 - x0) * f, ph / 2.0, z0 + (z1 - z0) * f, pc);
        }
    }
    let ry = [0.0, th, 0.0];
    match kind {
        "wire" => {
            for y in [0.5, 1.0] {
                bxr(s, g, 0.025, 0.025, l, mx, y, mz, "#999", ry);
            }
        }
        "chain" => {
            let panels = (l / 15.8).ceil().max(1.0);
            let (dx, dz, len) = (th.sin(), th.cos(), l / panels);
            for i in 0..panels as usize {
                let at = |along: f64| [x0 + dx * along, 1.0, z0 + dz * along];
                let from = i as f64 * len;
                s.emit(&box_geo(0.02, 1.8, len), &mul(g, &compose(at(from + len / 2.0), ry, 1.0)), &["#aab"], Some((at(from - 0.05), th)));
            }
            bxr(s, g, 0.05, 0.05, l, mx, 1.95, mz, "#777", ry);
        }
        "stone" => bxr(s, g, STONE_FENCE_M[0], STONE_FENCE_M[1], l, mx, STONE_FENCE_M[1] / 2.0, mz, "#8a8478", ry),
        "tin" => bxr(s, g, 0.05, 1.8, l, mx, 0.9, mz, &shade(pal.wall, 0.9), ry),
        _ => {
            for y in [0.45, 0.85] {
                bxr(s, g, 0.05, 0.12, l, mx, y, mz, "#7a5a38", ry);
            }
        }
    }
    let (thick, top) = post.map_or((STONE_FENCE_M[0], STONE_FENCE_M[1]), |(ph, _)| (WALL_M, ph));
    Some(Solid { yaw: th, ..Solid::standing(mx, mz, thick, l, top) })
}

fn r2(v: f64) -> f64 {
    js_round(v * 100.0) / 100.0
}

pub fn build(seed: u32, o: &Options) -> Shop {
    let mut r = Rng::new(seed);
    let mut s = Scene::default();
    let g = IDENTITY;
    let pal: Pal = &PALETTES.iter().find(|p| p.0 == o.pal).unwrap_or(&PALETTES[0]).1;
    let sz = o.size;
    let sign = if o.sign.is_empty() { default_sign(seed) } else { o.sign.clone() };
    let picked = pick(&mut r, &STYLES).0;
    let style = STYLES.iter().find(|st| st.0 == o.style).map_or(picked, |st| st.0);

    let clear = clear_of(style);
    let row_l = 4.8;
    let a = arch_fn(style, &mut s, &g, &mut r, pal, sz, clear);
    let z_front = a.bd / 2.0 + clear + row_l + 2.5;
    let pad_w = (2.0 * a.ext_l.max(a.ext_r) + 6.0).max(14.0);
    let z_back = -a.bd / 2.0 - 1.5;
    let surf = *pick(&mut r, &[pal.pad, pal.pad, "#4a4c4e", "#9a9384"]);
    if !o.no_pad {
        bx(&mut s, &g, pad_w, 0.06, z_front - z_back, 0.0, 0.03, (z_front + z_back) / 2.0, surf);
    }
    let mut i = 0.0;
    while i < 6.0 + r.next() * 6.0 {
        let x = (r.next() - 0.5) * (pad_w - 2.0);
        let z = z_back + 1.0 + r.next() * (z_front - z_back - 2.0);
        let rad = 0.2 + r.next() * 0.5;
        stain(&mut s, &g, x, z, rad);
        i += 1.0;
    }

    let sstyle = *pick(&mut r, a.signs);
    if sstyle == "fascia" {
        board(&mut s, &g, a.sw, 0.0, a.fy, a.fz + if a.no_posts { 0.1 } else { 0.35 }, pal, &sign);
        if !a.no_posts {
            for sx in [-1.0, 1.0] {
                cy(&mut s, &g, 0.06, 1.2, sx * a.sw * 0.4, a.fy - 0.7, a.fz + 0.3, "#333", 6);
                bx(&mut s, &g, 0.08, 0.08, 0.3, sx * a.sw * 0.4, a.fy - 1.2, a.fz + 0.15, "#333");
            }
        }
    } else if sstyle == "painted" {
        let m = mul(&g, &compose([0.0, a.py, a.pz.unwrap_or(a.bd / 2.0 + 0.08) + 0.003], [0.0; 3], 1.0));
        s.mark(&m, &sign, ink_on(&a.wall_c), a.sw * 0.9, a.sw / 5.0 * 0.6);
    } else {
        let sx = sign_of(&mut r) * (pad_w / 2.0 - 1.2);
        cy(&mut s, &g, 0.12, 6.0, sx, 3.0, z_front - 1.2, "#444", 8);
        board(&mut s, &g, 3.2, sx, 6.3, z_front - 1.1, pal, &sign);
    }

    let fk = *pick(&mut r, &["none", "wire", "chain", "stone", "tin", "rail"]);
    let (fx, fz, gap) = (pad_w / 2.0 - 0.3, z_front - 0.3, 5.5);
    let runs = [[-fx, fz, -gap / 2.0, fz], [gap / 2.0, fz, fx, fz], [-fx, z_back + 0.3, -fx, fz], [fx, z_back + 0.3, fx, fz]];
    let mut yard: Vec<Solid> = runs.iter().filter_map(|&[x0, z0, x1, z1]| fence(&mut s, &g, fk, pal, x0, z0, x1, z1)).collect();
    if fk != "none" {
        for sd in [-1.0, 1.0] {
            bx(&mut s, &g, 0.2, 1.6, 0.2, sd * gap / 2.0, 0.8, fz, if fk == "stone" { "#8a8478" } else { "#666" });
            let open = 1.75 + r.next() * 0.4;
            yard.push(Solid::standing(sd * gap / 2.0, fz, 0.2, 0.2, 1.6));
            yard.push(farm_gate(&mut s, &g, sd * gap / 2.0, fz, gap / 2.0 - 0.15, -sd, open));
        }
    }

    let pz = a.bd / 2.0 + (1.1f64).min(clear - 0.9);
    let pw = 1.6;
    let px0 = -(DISPLAY_PARTS.len() as f64 - 1.0) * pw / 2.0;
    for (i, p) in DISPLAY_PARTS.iter().enumerate() {
        let ry = (r.next() - 0.5) * 0.15;
        display(&mut s, &g, p, px0 + i as f64 * pw, pz, ry);
    }
    let n = 4 + (r.next() * 3.0).floor() as usize;
    tyre_stack(&mut s, &g, -a.ext_l - 1.2, a.bd / 2.0 - 0.6, n);
    tyre_stack(&mut s, &g, -a.ext_l - 1.2, a.bd / 2.0 - 1.5, 3);
    tyre_stack(&mut s, &g, a.ext_r + 1.2, a.bd / 2.0 - 0.5, 3);
    let dcols = [pal.accent, "#2f6aa8", "#555"];
    let mut i = 0usize;
    while (i as f64) < 2.0 + (r.next() * 3.0).floor() {
        let x = a.ext_r + 0.7 + r.next() * 0.7;
        cy(&mut s, &g, 0.3, 0.9, x, 0.45, -a.bd / 2.0 - 0.8 - i as f64 * 0.7 + if i > 2 { 1.0 } else { 0.0 }, dcols[i % 3], 9);
        i += 1;
    }
    if r.next() < 0.35 {
        let x = sign_of(&mut r) * (pad_w / 2.0 - 2.2);
        pumps(&mut s, &g, x, z_front - 2.2, pal);
    }
    if r.next() < 0.5 {
        let x = sign_of(&mut r) * (pad_w / 2.0 - 0.8);
        floodlight(&mut s, &g, x, (z_back + z_front) / 2.0);
    }
    if o.bunting {
        let (ph, z, x0, x1) = (4.2, z_front - 1.0, -pad_w / 2.0 + 0.6, pad_w / 2.0 - 0.6);
        let cols = [pal.accent, pal.trim, "#e0b030", "#2f6aa8"];
        for x in [x0, x1] {
            cy(&mut s, &g, 0.06, ph, x, ph / 2.0, z, "#ccc", 6);
            bx(&mut s, &g, 1.1, 0.65, 0.03, x + if x < 0.0 { 0.55 } else { -0.55 }, ph - 0.4, z, pal.accent);
        }
        let [ax, ay] = a.bunting_at.unwrap_or([a.bw / 2.0 - 0.3, (a.wh - 0.1).min(3.6)]);
        let ax = ax.min(x1);
        let az = (if a.no_posts { a.fz } else { a.bd / 2.0 }) + 0.05;
        bunting(&mut s, &g, [-ax, ay, az], [x0, ph - 0.05, z], &cols, 0.5);
        bunting(&mut s, &g, [ax, ay, az], [x1, ph - 0.05, z], &cols, 0.5);
        bunting(&mut s, &g, [x0, ph - 0.05, z], [x1, ph - 0.05, z], &cols, 0.7);
    }
    s.finish_texts();
    let body = a.body_x.unwrap_or([-a.ext_l, a.ext_r]);
    let walls = if a.lean.is_empty() { body } else { [-a.bw / 2.0, a.bw / 2.0] };
    let mut solids = vec![Solid::standing((walls[0] + walls[1]) / 2.0, 0.0, walls[1] - walls[0], a.bd, a.wh)];
    solids.extend(a.lean);
    if fk == "stone" {
        solids.append(&mut yard);
    }
    Shop {
        solids,
        fence: yard,
        mesh: s.mesh,
        texts: s.texts,
        bounds: [body[0], body[1], -a.bd / 2.0, a.bd / 2.0, a.wh].map(r2),
        sign,
        info: Info { style: style.into(), desc: a.desc, sign_style: sstyle.into(), fence: fk.into(), pad_w, z_back, z_front, ext_l: a.ext_l, ext_r: a.ext_r, bd: a.bd, wh: a.wh },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shops() -> impl Iterator<Item = Shop> {
        STYLES.iter().flat_map(|(style, _)| (0..12).map(move |seed| build(seed, &Options { style: (*style).into(), no_pad: true, ..Options::default() })))
    }

    fn solid_at(shop: &Shop, p: [f64; 3], slack: f64) -> bool {
        shop.solids.iter().chain(&shop.fence).any(|b| b.holds(p, slack))
    }

    #[test]
    fn a_yard_fence_is_solid_all_along_and_leaves_the_gateway_open() {
        let mut seen = std::collections::BTreeSet::new();
        for shop in shops() {
            let i = &shop.info;
            let (fx, fz) = (i.pad_w / 2.0 - 0.3, i.z_front - 0.3);
            let fenced = i.fence != "none";
            for k in 0..=40 {
                let t = k as f64 / 40.0;
                let along_front = 2.75 + (fx - 2.75) * t;
                let along_side = i.z_back + 0.3 + (fz - i.z_back - 0.3) * t;
                for p in [[-along_front, 0.5, fz], [along_front, 0.5, fz], [-fx, 0.5, along_side], [fx, 0.5, along_side]] {
                    assert_eq!(solid_at(&shop, p, 0.001), fenced, "{} fence at {p:?}", i.fence);
                }
            }
            for x in [-1.2, 0.0, 1.2] {
                for z in [fz - 2.0, fz, fz + 2.0] {
                    assert!(!solid_at(&shop, [x, 0.5, z], 0.0), "the gateway is blocked at {x}, {z}");
                }
            }
            assert_eq!(shop.fence.is_empty(), !fenced || i.fence == "stone", "a stone wall sounds like the building");
            seen.insert(i.fence.clone());
        }
        assert_eq!(seen.len(), 6, "{seen:?}");
    }

    #[test]
    fn an_open_gate_is_solid_where_it_is_drawn() {
        let mut s = Scene::default();
        for (x, dir, open) in [(-3.0, 1.0, 1.9), (3.0, -1.0, 2.1)] {
            let gate = farm_gate(&mut s, &IDENTITY, x, 5.0, 2.6, dir, open);
            let drawn = crate::points_between(&s.mesh, 0.0, 2.0);
            assert!(!drawn.is_empty() && drawn.iter().all(|&p| gate.holds(p, 0.05)));
            s = Scene::default();
        }
    }

    #[test]
    fn a_lean_to_can_be_driven_under_between_its_posts() {
        let mut open = 0;
        for shop in shops() {
            let i = &shop.info;
            for (side, ext) in [(-1.0, i.ext_l), (1.0, i.ext_r)] {
                if i.style != "timber" || ext < i.ext_l.max(i.ext_r) {
                    continue;
                }
                open += 1;
                for z in [i.bd / 2.0 + 0.5, i.bd / 2.0, 0.0] {
                    assert!(!solid_at(&shop, [side * (ext - 1.5), 1.0, z], 0.0), "under the roof at z {z}");
                }
                assert!(solid_at(&shop, [side * (ext - 0.1), 1.0, i.bd / 2.0 - 0.1], 0.0), "its corner post");
                assert!(solid_at(&shop, [side * (ext - 3.5), 1.0, 0.0], 0.0), "the shed beside it");
            }
        }
        assert!(open > 0);
    }
    use crate::prims::testing::contrast;

    #[test]
    fn a_long_chain_fence_is_never_squashed_or_mirrored() {
        use crate::buildings::{ATLAS_W, PPM};
        use crate::buildings::detail_uv;
        let mut s = Scene::default();
        fence(&mut s, &IDENTITY, "chain", &PALETTES[0].1, -20.0, -3.0, 20.0, 9.0);
        let white = detail_uv("white");
        let mut chain = 0;
        for (p, uv) in s.mesh.pos.chunks(9).zip(s.mesh.uv.chunks(6)) {
            if uv[..2] == white {
                continue;
            }
            chain += 1;
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                let du_m = (uv[j * 2] - uv[i * 2]).abs() * (ATLAS_W as f32 / PPM as f32);
                let run_m = (p[j * 3] - p[i * 3]).hypot(p[j * 3 + 2] - p[i * 3 + 2]);
                assert!((du_m - run_m).abs() < 0.05, "{run_m} m of fence shows {du_m} m of texture");
            }
        }
        assert!(chain > 0);
    }

    #[test]
    fn every_style_builds_a_closed_mesh_with_one_sign_label() {
        for (id, _) in STYLES {
            let shop = build(7, &Options { style: id.into(), ..Options::default() });
            assert_eq!(shop.info.style, id);
            assert!(shop.mesh.tris() > 100);
            assert_eq!(shop.mesh.pos.len(), shop.mesh.col.len());
            assert_eq!(shop.texts.len(), 1);
            assert_eq!(shop.texts[0].text, shop.sign);
        }
    }

    #[test]
    fn a_sign_board_stays_readable_in_every_style_and_palette() {
        for (style, _) in STYLES {
            for (name, pal) in &PALETTES {
                for seed in 0..32 {
                    let shop = build(seed, &Options { style: style.into(), pal: name.to_string(), ..Options::default() });
                    if shop.info.sign_style == "painted" {
                        continue;
                    }
                    let ink = &shop.texts[0].color;
                    assert!(contrast(ink, pal.accent) >= 3.0, "{style}, {name}, seed {seed}: {ink} on {}", pal.accent);
                }
            }
        }
    }

    #[test]
    fn bunting_is_tied_to_the_building_and_not_to_thin_air() {
        for (id, _) in STYLES {
            for seed in 0..12 {
                let shop = |bunting| build(seed, &Options { style: id.into(), bunting, ..Options::default() }).mesh.pos;
                let bare = shop(false);
                let dressed = shop(true);
                for side in [-1.0f32, 1.0] {
                    let end = dressed[bare.len()..].chunks(3).filter(|p| p[0] * side > 0.0).min_by(|a, b| a[2].total_cmp(&b[2])).unwrap();
                    let held = bare.chunks(9).any(|t| [-0.1, 0.0, 0.1].iter().any(|dx| z_at(t, end[0] + dx, end[1]).is_some_and(|z| (z - end[2]).abs() < 0.3)));
                    assert!(held, "{id} seed {seed}: a string ends at {end:?} with nothing behind it");
                }
            }
        }
    }

    #[test]
    fn a_painted_sign_fits_on_its_wall_with_nothing_over_it() {
        let mut bad = std::collections::BTreeMap::new();
        for (id, _) in STYLES {
            for size in [0.8, 1.0, 1.3, 1.6] {
                for seed in 0..60 {
                    let shop = build(seed, &Options { style: id.into(), size, bunting: false, ..Options::default() });
                    if shop.info.sign_style != "painted" {
                        continue;
                    }
                    let t = &shop.texts[0];
                    let [x, y, z] = t.p.map(|v| v as f32);
                    let (w, h) = (t.w as f32 / 2.0, t.h as f32 / 2.0);
                    for (cx, cy) in [(-w, -h), (0.0, -h), (w, -h), (-w, h), (0.0, h), (w, h)] {
                        let near: Vec<f32> = shop.mesh.pos.chunks(9).filter_map(|t| z_at(t, x + cx, y + cy)).map(|at| at - z).filter(|d| (-0.2..0.5).contains(d)).collect();
                        let front = near.iter().copied().fold(f32::MIN, f32::max);
                        if !(-0.2..0.06).contains(&front) {
                            bad.entry(format!("{id} x{size}, {}", shop.info.desc)).or_insert((seed, cx, cy, front));
                        }
                    }
                }
            }
        }
        let list: Vec<String> = bad.iter().map(|(shop, at)| format!("{shop}: {at:.2?}")).collect();
        assert!(list.is_empty(), "{}", list.join("\n"));
    }

    fn z_at(t: &[f32], x: f32, y: f32) -> Option<f32> {
        let edge = |i: usize, j: usize| (t[j * 3] - t[i * 3]) * (y - t[i * 3 + 1]) - (t[j * 3 + 1] - t[i * 3 + 1]) * (x - t[i * 3]);
        let w = [edge(1, 2), edge(2, 0), edge(0, 1)];
        let area: f32 = w.iter().sum();
        let inside = w.iter().all(|v| *v >= 0.0) || w.iter().all(|v| *v <= 0.0);
        (inside && area.abs() > 1e-6).then(|| (w[0] * t[2] + w[1] * t[5] + w[2] * t[8]) / area)
    }

    type Aabb = ([f32; 3], [f32; 3]);

    fn pieces(pos: &[f32]) -> Vec<Aabb> {
        let mut out: Vec<(std::collections::HashSet<[i32; 3]>, Aabb)> = Vec::new();
        for t in pos.chunks(9) {
            let mut keys: std::collections::HashSet<_> = t.chunks(3).map(|p| [0, 1, 2].map(|k| (p[k] * 1000.0).round() as i32)).collect();
            let mut lo = [0, 1, 2].map(|k| t[k].min(t[k + 3]).min(t[k + 6]));
            let mut hi = [0, 1, 2].map(|k| t[k].max(t[k + 3]).max(t[k + 6]));
            let mut i = 0;
            while i < out.len() {
                if out[i].0.is_disjoint(&keys) {
                    i += 1;
                    continue;
                }
                let (k, (l, h)) = out.swap_remove(i);
                keys.extend(k);
                lo = [0, 1, 2].map(|k| lo[k].min(l[k]));
                hi = [0, 1, 2].map(|k| hi[k].max(h[k]));
            }
            out.push((keys, (lo, hi)));
        }
        out.into_iter().map(|p| p.1).collect()
    }

    fn rests_on(a: &Aabb, b: &Aabb) -> bool {
        let shared = [0, 1, 2].map(|k| a.1[k].min(b.1[k]) - a.0[k].max(b.0[k]));
        shared.iter().all(|v| *v > -0.035) && shared.iter().filter(|v| **v > 0.01).count() >= 2
    }

    #[test]
    fn nothing_in_a_shop_hangs_in_thin_air() {
        let mut floating = std::collections::BTreeMap::new();
        for (id, _) in STYLES {
            for seed in 0..40 {
                let shop = build(seed, &Options { style: id.into(), bunting: false, ..Options::default() });
                let (mut held, mut loose): (Vec<Aabb>, Vec<Aabb>) = pieces(&shop.mesh.pos).into_iter().partition(|p| p.0[1] < 0.07);
                let mut next = 0;
                while next < held.len() {
                    let (more, rest) = loose.into_iter().partition(|p| rests_on(p, &held[next]));
                    held.extend::<Vec<Aabb>>(more);
                    loose = rest;
                    next += 1;
                }
                if !loose.is_empty() {
                    floating.entry(format!("{id}, {} sign, {}", shop.info.sign_style, shop.info.desc)).or_insert((seed, loose));
                }
            }
        }
        let list: Vec<String> = floating.iter().map(|(shop, at)| format!("{shop}: {at:.2?}")).collect();
        assert!(list.is_empty(), "{}", list.join("\n"));
    }

    #[test]
    fn a_cabin_doorstep_lies_in_front_of_the_door() {
        for seed in 0..32 {
            let shop = build(seed, &Options { style: "cabin".into(), ..Options::default() });
            let wall = shop.info.bd / 2.0;
            let middle = |y: f64, z: std::ops::Range<f64>| {
                let xs: Vec<f32> = shop.mesh.pos.chunks(3).filter(|p| (p[1] as f64 - y).abs() < 1e-3 && z.contains(&(p[2] as f64 - wall))).map(|p| p[0]).collect();
                assert!(!xs.is_empty(), "seed {seed}: nothing {y} m high");
                (xs.iter().copied().fold(f32::MAX, f32::min) + xs.iter().copied().fold(f32::MIN, f32::max)) / 2.0
            };
            let (door, step) = (middle(2.0, 0.0..0.1), middle(0.3, 0.94..0.96));
            assert!((door - step).abs() < 0.01, "seed {seed}: door at {door}, step at {step}");
        }
    }

    #[test]
    fn same_seed_same_model() {
        let o = Options::default();
        assert_eq!(build(21, &o).mesh.pos, build(21, &o).mesh.pos);
        assert_ne!(build(21, &o).mesh.pos, build(22, &o).mesh.pos);
    }

    #[test]
    fn a_blank_sign_gets_the_seeded_default() {
        assert_eq!(build(5, &Options::default()).sign, default_sign(5));
    }
}
