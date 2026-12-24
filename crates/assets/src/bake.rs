//! The level bake read from its neutral `.bake.bin`: its fields and decoders.

use crate::container;
use crate::bytes::f32s;
use serde_json::Value;
use std::sync::Arc;

pub const VIS_KEY: i64 = 64;
pub const TREE_TILE_M: f64 = 100.0;
pub const BLOBS: [&str; 11] = [
    "z_heights", "z_frame", "z_road", "z_patches", "z_trees", "z_tree_first", "z_tree_kind",
    "z_vis_add", "z_vis_rem", "z_vis_add_start", "z_vis_rem_start",
];

#[derive(Default, Debug, Clone)]
pub struct LevelBake {
    pub source_key: String,
    pub neutral_key: String,
    pub size: f64,
    pub step: f64,
    pub n: i64,
    pub height_base: f64,
    pub heights: Vec<u8>,
    pub frame_n: i64,
    pub frame: Vec<u8>,
    pub sx: Vec<f32>,
    pub sz: Vec<f32>,
    pub sw: Vec<f32>,
    pub sh: Vec<f32>,
    pub sa: Vec<f32>,
    pub sc: Vec<i32>,
    pub st: Vec<f32>,
    pub patches: Vec<Vec<[f32; 2]>>,
    pub spawn_nodes: Vec<[f64; 2]>,
    pub tree_kinds: Vec<String>,
    pub tree_tile_n: i64,
    pub tree_tile_first: Vec<i32>,
    pub tree_kind: Vec<u8>,
    pub tree_xf: Arc<Vec<f32>>,
    pub vis_every: i64,
    pub vis_add_start: Vec<i32>,
    pub vis_add: Vec<i32>,
    pub vis_rem_start: Vec<i32>,
    pub vis_rem: Vec<i32>,
}

fn num(h: &Value, k: &str) -> Result<f64, String> {
    h[k].as_f64().ok_or_else(|| format!("header has no number {k}"))
}

impl LevelBake {
    pub fn load(bytes: &[u8]) -> Result<LevelBake, String> {
        let (h, sections) = container::read(bytes)?;
        if h["kind"] != "level_bake" {
            return Err(format!("kind is {}, not level_bake", h["kind"]));
        }
        if num(&h, "format")? != 1.0 {
            return Err(format!("format {} isn't 1", h["format"]));
        }
        if num(&h, "VIS_KEY")? as i64 != VIS_KEY {
            return Err("VIS_KEY differs from the reader's".into());
        }
        let mut b = LevelBake {
            source_key: h["source_key"].as_str().unwrap_or("").to_string(),
            neutral_key: h["neutral_key"].as_str().unwrap_or("").to_string(),
            size: num(&h, "size")?,
            step: num(&h, "step")?,
            n: num(&h, "n")? as i64,
            height_base: num(&h, "height_base")?,
            frame_n: num(&h, "frame_n")? as i64,
            tree_tile_n: num(&h, "tree_tile_n")? as i64,
            vis_every: num(&h, "vis_every")? as i64,
            ..Default::default()
        };
        for k in h["tree_kinds"].as_array().ok_or("header has no tree_kinds")? {
            b.tree_kinds.push(k.as_str().ok_or("a tree kind isn't a string")?.to_string());
        }
        let spawn: Vec<f64> = h["spawn_nodes"].as_array().ok_or("header has no spawn_nodes")?.iter().filter_map(Value::as_f64).collect();
        b.spawn_nodes = spawn.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
        for name in BLOBS {
            let raw = sections.iter().find(|(s, _)| s == name).ok_or_else(|| format!("missing section {name}"))?;
            b._set(name, &raw.1)?;
        }
        if b.n < 2 {
            return Err(format!("grid is {} wide, need at least 2", b.n));
        }
        let want = (b.n * b.n * 2) as usize;
        if b.heights.len() != want {
            return Err(format!("heights hold {} bytes, a {n}x{n} grid needs {want}", b.heights.len(), n = b.n));
        }
        let frame_want = (b.frame_n * b.frame_n * 4) as usize;
        if b.frame_n < 2 || b.frame.len() != frame_want {
            return Err(format!("frame holds {} bytes, a {n}x{n} frame needs {frame_want}", b.frame.len(), n = b.frame_n));
        }
        if b.vis_add_start.len() != b.vis_rem_start.len()
            || !offsets_fit(&b.vis_add_start, b.vis_add.len())
            || !offsets_fit(&b.vis_rem_start, b.vis_rem.len())
        {
            return Err("visibility row offsets don't match their data".into());
        }
        if b.tree_xf.len() != b.tree_kind.len() * 12 {
            return Err(format!("{} tree kinds need {} transform values, found {}", b.tree_kind.len(), b.tree_kind.len() * 12, b.tree_xf.len()));
        }
        let offsets_want = (b.tree_tile_n * b.tree_tile_n + 1) as usize;
        if b.tree_tile_n < 1 || b.tree_tile_first.len() != offsets_want || !offsets_fit(&b.tree_tile_first, b.tree_kind.len()) {
            return Err(format!("{} tree offsets don't match {n}x{n} tiles of {} trees", b.tree_tile_first.len(), b.tree_kind.len(), n = b.tree_tile_n));
        }
        Ok(b)
    }

