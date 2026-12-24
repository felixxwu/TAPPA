use app::game_loop::{self, GameFiles};
use app::shell::{self, Shell};
use game::world_systems::run::game::Screen;
use game::world_systems::run::{Params, Run};
use platform::input::DeviceEvent;

fn map_opens(shell: &mut Shell, game: &mut game::Game) -> bool {
    let press = DeviceEvent::Key { code: "KeyM".into(), pressed: true };
    shell.input(&press, game);
    let open = game.menu_up;
    if open {
        shell.input(&press, game);
    }
    open
}

#[test]
fn the_map_opens_in_free_roam_but_not_during_a_run() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: format!("{root}/tools/levels"), car: None };
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(render::Gpu::new(false))) else { return };
    let Some(mut game) = assets::testing::or_skip(pollster::block_on(game_loop::load_game(&files))) else { return };
    let Some(font) = assets::testing::or_skip(pollster::block_on(shell::load_font(&format!("{root}/build/neutral")))) else { return };
    let mut shell = Shell::with_font(&gpu, font);
    shell.set_window((640, 360));
    game.run_menu_boot();
    game.run_key("roam");
    shell.prepare(&gpu, Some(&game), (640, 360), 1.0 / 60.0, 0.0);
    assert!(map_opens(&mut shell, &mut game), "free roam has the map");

    game.systems.roam = None;
    let car = game.catalogue_ids()[0].clone();
    game.systems.run = Some(Run::new(&car, &car, 1.0, 3, Params::from_config(&game.config)));
    game.systems.run_screen = Screen::Stage;
    assert!(!map_opens(&mut shell, &mut game), "the map could teleport the car along the stage");
}
