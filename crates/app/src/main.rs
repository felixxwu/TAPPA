#[cfg(not(target_arch = "wasm32"))]
mod native {
    use app::args::Args;
    use app::game_loop::{self, GameFiles};
    use app::viewer::{self, Options, Paths, World};
    use std::path::PathBuf;

    pub fn run() -> Result<(), String> {
        let args = Args(std::env::args().skip(1).collect());
        if let Some(name) = args.value("check") {
            let out = pollster::block_on(app::checks::run(&name));
            println!("{}", out.to_json());
            return if out.ok { Ok(()) } else { Err(out.detail) };
        }
        if args.flag("pads") || args.value("pads").is_some() {
            return platform::pads::monitor(args.number("pads")?);
        }
        if args.flag("setup-wheel") {
            return app::wheel_setup::run();
        }
        if args.flag("play") {
            let (d, f) = (Paths::default(), GameFiles::default());
            return app::play::run(app::play::PlayOptions {
                paths: Paths { assets: args.value("assets").unwrap_or(d.assets), levels: args.value("levels").unwrap_or(d.levels) },
                files: GameFiles { rec: args.value("rec").unwrap_or(f.rec), levels: args.value("levels").unwrap_or(f.levels), car: args.value("car") },
                frames: args.number("frames")?.unwrap_or(0),
                screenshot: args.value("screenshot"),
                autodrive: args.flag("autodrive"),
                inputs: args.value("inputs"),
                cam: args.value("cam"),
                spikes: args.flag("spikes"),
                windowed: args.flag("windowed"),
                fullscreen: args.flag("fullscreen"),
                wheel_script: args.flag("wheel-script"),
            });
        }
        if let Some(name) = args.value("ui-shot") {
            let names = app::ui_shot::names_for(&name)?;
            let size = args.size()?.unwrap_or(app::ui_shot::FRAME);
            let assets = args.value("assets").unwrap_or(Paths::default().assets);
            let out = PathBuf::from(args.value("out").unwrap_or_else(|| "build/visual_diff/ui/rust".into()));
            std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
            let levels = args.value("levels").unwrap_or(Paths::default().levels);
            let gpu = pollster::block_on(render::Gpu::new(args.flag("software")))?;
            for n in names {
                let rgba = pollster::block_on(app::ui_shot::render(&gpu, &assets, &levels, &n, size))?;
                let file = out.join(format!("{n}.png"));
                std::fs::write(&file, app::shot::encode_png(size.0, size.1, &rgba)).map_err(|e| format!("{}: {e}", file.display()))?;
                println!("wrote {}", file.display());
            }
            return Ok(());
        }
        if let Some(path) = args.value("state") {
            return pollster::block_on(state_shot(&args, &path));
        }
        if !args.flag("replay") && args.value("game-shot").is_none() {
            return Err("usage: viewer --pads[=seconds] | --setup-wheel | --play [--windowed] [--frames=N] [--screenshot=file] [--autodrive] [--wheel-script] [--inputs=file] [--spikes] [--fullscreen] | --check=<jolt|jolt_worker|gpu> | --replay [--rec=file] | --game-shot=<tick>,... [--rec=file] [--out=dir] [--assets=dir] [--levels=dir] [--fixed] [--size=WxH] [--ticks=N] [--car=id] [--cam=side|front|rear|three_quarter|cockpit|bonnet] [--look=<degrees left>] [--drive=lock_brake] [--film=traps|boss|start [--every=ticks]] [--trap=<number>[,back,right,height,fov,target height] [--flash]] [--stage=traps|race [--nitrous]] [--blur] [--wheel-rig=<mm list>;<deg list> [--rig-geometry=key=value,...]] [--wheel-scene=rest|dive|corner|slide|air|landing|flipped|lights|crash-front|crash-corner|crash-side|crash-rear] [--label=name] [--software] [--ui=hud|pause|loading|damage|ready] | --ui-shot=<name|all> [--out=dir] [--size=WxH] | --state=state.json [--out=dir] [--size=WxH]".into());
        }
        pollster::block_on(drive(&args))
    }

