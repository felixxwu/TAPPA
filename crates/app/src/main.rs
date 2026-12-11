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
        if args.flag("pads") || args.value("pads").is_some() {
            // `--pads` runs until Ctrl+C; `--pads=<seconds>` stops after that long (and prints the ranges seen).
            return platform::pads::monitor(args.value("pads").and_then(|s| s.parse().ok()));
        }
        if args.flag("setup-wheel") {
            return app::wheel_setup::run();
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
            return Err("usage: viewer --pads[=seconds] | --setup-wheel | --play [--windowed] [--frames=N] [--screenshot=file] [--autodrive] [--inputs=file] [--spikes] | --check=<jolt|jolt_worker|gpu> | --replay [--rec=file] [--car-setup=file] | --game-shot=<tick>,... [--rec=file] [--car-setup=file] [--out=dir] [--assets=dir] [--levels=dir] [--fixed] [--size=WxH] [--ticks=N] [--car=id] [--cam=side|front|rear|three_quarter|cockpit|bonnet] [--drive=lock_brake] [--wheel-rig=<mm list>;<deg list> [--rig-geometry=key=value,...]] [--wheel-scene=rest|dive|corner|slide|air|landing|flipped] [--label=name] [--software] [--ui=hud|pause|loading] | --ui-shot=<name|all> [--out=dir] | --state=state.json [--out=dir] [--size=WxH]".into());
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
            if let Some(scene) = args.value("wheel-scene") {
                wheel_scene(&gpu, &mut world, &mut game, &scene, &out).await?;
                return Ok(());
            }
            if let Some(rig) = args.value("wheel-rig") {
                wheel_rig(&gpu, &mut world, &mut game, &rig, &out).await?;
                return Ok(());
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

    /// `--wheel-rig=<compression mm list>;<steer degree list>`: puts the front-left wheel through every compression and rack angle
    /// (travel from ride height; the suspension length and steering are overwritten, nothing is ticked) and writes a front, side and front-outboard close-up of each.
    /// The wheel is drawn by the same `wheel_poses` the game uses, so this checks the real pose code.
    async fn wheel_rig(gpu: &render::Gpu, world: &mut World, game: &mut game::Game, spec: &str, out: &std::path::Path) -> Result<(), String> {
        let list = |s: &str| -> Vec<f64> { s.split(',').filter_map(|v| v.trim().parse().ok()).collect() };
        let (cs, ss) = spec.split_once(';').unwrap_or((spec, "0"));
        let (compressions, steers) = (list(cs), list(ss));
        // `--rig-geometry=key=value,...` overrides the authored geometry on both axles for this rig only (try toe or bump steer without retuning a car).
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
        // The spawn drops the car from a height: let it come to rest on its springs first.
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
                for view in ["front", "side", "quarter"] {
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

    /// One close-up set (front, side, front-outboard) of `wheel` as the game poses it now, plus a `STAT` line of what the geometry says about it.
    async fn snap(gpu: &render::Gpu, world: &mut World, game: &game::Game, out: &std::path::Path, scene: &str, label: &str, wheel: usize) -> Result<(), String> {
        let hidden = game.config.f64("hidden_bump_travel");
        let v = &game.car.vehicle;
        let (p, w) = (&v.params[wheel], &v.wheels[wheel]);
        let x = p.travel_from_ride(w.suspension_length);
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

    /// `--wheel-scene=<name>`: drives the real physics into a situation and photographs the front wheels there.
    /// Scenes: rest, dive, corner, slide, air, landing, flipped.
    async fn wheel_scene(gpu: &render::Gpu, world: &mut World, game: &mut game::Game, scene: &str, out: &std::path::Path) -> Result<(), String> {
        let mut game_replay_backup = game.replay.take();
        let drive = |throttle: f32, brake: f32, left: f32, right: f32, handbrake: f32| game::TickInput::pack(&[throttle, brake, left, right, handbrake, 0.0, 0.0, 0.0, 0.0, 0.0], &[]);
        let idle = game::TickInput::default();
        if !matches!(scene, "dive" | "corner" | "slide") {
            for _ in 0..std::env::var("WHEEL_SETTLE").ok().and_then(|v| v.parse().ok()).unwrap_or(400) {
                game.tick(&idle);
            }
        }
        // The yard is small and walled in: the driving scenes start from the recorded run, out on the road and already at speed,
        // then take over with scripted inputs (`WHEEL_REPLAY_TICK` picks the moment: by default a near-straight 175 km/h stretch for `dive`, a 76 km/h one for `corner` and `slide`).
        if matches!(scene, "dive" | "corner" | "slide") {
            let from = std::env::var("WHEEL_REPLAY_TICK").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(if scene == "dive" { 2100 } else { 500 });
            game.replay = game_replay_backup.take();
            while (game.tick_no as usize) < from && game.tick_replay() {}
            game.replay = None;
        }
        let find = |game: &game::Game, side: f32| game.car.vehicle.params.iter().position(|p| p.steers && p.side == side).ok_or("no steered wheel on that side");
        let (fl, fr) = (find(game, -1.0)?, find(game, 1.0)?);
        // Lifts the car `up` metres and sets it falling from rest with the given orientation (x, y, z, w).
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
                    // The tick just after the peak: compression has begun to fall.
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
            other => return Err(format!("--wheel-scene: unknown scene {other} (rest, dive, corner, slide, air, landing, flipped)")),
        }
        Ok(())
    }

    /// A close camera on one wheel: `front` looks back at it from ahead of the car (camber shows), `side` from outboard, `quarter` from ahead and outboard.
    fn wheel_cam(game: &game::Game, wheel: usize, view: &str, hidden: f64) -> [f32; 15] {
        use glam::Vec3;
        let t = &game.car.vehicle.transform;
        let p = &game.car.vehicle.params[wheel];
        let hub = game::car_visual::wheel_poses(&game.car, hidden)[wheel].hub;
        let target = t.xform(gdcompat::Vec3::new(hub[0], hub[1], hub[2]));
        let col = |i: usize| { let c = t.basis.column(i); Vec3::new(c.x, c.y, c.z) };
        let (x, y, z) = (col(0), col(1), col(2));
        let target = Vec3::new(target.x, target.y, target.z);
        let (right, up, back) = match view {
            // Ahead of the car looking back along it: the camera's right is the car's left.
            "front" => (-x, y, -z),
            "side" => (-z * p.side, y, x * p.side),
            _ => {
                // From ahead and outboard at 45 degrees: toe, steer angle and camber all show.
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
