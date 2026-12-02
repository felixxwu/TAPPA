struct U {
    view_proj: mat4x4<f32>,
    origin: vec4<f32>,
    x_axis: vec4<f32>,
    z_axis: vec4<f32>,
    // xy footprint in metres, z soft edge in metres, w alpha
    shape: vec4<f32>,
    // ground height at each grid point, row by row
    heights: array<vec4<f32>, 39>,
}

const CELLS = vec2<u32>(8u, 16u); // SHADOW_CELLS in car.rs

@group(0) @binding(0) var<uniform> u: U;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
    var corners = array<vec2<u32>, 6>(
        vec2<u32>(0u, 0u), vec2<u32>(1u, 0u), vec2<u32>(1u, 1u),
        vec2<u32>(0u, 0u), vec2<u32>(1u, 1u), vec2<u32>(0u, 1u),
    );
    let cell = vi / 6u;
    let point = vec2<u32>(cell % CELLS.x, cell / CELLS.x) + corners[vi % 6u];
    let uv = vec2<f32>(point) / vec2<f32>(CELLS);
    let at = u.origin.xyz + u.x_axis.xyz * (uv.x - 0.5) + u.z_axis.xyz * (uv.y - 0.5);
    let i = point.y * (CELLS.x + 1u) + point.x;
    let world = vec3<f32>(at.x, u.heights[i / 4u][i % 4u], at.z);
    return VOut(u.view_proj * vec4<f32>(world, 1.0), uv);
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
