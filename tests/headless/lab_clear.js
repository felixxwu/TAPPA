// Checks clearing a road in the level editor lab (tools/level_editor_lab.html): `node tests/headless/lab_clear.js`.
const fs = require("fs"), vm = require("vm"), path = require("path"), assert = require("assert");
const html = fs.readFileSync(path.join(__dirname, "../../tools/level_editor_lab.html"), "utf8");
const a = html.indexOf("const TREE_CLEAR"), b = html.indexOf("const fenceNode", a);
if (a < 0 || b < 0) throw new Error("lab source moved: clear road");

const ctx = vm.createContext({});
vm.runInContext(`const SIZE = 64, KINDS = { t: { low: 1 } }, sel = { c: 0 }, button = {}, pop = { querySelector: () => button };
  const samples = [{ x: -20, z: 0, w: 2, c: 0, first: true }, { x: 20, z: 0, w: 2, c: 0 }];
  // as many trees as a real level, far from the road, plus one on it
  const level = { cover: new Uint8Array(SIZE * SIZE).fill(1), trees: Array.from({ length: 300000 }, () => ({ x: 0, z: 30, sx: 1, kind: "t" })) };
  level.trees.push({ x: 0, z: 0, sx: 1, kind: "t" });
  let cover3DDirty, coverEdited; const coverPaintRect = () => {}, changed = () => {}, save = () => {};
  ${html.slice(a, b)}`, ctx);
const run = src => vm.runInContext(src, ctx);
const coverAt = z => run(`level.cover[(${z} + 32) * SIZE + 32]`);

run("coverMargin = 10; clearRoad(false)");
assert.strictEqual(coverAt(0), 0, "cover on the road goes");
assert.strictEqual(coverAt(9), 0, "cover inside the chosen distance goes");
assert.strictEqual(coverAt(20), 1, "cover beyond it stays");
assert.strictEqual(run("level.trees.length"), 300001, "the cover button leaves trees");
run("clearRoad()");
assert.strictEqual(run("level.trees.length"), 300000, "the tree button clears the road");
console.log("lab clear ok");
