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
    let vp = Mat4::perspective_rh(1.0, 16.0 / 9.0, 400.0, 0.5) * view;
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
    counts_match_cull_cpu(false);
}

#[test]
fn gl_path_counts_match_cull_cpu() {
    counts_match_cull_cpu(true);
}

fn counts_match_cull_cpu(gl: bool) {
    let fallback = std::env::var("TAPPA_GPU_FALLBACK").as_deref() == Ok("1");
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(fallback))) else { return };
    let cfg = Config { max_instances: 4096, gl, ..Default::default() };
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
fn changes_to_far_apart_slots_each_land_in_their_own_slot() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(std::env::var("TAPPA_GPU_FALLBACK").as_deref() == Ok("1")))) else { return };
    let mut renderer = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), Config { max_instances: 4096, ..Default::default() }).unwrap();
    let spread = |i: usize| (i / 10 * 200 + i % 10) as u32;
    let mut table: Vec<Instance> = vec![bytemuck::Zeroable::zeroed(); 4096];
    let all = scene(&renderer, 0);
    let placed: Vec<InstanceChange> = all[..200].iter().enumerate().map(|(i, r)| InstanceChange::Set(spread(i), *r)).collect();
    let swapped: Vec<InstanceChange> = (0..200).step_by(3).map(|i| if i % 2 == 0 { InstanceChange::Clear(spread(i)) } else { InstanceChange::Set(spread(i), all[i + 201]) }).collect();
    let many: Vec<InstanceChange> = (0..4096).map(|i| InstanceChange::Set(i as u32, all[i % 600])).collect();
    let mut cam = camera(Vec3::new(0.0, 60.0, -150.0), Vec3::ZERO, renderer.batch_count());
    for changes in [placed, swapped.clone(), many, swapped] {
        for change in &changes {
            match change {
                InstanceChange::Set(i, r) => table[*i as usize] = *r,
                InstanceChange::Clear(i) => table[*i as usize] = bytemuck::Zeroable::zeroed(),
                InstanceChange::TerrainVertices { .. } => unreachable!(),
            }
        }
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        renderer.frame(&cam, &changes, &mut enc);
        gpu.queue.submit([enc.finish()]);
        cam.info[0] = renderer.instance_capacity();
        let expected = cull_cpu(&table, &cam);
        assert!(expected.iter().sum::<u32>() > 50, "most of the scene is in view");
        assert_eq!(pollster::block_on(renderer.read_counts()), expected);
    }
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
    stream.push(vec![chunk(60), chunk(60), InstanceChange::Clear(0), chunk(500)]);
    assert_eq!(stream.take().len(), 1);
    assert_eq!(stream.take().len(), 1);
    assert_eq!(stream.take().len(), 1);
    assert_eq!(stream.take().len(), 1);
    assert_eq!(stream.pending(), 0);
}

#[test]
fn offscreen_target_and_ui_hook_draw_into_their_textures() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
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

#[test]
fn smoke_between_the_camera_and_the_car_covers_the_car() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let cfg = Config { width: 64, height: 64, ..Default::default() };
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), cfg).unwrap();
    let corner = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4], ..Default::default() };
    let wall = render::car::CarPart {
        vertices: vec![corner(-5.0, -5.0), corner(5.0, -5.0), corner(5.0, 5.0), corner(-5.0, 5.0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
        color: [1.0; 4],
        wheel: false,
        wheel_index: 0,
    };
    r.set_car(&render::CarSource { parts: vec![wall], ..Default::default() }).unwrap();
    r.set_effects();
    let car = r.car_mut().unwrap();
    car.pose = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
    car.visible = true;
    let cam = camera(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, r.batch_count());
    let mut centre = |smoke_z: Option<f32>| {
        let fx = &mut r.effects_mut().unwrap().fx;
        fx.params.smoke_color = [1.0, 0.0, 0.0, 1.0];
        fx.params.smoke_size = 2.0;
        let mut smoke = render::emitters::EngineSmoke::new(&fx.params, 0, 0);
        if let Some(z) = smoke_z {
            smoke.pool.emit(render::emitters::Smoke { pos: Vec3::new(0.0, 0.0, z), vel: Vec3::ZERO, life: 1.0, max_life: 1.0 });
        }
        fx.smoke = Some(smoke);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&cam, &[], &mut enc);
        gpu.queue.submit([enc.finish()]);
        let px = pollster::block_on(r.read_color());
        px[(32 * 64 + 32) * 4..][..3].to_vec()
    };
    let bare = centre(None);
    assert!(bare.iter().all(|&c| c > 0), "the car wall is not in view: {bare:?}");
    assert_ne!(centre(Some(3.0)), bare, "smoke in front of the car is hidden");
    assert_eq!(centre(Some(-6.0)), bare, "smoke behind the car shows through it");
}

