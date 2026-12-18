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

//#if storage
@group(0) @binding(3) var<storage, read> terrain: array<vec4<f32>>;
//#else
@group(0) @binding(3) var terrain_t: texture_2d<f32>;

fn terrain_at(i: u32) -> vec4<f32> {
    return textureLoad(terrain_t, vec2<i32>(i32(i & 2047u), i32(i >> 11u)), 0);
}
//#endif
@group(2) @binding(1) var grass_t: texture_2d<f32>;
@group(2) @binding(2) var gravel_t: texture_2d<f32>;
@group(2) @binding(3) var tarmac_t: texture_2d<f32>;
@group(2) @binding(4) var snow_t: texture_2d<f32>;
@group(2) @binding(5) var frame_t: texture_2d<f32>;
@group(2) @binding(9) var ao_t: texture_2d<f32>;

const UV_PER_M = 0.125;
const GRASS_SATURATION = 0.65;
const GRAVEL_TILE_M = 6.4;
const TARMAC_TILE_M = 3.2;
const ROCK_START_DEG = 30.0;
const ROCK_FULL_DEG = 45.0;
const ICE_EDGE_WIDTH = 0.05;
const ICE_DEEP = vec3<f32>(0.5, 0.7, 0.88);
const ICE_PALE = vec3<f32>(0.7, 0.85, 0.97);
const ICE_TINT = 0.7;
const FRAME_RANGE = 16.0;
const ALONG_PERIOD = 64.0;

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) snow: f32,
    @location(3) skirt: f32,
    @location(4) fog: f32,
}

//#if storage
@vertex
fn vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> Out {
    let inst = instances[visible[batch.base + ii]];
    let at = (u32(inst.custom + 0.5) * batch.vertex_count + vi) * 3u;
    let a = terrain[at];
    let c = terrain[at + 1u];
    let d = terrain[at + 2u];
//#else
@vertex
fn vs(@builtin(vertex_index) vi: u32, iin: InstanceIn) -> Out {
    let inst = instance_of(iin);
    let at = (u32(inst.custom + 0.5) * batch.vertex_count + vi) * 3u;
    let a = terrain_at(at);
    let c = terrain_at(at + 1u);
    let d = terrain_at(at + 2u);
//#endif
    let world = place(inst, vec3<f32>(a.x, a.y + P[0].z * d.x, a.z));
    var out: Out;
    out.clip = camera.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    out.color = c;
    out.snow = a.w;
    out.skirt = d.y;
    out.fog = fog_amount(world);
    return out;
}

var<private> gdx: vec2<f32>;
var<private> gdy: vec2<f32>;

fn ice_hash(ix: i32, iz: i32) -> f32 {
    var h = (bitcast<u32>(ix) * 0x9E3779B1u) ^ (bitcast<u32>(iz) * 0x85EBCA77u);
    h = h ^ (h >> 15u);
    h = h * 0x2C1B3C6Du;
    h = h ^ (h >> 12u);
    h = h * 0x297A2D39u;
    h = h ^ (h >> 15u);
    return f32(h >> 8u) / 16777216.0;
}

fn ice_fade(t: f32) -> f32 {
    return t * t * (3.0 - 2.0 * t);
}

fn ice_at(xz: vec2<f32>) -> f32 {
    let cutoff = P[5].w;
    if (cutoff >= 1.0) {
        return 0.0;
    }
    let p = xz * P[8].w;
    let c = floor(p);
    let ix = i32(c.x);
    let iz = i32(c.y);
    let t = vec2<f32>(ice_fade(p.x - c.x), ice_fade(p.y - c.y));
    let top = mix(ice_hash(ix, iz), ice_hash(ix + 1, iz), t.x);
    let bottom = mix(ice_hash(ix, iz + 1), ice_hash(ix + 1, iz + 1), t.x);
    return ice_fade(clamp((mix(top, bottom, t.y) - cutoff) / ICE_EDGE_WIDTH, 0.0, 1.0));
}

fn ice_vnoise(p: vec2<f32>) -> f32 {
    let c = floor(p);
    let ix = i32(c.x);
    let iz = i32(c.y);
    let t = vec2<f32>(ice_fade(p.x - c.x), ice_fade(p.y - c.y));
    let top = mix(ice_hash(ix, iz), ice_hash(ix + 1, iz), t.x);
    let bottom = mix(ice_hash(ix, iz + 1), ice_hash(ix + 1, iz + 1), t.x);
    return mix(top, bottom, t.y);
}

fn ice_colour(xz: vec2<f32>) -> vec3<f32> {
    let tone = ice_vnoise(xz * 0.35) * 0.6 + ice_vnoise(xz * 1.7 + vec2<f32>(31.0, 17.0)) * 0.4;
    let crack = smoothstep(0.9, 1.0, 1.0 - abs(2.0 * ice_vnoise(xz * 0.8 + vec2<f32>(7.0, 53.0)) - 1.0));
    return mix(mix(ICE_DEEP, ICE_PALE, tone), vec3<f32>(1.0), crack * 0.3);
}

fn gh(p0: vec2<f32>) -> f32 {
    var p = fract(p0 * vec2<f32>(123.34, 456.21));
    p = p + dot(p, p + 45.32);
    return fract(p.x * p.y);
}

fn gn(p: vec2<f32>) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(gh(i), gh(i + vec2<f32>(1.0, 0.0)), f.x), mix(gh(i + vec2<f32>(0.0, 1.0)), gh(i + vec2<f32>(1.0, 1.0)), f.x), f.y);
}

