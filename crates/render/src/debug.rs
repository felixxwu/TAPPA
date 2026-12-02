//! The debug view's flat coloured lines and see-through triangles, drawn over the scene ignoring depth.

use crate::frame::{COLOR, DEPTH};

/// World position then RGBA.
pub type DebugVertex = [f32; 7];

const CAPACITY: usize = 32 * 1024;
const SHADER: &str = "
@group(0) @binding(0) var<uniform> view_proj: mat4x4<f32>;
struct V { @builtin(position) pos: vec4<f32>, @location(0) color: vec4<f32> }
@vertex fn vs(@location(0) pos: vec3<f32>, @location(1) color: vec4<f32>) -> V { return V(view_proj * vec4<f32>(pos, 1.0), color); }
@fragment fn fs(v: V) -> @location(0) vec4<f32> { return v.color; }
";

pub struct DebugPass {
    pipelines: [wgpu::RenderPipeline; 2],
    bind_group: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    buffer: wgpu::Buffer,
    triangles: u32,
    lines: u32,
}

impl DebugPass {
    pub fn new(device: &wgpu::Device) -> DebugPass {
        let size = |label, size, usage| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let uniform = size("debug camera", 64, wgpu::BufferUsages::UNIFORM);
        let buffer = size("debug mesh", (CAPACITY * std::mem::size_of::<DebugVertex>()) as u64, wgpu::BufferUsages::VERTEX);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("debug"),
            entries: &[wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("debug"), layout: &layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }] });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("debug"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("debug"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];
        let pipelines = [wgpu::PrimitiveTopology::TriangleList, wgpu::PrimitiveTopology::LineList].map(|topology| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("debug"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<DebugVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs }],
                },
                primitive: wgpu::PrimitiveState { topology, cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: false, depth_compare: wgpu::CompareFunction::Always, stencil: Default::default(), bias: Default::default() }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview: None,
                cache: None,
            })
        });
        DebugPass { pipelines, bind_group, uniform, buffer, triangles: 0, lines: 0 }
    }

    pub fn set(&mut self, queue: &wgpu::Queue, triangles: &[DebugVertex], lines: &[DebugVertex]) {
        let mut all = [triangles, lines].concat();
        all.truncate(CAPACITY);
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&all));
        self.triangles = triangles.len().min(all.len()) as u32;
        self.lines = all.len() as u32 - self.triangles;
    }

    /// The H overlay's arrows and shapes; its lines have no triangles.
    pub fn stats(&self, rows: &mut Vec<crate::stats::Row>) {
        let draws = (self.triangles > 0) as u32 + (self.lines > 0) as u32;
        crate::stats::add(rows, "debug shapes", (0, 0), draws as u64, self.triangles as u64 / 3, draws);
    }

    pub fn draw(&self, queue: &wgpu::Queue, view_proj: &[[f32; 4]; 4], pass: &mut wgpu::RenderPass<'_>) {
        queue.write_buffer(&self.uniform, 0, bytemuck::cast_slice(view_proj));
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        let end = self.triangles + self.lines;
        for (pipeline, range) in self.pipelines.iter().zip([0..self.triangles, self.triangles..end]) {
            if !range.is_empty() {
                pass.set_pipeline(pipeline);
                pass.draw(range, 0..1);
            }
        }
    }
}
