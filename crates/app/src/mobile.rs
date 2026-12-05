//! Phone entry points: both play the game full-screen, from the data folder the app bundles (iOS: the app bundle, Android: the APK's assets unpacked to internal storage); Android still runs the offscreen Hafren replay when a `replay` marker file sits in its external data folder.

use crate::game_loop::GameFiles;
use crate::viewer::Paths;

fn play_options(dir: &str) -> crate::play::PlayOptions {
    let files = GameFiles { rec: format!("{dir}/hafren.rec"), car_setup: format!("{dir}/car_setup.json"), levels: format!("{dir}/levels"), car: None };
    let paths = Paths { assets: format!("{dir}/neutral"), levels: format!("{dir}/levels") };
    crate::play::PlayOptions { paths, files, frames: 0, screenshot: None, autodrive: false, inputs: None, cam: None, spikes: false, windowed: false }
}

/// Android only: reads `<dir>/neutral` and `<dir>/levels`, writes `<dir>/report.json`.
#[cfg(target_os = "android")]
pub fn run_replay(dir: &str) -> Result<String, String> {
    use crate::game_loop;
    use crate::viewer::{self, Options, World};
    pollster::block_on(async {
        let gpu = render::Gpu::new(false).await?;
        let inputs = viewer::load(&Paths { assets: format!("{dir}/neutral"), levels: format!("{dir}/levels") }).await?;
        let mut world = World::new(&gpu, inputs, 0, 0)?;
        let files = GameFiles { rec: format!("{dir}/hafren.rec"), car_setup: format!("{dir}/car_setup.json"), levels: format!("{dir}/levels"), car: None };
        let perf = game_loop::replay_game(&gpu, &mut world, &files, None, &Options { fixed: false, ticks: 0 }).await?;
        let mut device = viewer::device_info(&gpu, false);
        device["sim"] = "game".into();
        let report = perf.report("rust-game-phone", &platform::iso_now(), device);
        let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        let file = format!("{dir}/report.json");
        std::fs::write(&file, &text).map_err(|e| format!("{file}: {e}"))?;
        Ok(text)
    })
}

/// Copies the APK's `assets/data` (listed in its `index.txt`: a version line, then one relative path per line) into `dir`, unless `dir` already holds that version. AssetManager cannot list subfolders, hence the index.
#[cfg(target_os = "android")]
fn extract_assets(app: &android_activity::AndroidApp, dir: &std::path::Path) -> Result<(), String> {
    use std::ffi::CString;
    let assets = app.asset_manager();
    let open = |name: &str| assets.open(&CString::new(format!("data/{name}")).unwrap()).ok_or(format!("missing asset data/{name}"));
    let mut index = String::new();
    std::io::Read::read_to_string(&mut open("index.txt")?, &mut index).map_err(|e| e.to_string())?;
    let (version, files) = index.split_once('\n').unwrap_or((&index, ""));
    let stamp = dir.join(".version");
    if std::fs::read_to_string(&stamp).is_ok_and(|v| v == version) {
        return Ok(());
    }
    for name in files.lines().filter(|l| !l.is_empty()) {
        let to = dir.join(name);
        let err = |e: std::io::Error| format!("{}: {e}", to.display());
        std::fs::create_dir_all(to.parent().unwrap()).map_err(err)?;
        std::io::copy(&mut open(name)?, &mut std::fs::File::create(&to).map_err(err)?).map_err(err)?;
    }
    std::fs::write(&stamp, version).map_err(|e| format!("{}: {e}", stamp.display()))
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info));
    if let Some(external) = app.external_data_path().filter(|p| p.join("replay").exists()) {
        let dir = external.display().to_string();
        std::thread::spawn(move || match run_replay(&dir) {
            Ok(_) => log::info!("replay done, report in {dir}/report.json"),
            Err(e) => log::error!("replay failed: {e}"),
        });
        // The activity must keep pumping events or Android kills it as unresponsive.
        loop {
            app.poll_events(None, |_| {});
        }
    }
    let Some(root) = app.internal_data_path() else { return log::error!("no internal data path") };
    // Saves and photos live under $HOME (`platform::storage::godot_user_dir`), which Android leaves unset.
    std::env::set_var("HOME", &root);
    let data = root.join("data");
    // First launch after an install or update copies the game data out of the APK; it runs on a thread so the window opens and input keeps being serviced, and `play` waits for it before loading.
    let (unpack, to) = (app.clone(), data.clone());
    *crate::play::STARTUP_JOB.lock().unwrap() = Some(std::thread::spawn(move || extract_assets(&unpack, &to)));
    platform::window::set_android_app(app);
    if let Err(e) = crate::play::run(play_options(&data.display().to_string())) {
        log::error!("play failed: {e}");
    }
}

/// Called from ios/Viewer/main.m with the app bundle's `data` folder: opens the full-screen game and returns only when the app exits.
#[cfg(target_os = "ios")]
#[no_mangle]
pub extern "C" fn viewer_play(dir: *const std::os::raw::c_char) -> i32 {
    let dir = unsafe { std::ffi::CStr::from_ptr(dir) }.to_string_lossy().into_owned();
    match crate::play::run(play_options(&dir)) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("play failed: {e}");
            1
        }
    }
}