    async fn state_shot(args: &Args, path: &str) -> Result<(), String> {
        let d = Paths::default();
        let paths = Paths { assets: args.value("assets").unwrap_or(d.assets), levels: args.value("levels").unwrap_or(d.levels) };
        let d = GameFiles::default();
        let files = GameFiles { rec: args.value("rec").unwrap_or(d.rec),levels: args.value("levels").unwrap_or(d.levels), car: None };
        let size = args.size()?.unwrap_or((0, 0));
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
        let (w, h) = args.size()?.unwrap_or((0, 0));
        let opts = Options { fixed: args.flag("fixed"), ticks: args.number("ticks")?.unwrap_or(0), ..Options::default() };
        let defaults = Paths::default();
        let paths = Paths { assets: args.value("assets").unwrap_or(defaults.assets), levels: args.value("levels").unwrap_or(defaults.levels) };
        let gpu = render::Gpu::new(args.flag("software")).await?;
        let inputs = viewer::load_car_as(&paths, args.value("car").as_deref()).await?;
        let mut world = World::new(&gpu, inputs, w, h)?;
        world.cam = args.value("cam");
        let out = PathBuf::from(args.value("out").unwrap_or_else(|| "build/bench-results".into()));
        std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        if let Some(ticks) = args.value("game-shot") {
            let ticks: Vec<usize> = viewer::number_list("--game-shot", &ticks)?;
            let d = GameFiles::default();
            let files = GameFiles { rec: args.value("rec").unwrap_or(d.rec),levels: args.value("levels").unwrap_or(d.levels), car: args.value("car") };
            let mut game = game_loop::load_game_on(&files, game_loop::Level::Baked(world.bake())).await?;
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
            game.look_stick = args.number::<f32>("look")?.map(f32::to_radians);
            if let Some(spec) = args.value("eye") {
                world.aim_at_crowd(&mut game, &spec)?;
            }
            if let Some(spec) = args.value("trap") {
                world.aim_at_trap(&mut game, &spec, args.flag("flash"))?;
            }
            if let Some(kind) = args.value("stage") {
                viewer::drive_first_stage(&mut game, kind == "race", args.flag("nitrous"), ticks.first().copied().unwrap_or(0))?;
            }
            if let Some(scene) = args.value("wheel-scene") {
                wheel_scene(&gpu, &mut world, &mut game, &scene, &out).await?;
                return Ok(());
            }
            if let Some(rig) = args.value("wheel-rig") {
                wheel_rig(&gpu, &mut world, &mut game, &rig, &out).await?;
                return Ok(());
            }
            if let Some(kind) = args.value("film") {
                viewer::start_intro_film(&mut game, &kind)?;
                return film(args, &gpu, &mut world, &mut game, &paths, ticks.first().copied().unwrap_or(0), &out).await;
            }
            let ui = args.value("ui");
            let mut shell = match ui {
                Some(_) => Some(app::shell::Shell::load(&gpu, &paths.assets).await?),
                None => None,
            };
            if let Some(shell) = &mut shell {
                shell.lay_out_for_window(world.size);
            }
            if args.value("drive").as_deref() == Some("lock_brake") {
                game.replay = None;
                let held = game::TickInput::pack(&[0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
                for t in 0..105 {
                    game.tick(&if t < 60 { game::TickInput::default() } else { held });
                }
            }
            for tick in ticks {
                while args.value("drive").is_none() && args.value("stage").is_none() && (game.tick_no as usize) < tick && game.tick_replay() {}
                world.settle_game(&gpu, &game);
                if args.flag("blur") && game.tick_replay() {
                    world.draw_moving(&gpu, &game);
                }
                if let Some(shell) = &mut shell {
                    match ui.as_deref() {
                        Some("pause") => shell.open_pause(&mut game),
                        Some("loading") => shell.begin_loading(),
                        Some("ready") => shell.preview_run_page(app::ui_shot::ready_page()),
                        Some("tickets") => {
                            let tickets = world.photograph_traps(&gpu, &mut game)?;
                            shell.show_photos(&gpu, world.photos.taken(), world.renderer.photos());
                            shell.preview_run_page(app::ui_shot::tickets_page(tickets));
                        }
                        Some("hud") | None => {}
                        Some(other) => return Err(format!("--ui: unknown page {other}")),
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
        let d = GameFiles::default();
        let files = GameFiles { rec: args.value("rec").unwrap_or(d.rec),levels: args.value("levels").unwrap_or(d.levels), car: args.value("car") };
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

    async fn film(args: &Args, gpu: &render::Gpu, world: &mut World, game: &mut game::Game, paths: &Paths, frames: usize, out: &std::path::Path) -> Result<(), String> {
        let every: usize = args.number("every")?.unwrap_or(4);
        let mut shell = app::shell::Shell::load(gpu, &paths.assets).await?;
        shell.lay_out_for_window(world.size);
        let mut ghost = String::new();
        for frame in 0..frames {
            let mut pedals = [0.0; 10];
            pedals[physics::car::CarInput::ACCELERATE] = if game.run_driving() { 1.0 } else { 0.0 };
            for _ in 0..every {
                game.tick(&game::TickInput::pack(&pedals, &[]));
            }
            let want = game::world_systems::run::game::ghost_car(game).unwrap_or("").to_string();
            if !want.is_empty() && want != ghost {
                world.set_ghost_source(Some(&viewer::load_car_source(paths, &want).await?))?;
                ghost = want;
            }
            shell.run_step(game);
            shell.prepare(gpu, Some(game), world.size, every as f32 / 60.0, (frame * every) as f32 / 60.0);
            world.settle_game(gpu, game);
            shell.overlay(gpu, &world.renderer, game, world.size);
            let missing = shell.missing_previews();
            if !missing.is_empty() {
                for id in missing {
                    shell.add_preview(gpu, &id, &viewer::load_car_source(paths, &id).await?)?;
                }
                world.settle_game(gpu, game);
                shell.overlay(gpu, &world.renderer, game, world.size);
            }
            let png = app::shot::encode_png(world.size.0, world.size.1, &world.renderer.read_color().await);
            let file = out.join(format!("{frame:04}.png"));
            std::fs::write(&file, png).map_err(|e| format!("{}: {e}", file.display()))?;
        }
        println!("wrote {frames} frames to {}", out.display());
        Ok(())
    }

    async fn wheel_rig(gpu: &render::Gpu, world: &mut World, game: &mut game::Game, spec: &str, out: &std::path::Path) -> Result<(), String> {
        let (cs, ss) = spec.split_once(';').unwrap_or((spec, "0"));
        let (compressions, steers): (Vec<f64>, Vec<f64>) = (viewer::number_list("--wheel-rig", cs)?, viewer::number_list("--wheel-rig", ss)?);
        if let Some(over) = std::env::args().find_map(|a| a.strip_prefix("--rig-geometry=").map(str::to_string)) {
            for kv in over.split(',') {
                let (k, v) = kv.split_once('=').ok_or("--rig-geometry wants key=value,...")?;
                let v: f64 = v.parse().map_err(|_| format!("--rig-geometry: {v} is not a number"))?;
                for p in game.car.vehicle.params.iter_mut() {
                    if !p.geometry.set(k, v) {
                        return Err(format!("--rig-geometry: unknown key {k}"));
                    }
                }
            }
        }
        game.replay = None;
        for _ in 0..400 {
            game.tick(&game::TickInput::default());
        }
        let hidden = game.config.f64("hidden_bump_travel");
        let Some(wheel) = game.car.vehicle.params.iter().position(|p| p.steers && p.side < 0.0) else { return Err("the car has no steered left wheel".into()) };
        for &c_mm in &compressions {
            for &deg in &steers {
                let v = &mut game.car.vehicle;
                for (p, w) in v.params.iter().zip(v.wheels.iter_mut()) {
                    let len = (p.rest_length as f64 - p.ride_compression as f64 - c_mm / 1000.0).clamp((p.rest_length - p.travel) as f64, (p.rest_length + p.travel) as f64);
                    w.suspension_length = len as f32;
                    w.position.x = p.hardpoint.x;
                    w.position.y = p.hardpoint.y - len as f32;
                    w.position.z = p.hardpoint.z;
                    w.steering = if p.steers { deg.to_radians() as f32 } else { 0.0 };
                }
                for view in ["front", "side", "quarter", "front_axle", "rear_axle", "low_side"] {
                    world.eye = Some(wheel_cam(game, wheel, view, hidden));
                    world.settle_game(gpu, game);
                    let rgba = world.renderer.read_color().await;
                    let png = app::shot::encode_png(world.size.0, world.size.1, &rgba);
                    let file = out.join(format!("rig-c{c_mm:+}-s{deg:+}-{view}.png"));
                    std::fs::write(&file, png).map_err(|e| format!("{}: {e}", file.display()))?;
                    println!("wrote {}", file.display());
                }
            }
        }
        Ok(())
    }

    async fn snap(gpu: &render::Gpu, world: &mut World, game: &game::Game, out: &std::path::Path, scene: &str, label: &str, wheel: usize) -> Result<(), String> {
        let hidden = game.config.f64("hidden_bump_travel");
        let v = &game.car.vehicle;
        let (p, w) = (&v.params[wheel], &v.wheels[wheel]);
        let x = v.geometry_travel(wheel);
        let frame = engine_sim::geometry::wheel_frame(&p.geometry, p.side, x, w.steering, p.radius as f64, p.steers);
        let comps: Vec<String> = v.params.iter().zip(&v.wheels).map(|(p, w)| format!("{:+.0}", p.travel_from_ride(w.suspension_length) * 1000.0)).collect();
        println!(
            "STAT {scene} {label} wheel={} side={:+} ride_mm={:.0} k={:.2} mass={:.0} vehicle_mass={:.0} max_force={:.0} bump={:.2}/{:.2} compression_mm=[{}] rack_deg={:+.1} yaw_deg={:+.2} camber_deg={:+.2} trail_mm={:.1} rack_torque_nm={:+.1} grounded={} speed_kmh={:.0}",
            p.name, p.side, p.ride_compression * 1000.0, p.stiffness, game.car.mass(), v.mass, p.max_force, p.bump_start, p.bump_rate, comps.join(","), w.steering.to_degrees(), frame.yaw.to_degrees(), frame.camber.to_degrees(), frame.trail_m * 1000.0, game.car.rack.torque, game.car.is_grounded(), game.car.vehicle.linear_velocity.length() * 3.6
        );
        for view in ["front", "side", "quarter"] {
            world.eye = Some(wheel_cam(game, wheel, view, hidden));
            world.settle_game(gpu, game);
            let rgba = world.renderer.read_color().await;
            let png = app::shot::encode_png(world.size.0, world.size.1, &rgba);
            let file = out.join(format!("scene-{scene}-{label}-{view}.png"));
            std::fs::write(&file, png).map_err(|e| format!("{}: {e}", file.display()))?;
        }
        Ok(())
    }

    async fn wheel_scene(gpu: &render::Gpu, world: &mut World, game: &mut game::Game, scene: &str, out: &std::path::Path) -> Result<(), String> {
        let mut game_replay_backup = game.replay.take();
        let drive = |throttle: f32, brake: f32, left: f32, right: f32, handbrake: f32| game::TickInput::pack(&[throttle, brake, left, right, handbrake, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
        let idle = game::TickInput::default();
        if !matches!(scene, "dive" | "corner" | "slide" | "lights") {
            for _ in 0..std::env::var("WHEEL_SETTLE").ok().and_then(|v| v.parse().ok()).unwrap_or(400) {
                game.tick(&idle);
            }
        }
        if matches!(scene, "dive" | "corner" | "slide" | "lights") {
            let from = std::env::var("WHEEL_REPLAY_TICK").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(if scene == "dive" { 2100 } else { 500 });
            game.replay = game_replay_backup.take();
            while (game.tick_no as usize) < from && game.tick_replay() {}
            game.replay = None;
        }
        let find = |game: &game::Game, side: f32| game.car.vehicle.params.iter().position(|p| p.steers && p.side == side).ok_or("no steered wheel on that side");
        let (fl, fr) = (find(game, -1.0)?, find(game, 1.0)?);
        let lift = |game: &mut game::Game, up: f32, rot: Option<[f32; 4]>| {
            let s = game.world.world.body_state(game.car.id);
            game.world.world.set_body_state(game.car.id, [s[0], s[1] + up, s[2]], rot.unwrap_or([s[3], s[4], s[5], s[6]]), [0.0; 3], [0.0; 3]);
            game.car.vehicle.sync(&mut game.world);
        };
        let comp = |game: &game::Game, i: usize| game.car.vehicle.params[i].travel_from_ride(game.car.vehicle.wheels[i].suspension_length);
        match scene {
            "rest" => snap(gpu, world, game, out, scene, "rest", fl).await?,
            "dive" => {
                snap(gpu, world, game, out, scene, "cruise", fl).await?;
                for _ in 0..25 {
                    game.tick(&drive(0.0, 1.0, 0.0, 0.0, 0.0));
                }
                snap(gpu, world, game, out, scene, "braking", fl).await?;
            }
            "corner" | "slide" => {
                let hb = if scene == "slide" { 1.0 } else { 0.0 };
                for _ in 0..if scene == "slide" { 30 } else { 45 } {
                    game.tick(&drive(if scene == "slide" { 0.5 } else { 0.7 }, 0.0, 1.0, 0.0, hb));
                }
                snap(gpu, world, game, out, scene, "inner", fl).await?;
                snap(gpu, world, game, out, scene, "outer", fr).await?;
            }
            "air" => {
                lift(game, 2.0, None);
                for _ in 0..12 {
                    game.tick(&idle);
                }
                snap(gpu, world, game, out, scene, "airborne", fl).await?;
            }
            "landing" => {
                lift(game, 2.5, None);
                let (mut best, mut at, mut prev) = (0.0f64, 0, 0.0f64);
                for k in 0..120 {
                    game.tick(&idle);
                    let c = comp(game, fl);
                    if c < prev && prev >= best && prev > 0.02 && at == 0 {
                        best = prev;
                        at = k;
                        snap(gpu, world, game, out, scene, "peak-bump", fl).await?;
                        snap(gpu, world, game, out, scene, "peak-bump-right", fr).await?;
                    }
                    prev = c;
                }
                println!("landing: peak compression {:.0} mm at tick {at}", best * 1000.0);
            }
            "flipped" => {
                lift(game, 1.5, Some([0.0, 0.0, 1.0, 0.0]));
                for _ in 0..10 {
                    game.tick(&idle);
                }
                snap(gpu, world, game, out, scene, "upside-down", fl).await?;
                snap(gpu, world, game, out, scene, "upside-down-right", fr).await?;
            }
            "crash-front" | "crash-corner" | "crash-side" | "crash-rear" | "crash-wreck" => {
                game.car.damage.invulnerable = false;
                let wreck = scene == "crash-wreck";
                let car = config::Catalogue::by_id(&game.catalogue.cars, &game::fitting::car_id(game));
                if let Some(hp) = car.and_then(|c| c.get("max_hp")).and_then(config::Value::as_f64) {
                    (game.car.damage.max_hp, game.car.damage.hp) = (hp, hp);
                }
                let speed = std::env::var("CRASH_KMH").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(50.0) / 3.6;
                lift(game, 0.02, None);
                let t = game.car.vehicle.transform;
                let (nose, side) = (game.half_length, game.half_width);
                let v = gdcompat::Vec3::new;
                let (post, half, heading) = match scene {
                    "crash-front" => (v(0.0, 0.3, -nose - 0.5), [2.0, 2.0, 0.2], v(0.0, 0.0, -1.0)),
                    "crash-corner" => (v(-side, 0.3, -nose - 0.5), [0.4, 2.0, 0.2], v(0.0, 0.0, -1.0)),
                    "crash-rear" => (v(-side, 0.3, nose + 0.5), [0.6, 2.0, 0.2], v(0.0, 0.0, 1.0)),
                    _ => (v(-side - 0.4, 0.3, game.car.vehicle.params[fl].hardpoint.z - 0.4), [0.2, 2.0, 0.2], v(-1.0, 0.0, 0.0)),
                };
                let s = game.world.world.body_state(game.car.id);
                let rot = [s[3], s[4], s[5], s[6]];
                if !wreck {
                    game.world.world.add_body_ex(&physics::Shape::boxed(half), physics::vehicle::arr(t.xform(post)), rot, physics::Motion::Static, physics::BodySpec { layer: 1, mask: 1, ..Default::default() });
                    game.world.world.set_body_state(game.car.id, [s[0], s[1], s[2]], rot, physics::vehicle::arr(t.basis.xform(heading) * speed), [0.0; 3]);
                    game.car.vehicle.sync(&mut game.world);
                }
                for _ in 0..400 {
                    game.tick(&idle);
                }
                if wreck {
                    knock_to_zero(game, nose, side);
                    world.eye = None;
                    for (view, ticks) in [("cut", 1), ("orbit", 150)] {
                        for _ in 0..ticks {
                            game.tick(&idle);
                        }
                        world.settle_game(gpu, game);
                        let rgba = world.renderer.read_color().await;
                        let file = out.join(format!("scene-{scene}-{view}.png"));
                        std::fs::write(&file, app::shot::encode_png(world.size.0, world.size.1, &rgba)).map_err(|e| format!("{}: {e}", file.display()))?;
                    }
                }
                if let Ok(weather) = std::env::var("CRASH_WEATHER") {
                    game.systems.forced_weather = weather.clone();
                    game.show_weather(&weather);
                }
                if std::env::var("CRASH_FRIEND").is_ok() {
                    world.show_own_car_as_player("friend")?;
                    let t = game.car.vehicle.transform;
                    let mut track = game::world_systems::run::remote::Track::default();
                    track.dents = game.car.damage.dents.clone();
                    let beside = game::world_systems::run::lobby::Pose { id: "friend".into(), car: game::fitting::car_id(game), pos: physics::vehicle::arr(t.xform(gdcompat::Vec3::new(2.6, 0.0, 0.0))), rot: physics::vehicle::quat_from_basis(&t.basis), ..Default::default() };
                    track.push(beside, platform::now_ms() / 1000.0 + 3600.0);
                    game.systems.enter_lobby(game::world_systems::run::lobby::Lobby::host("CRSH", "me"));
                    game.systems.remote_mut().unwrap().insert("friend".into(), track);
                }
                let d = &game.car.damage;
                println!("CRASH {scene} hp={:.0}/{:.0} toe_deg={:?} dampers_lost={:.2?} mounts={:?}", d.hp, d.max_hp, d.wheel_toe.map(|t| (t.to_degrees() * 10.0).round() / 10.0), d.damper_wear, d.mounts);
                snap(gpu, world, game, out, scene, "wheel", fl).await?;
                for (view, eye) in [("left", [-3.4, 1.3, -4.2]), ("right", [3.4, 1.3, -4.2]), ("nose", [0.0, 0.8, -6.0]), ("tail", [-3.4, 1.3, 4.6]), ("above", [0.0, 6.5, 0.1])] {
                    world.eye = Some(car_cam(game, eye));
                    world.settle_game(gpu, game);
                    let rgba = world.renderer.read_color().await;
                    let file = out.join(format!("scene-{scene}-{view}.png"));
                    std::fs::write(&file, app::shot::encode_png(world.size.0, world.size.1, &rgba)).map_err(|e| format!("{}: {e}", file.display()))?;
                    if view == "left" {
                        let state = out.join(format!("state-{scene}.json"));
                        std::fs::write(&state, world.capture(game, 0.0).to_string()).map_err(|e| format!("{}: {e}", state.display()))?;
                    }
                }
            }
            "lights" => {
                let weather = std::env::var("CRASH_WEATHER").unwrap_or_else(|_| "night".into());
                game.systems.forced_weather = weather.clone();
                game.show_weather(&weather);
                for (view, eye) in [("oncoming", [0.0, 1.1, -14.0]), ("oncoming-near", [0.6, 1.1, -7.0]), ("oncoming-far", [0.0, 1.4, -40.0]), ("oncoming-edge", [6.0, 1.3, -12.0]), ("coast", [-2.4, 1.6, 6.0]), ("brake", [-2.4, 1.6, 6.0]), ("backfire", [-2.4, 1.6, 6.0]), ("nitrous", [-2.4, 1.6, 6.0])] {
                    game.tick(&idle);
                    world.eye = Some(car_cam(game, eye));
                    world.settle_game(gpu, game);
                    game.tick(&idle);
                    game.car.brake_lamp = if view == "brake" { 1.0 } else { 0.0 };
                    game.car.drivetrain.engine.nitrous_delivering = view == "nitrous";
                    if view == "backfire" {
                        game.car.drivetrain.engine.limiter_cut_count += 1;
                    }
                    world.eye = Some(car_cam(game, eye));
                    world.draw_moving(gpu, game);
                    let rgba = world.renderer.read_color().await;
                    let file = out.join(format!("scene-lights-{view}.png"));
                    std::fs::write(&file, app::shot::encode_png(world.size.0, world.size.1, &rgba)).map_err(|e| format!("{}: {e}", file.display()))?;
                }
            }
            other => return Err(format!("--wheel-scene: unknown scene {other} (rest, dive, corner, slide, air, landing, flipped, lights, crash-front, crash-corner, crash-side, crash-rear, crash-wreck)")),
        }
        Ok(())
    }

    fn knock_to_zero(game: &mut game::Game, nose: f32, side: f32) {
        let v = gdcompat::Vec3::new;
        let hits: usize = std::env::var("CRASH_HITS").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
        let around = [(v(-0.8, 0.1, -1.0), v(0.4, 0.0, 1.0)), (v(1.0, 0.1, -0.5), v(-1.0, 0.0, 0.1)), (v(0.6, 0.1, 1.0), v(-0.2, 0.0, -1.0)), (v(0.5, 0.0, -1.0), v(0.0, 0.0, 1.0)), (v(-1.0, 0.1, 0.4), v(1.0, 0.0, 0.0)), (v(1.0, 0.2, -0.95), v(-1.0, 0.0, 0.5)), (v(-0.7, 0.1, 1.0), v(0.3, 0.0, -1.0)), (v(1.0, 0.0, 0.3), v(-1.0, 0.0, 0.0))];
        let cfg = game.car.dcfg.clone();
        let loss = game.car.damage.max_hp / hits as f64;
        for (at, push) in around.iter().cycle().take(hits) {
            let hit = physics::dents::Hit { at: v(at.x * side, at.y, at.z * nose), push: *push };
            game.car.damage.dent(hit, loss, &cfg);
            game.car.damage.apply_loss(loss);
        }
        let around_body: Vec<f32> = (0..200).map(|i| {
            let (along, k) = (i as f32 / 100.0 % 1.0 * 2.0 - 1.0, if i < 100 { 1.0 } else { -1.0 });
            let at = if i % 4 == 0 { v(along * side, 0.1, k * nose) } else { v(k * side, 0.1, along * nose) };
            game.car.damage.dents.sample(at).length()
        }).collect();
        let deep = around_body.iter().copied().fold(0.0, f32::max);
        println!("WRECK hits={hits} deepest={:.0}cm average={:.0}cm", deep * 100.0, around_body.iter().sum::<f32>() / 2.0);
    }

    fn car_cam(game: &game::Game, from: [f32; 3]) -> [f32; 15] {
        use glam::Vec3;
        let t = &game.car.vehicle.transform;
        let at = |p: [f32; 3]| Vec3::from(physics::vehicle::arr(t.xform(gdcompat::Vec3::new(p[0], p[1], p[2]))));
        let eye = at(from);
        let back = (eye - at([0.0, 0.1, 0.0])).normalize();
        let nose = at([0.0, 0.0, -1.0]) - at([0.0; 3]);
        let right = if back.y > 0.9 { nose.cross(back) } else { Vec3::Y.cross(back) }.normalize();
        let mut f = [0.0; 15];
        f[..9].copy_from_slice(&[right, back.cross(right), back].map(|c| c.to_array()).concat());
        f[9..12].copy_from_slice(&eye.to_array());
        (f[12], f[13], f[14]) = (45.0, 0.05, 4000.0);
        f
    }

    fn wheel_cam(game: &game::Game, wheel: usize, view: &str, hidden: f64) -> [f32; 15] {
        use glam::Vec3;
        let t = &game.car.vehicle.transform;
        let p = &game.car.vehicle.params[wheel];
        let hub = game::car_visual::wheel_poses(&game.car, hidden)[wheel].hub;
        let target = t.xform(gdcompat::Vec3::new(hub[0], hub[1], hub[2]));
        let col = |i: usize| { let c = t.basis.column(i); Vec3::new(c.x, c.y, c.z) };
        let (x, y, z) = (col(0), col(1), col(2));
        let target = Vec3::new(target.x, target.y, target.z);
        let axle_end = match view {
            "front_axle" => Some(-1.0),
            "rear_axle" => Some(1.0),
            "low_side" => Some(0.0),
            _ => None,
        };
        let target = axle_end.map_or(target, |end| {
            let mid = t.xform(gdcompat::Vec3::new(-0.2, hub[1], p.hardpoint.z.abs() * end));
            Vec3::new(mid.x, mid.y, mid.z)
        });
        let (right, up, back) = match view {
            "front_axle" => (-x, y, -z),
            "rear_axle" => (x, y, z),
            "front" => (-x, y, -z),
            "side" | "low_side" => (-z * p.side, y, x * p.side),
            _ => {
                let back = (x * p.side - z).normalize();
                (y.cross(back).normalize(), y, back)
            }
        };
        let eye = target + back * 2.2;
        let mut f = [0.0; 15];
        f[..9].copy_from_slice(&[right, up, back].map(|c| c.to_array()).concat());
        f[9..12].copy_from_slice(&eye.to_array());
        f[12] = 35.0;
        f[13] = 0.05;
        f[14] = 4000.0;
        f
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
