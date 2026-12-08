#[cfg(not(target_arch = "wasm32"))]
mod native {
    use app::game_loop::{self, GameFiles};
    use app::viewer::{self, Options, Paths, World};
    use std::path::PathBuf;

    struct Args(Vec<String>);

    impl Args {
        fn value(&self, name: &str) -> Option<String> {
            self.0.iter().find_map(|a| a.strip_prefix(&format!("--{name}=")).map(str::to_string))
        }

        fn flag(&self, name: &str) -> bool {
            self.0.iter().any(|a| *a == format!("--{name}"))
        }
    }

    pub fn run() -> Result<(), String> {
        let args = Args(std::env::args().skip(1).collect());
        if let Some(name) = args.value("check") {
            let out = pollster::block_on(app::checks::run(&name));
            println!("{}", out.to_json());
            return if out.ok { Ok(()) } else { Err(out.detail) };
        }
        if args.flag("play") {
            let (d, f) = (Paths::default(), GameFiles::default());
            return app::play::run(app::play::PlayOptions {
                paths: Paths { assets: args.value("assets").unwrap_or(d.assets), levels: args.value("levels").unwrap_or(d.levels) },
                files: GameFiles { rec: args.value("rec").unwrap_or(f.rec), car_setup: args.value("car-setup").unwrap_or(f.car_setup), levels: args.value("levels").unwrap_or(f.levels), car: args.value("car") },
                frames: args.value("frames").and_then(|n| n.parse().ok()).unwrap_or(0),
                screenshot: args.value("screenshot"),
                autodrive: args.flag("autodrive"),
                inputs: args.value("inputs"),
                cam: args.value("cam"),
                spikes: args.flag("spikes"),
                windowed: args.flag("windowed"),
            });
        }
        if let Some(name) = args.value("ui-shot") {
            let assets = args.value("assets").unwrap_or(Paths::default().assets);
            let out = PathBuf::from(args.value("out").unwrap_or_else(|| "build/visual_diff/ui/rust".into()));
            std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
            let levels = args.value("levels").unwrap_or(Paths::default().levels);
            let gpu = pollster::block_on(render::Gpu::new(args.flag("software")))?;
            let names: Vec<String> = if name == "all" { app::ui_shot::names() } else { vec![name] };
            for n in names {
                let rgba = pollster::block_on(app::ui_shot::render(&gpu, &assets, &levels, &n))?;
                let file = out.join(format!("{n}.png"));
                std::fs::write(&file, app::shot::encode_png(1280, 720, &rgba)).map_err(|e| format!("{}: {e}", file.display()))?;
                println!("wrote {}", file.display());
            }
            return Ok(());
        }
        if let Some(path) = args.value("state") {
            return pollster::block_on(state_shot(&args, &path));
        }
        if !args.flag("replay") && args.value("game-shot").is_none() {
            return Err("usage: viewer --play [--windowed] [--frames=N] [--screenshot=file] [--autodrive] [--inputs=file] [--spikes] | --check=<jolt|jolt_worker|gpu> | --replay [--rec=file] [--car-setup=file] | --game-shot=<tick>,... [--rec=file] [--car-setup=file] [--out=dir] [--assets=dir] [--levels=dir] [--fixed] [--size=WxH] [--ticks=N] [--car=id] [--cam=side|front|rear|three_quarter|cockpit|bonnet] [--drive=lock_brake] [--label=name] [--software] [--ui=hud|pause|loading] | --ui-shot=<name|all> [--out=dir] | --state=state.json [--out=dir] [--size=WxH]".into());
        }
        pollster::block_on(drive(&args))
    }