fn fmod(x: f32, y: f32) -> f32 {
    return x - y * floor(x / y);
}

fn gnp(p: vec2<f32>, per: f32) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    let x0 = fmod(i.x, per);
    let x1 = fmod(i.x + 1.0, per);
    return mix(mix(gh(vec2<f32>(x0, i.y)), gh(vec2<f32>(x1, i.y)), f.x), mix(gh(vec2<f32>(x0, i.y + 1.0)), gh(vec2<f32>(x1, i.y + 1.0)), f.x), f.y);
}

fn gravel_edge(w: vec2<f32>, half_w: f32) -> f32 {
    return half_w - 0.45 * gn(w * 0.9);
}

fn tarmac_edge(w: vec2<f32>, half_w: f32) -> f32 {
    return half_w - 0.1 - 0.15 * gn(w * 2.3);
}

fn snow_at(w: vec2<f32>) -> vec3<f32> {
    return textureSampleGrad(snow_t, samp, w * UV_PER_M, gdx * UV_PER_M, gdy * UV_PER_M).rgb;
}

fn gravel(w: vec2<f32>, lat: f32, half_w: f32, along: f32, junc: f32, snow: f32) -> vec3<f32> {
    let a = abs(lat + (gnp(vec2<f32>(along * 0.0625, 3.0), 4.0) - 0.5) * 0.35);
    let rd = (a - min(0.8, half_w * 0.42)) / 0.3;
    let rut = mix(exp(-rd * rd), 0.12, junc);
    let crown = (1.0 - smoothstep(0.1, 0.4, a)) * (1.0 - junc);
    let verge = smoothstep(half_w - 1.0, half_w - 0.15, a) * (1.0 - junc);
    let loose = clamp(1.0 - rut * 0.9 + verge * 0.4, 0.0, 1.0);
    let t = textureSampleGrad(gravel_t, samp, w / GRAVEL_TILE_M, gdx / GRAVEL_TILE_M, gdy / GRAVEL_TILE_M);
    let tc = t.rgb;
    let n = gn(w * 0.07);
    var col = vec3<f32>(0.53, 0.5, 0.45) * (0.88 + 0.24 * n);
    col = mix(col, tc, smoothstep(t.a - 0.05, t.a + 0.05, 0.15 + loose * 0.75));
    col = col * mix(1.0, 0.86 + 0.16 * gnp(vec2<f32>(along * 0.5, lat * 16.0), 32.0), rut * (1.0 - junc));
    col = col * (1.0 - 0.3 * rut * (1.0 - junc) * smoothstep(0.6, 0.8, n));
    let moss = smoothstep(0.5, 0.78, gn(w * 1.3) * (crown * 0.85 + verge * 1.15) + tc.r * 0.15);
    let moss_col = mix(vec3<f32>(0.3, 0.38, 0.2) * (0.8 + 0.4 * tc.g), snow_at(w), snow);
    return mix(col, moss_col, moss * 0.85);
}

