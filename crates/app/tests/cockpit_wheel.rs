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
