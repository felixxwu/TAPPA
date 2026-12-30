const BLUR_TAPS = 16.0;
const LONGEST_BLUR = 0.06;
const EDGE_NUDGE = 0.01;

struct Screen {
    size: vec2<f32>,
    pad: vec2<f32>,
}

@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var image: texture_2d<f32>;
@group(0) @binding(3) var preview: texture_2d<f32>;
@group(0) @binding(4) var photos: texture_2d<f32>;

struct VIn {
    @builtin(vertex_index) vi: u32,
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) blur: vec2<f32>,
    @location(4) window: vec4<f32>,
}

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) mode: f32,
    @location(3) @interpolate(flat) pattern: vec3<f32>,
    @location(4) at: vec2<f32>,
    @location(5) @interpolate(flat) rect: vec4<f32>,
    @location(6) @interpolate(flat) blur: vec2<f32>,
    @location(7) @interpolate(flat) uv_per_px: vec2<f32>,
}

@vertex
fn vs(v: VIn) -> VOut {
    var corner = vec2<f32>(f32(v.vi & 1u), f32(v.vi >> 1u));
    var p = v.rect.xy + corner * v.rect.zw;
    let moved = length(v.blur);
    let blur = select(vec2<f32>(0.0), v.blur * min(1.0, LONGEST_BLUR * screen.size.y / max(moved, 1.0)), moved >= 1.0);
    if any(v.blur != vec2<f32>(0.0)) {
        p = clamp(p + (corner - 0.5) * abs(blur), v.window.xy, v.window.zw);
        corner = (p - v.rect.xy) / v.rect.zw;
    }
    let ndc = vec2<f32>(p.x / screen.size.x * 2.0 - 1.0, 1.0 - p.y / screen.size.y * 2.0);
    let mode = max(0.0, -v.uv.x);
    if mode > 4.5 {
        let fade = select(1.0, mix(v.uv.z, v.uv.w, corner.x), mode < 5.5);
        return VOut(vec4<f32>(ndc, 0.0, 1.0), p, vec4<f32>(v.color.rgb, v.color.a * fade), mode, v.uv.yzw, p, v.rect, blur, vec2<f32>(1.0));
    }
    let scale = select(select(1.0, v.uv.y, mode == 2.0), select(1.0, v.uv.z, v.uv.z > 0.0), mode > 2.5);
    let own = corner * v.rect.zw * scale + select(vec2<f32>(0.0), vec2<f32>(v.uv.y, select(0.0, v.uv.w, mode < 4.5)), mode > 2.5) + select(vec2<f32>(0.0), v.uv.zw, mode == 2.0);
    let uv_per_px = select(v.uv.zw / v.rect.zw, vec2<f32>(scale), mode > 1.5);
    return VOut(vec4<f32>(ndc, 0.0, 1.0), select(v.uv.xy + corner * v.uv.zw, own, mode > 1.5), v.color, mode, vec3<f32>(0.0), p, v.rect, blur, uv_per_px);
}

fn ink(v: VOut, uv: vec2<f32>) -> vec4<f32> {
    if v.mode > 4.5 {
        let p = floor(uv);
        let cell = floor(p / v.pattern.x);
        let checker = (cell.x + cell.y) % 2.0 < 0.5;
        let x = p.x - v.pattern.z;
        let along = select(x, x + p.y, v.mode > 6.5);
        let on = select(along % v.pattern.x < v.pattern.y, checker, v.mode < 5.5);
        return vec4<f32>(v.color.rgb, select(0.0, v.color.a, on));
    }
    if v.mode > 3.5 {
        let dims = vec2<i32>(textureDimensions(preview));
        return textureLoad(preview, clamp(vec2<i32>(floor(uv)), vec2<i32>(0), dims - 1), 0) * v.color;
    }
    if v.mode > 2.5 {
        let dims = vec2<i32>(textureDimensions(photos));
        return vec4<f32>(textureLoad(photos, clamp(vec2<i32>(floor(uv)), vec2<i32>(0), dims - 1), 0).rgb, 1.0) * v.color;
    }
    if v.mode > 1.5 {
        let dims = vec2<i32>(textureDimensions(image));
        return textureLoad(image, clamp(vec2<i32>(floor(uv)), vec2<i32>(0), dims - 1), 0) * v.color;
    }
    if v.mode > 0.5 {
        return v.color;
    }
    let dims = vec2<i32>(textureDimensions(atlas));
    let texel = clamp(vec2<i32>(floor(uv)), vec2<i32>(0), dims - 1);
    return vec4<f32>(v.color.rgb, v.color.a * textureLoad(atlas, texel, 0).r);
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    let taps = clamp(ceil(length(v.blur)), 1.0, BLUR_TAPS);
    if taps < 2.0 {
        return ink(v, v.uv);
    }
    var sum = vec4<f32>(0.0);
    for (var i = 0.0; i < taps; i += 1.0) {
        let off = v.blur * ((i + 0.5) / taps - 0.5);
        let spot = v.at + off - v.rect.xy + EDGE_NUDGE;
        if all(spot >= vec2<f32>(0.0)) && all(spot < v.rect.zw) {
            let c = ink(v, v.uv + off * v.uv_per_px);
            let a = clamp(c.a, 0.0, 1.0);
            sum += vec4<f32>(c.rgb * a, a);
        }
    }
    return vec4<f32>(sum.rgb / max(sum.a, 0.0001), sum.a / taps);
}
