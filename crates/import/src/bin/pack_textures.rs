//! pack_textures <neutral dir>: rewrites every texture `.tapn` in place so it ships as lossy WebP of its base level (the game rebuilds the mips), leaving the source art untouched.

use assets::{container, texture::mip_count};
use serde_json::json;
use std::{fs, path::Path};

/// The one quality knob for every shipped image (cwebp -q); alpha is always lossless so cut-out edges stay exact.
const WEBP_QUALITY: f32 = 90.0;

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: pack_textures <neutral dir>");
        std::process::exit(2)
    });
    let (mut files, mut before, mut after) = (0, 0usize, 0usize);
    let mut stack = vec![Path::new(&dir).to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).expect("read dir").flatten() {
            let path = e.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.to_string_lossy().ends_with(".tapn") {
                let bytes = fs::read(&path).expect("read");
                if let Some(packed) = pack(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display())) {
                    files += 1;
                    before += bytes.len();
                    after += packed.len();
                    fs::write(&path, packed).expect("write");
                }
            }
        }
    }
    println!("pack_textures: {files} textures, {} KiB -> {} KiB (webp q{WEBP_QUALITY})", before / 1024, after / 1024);
}

fn pack(bytes: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let Ok((mut header, sections)) = container::read(bytes) else { return Ok(None) };
    if header["kind"] != "texture" {
        return Ok(None);
    }
    let Some((_, pixels)) = sections.iter().find(|(n, _)| n == "pixels") else { return Ok(None) };
    let (w, h) = (header["width"].as_u64().ok_or("no width")? as usize, header["height"].as_u64().ok_or("no height")? as usize);
    let mips = header["mipmaps"].as_u64().ok_or("no mipmaps")? as usize;
    let total: usize = (0..=mips).map(|l| (w >> l).max(1) * (h >> l).max(1)).sum();
    if mips > mip_count(w, h) || pixels.len() % total != 0 {
        return Err("pixel bytes don't match the mip chain".into());
    }
    let ch = pixels.len() / total;
    let base = &pixels[..w * h * ch];
    let enc = match ch {
        3 => webp::Encoder::from_rgb(base, w as u32, h as u32),
        4 => webp::Encoder::from_rgba(base, w as u32, h as u32),
        _ => return Err(format!("{ch} channels")),
    };
    let mut cfg = webp::WebPConfig::new().map_err(|_| "webp config")?;
    cfg.quality = WEBP_QUALITY;
    cfg.alpha_quality = 100;
    cfg.exact = 1;
    let webp = enc.encode_advanced(&cfg).map_err(|e| format!("{e:?}"))?;
    let map = header.as_object_mut().unwrap();
    map.remove("sections");
    map.remove("format");
    Ok(Some(container::write(map.clone(), &[("webp", container::zip(&webp), json!({"type": "u8"}))])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use assets::texture::{mip_chain, Texture};

    #[test]
    fn packed_texture_loads_back_with_its_mips_and_exact_alpha() {
        let (w, h) = (8usize, 4usize);
        let base: Vec<u8> = (0..w * h).flat_map(|i| [(i * 7) as u8, 90, 200, if i % 3 == 0 { 0 } else { 255 }]).collect();
        let pixels = mip_chain(&base, w, h, 4);
        let header = json!({"kind": "texture", "source": "t.png", "width": w, "height": h, "mipmaps": mip_count(w, h), "format": "rgba8"});
        let raw = container::write(header.as_object().unwrap().clone(), &[("pixels", container::zip(&pixels), json!({"type": "u8"}))]);
        let original = Texture::load(&raw).unwrap();
        let packed = Texture::load(&pack(&raw).unwrap().expect("a texture is packed")).unwrap();
        assert_eq!((packed.width, packed.height, packed.mipmaps), (original.width, original.height, original.mipmaps));
        assert_eq!(packed.pixels.len(), original.pixels.len());
        let alpha = |p: &[u8]| p[..w * h * 4].chunks(4).map(|c| c[3]).collect::<Vec<_>>();
        assert_eq!(alpha(&packed.pixels), alpha(&original.pixels));
        assert!(pack(&pack(&raw).unwrap().unwrap()).unwrap().is_none(), "packing twice is a no-op");
    }
}