fn tarmac(w: vec2<f32>, lat: f32, half_w: f32, along: f32, junc: f32, snow: f32) -> vec3<f32> {
    let a = abs(lat);
    let lane = abs(a - select(0.0, half_w * 0.5, half_w > 2.4));
    let ld = (lane - 0.8) / 0.32;
    let track = exp(-ld * ld) * (1.0 - junc);
    let od = lane / 0.35;
    let oil = exp(-od * od) * (1.0 - junc) * gnp(vec2<f32>(along * 0.25, a), 16.0);
    let verge = smoothstep(half_w - 0.7, half_w - 0.1, a) * (1.0 - 0.6 * junc);
    let t = textureSampleGrad(tarmac_t, samp, w / TARMAC_TILE_M, gdx / TARMAC_TILE_M, gdy / TARMAC_TILE_M);
    let tc = t.rgb;
    let n = gn(w * 0.09);
    let wear = 0.25 + 0.55 * track + 0.2 * n + 0.25 * junc;
    let binder = vec3<f32>(0.16, 0.16, 0.17) * (0.9 + 0.2 * gn(w * 0.6));
    var col = mix(binder, tc, smoothstep(t.a - 0.08, t.a + 0.08, wear));
    col = col * (1.0 - 0.25 * oil);
    let cell = vec2<f32>(floor(along / 8.0), floor(lat / 1.6 + 8.0));
    let patch_id = gh(vec2<f32>(fmod(cell.x, 8.0), cell.y));
    let inside = abs(vec2<f32>(fract(along / 8.0), fract(lat / 1.6)) - 0.5);
    let patched = step(0.96, patch_id) * step(inside.x, 0.2 + 0.25 * fract(patch_id * 7.0)) * step(inside.y, 0.4) * (1.0 - junc);
    col = mix(col, mix(binder * 0.8, tc, 0.12 * step(t.a, 0.6)), patched * 0.85);
    col = mix(col, vec3<f32>(0.42, 0.39, 0.33) * (0.8 + 0.4 * tc.r), verge * smoothstep(0.35, 0.75, gn(w * 1.7)));
    let moss = smoothstep(0.55, 0.8, gn(w * 1.3) * verge * 1.2 + tc.g * 0.1);
    let moss_col = mix(vec3<f32>(0.3, 0.38, 0.2) * (0.8 + 0.4 * tc.g), snow_at(w), snow);
    return mix(col, moss_col, moss * 0.8);
}

fn rock(world: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    var p = select(world.xy, world.zy, abs(n.x) > abs(n.z));
    p = p + vec2<f32>(gn(p * 0.21), gn(p * 0.21 + 5.3)) * 3.0;
    let big = gn(p * vec2<f32>(0.37, 0.83)) * 0.6 + gn(p * 0.13 + 9.1) * 0.4;
    let r = mat2x2<f32>(vec2<f32>(0.8, 0.6), vec2<f32>(-0.6, 0.8));
    let grain = gn(p * 4.7) * 0.4 + gn(r * p * 9.3) * 0.35 + gn(r * r * p * 19.1) * 0.25;
    var col = mix(vec3<f32>(0.42, 0.41, 0.39), vec3<f32>(0.6, 0.58, 0.55), big);
    col = col * (0.78 + 0.4 * grain);
    let lichen = smoothstep(0.62, 0.8, gn(p * 0.8 + 17.0)) * 0.6;
    return mix(col, vec3<f32>(0.36, 0.42, 0.26), lichen);
}

fn grass_at(uv: vec2<f32>) -> vec3<f32> {
    let c = textureSampleLevel(grass_t, samp, uv, 0.0).rgb;
    return mix(vec3<f32>(dot(c, vec3<f32>(0.299, 0.587, 0.114))), c, GRASS_SATURATION);
}

fn ao_at(u: vec2<f32>, hi: vec2<i32>) -> f32 {
    let f = fract(u);
    let c = vec2<i32>(floor(u));
    let a = textureLoad(ao_t, clamp(c, vec2<i32>(0), hi), 0).r;
    let b = textureLoad(ao_t, clamp(c + vec2<i32>(1, 0), vec2<i32>(0), hi), 0).r;
    let d = textureLoad(ao_t, clamp(c + vec2<i32>(0, 1), vec2<i32>(0), hi), 0).r;
    let e = textureLoad(ao_t, clamp(c + vec2<i32>(1, 1), vec2<i32>(0), hi), 0).r;
    return mix(mix(a, b, f.x), mix(d, e, f.x), f.y);
}

