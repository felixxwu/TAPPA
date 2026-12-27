//! The level save (`<name>.json`): tree rows and the two embedded WebP rasters (height and ground cover).

use serde_json::Value;
use std::io::Cursor;

pub struct LevelJson {
    pub trees: Vec<f64>,
    pub height: Vec<f32>,
    pub cover: Vec<u8>,
}

pub fn base64_to_raw(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' => continue,
            _ => return Err(format!("bad base64 byte {c}")),
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

fn mark_lossless_as_having_alpha(webp: &mut [u8]) {
    const HEADER_LEN: usize = 25;
    const ALPHA_BIT: u8 = 1 << 4;
    if webp.len() >= HEADER_LEN && &webp[12..16] == b"VP8L" {
        webp[HEADER_LEN - 1] |= ALPHA_BIT;
    }
}

fn decode_webp(mut raw: Vec<u8>) -> Result<(Vec<u8>, usize), String> {
    mark_lossless_as_having_alpha(&mut raw);
    let mut dec = image_webp::WebPDecoder::new(Cursor::new(raw)).map_err(|e| format!("webp: {e:?}"))?;
    let size = dec.output_buffer_size().ok_or("webp has no output size")?;
    let mut buf = vec![0u8; size];
    dec.read_image(&mut buf).map_err(|e| format!("webp: {e:?}"))?;
    let (w, h) = dec.dimensions();
    Ok((buf, size / (w as usize * h as usize)))
}

fn first_channel(mut px: Vec<u8>, channels: usize) -> Vec<u8> {
    let len = px.len() / channels;
    for i in 0..len {
        px[i] = px[i * channels];
    }
    px.truncate(len);
    px.shrink_to_fit();
    px
}

pub fn decode_height(d: &Value) -> Result<Vec<f32>, String> {
    let Some(s) = d["heightWebp"].as_str() else { return Ok(Vec::new()) };
    let (px, ch) = decode_webp(base64_to_raw(s)?)?;
    if ch < 2 {
        return Err(format!("height webp has {ch} channel(s), needs R and G"));
    }
    Ok(px.chunks_exact(ch).map(|p| ((((p[0] as i32) << 8 | p[1] as i32) - 32768) as f64 / 10.0) as f32).collect())
}

pub fn decode_cover(d: &Value) -> Result<Vec<u8>, String> {
    let Some(s) = d["coverWebp"].as_str() else { return Ok(Vec::new()) };
    let (px, ch) = decode_webp(base64_to_raw(s)?)?;
    Ok(first_channel(px, ch))
}

pub fn level_size(d: &Value) -> Result<f64, String> {
    d["size"].as_f64().ok_or_else(|| "level has no number for size".into())
}

pub fn decode_trees(d: &Value) -> Result<Vec<f64>, String> {
    let Some(s) = d["treesBin"].as_str() else { return Err("save has no treesBin".into()) };
    let raw = base64_to_raw(s)?;
    let half = level_size(d)? / 2.0;
    let u16_at = |i: usize| (raw[i] as u16 | (raw[i + 1] as u16) << 8) as f64;
    let mut out = Vec::new();
    let mut o = 0;
    while o + 6 < raw.len() {
        let s = raw[o + 5] as f64 / 100.0;
        out.extend([u16_at(o) / 10.0 - half, u16_at(o + 2) / 10.0 - half, raw[o + 4] as f64 * 360.0 / 256.0, s, s, raw[o + 6] as f64]);
        o += 7;
    }
    Ok(out)
}

pub fn drop_packed(d: &mut Value) {
    if let Some(o) = d.as_object_mut() {
        for key in ["heightWebp", "coverWebp", "treesBin"] {
            o.remove(key);
        }
    }
}

pub fn load(bytes: &[u8]) -> Result<LevelJson, String> {
    let d: Value = serde_json::from_slice(bytes).map_err(|e| format!("not JSON: {e}"))?;
    Ok(LevelJson { trees: decode_trees(&d)?, height: decode_height(&d)?, cover: decode_cover(&d)? })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb_webp(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        image_webp::WebPEncoder::new(&mut out).encode(rgb, w, h, image_webp::ColorType::Rgb8).unwrap();
        out
    }

    #[test]
    fn a_raster_without_alpha_is_decoded_into_one_rgba_buffer() {
        let rgb: Vec<u8> = (0..7 * 5 * 3).map(|i| (i * 37 % 251) as u8).collect();
        let (px, channels) = decode_webp(rgb_webp(7, 5, &rgb)).unwrap();
        assert_eq!(channels, 4);
        assert!(px.chunks_exact(4).map(|p| &p[..3]).eq(rgb.chunks_exact(3)));
    }

    #[test]
    fn a_raster_keeps_its_first_channel_in_a_buffer_of_that_size() {
        for channels in [3, 4] {
            let grid = first_channel((0..channels * 100).map(|i| i as u8).collect(), channels);
            assert!(grid.iter().copied().eq((0..100).map(|i| (i * channels) as u8)));
            assert_eq!((grid.len(), grid.capacity()), (100, 100));
        }
    }

    #[test]
    fn a_truncated_raster_is_an_error() {
        let webp = rgb_webp(7, 5, &[9; 7 * 5 * 3]);
        for len in 0..webp.len() - 8 {
            assert!(decode_webp(webp[..len].to_vec()).is_err(), "{len} bytes");
        }
    }

    #[test]
    fn base64_decodes() {
        assert_eq!(base64_to_raw("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_to_raw("AQID").unwrap(), [1, 2, 3]);
    }

    #[test]
    fn trees_unpack_like_level_data() {
        let mut row = vec![0xE8, 0x03, 0x00, 0x00, 64, 150, 2];
        row.extend([0u8; 0]);
        let b64 = {
            const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut s = String::new();
            for c in row.chunks(3) {
                let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
                for i in 0..c.len() + 1 {
                    s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
                }
            }
            s
        };
        let d = serde_json::json!({"size": 200, "treesBin": b64});
        assert_eq!(decode_trees(&d).unwrap(), [0.0, -100.0, 90.0, 1.5, 1.5, 2.0]);
    }
}
