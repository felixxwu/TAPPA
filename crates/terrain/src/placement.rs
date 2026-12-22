//! Ground-cover placement and tuft meshes (`placements`, `build_tuft`, `build_far_bush`): where every tuft stands and what one looks like.

use crate::cover::{hash2, is_bush};
use gdcompat::{Color, Rng, Vec3};
use serde_json::Value;

const MAX_PER_LAYER: f64 = 15.0;
const DEG: f64 = std::f64::consts::PI / 180.0;
const TAU: f64 = std::f64::consts::TAU;
const PI: f64 = std::f64::consts::PI;

pub type Layers = Vec<(String, Vec<f32>)>;

#[derive(Debug, Default)]
pub struct Placed {
    pub near: Layers,
    pub far: Layers,
}

fn slot<'a>(lists: &'a mut Layers, key: &str) -> &'a mut Vec<f32> {
    let at = match lists.iter().position(|(k, _)| k == key) {
        Some(i) => i,
        None => {
            lists.push((key.to_string(), Vec::new()));
            lists.len() - 1
        }
    };
    &mut lists[at].1
}

const BUSH_SINK_LIMIT: f64 = 1.0 / 3.0;

pub fn sunk_height(height: &dyn Fn(f64, f64) -> f64, x: f64, z: f64, radius: f64, deepest: f64) -> f64 {
    let centre = height(x, z);
    let lowest = (0..8).map(|i| i as f64 * TAU / 8.0).map(|a| height(x + a.cos() * radius, z + a.sin() * radius)).fold(centre, f64::min);
    lowest.max(centre - deepest)
}

pub fn placements(
    cov: &[u8],
    grid: i64,
    kinds: &Value,
    centre: [f32; 2],
    reach: f64,
    height: &dyn Fn(f64, f64) -> f64,
    far_reach: f64,
    tile: Option<([f32; 2], [f32; 2])>,
) -> Placed {
    let ext = reach.max(far_reach);
    let half = grid as f64 / 2.0;
    let (cx, cz) = (centre[0] as f64, centre[1] as f64);
    let mut c0 = ((cx + half - ext).floor() as i64).max(0);
    let mut c1 = ((cx + half + ext).ceil() as i64).min(grid - 1);
    let mut r0 = ((cz + half - ext).floor() as i64).max(0);
    let mut r1 = ((cz + half + ext).ceil() as i64).min(grid - 1);
    let boxed = tile.filter(|(p, e)| e[0] > p[0] && e[1] > p[1]);
    if let Some((p, e)) = boxed {
        c0 = ((p[0] as f64 + half).floor() as i64).max(0);
        c1 = ((e[0] as f64 + half).ceil() as i64 - 1).min(grid - 1);
        r0 = ((p[1] as f64 + half).floor() as i64).max(0);
        r1 = ((e[1] as f64 + half).ceil() as i64 - 1).min(grid - 1);
    }
    let mut lists: Layers = Vec::new();
    let mut far_lists: Layers = Vec::new();
    for rr in r0..=r1 {
        for cc in c0..=c1 {
            let id = cov.get((rr * grid + cc) as usize).copied().unwrap_or(0) as i64;
            let Some(layers) = (id != 0).then(|| kinds.get(id.to_string())).flatten().and_then(|v| v.as_array()) else { continue };
            let (wx, wz) = (cc as f64 - half, rr as f64 - half);
            let cell_d = if boxed.is_some() {
                0.0
            } else {
                let (dx, dz) = ((wx + 0.5) as f32 - centre[0], (wz + 0.5) as f32 - centre[1]);
                (dx * dx + dz * dz).sqrt() as f64
            };
            if cell_d > ext {
                continue;
            }
            for (li, layer) in layers.iter().enumerate() {
                let salt = (id * 8 + li as i64 + 1) * 64;
                let n = MAX_PER_LAYER.min((layer[1].as_f64().unwrap_or(0.0) + hash2(cc, rr, salt + 63)).floor()) as i64;
                if n <= 0 {
                    continue;
                }
                let key = format!("{id}:{li}");
                let sink = is_bush(&layer[0]).then(|| (num(&layer[0], "bushRadius"), num(&layer[0], "bushHeight") * BUSH_SINK_LIMIT));
                let near = cell_d <= reach;
                let far = far_reach > 0.0 && cell_d <= far_reach && is_bush(&layer[0]);
                if !near && !far {
                    continue;
                }
                slot(&mut lists, &key);
                if far {
                    slot(&mut far_lists, &key);
                }
                for k in 0..n {
                    let x = wx + hash2(cc, rr, salt + k * 4);
                    let z = wz + hash2(cc, rr, salt + k * 4 + 1);
                    let yaw = hash2(cc, rr, salt + k * 4 + 2) * TAU;
                    let sc = 0.7 + 0.6 * hash2(cc, rr, salt + k * 4 + 3);
                    let (cy, sy) = (yaw.cos() * sc, yaw.sin() * sc);
                    let y = sink.map_or_else(|| height(x, z), |(r, deepest)| sunk_height(height, x, z, r * sc, deepest * sc));
                    let t = [cy, 0.0, sy, x, 0.0, sc, 0.0, y, -sy, 0.0, cy, z].map(|v| v as f32);
                    if near {
                        slot(&mut lists, &key).extend(t);
                    }
                    if far {
                        slot(&mut far_lists, &key).extend(t);
                    }
                }
            }
        }
    }
    lists.retain(|(_, b)| !b.is_empty());
    Placed { near: lists, far: far_lists }
}

