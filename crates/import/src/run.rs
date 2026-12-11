//! Imports every source file `assets.json` lists, plus the car and the JSON resources, and writes the whole neutral tree.

use crate::{car, font, out::Out, scene, settings::{self, Settings}, texture};
use std::{fs, path::Path};

const JSON_SOURCES: [(&str, &str); 3] = [
    ("theme/ui_theme.tres.json", "resource"),
    ("materials/wheel_tire.tres.json", "resource"),
    ("shader_globals.json", "shader_globals"),
];

fn import_one(root: &Path, rel: &str, opts: &Settings, out: &mut Out) -> Result<(), String> {
    let src = root.join(rel);
    let res = format!("res://{rel}");
    let bytes = fs::read(&src).map_err(|e| e.to_string())?;
    let io = |e: std::io::Error| e.to_string();
    match opts.string("importer") {
        Some("texture") => {
            let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            let (header, sections) = texture::import(&ext, &bytes, opts)?;
            out.tapn(&res, "texture", header, sections).map_err(io)
        }
        Some("scene") => {
            let (header, sections) = scene::import(&src, root, opts)?;
            out.tapn(&res, "scene", header, sections).map_err(io)
        }
        Some("font_data_dynamic") => {
            let (header, sections) = font::import(&bytes)?;
            out.tapn(&res, "font", header, sections).map_err(io)
        }
        Some("oggvorbisstr") => out.copy(&res, "ogg", &bytes).map_err(io),
        _ => Ok(()),
    }
}

/// Imports everything under `root` into `out_dir`; returns the files that failed, each with its reason.
pub fn run(root: &Path, out_dir: &Path) -> Result<Vec<String>, String> {
    let mut out = Out::new(out_dir);
    let mut failures = Vec::new();
    for (rel, opts) in settings::manifest(root)? {
        if let Err(e) = import_one(root, &rel, &opts, &mut out) {
            failures.push(format!("{rel}: {e}"));
        }
    }
    let mut car_failure = car::import(root, &mut out).err();
    for (rel, kind) in JSON_SOURCES {
        let text = fs::read(root.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
        let data: serde_json::Value = serde_json::from_slice(&text).map_err(|e| format!("{rel}: {e}"))?;
        let source = data["source"].as_str().map_or_else(|| format!("res://{rel}"), str::to_string);
        out.json(rel, kind, &source, &text).map_err(|e| e.to_string())?;
    }
    failures.extend(car_failure.take());
    out.finish().map_err(|e| e.to_string())?;
    Ok(failures)
}
