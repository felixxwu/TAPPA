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

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let q = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4<f32>(q * 2.0 - 1.0, 0.0, 1.0);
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

@fragment
fn fs(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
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

    let color = mix(original, graded, p.a.z);

    let vp = floor(uv * p.a.xy);
    let x = u32(vp.x - 4.0 * floor(vp.x / 4.0));
    let y = u32(vp.y - 4.0 * floor(vp.y / 4.0));
    let dither = DITHER[x][y] / 255.0;
    let q = clamp(floor((color + dither) * 255.0 / 8.0) / 31.0, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(q, 1.0);
}
