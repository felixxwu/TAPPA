//! The path for GPUs without compute shaders, storage buffers or indirect draws (WebGL2): the CPU culls and the batches draw with plain instanced draws.

use crate::cull::{batch_of, Camera, Instance};
use bytemuck::{Pod, Zeroable};

/// Texels per row of a terrain level's vertex texture; `terrain.wgsl` `terrain_at` reads the same width.
pub const TERRAIN_TEX_W: u32 = 2048;

const HEADLIGHT: &str = include_str!("../shaders/headlight.wgsl");
const GL_IN: &str = include_str!("../shaders/gl_in.wgsl");

/// The WGSL of a level shader as one module: the storage-buffer version, or (`gl`) the one that reads vertex attributes and a vertex texture.
pub fn level_source(src: &str, gl: bool) -> String {
    let mut all = String::new();
    if src.contains("headlight(") {
        all += HEADLIGHT;
    }
    if gl {
        all += GL_IN;
    }
    all += src;
    variant(&all, gl)
}

/// Keeps the `//#if storage` lines when not `gl` and the `//#else` lines when `gl`.
pub fn variant(src: &str, gl: bool) -> String {
    let mut out = String::with_capacity(src.len());
    let mut keep = true;
    for line in src.lines() {
        match line.trim() {
            "//#if storage" => keep = !gl,
            "//#else" => keep = gl,
            "//#endif" => keep = true,
            _ if keep => {
                out += line;
                out.push('\n');
            }
            _ => {}
        }
    }
    out
}

/// What a vertex shader reads per drawn instance: the 3x4 transform and `custom`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GlInstance {
    pub rows: [[f32; 4]; 3],
    pub custom: f32,
}

pub const GL_INSTANCE_BYTES: u64 = std::mem::size_of::<GlInstance>() as u64;

const CULLED: u32 = u32::MAX;

/// One frame's visible instances, grouped so each batch's are one run.
#[derive(Default)]
pub struct Culled {
    batch_of: Vec<u32>,
    pub instances: Vec<GlInstance>,
    /// Index into `instances` of each batch's first one.
    pub first: Vec<u32>,
}

impl Culled {
    /// Culls `records[..used]` like `cull.wgsl` and sets the instance count (word 1) of each batch's record in `args`.
    pub fn run(&mut self, records: &[Instance], used: usize, camera: &Camera, args: &mut [u32]) {
        let batches = args.len() / 5;
        (0..batches).for_each(|b| args[b * 5 + 1] = 0);
        self.batch_of.clear();
        for r in &records[..used.min(records.len())] {
            match batch_of(r, camera).filter(|&b| (b as usize) < batches) {
                Some(b) => {
                    args[b as usize * 5 + 1] += 1;
                    self.batch_of.push(b);
                }
                None => self.batch_of.push(CULLED),
            }
        }
        self.first.clear();
        let mut total = 0;
        for b in 0..batches {
            self.first.push(total);
            total += args[b * 5 + 1];
        }
        self.instances.clear();
        self.instances.resize(total as usize, GlInstance::zeroed());
        let mut next = self.first.clone();
        for (r, &b) in records.iter().zip(&self.batch_of) {
            if b != CULLED {
                self.instances[next[b as usize] as usize] = GlInstance { rows: r.rows, custom: r.custom };
                next[b as usize] += 1;
            }
        }
    }
}

/// Writes `bytes` (whole RGBA32F texels) into `texture` starting at texel `start`, texels running along rows `TERRAIN_TEX_W` wide.
pub fn write_texels(queue: &wgpu::Queue, texture: &wgpu::Texture, start: u64, bytes: &[u8]) {
    let w = TERRAIN_TEX_W as u64;
    let (mut at, mut left) = (start, bytes.len() as u64 / 16);
    let mut data = bytes;
    while left > 0 {
        let (x, y) = (at % w, at / w);
        let rows = if x == 0 && left >= w { left / w } else { 1 };
        let n = if x == 0 && left >= w { w * rows } else { (w - x).min(left) };
        let width = if rows > 1 { w } else { n };
        let (now, rest) = data.split_at(n as usize * 16);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d { x: x as u32, y: y as u32, z: 0 }, aspect: wgpu::TextureAspect::All },
            now,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width as u32 * 16), rows_per_image: None },
            wgpu::Extent3d { width: width as u32, height: rows as u32, depth_or_array_layers: 1 },
        );
        (data, at, left) = (rest, at + n, left - n);
    }
}

/// A level's vertex texture, big enough for `slots` chunks of `slot_bytes` each.
pub fn terrain_texture(device: &wgpu::Device, slots: u64, slot_bytes: u64) -> wgpu::Texture {
    let texels = (slots * slot_bytes / 16).max(1);
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("terrain"),
        size: wgpu::Extent3d { width: TERRAIN_TEX_W, height: texels.div_ceil(TERRAIN_TEX_W as u64) as u32, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}
