//! import_compare <godot dir> <import dir>: reports, per asset class, how close the importer's `.tapn` files are to Godot's, and exits 1 if any is outside its tolerance.

const LOSSY_PSNR: f64 = 30.0;
const SVG_PSNR: f64 = 25.0;
const FONT_INK_IOU: f64 = 0.95;

use assets::{font::Font, scene::Scene, texture::Texture};
use import::compare;
use serde_json::Value;
use std::{fs, path::Path};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(reference), Some(ours)) = (args.first(), args.get(1)) else {
        eprintln!("usage: import_compare <godot dir> <import dir>");
        std::process::exit(2)
    };
    let index: Value = serde_json::from_slice(&fs::read(Path::new(reference).join("index.json")).expect("index.json")).expect("index json");
    let mut failed = 0;
    for f in index["files"].as_array().into_iter().flatten() {
        let rel = f["path"].as_str().unwrap_or("");
        let read = |d: &str| fs::read(Path::new(d).join(rel)).map_err(|e| e.to_string());
        let line = match (f["kind"].as_str().unwrap_or(""), read(reference), read(ours)) {
            (_, _, Err(e)) => format!("MISSING {e}"),
            ("texture", Ok(a), Ok(b)) => match (Texture::load(&a), Texture::load(&b)) {
                (Ok(a), Ok(b)) => {
                    let d = compare::texture(&a, &b);
                    let levels = if std::env::var("LEVELS").is_ok() && !d.exact && a.pixels.len() == b.pixels.len() {
                        let ch = a.pixels.len() / ((0..=a.mipmaps).map(|m| ((a.width >> m).max(1) * (a.height >> m).max(1)) as usize).sum::<usize>());
                        format!(" levels {:?}", compare::per_level(a.width, a.height, a.mipmaps, ch, &a.pixels, &b.pixels).iter().map(|v| (v * 10.0).round() / 10.0).collect::<Vec<_>>())
                    } else { String::new() };
                    let floor = if rel.ends_with(".svg.tapn") { SVG_PSNR } else { LOSSY_PSNR };
                    if d.exact { "exact".into() } else if d.psnr >= floor { format!("psnr {:.2} {}{levels}", d.psnr, d.note) } else { format!("FAIL psnr {:.2} under {floor} {}{levels}", d.psnr, d.note) }
                }
                (a, b) => format!("unreadable {:?} {:?}", a.err(), b.err()),
            },
            ("scene", Ok(a), Ok(b)) => match (Scene::load(&a), Scene::load(&b)) {
                (Ok(a), Ok(b)) => {
                    let d = compare::scene(&a, &b);
                    format!("{}exact {}/{} errors {:?} notes {:?} {}", if d.problems.is_empty() { "" } else { "FAIL " }, d.exact_sections, d.sections, d.max_error, d.notes, d.problems.join("; "))
                }
                (a, b) => format!("unreadable {:?} {:?}", a.err(), b.err()),
            },
            ("font", Ok(a), Ok(b)) => match (Font::load(&a), Font::load(&b)) {
                (Ok(a), Ok(b)) => {
                    let d = compare::font(&a, &b);
                    let bad = !d.problems.is_empty() || d.metric_error > 1.0 || d.ink_iou < FONT_INK_IOU;
                    format!("{}advance error {} ink iou {:.3} {}", if bad { "FAIL " } else { "" }, d.metric_error, d.ink_iou, d.problems.join("; "))
                }
                (a, b) => format!("unreadable {:?} {:?}", a.err(), b.err()),
            },
            (_, Ok(a), Ok(b)) => if a == b { "exact".into() } else { "FAIL differs".into() },
            (_, Err(e), _) => format!("reference missing {e}"),
        };
        if line.starts_with("FAIL") || line.starts_with("MISSING") || line.starts_with("unreadable") || line.starts_with("reference missing") {
            failed += 1;
        }
        println!("{rel}\t{line}");
    }
    if failed > 0 {
        eprintln!("import_compare: {failed} files outside tolerance");
        std::process::exit(1);
    }
}
