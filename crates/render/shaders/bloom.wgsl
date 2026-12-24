struct Look {
    threshold: f32,
    strength: f32,
    darken: f32,
    pad: f32,
}

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> look: Look;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
    let p = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    return VOut(vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0), vec2<f32>(p.x, 1.0 - p.y));
}

fn four(uv: vec2<f32>, spread: f32) -> vec3<f32> {
    let d = spread / vec2<f32>(textureDimensions(src));
    return 0.25 * (textureSampleLevel(src, samp, uv + d, 0.0).rgb
        + textureSampleLevel(src, samp, uv - d, 0.0).rgb
        + textureSampleLevel(src, samp, uv + vec2<f32>(d.x, -d.y), 0.0).rgb
        + textureSampleLevel(src, samp, uv + vec2<f32>(-d.x, d.y), 0.0).rgb);
}

fn curve(c: vec3<f32>) -> vec3<f32> {
    return c * (1.0 - look.darken * (1.0 - c));
}

@fragment
fn fs_frame(v: VOut) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(src));
    return vec4<f32>(curve(textureLoad(src, vec2<i32>(min(v.uv * size, size - 1.0)), 0).rgb), 1.0);
}

const SOFT_TAPS: i32 = 13;
const SOFT_REACH: f32 = 0.014;
const GOLDEN_ANGLE: f32 = 2.4;

@fragment
fn fs_soft(v: VOut) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(src));
    let reach = vec2<f32>(SOFT_REACH * size.y / size.x, SOFT_REACH);
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < SOFT_TAPS; i++) {
        let a = f32(i) * GOLDEN_ANGLE;
        let r = sqrt(f32(i) / f32(SOFT_TAPS - 1));
        sum += textureSampleLevel(src, samp, v.uv + reach * r * vec2<f32>(cos(a), sin(a)), 0.0).rgb;
    }
    return vec4<f32>(curve(sum / f32(SOFT_TAPS)), 1.0);
}

@fragment
fn fs_copy(v: VOut) -> @location(0) vec4<f32> {
    return vec4<f32>(curve(textureSampleLevel(src, samp, v.uv, 0.0).rgb), 1.0);
}

@fragment
fn fs_bright(v: VOut) -> @location(0) vec4<f32> {
    let c = four(v.uv, 1.0);
    let light = max(c.r, max(c.g, c.b));
    return vec4<f32>(c * smoothstep(look.threshold, 1.0, light), 1.0);
}

@fragment
fn fs_blur(v: VOut) -> @location(0) vec4<f32> {
    return vec4<f32>(four(v.uv, 1.5), 1.0);
}

@fragment
fn fs_glow(v: VOut) -> @location(0) vec4<f32> {
    return vec4<f32>(four(v.uv, 0.75) * look.strength, 1.0);
}
