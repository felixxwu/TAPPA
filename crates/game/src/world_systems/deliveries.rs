//! Delivery jobs: what a job carries, its key, its road distance and pay (`LevelView.delivery_info_on`).

use gdcompat::hash::{hash, Value as H};
use level::Roads;
use serde_json::{json, Value};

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
    let ids = route_ids(r, adj, from, to);
    if ids.is_empty() {
        return Vec::new();
    }
    let mut line = vec![from];
    line.extend(ids.iter().map(|&i| [r.sx[i], r.sz[i]]));
    line.push(to);
    line
}

/// Whether road sample `id` is where roads split: joined to more than the samples either side of it (`LevelData.is_junction`).
pub fn is_junction(adj: &[Vec<usize>], id: usize) -> bool {
    adj[id].len() > 2
}

/// `LevelData.route_ids`: the road samples the shortest route passes through, in order; empty when the roads don't connect.
pub fn route_ids(r: &Roads, adj: &[Vec<usize>], from: [f32; 2], to: [f32; 2]) -> Vec<usize> {
    if r.sx.len() < 2 {
        return Vec::new();
    }
    let (a, b) = (r.nearest_sample(from[0] as f64, from[1] as f64), r.nearest_sample(to[0] as f64, to[1] as f64));
    if a == b {
        return vec![a];
    }
    let dist = |i: usize, j: usize| ((r.sx[j] - r.sx[i]).powi(2) + (r.sz[j] - r.sz[i]).powi(2)).sqrt();
    let n = adj.len();
    let (mut g, mut f) = (vec![0.0f32; n], vec![0.0f32; n]);
    let (mut open_seen, mut closed) = (vec![false; n], vec![false; n]);
    let mut prev = vec![usize::MAX; n];
    // Godot's AStar2D heap: higher f is less important, ties go to the higher g; ops copied from SortArray so equal-cost routes break the same way.
    let less = |g: &[f32], f: &[f32], x: usize, y: usize| f[x] > f[y] || (f[x] == f[y] && g[x] < g[y]);
    let push_heap = |h: &mut Vec<usize>, g: &[f32], f: &[f32], mut hole: usize, top: usize, v: usize| {
        while hole > top && less(g, f, h[(hole - 1) / 2], v) {
            h[hole] = h[(hole - 1) / 2];
            hole = (hole - 1) / 2;
        }
        h[hole] = v;
    };
    f[a] = dist(a, b);
    let mut open = vec![a];
    let mut found = false;
    while !open.is_empty() {
        let p = open[0];
        if p == b {
            found = true;
            break;
        }
        let (len, value) = (open.len() - 1, open[open.len() - 1]);
        open[len] = open[0];
        let (mut hole, mut child) = (0, 2);
        while child < len {
            if less(&g, &f, open[child], open[child - 1]) {
                child -= 1;
            }
            open[hole] = open[child];
            hole = child;
            child = 2 * (child + 1);
        }
        if child == len {
            open[hole] = open[child - 1];
            hole = child - 1;
        }
        push_heap(&mut open, &g, &f, hole, 0, value);
        open.pop();
        closed[p] = true;
        for &e in &adj[p] {
            if closed[e] {
                continue;
            }
            let tentative = g[p] + dist(p, e);
            let new_point = !open_seen[e];
            if new_point {
                open_seen[e] = true;
                open.push(e);
            } else if tentative >= g[e] {
                continue;
            }
            prev[e] = p;
            g[e] = tentative;
            f[e] = tentative + dist(e, b);
            let hole = if new_point { open.len() - 1 } else { open.iter().position(|&x| x == e).unwrap() };
            push_heap(&mut open, &g, &f, hole, 0, e);
        }
    }
    if !found {
        return Vec::new();
    }
    let mut ids = vec![b];
    while *ids.last().unwrap() != a {
        ids.push(prev[*ids.last().unwrap()]);
    }
    ids.reverse();
    ids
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