#[test]
fn a_suspension_piece_is_drawn_where_its_wheel_has_carried_it() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let cfg = Config { width: 64, height: 64, ..Default::default() };
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), cfg).unwrap();
    let corner = |t: f32, across: f32| Vertex { pos: [across, 0.0, 0.0], u: t, normal: [0.0, 0.0, 1.0], v: 1.0, color: [1.0; 4] };
    let rig = render::car::Rig {
        vertices: vec![corner(0.0, -1.0), corner(0.0, 1.0), corner(1.0, 1.0), corner(1.0, -1.0)],
        indices: vec![0, 1, 2, 0, 2, 3, 2, 1, 0, 3, 2, 0],
        pose: std::sync::Arc::new(|wheels, _| {
            let [x, y, z] = wheels[0].hub;
            vec![[[0.0; 4]; 3], [[1.0, 0.0, 0.0, x], [0.0, 1.0, 0.0, y - 1.0], [0.0, 2.0, 0.0, z]]]
        }),
    };
    let wheel = render::car::WheelMount { hub: [0.0; 3], radius: 0.3, width: 0.2, front: false, room: f32::INFINITY };
    r.set_car(&render::CarSource { parts: vec![], wheels: vec![wheel], rig: Some(rig) }).unwrap();
    let cam = camera(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, r.batch_count());
    let mut centre = |x: f32| {
        r.car_mut().unwrap().wheels[0].hub[0] = x;
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&cam, &[], &mut enc);
        gpu.queue.submit([enc.finish()]);
        let px = pollster::block_on(r.read_color());
        px[(32 * 64 + 32) * 4..][..3].to_vec()
    };
    let empty = centre(20.0);
    let here = centre(0.0);
    assert_ne!(here, empty, "the piece is not drawn at its wheel");
    assert_eq!(centre(20.0), empty, "the piece stayed behind when its wheel moved");
    assert_eq!(centre(0.0), here);
}

#[test]
fn smoke_in_front_of_a_ghost_car_is_not_tinted_by_it_and_smoke_behind_shows_through() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let cfg = Config { width: 64, height: 64, ..Default::default() };
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), cfg).unwrap();
    let corner = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4], ..Default::default() };
    let wall = render::car::CarPart {
        vertices: vec![corner(-5.0, -5.0), corner(5.0, -5.0), corner(5.0, 5.0), corner(-5.0, 5.0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
        color: [0.0, 1.0, 0.0, 1.0],
        wheel: false,
        wheel_index: 0,
    };
    let source = render::CarSource { parts: vec![wall], ..Default::default() };
    r.set_ghost(Some(&source), 0.5).unwrap();
    r.set_player_ghost("p", Some(&source), 0.5).unwrap();
    r.set_effects();
    let cam = camera(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, r.batch_count());
    let mut centre = |player: Option<bool>, smoke_z: Option<f32>| {
        r.ghost_mut().unwrap().visible = player == Some(false);
        r.player_ghost_mut("p").unwrap().visible = player == Some(true);
        let fx = &mut r.effects_mut().unwrap().fx;
        fx.params.smoke_color = [1.0, 0.0, 0.0, 1.0];
        fx.params.smoke_size = 2.0;
        let mut smoke = render::emitters::EngineSmoke::new(&fx.params, 0, 0);
        if let Some(z) = smoke_z {
            smoke.pool.emit(render::emitters::Smoke { pos: Vec3::new(0.0, 0.0, z), vel: Vec3::ZERO, life: 1.0, max_life: 1.0 });
        }
        fx.smoke = Some(smoke);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&cam, &[], &mut enc);
        gpu.queue.submit([enc.finish()]);
        let px = pollster::block_on(r.read_color());
        px[(32 * 64 + 32) * 4..][..3].to_vec()
    };
    let smoke_alone = centre(None, Some(3.0));
    for player in [false, true] {
        let bare = centre(Some(player), None);
        assert!(bare[1] > 0, "the ghost is not in view: {bare:?}");
        assert_eq!(centre(Some(player), Some(3.0)), smoke_alone, "player {player}: the ghost is painted over smoke in front of it");
        assert_ne!(centre(Some(player), Some(-6.0)), bare, "player {player}: smoke behind the see-through ghost is hidden");
    }
}

#[test]
fn the_draped_shadow_darkens_the_ground_under_the_car_and_not_beyond_it() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let cfg = Config { width: 64, height: 64, ..Default::default() };
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), cfg).unwrap();
    let corner = |x: f32, z: f32| Vertex { pos: [x, 0.0, z], normal: [0.0, 1.0, 0.0], color: [1.0; 4], ..Default::default() };
    let floor = render::car::CarPart {
        vertices: vec![corner(-20.0, -20.0), corner(20.0, -20.0), corner(20.0, 20.0), corner(-20.0, 20.0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
        color: [0.8; 4],
        wheel: false,
        wheel_index: 0,
    };
    r.set_car(&render::CarSource { parts: vec![floor], ..Default::default() }).unwrap();
    let pose = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
    let cam = camera(Vec3::new(0.0, 10.0, 0.1), Vec3::ZERO, r.batch_count());
    let mut shot = |shadow: Option<render::Shadow>| {
        let car = r.car_mut().unwrap();
        (car.pose, car.visible, car.shadow) = (pose, true, shadow);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&cam, &[], &mut enc);
        gpu.queue.submit([enc.finish()]);
        let px = pollster::block_on(r.read_color());
        move |x: usize, y: usize| px[(y * 64 + x) * 4]
    };
    let bare = shot(None);
    let shaded = shot(render::Shadow::drape(&pose, [1.8, 4.0], 0.3, 0.55, 6.0, |_, _| 0.0));
    for (x, y) in [(32, 32), (32, 24), (32, 40)] {
        assert!(shaded(x, y) < bare(x, y), "no shadow at {x},{y}: {} {}", shaded(x, y), bare(x, y));
    }
    for (x, y) in [(2, 32), (62, 32), (32, 2), (32, 62)] {
        assert_eq!(shaded(x, y), bare(x, y), "shadow leaks to {x},{y}");
    }
}

