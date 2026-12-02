use naga::valid::{Capabilities, ValidationFlags, Validator};

#[test]
fn every_wgsl_parses_and_validates() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/shaders");
    let mut seen = 0;
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("wgsl") {
            continue;
        }
        let mut src = std::fs::read_to_string(&path).unwrap();
        // Built the way the renderer builds them: the shared headlight code goes in front.
        if src.contains("headlight(") && !path.ends_with("headlight.wgsl") {
            src = std::fs::read_to_string(format!("{dir}/headlight.wgsl")).unwrap() + &src;
        }
        let module = naga::front::wgsl::parse_str(&src)
            .unwrap_or_else(|e| panic!("{}: {}", path.display(), e.emit_to_string(&src)));
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
        names.push(path.file_stem().unwrap().to_string_lossy().into_owned());
        seen += 1;
    }
    assert!(seen > 0);
    for shader in ["sky", "ps1_post_process", "ps1_models_lit", "car_shadow", "effects", "props", "ui"] {
        assert!(names.iter().any(|n| n == shader), "{shader}.wgsl is missing");
    }
}
