//! Pins the colour-space rule: the pipeline is gamma space end to end, so no shader may convert to or from linear.

const SHADERS: &[(&str, &str)] = &[
    ("terrain", include_str!("../shaders/terrain.wgsl")),
    ("prop", include_str!("../shaders/prop.wgsl")),
    ("props", include_str!("../shaders/props.wgsl")),
    ("cover", include_str!("../shaders/cover.wgsl")),
    ("tree", include_str!("../shaders/tree.wgsl")),
    ("ps1_models_lit", include_str!("../shaders/ps1_models_lit.wgsl")),
    ("car_lamps", include_str!("../shaders/car_lamps.wgsl")),
    ("sky", include_str!("../shaders/sky.wgsl")),
];

#[test]
fn no_shader_converts_colour_space() {
    for (name, src) in SHADERS {
        assert!(!src.contains("fn lin(") && !src.contains("fn enc("), "{name} defines an sRGB converter");
        assert!(!src.contains("lin(") && !src.contains("enc("), "{name} calls an sRGB converter");
    }
}

#[test]
fn only_prop_vertex_colour_is_decoded() {
    for (name, src) in SHADERS {
        let decodes = src.contains("12.92");
        assert_eq!(decodes, *name == "props", "{name}: sRGB decode belongs only in props.wgsl (fence/hedge vertex colour)");
    }
}

#[test]
fn sky_longitude_is_atan2_of_x_and_minus_z_with_no_half_turn() {
    let sky = include_str!("../shaders/sky.wgsl");
    assert!(sky.contains("atan2(dir.x, -dir.z)"), "sky u must be atan2(x,-z)/2pi");
    assert!(!sky.contains("+ 0.5"), "the panorama u has no half-turn offset");
}
