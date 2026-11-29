//! Delivery jobs: what a job carries, its key, its road distance and pay (`LevelView.delivery_info_on`).

use gdcompat::hash::{hash, Value as H};
use level::Roads;
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

const CARGO: [(&str, f64); 12] = [
    ("Post", 10.0), ("Parcels", 20.0), ("Medicine", 5.0), ("Seed packets", 8.0), ("Welsh cakes", 6.0), ("Fishing tackle", 12.0),
    ("Honey jars", 15.0), ("Newspapers", 18.0), ("Camera kit", 10.0), ("Wool", 12.0), ("Spare fuses", 3.0), ("Tea and biscuits", 5.0),
];
const JUNCTION_TOL: f32 = 0.75;

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn num(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

/// What teleport point `t`'s delivery `m` carries: the level's word for it, else one picked by a hash of the two names.
pub fn cargo_of(t: &Value, m: &Value) -> String {
    let named = text(m, "cargo");
    if !named.is_empty() {
        return named.to_string();
    }
    let h = hash(&H::Str(&format!("{}>{}", text(t, "name"), text(m, "to"))));
    CARGO[h as usize % CARGO.len()].0.to_string()
}

/// A finished delivery is remembered by this and never offered again.
pub fn key(t: &Value, m: &Value) -> String {
    format!("{}>{}>{}", text(t, "name"), text(m, "to"), cargo_of(t, m))
}

#[derive(Clone, Copy, PartialEq)]
struct Cost(f32, usize);
impl Eq for Cost {}
impl PartialOrd for Cost {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Cost {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.partial_cmp(&self.0).unwrap_or(Ordering::Equal).then(o.1.cmp(&self.1))
    }
}

/// The road samples joined along their chain and across junctions (another chain's sample within twice the junction tolerance).
pub fn graph(r: &Roads) -> Vec<Vec<usize>> {
    let cell = 2.0 * JUNCTION_TOL;
    let mut adj = vec![Vec::new(); r.sx.len()];
    let mut grid: std::collections::HashMap<(i32, i32), Vec<usize>> = Default::default();
    let link = |adj: &mut Vec<Vec<usize>>, a: usize, b: usize| {
        if !adj[a].contains(&b) {
            adj[a].push(b);
            adj[b].push(a);
        }
    };
    for i in 0..r.sx.len() {
        if i > 0 && r.sc[i - 1] == r.sc[i] {
            link(&mut adj, i - 1, i);
        }
        let key = ((r.sx[i] / cell).floor() as i32, (r.sz[i] / cell).floor() as i32);
        for gx in key.0 - 1..key.0 + 2 {
            for gz in key.1 - 1..key.1 + 2 {
                for &k in grid.get(&(gx, gz)).into_iter().flatten() {
                    let (dx, dz) = (r.sx[k] - r.sx[i], r.sz[k] - r.sz[i]);
                    if r.sc[k] != r.sc[i] && (dx * dx + dz * dz).sqrt() <= cell {
                        link(&mut adj, k, i);
                    }
                }
            }
        }
        grid.entry(key).or_default().push(i);
    }
    adj
}

/// `LevelData.route`: the shortest road line from `from` to `to`, both ends included; empty when the roads don't connect.
pub fn route(r: &Roads, adj: &[Vec<usize>], from: [f32; 2], to: [f32; 2]) -> Vec<[f32; 2]> {
    if r.sx.len() < 2 {
        return Vec::new();
    }
    let (a, b) = (r.nearest_sample(from[0] as f64, from[1] as f64), r.nearest_sample(to[0] as f64, to[1] as f64));
    let at = |i: usize| [r.sx[i], r.sz[i]];
    let dist = |p: [f32; 2], q: [f32; 2]| ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2)).sqrt();
    let mut best = vec![f32::INFINITY; adj.len()];
    let mut prev = vec![usize::MAX; adj.len()];
    let mut open = BinaryHeap::new();
    best[a] = 0.0;
    open.push(Cost(0.0, a));
    while let Some(Cost(d, i)) = open.pop() {
        if i == b {
            break;
        }
        if d > best[i] {
            continue;
        }
        for &j in &adj[i] {
            let nd = d + dist(at(i), at(j));
            if nd < best[j] {
                best[j] = nd;
                prev[j] = i;
                open.push(Cost(nd, j));
            }
        }
    }
    if best[b].is_infinite() {
        return Vec::new();
    }
    let mut ids = vec![b];
    while *ids.last().unwrap() != a {
        ids.push(prev[*ids.last().unwrap()]);
    }
    let mut line = vec![from];
    line.extend(ids.iter().rev().map(|&i| at(i)));
    line.push(to);
    line
}

/// {cargo, kg, km, pay} of delivery `m` from point `t`; `route_km` is its road distance and `pay_per_km` the level's rate.
pub fn info(t: &Value, m: &Value, route_km: f64, pay_per_km: f64) -> Value {
    let cargo = cargo_of(t, m);
    let kg = if num(m, "kg") > 0.0 { num(m, "kg") } else { CARGO.iter().find(|c| c.0 == cargo).map_or(0.0, |c| c.1) };
    let pay = if num(m, "pay") > 0.0 { num(m, "pay") as i64 } else { (route_km * pay_per_km / 10.0).round() as i64 * 10 };
    json!({"cargo": cargo, "kg": kg, "km": route_km, "pay": pay})
}

pub fn line_km(line: &[[f32; 2]]) -> f64 {
    line.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt() as f64 / 1000.0).sum()
}
