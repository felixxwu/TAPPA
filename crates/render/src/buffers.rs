//! The renderer's long-lived GPU buffers, and the fixed slot pools that hold streamed terrain chunks.

use crate::batches::{Assets, Batches, Vertex};
use crate::cull::Instance;
use bytemuck::cast_slice;
use wgpu::util::DeviceExt;

const MAX_BINDING: u64 = 128 << 20;

/// Free slots of one terrain level of detail; streaming a chunk in takes one, out gives it back.
pub struct SlotPool {
    free: Vec<u32>,
    total: u32,
}

impl SlotPool {
    pub fn new(total: u32) -> SlotPool {
        SlotPool { free: (0..total).rev().collect(), total }
    }

    pub fn alloc(&mut self) -> Option<u32> {
        self.free.pop()
    }

    pub fn release(&mut self, slot: u32) {
        if slot < self.total && !self.free.contains(&slot) {
            self.free.push(slot);
        }
    }

    pub fn free_count(&self) -> usize {
        self.free.len()
    }
}

pub struct Terrain {
    /// The chunk slots as a storage buffer; a placeholder in the GL path, which reads `texture` instead.
    pub buffer: wgpu::Buffer,
    pub texture: Option<wgpu::Texture>,
    /// Bytes of all the slots together.
    pub bytes: u64,
    pub pool: SlotPool,
    pub slot_bytes: u64,
}

pub struct Buffers {
    pub camera: wgpu::Buffer,
    pub instances: wgpu::Buffer,
    pub visible: wgpu::Buffer,
    pub args: wgpu::Buffer,
    /// GL path only: the frame's visible instances, one run per batch (`gl::Culled`), read as vertex attributes. `instances`, `visible` and `args` are placeholders there.
    pub gl_instances: wgpu::Buffer,
    pub base: wgpu::Buffer,
    pub vertices: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    pub terrain: Vec<Terrain>,
    pub capacity: u32,
}

fn init(device: &wgpu::Device, label: &str, bytes: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    let mut padded = bytes.to_vec();
    padded.resize(bytes.len().next_multiple_of(16).max(64), 0);
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: &padded, usage })
}

fn empty(device: &wgpu::Device, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size.max(64), usage, mapped_at_creation: false })
}

impl Buffers {
    pub fn new(
        device: &wgpu::Device,
        assets: &Assets,
        batches: &Batches,
        vertices: &[Vertex],
        indices: &[u32],
        capacity: u32,
        gl: bool,
    ) -> Result<Buffers, String> {
        let count = batches.list.len() as u64;
        let instance_bytes = capacity as u64 * std::mem::size_of::<Instance>() as u64;
        let visible_bytes = count * capacity as u64 * 4;
        if !gl && (instance_bytes > MAX_BINDING || visible_bytes > MAX_BINDING) {
            return Err(format!("{capacity} instances over {count} batches exceed the 128 MiB binding limit"));
        }
        let mut base = vec![0u32; (count as usize * 64).max(64)];
        for b in 0..count as usize {
            base[b * 64] = b as u32 * capacity;
            base[b * 64 + 1] = batches.slot_vertices(b);
        }
        let storage = if gl { wgpu::BufferUsages::COPY_DST } else { wgpu::BufferUsages::STORAGE };
        let (instance_bytes, visible_bytes, args_bytes) = if gl { (0, 0, 0) } else { (instance_bytes, visible_bytes, count * 20) };
        let vertex_usage = if gl { wgpu::BufferUsages::VERTEX } else { storage };
        let terrain = assets
            .terrain
            .iter()
            .map(|t| {
                let slot_bytes = t.vertex_bytes as u64;
                let bytes = if gl { 0 } else { slot_bytes * t.slots as u64 };
                Terrain {
                    buffer: empty(device, "terrain", bytes, storage | wgpu::BufferUsages::COPY_DST),
                    bytes: slot_bytes * t.slots as u64,
                    texture: gl.then(|| crate::gl::terrain_texture(device, t.slots as u64, slot_bytes)),
                    pool: SlotPool::new(t.slots),
                    slot_bytes,
                }
            })
            .collect();
        Ok(Buffers {
            camera: empty(device, "camera", 192, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST),
            instances: empty(device, "instances", instance_bytes, storage | wgpu::BufferUsages::COPY_DST),
            visible: empty(device, "visible", visible_bytes, storage),
            gl_instances: empty(
                device,
                "gl instances",
                if gl { capacity as u64 * crate::gl::GL_INSTANCE_BYTES } else { 0 },
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            ),
            args: empty(
                device,
                "args",
                args_bytes,
                if gl { storage } else { storage | wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC },
            ),
            base: init(device, "batch_base", cast_slice(&base), wgpu::BufferUsages::UNIFORM),
            vertices: init(device, "vertices", cast_slice(vertices), vertex_usage | wgpu::BufferUsages::COPY_DST),
            indices: init(device, "indices", cast_slice(indices), wgpu::BufferUsages::INDEX),
            terrain,
            capacity,
        })
    }
}
