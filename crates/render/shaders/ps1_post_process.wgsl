struct P {
    a: vec4<f32>,
    b: vec4<f32>,
    shadow_tint: vec4<f32>,
    highlight_tint: vec4<f32>,
}

@group(0) @binding(0) var<uniform> p: P;
@group(0) @binding(1) var src: texture_2d<f32>;

struct Motion {
    to_last: mat4x4<f32>,
    share: vec4<f32>,
}

@group(0) @binding(2) var<uniform> motion: Motion;
@group(0) @binding(3) var scene_depth: texture_2d<f32>;

const MAX_GLARES = 8;

struct Glare {
    lamps: array<vec4<f32>, MAX_GLARES>,
    shapes: array<vec4<f32>, MAX_GLARES>,
    sizes: vec4<f32>,
    tint: vec4<f32>,
}

@group(0) @binding(4) var<uniform> glare: Glare;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) near: vec4<f32>,
    @location(1) rest: vec4<f32>,
}

const COVER_TAPS = 24;
const GOLDEN_ANGLE = 2.4;

const BLUR_TAPS = 6;
const LONGEST_BLUR = 0.06;

const LUMA = vec3<f32>(0.2126, 0.7152, 0.0722);
const CORNER_DIST = 1.4142136;

const DITHER = array<vec4<f32>, 4>(
    vec4<f32>(-4.0, 2.0, -3.0, 3.0),
    vec4<f32>(0.0, -2.0, 1.0, -1.0),
    vec4<f32>(-3.0, 3.0, -4.0, 2.0),
    vec4<f32>(1.0, -1.0, 0.0, -2.0),
);

fn uncovered(lamp: vec4<f32>, radius: f32) -> f32 {
    if lamp.w <= 0.0 {
        return 0.0;
    }
    let size = vec2<f32>(textureDimensions(scene_depth));
    var clear = 0.0;
    for (var i = 0; i < COVER_TAPS; i++) {
        let a = f32(i) * GOLDEN_ANGLE;
        let r = radius * size.y * sqrt(f32(i) / f32(COVER_TAPS));
        let at = floor(lamp.xy * size + r * vec2<f32>(cos(a), sin(a)));
        if all(at >= vec2<f32>(0.0)) && all(at < size) && textureLoad(scene_depth, vec2<i32>(at), 0).r <= lamp.z {
            clear += 1.0;
        }
    }
    return clear / f32(COVER_TAPS);
}

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> Out {
    let q = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    var shine: array<f32, MAX_GLARES>;
    for (var i = 0; i < MAX_GLARES; i++) {
        shine[i] = glare.lamps[i].w * uncovered(glare.lamps[i], glare.sizes.x * glare.shapes[i].x * 0.5);
    }
    return Out(vec4<f32>(q * 2.0 - 1.0, 0.0, 1.0), vec4<f32>(shine[0], shine[1], shine[2], shine[3]), vec4<f32>(shine[4], shine[5], shine[6], shine[7]));
}

fn luma_normalized(tint: vec3<f32>) -> vec3<f32> {
    return tint / max(dot(tint, LUMA), 1e-3);
}

fn clip_at(px: vec2<i32>, size: vec2<f32>) -> vec4<f32> {
    let uv = (vec2<f32>(px) + 0.5) / size;
    return vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, textureLoad(scene_depth, px, 0).r, 1.0);
}

fn on_players_car(scene: vec4<f32>) -> bool {
    return scene.a < 0.5;
}

fn scene_colour(px: vec2<i32>, size: vec2<f32>, jitter: f32) -> vec3<f32> {
    let own = textureLoad(src, px, 0);
    let here = own.rgb;
    if motion.share.x <= 0.0 || on_players_car(own) {
        return here;
    }
    let clip = clip_at(px, size);
    let last = motion.to_last * clip;
    if last.w <= 0.0 {
        return here;
    }
    var path = (clip.xy - last.xy / last.w) * vec2<f32>(0.5, -0.5) * size * motion.share.x;
    let moved = length(path);
    if moved < 1.0 {
        return here;
    }
    path *= min(1.0, LONGEST_BLUR * size.y / moved);
    var sum = here;
    var count = 1.0;
    for (var i = 0; i < BLUR_TAPS; i++) {
        let along = (f32(i) + jitter) / f32(BLUR_TAPS) - 0.5;
        let at = clamp(px + vec2<i32>(round(path * along)), vec2<i32>(0), vec2<i32>(size) - 1);
        let seen = textureLoad(src, at, 0);
        if !on_players_car(seen) {
            sum += seen.rgb;
            count += 1.0;
        }
    }
    return sum / count;
}

fn light_over(under: vec3<f32>, amount: f32, tint: vec3<f32>) -> vec3<f32> {
    return 1.0 - (1.0 - under) * (1.0 - clamp(amount, 0.0, 1.0) * tint);
}

fn dazzled(scene: vec3<f32>, px: vec2<f32>, size: vec2<f32>, near: vec4<f32>, rest: vec4<f32>) -> vec3<f32> {
    let tint = glare.tint.rgb;
    let hot = mix(tint, vec3<f32>(1.0), 0.6);
    var out = clamp(scene, vec3<f32>(0.0), vec3<f32>(1.0));
    for (var i = 0; i < MAX_GLARES; i++) {
        var shine = near[i % 4];
        if i >= 4 {
            shine = rest[i % 4];
        }
        if shine <= 0.0 {
            continue;
        }
        let shape = glare.shapes[i];
        let d = length(px - glare.lamps[i].xy * size) / (size.y * shape.x);
        let core = d / glare.sizes.x;
        out = light_over(out, shine * shape.z * (0.35 + 0.65 * exp(-d / (glare.sizes.z * 1.9))), tint);
        out = light_over(out, shine * glare.tint.w * exp(-d / glare.sizes.y), tint);
        out = light_over(out, shine * shape.y * exp(-d / glare.sizes.z), tint);
        out = light_over(out, shine * glare.sizes.w * exp(-core * core), hot);
    }
    return out;
}

@fragment
fn fs(@builtin(position) frag: vec4<f32>, @location(0) near: vec4<f32>, @location(1) rest: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(src));
    let uv = frag.xy / size;
    let cell = vec2<u32>(frag.xy) % 4u;
    let original = scene_colour(vec2<i32>(frag.xy), size, (DITHER[cell.x][cell.y] + 4.5) / 8.0);
    let luma = dot(original, LUMA);

    var graded = mix(vec3<f32>(luma), original, p.a.w);
    graded = (graded - 0.5) * p.b.x + 0.5;
    graded *= luma_normalized(mix(p.shadow_tint.rgb, p.highlight_tint.rgb, smoothstep(0.0, 1.0, luma)));

    let dist = length(uv - vec2<f32>(0.5)) * 2.0;
    let vignette = 1.0 - smoothstep(p.b.z, CORNER_DIST, dist);
    graded *= mix(1.0, vignette, p.b.y);

    let color = dazzled(mix(original, graded, p.a.z), frag.xy, size, near, rest);

    let vp = floor(uv * p.a.xy);
    let x = u32(vp.x - 4.0 * floor(vp.x / 4.0));
    let y = u32(vp.y - 4.0 * floor(vp.y / 4.0));
    let dither = DITHER[x][y] / 255.0;
    let q = clamp(floor((color + dither) * 255.0 / 8.0) / 31.0, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(q, 1.0);
}
