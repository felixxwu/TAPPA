#[cfg(not(target_arch = "wasm32"))]
mod native {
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
        if !args.flag("replay") && args.value("shot").is_none() {
            return Err("usage: viewer --check=<jolt|jolt_worker|gpu> | --replay | --shot=<tick>,... [--out=dir] [--assets=dir] [--levels=dir] [--fixed] [--size=WxH] [--ticks=N] [--label=name] [--software]".into());
        }
        pollster::block_on(drive(&args))
    }

    async fn drive(args: &Args) -> Result<(), String> {
        let defaults = Paths::default();
        let paths = Paths { assets: args.value("assets").unwrap_or(defaults.assets), levels: args.value("levels").unwrap_or(defaults.levels) };
        let gpu = render::Gpu::new(args.flag("software")).await?;
        let inputs = viewer::load(&paths).await?;
        let (w, h) = match args.value("size").and_then(|s| s.split_once('x').map(|(a, b)| (a.parse().ok(), b.parse().ok()))) {
            Some((Some(w), Some(h))) => (w, h),
            _ => (0, 0),
        };
        let mut world = World::new(&gpu, inputs, w, h)?;
        let out = PathBuf::from(args.value("out").unwrap_or_else(|| "build/bench-results".into()));
        std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        if let Some(ticks) = args.value("shot") {
            for tick in ticks.split(',').filter_map(|t| t.trim().parse::<usize>().ok()) {
                world.settle(&gpu, tick);
                let rgba = world.renderer.read_color().await;
                let png = app::shot::encode_png(world.size.0, world.size.1, &rgba);
                let file = out.join(format!("{tick}.png"));
                std::fs::write(&file, png).map_err(|e| format!("{}: {e}", file.display()))?;
                println!("wrote {}", file.display());
                println!("pose {tick} {}", world.pose(tick));
            }
            return Ok(());
        }
        let opts = Options { fixed: args.flag("fixed"), ticks: args.value("ticks").and_then(|t| t.parse().ok()).unwrap_or(0) };
        let perf = viewer::replay(&gpu, &mut world, None, &opts).await;
        let label = args.value("label").unwrap_or_else(|| "rust-viewer".into());
        let stamp = platform::iso_now();
        let report = perf.report(&label, &stamp, viewer::device_info(&gpu, false));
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
