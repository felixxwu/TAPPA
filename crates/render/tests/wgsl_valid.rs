use naga::valid::{Capabilities, ValidationFlags, Validator};
use render::gl::level_source;

// Both variants of every shader must validate, and every GL one (all but the compute-based cull and probe) must also translate to WebGL2's GLSL ES 3.00.
#[test]
fn every_wgsl_parses_and_validates() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/shaders");
    let mut seen = 0;
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("wgsl") || path.ends_with("gl_in.wgsl") {
            continue;
        }
        let raw = std::fs::read_to_string(&path).unwrap();
        // The renderer's own assembly of level shaders puts the shared code in front; the rest are built as they are.
        let level = ["mesh", "terrain", "cover", "tree", "prop"].contains(&path.file_stem().unwrap().to_str().unwrap());
        for gl in [false, true] {
            let mut src = if level { level_source(&raw, gl) } else { raw.clone() };
            if !level && src.contains("headlight(") && !path.ends_with("headlight.wgsl") {
                src = std::fs::read_to_string(format!("{dir}/headlight.wgsl")).unwrap() + &src;
            }
            let module = naga::front::wgsl::parse_str(&src)
                .unwrap_or_else(|e| panic!("{} (gl {gl}): {}", path.display(), e.emit_to_string(&src)));
            let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
                .validate(&module)
                .unwrap_or_else(|e| panic!("{} (gl {gl}): {e:?}", path.display()));
            if gl && !path.ends_with("cull.wgsl") && !path.ends_with("probe.wgsl") {
                for ep in &module.entry_points {
                    let mut out = String::new();
                    let options = naga::back::glsl::Options { version: naga::back::glsl::Version::Embedded { version: 300, is_webgl: true }, ..Default::default() };
                    let pipeline = naga::back::glsl::PipelineOptions { shader_stage: ep.stage, entry_point: ep.name.clone(), multiview: None };
                    naga::back::glsl::Writer::new(&mut out, &module, &info, &options, &pipeline, Default::default())
                        .and_then(|mut w| w.write())
                        .unwrap_or_else(|e| panic!("{} {}: {e:?}", path.display(), ep.name));
                }
            }
        }
        names.push(path.file_stem().unwrap().to_string_lossy().into_owned());
        seen += 1;
    }
    assert!(seen > 0);
    for shader in ["sky", "ps1_post_process", "ps1_models_lit", "car_shadow", "effects", "props", "ui"] {
        assert!(names.iter().any(|n| n == shader), "{shader}.wgsl is missing");
    }
}
