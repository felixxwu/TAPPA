//! Walks the project's asset folders, imports every file its `.import` sidecar names, and writes the whole neutral tree.

use crate::{car, font, ini::Ini, out::Out, scene, texture};
use std::{fs, path::{Path, PathBuf}};

const FOLDERS: [&str; 7] = ["blender", "models", "textures", "icons", "fonts", "tools/levels", "music"];
const JSON_SOURCES: [(&str, &str); 3] = [
    ("theme/ui_theme.tres.json", "resource"),
    ("materials/wheel_tire.tres.json", "resource"),
    ("shader_globals.json", "shader_globals"),
];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|e| e == "import") {
            out.push(p.with_extension(""));
        }
    }
}

fn import_one(root: &Path, src: &Path, out: &mut Out) -> Result<(), String> {
    let res = format!("res://{}", src.strip_prefix(root).unwrap().to_string_lossy());
    let sidecar = fs::read_to_string(format!("{}.import", src.display())).map_err(|e| e.to_string())?;
    let ini = Ini::parse(&sidecar);
    let bytes = fs::read(src).map_err(|e| e.to_string())?;
    let io = |e: std::io::Error| e.to_string();
    match ini.string("remap", "importer").as_deref() {
        Some("texture") => {
            let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            let (header, sections) = texture::import(&ext, &bytes, &ini)?;
            out.tapn(&res, "texture", header, sections).map_err(io)
        }
        Some("scene") => {
            let (header, sections) = scene::import(src, root, &ini)?;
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
    let mut files = Vec::new();
    for f in FOLDERS {
        sources(&root.join(f), &mut files);
    }
    for src in files {
        if let Err(e) = import_one(root, &src, &mut out) {
            failures.push(format!("{}: {e}", src.display()));
        }
    }
    let mut car_failure = car::import(root, &mut out).err();
    for (rel, kind) in JSON_SOURCES {
        let text = fs::read(root.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
        let data: serde_json::Value = serde_json::from_slice(&text).map_err(|e| format!("{rel}: {e}"))?;
        let source = data["source"].as_str().unwrap_or("res://project.godot").to_string();
        out.json(rel, kind, &source, &text).map_err(|e| e.to_string())?;
    }
    failures.extend(car_failure.take());
    out.finish().map_err(|e| e.to_string())?;
    Ok(failures)
}
