//! A texture read from its neutral `.tapn`: decoded pixels of every mip, plus the GPU block data as imported.

use crate::manifest::line_int;
use crate::neutral::{int, open, section, section_lines, Sections};

#[derive(Default, Debug, Clone)]
pub struct Texture {
    pub source: String,
    pub width: i64,
    pub height: i64,
    pub mipmaps: i64,
    pub format: String,
    pub pixels: Vec<u8>,
    pub blocks: Vec<(String, Vec<u8>)>,
    sections: Sections,
}

impl Texture {
    /// A texture built in memory (the road frame, a padded tree sheet), single mip.
    pub fn rgba8(source: &str, width: i64, height: i64, pixels: Vec<u8>) -> Texture {
        Texture { source: source.to_string(), width, height, mipmaps: 1, format: "rgba8".into(), pixels, ..Default::default() }
    }

    pub fn load(bytes: &[u8]) -> Result<Texture, String> {
        let (h, sections) = open(bytes, "texture")?;
        let (width, height, mipmaps) = (int(&h, "width")?, int(&h, "height")?, int(&h, "mipmaps")?);
        let pixels = match sections.iter().find(|(n, _)| n == "webp") {
            Some((_, webp)) => unpack_webp(webp, mipmaps)?,
            None => section(&sections, "pixels")?.to_vec(),
        };
        let blocks = sections.iter().filter(|(n, _)| n.starts_with("blocks.")).cloned().collect();
        Ok(Texture {
            source: h["source"].as_str().unwrap_or("").to_string(),
            width,
            height,
            mipmaps,
            format: h["format"].as_str().unwrap_or("").to_string(),
            pixels,
            blocks,
            sections,
        })
    }

    /// NeutralAssets.texture's lines: width, height, mipmaps and every section.
    pub fn manifest(&self, file: &str) -> Vec<String> {
        let mut out = vec![line_int(file, "width", self.width), line_int(file, "height", self.height), line_int(file, "mipmaps", self.mipmaps)];
        out.extend(section_lines(file, &self.sections));
        out
    }
}

/// A shipped texture holds only its base level as lossy WebP (`pack_textures`); the mip chain is rebuilt here.
fn unpack_webp(webp: &[u8], mipmaps: i64) -> Result<Vec<u8>, String> {
    let mut dec = image_webp::WebPDecoder::new(std::io::Cursor::new(webp)).map_err(|e| e.to_string())?;
    let (w, h) = dec.dimensions();
    let ch = if dec.has_alpha() { 4 } else { 3 };
    let mut data = vec![0; dec.output_buffer_size().ok_or("webp too large")?];
    dec.read_image(&mut data).map_err(|e| e.to_string())?;
    Ok(if mipmaps > 0 { mip_chain(&data, w as usize, h as usize, ch) } else { data })
}

pub fn mip_count(w: usize, h: usize) -> usize {
    let (mut w, mut h, mut n) = (w, h, 0);
    while w > 1 || h > 1 {
        w = (w >> 1).max(1);
        h = (h >> 1).max(1);
        n += 1;
    }
    n
}

/// Image::generate_mipmaps: each level is the 2x2 box average of the one above (integer shift, no rounding), levels laid end to end, largest first.
pub fn mip_chain(base: &[u8], w: usize, h: usize, ch: usize) -> Vec<u8> {
    let mut out = base.to_vec();
    let (mut pw, mut ph) = (w, h);
    let mut start = 0;
    for _ in 0..mip_count(w, h) {
        let (dw, dh) = ((pw >> 1).max(1), (ph >> 1).max(1));
        let (rs, ds) = (if pw == 1 { 0 } else { ch }, if ph == 1 { 0 } else { pw * ch });
        let mut next = Vec::with_capacity(dw * dh * ch);
        for y in 0..dh {
            for x in 0..dw {
                let up = start + y * 2 * ds + x * 2 * ch;
                let down = up + ds;
                for c in 0..ch {
                    let sum = out[up + c] as u32 + out[up + rs + c] as u32 + out[down + c] as u32 + out[down + rs + c] as u32;
                    next.push(((sum + 2) >> 2) as u8);
                }
            }
        }
        start += pw * ph * ch;
        out.extend(next);
        (pw, ph) = (dw, dh);
    }
    out
}
