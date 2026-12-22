struct Headlights {
    apex: vec4<f32>,
    dir: vec4<f32>,
    right: vec4<f32>,
    color: vec4<f32>,
    extra: vec4<f32>,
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
    return h.color.rgb * (max(one_lamp(h, world, h.apex.xyz - off) * h.extra.y, one_lamp(h, world, h.apex.xyz + off) * h.extra.z) * h.apex.w);
}
