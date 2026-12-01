struct U {
    view_proj: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var atlas: texture_2d<f32>;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
}

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
}

@vertex
fn vs(v: VIn) -> VOut {
    return VOut(u.view_proj * vec4<f32>(v.pos, 1.0), v.uv, v.color);
}

// Reads the glyph atlas at the nearest texel and cuts out empty ones, so the pixel font stays crisp and needs no blending or sorting.
@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(atlas));
    let cover = textureLoad(atlas, clamp(vec2<i32>(floor(v.uv)), vec2<i32>(0), dims - 1), 0).r;
    if cover < 0.5 {
        discard;
    }
    return vec4<f32>(v.color.rgb, 1.0);
}