#[derive(Debug, Default)]
pub struct Tuft {
    pub pos: Vec<[f32; 3]>,
    pub col: Vec<[f32; 4]>,
    pub nrm: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub idx: Vec<i32>,
    tips: Vec<Vec3>,
}

impl Tuft {
    fn vert(&mut self, p: Vec3, c: Color, n: Vec3, uv: [f32; 2]) -> i32 {
        self.uv.push(uv);
        self.pos.push([p.x, p.y, p.z]);
        let q = |v: f32| (v * 255.0).clamp(0.0, 255.0) as u8 as f32 / 255.0;
        self.col.push([q(c.r), q(c.g), q(c.b), q(c.a)]);
        self.nrm.push([n.x, n.y, n.z]);
        self.pos.len() as i32 - 1
    }
}

fn num(s: &Value, k: &str) -> f64 {
    s[k].as_f64().unwrap_or(0.0)
}

fn colour(s: &Value, k: &str, default: &str) -> Color {
    Color::html(s.get(k).and_then(|v| v.as_str()).unwrap_or(default))
}

fn lerp_colour(a: Color, b: Color, w: f64) -> Color {
    let w = w as f32;
    let f = |x: f32, y: f32| x + (y - x) * w;
    Color { r: f(a.r, b.r), g: f(a.g, b.g), b: f(a.b, b.b), a: f(a.a, b.a) }
}

fn scaled(c: Color, s: f64) -> Color {
    let s = s as f32;
    Color { r: c.r * s, g: c.g * s, b: c.b * s, a: c.a * s }
}

fn v3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x as f32, y as f32, z as f32)
}

pub fn build_tuft(seed: u64, s: &Value) -> Tuft {
    let mut rng = Rng::new(seed);
    let mut g = Tuft::default();
    if is_bush(s) && s["leafy"].as_bool() == Some(true) {
        add_leafy_bush(&mut g, &mut rng, s);
    } else if is_bush(s) {
        add_bush(&mut g, &mut rng, s);
    } else {
        add_blades(&mut g, &mut rng, s);
    }
    add_flowers(&mut g, &mut rng, s);
    g
}

pub fn build_far_bush(s: &Value) -> Tuft {
    let mut far = s.clone();
    far["coreSides"] = Value::from(6);
    far["coreRows"] = Value::from(2);
    far["flowers"] = Value::from(0);
    far["spikes"] = Value::from(0);
    build_tuft(1, &far)
}

