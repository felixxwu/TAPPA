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
        Some(other) => Err(format!("unknown importer \"{other}\" in {}", settings::MANIFEST)),
        None => Err(format!("no \"importer\" in {}", settings::MANIFEST)),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listed_file_with_a_misspelt_or_missing_importer_is_a_failure() {
        let root = std::env::temp_dir().join(format!("import_run_test_{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("bare.png"), []).unwrap();
        fs::write(root.join("typo.png"), []).unwrap();
        fs::write(root.join(settings::MANIFEST), r#"{"bare.png": {}, "typo.png": {"importer": "textures"}}"#).unwrap();
        let failures = run(&root, &root.join("out")).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert!(failures.iter().any(|f| f.starts_with("bare.png: no \"importer\"")), "{failures:?}");
        assert!(failures.iter().any(|f| f.starts_with("typo.png: unknown importer \"textures\"")), "{failures:?}");
    }
}
