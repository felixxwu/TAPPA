//! Phone entry points: Android runs the Hafren replay offscreen from a data folder and writes the report next to it; iOS plays the game full-screen from the app bundle.

use crate::game_loop::GameFiles;
use crate::viewer::Paths;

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
        let (perf, sim) = game_loop::replay_auto(&gpu, &mut world, &files, None, &Options { fixed: false, ticks: 0 }).await;
        let mut device = viewer::device_info(&gpu, false);
        device["sim"] = sim.into();
        let report = perf.report("rust-game-phone", &platform::iso_now(), device);
        let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        let file = format!("{dir}/report.json");
        std::fs::write(&file, &text).map_err(|e| format!("{file}: {e}"))?;
        Ok(text)
    })
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info));
    let dir = app.external_data_path().map(|p| p.display().to_string()).unwrap_or_default();
    std::thread::spawn(move || match run_replay(&dir) {
        Ok(_) => log::info!("replay done, report in {dir}/report.json"),
        Err(e) => log::error!("replay failed: {e}"),
    });
    // The activity must keep pumping events or Android kills it as unresponsive.
    loop {
        app.poll_events(None, |_| {});
    }
}

/// Called from ios/Viewer/main.m with the app bundle's `data` folder: opens the full-screen game and returns only when the app exits.
#[cfg(target_os = "ios")]
#[no_mangle]
pub extern "C" fn viewer_play(dir: *const std::os::raw::c_char) -> i32 {
    let dir = unsafe { std::ffi::CStr::from_ptr(dir) }.to_string_lossy().into_owned();
    let files = GameFiles { rec: format!("{dir}/hafren.rec"), car_setup: format!("{dir}/car_setup.json"), levels: format!("{dir}/levels"), car: None };
    let paths = Paths { assets: format!("{dir}/neutral"), levels: format!("{dir}/levels") };
    match crate::play::run(crate::play::PlayOptions { paths, files, frames: 0, screenshot: None, autodrive: false, inputs: None, cam: None, spikes: false }) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("play failed: {e}");
            1
        }
    }
}
