//! The tree textures: which sheets each season draws, padded and shrunk to share one array texture.

use assets::texture::Texture;
use render::batches::SHEET_LEVELS;

fn tree_source(kind: &str) -> String {
    if kind.contains('/') {
        format!("tools/{kind}")
    } else {
        format!("textures/{kind}")
    }
}

pub(super) fn sheet_source(kind: &str) -> String {
    match kind.strip_prefix("levels/trees/") {
        Some(name) => format!("tools/levels/trees/512/{name}"),
        None => tree_source(kind),
    }
}

fn tree_tint(kind: &str) -> [f32; 3] {
    match kind.rsplit('/').next().unwrap_or(kind) {
        "sitka_spruce.png" => [0.3, 0.38, 0.32],
        "young_spruce.png" => [0.34, 0.42, 0.34],
        "birch.png" | "rowan.png" => [0.82, 0.86, 0.72],
        "alder.png" => [0.8, 0.86, 0.72],
        "scrub.png" => [0.8, 0.85, 0.72],
        _ => [0.85, 0.85, 0.85],
    }
}

pub(super) fn tree_looks(layers: &[String], picked: &[usize], scales: &[f32]) -> Vec<([f32; 3], f32)> {
    picked.iter().zip(scales).map(|(&i, s)| (tree_tint(&layers[i]), *s)).collect()
}

pub(super) fn season_sheets(kinds: &[String], layers: &[String]) -> ([Vec<usize>; 2], [Vec<f32>; 2]) {
    let mut picked: [Vec<usize>; 2] = Default::default();
    let layer_of = [false, true].map(|snow| {
        let picked = &mut picked[snow as usize];
        kinds.iter().map(|k| {
            let kind = game::trees::snow_kind(k, snow);
            let i = layers.iter().position(|l| *l == kind).unwrap_or(0);
            let at = picked.iter().position(|&p| p == i).unwrap_or_else(|| {
                picked.push(i);
                picked.len() - 1
            });
            at as f32
        }).collect()
    });
    let most = picked[0].len().max(picked[1].len());
    for p in &mut picked {
        if let Some(&last) = p.last() {
            p.resize(most, last);
        }
    }
    (picked, layer_of)
}

pub(super) fn padded_sheets(sheets: &[Texture], picked: &[usize]) -> (Vec<[Texture; SHEET_LEVELS]>, Vec<f32>) {
    let size = |t: &Texture| (t.width as usize, t.height as usize);
    let step = 1 << (SHEET_LEVELS - 1);
    let h = sheets.iter().map(|t| size(t).1).max().unwrap_or(step).next_multiple_of(step);
    let w = sheets.iter().map(|t| size(t).0).max().unwrap_or(step).next_multiple_of(step);
    let out = picked.iter().map(|&i| {
        let t = &sheets[i];
        let (tw, th) = size(t);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            let src = y * th / h * tw * 4;
            px[y * w * 4..][..tw * 4].copy_from_slice(&t.pixels[src..src + tw * 4]);
        }
        let covered = px.chunks(4).filter(|p| p[3] >= 128).count() as f32 / (w * h) as f32;
        let mut shrunk = px.clone();
        std::array::from_fn(|n| {
            let (w, h) = (w >> n, h >> n);
            if n > 0 {
                shrunk = halved(&shrunk, w, h);
                px = shrunk.clone();
                keep_coverage(&mut px, covered);
            }
            Texture::rgba8(&t.source, w as _, h as _, px.clone())
        })
    });
    (out.collect(), picked.iter().map(|&i| size(&sheets[i]).0 as f32 / w as f32).collect())
}

fn halved(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let at = |dx: usize, dy: usize| &src[((y * 2 + dy) * w * 2 + x * 2 + dx) * 4..][..4];
            let block = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
            let alpha: u32 = block.iter().map(|p| p[3] as u32).sum();
            for c in 0..3 {
                out.push((block.iter().map(|p| p[c] as u32 * p[3] as u32).sum::<u32>() / alpha.max(1)) as u8);
            }
            out.push((alpha / 4) as u8);
        }
    }
    out
}

fn keep_coverage(px: &mut [u8], covered: f32) {
    let mut counts = [0usize; 256];
    px.chunks(4).for_each(|p| counts[p[3] as usize] += 1);
    let wanted = (covered * (px.len() / 4) as f32).round() as usize;
    let (mut cut, mut solid) = (256, 0);
    while cut > 1 && solid + counts[cut - 1] / 2 < wanted {
        cut -= 1;
        solid += counts[cut];
    }
    px.chunks_mut(4).for_each(|p| p[3] = if p[3] as usize >= cut { 255 } else { 0 });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheets_pad_to_one_size_and_report_their_share() {
        let a = Texture::rgba8("a", 2, 2, vec![255; 16]);
        let b = Texture::rgba8("b", 4, 4, vec![255; 64]);
        let (out, scales) = padded_sheets(&[a, b], &[0, 1]);
        assert!(out.iter().all(|t| (0..SHEET_LEVELS).all(|n| (t[n].width, t[n].height) == (32 >> n, 32 >> n))));
        assert_eq!(scales, [2.0 / 32.0, 4.0 / 32.0]);
        assert_eq!(out[0][0].pixels[8..16], [0; 8]);
    }

    #[test]
    fn one_picked_sheet_is_still_padded_to_the_widest() {
        let a = Texture::rgba8("a", 2, 2, vec![255; 16]);
        let b = Texture::rgba8("b", 64, 4, vec![255; 1024]);
        let (out, scales) = padded_sheets(&[a, b], &[0]);
        assert_eq!((out.len(), out[0][0].width), (1, 64));
        assert_eq!(scales, [2.0 / 64.0]);
    }

    #[test]
    fn each_season_holds_only_its_own_tree_sheets() {
        let layers = ["birch.png", "snow_bowed_birch.png", "tree.png"].map(String::from);
        let kinds = [layers[0].clone(), layers[2].clone()];
        let (picked, layer_of) = season_sheets(&kinds, &layers);
        assert_eq!(picked, [vec![0, 2], vec![1, 2]]);
        assert_eq!(layer_of, [vec![0.0, 1.0], vec![0.0, 1.0]]);
    }

    #[test]
    fn shrunk_sheets_keep_their_coverage() {
        let px: Vec<u8> = (0..64 * 64).flat_map(|i| [9, 9, 9, if i % 2 == 0 { 255 } else { 0 }]).collect();
        let mut small = halved(&px, 32, 32);
        small.chunks_mut(4).enumerate().for_each(|(i, p)| p[3] = (i % 100) as u8);
        keep_coverage(&mut small, 0.5);
        let covered = small.chunks(4).filter(|p| p[3] == 255).count() as f32 / (32.0 * 32.0);
        assert!((covered - 0.5).abs() < 0.02, "{covered}");
        assert_eq!(small[0..3], [9, 9, 9]);
    }
}
