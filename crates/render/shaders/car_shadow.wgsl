struct U {
    view_proj: mat4x4<f32>,
    origin: vec4<f32>,
    x_axis: vec4<f32>,
    z_axis: vec4<f32>,
    // xy footprint in metres, z soft edge in metres, w alpha
    shape: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: U;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-0.5, -0.5), vec2<f32>(0.5, -0.5), vec2<f32>(0.5, 0.5),
        vec2<f32>(-0.5, -0.5), vec2<f32>(0.5, 0.5), vec2<f32>(-0.5, 0.5),
    );
    let c = corners[vi];
    let world = u.origin.xyz + u.x_axis.xyz * c.x + u.z_axis.xyz * c.y;
    return VOut(u.view_proj * vec4<f32>(world, 1.0), c + 0.5);
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    let soft = u.shape.z;
    let half_size = u.shape.xy * 0.5;
    let p = (v.uv - 0.5) * (u.shape.xy + 2.0 * soft);
    let q = abs(p) - (half_size - soft);
    let dist = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - soft;
    return vec4<f32>(0.0, 0.0, 0.0, u.shape.w * (1.0 - smoothstep(-soft, soft, dist)));
}