#[test]
fn the_headlight_beam_lights_the_pace_ghost_and_the_other_players_cars_but_not_the_car_casting_it() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let cfg = Config { width: 64, height: 64, ..Default::default() };
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), cfg).unwrap();
    let corner = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4], ..Default::default() };
    let wall = render::car::CarPart {
        vertices: vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
        color: [0.8; 4],
        wheel: false,
        wheel_index: 0,
    };
    let source = render::CarSource { parts: vec![wall], ..Default::default() };
    let at_z = |z: f32| [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, z];
    r.set_car(&source).unwrap();
    r.set_ghost(Some(&source), 1.0).unwrap();
    r.set_player_ghost("p", Some(&source), 1.0).unwrap();
    let cone = render::Cone { apex: [0.0, 0.0, 10.0], dir: [0.0, 0.0, -1.0], right: [1.0, 0.0, 0.0], separation: 1.0, color: [1.0; 3], range: 100.0, half_distance: 100.0, cos_inner: 0.95, cos_outer: 0.8, amount: 1.0, sides: [1.0; 2] };
    let cam = camera(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, r.batch_count());
    let dark = render::Light { world: [0.0; 3], ..Default::default() };
    let mut brightness = |player: bool, cone: Option<render::Cone>| {
        let car = r.car_mut().unwrap();
        (car.pose, car.visible, car.cone) = (at_z(12.0), true, cone);
        let ghost = r.ghost_mut().unwrap();
        (ghost.pose, ghost.visible, ghost.light) = (at_z(0.0), !player, dark);
        let other = r.player_ghost_mut("p").unwrap();
        (other.pose, other.visible, other.light) = (at_z(0.0), player, dark);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&cam, &[], &mut enc);
        gpu.queue.submit([enc.finish()]);
        pollster::block_on(r.read_color())[(32 * 64 + 32) * 4]
    };
    for player in [false, true] {
        let (off, on) = (brightness(player, None), brightness(player, Some(cone)));
        assert!(on > off + 50, "player car: {player}, lights off {off}, on {on}");
    }
    let mut own_nose = |cone: Option<render::Cone>| {
        let car = r.car_mut().unwrap();
        (car.pose, car.cone, car.light) = (at_z(0.0), cone, dark);
        r.ghost_mut().unwrap().visible = false;
        r.player_ghost_mut("p").unwrap().visible = false;
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&cam, &[], &mut enc);
        gpu.queue.submit([enc.finish()]);
        pollster::block_on(r.read_color())[(32 * 64 + 32) * 4]
    };
    assert_eq!(own_nose(Some(cone)), own_nose(None), "the car's own bodywork inside its beam");
}

#[test]
fn an_exhaust_flash_and_the_brake_lamps_light_the_cars_at_night_but_not_by_day() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let cfg = Config { width: 64, height: 64, ..Default::default() };
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), cfg).unwrap();
    let corner = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4], ..Default::default() };
    let wall = render::car::CarPart {
        vertices: vec![corner(-4.0, -4.0), corner(4.0, -4.0), corner(4.0, 4.0), corner(-4.0, 4.0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
        color: [0.5, 0.5, 0.5, 1.0],
        wheel: false,
        wheel_index: 0,
    };
    let source = render::CarSource { parts: vec![wall], ..Default::default() };
    let at_x = |x: f32| [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, 0.0, 0.0];
    r.set_car(&source).unwrap();
    r.set_ghost(Some(&source), 1.0).unwrap();
    r.set_effects();
    let fx = &mut r.effects_mut().unwrap().fx;
    let p = &mut fx.params;
    (p.flames_enabled, p.flash_color, p.flash_strength, p.flash_range, p.flash_seconds) = (true, [1.0; 4], 0.8, 20.0, 0.1);
    let cam = camera(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, r.batch_count());
    let mut cuts = 0;
    let mut brightness = |player: bool, world: f32, z: f32, flash: bool, brake: f32| {
        let light = render::Light { world: [world; 3], ..Default::default() };
        let (car, ghost) = if player { (0.0, 50.0) } else { (50.0, 0.0) };
        let c = r.car_mut().unwrap();
        (c.pose, c.visible, c.light) = (at_x(car), true, light);
        let look = render::LampLook { tail_color: [1.0, 0.0, 0.0], glow_strength: 0.8, glow_range: 20.0, ..Default::default() };
        c.lamps = render::Lamps { tail: vec![[-car, 0.0, z, 1.0]], brake, look, ..Default::default() };
        let g = r.ghost_mut().unwrap();
        (g.pose, g.visible, g.light) = (at_x(ghost), true, light);
        cuts += flash as i64;
        let fx = &mut r.effects_mut().unwrap().fx;
        fx.pipes = vec![glam::Vec4::new(0.0, 0.0, z, 0.0)];
        let mut car = render::emitters::CarIn::at_rest(Vec3::ZERO);
        car.limiter_cuts = cuts;
        fx.tick(1.0, &[], &car, false);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&cam, &[], &mut enc);
        gpu.queue.submit([enc.finish()]);
        let px = (44 * 64 + 40) * 4;
        let color = pollster::block_on(r.read_color());
        [color[px], color[px + 1]]
    };
    for player in [true, false] {
        brightness(player, 0.1, 4.0, false, 0.0);
        let [off, flash, brake] = [(false, 0.0), (true, 0.0), (false, 1.0)].map(|(flash, brake)| brightness(player, 0.1, 4.0, flash, brake));
        assert!(flash[0] > off[0] + 40, "player car: {player}, no flash {off:?}, flash {flash:?}");
        assert!(brake[0] > off[0] + 40 && brake[1] <= off[1] + 2, "player car: {player}, no brake {off:?}, brake {brake:?}");
        let day = [(false, 0.0), (true, 0.0), (false, 1.0)].map(|(flash, brake)| brightness(player, 1.0, 4.0, flash, brake));
        assert_eq!(day, [day[0]; 3], "player car: {player}, by day");
        let behind = [(false, 0.0), (true, 0.0), (false, 1.0)].map(|(flash, brake)| brightness(player, 0.1, -4.0, flash, brake));
        assert_eq!(behind, [behind[0]; 3], "player car: {player}, bodywork facing away from the light");
    }
}

