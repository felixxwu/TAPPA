// Presets and the three.js material for the ground cover lab and the level editor lab; the tuft geometry itself comes from LABS (Rust).
const DEG = Math.PI / 180;
// Every preset is applied over these, so switching from a bush preset to a grass one doesn't keep bush-only settings.
const PRESET_BASE = { shape: "blades", flowers: 0, flowerColour: "#f2d01c", bushRadius: 0.5, bushHeight: 0.45, leaves: 150, leafSize: 0.09, fuzz: 0.35, core: 1 };

const PRESETS = {
  "Hafren verge grass": { blades: 7, radius: 0.1, height: 0.6, heightJitter: 0.4, width: 0.1, segments: 1, lean: 20, leanJitter: 15, bend: 0, colourVar: 0.15, flowers: 0.3, base: "#749a4c", tip: "#97ba60", ground: "#658645" },
  "Hafren molinia (straw tussock)": { blades: 9, radius: 0.2, height: 1.1, heightJitter: 0.3, width: 0.09, segments: 2, lean: 40, leanJitter: 18, bend: 70, colourVar: 0.14, base: "#9c9862", tip: "#c9b68a", ground: "#5c6a32" },
  "Hafren soft rush": { blades: 8, radius: 0.1, height: 1.3, heightJitter: 0.25, width: 0.05, segments: 1, lean: 12, leanJitter: 8, bend: 0, colourVar: 0.1, base: "#577540", tip: "#6f9050", ground: "#5c7b40" },
  "Hafren dead bracken": { blades: 5, radius: 0.3, height: 1.0, heightJitter: 0.35, width: 0.16, segments: 2, lean: 50, leanJitter: 25, bend: 70, colourVar: 0.15, base: "#7a6044", tip: "#9a7a58", ground: "#5a5a32" },
  "Hafren bilberry mound": { shape: "bush", bushRadius: 0.8, bushHeight: 0.8, leaves: 45, leafSize: 0.25, fuzz: 0.45, core: 1, colourVar: 0.15, base: "#6b8648", tip: "#8aa65c", ground: "#658645" },
  "Hafren heather": { shape: "bush", bushRadius: 0.7, bushHeight: 0.6, leaves: 40, leafSize: 0.22, fuzz: 0.6, core: 1, colourVar: 0.2, base: "#827866", tip: "#9c947e", ground: "#4e5a2c" },
  "Hafren scrub mound": { shape: "bush", bushRadius: 1.4, bushHeight: 1.2, leaves: 70, leafSize: 0.35, fuzz: 0.5, core: 1, colourVar: 0.15, base: "#617a41", tip: "#7f9d54", ground: "#658645" },
  "Short grass": { blades: 10, radius: 0.06, height: 0.22, heightJitter: 0.4, width: 0.03, segments: 2, lean: 25, leanJitter: 12, bend: 25, colourVar: 0.12, base: "#3e5c24", tip: "#8fb447", ground: "#4a5a2c" },
  "Meadow grass": { blades: 18, radius: 0.1, height: 0.6, heightJitter: 0.5, width: 0.025, segments: 3, lean: 20, leanJitter: 15, bend: 45, colourVar: 0.15, base: "#4a5e26", tip: "#b8c060", ground: "#4f5a2e" },
  "Bracken-ish": { blades: 8, radius: 0.05, height: 0.9, heightJitter: 0.3, width: 0.18, segments: 4, lean: 35, leanJitter: 15, bend: 70, colourVar: 0.12, base: "#3d5a1e", tip: "#7a9a30", ground: "#4a4a2a" },
  "Bare minimum (1 tri blades)": { blades: 5, radius: 0.05, height: 0.3, heightJitter: 0.4, width: 0.06, segments: 1, lean: 20, leanJitter: 10, bend: 0, colourVar: 0.15, base: "#3e5c24", tip: "#8fb447", ground: "#4a5a2c" },
};

function mulberry32(a) { return () => { a |= 0; a = a + 0x6D2B79F5 | 0; let t = Math.imul(a ^ a >>> 15, 1 | a); t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t; return ((t ^ t >>> 14) >>> 0) / 4294967296; }; }
const V = (x = 0, y = 0, z = 0) => new THREE.Vector3(x, y, z);
const UP = V(0, 1, 0);

