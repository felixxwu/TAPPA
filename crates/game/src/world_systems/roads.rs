//! The road graph the rally stage routes and the sat nav walk: road samples joined along a chain and across junctions.

use level::Roads;

const JUNCTION_TOL: f32 = 0.75;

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

/// Whether road sample `id` is where roads split: joined to more than the samples either side of it (`LevelData.is_junction`).
pub fn is_junction(adj: &[Vec<usize>], id: usize) -> bool {
    adj[id].len() > 2
}