#[test]
fn a_headlight_aimed_at_the_camera_glares_unless_something_stands_in_front_of_it() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let cfg = Config { width: 96, height: 64, ..Default::default() };
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), cfg).unwrap();
    r.set_post([96.0, 64.0], &render::Grade::default());
    let corner = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4], ..Default::default() };
    let wall = render::car::CarPart {
        vertices: vec![corner(-0.5, -0.5), corner(0.5, -0.5), corner(0.5, 0.5), corner(-0.5, 0.5)],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
        color: [0.0, 0.0, 0.0, 1.0],
        wheel: false,
        wheel_index: 0,
    };
    let source = render::CarSource { parts: vec![wall], ..Default::default() };
    r.set_car(&source).unwrap();
    r.set_ghost(Some(&source), 1.0).unwrap();
    let facing = |z: f32| [-1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, z];
    let dark = render::Light { world: [0.0; 3], ..Default::default() };
    let cam = camera(Vec3::new(0.0, 0.0, 8.0), Vec3::ZERO, r.batch_count());
    let mut beside_the_lamp = |level: f32, blocked: bool| {
        let car = r.car_mut().unwrap();
        (car.pose, car.visible, car.light) = (facing(0.0), true, dark);
        car.lamps = render::Lamps { head: vec![[0.0, 0.0, -0.2, 1.0]], head_level: level, ..Default::default() };
        let ghost = r.ghost_mut().unwrap();
        (ghost.pose, ghost.visible, ghost.light) = ([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 4.0], blocked, dark);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&cam, &[], &mut enc);
        gpu.queue.submit([enc.finish()]);
        pollster::block_on(r.read_color())[(32 * 96 + 72) * 4]
    };
    let [off, on, blocked] = [(0.0, false), (1.0, false), (1.0, true)].map(|(level, wall)| beside_the_lamp(level, wall));
    assert!(on > off + 30, "off {off}, on {on}");
    assert_eq!(blocked, off, "a lamp hidden behind a wall");
}

#[test]
fn the_headlight_beam_is_dimmer_past_its_half_distance_but_still_reaches_on() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), Config { width: 64, height: 64, ..Default::default() }).unwrap();
    let corner = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4], ..Default::default() };
    let wall = render::car::CarPart {
        vertices: vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
        color: [0.8; 4],
        wheel: false,
        wheel_index: 0,
    };
    let source = render::CarSource { parts: vec![wall], ..Default::default() };
    r.set_car(&source).unwrap();
    r.set_ghost(Some(&source), 1.0).unwrap();
    let cam = camera(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, r.batch_count());
    let mut lit_from = |distance: f32, half_distance: f32| {
        let cone = render::Cone { apex: [0.0, 0.0, distance], dir: [0.0, 0.0, -1.0], right: [1.0, 0.0, 0.0], separation: 0.0, color: [1.0; 3], range: 1000.0, half_distance, cos_inner: 0.95, cos_outer: 0.8, amount: 1.0, sides: [1.0; 2] };
        let car = r.car_mut().unwrap();
        (car.pose, car.visible, car.cone) = ([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, distance + 2.0], true, Some(cone));
        let ghost = r.ghost_mut().unwrap();
        (ghost.visible, ghost.light) = (true, render::Light { world: [0.0; 3], ..Default::default() });
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&cam, &[], &mut enc);
        gpu.queue.submit([enc.finish()]);
        pollster::block_on(r.read_color())[(32 * 64 + 32) * 4]
    };
    let [near, far, long_beam, gone] = [(10.0, 20.0), (40.0, 20.0), (40.0, 500.0), (1000.0, 500.0)].map(|(d, h)| lit_from(d, h));
    assert!(near > far + 20 && far > gone, "near {near}, far {far}, out of range {gone}");
    assert!(long_beam > far + 20, "a longer half distance {long_beam} against {far}");
}

#[test]
fn a_tyre_mark_stays_darker_than_the_ground_in_the_headlight_beam() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let cfg = Config { width: 64, height: 64, ..Default::default() };
    let corner = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color: [0.2, 0.2, 0.2, 1.0], ..Default::default() };
    let ground = vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
    let mut world = assets();
    world.meshes[0] = MeshSource { vertices: ground, lods: vec![vec![0, 1, 2, 0, 2, 3]], pipe: render::Pipe::Prop, ..Default::default() };
    let look = render::params::Look { frame_size_m: 600.0, frame_n: 601.0, tree_draw_m: 1500.0, tree_fade_m: 60.0, fog_end_m: 1500.0, fog_curve: 1.5, trees: vec![] };
    world.material.params = render::params::table(&look);
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &world, cfg).unwrap();
    let ground = Instance { rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]], mesh_id: r.batches.mesh_id(0), draw_distance: 100.0, lod_range: 0.0, custom: 0.0 };
    r.set_car(&render::CarSource::default()).unwrap();
    r.set_effects();
    let cone = render::Cone { apex: [0.0, 0.0, 10.0], dir: [0.0, 0.0, -1.0], right: [1.0, 0.0, 0.0], separation: 1.0, color: [1.0; 3], range: 100.0, half_distance: 100.0, cos_inner: 0.95, cos_outer: 0.8, amount: 1.0, sides: [1.0; 2] };
    let cam = camera(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, r.batch_count());
    let mut brightness = |alpha: f32, cone: Option<render::Cone>| {
        r.car_mut().unwrap().cone = cone;
        let point = |y: f32| render::emitters::Point { left: Vec3::new(-1.0, y, 0.1), right: Vec3::new(1.0, y, 0.1), connected: true, alpha };
        let mut ribbon = render::emitters::Ribbon::default();
        ribbon.points.extend([point(-1.0), point(1.0)]);
        r.effects_mut().unwrap().fx.marks.ribbons = vec![ribbon];
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&cam, &[InstanceChange::Set(0, ground)], &mut enc);
        gpu.queue.submit([enc.finish()]);
        pollster::block_on(r.read_color())[(32 * 64 + 32) * 4]
    };
    let (unlit, bare, marked) = (brightness(0.0, None), brightness(0.0, Some(cone)), brightness(0.6, Some(cone)));
    assert!(bare > unlit + 20, "the beam misses the ground: {bare} lit, {unlit} unlit");
    assert!(marked < bare, "the mark glows: {marked} against the ground's {bare}");
}

