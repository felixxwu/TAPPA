//! Decodes a source image and writes it as a `texture` `.tapn`: every mip level of decoded pixels, with Godot's import-time edits (size limit, alpha-border fix, mipmaps) reproduced.

use crate::ini::Ini;
use crate::out::Section;
use serde_json::{json, Map, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub ch: usize,
    pub data: Vec<u8>,
}

pub fn decode(ext: &str, bytes: &[u8], svg_scale: f64) -> Result<Image, String> {
    match ext {
        "png" => decode_png(bytes),
        "jpg" | "jpeg" => decode_jpg(bytes),
        "webp" => decode_webp(bytes),
        "svg" => crate::svg::render(std::str::from_utf8(bytes).map_err(|e| e.to_string())?, svg_scale),
        _ => Err(format!("no decoder for .{ext}")),
    }
}

fn decode_png(bytes: &[u8]) -> Result<Image, String> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; r.output_buffer_size().ok_or("png too large")?];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    buf.truncate(info.buffer_size());
    let (w, h) = (info.width as usize, info.height as usize);
    Ok(match info.color_type {
        png::ColorType::Rgb => Image { w, h, ch: 3, data: buf },
        png::ColorType::Rgba => Image { w, h, ch: 4, data: buf },
        png::ColorType::Grayscale => Image { w, h, ch: 3, data: buf.iter().flat_map(|&g| [g, g, g]).collect() },
        png::ColorType::GrayscaleAlpha => Image { w, h, ch: 4, data: buf.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect() },
        png::ColorType::Indexed => return Err("indexed png survived EXPAND".into()),
    })
}

fn decode_jpg(bytes: &[u8]) -> Result<Image, String> {
    use zune_jpeg::zune_core::{colorspace::ColorSpace, options::DecoderOptions};
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut dec = zune_jpeg::JpegDecoder::new_with_options(zune_jpeg::zune_core::bytestream::ZCursor::new(bytes), opts);
    let data = dec.decode().map_err(|e| format!("{e:?}"))?;
    let info = dec.info().ok_or("jpeg has no info")?;
    Ok(Image { w: info.width as usize, h: info.height as usize, ch: 3, data })
}

fn decode_webp(bytes: &[u8]) -> Result<Image, String> {
    let mut dec = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let (w, h) = dec.dimensions();
    let ch = if dec.has_alpha() { 4 } else { 3 };
    let mut data = vec![0; dec.output_buffer_size().ok_or("webp too large")?];
    dec.read_image(&mut data).map_err(|e| e.to_string())?;
    Ok(Image { w: w as usize, h: h as usize, ch, data })
}

impl Image {
    pub fn to_rgba(&self) -> Image {
        if self.ch == 4 {
            return self.clone();
        }
        Image { w: self.w, h: self.h, ch: 4, data: self.data.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect() }
    }

    /// Image::fix_alpha_edges: transparent pixels take the colour of the nearest opaque-enough pixel within 4 pixels, so filtering never bleeds in black.
    pub fn fix_alpha_edges(&mut self) {
        if self.ch != 4 {
            return;
        }
        let src = self.data.clone();
        let (w, h) = (self.w as i64, self.h as i64);
        for i in 0..h {
            for j in 0..w {
                let at = ((i * w + j) * 4) as usize;
                if src[at + 3] >= 20 {
                    continue;
                }
                let mut best = i64::MAX;
                let mut color = [0u8; 3];
                for k in (i - 4).max(0)..=(i + 4).min(h - 1) {
                    for l in (j - 4).max(0)..=(j + 4).min(w - 1) {
                        let dist = (l - j) * (l - j) + (k - i) * (k - i);
                        let p = ((k * w + l) * 4) as usize;
                        if dist >= best || src[p + 3] < 20 {
                            continue;
                        }
                        best = dist;
                        color.copy_from_slice(&src[p..p + 3]);
                    }
                }
                if best != i64::MAX {
                    self.data[at..at + 3].copy_from_slice(&color);
                }
            }
        }
    }

