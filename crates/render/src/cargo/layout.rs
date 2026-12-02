//! The cargo lab's rules: boxes rest on the car body and straps drape over them. The game only draws the saved result.
//! Car-local metres: +X right, +Y up, -Z forward.

use super::{add_box, BOX_COLOR, STRAP_COLOR};
use crate::car::CarPart;
use glam::DVec3;
use serde_json::{json, Value};

const STRAP_LIFT: f64 = 0.005;
/// Pickups carry their load in the bed, everything else on the roof.
const BED_CARS: [&str; 2] = ["acty", "f150"];

pub type Triangle = [DVec3; 3];

pub fn triangles(part: &CarPart) -> impl Iterator<Item = Triangle> + '_ {
    part.indices.chunks_exact(3).map(|t| [t[0], t[1], t[2]].map(|i| glam::Vec3::from(part.vertices[i as usize].pos).as_dvec3()))
}

/// Millimetres, rounded as the saved file has them.
fn round(v: f64) -> f64 {
    (v * 1000.0 + 0.5).floor() / 1000.0
}

fn num(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or(0.0)
}

/// The highest surface under (x, z).
fn height_at(tris: &[Triangle], x: f64, z: f64) -> Option<f64> {
    tris.iter()
        .filter_map(|[a, b, c]| {
            let det = (b.z - c.z) * (a.x - c.x) + (c.x - b.x) * (a.z - c.z);
            if det.abs() < 1e-12 {
                return None;
            }
            let u = ((b.z - c.z) * (x - c.x) + (c.x - b.x) * (z - c.z)) / det;
            let v = ((c.z - a.z) * (x - c.x) + (a.x - c.x) * (z - c.z)) / det;
            let w = 1.0 - u - v;
            (u >= -1e-9 && v >= -1e-9 && w >= -1e-9).then(|| u * a.y + v * b.y + w * c.y)
        })
        .reduce(f64::max)
}

fn bounds(body: &[Triangle]) -> (DVec3, DVec3) {
    body.iter().flatten().fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
}

/// Nine points just inside a box's footprint.
fn footprint(b: &Value) -> impl Iterator<Item = (f64, f64)> + '_ {
    let (s, c) = num(b, "yaw").to_radians().sin_cos();
    [-1.0, 0.0, 1.0].into_iter().flat_map(move |u| {
        [-1.0, 0.0, 1.0].into_iter().map(move |v| {
            let (x, z) = (u * num(b, "w") / 2.0 * 0.98, v * num(b, "d") / 2.0 * 0.98);
            (num(b, "x") + x * c + z * s, num(b, "z") - x * s + z * c)
        })
    })
}

/// Rests every box on the body (or a box listed before it) and drapes every strap, filling in what the game draws:
/// each box's `y` and `color`, each strap's `points`, `side` and `color`.
pub fn settle(body: &[Triangle], layout: &mut Value) {
    let mut targets = body.to_vec();
    let top = bounds(body).1.y;
    for b in layout["boxes"].as_array_mut().into_iter().flatten() {
        let under = footprint(b).filter_map(|(x, z)| height_at(&targets, x, z)).reduce(f64::max);
        b["y"] = json!(round(under.unwrap_or(top) + num(b, "lift")));
        let shade = b["shade"].as_f64().unwrap_or(1.0);
        b["color"] = json!(BOX_COLOR.map(|c| round((c * shade).min(1.0))));
        let mut solid = CarPart { vertices: vec![], indices: vec![], texture: None, color: [1.0; 4], wheel: false, wheel_index: 0 };
        add_box(&mut solid, b);
        targets.extend(triangles(&solid));
    }
    for s in layout["straps"].as_array_mut().into_iter().flatten() {
        let (sin, cos) = num(s, "yaw").to_radians().sin_cos();
        s["x"] = json!(0);
        s["points"] = json!(drape(&targets, num(s, "z"), cos, -sin, num(s, "span")));
        s["side"] = json!([round(sin), 0.0, round(cos)]);
        s["color"] = json!(STRAP_COLOR);
    }
}

