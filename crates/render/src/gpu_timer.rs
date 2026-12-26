//! Times each frame on the graphics chip for the replay benchmark, where the device offers timestamps.

use crate::probe::staging;
use crate::stats::Readback;
use crate::Gpu;

const BYTES: u64 = 16;

pub struct GpuTimer {
    device: wgpu::Device,
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    read: Readback,
    ns_per_step: f64,
}

impl GpuTimer {
    pub fn new(gpu: &Gpu) -> Option<GpuTimer> {
        let device = &gpu.device;
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        Some(GpuTimer {
            device: device.clone(),
            queries: device.create_query_set(&wgpu::QuerySetDescriptor { label: Some("frame time"), ty: wgpu::QueryType::Timestamp, count: 2 }),
            resolved: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("frame time"),
                size: BYTES,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            read: Readback::new(staging(device, BYTES)),
            ns_per_step: gpu.queue.get_timestamp_period() as f64,
        })
    }

    pub fn frame_start(&self, enc: &mut wgpu::CommandEncoder) -> wgpu::ComputePassTimestampWrites<'_> {
        self.copy_last_frame(enc);
        wgpu::ComputePassTimestampWrites { query_set: &self.queries, beginning_of_pass_write_index: Some(0), end_of_pass_write_index: None }
    }

    pub(crate) fn frame_end(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites { query_set: &self.queries, beginning_of_pass_write_index: None, end_of_pass_write_index: Some(1) }
    }

    fn copy_last_frame(&self, enc: &mut wgpu::CommandEncoder) {
        if self.read.take_copy_slot() {
            enc.resolve_query_set(&self.queries, 0..2, &self.resolved, 0);
            enc.copy_buffer_to_buffer(&self.resolved, 0, &self.read.buf, 0, BYTES);
        }
    }

    pub fn poll(&self) -> Option<f64> {
        let words = self.read.poll(&self.device)?;
        let at = |i: usize| words[i] as u64 | (words[i + 1] as u64) << 32;
        let (start, end) = (at(0), at(2));
        (start > 0 && end > start).then(|| (end - start) as f64 * self.ns_per_step / 1e6)
    }
}
