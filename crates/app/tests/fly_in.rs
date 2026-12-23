use app::game_loop::{self, GameFiles};
use app::shell::Shell;
use game::camera::manager::Mode;
use game::world_systems::run::game::Screen;

const CLIP: [f32; 2] = [0.1, 1000.0];

#[test]
fn starting_the_stage_flies_the_camera_into_the_chosen_driving_view() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let files = GameFiles { rec: format!("{root}/benchmark/runs/hafren.rec"), levels: format!("{root}/tools/levels"), car: None };
    let Some(gpu) = assets::testing::or_skip(pollster::block_on(render::Gpu::new(false))) else { return };
    let Some(font) = assets::testing::or_skip(pollster::block_on(app::shell::load_font(&format!("{root}/build/neutral")))) else { return };
    let Some(mut game) = assets::testing::or_skip(pollster::block_on(game_loop::load_game(&files))) else { return };
    let mut shell = Shell::with_font(&gpu, font);
    let car = game::fitting::car_id(&game);
    game.profile.cars = vec![serde_json::json!(car)];
    game.replay = None;
    game.run_menu_boot();
    let _ = game.config.set("run_fly_in_s", config::Value::Float(0.3));
    for k in ["run_entry_below", "run_entry_above"] {
        let _ = game.config.set(k, config::Value::Float(10_000.0));
    }
    let opponent = game.opponents().remove(0);
    for mode in [Mode::Chase, Mode::Bonnet, Mode::Cockpit] {
        game.cameras.as_mut().unwrap().set_mode(mode as i64);
        assert!(game.run_start(&car, &opponent));
        shell.run_step(&mut game);
        game.run_key("go");
        assert_eq!(game.systems.run_screen, Screen::Ready);
        shell.run_step(&mut game);
        for _ in 0..30 {
            game.tick(&Default::default());
        }
        let at = |e: [f32; 15]| gdcompat::Vec3::new(e[9], e[10], e[11]);
        let circling = at(shell.photo_eye(&game, CLIP).flatten().expect("circling the car"));
        game.run_key("go");
        shell.run_step(&mut game);
        let first = at(shell.photo_eye(&game, CLIP).flatten().expect("the flight has begun"));
        assert!((first - circling).length() < 1.0, "{mode:?}: it leaves from where it was circling");
        let seat = game.view().unwrap().transform.origin;
        let mut last = first;
        while let Some(eye) = shell.photo_eye(&game, CLIP).expect("an eye, then the hand-over") {
            last = at(eye);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!((last - seat).length() < 0.5, "{mode:?}: it ends {} m from the driving view", (last - seat).length());
        assert!(shell.photo_eye(&game, CLIP).is_none(), "the game's own camera is left alone from then on");
    }
}
