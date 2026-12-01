struct Frame {
    view_proj: mat4x4<f32>,
    eye_fog_end: vec4<f32>,
    fog: vec4<f32>,
    light: vec4<f32>,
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

@fragment
fn fs(i: Out) -> @location(0) vec4<f32> {
    var albedo = i.color.rgb;
    let kind = surface.mode.x;
    if kind < 1.5 {
        // Fences and hedges use level_prop.gdshader with vertex_color_is_srgb on, so Godot decodes their vertex colour; nothing else does.
        albedo = select(pow((albedo + 0.055) / 1.055, vec3<f32>(2.4)), albedo / 12.92, albedo <= vec3<f32>(0.04045));
    }
    if kind < 0.5 || kind > 3.5 {
        let t = textureSample(tex, samp, i.uv);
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
    let fog = pow(clamp(distance(i.world, frame.eye_fog_end.xyz) / frame.eye_fog_end.w, 0.0, 1.0), frame.fog.w);
    let lit = albedo * light;
    return vec4<f32>(clamp(mix(lit, frame.fog.rgb, fog), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
