// The car's two headlights (headlight_cone.gdshaderinc). Add the result to a surface's light, never to its finished colour.
struct Headlights {
    apex: vec4<f32>,  // xyz midpoint between the lamps, w strength (0 is off)
    dir: vec4<f32>,   // xyz aim, w range
    right: vec4<f32>, // xyz car right, w distance between the lamps
    color: vec4<f32>, // rgb light added, w cos of the inner angle
    extra: vec4<f32>, // x cos of the outer angle
}

fn one_lamp(h: Headlights, world: vec3<f32>, apex: vec3<f32>) -> f32 {
    let v = world - apex;
    let d = length(v);
    let c = smoothstep(h.extra.x, h.color.w, dot(v / max(d, 0.001), h.dir.xyz));
    return c * (1.0 - smoothstep(0.0, h.dir.w, d));
}

fn headlight(h: Headlights, world: vec3<f32>) -> vec3<f32> {
    if (h.apex.w <= 0.0) {
        return vec3<f32>(0.0);
    }
    let off = h.right.xyz * (h.right.w * 0.5);
    return h.color.rgb * (max(one_lamp(h, world, h.apex.xyz - off), one_lamp(h, world, h.apex.xyz + off)) * h.apex.w);
}
