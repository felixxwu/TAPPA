struct Headlights {
    apex: vec4<f32>,
    dir: vec4<f32>,
    right: vec4<f32>,
    color: vec4<f32>,
    extra: vec4<f32>,
    flash_pos: vec4<f32>,
    flash_color: vec4<f32>,
    brake_pos: vec4<f32>,
    brake_half: vec4<f32>,
    brake_color: vec4<f32>,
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

fn exhaust_flash(h: Headlights, world: vec3<f32>) -> vec3<f32> {
    if (h.flash_pos.w <= 0.0) {
        return vec3<f32>(0.0);
    }
    return h.flash_color.rgb * (1.0 - smoothstep(0.0, h.flash_pos.w, distance(world, h.flash_pos.xyz)));
}

fn brake_glow(h: Headlights, world: vec3<f32>) -> vec3<f32> {
    if (h.brake_pos.w <= 0.0) {
        return vec3<f32>(0.0);
    }
    let v = world - h.brake_pos.xyz;
    let half_axis = h.brake_half.xyz;
    let along = clamp(dot(v, half_axis) / max(dot(half_axis, half_axis), 0.0001), -1.0, 1.0);
    return h.brake_color.rgb * (1.0 - smoothstep(0.0, h.brake_pos.w, distance(v, half_axis * along)));
}

fn car_glow(h: Headlights, world: vec3<f32>) -> vec3<f32> {
    return exhaust_flash(h, world) + brake_glow(h, world);
}