    fn _set(&mut self, property: &str, raw: &[u8]) -> Result<(), String> {
        let width = match property {
            "z_heights" => 2,
            "z_trees" | "z_patches" | "z_tree_first" | "z_vis_add" | "z_vis_rem" | "z_vis_add_start" | "z_vis_rem_start" => 4,
            _ => 1,
        };
        if raw.len() % width != 0 {
            return Err(format!("section {property} holds {} bytes, not whole {width}-byte values", raw.len()));
        }
        match property {
            "z_heights" => self.heights = _unzip_heights(raw),
            "z_frame" => self.frame = raw.to_vec(),
            "z_road" => {
                if raw.len() % 28 != 0 {
                    return Err(format!("road section holds {} bytes, not whole 28-byte samples", raw.len()));
                }
                let c = raw.len() / 28 * 4;
                self.sx = f32s(&raw[0..c]);
                self.sz = f32s(&raw[c..c * 2]);
                self.sw = f32s(&raw[c * 2..c * 3]);
                self.sh = f32s(&raw[c * 3..c * 4]);
                self.sa = f32s(&raw[c * 4..c * 5]);
                self.sc = crate::bytes::i32s(&raw[c * 5..c * 6]);
                self.st = f32s(&raw[c * 6..c * 7]);
            }
            "z_patches" => {
                let flat = f32s(raw);
                let mut i = 0;
                while i < flat.len() {
                    let points = flat[i] as usize;
                    let end = points
                        .checked_mul(2)
                        .and_then(|n| n.checked_add(i + 1))
                        .ok_or("a gravel patch runs past the end")?;
                    let pts = flat.get(i + 1..end).ok_or("a gravel patch runs past the end")?;
                    self.patches.push(pts.chunks_exact(2).map(|q| [q[0], q[1]]).collect());
                    i = end;
                }
            }
            "z_trees" => self.tree_xf = Arc::new(f32s(raw)),
            "z_tree_first" => self.tree_tile_first = _unzip_ints(raw),
            "z_tree_kind" => self.tree_kind = raw.to_vec(),
            "z_vis_add" => self.vis_add = _unzip_ints(raw),
            "z_vis_rem" => self.vis_rem = _unzip_ints(raw),
            "z_vis_add_start" => self.vis_add_start = _unzip_ints(raw),
            "z_vis_rem_start" => self.vis_rem_start = _unzip_ints(raw),
            _ => return Err(format!("unknown section {property}")),
        }
        Ok(())
    }

    pub fn vis_row_count(&self) -> i64 {
        (self.vis_add_start.len() as i64 - 1).max(0)
    }

    pub fn row_for_sample(&self, n: usize) -> i64 {
        let every = self.vis_every.max(1) as usize;
        let rows = (self.vis_row_count() as usize).min(self.sx.len().div_ceil(every));
        let block = n / every;
        let on_same_road = |r: &usize| *r < rows && self.sc.get(r * every) == self.sc.get(n);
        if let Some(r) = [block, block + 1].into_iter().find(on_same_road) {
            return r as i64;
        }
        let Some((&x, &z)) = self.sx.get(n).zip(self.sz.get(n)) else { return -1 };
        let away = |r: usize| (self.sx[r * every] - x).powi(2) + (self.sz[r * every] - z).powi(2);
        (0..rows).min_by(|&a, &b| away(a).total_cmp(&away(b))).map_or(-1, |r| r as i64)
    }

