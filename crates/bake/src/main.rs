//! Offline level bake: `tools/levels/<name>.json` to `<name>.bake.bin`.

mod build;
mod compare;
mod key;
mod ui_palette;

use bake::visibility;

use bake::ground;
use std::path::{Path, PathBuf};

fn project_root(save: &Path) -> PathBuf {
    let abs = save.canonicalize().unwrap_or_else(|_| save.to_path_buf());
    abs.ancestors().find(|p| p.join("assets.json").exists()).map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}


fn tree_alpha(root: &Path, kind: &str) -> Result<visibility::AlphaMask, String> {
    let path = root.join(if kind.contains('/') { format!("tools/{kind}") } else { format!("textures/{kind}") });
    let shown = path.display().to_string();
    let bytes = std::fs::read(&path).map_err(|e| format!("{shown}: {e}"))?;
    if kind.ends_with(".webp") {
        let mut dec = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).map_err(|e| format!("{shown}: {e}"))?;
        let (width, height) = dec.dimensions();
        let mut buf = vec![0; dec.output_buffer_size().ok_or_else(|| format!("{shown}: no output buffer"))?];
        dec.read_image(&mut buf).map_err(|e| format!("{shown}: {e}"))?;
        let alpha = if dec.has_alpha() { buf.chunks(4).map(|p| p[3]).collect() } else { vec![255; (width * height) as usize] };
        return Ok(visibility::AlphaMask { width: width as usize, height: height as usize, alpha });
    }
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut r = dec.read_info().map_err(|e| format!("{shown}: {e}"))?;
    let mut buf = vec![0; r.output_buffer_size().ok_or_else(|| format!("{shown}: no output buffer"))?];
    let info = r.next_frame(&mut buf).map_err(|e| format!("{shown}: {e}"))?;
    let alpha = match info.color_type.samples() {
        4 => buf.chunks(4).map(|p| p[3]).collect(),
        2 => buf.chunks(2).map(|p| p[1]).collect(),
        _ => vec![255; info.width as usize * info.height as usize],
    };
    Ok(visibility::AlphaMask { width: info.width as usize, height: info.height as usize, alpha })
}

fn run(args: &[String]) -> Result<(), String> {
    match args {
        [f, a, b] if f == "--compare" => {
            let same = compare::compare(&std::fs::read(a).map_err(|e| e.to_string())?, &std::fs::read(b).map_err(|e| e.to_string())?)?;
            if same { Ok(()) } else { Err("bakes differ".into()) }
        }
        [f] if f == "--ui-palette" => ui_palette::run(),
        [f, save] if f == "--key" => {
            println!("{}", key::keys(&std::fs::read(save).map_err(|e| format!("{save}: {e}"))?)?.1);
            Ok(())
        }
        [save] => {
            let bytes = std::fs::read(save).map_err(|e| format!("{save}: {e}"))?;
            let (source_key, neutral_key) = key::keys(&bytes)?;
            let d: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let t = std::time::Instant::now();
            let mut bake = build::bake(&d, &project_root(Path::new(save)), &source_key)?;
            let root = project_root(Path::new(save));
            eprintln!("ground+trees {:.1}s", t.elapsed().as_secs_f32());
            let t = std::time::Instant::now();
            let cache = root.join("target/bake-cache").join(Path::new(save).file_stem().unwrap_or_default());
            let rows = visibility::render_cached(&bake, config::Config::defaults().f64("level_tree_draw_m") as f32, &|kind| tree_alpha(&root, kind), &cache)?;
            eprintln!("visibility {:.1}s", t.elapsed().as_secs_f32());
            build::set_visibility(&mut bake, visibility::EVERY as i64, &rows);
            let out = Path::new(save).with_extension("bake.bin");
            std::fs::write(&out, build::to_neutral(&bake, &neutral_key)).map_err(|e| format!("{}: {e}", out.display()))?;
            println!("wrote {} ({neutral_key})", out.display());
            Ok(())
        }
        _ => Err("usage: bake <save.json> | --key <save.json> | --compare A B | --ui-palette".into()),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("bake: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tree_alpha_tests {
    use super::*;

    #[test]
    fn a_missing_tree_texture_is_an_error_not_an_opaque_card() {
        assert!(tree_alpha(Path::new("/nonexistent-bake-root"), "missing.webp").is_err());
        assert!(tree_alpha(Path::new("/nonexistent-bake-root"), "missing.png").is_err());
    }
}