fn rf(rng: &mut Rng) -> f64 {
    rng.randf() as f64
}

fn add_blades(g: &mut Tuft, rng: &mut Rng, s: &Value) {
    let base = colour(s, "base", "");
    let tip = colour(s, "tip", "");
    let n = num(s, "segments") as i64;
    for _ in 0..num(s, "blades") as i64 {
        let a = rf(rng) * TAU;
        let r = num(s, "radius") * rf(rng).sqrt();
        let yaw = a + (rf(rng) - 0.5) * 0.8;
        let dir = v3(yaw.cos(), 0.0, yaw.sin());
        let side = v3(-yaw.sin(), 0.0, yaw.cos());
        let h = num(s, "height") * (1.0 - num(s, "heightJitter") * rf(rng));
        let lean = (num(s, "lean") + (rf(rng) * 2.0 - 1.0) * num(s, "leanJitter")) * DEG;
        let shade = 1.0 + (rf(rng) * 2.0 - 1.0) * num(s, "colourVar");
        let mut p = v3(a.cos() * r, 0.0, a.sin() * r);
        let first = g.pos.len() as i32;
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let w = num(s, "width") * (1.0 - t) / 2.0;
            let mut c = scaled(lerp_colour(base, tip, t), shade);
            c.a = 1.0;
            if i < n {
                g.vert(p - side * w as f32, c, Vec3::UP, [0.0, 0.0]);
                g.vert(p + side * w as f32, c, Vec3::UP, [0.0, 0.0]);
                let mid = lean + num(s, "bend") * DEG * (i as f64 + 0.5) / n as f64;
                let (nf, hf) = (n as f32, h as f32);
                p = p + dir * mid.sin() as f32 * hf / nf + Vec3::UP * mid.cos() as f32 * hf / nf;
            } else {
                g.vert(p, c, Vec3::UP, [0.0, 0.0]);
                g.tips.push(p);
            }
        }
        for i in 0..n - 1 {
            let k = first + 2 * i as i32;
            g.idx.extend([k, k + 2, k + 1, k + 1, k + 2, k + 3]);
        }
        let q = first + 2 * (n as i32 - 1);
        g.idx.extend([q, first + 2 * n as i32, q + 1]);
    }
}

fn add_bush(g: &mut Tuft, rng: &mut Rng, s: &Value) {
    let base = colour(s, "base", "");
    let tip = colour(s, "tip", "");
    let (rad, hgt, fuzz) = (num(s, "bushRadius"), num(s, "bushHeight"), num(s, "fuzz"));
    let leaf = [(1.0 / num(s, "leafSize").max(0.01)) as f32, 0.0];
    let first = g.pos.len() as i32;
    let sides = s.get("coreSides").and_then(|v| v.as_f64()).unwrap_or(8.0) as i32;
    let rows = s.get("coreRows").and_then(|v| v.as_f64()).unwrap_or(4.0) as i32;
    let p1 = rf(rng) * TAU;
    let p2 = rf(rng) * TAU;
    for iy in 0..=rows {
        let th = iy as f64 / rows as f64 * PI / 2.0;
        for ix in 0..=sides {
            let ph = ix as f64 / sides as f64 * TAU;
            let d = v3(-ph.cos() * th.sin(), th.cos(), ph.sin() * th.sin());
            let lump = 1.0 + fuzz * 0.3 * ((3.0 * ph + p1).sin() * (3.0 * th).sin() + 0.5 * (5.0 * ph + p2).sin() * (5.0 * th).sin());
            let mut col = lerp_colour(base, tip, d.y as f64 * 0.8);
            col.a = 1.0;
            let pos = v3(d.x as f64 * rad * lump, d.y as f64 * hgt * lump, d.z as f64 * rad * lump);
            g.vert(pos, col, (d + Vec3::UP).normalized(), leaf);
            if iy == 0 || (iy < rows && ix < sides && rf(rng) < 0.3) {
                g.tips.push(pos);
            }
        }
    }
    for iy in 0..rows {
        for ix in 0..sides {
            let a = first + iy * (sides + 1) + ix + 1;
            let b = first + iy * (sides + 1) + ix;
            let c = first + (iy + 1) * (sides + 1) + ix;
            let d = first + (iy + 1) * (sides + 1) + ix + 1;
            g.idx.extend([a, b, d, b, c, d]);
        }
    }
}