    pub fn decoded_row(&self, row: i64) -> Vec<i32> {
        self.decoded_row_from(-1, &[], row)
    }

    pub fn decoded_row_from(&self, held_row: i64, held: &[i32], row: i64) -> Vec<i32> {
        if row < 0 || row >= self.vis_row_count() {
            return Vec::new();
        }
        let keyframe = row - row % VIS_KEY;
        let (first, mut cur) = if (keyframe..=row).contains(&held_row) { (held_row + 1, held.to_vec()) } else { (keyframe, Vec::new()) };
        for r in first..=row {
            cur = self._step_row(r as usize, if r % VIS_KEY != 0 { &cur } else { &[] });
        }
        cur
    }

    fn _step_row(&self, r: usize, base: &[i32]) -> Vec<i32> {
        let mut out = Vec::with_capacity(base.len());
        let (mut j, je) = (self.vis_rem_start[r] as usize, self.vis_rem_start[r + 1] as usize);
        let (mut k, ke) = (self.vis_add_start[r] as usize, self.vis_add_start[r + 1] as usize);
        for &v in base {
            if j < je && self.vis_rem[j] == v {
                j += 1;
                continue;
            }
            while k < ke && self.vis_add[k] < v {
                out.push(self.vis_add[k]);
                k += 1;
            }
            out.push(v);
        }
        out.extend_from_slice(&self.vis_add[k..ke]);
        out
    }

    pub fn trees_near(&self, x: f32, z: f32, reach: f64) -> Vec<i32> {
        let n = self.tree_tile_n;
        let mut out = Vec::new();
        if n <= 0 {
            return out;
        }
        let tile = |v: f64| (((v + self.size / 2.0) / TREE_TILE_M).floor() as i64).clamp(0, n - 1);
        let (cx, cz) = (x as f64, z as f64);
        for tz in tile(cz - reach)..=tile(cz + reach) {
            for tx in tile(cx - reach)..=tile(cx + reach) {
                let t = (tz * n + tx) as usize;
                let (Some(&first), Some(&end)) = (self.tree_tile_first.get(t), self.tree_tile_first.get(t + 1)) else { continue };
                out.extend((first..end).filter(|&id| {
                    let [tree_x, tree_z] = self.tree_at(id);
                    let (dx, dz) = (tree_x - x, tree_z - z);
                    (dx * dx + dz * dz).sqrt() as f64 <= reach
                }));
            }
        }
        out
    }

    pub fn tree_at(&self, id: i32) -> [f32; 2] {
        let at = id as usize * 12;
        [self.tree_xf[at + 3], self.tree_xf[at + 11]]
    }

    pub fn height(&self, x: f64, z: f64) -> f64 {
        let cell = self.size / (self.n - 1) as f64;
        let max = (self.n - 1) as f64;
        let fc = ((x + self.size / 2.0) / cell).clamp(0.0, max);
        let fr = ((z + self.size / 2.0) / cell).clamp(0.0, max);
        let c = (fc as i64).min(self.n - 2);
        let r = (fr as i64).min(self.n - 2);
        let (u, v) = (fc - c as f64, fr - r as f64);
        let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
        lerp(
            lerp(self.grid_height(c, r), self.grid_height(c + 1, r), u),
            lerp(self.grid_height(c, r + 1), self.grid_height(c + 1, r + 1), u),
            v,
        )
    }

    fn grid_height(&self, ix: i64, iz: i64) -> f64 {
        let o = ((iz * self.n + ix) * 2) as usize;
        self.height_base + u16::from_le_bytes([self.heights[o], self.heights[o + 1]]) as f64 / 100.0
    }
}

fn offsets_fit(starts: &[i32], data_len: usize) -> bool {
    starts.iter().all(|&s| s >= 0)
        && starts.windows(2).all(|w| w[0] <= w[1])
        && starts.last().is_none_or(|&end| end as usize <= data_len)
}

