#!/usr/bin/env node
// Runs one viewer check (jolt | jolt_worker | gpu | play | replay | lost | sound) in headless Chromium and prints {ok, detail}.
// `play` starts the game, presses keys, steers and takes a photo; `replay` drives the recorded stage;
// `lost` takes the graphics away mid-drive (--webgl for the WebGL fallback) and reloads from the message. `sound` drives a stage with and
// without busy Workers and counts audio dropouts (features/benchmark.md). All four use the real GPU, fail on
// any page error, and save screenshots to build/web-check/ for a person or agent to look at.
// usage: node tools/web_check.mjs <check> [--expect=<native-output.json>] [--port=<n>, default any free one]
// Needs `playwright` resolvable (npm i -g playwright@<pin>, or PLAYWRIGHT_MODULE=<path to its index.mjs>).
import { spawn, execSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import { createServer } from 'node:net';

const check = process.argv[2];
const opt = (k, d) => (process.argv.find((a) => a.startsWith(`--${k}=`)) || '').slice(k.length + 3) || d;
const expectFile = opt('expect', '');
if (!check || check.startsWith('--')) {
  console.error('usage: web_check.mjs <check> [--expect=file] [--port=n] [sound: --seconds=60 --runs=3 --busy=n]');
  process.exit(2);
}

const freePort = () => new Promise((resolve, reject) => {
  const probe = createServer().on('error', reject).listen(0, () => {
    const { port } = probe.address();
    probe.close(() => resolve(port));
  });
});
const port = Number(opt('port', '')) || await freePort();

async function loadPlaywright() {
  const path = process.env.PLAYWRIGHT_MODULE;
  if (path) return import(path);
  try {
    return await import('playwright');
  } catch {
    const root = execSync('npm root -g').toString().trim();
    const req = (await import('node:module')).createRequire(`${root}/noop.js`);
    return req(req.resolve('playwright', { paths: [root] }));
  }
}

// The browser asks for an icon, and a running web_start.sh adds a rebuild poller to the page.
const NOT_THE_GAME = ['/favicon.ico', '/build-id'];
const SHOTS = 'build/web-check';
const wholeGame = ['play', 'replay', 'lost', 'sound'].includes(check);
const seconds = Number(opt('seconds', 60));
const runs = Number(opt('runs', 3));
const busyWorkers = Number(opt('busy', 2 * availableParallelism()));
if (wholeGame) {
  for (const [link, target] of [['neutral', '../neutral'], ['levels', '../../tools/levels']]) {
    if (!existsSync(`build/viewer/${link}`)) symlinkSync(target, `build/viewer/${link}`);
  }
  execSync('python3 tools/web_manifest.py build/viewer/preload.json build/viewer build/viewer/neutral build/viewer/levels');
  mkdirSync(SHOTS, { recursive: true });
}

async function takePhoto(page, shoot) {
  const press = async (key) => { await page.keyboard.press(key, { delay: 60 }); await page.waitForTimeout(400); };
  await press('Escape');
  // The menu opens on Resume in the bottom bar; Photo Mode is the last row above it.
  await press('ArrowUp');
  await shoot('play-9-pause');
  await press('Enter');
  const download = page.waitForEvent('download', { timeout: 10000 }).catch(() => { throw new Error('P in photo mode saved no picture (see play-9-pause.png: the cursor should be on Photo Mode)'); });
  await press('KeyP');
  await (await download).saveAs(`${SHOTS}/play-10-photo.png`);
  const png = readFileSync(`${SHOTS}/play-10-photo.png`);
  const saved = `${png.readUInt32BE(16)}x${png.readUInt32BE(20)}`;
  const shown = await page.evaluate(() => { const c = document.querySelector('canvas'); return `${c.width}x${c.height}`; });
  if (saved !== shown) throw new Error(`the photo is ${saved} but the game shows ${shown}`);
  await page.waitForTimeout(600);
  await shoot('play-11-photo-saved');
  await press('Escape');
}

// Loses the graphics mid-stage, in a menu, while loading and while the page closes. Reload is pressed by key and by tap; closing must show nothing.
async function loseGraphics(page, shoot, until, errors) {
  const webgl = process.argv.includes('--webgl');
  await page.addInitScript((webgl) => {
    if (webgl) {
      delete Navigator.prototype.gpu;
      const { getContext } = HTMLCanvasElement.prototype;
      HTMLCanvasElement.prototype.getContext = function (kind, ...rest) {
        const context = getContext.call(this, kind, ...rest);
        if (kind === 'webgl2' && this.id === 'view') window.__loseGraphics = () => context.getExtension('WEBGL_lose_context').loseContext();
        return context;
      };
      return;
    }
    const { requestDevice } = GPUAdapter.prototype;
    GPUAdapter.prototype.requestDevice = async function (...args) {
      const device = await requestDevice.apply(this, args);
      window.__loseGraphics = () => device.destroy();
      return device;
    };
  }, webgl);
  let loads = 0;
  page.on('load', () => loads++);
  const playing = () => document.getElementById('boot').hidden && !!window.__loseGraphics;
  const stopped = () => document.getElementById('boot').classList.contains('stopped');
  const saved = () => page.evaluate(() => localStorage.getItem('profile.json'));
  const lose = async (shot, wanted) => {
    await page.evaluate(() => window.__loseGraphics());
    await page.waitForFunction(stopped, null, { timeout: 10000 });
    await page.waitForTimeout(500);
    await shoot(shot);
    const said = await page.innerText('#boot');
    if (!wanted.test(said)) throw new Error(`the message should match ${wanted}: ${said}`);
    if (await page.evaluate(() => document.activeElement?.textContent) !== 'Reload') throw new Error('the Reload button does not have the keyboard');
  };
  const reload = async (press, times) => {
    await Promise.all([page.waitForEvent('load'), press()]);
    await until(playing, 'the game after Reload');
    await page.waitForTimeout(5000);
    if (loads !== times || await page.evaluate(stopped)) throw new Error(`after Reload the page loaded ${loads} times, wanted ${times}`);
  };
  await page.goto(`http://localhost:${port}/`);
  await until(playing, 'the first frame');
  await page.waitForTimeout(3000);
  for (let i = 0; i < 6; i++) {
    await page.keyboard.press('Enter');
    await page.waitForTimeout(3000);
  }
  await page.keyboard.down('KeyW');
  await page.waitForTimeout(4000);
  await page.keyboard.up('KeyW');
  await shoot('lost-1-driving');
  const whileDriving = await saved();
  await lose('lost-2-message', /progress is saved.*rally you were in has ended/is);
  if (await saved() === whileDriving) throw new Error('losing the graphics did not save the game');
  await reload(() => page.keyboard.press('Enter'), 2);
  await shoot('lost-3-reloaded');
  await page.setViewportSize({ width: 740, height: 360 });
  await lose('lost-4-phone-message', /progress is saved/i);
  await reload(() => page.tap('#boot button'), 3);
  await page.reload();
  await page.waitForFunction(() => !!window.__loseGraphics, null, { timeout: 60000 });
  const before = errors.length;
  await lose('lost-5-while-loading', /had to stop(?!.*progress)/is);
  // Loading carries on behind the message, and wgpu panics when it makes a pipeline on a lost WebGL context.
  await page.waitForTimeout(3000);
  if (webgl) errors.splice(before);
  await reload(() => page.keyboard.press('Enter'), 5);
  await page.evaluate(() => {
    new MutationObserver(() => localStorage.setItem('shown-while-closing', '1')).observe(document.getElementById('boot'), { attributes: true });
    addEventListener('pagehide', () => window.__loseGraphics());
  });
  await page.goto(`http://localhost:${port}/manifest.webmanifest`);
  if (await page.evaluate(() => localStorage.getItem('shown-while-closing'))) throw new Error('the message was shown while the page was closing');
  return `${webgl ? 'WebGL' : 'WebGPU'}: saved, message shown, reloaded by key and by tap`;
}

async function driveAndListen(page, busy) {
  await page.addInitScript(() => {
    const Real = Worker;
    window.__workers = [];
    self.Worker = class extends Real {
      constructor(...a) { super(...a); window.__workers.push(this); }
    };
  });
  await page.goto(`http://localhost:${port}/`);
  await page.waitForFunction(() => document.getElementById('boot').hidden, null, { timeout: 180000 });
  await page.waitForTimeout(3000);
  const read = () => page.evaluate(() => ({ ...window.__audioStats(), audioS: window.__audio.currentTime, wallS: performance.now() / 1000 }));
  const sleep = (ms) => page.waitForTimeout(ms);
  // Enter gets through every menu between stages: start, retry after a failure, give up and start again.
  const reachStage = async () => {
    await page.keyboard.up('KeyW');
    for (const give = Date.now() + 120000; !(await read()).driving;) {
      if (Date.now() > give) throw new Error('could not get onto a live stage');
      await page.keyboard.press('Enter', { delay: 60 });
      await sleep(2000);
    }
    await page.keyboard.down('KeyW');
  };
  await reachStage();
  await page.evaluate((busy) => {
    const url = URL.createObjectURL(new Blob(['for (;;) {}'], { type: 'text/javascript' }));
    window.__busy = Array.from({ length: busy }, () => new Worker(url));
  }, busy);
  await sleep(3000);
  const first = await read();
  if (first.state !== 'running' || !first.primed) throw new Error(`the sound is not playing: ${JSON.stringify(first)}`);
  const driven = { wallS: 0, audioS: 0, dropouts: 0, missingFrames: 0, drawnFrames: 0 };
  let restarts = 0;
  let last = first;
  const end = Date.now() + 4 * seconds * 1000;
  for (let i = 0; driven.wallS < seconds; i++) {
    if (Date.now() > end) throw new Error(`only ${driven.wallS.toFixed(0)} s of ${seconds} s were spent driving`);
    if (last.driving) {
      await page.keyboard.press(i % 10 === 9 ? 'KeyR' : i % 2 ? 'KeyA' : 'KeyD', { delay: 250 });
      await sleep(250);
    } else {
      restarts++;
      await reachStage();
    }
    const now = await read();
    if (last.driving && now.driving) for (const k in driven) driven[k] += now[k] - last[k];
    last = now;
  }
  await page.keyboard.up('KeyW');
  await page.evaluate(() => window.__busy.forEach((w) => w.terminate()));
  await page.keyboard.press('KeyP', { delay: 60 });
  await sleep(1000);
  const perMinute = (n) => n * 60 / driven.wallS;
  return {
    busy,
    drivenS: +driven.wallS.toFixed(1),
    dropoutsPerMin: +perMinute(driven.dropouts).toFixed(2),
    silentMsPerMin: +perMinute(driven.missingFrames * 1000 / first.rate).toFixed(1),
    dropoutsBefore: first.dropouts,
    audioClockLagMs: Math.round((driven.wallS - driven.audioS) * 1000),
    fps: Math.round(driven.drawnFrames / driven.wallS),
    restarts,
    rate: first.rate,
  };
}

async function forceShortage(page) {
  const read = () => page.evaluate(() => window.__audioStats());
  const from = await read();
  await page.evaluate(() => window.__workers.forEach((w) => w.terminate()));
  await page.waitForTimeout(4000);
  const to = await read();
  const silentS = (to.missingFrames - from.missingFrames) / to.rate;
  const counted = `killing the game's workers (4 s wait, Chrome takes about 2 to stop them) counted ${to.dropouts - from.dropouts} dropout(s), ${silentS.toFixed(2)} s of silence`;
  if (to.dropouts === from.dropouts || silentS < 1) throw new Error(`the counter does not count: ${counted}`);
  return counted;
}

async function soundCheck(browser, watch, errors) {
  const results = [];
  let counted = '';
  for (let run = 1; run <= runs; run++) {
    for (const busy of [0, busyWorkers]) {
      const context = await browser.newContext();
      const page = await context.newPage();
      watch(page);
      results.push({ run, ...await driveAndListen(page, busy) });
      console.error(`[sound] ${JSON.stringify(results.at(-1))}`);
      await page.screenshot({ path: `${SHOTS}/sound-busy${busy}-run${run}.png` });
      if (errors.length) throw new Error(errors.join('\n'));
      if (run === runs && busy === busyWorkers) counted = await forceShortage(page);
      await context.close();
      errors.length = 0;
    }
  }
  writeFileSync(`${SHOTS}/sound.json`, JSON.stringify(results, null, 2));
  const columns = ['busy', 'run', 'drivenS', 'dropoutsPerMin', 'silentMsPerMin', 'dropoutsBefore', 'audioClockLagMs', 'fps', 'restarts'];
  const rows = results.sort((a, b) => a.busy - b.busy || a.run - b.run).map((r) => columns.map((c) => String(r[c]).padStart(c.length)).join('  '));
  return [columns.join('  '), ...rows, counted].join('\n');
}

async function runWholeGame(page, errors) {
  const shoot = (name) => page.screenshot({ path: `${SHOTS}/${name}.png` });
  const failed = () => page.evaluate(() => window.__check?.detail || document.querySelector('#boot .err:not([hidden])')?.textContent || '');
  const until = async (ready, what) => {
    for (let i = 0; i < 180; i++) {
      if (await page.evaluate(ready)) return;
      const why = await failed();
      if (why) throw new Error(why);
      await page.waitForTimeout(1000);
    }
    throw new Error(`timed out waiting for ${what}`);
  };
  await page.addInitScript(() => {
    const Memory = WebAssembly.Memory;
    WebAssembly.Memory = function (limits) { return window.__heap = new Memory(limits); };
    WebAssembly.Memory.prototype = Memory.prototype;
  });
  if (check === 'lost') return loseGraphics(page, shoot, until, errors);
  const started = Date.now();
  if (check === 'replay') {
    await page.goto(`http://localhost:${port}/?replay=1&until=900&label=web-check`);
    await page.waitForTimeout(15000);
    await shoot('replay');
    await until(() => !!window.__replay, 'the replay to finish');
    const { stats, draw_breakdown } = await page.evaluate(() => window.__replay);
    return `${stats.frames} frames, busy p95 ${stats.busy_p95_ms.toFixed(1)} ms, ${stats.spikes} spikes, peak draws ${draw_breakdown?.draws}`;
  }
  await page.goto(`http://localhost:${port}/`);
  await until(() => document.getElementById('boot').hidden, 'the first frame');
  const loadS = ((Date.now() - started) / 1000).toFixed(1);
  await page.waitForTimeout(3000);
  const heapMib = () => page.evaluate(() => Math.round(window.__heap.buffer.byteLength / 1048576));
  const loadHeap = await heapMib();
  await shoot('play-1-start');
  for (let i = 2; i <= 7; i++) {
    await page.keyboard.press('Enter');
    await page.waitForTimeout(3000);
    await shoot(`play-${i}-enter`);
  }
  await page.keyboard.down('KeyW');
  await page.waitForTimeout(4000);
  await page.keyboard.down('KeyA');
  await page.waitForTimeout(1000);
  await shoot('play-8-driving');
  await page.keyboard.up('KeyA');
  await page.keyboard.up('KeyW');
  await takePhoto(page, shoot);
  const why = await failed();
  if (why) throw new Error(why);
  const saved = () => page.evaluate(() => localStorage.getItem('profile.json'));
  const whileDriving = await saved();
  const endHeap = await heapMib();
  await page.goto(`http://localhost:${port}/manifest.webmanifest`);
  if (await saved() === whileDriving) throw new Error('leaving the page did not save the game');
  return `first frame after ${loadS} s, wasm heap ${loadHeap} MiB loaded, ${endHeap} MiB after driving`;
}

setTimeout(() => { console.log(JSON.stringify({ ok: false, detail: 'hard timeout' })); process.exit(1); }, check === 'sound' ? (2 * runs * (4 * seconds + 300) + 120) * 1000 : 240000).unref();
const server = spawn('python3', ['tools/bench_collector.py', 'build/viewer', String(port), wholeGame ? `${SHOTS}/reports` : 'build/bench-results', '--stop-with-parent'], { stdio: ['pipe', 'ignore', 'ignore'] });
server.on('error', (e) => console.error(`[server] ${e.message}`));
let result = { ok: false, detail: 'did not finish' };
let exitCode = 1;
let browser;
let aborted = 0;
try {
  const { chromium } = await loadPlaywright();
  for (let i = 0; ; i++) {
    try { await (await fetch(`http://localhost:${port}/`)).arrayBuffer(); break; } catch { if (i > 50) throw new Error('server did not start'); await new Promise((r) => setTimeout(r, 100)); }
  }
  browser = await chromium.launch(wholeGame
    ? { channel: 'chromium', args: ['--enable-unsafe-webgpu', '--enable-gpu', '--autoplay-policy=no-user-gesture-required'] }
    : { args: ['--enable-unsafe-webgpu', '--use-webgpu-adapter=swiftshader', '--enable-features=Vulkan'] });
  const errors = [];
  const watch = (page) => {
    page.on('console', (m) => {
      console.error(`[page] ${m.text()}`);
      const at = new URL(m.location().url || 'about:blank').pathname;
      if ((m.type() === 'error' || /panicked at|worker error/.test(m.text())) && !NOT_THE_GAME.includes(at)) errors.push(`${m.text()} (${at})`);
    });
    page.on('worker', (w) => { console.error(`[worker] start ${w.url()}`); w.on('close', () => console.error('[worker] close')); });
    page.on('requestfailed', (r) => {
      if (r.failure()?.errorText === 'net::ERR_ABORTED') aborted++;
      else console.error(`[reqfail] ${r.url()} ${r.failure()?.errorText}`);
    });
    page.on('response', (r) => { if (r.status() >= 400) { console.error(`[http ${r.status()}] ${r.url()}`); if (!NOT_THE_GAME.includes(new URL(r.url()).pathname)) errors.push(`${r.status()} ${r.url()}`); } });
    const asked = new Set();
    const inFlight = new Set();
    page.on('request', (r) => {
      const { pathname } = new URL(r.url());
      if (inFlight.has(pathname) && pathname.startsWith('/neutral/')) errors.push(`${pathname} was asked for again while it was still loading`);
      if (check === 'play' && asked.has(pathname) && pathname.startsWith('/levels/')) errors.push(`${pathname} was downloaded twice`);
      asked.add(pathname);
      inFlight.add(pathname);
    });
    for (const over of ['requestfinished', 'requestfailed']) page.on(over, (r) => inFlight.delete(new URL(r.url()).pathname));
    page.on('pageerror', (e) => { console.error(`[pageerror] ${e}`); errors.push(String(e)); });
  };
  let page;
  if (check !== 'sound') {
    page = await browser.newPage({ hasTouch: check === 'lost' });
    watch(page);
  }
  if (check === 'sound') {
    result = { ok: true, detail: await soundCheck(browser, watch, errors) };
  } else if (wholeGame) {
    const detail = await runWholeGame(page, errors);
    result = { ok: errors.length === 0, detail: [detail, ...new Set(errors)].join('\n') };
  } else {
    await page.goto(`http://localhost:${port}/?check=${check}`);
    await page.waitForFunction(() => window.__check, null, { timeout: 120000 });
    result = await page.evaluate(() => window.__check);
  }
  if (result.ok && expectFile) {
    const want = JSON.parse(readFileSync(expectFile, 'utf8'));
    if (want.detail !== result.detail) result = { ok: false, detail: `differs from ${expectFile}\n${result.detail}` };
  }
  exitCode = result.ok ? 0 : 1;
} catch (e) {
  result = { ok: false, detail: String(e) };
} finally {
  await browser?.close().catch(() => {});
  server.kill();
}
if (aborted) console.error(`[aborted] ${aborted} requests: expected here, players never see them (features/testing.md, "Aborted requests")`);
console.log(JSON.stringify(result));
process.exit(exitCode);
