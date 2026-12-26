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
    @size(12) vertex_count: u32,
}

@group(0) @binding(0) var<uniform> camera: Camera;
//#if storage
@group(0) @binding(1) var<storage, read> instances: array<Instance>;
@group(0) @binding(2) var<storage, read> visible: array<u32>;
//#endif
@group(1) @binding(0) var<uniform> batch: Batch;
@group(2) @binding(0) var<uniform> P: array<vec4<f32>, 54>;

fn lamps(world: vec3<f32>) -> vec3<f32> {
    let h = Headlights(P[32], P[33], P[34], P[35], P[36], P[37], P[38], P[39], P[40], P[41]);
    return headlight(h, world) + car_glow(h, world);
}
@group(2) @binding(8) var samp: sampler;

fn fog_amount(world: vec3<f32>) -> f32 {
    return pow(clamp(distance(world, camera.pos_radius.xyz) / P[7].w, 0.0, 1.0), P[8].x) * P[8].y;
}

fn finish(c: vec3<f32>, fog: f32) -> vec4<f32> {
    return vec4<f32>(clamp(mix(c, P[7].xyz, fog), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

fn place(inst: Instance, p: vec3<f32>) -> vec3<f32> {
    let q = vec4<f32>(p, 1.0);
    return vec3<f32>(dot(inst.r0, q), dot(inst.r1, q), dot(inst.r2, q));
}

const CAR_CHECK_M = 40.0;

fn inside_a_car(world: vec3<f32>) -> bool {
    let q = vec4<f32>(world, 1.0);
    for (var i = 42; i < 54; i += 3) {
        let p = abs(vec3<f32>(dot(P[i], q), dot(P[i + 1], q), dot(P[i + 2], q)));
        if (max(p.x, max(p.y, p.z)) < 1.0) {
            return true;
        }
    }
    return false;
}

struct Vertex {
    pos: vec3<f32>,
    u: f32,
    normal: vec3<f32>,
    v: f32,
    color: vec4<f32>,
}

//#if storage
@group(0) @binding(3) var<storage, read> vertices: array<Vertex>;
//#endif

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
    @location(6) @interpolate(flat) snow: f32,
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
    let origin = vec3<f32>(inst.r0.w, inst.r1.w, inst.r2.w);
    let d = distance(origin.xz, camera.pos_radius.xz);
    let near = 1.0 - smoothstep(P[1].x, P[1].y, d);
    let far = inst.custom > 0.5;
    let snow = fract(inst.custom) * 4.0;
    let alpha = select(near, (1.0 - near) * (1.0 - smoothstep(P[1].z, P[1].w, d)), far);
    let local = v.pos * step(0.001, alpha);
    var world = place(inst, local);
    if (d < CAR_CHECK_M && inside_a_car(world)) {
        world = place(inst, vec3<f32>(local.x, 0.0, local.z));
    }
    var out: Out;
    out.clip = camera.view_proj * vec4<f32>(world, 1.0);
    out.local = local;
    out.world = world;
    out.color = v.color;
    out.bush = v.u;
    out.alpha = alpha;
    out.far = select(0.0, 1.0, far);
    out.snow = snow;
    return out;
}

const SKY_AMBIENT = vec3<f32>(0.73, 0.77, 0.86);

const SNOW_FROST = vec3<f32>(0.78, 0.84, 0.86);

fn hash3(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453);
}

fn hash33(p0: vec3<f32>) -> vec3<f32> {
    var p = fract(p0 * vec3<f32>(0.1031, 0.1030, 0.0973));
    p = p + dot(p, p.yxz + 33.33);
    return fract((p.xxy + p.yxx) * p.zyx);
}

fn cells(q: vec3<f32>) -> vec3<f32> {
    let c = floor(q - 0.5);
    var best = 9.0;
    var bn = c;
    var bo = c;
    for (var i = 0; i < 8; i++) {
        let n = c + vec3<f32>(f32(i & 1), f32((i >> 1u) & 1), f32((i >> 2u) & 1));
        let o = n + 0.25 + 0.5 * hash33(n);
        let e = distance(q, o);
        if (e < best) {
            best = e;
            bn = n;
            bo = o;
        }
    }
    return vec3<f32>(best, hash33(bn + 29.7).x, (q.y - bo.y) / max(best, 0.001));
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
    base = mix(base, SNOW_FROST * (0.6 + 0.4 * smoothstep(0.0, P[2].y, in.local.y)), 0.65 * in.snow);
    if (in.bush > 0.0) {
        let q = in.local * in.bush * 3.0;
        let n = hash3(floor(q)) * 0.6 + hash3(floor(q * 2.0 + 17.0)) * 0.4;
        base = base * mix(0.75, 1.15, smoothstep(0.3, 0.7, n));
    } else if (in.bush < 0.0) {
        let c = cells(in.local * -in.bush * 3.0);
        base = base * mix(0.8, 1.15, c.y) * (0.95 + 0.15 * c.z) * mix(1.0, 0.75, smoothstep(0.45, 0.75, c.x));
    }
    return finish(base * (P[6].xyz * SKY_AMBIENT + lamps(in.world)), fog_amount(in.world));
}
