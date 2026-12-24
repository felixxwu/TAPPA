//! Sign text standing in the world: each label's glyphs become quads on the sign's surface, all drawn as one depth-tested mesh so the text is occluded and foreshortened with the scene.

use crate::frame::{COLOR, DEPTH};
use bytemuck::{cast_slice, Pod, Zeroable};
use glam::Vec3;
use ui::FontMetrics;

pub const REACH_M: f32 = 120.0;
pub const LIFT_M: f32 = 0.06;

#[derive(Clone, Debug, PartialEq)]
pub struct Sign {
    pub text: String,
    pub color: [f32; 4],
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub w: f32,
    pub h: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vert {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

pub fn visible(s: &Sign, eye: [f32; 3]) -> bool {
    let d = Vec3::from(s.pos) - Vec3::from(eye);
    d.dot(Vec3::from(s.normal)) < 0.0 && d.length() <= REACH_M
}

pub fn glyph_quads(font: &FontMetrics, s: &Sign) -> Vec<Vert> {
    let n = Vec3::from(s.normal).normalize_or_zero();
    let mut right = Vec3::Y.cross(n);
    if right.length_squared() < 1e-6 {
        right = Vec3::X;
    }
    let right = right.normalize();
    let up = n.cross(right);
    let (tw, th) = (font.width(&s.text, 1), font.height(1));
    if n == Vec3::ZERO || tw <= 0.0 || th <= 0.0 {
        return Vec::new();
    }
    let m = (s.w / tw).min(s.h / th);
    let origin = Vec3::from(s.pos) + n * LIFT_M;
    let at = |px: f32, py: f32| origin + right * ((px - tw / 2.0) * m) - up * ((py - th / 2.0) * m);
    let mut out = Vec::new();
    let mut pen = 0.0;
    let base = font.ascent(1);
    for c in s.text.chars() {
        if let Some((g, k)) = font.glyph(c, 1) {
            let (x, y, w, h) = (pen + g[3] as f32 * k, base + g[4] as f32 * k, g[5] as f32 * k, g[6] as f32 * k);
            let (u, v, uw, vh) = (g[7] as f32, g[8] as f32, g[9] as f32, g[10] as f32);
            let corner = |cx: f32, cy: f32| Vert { pos: at(x + cx * w, y + cy * h).into(), uv: [u + cx * uw, v + cy * vh], color: s.color };
            let [a, b, c2, d] = [corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0)];
            out.extend([a, b, c2, a, c2, d]);
        }
        pen += font.advance(c, 1);
    }
    out
}

fn mesh_bytes(verts: usize) -> u64 {
    (verts * std::mem::size_of::<Vert>()) as u64
}

fn mesh_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some("labels mesh"), size, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

pub struct LabelPass {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    buffer: wgpu::Buffer,
    signs: Vec<(Sign, Vec<Vert>)>,
    count: u32,
}

impl LabelPass {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, font: &FontMetrics) -> LabelPass {
        let a = &font.atlas;
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("label atlas"),
            size: wgpu::Extent3d { width: a.width.max(1), height: a.height.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &atlas, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &a.coverage,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(a.width.max(1)), rows_per_image: Some(a.height.max(1)) },
            wgpu::Extent3d { width: a.width.max(1), height: a.height.max(1), depth_or_array_layers: 1 },
        );
        let atlas_view = atlas.create_view(&Default::default());
        let uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("labels"), size: 64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("labels"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("labels"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas_view) }],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("labels"), source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/labels.wgsl").into()) });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("labels"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("labels"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Vert>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs }],
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: true, depth_compare: wgpu::CompareFunction::GreaterEqual, stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview: None,
            cache: None,
        });
        LabelPass { pipeline, bind_group, uniform, buffer: mesh_buffer(device, mesh_bytes(3)), signs: Vec::new(), count: 0 }
    }

    pub fn set_signs(&mut self, device: &wgpu::Device, font: &FontMetrics, signs: &[Sign]) {
        self.signs = signs.iter().map(|s| (s.clone(), glyph_quads(font, s))).collect();
        self.count = 0;
        let needed = mesh_bytes(self.signs.iter().map(|s| s.1.len()).sum());
        if needed > self.buffer.size() {
            self.buffer = mesh_buffer(device, needed);
        }
    }

    pub fn upload(&mut self, queue: &wgpu::Queue, view_proj: &[[f32; 4]; 4], eye: [f32; 3]) {
        let shown: Vec<Vert> = self.signs.iter().filter(|(s, _)| visible(s, eye)).flat_map(|(_, v)| v.iter().copied()).collect();
        queue.write_buffer(&self.uniform, 0, cast_slice(view_proj));
        if !shown.is_empty() {
            queue.write_buffer(&self.buffer, 0, cast_slice(&shown));
        }
        self.count = shown.len() as u32;
    }

    pub fn warm(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..3, 0..1);
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..self.count, 0..1);
    }

    pub fn tris(&self) -> u64 {
        self.count as u64 / 3
    }

    pub fn draw_calls(&self) -> usize {
        (self.count > 0) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign() -> Sign {
        Sign { text: "HELLO".into(), color: [1.0, 0.5, 0.0, 1.0], pos: [10.0, 3.0, -4.0], normal: [0.0, 0.0, 1.0], w: 4.0, h: 1.0 }
    }

    #[test]
    fn glyph_quads_lie_on_the_sign_plane_and_fit_its_size() {
        let font = ui::text::test_font(10.0);
        let s = sign();
        let v = glyph_quads(&font, &s);
        assert_eq!(v.len(), 5 * 6);
        let n = Vec3::from(s.normal);
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for p in &v {
            let d = Vec3::from(p.pos) - Vec3::from(s.pos);
            assert!((d.dot(n) - LIFT_M).abs() < 1e-5, "every corner sits LIFT_M off the plane");
            lo = lo.min(d);
            hi = hi.max(d);
            assert_eq!(p.color, s.color);
        }
        let ext = hi - lo;
        assert!(ext.x <= s.w + 1e-4 && ext.y <= s.h + 1e-4, "fits w x h");
        assert!(ext.x > 0.5 * s.w || ext.y > 0.5 * s.h, "and fills it along one side");
        assert!(((lo.x + hi.x) / 2.0).abs() < s.w * 0.2, "roughly centred");
    }

    #[test]
    fn text_reads_left_to_right_for_a_viewer_in_front() {
        let font = ui::text::test_font(10.0);
        let v = glyph_quads(&font, &sign());
        let first = v[0].pos[0];
        let last = v[v.len() - 1].pos[0];
        assert!(last > first, "later letters are to the viewer's right when the sign faces +z");
        let turned = Sign { normal: [1.0, 0.0, 0.0], ..sign() };
        let t = glyph_quads(&font, &turned);
        assert!(t[t.len() - 1].pos[2] < t[0].pos[2], "a sign facing +x has its right toward -z");
    }

    #[test]
    fn far_behind_or_back_facing_signs_are_hidden() {
        let s = sign();
        assert!(visible(&s, [10.0, 3.0, 6.0]), "in front, in range");
        assert!(!visible(&s, [10.0, 3.0, -14.0]), "behind the sign");
        assert!(!visible(&s, [10.0, 3.0, -4.0 + REACH_M + 10.0]), "too far");
        assert!(glyph_quads(&ui::text::test_font(10.0), &Sign { text: String::new(), ..s }).is_empty());
    }

    #[test]
    fn changing_the_signs_keeps_the_pipeline_and_makes_room_for_longer_text() {
        let Some(gpu) = assets::testing::or_skip(pollster::block_on(crate::Gpu::new(false))) else { return };
        let font = ui::text::test_font(10.0);
        let mut pass = LabelPass::new(&gpu.device, &gpu.queue, &font);
        let pipeline = pass.pipeline.clone();
        let mut show = |signs: &[Sign]| {
            pass.set_signs(&gpu.device, &font, signs);
            pass.upload(&gpu.queue, &[[0.0; 4]; 4], [10.0, 3.0, 6.0]);
            (pass.draw_calls(), pass.tris(), pass.pipeline == pipeline)
        };
        assert_eq!(show(&[sign()]), (1, 10, true));
        assert_eq!(show(&[sign(), Sign { text: "HELLOHELLO".into(), ..sign() }]), (1, 30, true));
        assert_eq!(show(&[]), (0, 0, true));
    }
}