pub fn _unzip_ints(raw: &[u8]) -> Vec<i32> {
    let count = raw.len() >> 2;
    let mut acc: i64 = 0;
    (0..count)
        .map(|i| {
            let d = raw[i] as i64 | (raw[count + i] as i64) << 8 | (raw[count * 2 + i] as i64) << 16 | (raw[count * 3 + i] as i64) << 24;
            acc = (acc + d) & 0xFFFF_FFFF;
            (if acc < 0x8000_0000 { acc } else { acc - 0x1_0000_0000 }) as i32
        })
        .collect()
}

pub fn _unzip_heights(raw: &[u8]) -> Vec<u8> {
    let count = raw.len() >> 1;
    let mut acc: u32 = 0;
    let mut heights = Vec::with_capacity(count * 2);
    for i in 0..count {
        acc = (acc + (raw[i] as u32 | (raw[count + i] as u32) << 8)) & 0xFFFF;
        heights.extend_from_slice(&(acc as u16).to_le_bytes());
    }
    heights
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unzip_ints_inverts_byte_planes_with_negative_steps_and_wraps() {
        let want = [5i32, 3, -2, i32::MAX, i32::MIN, 0];
        let mut d: Vec<u32> = Vec::new();
        let mut prev = 0i32;
        for &v in &want {
            d.push(v.wrapping_sub(prev) as u32);
            prev = v;
        }
        let mut raw = vec![0u8; want.len() * 4];
        for (i, v) in d.iter().enumerate() {
            for p in 0..4 {
                raw[want.len() * p + i] = (v >> (8 * p)) as u8;
            }
        }
        assert_eq!(_unzip_ints(&raw), want);
    }

    #[test]
    fn unzip_heights_wraps_past_0xffff() {
        let raw = [0x00, 0xFF, 0x02, 0x2B, 0x00, 0xFF, 0x00, 0x01];
        assert_eq!(_unzip_heights(&raw), [0, 0, 0xFF, 0xFF, 1, 0, 0x2C, 0x01]);
    }

    #[test]
    fn height_is_linear_between_grid_samples_and_clamps_outside_the_grid() {
        let n = 3i64;
        let mut heights = Vec::new();
        for iz in 0..n {
            for ix in 0..n {
                heights.extend_from_slice(&((100 * ix + 1000 * iz) as u16).to_le_bytes());
            }
        }
        let b = LevelBake { n, size: 2.0, height_base: 10.0, heights, ..Default::default() };
        assert!((b.height(-1.0, -1.0) - 10.0).abs() < 1e-9);
        assert!((b.height(-0.5, -1.0) - 10.5).abs() < 1e-9);
        assert!((b.height(-0.5, 0.0) - 20.5).abs() < 1e-9);
        assert!((b.height(-9.0, -9.0) - 10.0).abs() < 1e-9);
        assert!((b.height(9.0, 9.0) - 32.0).abs() < 1e-9);
    }

    fn with_rows(rows: &[Vec<i32>]) -> LevelBake {
        let mut b = LevelBake { vis_every: 1, vis_add_start: vec![0], vis_rem_start: vec![0], ..Default::default() };
        let mut prev: Vec<i32> = Vec::new();
        for (r, ids) in rows.iter().enumerate() {
            let base = if r as i64 % VIS_KEY != 0 { prev.clone() } else { Vec::new() };
            b.vis_rem.extend(base.iter().filter(|v| !ids.contains(v)));
            b.vis_add.extend(ids.iter().filter(|v| !base.contains(v)));
            b.vis_add_start.push(b.vis_add.len() as i32);
            b.vis_rem_start.push(b.vis_rem.len() as i32);
            prev = ids.clone();
        }
        b
    }

    #[test]
    fn a_road_too_short_for_a_row_of_its_own_uses_the_nearest_row_not_the_next_roads() {
        let mut b = with_rows(&vec![Vec::new(); 4]);
        b.vis_every = 4;
        b.sc = vec![0, 0, 0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3];
        b.sx = vec![0.0, 2.0, 4.0, 6.0, 8.0, 0.0, 0.0, 0.0, 900.0, 902.0, 904.0, 500.0, 502.0, 504.0];
        b.sz = vec![0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        assert_eq!(b.row_for_sample(3), 0, "the block's own row");
        assert_eq!(b.row_for_sample(6), 0, "no row on this road: the nearest one");
        assert_eq!(b.row_for_sample(11), 3, "a road's first samples use its first row");
    }

    #[test]
    fn decoded_row_steps_across_a_keyframe() {
        let rows: Vec<Vec<i32>> = (0..70).map(|r: i32| (r % 5..r % 5 + 3 + r % 4).collect()).collect();
        let b = with_rows(&rows);
        for r in [0usize, 1, 63, 64, 65, 69] {
            assert_eq!(b.decoded_row(r as i64), rows[r], "row {r}");
        }
        assert!(b.decoded_row(70).is_empty());
    }

    #[test]
    fn a_row_decoded_from_any_held_row_is_the_same_as_from_its_keyframe() {
        let rows: Vec<Vec<i32>> = (0..140).map(|r: i32| (r % 5..r % 5 + 3 + r % 4).collect()).collect();
        let b = with_rows(&rows);
        for held in 0..rows.len() {
            for r in 0..rows.len() {
                assert_eq!(b.decoded_row_from(held as i64, &rows[held], r as i64), rows[r], "row {r} from {held}");
            }
            assert!(b.decoded_row_from(held as i64, &rows[held], 140).is_empty());
            assert!(b.decoded_row_from(held as i64, &rows[held], -1).is_empty());
        }
        assert_eq!(b.decoded_row_from(-1, &[], 3), rows[3], "held off the road's rows");
    }

    #[test]
    fn a_row_ahead_of_the_held_one_reads_only_the_steps_between() {
        let mut b = with_rows(&[vec![1], vec![1, 2], vec![1, 2, 3]]);
        b.vis_add[0] = 99;
        assert_eq!(b.decoded_row_from(1, &[1, 2], 2), [1, 2, 3]);
    }

    #[test]
    fn trees_near_finds_them_across_tile_edges_and_past_the_level_edge() {
        let at = [[-90.0f32, -90.0], [-2.0, -50.0], [3.0, -50.0], [60.0, 60.0]];
        let mut b = LevelBake { size: 200.0, tree_tile_n: 2, tree_tile_first: vec![0, 2, 3, 3, 4], ..Default::default() };
        for [x, z] in at {
            Arc::make_mut(&mut b.tree_xf).extend([1.0, 0.0, 0.0, x, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, z]);
        }
        assert_eq!(b.trees_near(0.0, -50.0, 5.0), [1, 2]);
        assert_eq!(b.trees_near(0.0, -50.0, 2.5), [1]);
        assert_eq!(b.trees_near(-105.0, -90.0, 20.0), [0]);
        assert_eq!(b.trees_near(0.0, 0.0, 500.0), [0, 1, 2, 3]);
        assert!(LevelBake::default().trees_near(0.0, 0.0, 500.0).is_empty());
    }

    fn i32_planes(values: &[i32]) -> Vec<u8> {
        let count = values.len();
        let mut planes = vec![0u8; count * 4];
        let mut prev = 0i32;
        for (i, &v) in values.iter().enumerate() {
            let d = v.wrapping_sub(prev) as u32;
            prev = v;
            for p in 0..4 {
                planes[count * p + i] = (d >> (8 * p)) as u8;
            }
        }
        planes
    }

    fn bake_file(n: i64, heights: Vec<u8>, vis: &[(&str, Vec<i32>)]) -> Vec<u8> {
        bake_file_with_frame(n, heights, vis, vec![0; 16])
    }

    fn bake_file_with_frame(n: i64, heights: Vec<u8>, vis: &[(&str, Vec<i32>)], frame: Vec<u8>) -> Vec<u8> {
        let header = serde_json::json!({
            "kind": "level_bake", "VIS_KEY": VIS_KEY, "size": 2.0, "step": 1.0, "n": n,
            "height_base": 10.0, "frame_n": 2, "tree_tile_n": 1, "vis_every": 1,
            "tree_kinds": [], "spawn_nodes": [],
        });
        let sections: Vec<(&str, Vec<u8>, Value)> = BLOBS
            .iter()
            .map(|&name| {
                let raw = if name == "z_heights" {
                    heights.clone()
                } else if name == "z_frame" {
                    frame.clone()
                } else if let Some((_, values)) = vis.iter().find(|(s, _)| *s == name) {
                    i32_planes(values)
                } else if name == "z_tree_first" {
                    i32_planes(&[0, 0])
                } else {
                    Vec::new()
                };
                (name, container::zip(&raw), serde_json::json!({}))
            })
            .collect();
        container::write(header.as_object().unwrap().clone(), &sections)
    }

    #[test]
    fn load_needs_a_grid_of_at_least_two_by_two_with_every_height() {
        assert!(LevelBake::load(&bake_file(3, vec![0; 18], &[])).is_ok());
        assert!(LevelBake::load(&bake_file(3, vec![0; 17], &[])).is_err());
        assert!(LevelBake::load(&bake_file(1, vec![0; 2], &[])).is_err());
    }

    #[test]
    fn load_needs_a_road_frame_of_frame_n_squared_texels() {
        assert!(LevelBake::load(&bake_file_with_frame(3, vec![0; 18], &[], vec![0; 16])).is_ok());
        assert!(LevelBake::load(&bake_file_with_frame(3, vec![0; 18], &[], vec![0; 15])).is_err());
        assert!(LevelBake::load(&bake_file_with_frame(3, vec![0; 18], &[], Vec::new())).is_err());
    }

    #[test]
    fn load_rejects_visibility_offsets_that_do_not_fit_their_data() {
        let ok = [("z_vis_add_start", vec![0, 0]), ("z_vis_rem_start", vec![0, 0])];
        assert!(LevelBake::load(&bake_file(3, vec![0; 18], &ok)).is_ok());
        let uneven = [("z_vis_add_start", vec![0, 0]), ("z_vis_rem_start", vec![0])];
        assert!(LevelBake::load(&bake_file(3, vec![0; 18], &uneven)).is_err());
        let past_end = [("z_vis_add_start", vec![0, 2]), ("z_vis_rem_start", vec![0, 0])];
        assert!(LevelBake::load(&bake_file(3, vec![0; 18], &past_end)).is_err());
    }

    #[test]
    fn load_needs_a_tree_offset_for_every_tile_that_fits_the_trees() {
        let load = |first: Vec<i32>| LevelBake::load(&bake_file(3, vec![0; 18], &[("z_tree_first", first)]));
        assert!(load(vec![0, 0]).is_ok());
        assert!(load(vec![]).is_err());
        assert!(load(vec![0]).is_err());
        assert!(load(vec![0, 0, 0]).is_err());
        assert!(load(vec![0, 1]).is_err());
        assert!(load(vec![-1, 0]).is_err());
    }

    #[test]
    fn road_section_holds_whole_28_byte_samples() {
        assert!(LevelBake::default()._set("z_road", &[0u8; 56]).is_ok());
        assert!(LevelBake::default()._set("z_road", &[0u8; 27]).is_err());
        assert!(LevelBake::default()._set("z_road", &[0u8; 29]).is_err());
    }

    #[test]
    fn gravel_patch_with_an_impossible_point_count_is_an_error() {
        assert!(LevelBake::default()._set("z_patches", &1.0e30f32.to_le_bytes()).is_err());
    }

    #[test]
    fn plane_sections_hold_whole_values() {
        assert!(LevelBake::default()._set("z_heights", &[0u8; 4]).is_ok());
        assert!(LevelBake::default()._set("z_heights", &[0u8; 3]).is_err());
        assert!(LevelBake::default()._set("z_vis_add", &[0u8; 8]).is_ok());
        assert!(LevelBake::default()._set("z_vis_add", &[0u8; 6]).is_err());
        assert!(LevelBake::default()._set("z_trees", &[0u8; 8]).is_ok());
        assert!(LevelBake::default()._set("z_trees", &[0u8; 6]).is_err());
        assert!(LevelBake::default()._set("z_patches", &[0u8; 8]).is_ok());
        assert!(LevelBake::default()._set("z_patches", &[0u8; 6]).is_err());
    }
}
