use app::game_loop::{self, GameFiles};
use app::viewer::{self, Paths, World};

#[test]
fn between_two_physics_steps_the_debug_views_hull_and_arrows_stay_on_the_drawn_car() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let paths = Paths { assets: format!("{root}/build/neutral"), levels: format!("{root}/tools/levels") };
    let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: paths.levels.clone(), car: None };
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(render::Gpu::new(false))) else { return };
    let Some(mut game) = assets::testing::or_skip(pollster::block_on(game_loop::load_game(&files))) else { return };
    let car = game::fitting::car_id(&game);
    let Some(inputs) = assets::testing::or_skip(pollster::block_on(viewer::load_car_as(&paths, Some(&car)))) else { return };
    let mut world = World::new(&gpu, inputs, 640, 360).expect("a world");
    let picture = |world: &mut World, game: &game::Game| {
        world.settle_game(&gpu, game);
        pollster::block_on(world.renderer.read_color())
    };
    let changed = |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 8)).count();
    for _ in 0..60 {
        game.tick(&Default::default());
    }
    let plain = picture(&mut world, &game);
    game.debug_overlay = game::DebugOverlay::Readouts;
    let before = picture(&mut world, &game);
    let shapes = changed(&plain, &before);
    game.tick_no += 1;
    let step = gdcompat::Vec3::new(1.0, 0.0, 1.0);
    game.car.vehicle.transform.origin = game.car.vehicle.transform.origin + step;
    for contact in &mut game.car.drivetrain.contacts {
        contact.cp = contact.cp + step;
    }
    world.alpha = 0.0;
    let after = picture(&mut world, &game);
    let moved = changed(&before, &after);
    assert!(shapes > 500, "the debug view changed only {shapes} pixels");
    assert!(moved * 20 < shapes, "{moved} pixels moved although the car is still drawn at the step before");
}
