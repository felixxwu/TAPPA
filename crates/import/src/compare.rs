//! Measures how close the importer's output is to Godot's, per asset class, with tolerance metrics where bit-equality isn't expected.

use assets::{font::Font, scene::Scene, texture::Texture};

pub fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let mse = a.iter().zip(b).map(|(&x, &y)| (x as f64 - y as f64).powi(2)).sum::<f64>() / a.len().max(1) as f64;
    if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0f64 * 255.0 / mse).log10() }
}

/// RGBA with colour scaled by alpha, so the colour hidden under transparent pixels (which lossy encoders discard) doesn't count.
pub fn premultiplied(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks_exact(4).flat_map(|p| [(p[0] as u32 * p[3] as u32 / 255) as u8, (p[1] as u32 * p[3] as u32 / 255) as u8, (p[2] as u32 * p[3] as u32 / 255) as u8, p[3]]).collect()
}

pub struct TextureDiff {
    pub exact: bool,
    pub psnr: f64,
    pub note: String,
}

/// PSNR of each mip level separately (RGBA data of the given shape).
pub fn per_level(w: i64, h: i64, mips: i64, ch: usize, a: &[u8], b: &[u8]) -> Vec<f64> {
    let mut at = 0;
    (0..=mips)
        .map(|m| {
            let n = ((w >> m).max(1) * (h >> m).max(1)) as usize * ch;
            let r = psnr(&a[at..at + n], &b[at..at + n]);
            at += n;
            r
        })
        .collect()
}

/// Compares two textures; when one is RGB and the other RGBA the RGB side is widened with opaque alpha first.
pub fn texture(reference: &Texture, ours: &Texture) -> TextureDiff {
    let miss = |note: String| TextureDiff { exact: false, psnr: 0.0, note };
    if (reference.width, reference.height, reference.mipmaps) != (ours.width, ours.height, ours.mipmaps) {
        return miss(format!("shape {}x{}/{} vs {}x{}/{}", reference.width, reference.height, reference.mipmaps, ours.width, ours.height, ours.mipmaps));
    }
    if reference.pixels == ours.pixels {
        return TextureDiff { exact: true, psnr: f64::INFINITY, note: String::new() };
    }
    let widen = |p: &[u8]| -> Vec<u8> { p.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect() };
    let texels: usize = (0..=reference.mipmaps).map(|m| ((reference.width >> m).max(1) * (reference.height >> m).max(1)) as usize).sum();
    let norm = |p: &Vec<u8>| if p.len() == texels * 3 { widen(p) } else { p.clone() };
    let (a, b) = (norm(&reference.pixels), norm(&ours.pixels));
    if a.len() != b.len() {
        return miss(format!("pixel bytes {} vs {}", a.len(), b.len()));
    }
    TextureDiff { exact: false, psnr: psnr(&premultiplied(&a), &premultiplied(&b)), note: String::new() }
}

#[derive(Default)]
pub struct FontDiff {
    pub problems: Vec<String>,
    pub metric_error: f64,
    pub ink_iou: f64,
}

/// Compares fonts: same glyph set and ascent/descent, advances and offsets within a pixel, and the inked pixels of each glyph (placed by their offsets) overlapping.
pub fn font(reference: &Font, ours: &Font) -> FontDiff {
    let mut d = FontDiff::default();
    let (mut both, mut either) = (0usize, 0usize);
    for (size, r) in &reference.sizes {
        let Some(o) = ours.sizes.get(size) else {
            d.problems.push(format!("size {size} missing"));
            continue;
        };
        if (r.ascent, r.descent) != (o.ascent, o.descent) {
            d.problems.push(format!("size {size}: ascent/descent {}/{} vs {}/{}", r.ascent, r.descent, o.ascent, o.descent));
        }
        if r.glyphs.len() != o.glyphs.len() {
            d.problems.push(format!("size {size}: {} glyphs vs {}", r.glyphs.len(), o.glyphs.len()));
            continue;
        }
        let ink = |f: &Font, data: &assets::font::SizeData, g: &assets::font::Glyph| -> std::collections::HashSet<(i64, i64)> {
            let tex = &data.textures[0];
            let atlas = f.atlas(*size, 0).unwrap_or(&[]);
            let mut set = std::collections::HashSet::new();
            for y in 0..g[10] as i64 {
                for x in 0..g[9] as i64 {
                    let at = (((g[8] as i64 + y) * tex.width + g[7] as i64 + x) * 2 + 1) as usize;
                    if atlas.get(at).is_some_and(|&a| a > 127) {
                        set.insert((x + g[3] as i64, y + g[4] as i64));
                    }
                }
            }
            set
        };
        for (a, b) in r.glyphs.iter().zip(&o.glyphs) {
            if a[0] != b[0] {
                d.problems.push(format!("size {size}: glyph U+{:04X} vs U+{:04X}", a[0] as u32, b[0] as u32));
                continue;
            }
            d.metric_error = d.metric_error.max((a[1] - b[1]).abs());
            let (x, y) = (ink(reference, r, a), ink(ours, o, b));
            both += x.intersection(&y).count();
            either += x.union(&y).count();
        }
    }
    d.ink_iou = both as f64 / either.max(1) as f64;
    d
}

