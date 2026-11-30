//! Phone entry points: both run the Hafren replay offscreen from a data folder and write the report next to it.

use crate::game_loop::{self, GameFiles};
use crate::viewer::{self, Options, Paths, World};

/// Reads `<dir>/neutral` and `<dir>/levels`, writes `<dir>/report.json`.
pub fn run_replay(dir: &str) -> Result<String, String> {
    pollster::block_on(async {
        let gpu = render::Gpu::new(false).await?;
        let inputs = viewer::load(&Paths { assets: format!("{dir}/neutral"), levels: format!("{dir}/levels"), car: None }).await?;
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

/// Called from ios/Viewer/main.m with the app's Documents folder; returns 0 on success.
#[cfg(target_os = "ios")]
#[no_mangle]
pub extern "C" fn viewer_run_replay(dir: *const std::os::raw::c_char) -> i32 {
    let dir = unsafe { std::ffi::CStr::from_ptr(dir) }.to_string_lossy().into_owned();
    match run_replay(&dir) {
        Ok(_) => 0,
        Err(e) => {
            eprintln!("replay failed: {e}");
            1
        }
    }
}