#[test]
fn a_ticket_photo_is_kept_in_its_own_cell_and_shows_a_car_hidden_from_its_driver() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), Config { width: 64, height: 64, ..Default::default() }).unwrap();
    let corner = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4], ..Default::default() };
    let wall = render::car::CarPart {
        vertices: vec![corner(-50.0, -50.0), corner(50.0, -50.0), corner(50.0, 50.0), corner(-50.0, 50.0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
        color: [0.9, 0.2, 0.2, 1.0],
        wheel: false,
        wheel_index: 0,
    };
    r.set_car(&render::CarSource { parts: vec![wall], ..Default::default() }).unwrap();
    let car = r.car_mut().unwrap();
    car.pose = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
    (car.visible, car.body_hidden) = (true, true);
    let main = camera(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, r.batch_count());
    let frame = |r: &mut Renderer| {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&main, &[], &mut enc);
        gpu.queue.submit([enc.finish()]);
    };
    frame(&mut r);
    assert!(r.photos().is_none(), "no sheet until the first photo");
    r.take_photo(6, main);
    frame(&mut r);
    frame(&mut r);
    assert!(r.car().unwrap().body_hidden);
    let sheet = render::TextureTarget::new(&gpu.device, (10, 4));
    let mut ui = render::UiPass::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8Unorm, 1, 1, &[255]);
    ui.set_photos(&gpu.device, r.photos().unwrap());
    let mut list = ui::DrawList::default();
    list.photos = vec![true; 10];
    for cell in 0..10 {
        assert!(list.photo(cell, ui::Rect::new((cell % 5) as f32 * 2.0, (cell / 5) as f32 * 2.0, 2.0, 2.0), [1.0; 4]));
    }
    ui.prepare(&gpu.device, &gpu.queue, &list.quads, [10.0, 4.0]);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    ui.draw(&mut sheet.pass(&mut enc, Some(wgpu::Color::BLACK)));
    gpu.queue.submit([enc.finish()]);
    let px = pollster::block_on(sheet.read(&gpu.device, &gpu.queue));
    let red = |cell: usize| px[((cell / 5) * 2 * 10 + (cell % 5) * 2) * 4];
    let lit: Vec<usize> = (0..10).filter(|&c| red(c) > 5).collect();
    assert_eq!(lit, [6]);
}

#[test]
fn the_rear_mirror_draws_a_second_view_and_insets_it_top_centre() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let cfg = Config { width: 64, height: 64, ..Default::default() };
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), cfg).unwrap();
    let corner = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4], ..Default::default() };
    let wall = render::car::CarPart {
        vertices: vec![corner(-5.0, -5.0), corner(5.0, -5.0), corner(5.0, 5.0), corner(-5.0, 5.0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        texture: None,
        color: [0.9, 0.2, 0.2, 1.0],
        wheel: false,
        wheel_index: 0,
    };
    r.set_car(&render::CarSource { parts: vec![wall], ..Default::default() }).unwrap();
    let car = r.car_mut().unwrap();
    car.pose = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
    car.visible = true;
    let main = camera(Vec3::new(0.0, 0.0, -6.0), Vec3::new(0.0, 0.0, -100.0), r.batch_count());
    let rear = camera(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, r.batch_count());
    let mirror = render::mirror::Config { width_frac: 0.5, aspect: 2.0, top_frac: 0.0, eye_height_m: 1.9, eye_back_m: 0.4, pitch_down_deg: 4.0, fov_deg: 32.0, away: 0.0 };
    let shot = |r: &mut Renderer, mirror_cam: Option<Camera>, away: f32| {
        r.set_mirror(mirror_cam, render::mirror::Config { away, ..mirror });
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&main, &[], &mut enc);
        gpu.queue.submit([enc.finish()]);
        pollster::block_on(r.read_color())
    };
    let px = shot(&mut r, Some(rear), 0.0);
    let at = |px: &[u8], x: usize, y: usize| px[(y * 64 + x) * 4..][..3].to_vec();
    let inside = at(&px, 32, 8);
    assert!(inside.iter().any(|&c| c > 5), "mirror inset empty: {inside:?}");
    assert!(at(&px, 32, 40).iter().all(|&c| c == 0), "mirror leaked outside its inset");
    assert!(at(&px, 8, 8).iter().all(|&c| c == 0), "mirror leaked outside its inset");
    let half = shot(&mut r, Some(rear), 0.5);
    assert!(at(&half, 32, 12).iter().all(|&c| c == 0), "half away, its lower half is empty");
    assert_ne!(half, px);
    let away = shot(&mut r, Some(rear), 1.0);
    assert!((0..64).all(|x| (0..64).all(|y| at(&away, x, y).iter().all(|&c| c == 0))), "fully away it is off the top");
    let hidden = shot(&mut r, None, 0.0);
    assert!(at(&hidden, 32, 8).iter().all(|&c| c == 0), "mirror still drawn when hidden");
}

