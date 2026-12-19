//! asset_check [--font-scale] <neutral dir> [levels dir]: reads every neutral file it knows (the neutral dir's index.json and camera_path.tapn, the levels dir's bakes), exits non-zero naming any file it can't read.

use assets::{bake::LevelBake, buildings, camera::{self, CameraPath}, font::Font, level_json, scene::Scene, texture::Texture};
use serde_json::Value;
use std::{fs, path::Path, process::exit};

fn font_scale(dir: &str) -> ! {
    let font = fs::read(Path::new(dir).join("fonts/Jersey10.ttf.tapn")).map_err(|e| e.to_string()).and_then(|x| Font::load(&x));
    match font {
        Err(e) => {
            eprintln!("asset_check --font-scale: {e}");
            exit(1)
        }
        Ok(f) => {
            let diffs = f.scale_check();
            if diffs.is_empty() {
                println!("font-scale: 36 px is exactly 2x the 18 px glyphs (U+0020..U+00FF)");
            } else {
                println!("font-scale: {} glyphs differ, the UI needs two atlases", diffs.len());
                diffs.iter().take(20).for_each(|d| println!("  {d}"));
            }
            exit(0)
        }
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--font-scale") {
        args.remove(i);
        font_scale(args.get(1).map(String::as_str).unwrap_or("build/neutral"));
    }
    let levels = args.get(2).map(String::as_str).unwrap_or("tools/levels");
    let mut read = 0;
    let mut failed = false;
    let mut check = |what: String, r: Result<(), String>| match r {
        Ok(()) => read += 1,
        Err(e) => {
            eprintln!("asset_check: {what}: {e}");
            failed = true;
        }
    };
    let dir = args.get(1).map(String::as_str).unwrap_or("build/neutral");
    let index = Path::new(dir).join("index.json");
    if index.exists() {
        let files = fs::read(&index).map_err(|e| e.to_string()).and_then(|x| serde_json::from_slice::<Value>(&x).map_err(|e| e.to_string()));
        match files {
            Err(e) => check(index.to_string_lossy().to_string(), Err(e)),
            Ok(v) => {
                for f in v["files"].as_array().into_iter().flatten() {
                    let (rel, kind) = (f["path"].as_str().unwrap_or(""), f["kind"].as_str().unwrap_or(""));
                    let bytes = fs::read(Path::new(dir).join(rel)).map_err(|e| e.to_string());
                    let r = bytes.and_then(|x| match kind {
                        "texture" => Texture::load(&x).map(drop),
                        "scene" => Scene::load(&x).map(drop),
                        "font" => Font::load(&x).map(drop),
                        "ogg" => Ok(()),
                        _ => Err(format!("unknown kind {kind}")),
                    });
                    check(rel.to_string(), r);
                }
            }
        }
    }
    let cam = Path::new(dir).join(camera::FILE);
    if cam.exists() {
        check(cam.to_string_lossy().to_string(), fs::read(&cam).map_err(|e| e.to_string()).and_then(|x| CameraPath::load(&x).map(drop)));
    }
    let entries = match fs::read_dir(levels) {
        Ok(d) => d.flatten().map(|e| e.path()).collect::<Vec<_>>(),
        Err(e) => {
            check(levels.to_string(), Err(e.to_string()));
            Vec::new()
        }
    };
    for bin in entries.iter().filter(|p| p.to_string_lossy().ends_with(".bake.bin")) {
        let base = bin.to_string_lossy().trim_end_matches(".bake.bin").to_string();
        let b = bin.to_string_lossy().to_string();
        check(b.clone(), fs::read(bin).map_err(|e| e.to_string()).and_then(|x| LevelBake::load(&x).map(drop)));
        let json = format!("{base}.json");
        if Path::new(&json).exists() {
            check(json.clone(), fs::read(&json).map_err(|e| e.to_string()).and_then(|x| level_json::load(&x).map(drop)));
        }
        let bb = format!("{base}.buildings.bin");
        if Path::new(&bb).exists() {
            check(bb.clone(), fs::read(&bb).map_err(|e| e.to_string()).and_then(|x| buildings::parse_bin(&x).map(drop)));
        }
    }
    if read == 0 {
        eprintln!("asset_check: nothing to read in {dir} or {levels}");
        failed = true;
    }
    println!("asset_check: read {read} files");
    exit(failed as i32);
}
