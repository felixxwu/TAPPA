// Opaque ground-cover tufts and bushes (plain vertex-coloured triangles, no texture or alpha; bush leaves are painted by the shader) shared by the ground cover lab and the level editor lab.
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

function buildTuft(seed, upNormals, s) {
  const rnd = mulberry32(seed);
  const g = { pos: [], col: [], nrm: [], leaf: [], idx: [], tips: [], rnd, s, upNormals };
  (s.shape !== "bush" ? addBlades : s.leafy ? addLeafyBush : addBush)(g);
  addFlowers(g);
  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(g.pos, 3));
  geo.setAttribute("color", new THREE.Float32BufferAttribute(g.col, 3));
  geo.setAttribute("normal", new THREE.Float32BufferAttribute(g.nrm, 3));
  geo.setAttribute("leaf", new THREE.Float32BufferAttribute(g.leaf, 1));
  geo.setIndex(g.idx);
  return geo;
}
function vert(g, p, c, n, leaf = 0) { g.leaf.push(leaf); g.pos.push(p.x, p.y, p.z); g.col.push(c.r, c.g, c.b); g.nrm.push(n.x, n.y, n.z); return g.pos.length / 3 - 1; }

// Each blade is a strip of quads up a bending centre line, closed by a single tip triangle: 2*segments-1 triangles.
function addBlades(g) {
  const { rnd, s } = g, base = new THREE.Color(s.base), tip = new THREE.Color(s.tip), n = s.segments;
  for (let b = 0; b < s.blades; b++) {
    const a = rnd() * Math.PI * 2, r = s.radius * Math.sqrt(rnd());
    const yaw = a + (rnd() - 0.5) * 0.8;
    const dir = V(Math.cos(yaw), 0, Math.sin(yaw)), side = V(-Math.sin(yaw), 0, Math.cos(yaw));
    const h = s.height * (1 - s.heightJitter * rnd());
    const lean = (s.lean + (rnd() * 2 - 1) * s.leanJitter) * DEG;
    const shade = 1 + (rnd() * 2 - 1) * s.colourVar;
    const p = V(Math.cos(a) * r, 0, Math.sin(a) * r);
    const first = g.pos.length / 3;
    for (let i = 0; i <= n; i++) {
      const t = i / n, ang = lean + s.bend * DEG * t, w = s.width * (1 - t) / 2;
      const c = base.clone().lerp(tip, t).multiplyScalar(shade);
      const nm = g.upNormals ? UP : dir.clone().multiplyScalar(-Math.cos(ang)).addScaledVector(UP, Math.sin(ang));
      if (i < n) { vert(g, p.clone().addScaledVector(side, -w), c, nm); vert(g, p.clone().addScaledVector(side, w), c, nm); }
      else { vert(g, p, c, nm); g.tips.push(p.clone()); }
      if (i < n) {
        const mid = lean + s.bend * DEG * (i + 0.5) / n;
        p.addScaledVector(dir, Math.sin(mid) * h / n).addScaledVector(UP, Math.cos(mid) * h / n);
      }
    }
    for (let i = 0; i < n - 1; i++) { const q = first + 2 * i; g.idx.push(q, q + 2, q + 1, q + 1, q + 2, q + 3); }
    const q = first + 2 * (n - 1); g.idx.push(q, first + 2 * n, q + 1);
  }
}

// A bush is one lumpy dome, shaded from base to tip colour by height; the shader paints its leaves on (mirrors ground_cover.gd).
function addBush(g) {
  const { rnd, s } = g, base = new THREE.Color(s.base), tip = new THREE.Color(s.tip);
  const R = s.bushRadius, H = s.bushHeight, sides = 8, rows = 4, leaf = 1 / Math.max(s.leafSize, 0.01), first = g.pos.length / 3;
  const p1 = rnd() * Math.PI * 2, p2 = rnd() * Math.PI * 2;
  for (let iy = 0; iy <= rows; iy++) {
    const th = iy / rows * Math.PI / 2;
    for (let ix = 0; ix <= sides; ix++) {
      const ph = ix / sides * Math.PI * 2, d = V(-Math.cos(ph) * Math.sin(th), Math.cos(th), Math.sin(ph) * Math.sin(th));
      const lump = 1 + s.fuzz * 0.3 * (Math.sin(3 * ph + p1) * Math.sin(3 * th) + 0.5 * Math.sin(5 * ph + p2) * Math.sin(5 * th));
      const p = V(d.x * R * lump, d.y * H * lump, d.z * R * lump);
      vert(g, p, base.clone().lerp(tip, d.y * 0.8), g.upNormals ? d.clone().add(UP).normalize() : d, leaf);
      if (iy === 0 || (iy < rows && ix < sides && rnd() < 0.3)) g.tips.push(p);
    }
  }
  for (let iy = 0; iy < rows; iy++) for (let ix = 0; ix < sides; ix++) {
    const a = first + iy * (sides + 1) + ix + 1, b = first + iy * (sides + 1) + ix, c = first + (iy + 1) * (sides + 1) + ix, d = c + 1;
    g.idx.push(a, b, d, b, c, d);
  }
}