// The geometry is the game's own build_tuft / build_far_bush (crates/labs, built by tools/build_labs.sh into build/labs/labs.js).
// upNormals is kept so callers don't change but has no effect: the game always lights tufts with up-leaning normals.
function buildTuft(seed, upNormals, s) {
  if (typeof LABS === "undefined") throw new Error("build/labs/labs.js is missing: run tools/build_labs.sh");
  const t = s.far ? LABS.far_bush(JSON.stringify(s)) : LABS.tuft(seed, JSON.stringify(s));
  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(t.positions(), 3));
  geo.setAttribute("color", new THREE.Float32BufferAttribute(t.colours(), 3));
  geo.setAttribute("normal", new THREE.Float32BufferAttribute(t.normals(), 3));
  geo.setAttribute("leaf", new THREE.Float32BufferAttribute(t.leaf(), 1));
  geo.setIndex(Array.from(t.indices()));
  t.free();
  return geo;
}

// Wind and the distance shrink run in the vertex shader, which is where the game would do them too.
const U = { uGame: { value: 0 }, uTime: { value: 0 }, uWind: { value: 0 }, uFade: { value: new THREE.Vector2(20, 30) }, uCenter: { value: V() } };
function tuftMaterial(wire, h) {
  const m = new THREE.MeshLambertMaterial({ vertexColors: true, side: THREE.DoubleSide, wireframe: wire });
  m.onBeforeCompile = sh => {
    Object.assign(sh.uniforms, U, { uH: { value: Math.max(h, 0.05) } });
    sh.vertexShader = "uniform float uTime, uWind, uH; uniform vec2 uFade; uniform vec3 uCenter; attribute float leaf; varying vec3 vLocal; varying float vLeaf;\n" + sh.vertexShader.replace("#include <begin_vertex>", `#include <begin_vertex>
      vLocal = position; vLeaf = leaf;
      vec3 root = (modelMatrix * instanceMatrix * vec4(0.0, 0.0, 0.0, 1.0)).xyz;
      float cut = mix(uFade.x, uFade.y, fract(sin(dot(root.xz, vec2(12.9898, 78.233))) * 43758.5453));
      transformed *= step(distance(root.xz, uCenter.xz), cut);
      float sway = sin(uTime * 1.7 + root.x * 0.35 + root.z * 0.21) + 0.4 * sin(uTime * 3.1 + root.z * 0.9);
      transformed.xz += vec2(0.8, 0.5) * sway * uWind * 0.4 * transformed.y * transformed.y / uH;`);
    // three.js lights the back of a two-sided triangle as if its normal pointed the other way (down, for up-normals),
    // which turned every blade seen from behind near-black; light both sides the same instead
    sh.fragmentShader = sh.fragmentShader.replace(/\( gl_FrontFacing \)/g, "( true )");
    sh.fragmentShader = `uniform float uGame; varying vec3 vLocal; varying float vLeaf;
      float hash3(vec3 p) { return fract(sin(dot(p, vec3(127.1, 311.7, 74.7))) * 43758.5453); }
      // a sin-free hash (Dave Hoskins' hash33): three random 0..1 values per cell
      vec3 hash33(vec3 p) { p = fract(p * vec3(0.1031, 0.1030, 0.0973)); p += dot(p, p.yxz + 33.33); return fract((p.xxy + p.yxx) * p.zyx); }
      // the nearest of one random point per cell, searching only the 2x2x2 cells around q (points stay in the middle
      // half of their cell so none outside can be nearer): its distance, its random brightness, and how high on it we
      // are, so each leaf clump is lit on top and shadowed underneath like a real one
      vec3 cells(vec3 q) { vec3 c = floor(q - 0.5), bn = c, bo = c; float best = 9.0;
        for (int i = 0; i <= 1; i++) for (int j = 0; j <= 1; j++) for (int k = 0; k <= 1; k++) {
          vec3 n = c + vec3(i, j, k), o = n + 0.25 + 0.5 * hash33(n);
          float e = distance(q, o); if (e < best) { best = e; bn = n; bo = o; } }
        return vec3(best, hash33(bn + 29.7).x, (q.y - bo.y) / max(best, 0.001)); }
      ` + sh.fragmentShader.replace("#include <color_fragment>", `#include <color_fragment>
      if (vLeaf > 0.0) { vec3 q = vLocal * vLeaf * 3.0; diffuseColor.rgb *= mix(0.75, 1.15, smoothstep(0.3, 0.7, hash3(floor(q)) * 0.6 + hash3(floor(q * 2.0 + 17.0)) * 0.4)); }
      if (vLeaf < 0.0) { vec3 c = cells(vLocal * -vLeaf * 3.0); diffuseColor.rgb *= mix(0.8, 1.15, c.y) * (0.95 + 0.15 * c.z) * mix(1.0, 0.75, smoothstep(0.45, 0.75, c.x)); }
      if (uGame > 0.5) diffuseColor.rgb *= mix(0.6, 1.0, smoothstep(0.0, 0.6, vLocal.y));`);
  };
  return m;
}
