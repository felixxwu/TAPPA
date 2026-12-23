use app::game_loop::{self, GameFiles};
use app::shell::{self, Shell};
use app::viewer::{self, Paths, World};

#[test]
fn after_the_loading_screen_the_game_is_visible_and_not_black() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let paths = Paths { assets: format!("{root}/build/neutral"), levels: format!("{root}/tools/levels") };
    let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: paths.levels.clone(), car: None };
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(render::Gpu::new(false))) else { return };
    let Some(mut game) = assets::testing::or_skip(pollster::block_on(game_loop::load_game(&files))) else { return };
    let car = game::fitting::car_id(&game);
    let Some(inputs) = assets::testing::or_skip(pollster::block_on(viewer::load_car_as(&paths, Some(&car)))) else { return };
    let Some(font) = assets::testing::or_skip(pollster::block_on(shell::load_font(&paths.assets))) else { return };
    let mut world = World::new(&gpu, inputs, 640, 360).expect("a world");
    let mut shell = Shell::with_font(&gpu, font);
    shell.set_window((640, 360));
    shell.begin_loading();
    let dt = 1.0 / 60.0;
    shell.prepare(&gpu, Some(&game), (640, 360), dt, 0.0);
    assert!(shell.is_loading());
    game.run_menu_boot();
    for _ in 0..90 {
        game.tick(&Default::default());
    }
    shell.end_loading();
    shell.prepare(&gpu, Some(&game), (640, 360), dt, 1.0);
    shell.prepare(&gpu, Some(&game), (640, 360), dt, 2.0);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    world.draw_game(&game, 2.0, &mut enc);
    world.renderer.draw_over(&mut enc, &mut |p| shell.draw(p));
    gpu.queue.submit([enc.finish()]);
    let px = pollster::block_on(world.renderer.read_color());
    let total = px.len() / 4;
    let lit = px.chunks_exact(4).filter(|p| p[0] as u32 + p[1] as u32 + p[2] as u32 > 30).count();
    assert!(lit > total / 10, "after the loading screen the game should be visible, but only {lit}/{total} pixels are lit");
}

#[test]
fn the_main_menu_opens_behind_the_loading_screen() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let paths = Paths { assets: format!("{root}/build/neutral"), levels: format!("{root}/tools/levels") };
    let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: paths.levels.clone(), car: None };
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(render::Gpu::new(false))) else { return };
    let Some(mut game) = assets::testing::or_skip(pollster::block_on(game_loop::load_game(&files))) else { return };
    let Some(font) = assets::testing::or_skip(pollster::block_on(shell::load_font(&paths.assets))) else { return };
    let mut shell = Shell::with_font(&gpu, font);
    shell.begin_loading();
    shell.run_step(&mut game);
    assert!(game.systems.run_booted, "the game boots its main menu while the loading screen is up");
    assert!(shell.menu_open(), "the menu is already open when the loading screen lifts");
}

#[test]
fn the_loading_screen_covers_the_whole_window_even_with_safe_area_insets() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let assets = format!("{root}/build/neutral");
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(render::Gpu::new(false))) else { return };
    let (w, h) = (640.0_f32, 360.0_f32);
    for inset in [[0, 0, 0, 0], [30, 0, 0, 0], [0, 30, 0, 0], [0, 0, 30, 0], [0, 0, 0, 30], [24, 24, 24, 24]] {
        let Some(font) = assets::testing::or_skip(pollster::block_on(shell::load_font(&assets))) else { return };
        let mut shell = Shell::with_font(&gpu, font);
        shell.set_window((640, 360));
        shell.set_safe_areas(platform::window::SafeAreas { hud: inset, menu: inset });
        shell.begin_loading();
        shell.prepare(&gpu, None, (640, 360), 1.0 / 60.0, 0.0);
        let covers = shell.quads().iter().any(|q| q.rect[0] <= 0.0 && q.rect[1] <= 0.0 && q.rect[0] + q.rect[2] >= w && q.rect[1] + q.rect[3] >= h);
        assert!(covers, "with safe-area insets {inset:?} no quad of the loading screen reaches every window edge");
    }
}
