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

struct Vertex {
    pos: vec3<f32>,
    u: f32,
    normal: vec3<f32>,
    v: f32,
    color: vec4<f32>,
}

struct Batch {
    base: u32,
    @size(12) vertex_count: u32,
}

@group(0) @binding(0) var<uniform> camera: Camera;
//#if storage
@group(0) @binding(1) var<storage, read> instances: array<Instance>;
@group(0) @binding(2) var<storage, read> visible: array<u32>;
//#endif
//#if storage
@group(0) @binding(3) var<storage, read> vertices: array<Vertex>;
//#endif
@group(1) @binding(0) var<uniform> batch: Batch;

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) shade: f32,
}

//#if storage
@vertex
fn vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> Out {
    let inst = instances[visible[batch.base + ii]];
    let v = vertices[vi];
//#else
@vertex
fn vs(vin: VertexIn, iin: InstanceIn) -> Out {
    let inst = instance_of(iin);
    let v = Vertex(vin.a.xyz, vin.a.w, vin.b.xyz, vin.b.w, vin.color);
//#endif
    let p = vec4<f32>(v.pos, 1.0);
    let world = vec3<f32>(dot(inst.r0, p), dot(inst.r1, p), dot(inst.r2, p));
    let n = normalize(vec3<f32>(dot(inst.r0.xyz, v.normal), dot(inst.r1.xyz, v.normal), dot(inst.r2.xyz, v.normal)));
    var out: Out;
    out.clip = camera.view_proj * vec4<f32>(world, 1.0);
    out.shade = 0.5 + 0.5 * n.y;
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(in.shade, in.shade, in.shade, 1.0);
}
