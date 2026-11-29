@group(0) @binding(0) var src: texture_2d<f32>;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
    let p = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    return VOut(vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0), vec2<f32>(p.x, 1.0 - p.y));
}

// Fills the target whatever its size, nearest-neighbour, so a smaller logical frame scales up per axis.
@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(src));
    return textureLoad(src, vec2<i32>(min(v.uv * size, size - 1.0)), 0);
}