fn add_leafy_bush(g: &mut Tuft, rng: &mut Rng, s: &Value) {
    let opt = |k: &str, d: f64| s.get(k).and_then(|v| v.as_f64()).unwrap_or(d);
    let base = colour(s, "base", "");
    let tip = colour(s, "tip", "");
    let (rad, hgt, fuzz, var) = (num(s, "bushRadius"), num(s, "bushHeight"), num(s, "fuzz"), num(s, "colourVar"));
    let (sides, rows, jag) = (opt("coreSides", 10.0) as i32, opt("coreRows", 4.0) as i32, opt("jag", 0.22));
    let leaf = [(-1.0 / num(s, "leafSize").max(0.01)) as f32, 0.0];
    let opaque = |c: Color| Color { a: 1.0, ..c };
    let dark = opaque(scaled(base, 0.75));
    let first = g.pos.len() as i32;
    let p1 = rf(rng) * TAU;
    let p2 = rf(rng) * TAU;
    for iy in 0..=rows {
        let th = iy as f64 / rows as f64 * PI / 2.0;
        for ix in 0..=sides {
            let ph = (ix as f64 + (iy % 2) as f64 * 0.5) / sides as f64 * TAU;
            let d = v3(-ph.cos() * th.sin(), th.cos(), ph.sin() * th.sin());
            let lump = 1.0 + fuzz * 0.3 * ((3.0 * ph + p1).sin() * (3.0 * th).sin() + 0.5 * (5.0 * ph + p2).sin() * (5.0 * th).sin());
            let peak = iy > 0 && iy < rows && (ix + iy) % 2 == 0;
            let out = lump * if peak { 1.0 + jag } else if iy == 0 { 1.0 } else { 1.0 - jag * 0.6 };
            let pos = v3(d.x as f64 * rad * out, d.y as f64 * hgt * out, d.z as f64 * rad * out);
            let shade = if peak { lerp_colour(base, tip, 0.4 + d.y as f64 * 0.6) } else { lerp_colour(dark, base, d.y as f64) };
            let col = opaque(scaled(shade, 1.0 + (rf(rng) * 2.0 - 1.0) * var));
            g.vert(pos, col, (d + Vec3::UP).normalized(), leaf);
            if iy == 0 || (iy < rows && ix < sides && rf(rng) < 0.3) {
                g.tips.push(pos);
            }
        }
    }
    for iy in 0..rows {
        for ix in 0..sides {
            let a = first + iy * (sides + 1) + ix + 1;
            let b = first + iy * (sides + 1) + ix;
            let c = first + (iy + 1) * (sides + 1) + ix;
            g.idx.extend([a, b, c + 1, b, c, c + 1]);
        }
    }
    for _ in 0..opt("spikes", 40.0) as i64 {
        let th = (0.15 + 0.8 * rf(rng).sqrt()) * PI / 2.0;
        let ph = rf(rng) * TAU;
        let d = v3(-ph.cos() * th.sin(), th.cos(), ph.sin() * th.sin());
        let root = v3(d.x as f64 * rad * 0.9, d.y as f64 * hgt * 0.9, d.z as f64 * rad * 0.9);
        let len = ((rad + hgt) * 0.5 * (0.2 + 0.2 * rf(rng))) as f32;
        let dir = (d + Vec3::UP * (0.6 + rf(rng)) as f32).normalized();
        let side = dir.cross(Vec3::UP);
        let side = if side.length_squared() < 1e-6 { Vec3::new(1.0, 0.0, 0.0) } else { side.normalized() };
        let side = side.rotated(dir, ((rf(rng) - 0.5) * 1.2) as f32) * (len * 0.35);
        let lerp = 0.6 + rf(rng) * 0.8;
        let c = opaque(scaled(lerp_colour(base, tip, lerp), 1.0 + (rf(rng) * 2.0 - 1.0) * var * 1.5));
        let n = (d + Vec3::UP).normalized();
        let ids = [g.vert(root - side, opaque(base), n, [0.0, 0.0]), g.vert(root + side, opaque(base), n, [0.0, 0.0]), g.vert(root + dir * len, c, n, [0.0, 0.0])];
        g.idx.extend(ids);
    }
}

