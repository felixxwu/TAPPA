// The car's lamps: additive camera-facing flares (car_lamp.gdshader). The light they cast is headlight.wgsl.
struct Flare {
    view_proj: mat4x4<f32>,
    model: mat4x4<f32>,
    eye: vec4<f32>,
    look: vec4<f32>, // core radius, halo, streak, depth bias in metres
}

@group(0) @binding(0) var<uniform> fl: Flare;

struct FlareOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) fade: f32,
}

// pos: car-space centre and quad size; color: light colour and the way the lamp shines along the car's z (-1 head, +1 tail); level.x: brightness 0..1.
@vertex
fn flare_vs(@builtin(vertex_index) vi: u32, @location(0) pos: vec4<f32>, @location(1) color: vec4<f32>, @location(2) level: vec4<f32>) -> FlareOut {
    var corners = array<vec2<f32>, 6>(vec2(-0.5, -0.5), vec2(0.5, -0.5), vec2(0.5, 0.5), vec2(-0.5, -0.5), vec2(0.5, 0.5), vec2(-0.5, 0.5));
    let q = corners[vi];
    var centre = (fl.model * vec4<f32>(pos.xyz, 1.0)).xyz;
    let to_eye = normalize(fl.eye.xyz - centre);
    centre = centre + to_eye * fl.look.w;
    let right = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), to_eye));
    let up = cross(to_eye, right);
    let world = centre + (right * q.x + up * q.y) * pos.w;
    let shine = normalize((fl.model * vec4<f32>(0.0, 0.0, color.w, 0.0)).xyz);
    return FlareOut(fl.view_proj * vec4<f32>(world, 1.0), q + 0.5, vec4<f32>(color.rgb, level.x), smoothstep(0.0, 0.35, dot(shine, to_eye)));
}

@fragment
fn flare_fs(v: FlareOut) -> @location(0) vec4<f32> {
    let p = (v.uv - 0.5) * 2.0;
    let d = length(p);
    let core = 1.0 - smoothstep(fl.look.x * 0.6, fl.look.x, d);
    let glow = fl.look.y * exp(-d * d * 12.0);
    let streak = fl.look.z * exp(-abs(p.y) * 40.0) * max(1.0 - abs(p.x), 0.0);
    let tint = v.color.rgb;
    let light = (mix(tint, vec3<f32>(1.0), 0.6) * core + tint * (glow + streak)) * v.color.w * v.fade;
    return vec4<f32>(clamp(light, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
