// The car's body and wheel pieces: ps1_models_lit.gdshader and ps1_wheel_tire.gdshader in one, told apart by `part.flags.x`.
struct Frame {
    view_proj: mat4x4<f32>,
    model: mat4x4<f32>,
    light_dir: vec4<f32>, // xyz towards the sun, w light_amount
    sun: vec4<f32>,
    sky: vec4<f32>,
    ground: vec4<f32>,
    world_light: vec4<f32>,
    headlights: Headlights,
}

struct Part {
    color: vec4<f32>,
    flags: vec4<f32>, // x 1 for a wheel, y opacity
    local: mat4x4<f32>, // the wheel's hub, steering and spin; identity for the body
}

@group(0) @binding(0) var<uniform> f: Frame;
@group(1) @binding(0) var<uniform> part: Part;
@group(1) @binding(1) var tex: texture_2d<f32>;
@group(1) @binding(2) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) light: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) local_ny: f32,
}

// a: position and u, b: normal and v, c: vertex colour and (wheels only) the normal's y before the part was posed.
@vertex
fn vs(@location(0) a: vec4<f32>, @location(1) b: vec4<f32>, @location(2) c: vec4<f32>) -> VOut {
    let world = f.model * part.local * vec4<f32>(a.xyz, 1.0);
    let wn = normalize((f.model * part.local * vec4<f32>(b.xyz, 0.0)).xyz);
    let ambient = mix(f.ground.rgb, f.sky.rgb, wn.y * 0.5 + 0.5);
    let ndl = max(dot(wn, normalize(f.light_dir.xyz)), 0.0);
    let lit = ambient + f.sun.rgb * ndl;
    // Panels facing away from the lamps stay dark.
    let facing = smoothstep(-0.15, 0.4, dot(wn, normalize(f.headlights.apex.xyz - world.xyz)));
    let light = mix(vec3<f32>(1.0), lit, f.light_dir.w) * f.world_light.rgb + headlight(f.headlights, world.xyz) * facing;
    return VOut(f.view_proj * world, vec2<f32>(a.w, b.w), light, c.rgb, c.w);
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    var rgb: vec3<f32>;
    if part.flags.x > 0.5 {
        let cap = smoothstep(0.7, 0.9, abs(v.local_ny));
        let cap_uv = vec2<f32>((v.uv.x - 0.5) * 2.0, v.uv.y * 2.0);
        let textured = textureSample(tex, samp, cap_uv).rgb;
        rgb = mix(part.color.rgb, textured, cap);
    } else {
        rgb = textureSample(tex, samp, v.uv).rgb * part.color.rgb;
    }
    return vec4<f32>(clamp(rgb * v.color * v.light, vec3<f32>(0.0), vec3<f32>(1.0)), part.flags.y);
}
