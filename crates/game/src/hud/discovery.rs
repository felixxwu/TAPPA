//! Which parts of a level the car has driven near: a coarse byte grid, 0 hidden and 255 shown, saved per level (`level_discovery.gd`).

use super::codec::{base64_decode, base64_encode, zlib_inflate, zlib_store};
use serde_json::{json, Value};

#[derive(Clone)]
pub struct Discovery {
    pub size_m: f64,
    pub cell_m: f64,
    pub cells: usize,
    pub grid: Vec<u8>,
    pub changed: bool,
}

impl Discovery {
    pub fn new(size_m: f64, cell: f64) -> Discovery {
        let cell_m = cell.max(1.0);
        let cells = ((size_m / cell_m).ceil() as i64).max(1) as usize;
        Discovery { size_m, cell_m, cells, grid: vec![0; cells * cells], changed: false }
    }

    /// Shows everything within `radius_m` of the world spot, fading over the last `feather_m`; true if anything new showed.
    pub fn stamp(&mut self, p: [f32; 2], radius_m: f64, feather_m: f64) -> bool {
        let half = self.size_m / 2.0;
        let cx = (p[0] as f64 + half) / self.cell_m;
        let cz = (p[1] as f64 + half) / self.cell_m;
        let r = radius_m / self.cell_m;
        let f = (feather_m / self.cell_m).max(0.001);
        let last = self.cells as i64 - 1;
        let x0 = ((cx - r).floor() as i64).max(0);
        let x1 = ((cx + r).ceil() as i64).min(last);
        let z0 = ((cz - r).floor() as i64).max(0);
        let z1 = ((cz + r).ceil() as i64).min(last);
        let mut any = false;
        for z in z0..=z1 {
            let dz = z as f64 + 0.5 - cz;
            for x in x0..=x1 {
                let dx = x as f64 + 0.5 - cx;
                let d = (dx * dx + dz * dz).sqrt();
                if d >= r {
                    continue;
                }
                let v = (((r - d) / f).clamp(0.0, 1.0) * 255.0) as u8;
                let cell = &mut self.grid[z as usize * self.cells + x as usize];
                if v > *cell {
                    *cell = v;
                    any = true;
                }
            }
        }
        self.changed |= any;
        any
    }

    /// Shows the whole level (the Dev page's "Unlock whole map").
    pub fn reveal_all(&mut self) {
        self.grid.fill(255);
        self.changed = true;
    }

    /// How shown the world spot is, 0 to 1 (outside the square is hidden).
    pub fn shown(&self, p: [f32; 2]) -> f64 {
        let half = self.size_m / 2.0;
        let x = ((p[0] as f64 + half) / self.cell_m).floor() as i64;
        let z = ((p[1] as f64 + half) / self.cell_m).floor() as i64;
        let n = self.cells as i64;
        if x < 0 || z < 0 || x >= n || z >= n {
            return 0.0;
        }
        self.grid[(z * n + x) as usize] as f64 / 255.0
    }

    /// The fog texture's pixels, one RGBA texel per cell, opaque where hidden.
    pub fn fog_rgba(&self, rgb: [u8; 3]) -> Vec<u8> {
        self.grid.iter().flat_map(|&g| [rgb[0], rgb[1], rgb[2], 255 - g]).collect()
    }

    pub fn to_save(&self, level: &str) -> Value {
        json!({"level": level, "size": self.size_m, "cell": self.cell_m, "grid": base64_encode(&zlib_store(&self.grid))})
    }

    /// Restores a `to_save` value; one saved for another level, size or cell size is ignored (false).
    pub fn load_save(&mut self, saved: &Value, level: &str) -> bool {
        let near = |k: &str, v: f64| (saved.get(k).and_then(Value::as_f64).unwrap_or(-1.0) - v).abs() <= 1e-5 * v.abs().max(1.0);
        if saved.get("level").and_then(Value::as_str) != Some(level) || !near("size", self.size_m) || !near("cell", self.cell_m) {
            return false;
        }
        let Some(raw) = saved.get("grid").and_then(Value::as_str).and_then(base64_decode).filter(|r| !r.is_empty()) else { return false };
        match zlib_inflate(&raw) {
            Some(g) if g.len() == self.grid.len() => {
                self.grid = g;
                true
            }
            _ => false,
        }
    }
}
