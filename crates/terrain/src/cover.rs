//! The ground-cover reads the terrain build needs: the cover raster, tints, and bush shade.

use assets::level_json::{base64_to_raw, decode_cover as decode_webp};
use gdcompat::Color;
use props::{Bush, BushSize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const TINT_GAIN: f64 = 2.0;

pub fn decode_cover(d: &Value) -> Result<Vec<u8>, String> {
    if d["coverWebp"].is_string() {
        return decode_webp(d);
    }
    if let Some(s) = d["coverRle"].as_str() {
        let size = d["size"].as_f64().unwrap_or(600.0) as i64;
        return Ok(rle_decode(&base64_to_raw(s)?, (size * size) as usize));
    }
    d["cover"].as_str().map_or(Ok(Vec::new()), base64_to_raw)
}

pub fn rle_decode(b: &[u8], length: usize) -> Vec<u8> {
    let mut out = vec![0u8; length];
    let (mut i, mut o) = (0, 0);
    while i < b.len() {
        let t = b[i];
        i += 1;
        let (mut n, mut shift, mut v) = (0usize, 0, 128u8);
        while v & 128 != 0 && shift < usize::BITS {
            v = b.get(i).copied().unwrap_or(0);
            i += 1;
            n |= ((v & 127) as usize) << shift;
            shift += 7;
        }
        let n = n.min(length - o);
        for k in 0..n {
            if let Some(slot) = out.get_mut(o + k) {
                *slot = t;
            }
        }
        o += n;
    }
    out
}

fn layers<'a>(kinds: &'a Value, id: &str) -> Vec<&'a Value> {
    kinds[id].as_array().map(|a| a.iter().collect()).unwrap_or_default()
}

fn kind_ids(kinds: &Value) -> Vec<&String> {
    kinds.as_object().map(|o| o.keys().collect()).unwrap_or_default()
}

pub fn tints(kinds: &Value) -> HashMap<i64, Color> {
    let mut out = HashMap::new();
    for id in kind_ids(kinds) {
        let Ok(key) = id.parse::<i64>() else { continue };
        let (mut sum, mut w) = ([0.0f32; 3], 0.0f64);
        for layer in layers(kinds, id) {
            let recipe = &layer[0];
            let d = layer[1].as_f64().unwrap_or(0.0);
            let base = Color::html(recipe["base"].as_str().unwrap_or(""));
            let tip = Color::html(recipe["tip"].as_str().unwrap_or(""));
            let mix = |a: f32, b: f32| (a + b) * 0.5 * d as f32;
            sum[0] += mix(base.r, tip.r);
            sum[1] += mix(base.g, tip.g);
            sum[2] += mix(base.b, tip.b);
            w += d;
        }
        if w > 0.0 {
            let c = |v: f32| (v as f64 / w) as f32;
            out.insert(key, Color { r: c(sum[0]), g: c(sum[1]), b: c(sum[2]), a: 1.0 });
        }
    }
    out
}

pub fn is_bush(recipe: &Value) -> bool {
    recipe.get("shape").and_then(|v| v.as_str()).unwrap_or("blades") == "bush"
}

pub fn bush_ids(kinds: &Value) -> HashSet<i64> {
    let mut out = HashSet::new();
    for id in kind_ids(kinds) {
        let Ok(key) = id.parse::<i64>() else { continue };
        if layers(kinds, id).iter().any(|l| is_bush(&l[0])) {
            out.insert(key);
        }
    }
    out
}

pub fn hash2(x: i64, y: i64, s: i64) -> f64 {
    const M: i64 = 0xFFFF_FFFF;
    let mut h = (x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263) ^ s.wrapping_mul(2147483647)) & M;
    h = ((h ^ (h >> 13)).wrapping_mul(1274126177)) & M;
    ((h ^ (h >> 16)) & M) as f64 / 4294967296.0
}

pub const COVER_TILE: f64 = 32.0;
const MAX_PER_LAYER: f64 = 15.0;