    /// A smaller copy at one of its own mip sizes (the box average, which is what Godot's size limit produces for a halving).
    pub fn downscale(&self, nw: usize, nh: usize) -> Result<Image, String> {
        let mips = with_mipmaps(self);
        let (mut w, mut h, mut at) = (self.w, self.h, 0);
        while (w, h) != (nw, nh) {
            if w == 1 && h == 1 {
                return Err(format!("{}x{} isn't a mip size of {}x{}", nw, nh, self.w, self.h));
            }
            at += w * h * self.ch;
            (w, h) = ((w >> 1).max(1), (h >> 1).max(1));
        }
        Ok(Image { w, h, ch: self.ch, data: mips[at..at + w * h * self.ch].to_vec() })
    }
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
pub fn with_mipmaps(img: &Image) -> Vec<u8> {
    let mut out = img.data.clone();
    let (mut pw, mut ph) = (img.w, img.h);
    let (mut start, ch) = (0, img.ch);
    for _ in 0..mip_count(img.w, img.h) {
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

/// Reads one source file and its `.import` settings into the header and sections of its `.tapn`.
pub fn import(ext: &str, bytes: &[u8], ini: &Ini) -> Result<(Map<String, Value>, Vec<Section>), String> {
    let svg_scale = ini.float("params", "svg/scale").unwrap_or(1.0);
    let mut img = decode(ext, bytes, svg_scale)?;
    let mode = ini.int("params", "compress/mode").unwrap_or(0);
    let stored = if mode == 2 { "VRAM" } else { "RGBA8" };
    let limit = ini.int("params", "process/size_limit").unwrap_or(0) as usize;
    if limit > 0 && (img.w > limit || img.h > limit) {
        let (nw, nh) = if img.w >= img.h { (limit, (img.h * limit / img.w).max(1)) } else { ((img.w * limit / img.h).max(1), limit) };
        img = img.downscale(nw, nh)?;
    }
    if ini.bool("params", "process/fix_alpha_border").unwrap_or(true) {
        img.fix_alpha_edges();
    }
    if mode == 2 || ext == "webp" && img.ch == 4 {
        img = img.to_rgba();
    }
    let mips = if ini.bool("params", "mipmaps/generate").unwrap_or(false) { mip_count(img.w, img.h) } else { 0 };
    let pixels = if mips > 0 { with_mipmaps(&img) } else { img.data.clone() };
    let mut params = Map::new();
    for k in ["compress/mode", "compress/lossy_quality", "mipmaps/generate"] {
        if let Some(v) = ini.raw("params", k).and_then(|v| serde_json::from_str::<Value>(v).ok()) {
            params.insert(k.into(), v);
        }
    }
    let mut header = Map::new();
    header.insert("width".into(), img.w.into());
    header.insert("height".into(), img.h.into());
    header.insert("mipmaps".into(), mips.into());
    header.insert("stored_format".into(), stored.into());
    header.insert("params".into(), Value::Object(params));
    header.insert("blocks".into(), json!({}));
    Ok((header, vec![Section::new("pixels", "u8", pixels)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(w: usize, h: usize, ch: usize, f: impl Fn(usize, usize, usize) -> u8) -> Image {
        let mut data = Vec::new();
        for y in 0..h {
            for x in 0..w {
                for c in 0..ch {
                    data.push(f(x, y, c));
                }
            }
        }
        Image { w, h, ch, data }
    }

    #[test]
    fn mip_chain_box_averages_each_level() {
        let src = img(4, 4, 1, |x, y, _| (y * 4 + x) as u8 * 4);
        let out = with_mipmaps(&src);
        assert_eq!(out.len(), 16 + 4 + 1);
        assert_eq!(out[16], (0 + 4 + 16 + 20 + 2) / 4);
        assert_eq!(out[19], (40 + 44 + 56 + 60 + 2) / 4);
        assert_eq!(out[20], ((out[16] as u32 + out[17] as u32 + out[18] as u32 + out[19] as u32 + 2) >> 2) as u8);
    }

    #[test]
    fn mip_chain_handles_non_square_and_odd_sizes() {
        for (w, h) in [(8, 2), (5, 3), (1, 6)] {
            let src = img(w, h, 3, |x, y, c| (x * 7 + y * 3 + c) as u8);
            let (mut sum, mut cw, mut ch) = (w * h, w, h);
            for _ in 0..mip_count(w, h) {
                cw = (cw >> 1).max(1);
                ch = (ch >> 1).max(1);
                sum += cw * ch;
            }
            assert_eq!(with_mipmaps(&src).len(), sum * 3);
        }
    }

    #[test]
    fn alpha_fix_bleeds_nearest_opaque_colour_and_keeps_alpha() {
        let mut src = img(3, 1, 4, |x, _, c| match (x, c) {
            (0, 3) => 255,
            (0, 0) => 200,
            (_, 3) => 0,
            _ => 0,
        });
        src.fix_alpha_edges();
        assert_eq!(&src.data[4..8], &[200, 0, 0, 0]);
        assert_eq!(&src.data[8..12], &[200, 0, 0, 0]);
        assert_eq!(src.data[0..4], [200, 0, 0, 255]);
    }

    #[test]
    fn downscale_to_a_mip_size_is_the_box_average() {
        let src = img(4, 4, 1, |x, y, _| (x + y * 4) as u8 * 3);
        let out = src.downscale(2, 2).unwrap();
        assert_eq!(out.data, with_mipmaps(&src)[16..20]);
        assert!(src.downscale(3, 3).is_err());
    }

    #[test]
    fn png_round_trips_through_the_decoder() {
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, 2, 1);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        }
        let out = decode("png", &bytes, 1.0).unwrap();
        assert_eq!((out.w, out.h, out.ch), (2, 1, 4));
        assert_eq!(out.data, vec![1, 2, 3, 4, 5, 6, 7, 8]);
    }
}
