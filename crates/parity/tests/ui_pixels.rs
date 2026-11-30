//! UI pixel parity: the Rust viewer's pages and HUD against Godot's captures (`tools/ui_pixel_check.sh`, diffs in `build/visual_diff/ui/`).

use std::path::Path;
use std::process::Command;

#[test]
fn the_ui_pixels_match_godots_within_budget() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join("build/visual_diff/ui/godot/step_2.png").exists() || !root.join("build/visual_diff/ui/rust/pause_resume.png").exists() {
        assert!(std::env::var("TAPPA_PARITY_REQUIRED").is_err(), "ui pixels: captures missing, run tools/ui_pixel_check.sh capture");
        return;
    }
    let out = Command::new("python3").args(["tools/ui_pixels.py"]).current_dir(&root).output().expect("python3");
    println!("{}", String::from_utf8_lossy(&out.stdout));
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
}
