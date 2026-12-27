use app::game_loop::{self, GameFiles};
use app::viewer::{self, Paths, World};

#[test]
fn between_two_physics_steps_the_cockpits_steering_wheel_is_drawn_part_way_through_its_turn() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let paths = Paths { assets: format!("{root}/build/neutral"), levels: format!("{root}/tools/levels") };
    let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: paths.levels.clone(), car: None };
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(render::Gpu::new(false))) else { return };
    let Some(mut game) = assets::testing::or_skip(pollster::block_on(game_loop::load_game(&files))) else { return };
    let car = game::fitting::car_id(&game);
    let Some(inputs) = assets::testing::or_skip(pollster::block_on(viewer::load_car_as(&paths, Some(&car)))) else { return };
    let mut world = World::new(&gpu, inputs, 640, 360).expect("a world");
    let ratio = game.config.f64("cockpit_steer_ratio") as f32;
    let mut drawn_at = |game: &game::Game, alpha: f32| {
        world.alpha = alpha;
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        world.draw_game(game, 0.0, &mut enc);
        gpu.queue.submit([enc.finish()]);
        let cockpit = world.renderer.cockpit_mut().expect("a cockpit");
        assert!(cockpit.visible);
        cockpit.wheels[0].spin
    };
    game.tick(&Default::default());
    game.cameras.as_mut().expect("cameras").set_mode(game::camera::manager::Mode::Cockpit as i64);
    game.car.steering = 0.1;
    drawn_at(&game, 1.0);
    game.tick_no += 1;
    game.car.steering = 0.2;
    for (alpha, road_angle) in [(0.25, 0.125), (0.5, 0.15), (1.0, 0.2)] {
        let (got, want) = (drawn_at(&game, alpha), render::cockpit::wheel_pose(road_angle, ratio).spin);
        assert!((got - want).abs() < 1e-4, "{alpha} of the way through the step the wheel is at {got}, want {want}");
    }
}

#[test]
fn a_free_camera_leaving_the_drivers_seat_sees_the_interior_stay_put_and_then_the_body() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let paths = Paths { assets: format!("{root}/build/neutral"), levels: format!("{root}/tools/levels") };
    let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: paths.levels.clone(), car: None };
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(render::Gpu::new(false))) else { return };
    let Some(mut game) = assets::testing::or_skip(pollster::block_on(game_loop::load_game(&files))) else { return };
    let car = game::fitting::car_id(&game);
    let Some(inputs) = assets::testing::or_skip(pollster::block_on(viewer::load_car_as(&paths, Some(&car)))) else { return };
    let mut world = World::new(&gpu, inputs, 640, 360).expect("a world");
    game.tick(&Default::default());
    game.cameras.as_mut().expect("cameras").set_mode(game::camera::manager::Mode::Cockpit as i64);
    let view = game.view().expect("a view");
    let (b, o) = (&view.transform.basis, view.transform.origin);
    let seat: Vec<f32> = [b.column(0), b.column(1), b.column(2), o].iter().flat_map(|v| [v.x, v.y, v.z]).collect();
    for (moved, inside) in [(0.0, true), (0.3, true), (3.0, false)] {
        let at = o + b.column(2) * moved;
        let looking_left = [b.column(2) * -1.0, b.column(1), b.column(0), at];
        let mut eye = [0.0; 15];
        for (to, v) in eye.chunks_exact_mut(3).zip(looking_left) {
            to.copy_from_slice(&[v.x, v.y, v.z]);
        }
        eye[12..].copy_from_slice(&[view.fov, 0.1, 1000.0]);
        world.eye = Some(eye);
        world.settle_game(&gpu, &game);
        let cockpit = world.renderer.cockpit_mut().expect("a cockpit");
        assert_eq!(cockpit.visible, inside, "the interior from {moved} m behind the seat");
        assert!(!inside || cockpit.pose[..] == seat[..], "the interior stays with the car, not the camera, {moved} m behind the seat");
        assert_eq!(world.renderer.car().expect("a car").body_hidden, inside, "the body from {moved} m behind the seat");
    }
}

#[test]
fn looking_round_from_the_cockpit_swaps_the_interior_for_the_body_until_the_stick_is_let_go() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let paths = Paths { assets: format!("{root}/build/neutral"), levels: format!("{root}/tools/levels") };
    let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: paths.levels.clone(), car: None };
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(render::Gpu::new(false))) else { return };
    let Some(mut game) = assets::testing::or_skip(pollster::block_on(game_loop::load_game(&files))) else { return };
    let car = game::fitting::car_id(&game);
    let Some(inputs) = assets::testing::or_skip(pollster::block_on(viewer::load_car_as(&paths, Some(&car)))) else { return };
    let mut world = World::new(&gpu, inputs, 640, 360).expect("a world");
    game.tick(&Default::default());
    game.cameras.as_mut().expect("cameras").set_mode(game::camera::manager::Mode::Cockpit as i64);
    for (look, inside) in [(None, true), (Some(0.0), true), (Some(90.0f32), false), (Some(180.0), false), (Some(-135.0), false), (None, true)] {
        game.look_stick = look.map(f32::to_radians);
        world.settle_game(&gpu, &game);
        assert_eq!(world.renderer.cockpit_mut().expect("a cockpit").visible, inside, "the interior looking {look:?}");
        assert_eq!(world.renderer.car().expect("a car").body_hidden, inside, "the body looking {look:?}");
    }
}