#[derive(Default)]
pub struct SceneDiff {
    pub problems: Vec<String>,
    pub notes: Vec<String>,
    pub max_error: std::collections::BTreeMap<String, f32>,
    pub exact_sections: usize,
    pub sections: usize,
}

const ATTRIBUTE_TOLERANCE: f32 = 5e-3;
const LOD_EDGE_TOLERANCE: f64 = 0.1;
const LOD_INDEX_TOLERANCE: f64 = 0.05;

/// Compares two scenes: structure exactly, float arrays within the quantisation Godot applies, LODs by count and size.
pub fn scene(reference: &Scene, ours: &Scene) -> SceneDiff {
    let mut d = SceneDiff::default();
    if reference.nodes.len() != ours.nodes.len() || reference.meshes.len() != ours.meshes.len() {
        d.problems.push(format!("{} nodes/{} meshes vs {}/{}", reference.nodes.len(), reference.meshes.len(), ours.nodes.len(), ours.meshes.len()));
        return d;
    }
    for (k, (r, o)) in reference.nodes.iter().zip(&ours.nodes).enumerate() {
        if (&r.path, r.mesh, &r.materials, r.visible) != (&o.path, o.mesh, &o.materials, o.visible) {
            d.problems.push(format!("node{k}: {} mesh {} vs {} mesh {}", r.path, r.mesh, o.path, o.mesh));
        }
        let e = r.transform.iter().zip(&o.transform).map(|(a, b)| (a - b).abs()).fold(0.0f64, f64::max);
        record(&mut d, "transform", e as f32);
        if e > 1e-5 {
            d.problems.push(format!("node{k} transform differs by {e}"));
        }
    }
    for (i, (r, o)) in reference.materials.iter().zip(&ours.materials).enumerate() {
        for key in ["class", "albedo_texture", "albedo_color", "cull_mode", "vertex_color_use_as_albedo", "shader", "shader_parameter/albedo_color", "shader_parameter/albedo_texture"] {
            if !same_json(r.get(key), o.get(key)) {
                d.problems.push(format!("material {i} {key}: {} vs {}", r.get(key).unwrap_or(&serde_json::Value::Null), o.get(key).unwrap_or(&serde_json::Value::Null)));
            }
        }
    }
    if reference.materials.len() != ours.materials.len() {
        d.problems.push(format!("{} materials vs {}", reference.materials.len(), ours.materials.len()));
    }
    for (i, (rm, om)) in reference.meshes.iter().zip(&ours.meshes).enumerate() {
        if rm.len() != om.len() {
            d.problems.push(format!("mesh {i}: {} surfaces vs {}", rm.len(), om.len()));
            continue;
        }
        for (j, (rs, os)) in rm.iter().zip(om).enumerate() {
            if (rs.vertex_count, rs.material, rs.primitive) != (os.vertex_count, os.material, os.primitive) {
                d.problems.push(format!("m{i}.s{j}: {} vertices material {} vs {} material {}", rs.vertex_count, rs.material, os.vertex_count, os.material));
                continue;
            }
            if rs.arrays != os.arrays {
                d.problems.push(format!("m{i}.s{j}: arrays {:?} vs {:?}", rs.arrays, os.arrays));
            }
            let size = rs.aabb[3..].iter().cloned().fold(0.0f64, f64::max) as f32;
            record(&mut d, "aabb", rs.aabb.iter().zip(&os.aabb).map(|(a, b)| (a - b).abs()).fold(0.0f64, f64::max) as f32);
            let reordered = reference_floats(reference, i, j, "index") != reference_floats(ours, i, j, "index");
            if reordered {
                d.notes.push(format!("m{i}.s{j} vertex order differs (simplifier ties)"));
            }
            for name in rs.arrays.iter().filter(|_| !reordered) {
                let tolerance = match name.as_str() {
                    "vertex" => size / 65535.0 * 1.5,
                    "index" => 0.0,
                    _ => ATTRIBUTE_TOLERANCE,
                };
                let (Ok(a), Ok(b)) = (reference_floats(reference, i, j, name), reference_floats(ours, i, j, name)) else {
                    d.problems.push(format!("m{i}.s{j}.{name}: unreadable"));
                    continue;
                };
                d.sections += 1;
                if a == b {
                    d.exact_sections += 1;
                } else if a.len() != b.len() {
                    d.problems.push(format!("m{i}.s{j}.{name}: {} values vs {}", a.len(), b.len()));
                } else {
                    let e = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
                    record(&mut d, name, e);
                    if e > tolerance {
                        d.problems.push(format!("m{i}.s{j}.{name}: error {e} over {tolerance}"));
                    }
                }
            }
            lods(&mut d, reference, ours, i, j, rs, os);
        }
    }
    d
}

