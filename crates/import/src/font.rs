//! The font importer: rasterises the TTF into 1-bit glyph atlases (white luminance, alpha coverage) at the UI's sizes, packed in rows.

use crate::out::Section;
use ab_glyph::{point, Font, FontRef, Glyph, PxScale, ScaleFont};
use serde_json::{json, Map, Value};

const SIZES: [u32; 2] = [18, 36];
const GLYPH_EXTRA: [u32; 2] = [0x2014, 0x2026];

struct Placed {
    row: [f64; 12],
    pixels: Vec<u8>,
    w: usize,
    h: usize,
}

pub fn import(ttf: &[u8]) -> Result<(Map<String, Value>, Vec<Section>), String> {
    let font = FontRef::try_from_slice(ttf).map_err(|e| e.to_string())?;
    let mut sizes = Map::new();
    let mut sections = vec![Section::new("ttf", "u8", ttf.to_vec())];
    for size in SIZES {
        let (data, atlas, side) = rasterise(&font, size)?;
        sections.push(Section::new(&format!("atlas.{size}.0"), "u8", atlas));
        sizes.insert(size.to_string(), json!({
            "ascent": data.0, "descent": data.1,
            "glyphs": data.2, "textures": [{"width": side, "height": side, "format": "LA8"}],
        }));
    }
    let mut header = Map::new();
    header.insert("sizes".into(), Value::Object(sizes));
    Ok((header, sections))
}

fn rasterise(font: &FontRef, size: u32) -> Result<((f64, f64, Vec<[f64; 12]>), Vec<u8>, usize), String> {
    let upm = font.units_per_em().ok_or("font has no units per em")?;
    let scale = PxScale::from(size as f32 * font.height_unscaled() / upm);
    let scaled = font.as_scaled(scale);
    let (ascent, descent) = (scaled.ascent().ceil() as f64, (-scaled.descent()).round() as f64);
    let mut glyphs = Vec::new();
    for cp in (0x20..=0xFFu32).chain(GLYPH_EXTRA) {
        let id = font.glyph_id(char::from_u32(cp).ok_or("bad codepoint")?);
        if id.0 == 0 {
            continue;
        }
        let advance = scaled.h_advance(id).round() as f64;
        let (mut left, mut top, mut w, mut h, mut pixels) = (0, -1, 1usize, 1usize, vec![0u8]);
        if let Some(o) = font.outline_glyph(Glyph { id, scale, position: point(0.0, 0.0) }) {
            let b = o.px_bounds();
            (left, top, w, h) = (b.min.x as i32, b.min.y as i32, b.width() as usize, b.height() as usize);
            pixels = vec![0u8; w * h];
            o.draw(|x, y, c| pixels[y as usize * w + x as usize] = if c >= 0.5 { 255 } else { 0 });
        }
        let row = [cp as f64, advance, ascent + descent, (left - 1) as f64, (top - 1) as f64, (w + 2) as f64, (h + 2) as f64, 0.0, 0.0, (w + 2) as f64, (h + 2) as f64, 0.0];
        glyphs.push(Placed { row, pixels, w, h });
    }
    let side = pack(&mut glyphs, 256);
    let mut atlas = vec![0u8; side * side * 2];
    for g in &glyphs {
        let (x0, y0) = (g.row[7] as usize, g.row[8] as usize);
        for y in 0..g.h + 2 {
            for x in 0..g.w + 2 {
                let i = ((y0 + y) * side + x0 + x) * 2;
                atlas[i] = 255;
                if (1..=g.h).contains(&y) && (1..=g.w).contains(&x) {
                    atlas[i + 1] = g.pixels[(y - 1) * g.w + x - 1];
                }
            }
        }
    }
    Ok(((ascent, descent, glyphs.into_iter().map(|g| g.row).collect()), atlas, side))
}

fn pack(glyphs: &mut [Placed], start: usize) -> usize {
    let mut side = start;
    loop {
        let (mut x, mut y, mut shelf) = (1usize, 1usize, 0usize);
        let mut fits = true;
        for g in glyphs.iter_mut() {
            let (w, h) = (g.w + 2, g.h + 2);
            if x + w + 1 > side {
                (x, y, shelf) = (1, y + shelf + 1, 0);
            }
            if y + h + 1 > side || w + 2 > side {
                fits = false;
                break;
            }
            g.row[7] = x as f64;
            g.row[8] = y as f64;
            x += w + 1;
            shelf = shelf.max(h);
        }
        if fits {
            return side;
        }
        side *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(w: usize, h: usize) -> Placed {
        Placed { row: [0.0; 12], pixels: vec![0; w * h], w, h }
    }

    #[test]
    fn packed_rectangles_stay_inside_and_never_overlap() {
        let mut g: Vec<Placed> = (0..200).map(|i| placed(5 + i % 7, 6 + i % 5)).collect();
        let side = pack(&mut g, 64);
        let rects: Vec<(usize, usize, usize, usize)> = g.iter().map(|g| (g.row[7] as usize, g.row[8] as usize, g.w + 2, g.h + 2)).collect();
        for (i, a) in rects.iter().enumerate() {
            assert!(a.0 + a.2 <= side && a.1 + a.3 <= side);
            for b in &rects[i + 1..] {
                assert!(a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0 || a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1);
            }
        }
    }

    fn game_text(dir: &std::path::Path, out: &mut String) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                game_text(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs" || x == "json") {
                out.push_str(&std::fs::read_to_string(&p).unwrap());
            }
        }
    }

    #[test]
    fn every_special_character_in_the_games_text_is_in_the_font() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut text = String::new();
        for dir in ["crates/game/src", "crates/ui/src", "crates/app/src", "config/catalogue"] {
            game_text(&root.join(dir), &mut text);
        }
        let escaped = text.split("\\u{").skip(1).filter_map(|s| char::from_u32(u32::from_str_radix(s.split('}').next()?, 16).ok()?));
        let used: std::collections::BTreeSet<char> = text.chars().chain(escaped).filter(|c| *c > '~' && !c.is_control()).collect();
        let (sizes, _) = import(&std::fs::read(root.join("fonts/Jersey10.ttf")).unwrap()).unwrap();
        for size in SIZES {
            let glyphs = sizes["sizes"][size.to_string()]["glyphs"].as_array().unwrap();
            let missing: Vec<char> = used.iter().copied().filter(|c| !glyphs.iter().any(|g| g[0].as_f64() == Some(*c as u32 as f64))).collect();
            assert!(missing.is_empty(), "{size} px font would draw nothing for {missing:?}: add them to GLYPH_EXTRA");
        }
    }
}
