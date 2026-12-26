//! Turns each `ui_color_*` value in `config/game.toml` into a colour constant for `theme.rs`.

fn main() {
    let mut out = String::new();
    for (name, value) in config::Config::defaults().iter() {
        let Some(short) = name.strip_prefix("ui_color_") else { continue };
        let parts: Option<Vec<f32>> = value.as_list().and_then(|l| l.iter().map(|x| x.as_f64().map(|f| f as f32)).collect());
        let color = parts.and_then(|p| <[f32; 4]>::try_from(p).ok()).filter(|c| c.iter().all(|x| (0.0..=1.0).contains(x)));
        let color = color.unwrap_or_else(|| panic!("{name} in config/game.toml must be [red, green, blue, opacity], each 0 to 1"));
        out += &format!("pub const {}: Color = {color:?};\n", short.to_uppercase());
    }
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("colors.rs"), out).unwrap();
    println!("cargo:rerun-if-changed=../../config/game.toml");
}