/// A strap is a vertical slice through (0, z) heading (dx, dz), pulled taut over whatever lies under it.
fn drape(targets: &[Triangle], z: f64, dx: f64, dz: f64, span: f64) -> Vec<[f64; 3]> {
    let height = |s: f64| height_at(targets, dx * s, z + dz * s);
    let mut pts: Vec<[f64; 2]> = vec![];
    let n = ((2.0 * span / 0.02).ceil() as usize).max(2);
    let mut prev: Option<[f64; 2]> = None;
    for k in 0..=n {
        let s = -span + 2.0 * span * k as f64 / n as f64;
        let Some(y) = height(s) else {
            prev = None;
            continue;
        };
        if let Some(p) = prev.filter(|p| (y - p[1]).abs() > 0.02) {
            // Find the box edge between the two samples so the strap drops straight down its side.
            let (mut lo, mut hi, mut ylo, mut yhi) = (p[0], s, p[1], y);
            for _ in 0..10 {
                let mid = (lo + hi) / 2.0;
                let ym = height(mid).unwrap_or(f64::NEG_INFINITY);
                if (ym - ylo).abs() < (ym - yhi).abs() {
                    (lo, ylo) = (mid, ym);
                } else {
                    (hi, yhi) = (mid, ym);
                }
            }
            pts.extend([[lo, ylo], [hi, yhi]]);
        }
        pts.push([s, y]);
        prev = Some([s, y]);
    }
    // Pulled tight, it bridges every dip: it only touches the highest points, never bending inward.
    let mut taut: Vec<[f64; 2]> = vec![];
    for p in pts {
        while let [.., a, b] = taut[..] {
            if (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) < 0.0 {
                break;
            }
            taut.pop();
        }
        taut.push(p);
    }
    // Pushed off the surfaces along its own normal, so it sits on box tops and sides alike.
    let mut out: Vec<[f64; 3]> = vec![];
    let mut last: Option<[f64; 3]> = None;
    for (i, p) in taut.iter().enumerate() {
        let (a, b) = (taut[i.saturating_sub(1)], taut[(i + 1).min(taut.len() - 1)]);
        let (ts, th) = (b[0] - a[0], b[1] - a[1]);
        let l = Some(ts.hypot(th)).filter(|l| *l != 0.0).unwrap_or(1.0);
        let (s, y) = (p[0] - th / l * STRAP_LIFT, p[1] + ts / l * STRAP_LIFT);
        let q = [round(dx * s), round(y), round(z + dz * s)];
        if last.is_none_or(|o| DVec3::from(q).distance(DVec3::from(o)) > 0.002) {
            out.push(q);
        }
        last = Some(q);
    }
    out
}

struct Zone {
    x0: f64,
    x1: f64,
    z0: f64,
    z1: f64,
    roof: bool,
}

fn steps(from: f64, step: f64, go: impl Fn(f64) -> bool) -> impl Iterator<Item = f64> {
    std::iter::successors(Some(from), move |v| Some(v + step)).take_while(move |v| go(*v))
}

fn extent(values: impl Iterator<Item = f64>) -> (f64, f64) {
    values.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
}

/// The flat patch the boxes go on: the roof top, a pickup's bed floor, or the rear deck.
fn zone(body: &[Triangle], kind: &str) -> Zone {
    let (lo, hi) = bounds(body);
    let cx = (lo.x + hi.x) / 2.0;
    match kind {
        "bed" => {
            // A ray past the tailgate misses the body altogether.
            let line: Vec<(f64, f64)> = steps(hi.z - 0.05, -0.02, |z| z > (lo.z + hi.z) / 2.0).filter_map(|z| Some((z, height_at(body, cx, z)?))).collect();
            let floor = extent(line.iter().map(|p| p.1)).0;
            let (z0, z1) = extent(line.iter().filter(|p| p.1 < floor + 0.06).map(|p| p.0));
            let zm = (z0 + z1) / 2.0;
            let mut x = 0.0;
            while x < hi.x && !height_at(body, cx + x, zm).is_some_and(|y| y >= floor + 0.12) {
                x += 0.02;
            }
            Zone { x0: cx - x + 0.04, x1: cx + x - 0.04, z0: z0 + 0.04, z1: z1 - 0.04, roof: false }
        }
        "back" => {
            let w = (hi.x - lo.x) * 0.32;
            Zone { x0: cx - w, x1: cx + w, z0: hi.z - 1.05, z1: hi.z - 0.2, roof: false }
        }
        _ => {
            // Only the middle of the car counts, so a mirror or wing sticking up at the side isn't taken for the roof.
            let half = (hi.x - lo.x) / 2.0;
            let mut top = f64::MIN;
            let mut cells = vec![];
            for x in steps(cx - half * 0.8, 0.04, |x| x <= cx + half * 0.8) {
                for z in steps(lo.z, 0.04, |z| z <= hi.z) {
                    let Some(y) = height_at(body, x, z) else { continue };
                    cells.push((x, z, y));
                    if (x - cx).abs() < half * 0.3 {
                        top = top.max(y);
                    }
                }
            }
            let roof = || cells.iter().filter(|c| c.2 > top - 0.1);
            let (x0, x1) = extent(roof().map(|c| c.0));
            let (z0, z1) = extent(roof().map(|c| c.1));
            Zone { x0: x0 + 0.05, x1: x1 - 0.05, z0: z0 + 0.05, z1: z1 - 0.05, roof: true }
        }
    }
}

