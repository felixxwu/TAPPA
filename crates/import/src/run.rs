//! Imports every source file `assets.json` lists, plus the car, and writes the whole neutral tree.

use crate::{car, font, out::Out, scene, settings::{self, Settings}, texture};
use std::{fs, path::Path};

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

pub fn run(root: &Path, out_dir: &Path) -> Result<Vec<String>, String> {
    let mut out = Out::new(out_dir);
    let mut failures = Vec::new();
    for (rel, opts) in settings::manifest(root)? {
        if let Err(e) = import_one(root, &rel, &opts, &mut out) {
            failures.push(format!("{rel}: {e}"));
        }
    }
    failures.extend(car::import(root, &mut out).err());
    out.finish().map_err(|e| e.to_string())?;
    Ok(failures)
}
