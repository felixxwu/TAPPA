//! Text sizes from the font's own metrics: Godot's rasterised Jersey 10 at 18 and 36 px, other multiples scaled from 18.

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
    big_glyphs: HashMap<u32, Glyph>,
    icons: HashMap<String, [f32; 4]>,
    pub atlas: Atlas,
}

/// The 18 px and 36 px glyph atlases (stacked) plus icons, one coverage byte per pixel.
#[derive(Clone, Default)]
pub struct Atlas {
    pub width: u32,
    pub height: u32,
    pub coverage: Vec<u8>,
}

impl FontMetrics {
    /// Appends an icon's alpha (`w` x `h`, one byte per pixel) under the glyph atlas so it draws from the same texture; call before the atlas is uploaded.
    pub fn add_icon(&mut self, name: &str, w: u32, h: u32, alpha: &[u8]) {
        let a = &mut self.atlas;
        let w = w.min(a.width);
        let y = a.height;
        for row in alpha.chunks(w as usize).take(h as usize) {
            let mut line = row.to_vec();
            line.resize(a.width as usize, 0);
            a.coverage.extend(line);
        }
        a.height += h;
        self.icons.insert(name.to_string(), [0.0, y as f32, w as f32, h as f32]);
    }

    /// An icon's x, y, w, h in atlas texels.
    pub fn icon(&self, name: &str) -> Option<[f32; 4]> {
        self.icons.get(name).copied()
    }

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
        let mut coverage = Vec::new();
        let atlas_w = tex.width.max(512) as usize;
        let mut push = |raw: &[u8], w: usize, bpp: usize| {
            for row in raw.chunks(w * bpp) {
                let mut line: Vec<u8> = row.chunks(bpp).map(|p| p[bpp - 1]).collect();
                line.resize(atlas_w, 0);
                coverage.extend(line);
            }
        };
        push(&raw, w, bpp);
        let mut big_glyphs = HashMap::new();
        if let (Some(big), Some(raw36)) = (font.sizes.get(&36), font.atlas(36, 0)) {
            if let Some(t) = big.textures.first() {
                let (bw, bh) = (t.width as usize, t.height as usize);
                let bbpp = raw36.len() / (bw * bh).max(1);
                big_glyphs = big.glyphs.iter().map(|g| (g[0] as u32, { let mut g = *g; g[8] += h as f64; g })).collect();
                push(&raw36, bw, bbpp);
            }
        }
        let rows = (coverage.len() / atlas_w) as u32;
        Ok(FontMetrics { sizes, glyphs, big_glyphs, icons: HashMap::new(), atlas: Atlas { width: atlas_w as u32, height: rows, coverage } })
    }

    fn size(&self, mult: u32) -> Size2<'_> {
        match self.sizes.get(&(18 * mult)) {
            Some(s) => Size2 { s, k: 1.0 },
            None => match self.sizes.get(&36).filter(|_| mult % 2 == 0) {
                Some(s) => Size2 { s, k: mult as f32 / 2.0 },
                None => Size2 { s: &self.sizes[&18], k: mult as f32 },
            },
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

    /// The glyph row for `c` at `mult` and the scale to draw it at: the rasterised 36 px glyph for even multiples (scaled beyond 2x), else the 18 px one scaled.
    pub fn glyph(&self, c: char, mult: u32) -> Option<(&Glyph, f32)> {
        if mult % 2 == 0 {
            if let Some(g) = self.big_glyphs.get(&(c as u32)) {
                return Some((g, mult as f32 / 2.0));
            }
        }
        self.glyphs.get(&(c as u32)).map(|g| (g, mult as f32))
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
    FontMetrics { sizes, glyphs, big_glyphs: HashMap::new(), icons: HashMap::new(), atlas: Atlas { width: 1, height: 1, coverage: vec![255] } }
}
