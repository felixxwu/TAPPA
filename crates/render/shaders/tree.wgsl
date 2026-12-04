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
// Numbers laid out by params.rs: P[0] frame and snow, P[1] cover fade, P[3].w clock, P[6] world light, P[7] and P[8] fog.
@group(2) @binding(0) var<uniform> P: array<vec4<f32>, 37>;

fn lamps(world: vec3<f32>) -> vec3<f32> {
    return headlight(Headlights(P[32], P[33], P[34], P[35], P[36]), world);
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

@group(2) @binding(7) var sheets: texture_2d_array<f32>;

// `render_height` in config/game.toml.
const FRAME_HEIGHT: f32 = 720.0;

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) height: f32,
    @location(2) @interpolate(flat) species: u32,
    @location(3) keep: f32,
    @location(6) lamps: vec3<f32>,
    @location(4) fog: f32,
    @location(5) @interpolate(flat) level: f32,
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
    var world = place(inst, v.pos);
    let tree_height = length(vec3<f32>(inst.r0.y, inst.r1.y, inst.r2.y));
    if (P[4].z > 0.0) {
        let phase = origin.x * 0.37 + origin.z * 0.71;
        let t = P[3].w * P[4].w;
        let sway = sin(t + phase) + 0.3 * sin(t * 2.3 + phase * 1.7);
        world = world + P[5].xyz * (sway * v.pos.y * v.pos.y * P[4].z * tree_height);
    }
    let d = distance(origin, camera.pos_radius.xyz);
    var out: Out;
    out.clip = camera.view_proj * vec4<f32>(world, 1.0);
    out.uv = vec2<f32>(v.u, v.v);
    out.height = v.pos.y;
    out.species = u32(inst.custom + 0.5);
    out.keep = select(1.0, clamp((P[2].z - d) / max(P[2].w, 0.001), 0.0, 1.0), P[2].z > 0.0);
    out.fog = fog_amount(world);
    out.lamps = lamps(world);
    // The tree's height in pixels of the 720-tall frame, and so the sheet nearest one texel per pixel.
    let y_scale = length(vec3<f32>(camera.view_proj[0].y, camera.view_proj[1].y, camera.view_proj[2].y));
    let pixels = tree_height * y_scale * FRAME_HEIGHT * 0.5 / max(d, 1.0);
//#if storage
    out.level = clamp(round(log2(f32(textureDimensions(sheets).y) / pixels)), 0.0, f32(textureNumLevels(sheets) - 1u));
//#else
    // WebGL2 cannot ask a texture for its mip count; `SHEET_LEVELS` in batches.rs is it.
    out.level = clamp(round(log2(f32(textureDimensions(sheets).y) / pixels)), 0.0, 5.0);
//#endif
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let tint = P[9u + min(in.species, 22u)];
    let tex = textureSampleLevel(sheets, samp, vec2<f32>(in.uv.x * tint.w, in.uv.y), in.species, in.level);
    if (tex.a < 0.5 || in.keep < bayer4(in.clip)) {
        discard;
    }
    var c = mix(vec3<f32>(P[3].z), tex.rgb, P[3].y);
    c = mix(vec3<f32>(dot(c, vec3<f32>(0.299, 0.587, 0.114))), c, P[3].x);
    let shade = mix(1.0 - P[4].x, 1.0, smoothstep(0.0, P[4].y, in.height));
    return finish((P[6].xyz + in.lamps) * c * tint.rgb * shade, in.fog);
}
