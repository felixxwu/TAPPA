//! Generated config and data files must not carry f32 values written as long f64 decimals (0.699999988079071 for 0.7).

use std::path::Path;

fn noisy_tokens(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !(b[i].is_ascii_digit() || b[i] == b'-') || (i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'.')) {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
            i += 1;
        }
        let tok = &text[start..i];
        let frac = tok.split_once('.').map_or(0, |(_, f)| f.len());
        if frac >= 10 {
            let x: f64 = tok.parse().unwrap();
            let f = x as f32;
            if f as f64 == x && format!("{f}").parse::<f64>().is_ok_and(|s| s as f32 == f) && format!("{f}").len() < tok.len() {
                out.push(tok.to_string());
            }
        }
    }
    out
}

#[test]
fn detector_flags_f32_noise_and_keeps_real_doubles() {
    assert_eq!(noisy_tokens("[0.0, 0.699999988079071, -0.6000000238418579]"), ["0.699999988079071", "-0.6000000238418579"]);
    assert!(noisy_tokens("x = 0.3333333333333333").is_empty());
    assert!(noisy_tokens("[0.7, 12, 1e-5]").is_empty());
}

#[test]
fn shipped_data_has_no_f32_noise() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![root.join("config/game.toml"), root.join("web/game/data/car_setup.json")];
    for dir in ["config/catalogue", "web/game/data/car_setups"] {
        for e in std::fs::read_dir(root.join(dir)).unwrap() {
            files.push(e.unwrap().path());
        }
    }
    for f in files {
        let bad = noisy_tokens(&std::fs::read_to_string(&f).unwrap());
        assert!(bad.is_empty(), "{}: {:?}", f.display(), &bad[..bad.len().min(5)]);
    }
}