pub struct Tuft {
    pub x: f64,
    pub z: f64,
    pub yaw: f64,
    pub scale: f64,
}

fn tufts_in_cell(grid: i64, [cc, rr]: [i64; 2], id: i64, layer: usize, density: f64) -> impl ExactSizeIterator<Item = Tuft> {
    let half = grid as f64 / 2.0;
    let salt = (id * 8 + layer as i64 + 1) * 64;
    let n = MAX_PER_LAYER.min((density + hash2(cc, rr, salt + 63)).floor()) as u32;
    (0..n).map(move |k| {
        let roll = |i: i64| hash2(cc, rr, salt + k as i64 * 4 + i);
        Tuft { x: cc as f64 - half + roll(0), z: rr as f64 - half + roll(1), yaw: roll(2) * std::f64::consts::TAU, scale: 0.7 + 0.6 * roll(3) }
    })
}

pub struct Patch<'a, T> {
    pub id: i64,
    pub layer: usize,
    pub recipe: &'a Value,
    pub tufts: T,
}

pub fn tile_patches<'a>(cov: &'a [u8], grid: i64, kinds: &'a Value, tile: [i64; 2]) -> impl Iterator<Item = Patch<'a, impl ExactSizeIterator<Item = Tuft>>> {
    let half = grid as f64 / 2.0;
    let cells = |t: i64| {
        let from = t as f64 * COVER_TILE + half;
        (from.floor() as i64).max(0)..((from + COVER_TILE).ceil() as i64).min(grid)
    };
    let (columns, rows) = (cells(tile[0]), cells(tile[1]));
    rows.flat_map(move |rr| columns.clone().map(move |cc| [cc, rr])).flat_map(move |cell| {
        let id = cov.get((cell[1] * grid + cell[0]) as usize).copied().unwrap_or(0) as i64;
        let layers = (id != 0).then(|| kinds.get(id.to_string())).flatten().and_then(|v| v.as_array());
        layers.into_iter().flatten().enumerate().filter_map(move |(layer, l)| {
            let tufts = tufts_in_cell(grid, cell, id, layer, l[1].as_f64().unwrap_or(0.0));
            (tufts.len() > 0).then_some(Patch { id, layer, recipe: &l[0], tufts })
        })
    })
}

pub fn bush_size(recipe: &Value) -> Option<BushSize> {
    let size = |k: &str| recipe[k].as_f64().unwrap_or(0.0);
    is_bush(recipe).then(|| BushSize { height: size("bushHeight"), radius: size("bushRadius") })
}

impl Tuft {
    pub fn bush(&self, size: &BushSize, height: &dyn Fn(f64, f64) -> f64) -> Bush {
        Bush::on_ground([self.x, self.z], self.yaw, self.scale, size, height)
    }
}

pub fn tile_bushes(cov: &[u8], grid: i64, kinds: &Value, tile: [i64; 2], height: &dyn Fn(f64, f64) -> f64) -> Vec<Bush> {
    let mut bushes = Vec::new();
    for patch in tile_patches(cov, grid, kinds, tile) {
        if let Some(size) = bush_size(patch.recipe) {
            bushes.extend(patch.tufts.map(|t| t.bush(&size, height)));
        }
    }
    bushes
}

pub fn cover_id(cov: &[u8], grid: i64, x: f64, z: f64) -> i64 {
    let half = grid as f64 / 2.0;
    let (hx, hz) = ((x * 2.0).floor() as i64, (z * 2.0).floor() as i64);
    let cx = (x + half + (hash2(hx, hz, 901) - 0.5) * 1.2).floor() as i64;
    let cz = (z + half + (hash2(hx, hz, 902) - 0.5) * 1.2).floor() as i64;
    if cx < 0 || cz < 0 || cx >= grid || cz >= grid {
        return 0;
    }
    cov.get((cz * grid + cx) as usize).copied().unwrap_or(0) as i64
}

