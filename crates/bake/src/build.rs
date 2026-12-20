//! Builds a LevelBake from a level save (ground, scatter and trees), then writes it as a `.bake.bin`.

use crate::ground::{chains, parse_patches, parse_yards, Ground, Terrain};
use assets::bake::{LevelBake, VIS_KEY};
use assets::container;
use assets::level_json;
use level::lerpf;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

pub use level::key::BAKE_VERSION;
pub const FRAME_RANGE: f64 = 16.0;
pub const FRAME_CELL: f64 = 2.0;
pub const PATCH_HALF: f64 = 8.0;
pub const ALONG_PERIOD: f64 = 64.0;
pub const TREE_TILE_M: f64 = 100.0;
const STEP: f64 = 1.5;

const TREE_HEIGHT: [(&str, f64); 15] = [
    ("tree.png", 9.375), ("tree-greece.webp", 4.0), ("tree-taiga.webp", 22.5), ("tree-snow.webp", 12.9),
    ("tree-snow-laden.webp", 12.4), ("levels/trees/sitka_spruce.png", 22.0), ("levels/trees/young_spruce.png", 10.0),
    ("levels/trees/birch.png", 9.0), ("levels/trees/rowan.png", 5.0), ("levels/trees/alder.png", 9.0),
    ("levels/trees/scrub.png", 1.4), ("levels/trees/snow_laden_spruce.png", 18.0), ("levels/trees/snowy_young_spruce.png", 7.0),
    ("levels/trees/dusted_spruce.png", 20.0), ("levels/trees/snow_bowed_birch.png", 6.0),
];

fn par_rows<T: Send>(rows: usize, f: impl Fn(usize) -> Vec<T> + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut parts: Vec<(usize, Vec<T>)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let r = next.fetch_add(1, Ordering::Relaxed);
                        if r >= rows {
                            return mine;
                        }
                        mine.push((r, f(r)));
                    }
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    parts.sort_by_key(|p| p.0);
    parts.into_iter().flat_map(|p| p.1).collect()
}

fn round(v: f64) -> i64 {
    v.round() as i64
}

fn fposmod(x: f64, y: f64) -> f64 {
    let v = x % y;
    if (v < 0.0 && y > 0.0) || (v > 0.0 && y < 0.0) {
        v + y
    } else {
        v
    }
}

fn frame_texel(g: &Ground, x: f64, z: f64) -> [u8; 4] {
    let mut f = g.road_frame(x, z);
    let mut tarmac = g.roads.nearest(x, z).map_or(0.0, |n| n.tarmac as f64);
    let pad = g.roads.patch_at(x, z).map_or(f64::INFINITY, |p| p.signed_dist_m as f64);
    let edge = f.across_m.map_or(f64::INFINITY, |a| a.abs() as f64 - f.half_width_m as f64);
    if edge > 0.0 && pad < edge {
        f = level::RoadFrame { across_m: Some((PATCH_HALF + pad).max(0.0) as f32), half_width_m: PATCH_HALF as f32, along_m: 0.0, junction: 1.0 };
        tarmac = 0.0;
    }
    let across = f.across_m.map_or(FRAME_RANGE, |a| a as f64).clamp(-FRAME_RANGE, FRAME_RANGE);
    [
        round((across + FRAME_RANGE) / (2.0 * FRAME_RANGE) * 255.0) as u8,
        round((f.half_width_m as f64).clamp(0.0, FRAME_RANGE) / FRAME_RANGE * 255.0) as u8,
        round(fposmod(f.along_m as f64, ALONG_PERIOD) / ALONG_PERIOD * 255.0) as u8,
        (round((f.junction as f64).clamp(0.0, 1.0) * 15.0) | (round(tarmac.clamp(0.0, 1.0) * 15.0) << 4)) as u8,
    ]
}

fn texture_aspect(root: &Path, kind: &str) -> f64 {
    let path = if kind.contains('/') { root.join("tools").join(kind) } else { root.join("textures").join(kind) };
    let Ok(bytes) = std::fs::read(&path) else { return 1.0 };
    let dims = if bytes.starts_with(b"\x89PNG") && bytes.len() >= 24 {
        let be = |i: usize| u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
        Some((be(16), be(20)))
    } else {
        image_webp::WebPDecoder::new(std::io::Cursor::new(&bytes)).ok().map(|d| d.dimensions())
    };
    dims.map_or(1.0, |(w, h)| w as f64 / 6.0 / h as f64)
}

