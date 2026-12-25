import { execSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';

const root = new URL('../../..', import.meta.url).pathname;
execSync('cargo build --release -p synth --example mix_cost --target wasm32-unknown-unknown', { cwd: root, stdio: 'inherit' });
const target = process.env.CARGO_TARGET_DIR || `${root}target`;
const wasm = readFileSync(`${target}/wasm32-unknown-unknown/release/examples/mix_cost.wasm`).toString('base64');

const modules = execSync('npm root -g').toString().trim();
const require = createRequire(`${modules}/noop.js`);
const { chromium } = require(require.resolve('playwright', { paths: [modules] }));
const browser = await chromium.launch();
const page = await browser.newPage();
for (let n = 1; n <= 3; n++) {
  const times = await page.evaluate(async (bytes) => {
    const { instance } = await WebAssembly.instantiate(Uint8Array.from(atob(bytes), (c) => c.charCodeAt(0)));
    const { web_setup: setup, web_run: run } = instance.exports;
    const out = [];
    for (let i = 0; setup(i); i++) {
      const started = performance.now();
      run();
      out.push(((performance.now() - started) / 60).toFixed(2));
    }
    return out;
  }, wasm);
  console.log('run', n, times.join('  '));
}
await browser.close();