pub fn bush_shade(cov: &[u8], grid: i64, ids: &HashSet<i64>, x: f64, z: f64, strength: f64) -> f64 {
    if cov.is_empty() || ids.is_empty() {
        return 1.0;
    }
    if ids.contains(&cover_id(cov, grid, x, z)) {
        1.0 - strength
    } else {
        1.0
    }
}

pub fn ground_multiplier(cov: &[u8], grid: i64, tints: &HashMap<i64, Color>, x: f64, z: f64) -> Color {
    let white = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    if cov.is_empty() {
        return white;
    }
    let Some(t) = tints.get(&cover_id(cov, grid, x, z)) else { return white };
    let gain = |c: f32| (c as f64 * TINT_GAIN).min(1.5) as f32;
    Color { r: gain(t.r), g: gain(t.g), b: gain(t.b), a: 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_bushes_scatter_only_bush_layers_inside_the_tile() {
        let grid = 128;
        let cov = vec![1u8; (grid * grid) as usize];
        let kinds = serde_json::json!({"1": [[{"shape": "blades"}, 3.0], [{"shape": "bush", "bushRadius": 0.7, "bushHeight": 0.6}, 2.0]]});
        let bushes = tile_bushes(&cov, grid, &kinds, [1, -1], &|_, _| 0.0);
        assert!(bushes.len() >= 2 * 32 * 32);
        assert!(bushes.iter().all(|b| (32.0..=64.0).contains(&b.foot[0]) && (-32.0..=0.0).contains(&b.foot[2])), "a bush left its tile");
    }

    #[test]
    fn every_bush_is_drawn_over_exactly_the_space_the_car_meets() {
        let grid = 64;
        let cov = vec![1u8; (grid * grid) as usize];
        let dome = serde_json::json!({"shape": "bush", "base": "#000000", "tip": "#ffffff", "bushRadius": 0.5, "bushHeight": 2.0, "fuzz": 0.0});
        let kinds = serde_json::json!({"1": [[dome, 1.5]]});
        let bank = |x: f64, z: f64| x * 0.8 - z * 0.1;
        let met = tile_bushes(&cov, grid, &kinds, [0, 0], &bank);
        let placed = crate::placement::placements(&cov, grid, &kinds, [0, 0], &bank);
        let scales = met.iter().map(|b| b.scale);
        assert!(scales.clone().fold(1.0, f64::min) < 0.71 && scales.fold(1.0, f64::max) > 1.29);
        let near = (&placed.near[0].1, crate::placement::build_tuft(1, &dome));
        let far = (&placed.far[0].1, crate::placement::build_far_bush(&dome));
        for (rows, mesh) in [near, far] {
            assert_eq!(met.len(), rows.len() / 12);
            for (b, m) in met.iter().zip(rows.chunks_exact(12)) {
                let at = |p: &[f32; 3], r: usize| (m[r] * p[0] + m[r + 1] * p[1] + m[r + 2] * p[2] + m[r + 3]) as f64;
                let (mut foot, mut top, mut radius) = (f64::MAX, f64::MIN, 0.0f64);
                for p in &mesh.pos {
                    let [x, y, z] = [0, 4, 8].map(|r| at(p, r));
                    (foot, top, radius) = (foot.min(y), top.max(y), radius.max((x - b.foot[0]).hypot(z - b.foot[2])));
                }
                let (drawn, met) = ([foot, top, radius], [b.foot[1], b.top(), b.radius]);
                assert!(drawn.iter().zip(&met).all(|(a, b)| (a - b).abs() < 2e-5), "drawn {drawn:?}, met {met:?} (foot, top, radius)");
            }
        }
    }

    #[test]
    fn rle_expands_runs_and_ignores_overflow() {
        assert_eq!(rle_decode(&[7, 3, 9, 2], 5), vec![7, 7, 7, 9, 9]);
        assert_eq!(rle_decode(&[7, 5], 3), vec![7, 7, 7]);
    }

    #[test]
    fn a_damaged_cover_is_an_error_and_a_missing_one_is_empty() {
        for key in ["coverWebp", "coverRle", "cover"] {
            assert!(decode_cover(&serde_json::json!({key: "!not base64!", "size": 4})).is_err(), "{key}");
        }
        assert_eq!(decode_cover(&serde_json::json!({"size": 4})), Ok(vec![]));
    }

    #[test]
    fn rle_reads_multi_byte_run_lengths() {
        let out = rle_decode(&[4, 0x80 | 1, 1], 129);
        assert!(out.iter().all(|&v| v == 4));
    }

    #[test]
    fn hash2_is_a_unit_fraction_and_depends_on_every_input() {
        let h = hash2(3, -4, 901);
        assert!((0.0..1.0).contains(&h));
        assert_eq!(h, hash2(3, -4, 901));
        assert_ne!(h, hash2(3, -4, 902));
        assert_ne!(h, hash2(4, -4, 901));
    }

    #[test]
    fn cover_id_is_zero_off_the_grid_and_the_cell_value_on_it() {
        let cov = vec![5u8; 16];
        assert_eq!(cover_id(&cov, 4, 100.0, 0.0), 0);
        assert_eq!(cover_id(&cov, 4, -100.0, 0.0), 0);
        assert_eq!(cover_id(&cov, 4, 0.0, 0.0), 5);
    }

    #[test]
    fn tints_average_the_layers_by_density() {
        let kinds: Value = serde_json::from_str(
            r##"{"1":[[{"base":"#ff0000","tip":"#ff0000"},1]],"2":[[{"base":"#000000","tip":"#000000"},0]]}"##,
        )
        .unwrap();
        let t = tints(&kinds);
        assert_eq!(t[&1].r, 1.0);
        assert_eq!(t[&1].g, 0.0);
        assert!(!t.contains_key(&2));
    }

    #[test]
    fn only_bush_shaped_kinds_are_bush_ids_even_when_blades_carry_a_radius() {
        let kinds: Value = serde_json::from_str(
            r##"{"1":[[{"shape":"bush","base":"#ff0000","tip":"#ff0000","bushRadius":0.5},1]],"2":[[{"shape":"blades","base":"#000000","tip":"#000000","bushRadius":0.5},1]]}"##,
        )
        .unwrap();
        assert_eq!(bush_ids(&kinds), HashSet::from([1]));
    }

    #[test]
    fn a_kind_key_that_is_not_a_number_is_skipped_rather_than_read_as_no_cover() {
        let kinds: Value = serde_json::from_str(
            r##"{"oops":[[{"base":"#ff0000","tip":"#ff0000","bushRadius":0.5},1]]}"##,
        )
        .unwrap();
        assert!(tints(&kinds).is_empty());
        assert!(bush_ids(&kinds).is_empty());
    }

    #[test]
    fn ground_is_white_off_cover_and_tint_is_gained_and_capped() {
        let tints = HashMap::from([(5, Color { r: 0.25, g: 1.0, b: 0.0, a: 1.0 })]);
        let on = ground_multiplier(&[5u8; 16], 4, &tints, 0.0, 0.0);
        assert_eq!((on.r, on.g, on.b), (0.5, 1.5, 0.0));
        let off = ground_multiplier(&[0u8; 16], 4, &tints, 0.0, 0.0);
        assert_eq!((off.r, off.g, off.b), (1.0, 1.0, 1.0));
        assert_eq!(ground_multiplier(&[], 4, &tints, 0.0, 0.0).r, 1.0);
    }

    #[test]
    fn bush_shade_darkens_only_under_bush_cover() {
        let ids = HashSet::from([5]);
        assert_eq!(bush_shade(&[5u8; 16], 4, &ids, 0.0, 0.0, 0.25), 0.75);
        assert_eq!(bush_shade(&[1u8; 16], 4, &ids, 0.0, 0.0, 0.25), 1.0);
        assert_eq!(bush_shade(&[], 4, &ids, 0.0, 0.0, 0.25), 1.0);
    }
}