#[test]
fn scenery_smears_only_when_the_camera_moves() {
    use render::motion::Motion;
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    for gl in [false, true] {
        let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), Config { width: 64, height: 64, max_instances: 64, gl, ..Default::default() }).unwrap();
        r.set_post([64.0, 64.0], &render::post::Grade::default());
        let see = |x: f32| camera(Vec3::new(x, 0.5, 4.0), Vec3::new(x, 0.5, 0.0), r.batch_count());
        let (last, now) = (see(-0.3), see(0.0));
        let one = Instance { rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]], mesh_id: r.batches.mesh_id(1), draw_distance: 100.0, lod_range: 0.0, custom: 0.0 };
        let mut shot = |motion: Option<Motion>| {
            r.set_motion(motion);
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            r.frame(&now, &[InstanceChange::Set(0, one)], &mut enc);
            gpu.queue.submit([enc.finish()]);
            pollster::block_on(r.read_color())
        };
        let sharp = shot(None);
        assert!(sharp.chunks(4).any(|p| p != &sharp[..4]), "the triangle is not in view, gl {gl}");
        assert_eq!(shot(Some(Motion::between(&now, &now, 1.0))), sharp, "a still camera, gl {gl}");
        assert_ne!(shot(Some(Motion::between(&last, &now, 1.0))), sharp, "a moving camera, gl {gl}");
    }
}

#[test]
fn the_players_car_stays_sharp_but_dust_in_front_of_it_and_other_cars_blur() {
    use render::{emitters::Puff, motion::Motion};
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let corner = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4], ..Default::default() };
    let panel = render::car::CarPart { vertices: vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(0.0, 1.0)], indices: vec![0, 1, 2], texture: None, color: [1.0; 4], wheel: false, wheel_index: 0 };
    let source = render::CarSource { parts: vec![panel], ..Default::default() };
    let blurs = |players: bool, dusty: bool| {
        let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), Config { width: 64, height: 64, ..Default::default() }).unwrap();
        r.set_post([64.0, 64.0], &render::post::Grade::default());
        if players {
            r.set_car(&source).unwrap();
        } else {
            r.set_ghost(Some(&source), 1.0).unwrap();
        }
        let car = if players { r.car_mut() } else { r.ghost_mut() }.unwrap();
        car.pose = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
        car.visible = true;
        if dusty {
            r.set_effects();
            let shape = glam::Mat3::from_diagonal(Vec3::splat(2.0));
            r.effects_mut().unwrap().fx.dust.pool.emit(Puff { pos: Vec3::Z, vel: Vec3::ZERO, life: 1.0, max_life: 1.0, shape, color: Vec3::ONE });
        }
        let see = |x: f32| camera(Vec3::new(x, 0.0, 8.0), Vec3::new(x, 0.0, 0.0), r.batch_count());
        let (last, now) = (see(-0.6), see(0.0));
        let mut shot = |last: &Camera| {
            r.set_motion(Some(Motion::between(last, &now, 1.0)));
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            r.frame(&now, &[], &mut enc);
            gpu.queue.submit([enc.finish()]);
            pollster::block_on(r.read_color())
        };
        let sharp = shot(&now);
        assert!(sharp.chunks(4).any(|p| p[0] > 40), "nothing in view");
        shot(&last) != sharp
    };
    assert!(!blurs(true, false), "the player's car");
    assert!(blurs(true, true), "dust in front of it");
    assert!(blurs(false, false), "another car");
}

#[test]
fn the_mirror_drops_detail_too_small_for_its_own_height() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let draw = |place: bool, gl: bool| {
        let blank_when_coarse = MeshSource { vertices: tri(2.0), lods: vec![vec![0, 1, 2]], coarse: vec![(0.2, vec![0, 0, 0])], ..Default::default() };
        let assets = Assets { meshes: vec![blank_when_coarse], ..Default::default() };
        let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets, Config { width: 64, height: 64, max_instances: 64, gl, ..Default::default() }).unwrap();
        r.set_places(vec![(0, [0.0; 3], 0.0)]);
        let cam = camera(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, r.batch_count());
        r.set_mirror(Some(cam), render::mirror::Config { width_frac: 0.5, aspect: 2.0, top_frac: 0.0, eye_height_m: 0.0, eye_back_m: 0.0, pitch_down_deg: 0.0, fov_deg: 32.0, away: 0.0 });
        let one = Instance { rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]], mesh_id: r.batches.mesh_id(0), draw_distance: 100.0, lod_range: 0.0, custom: 0.0 };
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&cam, &[InstanceChange::Set(0, one)][..place as usize], &mut enc);
        gpu.queue.submit([enc.finish()]);
        pollster::block_on(r.read_color())
    };
    for gl in [false, true] {
        let (with, without) = (draw(true, gl), draw(false, gl));
        let changed = |x: usize, y: usize| with[(y * 64 + x) * 4..][..4] != without[(y * 64 + x) * 4..][..4];
        assert!((16..64).any(|y| (0..64).any(|x| changed(x, y))), "the main view lost its full detail, gl {gl}");
        assert!(!(0..16).any(|y| (16..48).any(|x| changed(x, y))), "the mirror kept full detail, gl {gl}");
    }
}

