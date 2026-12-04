//! Instance records, the camera, and `cull_cpu`, the exact CPU twin of `shaders/cull.wgsl`.

use bytemuck::{Pod, Zeroable};

/// One drawn thing: a 3x4 row-major transform (as Godot's 12 floats) plus per-instance data.
/// `mesh_id`: low 24 bits are the batch of the finest level of detail, high 8 bits the number of coarser batches that follow it;
/// with `lod_range > 0` the instance steps to the next batch every `lod_range` metres. `draw_distance <= 0` means unused.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Instance {
    pub rows: [[f32; 4]; 3],
    pub mesh_id: u32,
    pub draw_distance: f32,
    pub lod_range: f32,
    pub custom: f32,
}

impl Instance {
    pub fn center(&self) -> [f32; 3] {
        [self.rows[0][3], self.rows[1][3], self.rows[2][3]]
    }
}

/// `planes` point inward (keep when `dot(n, c) + w >= -radius`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Camera {
    pub planes: [[f32; 4]; 6],
    pub pos_radius: [f32; 4],
    pub view_proj: [[f32; 4]; 4],
    /// x: visible-list capacity per batch, y: batch count.
    pub info: [u32; 4],
}

impl Camera {
    /// Pixels a one-metre object covers at one metre, in a 720 px tall frame.
    pub fn px_per_m(&self) -> f32 {
        let m = &self.view_proj;
        360.0 * (m[0][1] * m[0][1] + m[1][1] * m[1][1] + m[2][1] * m[2][1]).sqrt()
    }
}

/// The batch `r` draws into, or `None` when it is unused or culled: the single source of the test in `shaders/cull.wgsl`.
pub fn batch_of(r: &Instance, camera: &Camera) -> Option<u32> {
    if r.draw_distance <= 0.0 {
        return None;
    }
    let c = r.center();
    let extra = r.mesh_id >> 24;
    let radius = camera.pos_radius[3] + if extra == 0 { r.lod_range } else { 0.0 };
    for p in &camera.planes {
        if c[0] * p[0] + c[1] * p[1] + c[2] * p[2] + p[3] < -radius {
            return None;
        }
    }
    let d = [c[0] - camera.pos_radius[0], c[1] - camera.pos_radius[1], c[2] - camera.pos_radius[2]];
    let d2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if d2 > r.draw_distance * r.draw_distance {
        return None;
    }
    let mut b = r.mesh_id & 0xFF_FFFF;
    if extra > 0 && r.lod_range > 0.0 {
        let r2 = r.lod_range * r.lod_range;
        let mut k = 0;
        while k < extra {
            let t = (k + 1) as f32;
            if d2 < t * t * r2 {
                break;
            }
            k += 1;
        }
        b += k;
    }
    Some(b)
}

/// Visible instance count per batch (a batch is a `mesh_id`).
pub fn cull_cpu(records: &[Instance], camera: &Camera) -> Vec<u32> {
    let mut counts = vec![0u32; camera.info[1] as usize];
    for b in records.iter().filter_map(|r| batch_of(r, camera)) {
        counts[b as usize] += 1;
    }
    counts
}
