struct Screen {
    size: vec2<f32>,
    pad: vec2<f32>,
}

@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var image: texture_2d<f32>;
@group(0) @binding(3) var portrait: texture_2d<f32>;
@group(0) @binding(4) var preview: texture_2d<f32>;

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
    @location(2) @interpolate(flat) mode: f32,
}

// One quad per instance, drawn as a 4-vertex strip: the whole UI is a single draw.
@vertex
fn vs(v: VIn) -> VOut {
    let corner = vec2<f32>(f32(v.vi & 1u), f32(v.vi >> 1u));
    let p = v.rect.xy + corner * v.rect.zw;
    let ndc = vec2<f32>(p.x / screen.size.x * 2.0 - 1.0, 1.0 - p.y / screen.size.y * 2.0);
    // mode 0 glyph, 1 solid fill (uv.x == -1), 2 the image (uv.x <= -2, uv.y texels per pixel from texel uv.zw), 3 the portrait (uv.x <= -3) and 4 a car preview cell (uv.x <= -4), whose texels are read at the quad's own pixels (a cell's start x is uv.y).
    let mode = select(select(select(select(0.0, 1.0, v.uv.x < 0.0), 2.0, v.uv.x <= -2.0), 3.0, v.uv.x <= -3.0), 4.0, v.uv.x <= -4.0);
    // A preview cell may be shown larger: uv.z texels per pixel (0 means 1).
    let scale = select(select(1.0, v.uv.y, mode == 2.0), select(1.0, v.uv.z, v.uv.z > 0.0), mode > 3.5);
    // The image starts at texel uv.zw (zero for the minimap); a preview cell at x = uv.y.
    let own = corner * v.rect.zw * scale + select(vec2<f32>(0.0), vec2<f32>(v.uv.y, 0.0), mode > 3.5) + select(vec2<f32>(0.0), v.uv.zw, mode == 2.0);
    return VOut(vec4<f32>(ndc, 0.0, 1.0), select(v.uv.xy + corner * v.uv.zw, own, mode > 1.5), v.color, mode);
}

// Glyphs read the 18 px atlas's coverage at the nearest texel, so a scaled glyph stays a crisp pixel font.
@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    if v.mode > 3.5 {
        let dims = vec2<i32>(textureDimensions(preview));
        return textureLoad(preview, clamp(vec2<i32>(floor(v.uv)), vec2<i32>(0), dims - 1), 0) * v.color;
    }
    if v.mode > 2.5 {
        let dims = vec2<i32>(textureDimensions(portrait));
        return textureLoad(portrait, clamp(vec2<i32>(floor(v.uv)), vec2<i32>(0), dims - 1), 0) * v.color;
    }
    if v.mode > 1.5 {
        let dims = vec2<i32>(textureDimensions(image));
        return textureLoad(image, clamp(vec2<i32>(floor(v.uv)), vec2<i32>(0), dims - 1), 0) * v.color;
    }
    if v.mode > 0.5 {
        return v.color;
    }
    let dims = vec2<i32>(textureDimensions(atlas));
    let texel = clamp(vec2<i32>(floor(v.uv)), vec2<i32>(0), dims - 1);
    return vec4<f32>(v.color.rgb, v.color.a * textureLoad(atlas, texel, 0).r);
}
