// Draws crates/models shops and start lines (LABS.shop, LABS.start_line) with three.js: one mesh on the shared building atlas, plus canvas-painted sign text.
// Shared by tools/shop_lab.html and tools/start_lab.html; needs three.js and ../build/labs/labs.js loaded first.
let sceneryMat;
function sceneryMaterial() {
  if (!sceneryMat) {
    const c = document.createElement("canvas"), w = LABS.atlas_width(), h = LABS.atlas_height(); c.width = w; c.height = h;
    c.getContext("2d").putImageData(new ImageData(new Uint8ClampedArray(LABS.atlas_pixels()), w, h), 0, 0);
    const map = Object.assign(new THREE.CanvasTexture(c), { wrapS: THREE.RepeatWrapping, magFilter: THREE.NearestFilter });
    sceneryMat = new THREE.MeshBasicMaterial({ map, vertexColors: true, alphaTest: 0.5, side: THREE.DoubleSide });
  }
  return sceneryMat;
}
function sceneryMesh(m) {
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.Float32BufferAttribute(m.positions, 3));
  g.setAttribute("normal", new THREE.Float32BufferAttribute(m.normals, 3));
  g.setAttribute("uv", new THREE.Float32BufferAttribute(m.uvs, 2));
  g.setAttribute("color", new THREE.Float32BufferAttribute(m.colors, 3));
  return new THREE.Mesh(g, sceneryMaterial());
}
// Each label from the model (text, colour, size, position, rotation) as a transparent plane with the text painted on it.
function sceneryLabels(texts) {
  const group = new THREE.Group();
  for (const t of texts) {
    const c = document.createElement("canvas"); c.width = 512; c.height = Math.max(32, Math.round(512 * t.h / t.w));
    const x = c.getContext("2d"); x.fillStyle = t.color; x.font = `bold ${Math.round(c.height * 0.8)}px sans-serif`; x.textAlign = "center"; x.textBaseline = "middle";
    x.fillText(t.text, 256, c.height * 0.54, 500);
    const m = new THREE.Mesh(new THREE.PlaneGeometry(t.w, t.h), new THREE.MeshBasicMaterial({ map: new THREE.CanvasTexture(c), transparent: true }));
    m.position.set(...t.p); m.quaternion.set(...t.q); group.add(m);
  }
  return group;
}
// A built shop or start line ready to add to a scene: the model's mesh and its labels.
function sceneryObject(model) {
  const root = new THREE.Group(); root.add(sceneryMesh(model), sceneryLabels(JSON.parse(model.texts)));
  return root;
}
