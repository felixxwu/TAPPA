// Checks where tools/geo/place_spectators.js stands the crowds: `node tools/tests/place_spectators.js`.
const fs = require("fs"), os = require("os"), path = require("path"), assert = require("assert");
const { execFileSync } = require("child_process");
const script = path.join(__dirname, "../geo/place_spectators.js");
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "spectators-"));

const place = (road) => {
  const file = path.join(dir, "level.json");
  const roads = [road.map(([x, z]) => ({ x, z, w: 3 }))];
  fs.writeFileSync(file, JSON.stringify({ size: 1000, roads, buildings: [], logPiles: [], spectators: [], treesBin: "" }));
  execFileSync("node", [script, file]);
  return JSON.parse(fs.readFileSync(file, "utf8")).spectators;
};

try {
  for (const [name, road, inside] of [
    ["right angle", [[-200, 0], [0, 0], [0, 200]], (g) => g.x < 0 && g.z > 0],
    ["right angle driven the other way", [[0, 200], [0, 0], [-200, 0]], (g) => g.x < 0 && g.z > 0],
    ["hairpin", [[-200, -30], [0, -30], [0, 30], [-200, 30]], (g) => g.x < 0 && Math.abs(g.z) < 30],
  ]) {
    const groups = place(road);
    assert(groups.length > 0, `${name}: the bend gets a crowd`);
    for (const g of groups) assert(inside(g), `${name}: crowd at ${g.x}, ${g.z} is not inside the bend`);
  }
  assert.deepStrictEqual(place([[-200, 0], [0, 0], [200, 0]]), [], "a straight road has no bend to stand at");
} finally {
  fs.rmSync(dir, { recursive: true });
}
console.log("place spectators ok");
