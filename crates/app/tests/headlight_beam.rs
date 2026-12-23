use app::game_loop::{self, GameFiles};
use app::viewer::{self, Paths, World};

#[test]
fn between_two_physics_steps_the_headlight_beam_stays_on_the_drawn_car() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let paths = Paths { assets: format!("{root}/build/neutral"), levels: format!("{root}/tools/levels") };
    let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: paths.levels.clone(), car: None };
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(render::Gpu::new(false))) else { return };
    let Some(mut game) = assets::testing::or_skip(pollster::block_on(game_loop::load_game(&files))) else { return };
    let car = game::fitting::car_id(&game);
    let Some(inputs) = assets::testing::or_skip(pollster::block_on(viewer::load_car_as(&paths, Some(&car)))) else { return };
    let mut world = World::new(&gpu, inputs, 640, 360).expect("a world");
    let draw = |world: &mut World, game: &game::Game| {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        world.draw_game(game, 0.0, &mut enc);
        gpu.queue.submit([enc.finish()]);
        let car = world.renderer.car().expect("a car");
        (car.pose, car.cone.expect("headlights on"), car.width)
    };
    game.tick(&Default::default());
    game.show_weather("night");
    draw(&mut world, &game);
    game.tick_no += 1;
    game.car.vehicle.transform.origin.x += 1.0;
    world.alpha = 0.5;
    let (pose, cone, width) = draw(&mut world, &game);
    let ahead = game.car.vehicle.transform.origin.x - pose[9];
    assert!((ahead - 0.5).abs() < 1e-3, "the car is drawn halfway along its last step, not {ahead} m behind");
    let on_car = render::Cone::new(&game.config, &pose, width, 1.0).unwrap();
    assert!(glam::Vec3::from(cone.apex).distance(on_car.apex.into()) < 1e-3, "beam at {:?}, lamps at {:?}", cone.apex, on_car.apex);
}
