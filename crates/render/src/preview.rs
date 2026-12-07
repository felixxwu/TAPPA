//! The car pictures menus show on their cards: each car turntable-spun in its own cell of one small texture strip, drawn in a single pass.

use crate::car::{Car, CarSource};
use crate::frame::DEPTH;
use crate::target::TextureTarget;
use glam::{Mat4, Vec3};

/// Where the camera sits relative to the car's centre; only the direction matters, the distance is derived from the car's size.
const EYE_DIRECTION: Vec3 = Vec3::new(3.2, 1.8, 3.6);
/// The biggest car's radius (m): every car is framed as if this big, so they look their size beside each other.
const FRAME_RADIUS: f32 = 3.21;

struct Entry {
    id: String,
    car: Car,
    center: Vec3,
    radius: f32,
}

pub struct CarPreview {
    target: TextureTarget,
    depth: wgpu::TextureView,
    cell_px: u32,
    cars: Vec<Entry>,
}

/// The middle and the half-diagonal of the box around every vertex of `source` (a wheel's vertices sit around its hub).
fn bounds(source: &CarSource) -> (Vec3, f32) {
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for part in &source.parts {
        let offset = if part.wheel { source.wheels.get(part.wheel_index).map_or(Vec3::ZERO, |w| Vec3::from(w.hub)) } else { Vec3::ZERO };
        for v in &part.vertices {
            let p = Vec3::from(v.pos) + offset;
            lo = lo.min(p);
            hi = hi.max(p);
        }
    }
    if lo.x > hi.x {
        return (Vec3::ZERO, 1.0);
    }
    ((lo + hi) * 0.5, ((hi - lo) * 0.5).length().max(0.1))
}

impl CarPreview {
    /// A strip of `cells` squares of `cell_px` pixels each.
    pub fn new(device: &wgpu::Device, cells: u32, cell_px: u32) -> CarPreview {
        let size = (cells * cell_px, cell_px);
        let depth = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("car preview depth"),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        CarPreview { target: TextureTarget::new(device, size), depth, cell_px, cars: vec![] }
    }

    /// The strip's colour texture, for `UiPass::set_preview`.
    pub fn view(&self) -> &wgpu::TextureView {
        self.target.view()
    }

    pub fn has(&self, id: &str) -> bool {
        self.cars.iter().any(|e| e.id == id)
    }

    /// The ids that can be drawn.
    pub fn ids(&self) -> Vec<String> {
        self.cars.iter().map(|e| e.id.clone()).collect()
    }

    /// Makes car `id` drawable from its loaded mesh; a second call for the same id does nothing.
    pub fn add(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, id: &str, source: &CarSource) -> Result<(), String> {
        if self.has(id) {
            return Ok(());
        }
        let (center, radius) = bounds(source);
        self.cars.push(Entry { id: id.into(), car: Car::new(device, queue, source)?, center, radius });
        Ok(())
    }

    /// Draws car `cells[i]` into cell `i`, turned `yaw` radians, all in one pass; an id that is not added leaves its cell empty.
    /// The camera is a narrow lens (`fov_deg`) backed off until the biggest car, at any heading, fits a cell with `margin` to spare.
    pub fn render(&mut self, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, cells: &[String], yaw: f32, fov_deg: f32, margin: f32) {
        if !cells.iter().any(|id| self.has(id)) {
            return;
        }
        let (s, c) = yaw.sin_cos();
        for id in cells {
            let Some(e) = self.cars.iter_mut().find(|e| e.id == *id) else { continue };
            let frame = e.radius.max(FRAME_RADIUS);
            let distance = frame * margin / (fov_deg.to_radians() * 0.5).tan();
            let eye = EYE_DIRECTION.normalize() * distance;
            let view_proj = Mat4::perspective_rh(fov_deg.to_radians(), 1.0, distance + frame * 2.0, (distance - frame * 2.0).max(0.05)) * Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
            let origin = Vec3::new(c, 0.0, -s) * -e.center.x + Vec3::Y * -e.center.y + Vec3::new(s, 0.0, c) * -e.center.z;
            e.car.pose = [c, 0.0, -s, 0.0, 1.0, 0.0, s, 0.0, c, origin.x, origin.y, origin.z];
            e.car.shadow = None;
            e.car.cone = None;
            e.car.visible = true;
            e.car.upload(queue, &view_proj.to_cols_array_2d(), eye.to_array());
        }
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("car preview"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: self.target.view(),
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        let px = self.cell_px;
        for (cell, id) in cells.iter().enumerate() {
            let Some(e) = self.cars.iter().find(|e| e.id == *id) else { continue };
            let x = cell as u32 * px;
            pass.set_viewport(x as f32, 0.0, px as f32, px as f32, 0.0, 1.0);
            pass.set_scissor_rect(x, 0, px, px);
            e.car.draw(&mut pass);
        }
    }
}
