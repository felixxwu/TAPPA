// The car's lamps: additive camera-facing flares (car_lamp.gdshader) and a depth-reading pass that adds the headlight cone to what is already drawn (headlight_cone.gdshaderinc).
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

struct Cone {
    inv_view_proj: mat4x4<f32>,
    apex: vec4<f32>,  // xyz midpoint between the lamps, w their separation
    dir: vec4<f32>,   // xyz aim, w range
    right: vec4<f32>, // xyz car right, w strength
    color: vec4<f32>, // rgb light the cone adds, w cos of the inner angle
    extra: vec4<f32>, // x cos of the outer angle, y how dark the world's light is (the cone is added on top of it)
}

@group(0) @binding(0) var<uniform> cone: Cone;
@group(0) @binding(1) var depth: texture_depth_2d;

@vertex
fn cone_vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

fn one_cone(world: vec3<f32>, apex: vec3<f32>) -> f32 {
    let v = world - apex;
    let d = length(v);
    let c = smoothstep(cone.extra.x, cone.color.w, dot(v / max(d, 0.001), cone.dir.xyz));
    return c * (1.0 - smoothstep(0.0, cone.dir.w, d));
}

@fragment
fn cone_fs(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(depth));
    let z = textureLoad(depth, vec2<i32>(frag.xy), 0);
    if z >= 1.0 {
        return vec4<f32>(0.0);
    }
    let ndc = vec2<f32>(frag.x / size.x * 2.0 - 1.0, 1.0 - frag.y / size.y * 2.0);
    let h = cone.inv_view_proj * vec4<f32>(ndc, z, 1.0);
    let world = h.xyz / h.w;
    var lit: f32;
    if cone.apex.w <= 0.0 {
        lit = one_cone(world, cone.apex.xyz);
    } else {
        let off = cone.right.xyz * (cone.apex.w * 0.5);
        lit = max(one_cone(world, cone.apex.xyz - off), one_cone(world, cone.apex.xyz + off));
    }
    return vec4<f32>(cone.color.rgb * (lit * cone.right.w / max(cone.extra.y, 0.05)), 0.0);
}