fn tree_height(kind: &str) -> Result<f64, String> {
    TREE_HEIGHT.iter().find(|(k, _)| *k == kind).map(|t| t.1).ok_or_else(|| format!("no height for tree kind {kind}"))
}

fn grid_height(b: &LevelBake, x: f64, z: f64) -> f64 {
    let n = b.n;
    let cell = b.size / (n - 1) as f64;
    let at = |ix: i64, iz: i64| {
        let i = ((iz.clamp(0, n - 1) * n + ix.clamp(0, n - 1)) * 2) as usize;
        b.height_base + u16::from_le_bytes([b.heights[i], b.heights[i + 1]]) as f64 / 100.0
    };
    let fc = ((x + b.size / 2.0) / cell).clamp(0.0, n as f64 - 1.0);
    let fr = ((z + b.size / 2.0) / cell).clamp(0.0, n as f64 - 1.0);
    let c = (fc as i64).min(n - 2);
    let r = (fr as i64).min(n - 2);
    let (u, v) = (fc - c as f64, fr - r as f64);
    lerpf(lerpf(at(c, r), at(c + 1, r), u), lerpf(at(c, r + 1), at(c + 1, r + 1), u), v)
}

fn tree_transform(rot_deg: f64, w: f64, h: f64, o: [f64; 3]) -> [f32; 12] {
    let angle = rot_deg.to_radians() as f32;
    let (c, s) = (angle.cos(), angle.sin());
    let (w, h) = (w as f32, h as f32);
    let rows = [[c * w, 0.0 * w, s * w], [0.0 * h, 1.0 * h, 0.0 * h], [(0.0 - s) * w, 0.0 * w, c * w]];
    let o = [o[0] as f32, o[1] as f32, o[2] as f32];
    [
        rows[0][0], rows[0][1], rows[0][2], o[0], rows[1][0], rows[1][1], rows[1][2], o[1], rows[2][0], rows[2][1], rows[2][2], o[2],
    ]
}

fn bake_trees(b: &mut LevelBake, d: &Value, root: &Path) -> Result<(), String> {
    let rows = level_json::decode_trees(d)?;
    let names: Vec<&str> = d["kinds"].as_array().ok_or("save has no kinds")?.iter().filter_map(Value::as_str).collect();
    b.tree_tile_n = (b.size / TREE_TILE_M).ceil() as i64;
    let tn = b.tree_tile_n;
    let mut aspect: Vec<f64> = Vec::new();
    let mut groups: std::collections::BTreeMap<i64, Vec<&[f64]>> = Default::default();
    for t in rows.chunks_exact(6) {
        let kind = *names.get(t[5] as usize).ok_or_else(|| format!("tree kind {} is not in the save's kinds", t[5]))?;
        let ki = match b.tree_kinds.iter().position(|k| k == kind) {
            Some(i) => i,
            None => {
                b.tree_kinds.push(kind.to_string());
                aspect.push(texture_aspect(root, kind));
                b.tree_kinds.len() - 1
            }
        };
        let half = b.size / 2.0;
        let tx = (((t[0] + half) / TREE_TILE_M).floor() as i64).clamp(0, tn - 1);
        let tz = (((t[1] + half) / TREE_TILE_M).floor() as i64).clamp(0, tn - 1);
        groups.entry((tz * tn + tx) * 256 + ki as i64).or_default().push(t);
    }
    let mut counts = vec![0i32; (tn * tn) as usize];
    for (key, list) in &groups {
        let ki = (key & 255) as usize;
        let h0 = tree_height(&b.tree_kinds[ki])?;
        for t in list {
            let h = h0 * t[4];
            let w = h0 * aspect[ki] * t[3];
            let oy = grid_height(b, t[0], t[1]) - 0.2;
            b.tree_xf.extend(tree_transform(t[2], w, h, [t[0], oy, t[1]]));
            b.tree_kind.push(ki as u8);
        }
        counts[(key >> 8) as usize] += list.len() as i32;
    }
    b.tree_tile_first = vec![0; counts.len() + 1];
    for i in 0..counts.len() {
        b.tree_tile_first[i + 1] = b.tree_tile_first[i] + counts[i];
    }
    Ok(())
}

