struct Screen {
    size: vec2<f32>,
    pad: vec2<f32>,
}

@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var atlas: texture_2d<f32>;

struct VIn {
    @builtin(vertex_index) vi: u32,
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec4<f32>,
    @location(2) color: vec4<f32>,
}

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) solid: f32,
}

// One quad per instance, drawn as a 4-vertex strip: the whole UI is a single draw.
@vertex
fn vs(v: VIn) -> VOut {
    let corner = vec2<f32>(f32(v.vi & 1u), f32(v.vi >> 1u));
    let p = v.rect.xy + corner * v.rect.zw;
    let ndc = vec2<f32>(p.x / screen.size.x * 2.0 - 1.0, 1.0 - p.y / screen.size.y * 2.0);
    return VOut(vec4<f32>(ndc, 0.0, 1.0), v.uv.xy + corner * v.uv.zw, v.color, select(0.0, 1.0, v.uv.x < 0.0));
}

// Glyphs read the 18 px atlas's coverage at the nearest texel, so a scaled glyph stays a crisp pixel font.
@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    if v.solid > 0.5 {
        return v.color;
    }
    let dims = vec2<i32>(textureDimensions(atlas));
    let texel = clamp(vec2<i32>(floor(v.uv)), vec2<i32>(0), dims - 1);
    return vec4<f32>(v.color.rgb, v.color.a * textureLoad(atlas, texel, 0).r);
}