fn tree_ao(world: vec2<f32>, u: vec2<f32>, frame_n: i32, cell_m: f32) -> f32 {
    let tc = vec2<i32>(floor(u + 0.5));
    var ao = 1.0;
    for (var k = 0; k < 9; k = k + 1) {
        let c = tc + vec2<i32>(k % 3 - 1, k / 3 - 1);
        if (c.x < 0 || c.y < 0 || c.x >= frame_n || c.y >= frame_n) {
            continue;
        }
        let t = textureLoad(ao_t, c, 0);
        if (t.b > 0.0) {
            let b = i32(t.g * 255.0 + 0.5);
            let q = vec2<f32>(f32(b >> 4u), f32(b & 15));
            let pos = (vec2<f32>(c) + (q + 0.5) / 16.0 - 0.5) * cell_m - P[0].x * 0.5;
            let fall = max(1.0 - length(world - pos) / (t.b * cell_m), 0.0);
            ao = min(ao, 1.0 - P[8].z * fall * fall);
        }
    }
    return ao;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    let world = in.world;
    gdx = dpdx(world.xz);
    gdy = dpdy(world.xz);
    let face_n = normalize(cross(dpdy(world), dpdx(world)));
    let frame_n = i32(P[0].y);
    let cell_m = P[0].x / (P[0].y - 1.0);
    let u = (world.xz + P[0].x * 0.5) / cell_m;
    let i0 = vec2<i32>(floor(u));
    let f = fract(u);
    let hi = vec2<i32>(frame_n - 1);
    var signed_across = 0.0;
    var dist = 0.0;
    var half_w = 0.0;
    var junc = 0.0;
    var tarmac_w = 0.0;
    var along = 0.0;
    var ref_along = 0.0;
    var nearest_across = 0.0;
    var lo_a = 1e9;
    var hi_a = -1e9;
    for (var k = 0; k < 4; k = k + 1) {
        let o = vec2<i32>(k & 1, k >> 1u);
        let t = textureLoad(frame_t, clamp(i0 + o, vec2<i32>(0), hi), 0);
        let w = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        let across = t.r * 2.0 * FRAME_RANGE - FRAME_RANGE;
        let al = t.b * ALONG_PERIOD;
        if (k == 0) {
            ref_along = al;
        }
        lo_a = min(lo_a, across);
        hi_a = max(hi_a, across);
        signed_across = signed_across + w * across;
        dist = dist + w * abs(across);
        half_w = half_w + w * t.g * FRAME_RANGE;
        let a8 = round(t.a * 255.0);
        let tarmac_q = floor(a8 / 16.0);
        junc = junc + w * (a8 - 16.0 * tarmac_q) / 15.0;
        tarmac_w = tarmac_w + w * tarmac_q / 15.0;
        along = along + w * (fmod(al - ref_along + ALONG_PERIOD * 0.5, ALONG_PERIOD) - ALONG_PERIOD * 0.5);
        if ((o.x == 1) == (f.x > 0.5) && (o.y == 1) == (f.y > 0.5)) {
            nearest_across = across;
        }
    }
    along = along + ref_along;
    let smooth_field = hi_a - lo_a <= cell_m * 1.5;
    let lat = select(select(-dist, dist, nearest_across >= 0.0), signed_across, smooth_field);
    if (smooth_field) {
        dist = abs(signed_across);
    }
    let edge = mix(gravel_edge(world.xz, half_w), tarmac_edge(world.xz, half_w), tarmac_w);
    let road_t = 1.0 - smoothstep(edge - 0.12, edge + 0.12, dist);
    var surface = grass_at(world.xz * UV_PER_M);
    let steep = degrees(acos(clamp(in.color.a, 0.0, 1.0))) + (gn(world.xz * 0.4) - 0.5) * 8.0 + (gn(world.xz * 2.3) - 0.5) * 4.0;
    let rock_t = smoothstep(ROCK_START_DEG, ROCK_FULL_DEG, steep);
    if (rock_t > 0.0) {
        surface = mix(surface, rock(world, face_n), rock_t);
    }
    let snow_amount = in.snow * (1.0 - 0.5 * rock_t);
    if (snow_amount > 0.0) {
        surface = mix(surface, snow_at(world.xz), snow_amount);
    }
    if (road_t > 0.0) {
        var road = vec3<f32>(0.0);
        if (tarmac_w < 1.0) {
            road = gravel(world.xz, lat, half_w, along, junc, in.snow);
        }
        if (tarmac_w > 0.0) {
            road = mix(road, tarmac(world.xz, lat, half_w, along, junc, in.snow), tarmac_w);
        }
        var road_top = mix(road, vec3<f32>(1.0), P[0].w * in.snow);
        let under = dot(road_top, vec3<f32>(0.299, 0.587, 0.114));
        road_top = mix(road_top, ice_colour(world.xz) * (0.5 + under), ice_at(world.xz) * ICE_TINT * in.snow);
        surface = mix(surface, road_top, road_t);
    }
    surface = surface * tree_ao(world.xz, u, frame_n, cell_m) * ao_at(u, hi);
    let beam = lamps(world);
    var lit = surface * (in.color.rgb * P[6].xyz + beam);
    if (in.skirt < -0.5) {
        lit = grass_at((floor(world.xz / 8.0) + 0.5) * 8.0 * UV_PER_M) * (in.color.rgb * P[6].xyz + beam);
    }
    return finish(lit, in.fog);
}