/// A first guess for car `id`: `kind` is "roof", "back", "bed" or "" for the car's usual one; `count` 0 picks from the patch's size.
pub fn first_guess(body: &[Triangle], id: &str, kind: &str, count: usize) -> Value {
    let kind = match kind {
        "" if BED_CARS.contains(&id) => "bed",
        "" => "roof",
        k => k,
    };
    let r = zone(body, kind);
    let mut seed = format!("{id}{kind}").chars().fold(0u32, |s, c| s.wrapping_mul(31).wrapping_add(c as u32));
    let mut rnd = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed as f64 / 4294967296.0
    };
    let (zw, zl) = (r.x1 - r.x0, r.z1 - r.z0);
    let n = if count > 0 { count } else { ((zw * zl / 0.3).round() as usize).clamp(2, 5) };
    let cols = if zw > 1.0 && n > 2 { 2 } else { 1 };
    let (cw, rl) = (zw / cols as f64, zl / n.div_ceil(cols) as f64);
    let mut boxes = vec![];
    let (mut z_min, mut z_max) = (f64::MAX, f64::MIN);
    for k in 0..n {
        let (row, col) = (k / cols, k % cols);
        let in_row = cols.min(n - row * cols);
        let w = (cw - 0.06).min(0.6) * (0.75 + 0.25 * rnd());
        let d = (rl - 0.06).min(0.6) * (0.75 + 0.25 * rnd());
        let h = if r.roof { 0.18 + 0.14 * rnd() } else { 0.26 + 0.2 * rnd() };
        let x = round((r.x0 + r.x1) / 2.0 + (col as f64 - (in_row - 1) as f64 / 2.0) * cw + (rnd() - 0.5) * 0.04);
        let z = round(r.z0 + (row as f64 + 0.5) * rl + (rnd() - 0.5) * 0.04);
        let yaw = ((rnd() - 0.5) * 8.0 + 0.5).floor();
        (z_min, z_max) = (z_min.min(z - round(d) / 2.0), z_max.max(z + round(d) / 2.0));
        boxes.push(json!({ "x": x, "z": z, "w": round(w), "h": round(h), "d": round(d), "yaw": yaw, "lift": 0, "shade": round(0.85 + 0.3 * rnd()) }));
    }
    let reach = zw / 2.0 + if r.roof { 0.15 } else { 0.08 };
    let span = round(r.x0.abs().max(r.x1.abs()) + reach - zw / 2.0);
    let straps: Vec<Value> = [0.28, 0.72].iter().map(|f| json!({ "x": 0, "z": round(z_min + (z_max - z_min) * f), "yaw": 0, "span": span, "width": 0.04 })).collect();
    let mut layout = json!({ "boxes": boxes, "straps": straps });
    settle(body, &mut layout);
    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat 2 m x 4 m deck at height `y`.
    fn deck(y: f64) -> Vec<Triangle> {
        let [a, b, c, d] = [(-1.0, -2.0), (1.0, -2.0), (1.0, 2.0), (-1.0, 2.0)].map(|(x, z)| DVec3::new(x, y, z));
        vec![[a, b, c], [a, c, d]]
    }

    #[test]
    fn boxes_stack_and_a_strap_goes_over_them() {
        let one = json!({"x": 0.0, "z": 0.0, "w": 0.4, "h": 0.2, "d": 0.4, "yaw": 0});
        let mut l = json!({"boxes": [one.clone(), one], "straps": [{"z": 0.0, "yaw": 0, "span": 0.5, "width": 0.04}]});
        settle(&deck(1.0), &mut l);
        assert_eq!((num(&l["boxes"][0], "y"), num(&l["boxes"][1], "y")), (1.0, 1.2));
        let pts = l["straps"][0]["points"].as_array().unwrap();
        let heights: Vec<f64> = pts.iter().map(|p| p[1].as_f64().unwrap()).collect();
        assert!(heights.iter().any(|&y| y > 1.4), "over the stack");
        assert!(heights.first().unwrap() < &1.05 && heights.last().unwrap() < &1.05, "ends on the deck");
        assert!(crate::cargo::part_from(&l).is_some());
    }

    #[test]
    fn a_first_guess_rests_the_asked_for_boxes_on_the_car() {
        for kind in ["roof", "back", "bed"] {
            let l = first_guess(&deck(1.0), "any", kind, 3);
            assert_eq!(l["boxes"].as_array().unwrap().len(), 3, "{kind}");
            assert!(l["boxes"].as_array().unwrap().iter().all(|b| num(b, "y") >= 1.0), "{kind}");
        }
    }
}