#[test]
fn every_pass_can_be_warmed_before_it_has_anything_to_show() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let panel = render::car::CarPart { vertices: vec![Default::default(); 3], indices: vec![0, 1, 2], texture: None, color: [1.0; 4], wheel: false, wheel_index: 0 };
    let car = render::CarSource { parts: vec![panel], ..Default::default() };
    let panorama = assets::texture::Texture::rgba8("sky", 4, 4, vec![200; 64]);
    let font = ui::text::test_font(10.0);
    for gl in [false, true] {
        gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), Config { width: 64, height: 64, gl, ..Default::default() }).unwrap();
        r.set_sky(&panorama).unwrap();
        r.set_night_sky(&panorama).unwrap();
        r.set_props(&Default::default()).unwrap();
        r.set_cockpit().unwrap();
        r.set_car(&car).unwrap();
        r.set_ghost(Some(&car), 0.5).unwrap();
        r.set_player_ghost("p", Some(&car), 0.5).unwrap();
        r.set_effects();
        r.set_signs(&font, &[]);
        let error = pollster::block_on(gpu.device.pop_error_scope());
        assert!(error.is_none(), "gl {gl}: {error:?}");
    }
}

#[test]
fn props_that_are_not_placed_cost_no_draw() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let source = render::PropsSource { crowd: vec![vec![Default::default(); 3]], arrow: vec![Default::default(); 3], ..Default::default() };
    let mut props = render::Props::new(&gpu.device, &gpu.queue, &source).unwrap();
    let empty_draws = |props: &render::Props| {
        let mut rows = Vec::new();
        props.stats(&mut rows);
        rows.iter().filter(|r| r.count == 0).map(|r| r.draws).sum::<u32>()
    };
    assert_eq!(empty_draws(&props), 0, "before the first frame");
    props.upload(&gpu.queue, &camera(Vec3::new(0.0, 2.0, 5.0), Vec3::ZERO, 0), Default::default());
    assert_eq!(empty_draws(&props), 0, "after a frame");
}

#[test]
fn a_mesh_with_a_row_name_is_counted_on_its_own_in_the_overlay() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let named = Assets { row_names: vec![(0, "speed traps")], ..assets() };
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &named, Config { width: 64, height: 64, gl: true, ..Default::default() }).unwrap();
    let place = Instance { rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]], mesh_id: r.batches.mesh_id(0), draw_distance: 100.0, lod_range: 0.0, custom: 0.0 };
    let cam = camera(Vec3::new(0.0, 3.0, 4.0), Vec3::ZERO, r.batch_count());
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    r.frame(&cam, &[InstanceChange::Set(0, place)], &mut enc);
    gpu.queue.submit([enc.finish()]);
    let rows = r.poll_stats().unwrap().rows;
    assert_eq!(rows.iter().find(|w| w.name == "speed traps").map(|w| w.draws), Some(1));
}

#[test]
fn the_mirror_row_counts_only_what_the_mirror_draws() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), Config { width: 64, height: 64, gl: true, ..Default::default() }).unwrap();
    r.set_cockpit().unwrap();
    let cam = camera(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, r.batch_count());
    r.set_mirror(Some(cam), render::mirror::Config::from_config(&config::Config::defaults()));
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    r.frame(&cam, &[], &mut enc);
    gpu.queue.submit([enc.finish()]);
    let row = |r: &Renderer, name: &str| r.poll_stats().unwrap().rows.iter().find(|w| w.name == name).map(|w| (w.tris, w.draws));
    let without = row(&r, "mirror").unwrap();
    r.cockpit_mut().unwrap().visible = true;
    r.set_debug(Some((&[[0.0; 7]; 3], &[])));
    assert!(row(&r, "cockpit").is_some() && row(&r, "debug shapes").is_some());
    assert_eq!(row(&r, "mirror").unwrap(), without);
}

#[test]
fn the_frame_totals_include_what_is_drawn_outside_the_batches() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets(), Config { width: 64, height: 64, gl: true, ..Default::default() }).unwrap();
    r.set_cockpit().unwrap();
    r.cockpit_mut().unwrap().visible = true;
    let stats = r.poll_stats().unwrap();
    let cockpit = stats.rows.iter().find(|w| w.name == "cockpit").unwrap();
    assert!(cockpit.tris > 0);
    assert_eq!(stats.tris, stats.rows.iter().map(|w| w.tris).sum::<u64>());
    assert_eq!(stats.draws, stats.rows.iter().map(|w| w.draws).sum::<u32>());
}

#[test]
fn limited_meshes_draw_the_same_picture_as_unlimited_ones() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let draw = |limits: Vec<(usize, u32)>, place: bool| {
        let assets = Assets { instance_limits: limits, ..assets() };
        let cfg = Config { width: 64, height: 64, max_instances: 64, ..Default::default() };
        let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets, cfg).unwrap();
        let at = |mesh_id, x: f32| Instance { rows: [[1.0, 0.0, 0.0, x], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]], mesh_id, draw_distance: 100.0, lod_range: 0.0, custom: 0.0 };
        let changes = if place { vec![InstanceChange::Set(0, at(r.batches.mesh_id(0), 500.0)), InstanceChange::Set(1, at(r.batches.mesh_id(1), 0.0))] } else { vec![] };
        let cam = camera(Vec3::new(0.0, 3.0, 4.0), Vec3::ZERO, r.batch_count());
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&cam, &changes, &mut enc);
        gpu.queue.submit([enc.finish()]);
        pollster::block_on(r.read_color())
    };
    let full = draw(vec![], true);
    assert_ne!(full, draw(vec![], false), "the second mesh is not in view");
    assert_eq!(draw(vec![(0, 1), (1, 1)], true), full);
}