pub fn bake(d: &Value, root: &Path, source_key: &str) -> Result<LevelBake, String> {
    let size = d["size"].as_f64().unwrap_or(600.0);
    let mut b = LevelBake { source_key: source_key.to_string(), size, step: STEP, ..Default::default() };
    b.n = (size / STEP).round() as i64 + 1;
    let hm = level_json::decode_height(d)?;
    let cs = chains(d);
    let t0 = std::time::Instant::now();
    let g = Ground::build(Terrain::new(size, hm), &cs, parse_patches(d), parse_yards(d));

    let n = b.n as usize;
    let spacing = size / (b.n - 1) as f64;
    eprintln!("Ground::build {:.1}s\nheights {n}x{n}", t0.elapsed().as_secs_f32());
    let t0 = std::time::Instant::now();
    let hs: Vec<f32> = par_rows(n, |r| (0..n).map(|c| g.ground(c as f64 * spacing - size / 2.0, r as f64 * spacing - size / 2.0) as f32).collect());
    b.height_base = hs.iter().fold(hs[0], |m, &h| m.min(h)) as f64;
    for &h in &hs {
        let v = round((h as f64 - b.height_base) * 100.0).clamp(0, 65535) as u16;
        b.heights.extend(v.to_le_bytes());
    }

    b.frame_n = (size / FRAME_CELL).round() as i64 + 1;
    let fnn = b.frame_n as usize;
    let fcell = size / (b.frame_n - 1) as f64;
    eprintln!("heights took {:.1}s\nframe {fnn}x{fnn}", t0.elapsed().as_secs_f32());
    let t0 = std::time::Instant::now();
    b.frame = par_rows(fnn, |r| {
        let mut row = Vec::with_capacity(fnn * 4);
        for c in 0..fnn {
            row.extend(frame_texel(&g, c as f64 * fcell - size / 2.0, r as f64 * fcell - size / 2.0));
        }
        row
    });

    let r = &g.roads;
    (b.sx, b.sz, b.sw, b.sh, b.sa, b.sc, b.st, b.patches) = (r.sx.clone(), r.sz.clone(), r.sw.clone(), r.sh.clone(), r.sa.clone(), r.sc.clone(), r.st.clone(), r.patches.clone());
    eprintln!("frame took {:.1}s", t0.elapsed().as_secs_f32());
    let t0 = std::time::Instant::now();
    bake_trees(&mut b, d, root)?;
    eprintln!("trees took {:.1}s", t0.elapsed().as_secs_f32());
    if let Some(c) = cs.first().filter(|c| c.len() >= 2) {
        b.spawn_nodes = vec![[c[0].x as f32 as f64, c[0].z as f32 as f64], [c[1].x as f32 as f64, c[1].z as f32 as f64]];
    }
    Ok(b)
}

pub fn set_visibility(b: &mut LevelBake, every: i64, rows: &[Vec<i32>]) {
    b.vis_every = every;
    b.vis_add_start = vec![0];
    b.vis_rem_start = vec![0];
    b.vis_add.clear();
    b.vis_rem.clear();
    let mut prev: Vec<i32> = Vec::new();
    for (r, ids) in rows.iter().enumerate() {
        let mut ids = ids.clone();
        ids.sort();
        let base: &[i32] = if r as i64 % VIS_KEY != 0 { &prev } else { &[] };
        let (mut i, mut j) = (0, 0);
        while i < base.len() || j < ids.len() {
            if j >= ids.len() || (i < base.len() && base[i] < ids[j]) {
                b.vis_rem.push(base[i]);
                i += 1;
            } else if i >= base.len() || ids[j] < base[i] {
                b.vis_add.push(ids[j]);
                j += 1;
            } else {
                i += 1;
                j += 1;
            }
        }
        b.vis_add_start.push(b.vis_add.len() as i32);
        b.vis_rem_start.push(b.vis_rem.len() as i32);
        prev = ids;
    }
}