fn add_flowers(g: &mut Tuft, rng: &mut Rng, s: &Value) {
    let c = colour(s, "flowerColour", "#f2d01c");
    let count = (s.get("flowers").and_then(|v| v.as_f64()).unwrap_or(0.0) + rf(rng)).floor() as i64;
    for _ in 0..count {
        if g.tips.is_empty() {
            break;
        }
        let p = g.tips[rng.randi() as usize % g.tips.len()];
        let a0 = rf(rng) * TAU;
        for j in 0..3 {
            let a = a0 + j as f64 * 2.0944;
            let at = Vec3::new((p.x as f64 + a.cos() * 0.02) as f32, (p.y as f64 + 0.01) as f32, (p.z as f64 + a.sin() * 0.02) as f32);
            let i = g.vert(at, c, Vec3::UP, [0.0, 0.0]);
            g.idx.push(i);
        }
    }
}

#[cfg(test)]
mod sink_tests {
    use super::{placements, sunk_height};

    #[test]
    fn a_bush_on_a_slope_sits_at_the_lowest_ground_under_its_rim() {
        let slope = |x: f64, _z: f64| x * 0.5;
        assert!((sunk_height(&slope, 10.0, 0.0, 1.0, 9.0) - 4.5).abs() < 1e-9);
        assert_eq!(sunk_height(&|_, _| 3.0, 0.0, 0.0, 1.0, 9.0), 3.0, "flat ground: no sinking");
    }

    #[test]
    fn a_bush_on_a_steep_bank_keeps_two_thirds_of_its_height_above_ground() {
        let kinds = serde_json::json!({"1": [[{"shape": "bush", "bushRadius": 0.8, "bushHeight": 0.6}, 1.0]]});
        let placed = placements(&[1u8; 64], 8, &kinds, [0.0, 0.0], 3.0, &|x, _| x * 2.0, 0.0, None);
        assert!(!placed.near[0].1.is_empty());
        for t in placed.near[0].1.chunks_exact(12) {
            let (x, y, scale) = (t[3], t[7], t[5]);
            assert!((x * 2.0 - y - 0.2 * scale).abs() < 1e-4, "{y} at {x}");
        }
    }

    #[test]
    fn every_bush_sinks_into_a_slope_and_grass_stands_on_it() {
        let kinds = serde_json::json!({"1": [[{"shape": "blades"}, 1.0], [{"shape": "bush", "bushRadius": 0.8, "bushHeight": 1.5}, 1.0], [{"shape": "bush", "leafy": true, "bushRadius": 0.8, "bushHeight": 1.5}, 1.0]]});
        let placed = placements(&[1u8; 64], 8, &kinds, [0.0, 0.0], 3.0, &|x, _| x * 0.5, 3.0, None);
        let checked = |layers: &super::Layers, key: &str, radius: f32| {
            let tufts = &layers.iter().find(|(k, _)| k == key).unwrap().1;
            assert!(!tufts.is_empty());
            for t in tufts.chunks_exact(12) {
                let (x, y, scale) = (t[3], t[7], t[5]);
                assert!((y - (x - radius * scale) * 0.5).abs() < 1e-4, "{key}: {y} at {x}");
            }
        };
        checked(&placed.near, "1:0", 0.0);
        for bush in ["1:1", "1:2"] {
            checked(&placed.near, bush, 0.8);
            checked(&placed.far, bush, 0.8);
        }
    }
}