#[test]
fn grass_under_a_car_stays_below_its_body_whichever_car_it_is() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let cfg = Config { width: 64, height: 64, ..Default::default() };
    let v = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color: [1.0; 4], ..Default::default() };
    let tuft = MeshSource { vertices: vec![v(-0.5, 0.0), v(0.5, 0.0), v(0.0, 2.0)], lods: vec![vec![0, 1, 2]], pipe: render::Pipe::Cover, ..Default::default() };
    let look = render::params::Look { frame_size_m: 600.0, frame_n: 601.0, tree_draw_m: 1500.0, tree_fade_m: 60.0, fog_end_m: 1500.0, fog_curve: 1.5, trees: vec![] };
    let mut assets = Assets { meshes: vec![tuft], ..Default::default() };
    assets.material.params = render::params::table(&look);
    let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets, cfg).unwrap();
    let corners = |lo: Vec3, hi: Vec3| render::car::CarPart {
        vertices: [lo, hi].map(|p| Vertex { pos: p.to_array(), ..Default::default() }).to_vec(),
        indices: vec![0, 1, 1],
        texture: None,
        color: [1.0; 4],
        wheel: false,
        wheel_index: 0,
    };
    let wheel = render::car::WheelMount { hub: [0.8, 0.3, 1.2], radius: 0.3, width: 0.2, front: false, room: f32::INFINITY };
    let source = render::CarSource { parts: vec![corners(Vec3::new(-0.8, 0.2, -2.0), Vec3::new(0.8, 2.5, 2.0))], wheels: vec![wheel], rig: None };
    r.set_car(&source).unwrap();
    r.set_ghost(Some(&source), 1.0).unwrap();
    r.set_player_ghost("p", Some(&source), 1.0).unwrap();
    let rows = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
    let planted = InstanceChange::Set(0, Instance { rows, mesh_id: r.batches.mesh_id(0), draw_distance: 100.0, lod_range: 0.0, custom: 0.0 });
    let cam = camera(Vec3::new(0.0, 1.0, 5.0), Vec3::new(0.0, 1.0, 0.0), r.batch_count());
    let mut shot = |at: [f32; 3]| {
        let pose = |x: f32| [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, 0.0, 0.0];
        let own = r.car_mut().unwrap();
        (own.pose, own.visible) = (pose(at[0]), true);
        let ghost = r.ghost_mut().unwrap();
        (ghost.pose, ghost.visible) = (pose(at[1]), true);
        let other = r.player_ghost_mut("p").unwrap();
        (other.pose, other.visible) = (pose(at[2]), true);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        r.frame(&cam, std::slice::from_ref(&planted), &mut enc);
        gpu.queue.submit([enc.finish()]);
        pollster::block_on(r.read_color())
    };
    let clear = shot([30.0; 3]);
    let blade = |px: &[u8]| (0..64).filter(|y| px[(y * 64 + 32) * 4..][..3] != px[y * 64 * 4..][..3]).count();
    assert!(blade(&clear) > 15, "the tuft stands with no car on it: {}", blade(&clear));
    for car in 0..3 {
        let mut at = [30.0; 3];
        at[car] = 0.0;
        assert_eq!(blade(&shot(at)), 0, "car {car} has grass standing in it");
        at[car] = 3.0;
        assert_eq!(shot(at), clear, "car {car} flattens grass beside it");
    }
}

#[test]
fn a_standing_tree_sways_in_the_wind_and_a_felled_one_lies_still() {
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(Gpu::new(false))) else { return };
    let corner = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], u: x + 0.5, v: 1.0 - y, normal: [0.0, 0.0, 1.0], ..Default::default() };
    let card = || MeshSource {
        vertices: vec![corner(-0.5, 0.0), corner(0.5, 0.0), corner(0.5, 1.0), corner(-0.5, 1.0)],
        lods: vec![vec![0, 1, 2, 0, 2, 3, 2, 1, 0, 3, 2, 0]],
        pipe: render::Pipe::Tree,
        ..Default::default()
    };
    let sheet = || std::array::from_fn(|n| assets::texture::Texture::rgba8("white", 32 >> n, 32 >> n, vec![255; (32 >> n) * (32 >> n) * 4]));
    let mut params = vec![[1.0; 4]; 10];
    params[2] = [0.0; 4];
    params[4] = [0.0, 1.0, 0.1, 1.0];
    params[5] = [1.0, 0.0, 1.0, 0.0];
    params[7] = [0.0, 0.0, 0.0, 1000.0];
    let standing = [[1.0, 0.0, 0.0, 0.0], [0.0, 4.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
    let felled = [[0.0, 4.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [1.0, 0.0, 0.0, 0.0]];
    for gl in [false, true] {
        let material = render::Material { params: params.clone(), layers: vec![sheet()], ..Default::default() };
        let assets = Assets { meshes: vec![card()], material, ..Default::default() };
        let mut r = Renderer::with_config(&gpu.device, &gpu.queue, &assets, Config { width: 64, height: 64, max_instances: 64, gl, ..Default::default() }).unwrap();
        let cam = camera(Vec3::new(0.0, 8.0, 8.0), Vec3::ZERO, r.batch_count());
        let mut shot = |rows, seconds: f32| {
            render::params::set_time(&mut params, seconds);
            r.set_params(&params);
            let tree = Instance { rows, mesh_id: r.batches.mesh_id(0), draw_distance: 100.0, lod_range: 0.0, custom: 0.0 };
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            r.frame(&cam, &[InstanceChange::Set(0, tree)], &mut enc);
            gpu.queue.submit([enc.finish()]);
            pollster::block_on(r.read_color())
        };
        assert!(shot(standing, 0.0) != shot(standing, 1.5), "gl {gl}: a standing tree sways");
        let lying = shot(felled, 0.0);
        assert!(lying.chunks(4).any(|p| p[0] > 200), "gl {gl}: the felled tree is in view");
        assert!(lying == shot(felled, 1.5), "gl {gl}: a felled tree lies still");
    }
}