fn zip_u16_planes(heights: &[u8]) -> Vec<u8> {
    let count = heights.len() / 2;
    let mut raw = vec![0u8; count * 2];
    let mut prev = 0u16;
    for i in 0..count {
        let v = u16::from_le_bytes([heights[i * 2], heights[i * 2 + 1]]);
        let d = v.wrapping_sub(prev);
        prev = v;
        raw[i] = d as u8;
        raw[count + i] = (d >> 8) as u8;
    }
    container::zip(&raw)
}

fn zip_i32_planes(a: &[i32]) -> Vec<u8> {
    let count = a.len();
    let mut raw = vec![0u8; count * 4];
    let mut prev = 0i32;
    for i in 0..count {
        let d = a[i].wrapping_sub(prev) as u32;
        prev = a[i];
        for p in 0..4 {
            raw[count * p + i] = (d >> (8 * p)) as u8;
        }
    }
    container::zip(&raw)
}

fn f32le(a: &[f32]) -> Vec<u8> {
    a.iter().flat_map(|v| v.to_le_bytes()).collect()
}

pub fn to_neutral(b: &LevelBake, neutral_key: &str) -> Vec<u8> {
    let mut road = f32le(&b.sx);
    for a in [&b.sz, &b.sw, &b.sh, &b.sa] {
        road.extend(f32le(a));
    }
    road.extend(b.sc.iter().flat_map(|v| v.to_le_bytes()));
    road.extend(f32le(&b.st));
    let mut flat = Vec::new();
    for poly in &b.patches {
        flat.push(poly.len() as f32);
        flat.extend(poly.iter().flatten());
    }
    let spawn: Vec<f64> = b.spawn_nodes.iter().flatten().copied().collect();
    let Value::Object(header): Value = json!({
        "kind": "level_bake", "bake_version": BAKE_VERSION, "source_key": b.source_key, "neutral_key": neutral_key,
        "size": b.size, "step": b.step, "n": b.n, "height_base": b.height_base, "frame_n": b.frame_n,
        "tree_tile_n": b.tree_tile_n, "vis_every": b.vis_every, "tree_kinds": b.tree_kinds, "spawn_nodes": spawn,
        "FRAME_RANGE": FRAME_RANGE, "FRAME_CELL": FRAME_CELL, "PATCH_HALF": PATCH_HALF, "ALONG_PERIOD": ALONG_PERIOD,
        "TREE_TILE_M": TREE_TILE_M, "VIS_KEY": VIS_KEY,
    }) else {
        unreachable!()
    };
    let raw = |e: &str| json!({ "encoding": e });
    let sections: Vec<(&str, Vec<u8>, Value)> = vec![
        ("z_heights", zip_u16_planes(&b.heights), raw("delta_u16_planes")),
        ("z_frame", container::zip(&b.frame), raw("raw")),
        ("z_road", container::zip(&road), raw("raw")),
        ("z_patches", container::zip(&f32le(&flat)), raw("raw")),
        ("z_trees", container::zip(&f32le(&b.tree_xf)), raw("raw")),
        ("z_tree_first", zip_i32_planes(&b.tree_tile_first), raw("delta_i32_planes")),
        ("z_tree_kind", container::zip(&b.tree_kind), raw("raw")),
        ("z_vis_add", zip_i32_planes(&b.vis_add), raw("delta_i32_planes")),
        ("z_vis_rem", zip_i32_planes(&b.vis_rem), raw("delta_i32_planes")),
        ("z_vis_add_start", zip_i32_planes(&b.vis_add_start), raw("delta_i32_planes")),
        ("z_vis_rem_start", zip_i32_planes(&b.vis_rem_start), raw("delta_i32_planes")),
    ];
    container::write(header, &sections)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_kind_missing_from_the_save_is_an_error() {
        let d = json!({"size": 200, "kinds": ["a.png"], "treesBin": "6AMAAECWAw=="});
        let mut b = LevelBake { size: 200.0, ..Default::default() };
        assert!(bake_trees(&mut b, &d, Path::new("/nonexistent")).is_err());
    }
}
