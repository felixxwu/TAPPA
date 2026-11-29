//! Uploads an assets `Texture` to the GPU as RGBA8, with its mip chain when the pixels carry one.

use assets::texture::Texture;

/// Block formats (S3TC, ETC2) come later per platform; for now every texture goes up as plain RGBA8.
pub fn upload_rgba8(device: &wgpu::Device, queue: &wgpu::Queue, t: &Texture) -> Result<wgpu::Texture, String> {
    if t.width <= 0 || t.height <= 0 {
        return Err(format!("{}: empty texture", t.source));
    }
    let (w, h) = (t.width as u32, t.height as u32);
    let level = |l: u32| ((w >> l).max(1), (h >> l).max(1));
    let size = |n: u32, bpp: usize| (0..n).map(|l| level(l)).map(|(a, b)| a as usize * b as usize * bpp).sum::<usize>();
    let max_levels = 32 - w.max(h).leading_zeros();
    let want = (t.mipmaps.max(0) as u32 + 1).min(max_levels);
    let len = t.pixels.len();
    let (bpp, levels) = [(4, want), (4, 1), (3, want), (3, 1)]
        .into_iter()
        .find(|&(bpp, n)| len == size(n, bpp))
        .ok_or_else(|| format!("{}: {len} pixel bytes match no RGBA8 or RGB8 mip chain of {w}x{h}", t.source))?;
    // The neutral header's `format` key holds the file version, so RGB8 (JPG sources) is told apart by its byte count.
    let expanded: Vec<u8>;
    let pixels: &[u8] = if bpp == 3 {
        expanded = t.pixels.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
        &expanded
    } else {
        &t.pixels
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(&t.source),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut offset = 0;
    for l in 0..levels {
        let (lw, lh) = level(l);
        let bytes = lw as usize * lh as usize * 4;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: l,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &pixels[offset..offset + bytes],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(lw * 4), rows_per_image: Some(lh) },
            wgpu::Extent3d { width: lw, height: lh, depth_or_array_layers: 1 },
        );
        offset += bytes;
    }
    Ok(texture)
}