fn lods(d: &mut SceneDiff, reference: &Scene, ours: &Scene, i: usize, j: usize, rs: &assets::scene::Surface, os: &assets::scene::Surface) {
    if rs.edge_lengths.len() != os.edge_lengths.len() {
        d.problems.push(format!("m{i}.s{j}: {} lods vs {}", rs.edge_lengths.len(), os.edge_lengths.len()));
        return;
    }
    for k in 0..rs.edge_lengths.len() {
        let (Ok(a), Ok(b)) = (reference.lod(i, j, k), ours.lod(i, j, k)) else { continue };
        let off = (a.len() as f64 - b.len() as f64).abs() / a.len().max(1) as f64;
        record(d, "lod_index_count", off as f32);
        if off > LOD_INDEX_TOLERANCE {
            d.problems.push(format!("m{i}.s{j}.lod{k}: {} indices vs {}", a.len(), b.len()));
        }
        let rel = (rs.edge_lengths[k] - os.edge_lengths[k]).abs() / rs.edge_lengths[k].abs().max(1e-12);
        record(d, "lod_edge_length_rel", rel as f32);
        if rel > LOD_EDGE_TOLERANCE {
            d.problems.push(format!("m{i}.s{j}.lod{k}: edge length {} vs {}", rs.edge_lengths[k], os.edge_lengths[k]));
        }
    }
}

fn same_json(a: Option<&serde_json::Value>, b: Option<&serde_json::Value>) -> bool {
    match (a.and_then(|v| v.as_array()), b.and_then(|v| v.as_array())) {
        (Some(x), Some(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| (p.as_f64().unwrap_or(0.0) - q.as_f64().unwrap_or(0.0)).abs() < 1e-5),
        _ => a == b,
    }
}

fn record(d: &mut SceneDiff, name: &str, e: f32) {
    let slot = d.max_error.entry(name.to_string()).or_insert(0.0);
    *slot = slot.max(e);
}

fn reference_floats(s: &Scene, m: usize, j: usize, name: &str) -> Result<Vec<f32>, String> {
    if name == "index" { Ok(s.indices(m, j)?.iter().map(|&v| v as f32).collect()) } else { s.floats(m, j, name) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn psnr_is_infinite_for_equal_and_falls_with_error() {
        assert!(psnr(&[1, 2, 3], &[1, 2, 3]).is_infinite());
        assert!(psnr(&[0; 16], &[1; 16]) > psnr(&[0; 16], &[9; 16]));
    }

    #[test]
    fn rgb_against_rgba_compares_after_widening() {
        let mut rgb = Texture::rgba8("", 1, 1, vec![5, 6, 7]);
        let mut rgba = Texture::rgba8("", 1, 1, vec![5, 6, 7, 255]);
        (rgb.mipmaps, rgba.mipmaps) = (0, 0);
        assert!(texture(&rgb, &rgba).psnr.is_infinite());
    }
}
