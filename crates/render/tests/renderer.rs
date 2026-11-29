use glam::{Mat4, Vec3};
use render::buffers::SlotPool;
use render::stream::Stream;
use render::{cull_cpu, Assets, Camera, Config, Gpu, Instance, InstanceChange, MeshSource, Renderer, TerrainLevel, Vertex};

fn tri(scale: f32) -> Vec<Vertex> {
    [[0.0, 0.0, 0.0], [scale, 0.0, 0.0], [0.0, scale, 0.0]]
        .iter()
        .map(|&pos| Vertex { pos, normal: [0.0, 0.0, 1.0], ..Default::default() })
        .collect()
}

fn assets() -> Assets {
    Assets {
        meshes: vec![
            MeshSource { vertices: tri(1.0), lods: vec![vec![0, 1, 2], vec![0, 1, 2], vec![0, 1, 2]], ..Default::default() },
            MeshSource { vertices: tri(2.0), lods: vec![vec![0, 1, 2]], ..Default::default() },
        ],
        terrain: vec![TerrainLevel { vertex_count: 3, vertex_bytes: 96, indices: vec![0, 1, 2], slots: 4 }],
        textures: vec![],
        ..Default::default()
    }
}

fn camera(eye: Vec3, target: Vec3, batches: u32) -> Camera {
    let view = Mat4::look_at_rh(eye, target, Vec3::Y);
    let vp = Mat4::perspective_rh(1.0, 16.0 / 9.0, 0.5, 400.0) * view;
    let (r0, r1, r2, r3) = (vp.row(0), vp.row(1), vp.row(2), vp.row(3));
    let planes = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2].map(|p| (p / p.truncate().length()).to_array());
    Camera {
        planes,
        pos_radius: [eye.x, eye.y, eye.z, 1.0],
        view_proj: vp.to_cols_array_2d(),
        info: [0, batches, 0, 0],
    }
}

fn scene(r: &Renderer, terrain_slot: u32) -> Vec<Instance> {
    let mut out = Vec::new();
    for i in 0..600u32 {
        let (x, z) = ((i % 30) as f32 * 9.0 - 100.0, (i / 30) as f32 * 11.0 - 100.0);
        let (mesh_id, draw_distance, lod_range) = match i % 3 {
            0 => (r.batches.mesh_id(0), 300.0, 40.0),
            1 => (r.batches.mesh_id(1), 150.0, 0.0),
            _ => (r.batches.terrain_id(0), 250.0, 0.0),
        };
        out.push(Instance {
            rows: [[1.0, 0.0, 0.0, x], [0.0, 1.0, 0.0, (i % 7) as f32], [0.0, 0.0, 1.0, z]],
            mesh_id,
            draw_distance,
            lod_range,
            custom: terrain_slot as f32,
        });
    }
    out
}

#[test]
fn gpu_counts_match_cull_cpu() {
    if std::env::var("TAPPA_GPU").as_deref() != Ok("1") {
        eprintln!("TAPPA_GPU != 1, skipping");
        return;
    }
    let fallback = std::env::var("TAPPA_GPU_FALLBACK").as_deref() == Ok("1");
    let gpu = pollster::block_on(Gpu::new(fallback)).expect("no adapter");
    let cfg = Config { max_instances: 4096, ..Default::default() };
    let mut renderer = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), cfg).unwrap();
    let slot = renderer.alloc_slot(0).unwrap();
    let records = scene(&renderer, slot);
    let mut changes = vec![InstanceChange::TerrainVertices { level: 0, slot, bytes: vec![0; 96] }];
    changes.extend(records.iter().enumerate().map(|(i, r)| InstanceChange::Set(i as u32, *r)));

    let batches = renderer.batch_count();
    let samples = [
        (Vec3::new(0.0, 5.0, -150.0), Vec3::new(0.0, 0.0, 0.0)),
        (Vec3::new(-90.0, 10.0, -90.0), Vec3::new(50.0, 0.0, 50.0)),
        (Vec3::new(30.0, 60.0, 0.0), Vec3::new(30.0, 0.0, 1.0)),
        (Vec3::new(160.0, 3.0, 40.0), Vec3::new(-100.0, 0.0, 40.0)),
        (Vec3::new(0.0, 5.0, 300.0), Vec3::new(0.0, 0.0, 200.0)),
    ];
    let mut seen_nonzero = false;
    for (n, (eye, target)) in samples.iter().enumerate() {
        let mut cam = camera(*eye, *target, batches);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        renderer.frame(&cam, if n == 0 { &changes } else { &[] }, &mut enc);
        gpu.queue.submit([enc.finish()]);
        assert_eq!(renderer.pending(), 0);
        cam.info[0] = renderer.instance_capacity();
        let expected = cull_cpu(&records, &cam);
        let got = pollster::block_on(renderer.read_counts());
        assert_eq!(got, expected, "camera sample {n}");
        seen_nonzero |= expected.iter().any(|&c| c > 0);
    }
    assert!(seen_nonzero);
}

#[test]
fn slot_pool_hands_out_each_slot_once() {
    let mut pool = SlotPool::new(3);
    let mut got: Vec<u32> = (0..3).map(|_| pool.alloc().unwrap()).collect();
    assert!(pool.alloc().is_none());
    got.sort();
    assert_eq!(got, [0, 1, 2]);
    pool.release(1);
    pool.release(1);
    assert_eq!(pool.free_count(), 1);
    assert_eq!(pool.alloc(), Some(1));
}

#[test]
fn stream_releases_in_order_within_budget() {
    let mut stream = Stream::new(100);
    let chunk = |n| InstanceChange::TerrainVertices { level: 0, slot: 0, bytes: vec![0; n] };
    stream.push(&[chunk(60), chunk(60), InstanceChange::Clear(0), chunk(500)]);
    assert_eq!(stream.take().len(), 1);
    assert_eq!(stream.take().len(), 1);
    assert_eq!(stream.take().len(), 1);
    assert_eq!(stream.take().len(), 1);
    assert_eq!(stream.pending(), 0);
}

#[test]
fn offscreen_target_and_ui_hook_draw_into_their_textures() {
    if std::env::var("TAPPA_GPU").as_deref() != Ok("1") {
        return;
    }
    let gpu = pollster::block_on(Gpu::new(false)).expect("no adapter");
    let target = render::TextureTarget::new(&gpu.device, (4, 2));
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    drop(target.pass(&mut enc, Some(wgpu::Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 })));
    gpu.queue.submit([enc.finish()]);
    let px = pollster::block_on(target.read(&gpu.device, &gpu.queue));
    assert_eq!(px.len(), 4 * 2 * 4);
    assert_eq!(&px[..4], &[255, 0, 0, 255]);

    let renderer = Renderer::new(&gpu.device, &gpu.queue, &assets()).unwrap();
    let mut ran = 0;
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    renderer.draw_over(&mut enc, &mut |_| ran += 1);
    gpu.queue.submit([enc.finish()]);
    assert_eq!(ran, 1);
}
