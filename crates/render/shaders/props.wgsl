struct Frame {
    view_proj: mat4x4<f32>,
    eye_fog_end: vec4<f32>,
    fog: vec4<f32>,
    light: vec4<f32>,
    headlights: Headlights,
}

struct Surface {
    mode: vec4<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var<uniform> surface: Surface;
@group(1) @binding(1) var tex: texture_2d<f32>;
@group(1) @binding(2) var samp: sampler;

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) extra: vec3<f32>,
    @location(3) world: vec3<f32>,
    @location(4) normal: vec3<f32>,
}

@vertex
fn vs(
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) extra: vec3<f32>,
    @location(4) r0: vec4<f32>,
    @location(5) r1: vec4<f32>,
    @location(6) r2: vec4<f32>,
) -> Out {
    let q = vec4<f32>(pos, 1.0);
    let w = vec3<f32>(dot(r0, q), dot(r1, q), dot(r2, q));
    var o: Out;
    o.clip = frame.view_proj * vec4<f32>(w, 1.0);
    o.uv = uv;
    o.color = color;
    o.extra = extra;
    o.world = w;
    o.normal = vec3<f32>(dot(r0.xyz, extra), dot(r1.xyz, extra), dot(r2.xyz, extra));
    return o;
}

fn ramp(lo: f32, hi: f32, x: f32) -> f32 {
    return clamp((x - lo) / (hi - lo), 0.0, 1.0);
}

// The same leaf clumps and sky light as leafy bushes in cover.wgsl.
const SKY_AMBIENT = vec3<f32>(0.73, 0.77, 0.86);

fn hash33(p0: vec3<f32>) -> vec3<f32> {
    var p = fract(p0 * vec3<f32>(0.1031, 0.1030, 0.0973));
    p = p + dot(p, p.yxz + 33.33);
    return fract((p.xxy + p.yxx) * p.zyx);
}

fn cells(q: vec3<f32>) -> vec3<f32> {
    let c = floor(q - 0.5);
    var best = 9.0;
    var bn = c;
    var bo = c;
    for (var i = 0; i < 8; i++) {
        let n = c + vec3<f32>(f32(i & 1), f32((i >> 1u) & 1), f32((i >> 2u) & 1));
        let o = n + 0.25 + 0.5 * hash33(n);
        let e = distance(q, o);
        if (e < best) {
            best = e;
            bn = n;
            bo = o;
        }
    }
    return vec3<f32>(best, hash33(bn + 29.7).x, (q.y - bo.y) / max(best, 0.001));
}

@fragment
fn fs(i: Out) -> @location(0) vec4<f32> {
    var albedo = i.color.rgb;
    let kind = surface.mode.x;
    let hedge = kind < 0.5 && i.extra.x > 0.0;
    if kind < 1.5 && !hedge {
        // Fences and hedges use level_prop.gdshader with vertex_color_is_srgb on, so Godot decodes their vertex colour; nothing else does.
        albedo = select(pow((albedo + 0.055) / 1.055, vec3<f32>(2.4)), albedo / 12.92, albedo <= vec3<f32>(0.04045));
    }
    // Sampled outside the branches: browsers reject textureSample behind a per-pixel condition.
    let t = textureSample(tex, samp, i.uv);
    if hedge {
        let c = cells(i.world * i.extra.x * 3.0);
        albedo = albedo * mix(0.8, 1.15, c.y) * (0.95 + 0.15 * c.z) * mix(1.0, 0.75, smoothstep(0.45, 0.75, c.x));
        albedo = albedo * mix(0.6, 1.0, smoothstep(0.0, 0.6, i.extra.y)) * SKY_AMBIENT;
    } else if kind < 0.5 || kind > 3.5 {
        if t.a < 0.5 && surface.mode.y > 0.0 {
            discard;
        }
        albedo = albedo * t.rgb;
    } else if kind > 1.5 && kind < 2.5 {
        let rings = 0.5 + 0.5 * sin(length(i.uv) * 90.0 / max(i.extra.y, 0.05));
        let grain = 0.5 + 0.5 * sin(i.uv.x * 40.0 + i.uv.y * 3.0);
        let k = mix(1.0, 0.82 + 0.18 * rings, i.extra.x) * mix(0.88 + 0.12 * grain, 1.0, i.extra.x);
        let low = 1.0 - ramp(0.0, surface.mode.w, i.extra.z);
        albedo = albedo * k * mix(1.0, surface.mode.z, low);
    }
    var light = frame.light.rgb;
    if kind > 2.5 {
        // The crowd's (and the for-sale cars') ps1_models_lit.gdshader with its uniform defaults (used as they are, like everything else in the gamma-space pipeline).
        let n = normalize(i.normal);
        let ambient = mix(vec3<f32>(0.35), vec3<f32>(0.5), n.y * 0.5 + 0.5);
        light = (ambient + vec3<f32>(0.5) * max(dot(n, normalize(vec3<f32>(0.4, 0.9, 0.35))), 0.0)) * light;
    }
    light = light + headlight(frame.headlights, i.world);
    let fog = pow(clamp(distance(i.world, frame.eye_fog_end.xyz) / frame.eye_fog_end.w, 0.0, 1.0), frame.fog.w);
    let lit = albedo * light;
    return vec4<f32>(clamp(mix(lit, frame.fog.rgb, fog), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

// Added onto what is behind it; the vertex colour is how much light it adds.
@fragment
fn fs_beam(i: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(i.color.rgb, 0.0);
}

const LINE_ALPHA = 0.4;

// The racing line: its own colour, see-through.
@fragment
fn fs_line(i: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(i.color.rgb, LINE_ALPHA);
}
