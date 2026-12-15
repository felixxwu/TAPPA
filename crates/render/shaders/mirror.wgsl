struct Quad {
    rect: vec4<f32>,
    canvas: vec4<f32>,
}

@group(0) @binding(0) var<uniform> q: Quad;
@group(0) @binding(1) var src: texture_2d<f32>;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let p = q.rect.xy + corner * q.rect.zw;
    let ndc = vec2<f32>(p.x / q.canvas.x * 2.0 - 1.0, 1.0 - p.y / q.canvas.y * 2.0);
    return VOut(vec4<f32>(ndc, 0.0, 1.0), corner);
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(src));
    let p = clamp(v.uv * size, vec2<f32>(0.0), size - 1.0);
    let c = textureLoad(src, vec2<i32>(p), 0);
    return vec4<f32>(c.rgb, 1.0);
}
