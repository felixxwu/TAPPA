//! Runs the ground shader's noise on the GPU, because its precision far from the level's centre is what can go wrong.

use std::collections::HashSet;
use wgpu::util::DeviceExt;

const SIDE: usize = 32;

fn noise_on_gpu(gpu: &render::Gpu, corner: f32) -> Vec<f32> {
    let src = render::gl::level_source(include_str!("../shaders/terrain.wgsl"), false)
        + "
@group(0) @binding(20) var<storage, read_write> cells: array<f32>;
@group(0) @binding(21) var<uniform> corner: vec4<f32>;
@compute @workgroup_size(1)
fn sample_cells(@builtin(global_invocation_id) id: vec3<u32>) {
    cells[id.y * 32u + id.x] = gn(corner.xy + vec2<f32>(id.xy));
}";
    let device = &gpu.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(src.into()) });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("sample_cells"),
        compilation_options: Default::default(),
        cache: None,
    });
    let size = (SIDE * SIDE * 4) as u64;
    let buffer = |usage| device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false });
    let cells = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
    let read = buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
    let at = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&[corner, corner, 0.0, 0.0]),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry { binding: 20, resource: cells.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 21, resource: at.as_entire_binding() },
        ],
    });
    let mut enc = device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(SIDE as u32, SIDE as u32, 1);
    }
    enc.copy_buffer_to_buffer(&cells, 0, &read, 0, size);
    gpu.queue.submit([enc.finish()]);
    read.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::Wait).unwrap();
    let values = bytemuck::cast_slice(&read.slice(..).get_mapped_range()).to_vec();
    values
}

#[test]
fn ground_noise_stays_random_far_from_the_level_centre() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(render::Gpu::new(false))) else { return };
    if gpu.gl {
        return;
    }
    for corner in [0.0, 1_000.0, -1_000.0, 10_000.0, 48_000.0, -48_000.0] {
        let v = noise_on_gpu(&gpu, corner);
        let distinct = v.iter().map(|x| x.to_bits()).collect::<HashSet<_>>().len();
        let repeats = (0..v.len() - SIDE).filter(|&i| (v[i] - v[i + SIDE]).abs() < 0.004).count();
        assert!(distinct > v.len() / 2, "cell {corner}: {distinct} different values in {} cells", v.len());
        assert!(repeats < v.len() / 20, "cell {corner}: {repeats} cells repeat the one before them, which draws as stripes");
    }
}
