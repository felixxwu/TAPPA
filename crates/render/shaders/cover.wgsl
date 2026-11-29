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

struct Batch {
    base: u32,
    vertex_count: u32,
}

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var<storage, read> instances: array<Instance>;
@group(0) @binding(2) var<storage, read> visible: array<u32>;
@group(1) @binding(0) var<uniform> batch: Batch;
// Numbers laid out by params.rs: P[0] frame, P[1] cover fade, P[3].w clock, P[6] world light, P[7] and P[8] fog.
@group(2) @binding(0) var<uniform> P: array<vec4<f32>, 32>;
@group(2) @binding(8) var samp: sampler;

fn lin(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

fn enc(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3<f32>(0.0031308));
}

fn fog_amount(world: vec3<f32>) -> f32 {
    return pow(clamp(distance(world, camera.pos_radius.xyz) / P[7].w, 0.0, 1.0), P[8].x);
}

fn finish(c: vec3<f32>, fog: f32) -> vec4<f32> {
    return vec4<f32>(enc(mix(c, lin(P[7].xyz), fog)), 1.0);
}

fn place(inst: Instance, p: vec3<f32>) -> vec3<f32> {
    let q = vec4<f32>(p, 1.0);
    return vec3<f32>(dot(inst.r0, q), dot(inst.r1, q), dot(inst.r2, q));
}

struct Vertex {
    pos: vec3<f32>,
    u: f32,
    normal: vec3<f32>,
    v: f32,
    color: vec4<f32>,
}

@group(0) @binding(3) var<storage, read> vertices: array<Vertex>;

var<private> bayer: array<f32, 16> = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

fn bayer4(p: vec4<f32>) -> f32 {
    let x = u32(p.x) % 4u;
    let y = u32(p.y) % 4u;
    return (bayer[y * 4u + x] + 0.5) / 16.0;
}

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) local: vec3<f32>,
    @location(1) world: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) bush: f32,
    @location(4) alpha: f32,
    @location(5) @interpolate(flat) far: f32,
}

// Screen-door fade: the near and far tufts share one dither, so where one drops a pixel the other draws it.
@vertex
fn vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> Out {
    let inst = instances[visible[batch.base + ii]];
    let v = vertices[vi];
    let origin = vec3<f32>(inst.r0.w, inst.r1.w, inst.r2.w);
    let d = distance(origin.xz, camera.pos_radius.xz);
    let near = 1.0 - smoothstep(P[1].x, P[1].y, d);
    let far = inst.custom > 0.5;
    let alpha = select(near, (1.0 - near) * (1.0 - smoothstep(P[1].z, P[1].w, d)), far);
    let local = v.pos * step(0.001, alpha);
    let world = place(inst, local);
    var out: Out;
    out.clip = camera.view_proj * vec4<f32>(world, 1.0);
    out.local = local;
    out.world = world;
    out.color = v.color;
    out.bush = v.u;
    out.alpha = alpha;
    out.far = inst.custom;
    return out;
}

fn hash3(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453);
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let threshold = bayer4(in.clip);
    if (in.far > 0.5) {
        if (1.0 - in.alpha >= threshold) {
            discard;
        }
    } else if (in.alpha < threshold) {
        discard;
    }
    var base = in.color.rgb * mix(1.0 - P[2].x, 1.0, smoothstep(0.0, P[2].y, in.local.y));
    if (in.bush > 0.0) {
        let q = in.local * in.bush * 3.0;
        let n = hash3(floor(q)) * 0.6 + hash3(floor(q * 2.0 + 17.0)) * 0.4;
        base = base * mix(0.75, 1.15, smoothstep(0.3, 0.7, n));
    }
    return finish(base * P[6].xyz, fog_amount(in.world));
}
