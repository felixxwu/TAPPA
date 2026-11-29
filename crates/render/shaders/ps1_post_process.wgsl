struct P {
    // xy virtual resolution, z grade amount, w saturation
    a: vec4<f32>,
    // x contrast, y vignette strength, z vignette radius
    b: vec4<f32>,
    shadow_tint: vec4<f32>,
    highlight_tint: vec4<f32>,
}

@group(0) @binding(0) var<uniform> p: P;
@group(0) @binding(1) var src: texture_2d<f32>;

const LUMA = vec3<f32>(0.2126, 0.7152, 0.0722);
const CORNER_DIST = 1.4142136;

// Columns of the PS1's 4x4 ordered dither matrix, as authored in ps1_post_process.gdshader.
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

@fragment
fn fs(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(src));
    let uv = frag.xy / size;
    let original = textureLoad(src, vec2<i32>(frag.xy), 0).rgb;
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
