struct U {
    view_proj: mat4x4<f32>,
    headlights: Headlights,
}

@group(0) @binding(0) var<uniform> u: U;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
}

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) world: vec3<f32>,
}

@vertex
fn vs(v: VIn) -> VOut {
    return VOut(u.view_proj * vec4<f32>(v.pos, 1.0), v.color, v.pos);
}

// Dust colour is already lit, so the headlights add a fixed share on top.
fn lamp(v: VOut) -> vec3<f32> {
    return headlight(u.headlights, v.world) * 0.5;
}

const BAYER = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
const DITHER_START = 0.4;

// Dust blobs stay opaque and dissolve with age (alpha carries the life fraction), so they need no sorting.
@fragment
fn fs_dither(v: VOut) -> @location(0) vec4<f32> {
    let px = vec2<u32>(v.pos.xy) % vec2<u32>(4u);
    let fade = clamp((v.color.a - DITHER_START) / (1.0 - DITHER_START), 0.0, 1.0);
    if ((BAYER[px.y * 4u + px.x] + 0.5) / 16.0 < fade) {
        discard;
    }
    return vec4<f32>(v.color.rgb + lamp(v), 1.0);
}

@fragment
fn fs_blend(v: VOut) -> @location(0) vec4<f32> {
    return vec4<f32>(v.color.rgb + lamp(v) * v.color.a, v.color.a);
}
