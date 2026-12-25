// Checks the peak controls of the sound lab (tools/sound_lab.html): `node tools/tests/sound_lab_peaks.js`.
const fs = require("fs"), vm = require("vm"), path = require("path"), assert = require("assert");
const html = fs.readFileSync(path.join(__dirname, "../sound_lab.html"), "utf8");
const cut = (from, to) => {
  const a = html.indexOf(from), b = html.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error("lab source moved: " + from);
  return html.slice(a, b);
};

const ctx = vm.createContext({});
vm.runInContext(`const isLayer = () => true, audition = () => {}, changed = () => {};
  let selected, dragging, previewTimer, inputs;
  const document = { createElement: () => ({ querySelectorAll: () => inputs = [{}, {}] }) }, into = { appendChild() {} };
  ${cut("const LAYER", "const copyOf")} ${cut("function control", "function save")}
  const open = (row, key) => { control(into, row, LAYER.find(f => f[0] === key)); return inputs; };`, ctx);
const run = src => vm.runInContext(src, ctx);

for (const [peak, db] of [["peak1", 6], ["peak2", -6]]) {
  run(`row = { hz: 500 }; [slider] = open(row, "${peak}_db"); slider.value = "${db}"; slider.oninput()`);
  const hz = run(`row.${peak}_hz`);
  assert(hz >= 200 && hz <= 5000, `raising ${peak} alone gives it a pitch to be heard at: ${hz}`);
  assert.strictEqual(run(`open({}, "${peak}_hz")[1].value`), hz, "the pitch it gets is the one the page was showing");
  assert.strictEqual(run(`open({}, "${peak}_q")[1].value`), 1);
}
run(`row = { peak1_hz: 640 }; [slider] = open(row, "peak1_db"); slider.value = "6"; slider.oninput()`);
assert.strictEqual(run("row.peak1_hz"), 640, "a pitch already chosen stays");

for (const [typed, kept] of [["40", 24], ["-99", -24], ["7.5", 7.5]]) {
  run(`row = {}; [slider, box] = open(row, "peak1_db"); box.value = "${typed}"; box.oninput()`);
  assert.strictEqual(run("row.peak1_db"), kept, "the copied row says what is heard");
  assert.strictEqual(run("box.value"), typed, "a number isn't changed while it is being typed");
  run("box.onchange()");
  assert.strictEqual(run("box.value"), kept);
  assert.strictEqual(run("slider.value"), kept);
}
console.log("sound lab peaks ok");