// The proposed leafier bush: a star-shaped dome whose vertices alternate in and out so the outline is ragged, with
// peaks lit and hollows shadowed in the vertex colours (the game has no lights), plus leaf spikes poking out of it.
// A negative leaf value asks the shader for round leaf clusters with dark gaps instead of the blocky noise.
function addLeafyBush(g) {
  const { rnd, s } = g, base = new THREE.Color(s.base), tip = new THREE.Color(s.tip);
  const R = s.bushRadius, H = s.bushHeight, sides = s.far ? 6 : 10, rows = s.far ? 2 : 4, jag = s.jag ?? 0.22;
  const leaf = -1 / Math.max(s.leafSize, 0.01), first = g.pos.length / 3;
  const dark = base.clone().multiplyScalar(0.75), p1 = rnd() * Math.PI * 2, p2 = rnd() * Math.PI * 2;
  const shell = [];
  for (let iy = 0; iy <= rows; iy++) {
    const th = iy / rows * Math.PI / 2;
    for (let ix = 0; ix <= sides; ix++) {
      const ph = (ix + (iy % 2) * 0.5) / sides * Math.PI * 2, d = V(-Math.cos(ph) * Math.sin(th), Math.cos(th), Math.sin(ph) * Math.sin(th));
      const lump = 1 + s.fuzz * 0.3 * (Math.sin(3 * ph + p1) * Math.sin(3 * th) + 0.5 * Math.sin(5 * ph + p2) * Math.sin(5 * th));
      const peak = iy > 0 && iy < rows && (ix + iy) % 2 === 0, out = lump * (peak ? 1 + jag : iy === 0 ? 1 : 1 - jag * 0.6);
      const p = V(d.x * R * out, d.y * H * out, d.z * R * out);
      const c = (peak ? base.clone().lerp(tip, 0.4 + d.y * 0.6) : dark.clone().lerp(base, d.y)).multiplyScalar(1 + (rnd() * 2 - 1) * s.colourVar);
      vert(g, p, c, g.upNormals ? d.clone().add(UP).normalize() : d, leaf);
      if (ix < sides) shell.push({ d, p, iy });
      if (iy === 0 || (iy < rows && ix < sides && rnd() < 0.3)) g.tips.push(p);
    }
  }
  for (let iy = 0; iy < rows; iy++) for (let ix = 0; ix < sides; ix++) {
    const a = first + iy * (sides + 1) + ix + 1, b = first + iy * (sides + 1) + ix, c = first + (iy + 1) * (sides + 1) + ix, d = c + 1;
    g.idx.push(a, b, d, b, c, d);
  }
  const spikes = s.far ? 0 : (s.spikes ?? 40);
  for (let k = 0; k < spikes; k++) {
    const th = (0.15 + 0.8 * Math.sqrt(rnd())) * Math.PI / 2, ph = rnd() * Math.PI * 2;
    const d = V(-Math.cos(ph) * Math.sin(th), Math.cos(th), Math.sin(ph) * Math.sin(th));
    const root = V(d.x * R * 0.9, d.y * H * 0.9, d.z * R * 0.9);
    const len = (R + H) * 0.5 * (0.2 + 0.2 * rnd()), w = len * 0.35;
    const dir = d.clone().addScaledVector(UP, 0.6 + rnd()).normalize(), side = V().crossVectors(dir, UP).normalize();
    if (side.lengthSq() < 0.01) side.set(1, 0, 0);
    side.applyAxisAngle(dir, (rnd() - 0.5) * 1.2);
    const c = base.clone().lerp(tip, 0.6 + rnd() * 0.8).multiplyScalar(1 + (rnd() * 2 - 1) * s.colourVar * 1.5), n = g.upNormals ? d.clone().add(UP).normalize() : d;
    const ids = [vert(g, root.clone().addScaledVector(side, -w), base, n), vert(g, root.clone().addScaledVector(side, w), base, n), vert(g, root.clone().addScaledVector(dir, len), c, n)];
    g.idx.push(...ids);
  }
}

// Flowers are one small flat triangle perched on a random blade tip or leaf.
function addFlowers(g) {
  const { rnd, s } = g, c = new THREE.Color(s.flowerColour), count = Math.floor(s.flowers + rnd());
  for (let k = 0; k < count && g.tips.length; k++) {
    const p = g.tips[Math.floor(rnd() * g.tips.length)], a0 = rnd() * Math.PI * 2, ids = [];
    for (let j = 0; j < 3; j++) { const a = a0 + j * 2.0944; ids.push(vert(g, V(p.x + Math.cos(a) * 0.02, p.y + 0.01, p.z + Math.sin(a) * 0.02), c, UP)); }
    g.idx.push(...ids);
  }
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
