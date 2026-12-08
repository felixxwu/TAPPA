// Checks joining two roads in the level editor lab (tools/level_editor_lab.html): `node tests/headless/lab_join.js`.
const fs = require("fs"), vm = require("vm"), path = require("path"), assert = require("assert");
const html = fs.readFileSync(path.join(__dirname, "../../tools/level_editor_lab.html"), "utf8");
const a = html.indexOf("function joinable("), b = html.indexOf("function removeRoad()", a);
if (a < 0 || b < 0) throw new Error("lab source moved: join roads");

const ctx = vm.createContext({});
vm.runInContext(`let level, sel; const select = s => sel = s, changed = () => {}, save = () => {};
  ${html.slice(a, b)}`, ctx);
const run = src => vm.runInContext(src, ctx);
const road = (...xs) => xs.map(x => ({ x, z: 0, m: { x: 1, z: 0 } }));
// every pairing of which end of each road is at the shared point x = 10
for (const first of [[0, 10], [10, 0]]) for (const second of [[10, 20], [20, 10]]) {
  run(`level = { roads: ${JSON.stringify([road(...first), road(...second)])} }; sel = { c: 0, i: ${first.indexOf(10)} }`);
  assert.strictEqual(run("joinable(sel.c, sel.i).join()"), "1");
  run("joinRoad(1)");
  const joined = JSON.parse(run("JSON.stringify(level.roads)"));
  assert.strictEqual(joined.length, 1);
  const xs = joined[0].map(n => n.x);
  assert.deepStrictEqual(xs, first[1] === 10 ? [0, 10, 20] : [20, 10, 0]);
  assert.strictEqual(run("level.roads[0][sel.i].x"), 10, "the joint stays selected");
  if (second[first[1] === 10 ? 0 : 1] !== 10) assert.strictEqual(joined[0][first[1] === 10 ? 2 : 0].m.x, -1, "a reversed road flips its tangents");
}
run(`level = { roads: ${JSON.stringify([road(0, 10), road(30, 40)])} }`);
assert.strictEqual(run("joinable(0, 1).length"), 0, "ends apart can't join");
console.log("lab join ok");
