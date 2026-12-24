//! Prints the UI palette run through the world's colour grade (`config/game.toml`'s `grade_*`); paste the output into `crates/ui/src/theme.rs`.

const AUTHORED: [(&str, [f32; 4]); 14] = [
    ("BLACK", [0.0, 0.0, 0.0, 1.0]),
    ("PANEL", [0.0, 0.0, 0.0, 0.9]),
    ("PANEL_DIM", [0.0, 0.0, 0.0, 0.7]),
    ("MODAL_DIM", [0.0, 0.0, 0.0, 0.96]),
    ("SURFACE", [0.05, 0.06, 0.05, 1.0]),
    ("SURFACE_HOVER", [0.11, 0.14, 0.11, 1.0]),
    ("INK", [0.92, 0.95, 0.90, 1.0]),
    ("INK_DIM", [0.92, 0.95, 0.90, 0.55]),
    ("GREEN", [0.33, 0.86, 0.36, 1.0]),
    ("GOLD", [0.97, 0.80, 0.13, 1.0]),
    ("RED", [0.89, 0.27, 0.22, 1.0]),
    ("MUTED", [0.58, 0.66, 0.54, 0.9]),
    ("LINE", [0.24, 0.27, 0.22, 1.0]),
    ("SHADOW", [0.0, 0.0, 0.0, 0.95]),
];
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

fn nums(cfg: &config::Config, name: &str) -> Result<Vec<f32>, String> {
    let v = cfg.get(name).ok_or(format!("{name} not in the config"))?;
    match v.as_list() {
        Some(l) => l.iter().map(|x| x.as_f64().map(|f| f as f32).ok_or(format!("{name}: not a number"))).collect(),
        None => v.as_f64().map(|f| vec![f as f32]).ok_or(format!("{name}: not a number")),
    }
}

fn dot(a: [f32; 3]) -> f32 {
    a[0] * LUMA[0] + a[1] * LUMA[1] + a[2] * LUMA[2]
}

pub fn run() -> Result<(), String> {
    let text = config::Config::defaults();
    let (amount, sat, contrast) = (nums(&text, "grade_amount")?[0], nums(&text, "grade_saturation")?[0], nums(&text, "grade_contrast")?[0]);
    let (sh, hi) = (nums(&text, "grade_shadow_tint")?, nums(&text, "grade_highlight_tint")?);
    println!("// Graded with amount={amount:.3} saturation={sat:.3} contrast={contrast:.3}");
    println!("// shadow_tint=({}, {}, {}) highlight_tint=({}, {}, {})", sh[0], sh[1], sh[2], hi[0], hi[1], hi[2]);
    for (name, src) in AUTHORED {
        let rgb = [src[0], src[1], src[2]];
        let luma = dot(rgb);
        let s = luma * luma * (3.0 - 2.0 * luma);
        let mut tint = [0; 3].map(|_| 0.0f32);
        for i in 0..3 {
            tint[i] = sh[i] + (hi[i] - sh[i]) * s;
        }
        let td = dot(tint).max(1e-3);
        let mut out = [0.0f32; 3];
        for i in 0..3 {
            let g = (luma + (rgb[i] - luma) * sat - 0.5) * contrast + 0.5;
            let g = g * tint[i] / td;
            out[i] = (rgb[i] + (g - rgb[i]) * amount).clamp(0.0, 1.0);
        }
        println!(
            "pub const {name}: Color = [{:.4}, {:.4}, {:.4}, {:.4}]; // authored [{:.2}, {:.2}, {:.2}, {:.2}]",
            out[0], out[1], out[2], src[3], src[0], src[1], src[2], src[3]
        );
    }
    Ok(())
}
