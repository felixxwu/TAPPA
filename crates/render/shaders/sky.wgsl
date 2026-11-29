struct U {
    inv_vp: mat4x4<f32>,
    eye: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
    let p = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u)) * 2.0 - 1.0;
    return VOut(vec4<f32>(p, 1.0, 1.0), p);
}

// Godot's panorama sky: longitude from atan(x, -z), latitude from the angle to straight up.
@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    let far = u.inv_vp * vec4<f32>(v.ndc, 1.0, 1.0);
    let dir = normalize(far.xyz / far.w - u.eye.xyz);
    let uv = vec2<f32>(atan2(dir.x, -dir.z) * 0.15915494 + 0.5, acos(clamp(dir.y, -1.0, 1.0)) * 0.31830988);
    return vec4<f32>(textureSampleLevel(tex, samp, uv, 0.0).rgb, 1.0);
}
