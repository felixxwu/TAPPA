//! Mesh-shaped helpers of the ground build: grid indices and skirts, tile samples and the stitch mask.

pub const STITCH_BLEND_M: f64 = 3.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arrays {
    pub verts: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub uvs: Vec<[f32; 2]>,
    pub uv2s: Vec<[f32; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    pub arrays: Arrays,
    pub indices: Vec<i32>,
}

/// Grid indices of an n x n vertex chunk walking its border: the skirt vertices come after the n * n grid in this order.
pub fn perimeter(n: usize) -> Vec<i32> {
    let n = n as i32;
    let mut out: Vec<i32> = (0..n).collect();
    out.extend((1..n).map(|z| z * n + n - 1));
    out.extend((0..n - 1).rev().map(|x| (n - 1) * n + x));
    out.extend((1..n - 1).rev().map(|z| z * n));
    out
}

/// The grid cell the border skirt segment t0 -> t1 hangs from.
pub fn edge_cell(n: usize, t0: i32, t1: i32) -> (usize, usize) {
    let n = n as i32;
    let (x0, z0, x1, z1) = (t0 % n, t0 / n, t1 % n, t1 / n);
    let cell = if z0 == 0 && z1 == 0 {
        (x0.min(x1), 0)
    } else if z0 == n - 1 && z1 == n - 1 {
        (x0.min(x1), n - 2)
    } else if x0 == 0 && x1 == 0 {
        (0, z0.min(z1))
    } else {
        (n - 2, z0.min(z1))
    };
    (cell.0 as usize, cell.1 as usize)
}

/// Two triangles per cell, then a double-sided skirt strip along the border.
pub fn indices_for(n: usize) -> Vec<i32> {
    let ni = n as i32;
    let mut idx = Vec::new();
    for zi in 0..ni - 1 {
        for xi in 0..ni - 1 {
            let a = zi * ni + xi;
            idx.extend([a, a + 1, a + ni, a + 1, a + ni + 1, a + ni]);
        }
    }
    let perim = perimeter(n);
    let p = perim.len();
    for k in 0..p {
        let (t0, t1) = (perim[k], perim[(k + 1) % p]);
        let (s0, s1) = (ni * ni + k as i32, ni * ni + ((k + 1) % p) as i32);
        idx.extend([t0, t1, s0, t1, s1, s0, t0, s0, t1, t1, s0, s1]);
    }
    idx
}

/// Whether grid cell (cx, cz) of a chunk lies in a tile set in `mask`.
pub fn covered(mask: i64, cx: usize, cz: usize, cells_per_tile: usize, tpc: usize) -> bool {
    let bit = (cz / cells_per_tile * tpc + cx / cells_per_tile) as u32;
    mask.checked_shr(bit).unwrap_or(0) & 1 == 1
}

/// The n x n collision samples of one tile, cut out of an m x m height grid that carries a one-sample border.
pub fn tile_samples(heights: &[f32], m: usize, n: usize, off: [usize; 2]) -> Vec<f32> {
    let mut out = Vec::with_capacity(n * n);
    for gz in 0..n {
        for gx in 0..n {
            out.push(heights[(off[1] + gz + 1) * m + off[0] + gx + 1]);
        }
    }
    out
}

/// Bit per tile edge (west, east, south, north) set where the neighbouring tile has no near mesh coming.
pub fn stitch_mask(t: [i64; 2], near_coming: impl Fn([i64; 2]) -> bool) -> i64 {
    let mut mask = 0;
    for (e, d) in [[-1, 0], [1, 0], [0, -1], [0, 1]].into_iter().enumerate() {
        if !near_coming([t[0] + d[0], t[1] + d[1]]) {
            mask |= 1 << e;
        }
    }
    mask
}

/// Height on a square's grid (corner `origin`, side `size`), interpolated across the same two triangles per cell the mesh uses.
pub fn mesh_height(heights: &[f32], stride: f64, halo: usize, origin: [f32; 2], size: f64, x: f64, z: f64) -> f64 {
    let n = (size / stride) as i64 + 1;
    let m = n + 2 * halo as i64;
    let lx = (x - origin[0] as f64) / stride;
    let lz = (z - origin[1] as f64) / stride;
    let gx = (lx.floor() as i64).clamp(0, n - 2);
    let gz = (lz.floor() as i64).clamp(0, n - 2);
    let u = (lx - gx as f64).clamp(0.0, 1.0);
    let v = (lz - gz as f64).clamp(0.0, 1.0);
    let i = ((gz + halo as i64) * m + gx + halo as i64) as usize;
    let h = |k: usize| heights[k] as f64;
    let (ha, hb, hc) = (h(i), h(i + 1), h(i + m as usize));
    if u + v <= 1.0 {
        return ha + (hb - ha) * u + (hc - ha) * v;
    }
    let hd = h(i + m as usize + 1);
    hd + (hc - hd) * (1.0 - u) + (hb - hd) * (1.0 - v)
}
