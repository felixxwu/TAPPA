struct Instance {
    r0: vec4<f32>,
    r1: vec4<f32>,
    r2: vec4<f32>,
    mesh_id: u32,
    draw_distance: f32,
    lod_range: f32,
    custom: f32,
}

struct Camera {
    planes: array<vec4<f32>, 6>,
    pos_radius: vec4<f32>,
    view_proj: mat4x4<f32>,
    info: vec4<u32>,
}

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var<storage, read> instances: array<Instance>;
@group(0) @binding(2) var<storage, read_write> visible: array<u32>;
// Five u32 per batch, laid out as a draw_indexed_indirect record; [1] is the instance count.
@group(0) @binding(3) var<storage, read_write> args: array<atomic<u32>>;

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= arrayLength(&instances)) {
        return;
    }
    let inst = instances[i];
    if (inst.draw_distance <= 0.0) {
        return;
    }
    let c = vec3<f32>(inst.r0.w, inst.r1.w, inst.r2.w);
    let radius = camera.pos_radius.w + select(0.0, inst.lod_range, (inst.mesh_id >> 24u) == 0u);
    for (var p = 0u; p < 6u; p = p + 1u) {
        let pl = camera.planes[p];
        if (c.x * pl.x + c.y * pl.y + c.z * pl.z + pl.w < -radius) {
            return;
        }
    }
    let d = c - camera.pos_radius.xyz;
    if (d.x * d.x + d.y * d.y + d.z * d.z > inst.draw_distance * inst.draw_distance) {
        return;
    }
    let d2 = d.x * d.x + d.y * d.y + d.z * d.z;
    let extra = inst.mesh_id >> 24u;
    var b = inst.mesh_id & 0xFFFFFFu;
    if (extra > 0u && inst.lod_range > 0.0) {
        let r2 = inst.lod_range * inst.lod_range;
        var k = 0u;
        loop {
            if (k >= extra) {
                break;
            }
            let t = f32(k + 1u);
            if (d2 < t * t * r2) {
                break;
            }
            k = k + 1u;
        }
        b = b + k;
    }
    let slot = atomicAdd(&args[b * 5u + 1u], 1u);
    visible[b * camera.info.x + slot] = i;
}