    /// Draws a saved state (F9) to `<out>/state.png`.
    async fn state_shot(args: &Args, path: &str) -> Result<(), String> {
        let d = Paths::default();
        let paths = Paths { assets: args.value("assets").unwrap_or(d.assets), levels: args.value("levels").unwrap_or(d.levels) };
        let d = GameFiles::default();
        let files = GameFiles { rec: args.value("rec").unwrap_or(d.rec), car_setup: args.value("car-setup").unwrap_or(d.car_setup), levels: args.value("levels").unwrap_or(d.levels), car: None };
        let size = args.value("size").and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))).unwrap_or((0, 0));
        let gpu = render::Gpu::new(args.flag("software")).await?;
        let (mut world, game) = app::state::load(&gpu, &paths, &files, path, size).await?;
        world.settle_game(&gpu, &game);
        let png = app::shot::encode_png(world.size.0, world.size.1, &world.renderer.read_color().await);
        let out = PathBuf::from(args.value("out").unwrap_or_else(|| "build/bench-results".into()));
        std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        let file = out.join("state.png");
        std::fs::write(&file, png).map_err(|e| format!("{}: {e}", file.display()))?;
        println!("wrote {}", file.display());
        Ok(())
    }

    async fn drive(args: &Args) -> Result<(), String> {
        let defaults = Paths::default();
        let paths = Paths { assets: args.value("assets").unwrap_or(defaults.assets), levels: args.value("levels").unwrap_or(defaults.levels) };
        let gpu = render::Gpu::new(args.flag("software")).await?;
        let inputs = viewer::load_car_as(&paths, args.value("car").as_deref()).await?;
        let (w, h) = match args.value("size").and_then(|s| s.split_once('x').map(|(a, b)| (a.parse().ok(), b.parse().ok()))) {
            Some((Some(w), Some(h))) => (w, h),
            _ => (0, 0),
        };
        let mut world = World::new(&gpu, inputs, w, h)?;
        world.cam = args.value("cam");
        let out = PathBuf::from(args.value("out").unwrap_or_else(|| "build/bench-results".into()));
        std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        if let Some(ticks) = args.value("game-shot") {
            let d = GameFiles::default();
            let files = GameFiles { rec: args.value("rec").unwrap_or(d.rec), car_setup: args.value("car-setup").unwrap_or(d.car_setup), levels: args.value("levels").unwrap_or(d.levels), car: args.value("car") };
            let mut game = game_loop::load_game(&files).await?;
            let seat = match world.cam.as_deref() {
                Some("cockpit") => Some(game::camera::manager::Mode::Cockpit),
                Some("bonnet") => Some(game::camera::manager::Mode::Bonnet),
                _ => None,
            };
            if let Some(mode) = seat {
                world.cam = None;
                if let Some(c) = game.cameras.as_mut() {
                    c.set_mode(mode as i64);
                }
            }
            if let Some(spec) = args.value("eye") {
                world.aim_at_crowd(&mut game, &spec)?;
            }
            let ui = args.value("ui");
            let mut shell = match ui {
                Some(_) => Some(app::shell::Shell::load(&gpu, &paths.assets).await?),
                None => None,
            };
            if args.value("drive").as_deref() == Some("lock_brake") {
                game.replay = None;
                let held = game::TickInput::pack(&[0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
                for t in 0..105 {
                    game.tick(&if t < 60 { game::TickInput::default() } else { held });
                }
            }
            for tick in ticks.split(',').filter_map(|t| t.trim().parse::<usize>().ok()) {
                while args.value("drive").is_none() && (game.tick_no as usize) < tick && game.tick_replay() {}
                world.settle_game(&gpu, &game);
                if let Some(shell) = &mut shell {
                    match ui.as_deref() {
                        Some("pause") => shell.open_pause(&mut game),
                        Some("loading") => shell.begin_loading(),
                        _ => {}
                    }
                    shell.overlay(&gpu, &world.renderer, &game, world.size);
                }
                let rgba = world.renderer.read_color().await;
                let png = app::shot::encode_png(world.size.0, world.size.1, &rgba);
                let file = out.join(format!("game-{tick}.png"));
                std::fs::write(&file, png).map_err(|e| format!("{}: {e}", file.display()))?;
                println!("wrote {}", file.display());
                let state = out.join(format!("state-{tick}.json"));
                std::fs::write(&state, world.capture(&game, 0.0).to_string()).map_err(|e| format!("{}: {e}", state.display()))?;
            }
            return Ok(());
        }
        let opts = Options { fixed: args.flag("fixed"), ticks: args.value("ticks").and_then(|t| t.parse().ok()).unwrap_or(0) };
        let d = GameFiles::default();
        let files = GameFiles { rec: args.value("rec").unwrap_or(d.rec), car_setup: args.value("car-setup").unwrap_or(d.car_setup), levels: args.value("levels").unwrap_or(d.levels), car: args.value("car") };
        let perf = game_loop::replay_game(&gpu, &mut world, &files, None, &opts).await?;
        let label = args.value("label").unwrap_or_else(|| "rust-game".into());
        let stamp = platform::iso_now();
        let mut device = viewer::device_info(&gpu, false);
        device["sim"] = "game".into();
        let report = perf.report(&label, &stamp, device);
        let file = out.join(format!("{}-{label}.json", stamp.replace(['-', ':'], "")));
        std::fs::write(&file, serde_json::to_string_pretty(&report).unwrap()).map_err(|e| format!("{}: {e}", file.display()))?;
        println!("wrote {} ({} frames, dropped {} instances)", file.display(), perf.frame_ms.len(), world.dropped());
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    if let Err(e) = native::run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}
