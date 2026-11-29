//! Text sizes from the font's own metrics: Godot's rasterised Jersey 10 at 18 px, scaled by whole multiples.

use assets::font::{Font, Glyph};
use std::collections::{BTreeMap, HashMap};

struct Size {
    ascent: f32,
    descent: f32,
    advance: HashMap<u32, f32>,
}

pub struct FontMetrics {
    sizes: BTreeMap<u32, Size>,
    glyphs: HashMap<u32, Glyph>,
    pub atlas: Atlas,
}

/// The 18 px glyph atlas as one coverage byte per pixel; every size is drawn from it, scaled up.
#[derive(Clone, Default)]
pub struct Atlas {
    pub width: u32,
    pub height: u32,
    pub coverage: Vec<u8>,
}

impl FontMetrics {
    pub fn from_font(font: &Font) -> Result<FontMetrics, String> {
        let mut sizes = BTreeMap::new();
        for (k, d) in &font.sizes {
            let advance = d.glyphs.iter().map(|g| (g[0] as u32, g[1] as f32)).collect();
            sizes.insert(*k, Size { ascent: d.ascent as f32, descent: d.descent as f32, advance });
        }
        let base = font.sizes.get(&18).ok_or("font has no 18 px size")?;
        let glyphs = base.glyphs.iter().map(|g| (g[0] as u32, *g)).collect();
        let tex = base.textures.first().ok_or("18 px size has no atlas")?;
        let raw = font.atlas(18, 0).ok_or("18 px atlas section missing")?;
        let (w, h) = (tex.width as usize, tex.height as usize);
        let bpp = raw.len() / (w * h).max(1);
        if bpp == 0 {
            return Err("18 px atlas is smaller than its size".into());
        }
        let coverage = raw.chunks(bpp).map(|p| p[bpp - 1]).collect();
        Ok(FontMetrics { sizes, glyphs, atlas: Atlas { width: w as u32, height: h as u32, coverage } })
    }

    fn size(&self, mult: u32) -> Size2<'_> {
        match self.sizes.get(&(18 * mult)) {
            Some(s) => Size2 { s, k: 1.0 },
            None => Size2 { s: &self.sizes[&18], k: mult as f32 },
        }
    }

    pub fn ascent(&self, mult: u32) -> f32 {
        let z = self.size(mult);
        z.s.ascent * z.k
    }

    pub fn height(&self, mult: u32) -> f32 {
        let z = self.size(mult);
        (z.s.ascent + z.s.descent) * z.k
    }

    pub fn advance(&self, c: char, mult: u32) -> f32 {
        let z = self.size(mult);
        z.s.advance.get(&(c as u32)).copied().unwrap_or(0.0) * z.k
    }

    /// Width of one line (no kerning).
    pub fn width(&self, text: &str, mult: u32) -> f32 {
        text.chars().map(|c| self.advance(c, mult)).sum()
    }

    /// The 18 px glyph row for `c`, if the font has it.
    pub fn glyph(&self, c: char) -> Option<&Glyph> {
        self.glyphs.get(&(c as u32))
    }

    /// Lines of `text` broken at spaces so none is wider than `wrap_width` (a single long word keeps its own line); `\n` breaks too.
    pub fn wrap(&self, text: &str, mult: u32, wrap_width: f32) -> Vec<String> {
        let mut out = Vec::new();
        for para in text.split('\n') {
            let mut line = String::new();
            for word in para.split(' ') {
                let tried = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if !line.is_empty() && self.width(&tried, mult) > wrap_width {
                    out.push(std::mem::replace(&mut line, word.to_string()));
                } else {
                    line = tried;
                }
            }
            out.push(line);
        }
        out
    }

    /// Height of wrapped text with `line_spacing` between lines.
    pub fn wrapped_height(&self, text: &str, mult: u32, wrap_width: f32, line_spacing: f32) -> f32 {
        let n = self.wrap(text, mult, wrap_width).len() as f32;
        n * self.height(mult) + (n - 1.0) * line_spacing
    }
}

struct Size2<'a> {
    s: &'a Size,
    k: f32,
}

/// A hand-made font for tests: every char `advance` wide, 15 up and 5 down at 18 px.
pub fn test_font(advance: f32) -> FontMetrics {
    let mut advances = HashMap::new();
    let mut glyphs = HashMap::new();
    for c in 32u32..127 {
        advances.insert(c, advance);
        glyphs.insert(c, [c as f64, advance as f64, 19.0, 0.0, -11.0, advance as f64 - 1.0, 12.0, 0.0, 0.0, advance as f64 - 1.0, 12.0, 0.0]);
    }
    let mut sizes = BTreeMap::new();
    sizes.insert(18, Size { ascent: 15.0, descent: 5.0, advance: advances });
    FontMetrics { sizes, glyphs, atlas: Atlas { width: 1, height: 1, coverage: vec![255] } }
}
