// Run with `node web/game/pwa.test.mjs`: checks the install offer and the offline service worker with synthetic events and caches.
import assert from 'node:assert/strict';
import vm from 'node:vm';
import fs from 'node:fs';
import { shouldOffer, installsByShare, watchInstall, appInstalled, openAppLink, gateAction, padAction } from './pwa.js';

const DAY = 86400000;
const base = { standalone: false, canPrompt: true, workerReady: true, dismissedAt: 0, now: 10 * DAY };
assert.equal(shouldOffer(base), true);
assert.equal(shouldOffer({ ...base, standalone: true }), false);
assert.equal(shouldOffer({ ...base, canPrompt: false }), false);
assert.equal(shouldOffer({ ...base, workerReady: false }), false);
assert.equal(shouldOffer({ ...base, dismissedAt: 9 * DAY }), false);
assert.equal(shouldOffer({ ...base, dismissedAt: 2 * DAY }), true);

assert.equal(installsByShare('Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X)', 5), true);
assert.equal(installsByShare('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)', 5), true);
assert.equal(installsByShare('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)', 0), false);
assert.equal(installsByShare('Mozilla/5.0 (Linux; Android 14)', 5), false);

const manifest = JSON.parse(fs.readFileSync(new URL('./manifest.webmanifest', import.meta.url), 'utf8'));
assert.equal(manifest.display_override[0], 'fullscreen');
assert.ok(manifest.display_override.includes('standalone'));
assert.equal(manifest.display, 'standalone');
assert.ok(manifest.related_applications.some((a) => a.platform === 'webapp' && a.url.endsWith('/manifest.webmanifest')), 'without this entry Chrome never reports the installed app');
assert.ok(!manifest.prefer_related_applications, 'preferring related apps would turn off the install prompt');

{
  const android = (apps) => ({ userAgent: 'Mozilla/5.0 (Linux; Android 14)', getInstalledRelatedApps: async () => apps });
  const app = [{ platform: 'webapp' }];
  assert.equal(await appInstalled(android(app), false), true);
  assert.equal(await appInstalled(android(app), true), false, 'the app itself never asks to open the app');
  assert.equal(await appInstalled(android([]), false), false);
  assert.equal(await appInstalled({ ...android(app), userAgent: 'Mozilla/5.0 (Windows NT 10.0)' }, false), false);
  assert.equal(await appInstalled({ userAgent: 'Mozilla/5.0 (Linux; Android 14)' }, false), false);
  assert.equal(await appInstalled({ ...android(app), getInstalledRelatedApps: async () => { throw new Error('no'); } }, false), false);
  const link = openAppLink(new URL('https://x.test/?a=1;b=2#c'));
  assert.ok(link.startsWith('intent://x.test/?a=1;b=2#Intent;scheme=https;'));
  assert.match(link, /;package=org\.chromium\.webapk\.\w+;/, 'without the package Chrome keeps the link for itself');
  assert.ok(link.endsWith(';S.browser_fallback_url=https%3A%2F%2Fx.test%2F%3Fa%3D1%3Bb%3D2;end'), 'without a fallback a missing package opens the Play Store');
}
{
  for (const key of ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight']) assert.equal(gateAction(key), 'move');
  assert.equal(gateAction('Escape'), 'back');
  assert.equal(gateAction('Enter'), null, 'the browser already presses the focused button');
  const pad = (...down) => ({ buttons: Array.from({ length: 16 }, (_, i) => ({ pressed: down.includes(i) })) });
  for (const b of [12, 13, 14, 15]) assert.equal(padAction([null, pad(b)]), 'move');
  assert.equal(padAction([pad(0)]), 'enter');
  assert.equal(padAction([pad(1)]), 'back');
  assert.equal(padAction([null, pad()]), null);
}

const tick = async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); };
const installEvent = (choice) => Object.assign(new Event('beforeinstallprompt', { cancelable: true }), { prompt: async () => {}, userChoice: choice });
const store = new Map();
const localStorage = { getItem: (k) => store.get(k) ?? null, setItem: (k, v) => store.set(k, String(v)) };
const page = () => Object.assign(new EventTarget(), { localStorage });
const watch = (win, now, more = {}) => watchInstall({ win, now: () => now, standalone: false, byShare: false, workerReady: Promise.resolve(), onChange() {}, ...more });
{
  const win = page();
  const w = watch(win, 10 * DAY);
  const ev = installEvent(Promise.resolve({ outcome: 'accepted' }));
  let asked = false;
  ev.prompt = async () => { asked = true; };
  win.dispatchEvent(ev);
  await tick();
  assert.equal(w.offer(), 'prompt');
  assert.equal(ev.defaultPrevented, true);
  await w.install();
  assert.equal(asked, true);
  assert.equal(w.offer(), null);

  const win2 = page();
  const w2 = watch(win2, 10 * DAY);
  win2.dispatchEvent(installEvent(new Promise(() => {})));
  await tick();
  assert.equal(w2.offer(), 'prompt');
  w2.dismiss();
  assert.equal(w2.offer(), null);
  assert.equal(store.get('tappa.installPrompt.dismissedAt'), String(10 * DAY));

  const win3 = page();
  const w3 = watch(win3, 11 * DAY);
  win3.dispatchEvent(installEvent(new Promise(() => {})));
  await tick();
  assert.equal(w3.offer(), null);
}

{
  store.clear();
  const ipad = { byShare: true };
  const seen = [];
  let finishDownload;
  const w = watch(page(), 20 * DAY, { ...ipad, workerReady: new Promise((r) => { finishDownload = r; }), onChange: (o) => seen.push(o) });
  assert.equal(w.offer(), null, 'the hint waits until the game can really be played offline');
  finishDownload();
  await tick();
  assert.equal(w.offer(), 'share');
  w.dismiss();
  assert.deepEqual(seen, ['share', null]);

  const later = watch(page(), 21 * DAY, ipad);
  const muchLater = watch(page(), 28 * DAY, ipad);
  const installed = watch(page(), 28 * DAY, { ...ipad, standalone: true });
  await tick();
  assert.equal(later.offer(), null, 'Not now also holds for the Share hint');
  assert.equal(muchLater.offer(), 'share');
  assert.equal(installed.offer(), null);
}

{
  const blocked = Object.defineProperty(new EventTarget(), 'localStorage', { get() { throw new Error('SecurityError'); } });
  const w = watch(blocked, 10 * DAY);
  blocked.dispatchEvent(installEvent(new Promise(() => {})));
  await tick();
  assert.equal(w.offer(), 'prompt', 'blocked site data does not stop the page');
  w.dismiss();
  blocked.dispatchEvent(installEvent(new Promise(() => {})));
  assert.equal(w.offer(), null, 'Not now holds until the page is closed');
}

{
  const asks = [];
  const persistent = (already) => ({ persisted: async () => already, persist: async () => { asks.push(1); return true; } });
  const win = page();
  watchInstall({ win, now: () => 10 * DAY, standalone: false, workerReady: Promise.resolve(), persistence: persistent(false), onChange() {} });
  await tick();
  assert.equal(asks.length, 1);
  win.dispatchEvent(new Event('appinstalled'));
  await tick();
  assert.equal(asks.length, 2);

  asks.length = 0;
  watchInstall({ win: page(), now: () => 0, standalone: false, workerReady: Promise.resolve(), persistence: persistent(true), onChange() {} });
  await tick();
  assert.equal(asks.length, 0);

  const refusing = { persisted: async () => false, persist: async () => { throw new Error('no'); } };
  const w = watchInstall({ win: page(), now: () => 0, standalone: false, workerReady: Promise.resolve(), persistence: refusing, onChange() {} });
  await tick();
  assert.equal(w.offer(), null);

  const neverReady = [];
  watchInstall({ win: page(), now: () => 0, standalone: false, workerReady: Promise.reject(new Error('x')), persistence: { persisted: async () => false, persist: async () => neverReady.push(1) }, onChange() {} });
  await tick();
  assert.equal(neverReady.length, 0);
}

function loadWorker(files, existing = {}) {
  const listeners = {};
  const stores = new Map(Object.entries(existing).map(([k, v]) => [k, new Map(Object.entries(v))]));
  const network = new Map();
  let online = true;
  const fetched = [];
  const path = (req) => (typeof req === 'string' ? req : new URL(req.url).pathname);
  const fakeFetch = async (req) => {
    const p = path(req);
    fetched.push(p);
    if (!online || !network.has(p)) throw new TypeError('offline');
    return { ok: true, status: 200, body: network.get(p), clone() { return this; } };
  };
  const caches = {
    async open(name) {
      if (!stores.has(name)) stores.set(name, new Map());
      const s = stores.get(name);
      return {
        async put(req, res) { s.set(path(req), res); },
        async add(u) { const r = await fakeFetch(u); if (!r.ok) throw new Error('bad ' + u); s.set(path(u), r); },
        async match(req) { return s.get(path(req)); },
      };
    },
    async keys() { return [...stores.keys()]; },
    async delete(k) { return stores.delete(k); },
    async match(req) { for (const s of stores.values()) if (s.has(path(req))) return s.get(path(req)); return undefined; },
  };
  const self = { addEventListener: (t, f) => { listeners[t] = f; }, skipWaiting() {}, clients: { claim: async () => {} }, location: { origin: 'https://x.test' } };
  const source = fs.readFileSync(new URL('./sw.js', import.meta.url), 'utf8').replace('__BUILD_ID__', 'B2').replace('__FILES__', JSON.stringify(files));
  vm.runInNewContext(source, { self, caches, fetch: fakeFetch, URL, Promise });
  const run = (type, ev) => { let p; listeners[type]({ ...ev, waitUntil: (x) => { p = x; }, respondWith: (x) => { p = x; } }); return p; };
  return { run, stores, network, fetched, setOnline: (v) => { online = v; } };
}

const req = (path, mode = 'cors', method = 'GET') => ({ url: 'https://x.test' + path, method, mode });
{
  const w = loadWorker(['/b/B2/a.bin', '/'], { 'tappa-B1': { '/b/B1/old.bin': 1 }, other: {} });
  for (const f of ['/b/B2/a.bin', '/', '/b/B2/late.bin']) w.network.set(f, f);
  await w.run('install', {});
  assert.ok(w.stores.get('tappa-B2').has('/b/B2/a.bin'));
  assert.ok(w.stores.get('tappa-B2').has('/'));
  await w.run('activate', {});
  assert.deepEqual([...w.stores.keys()].sort(), ['other', 'tappa-B2']);

  w.setOnline(false);
  assert.equal((await w.run('fetch', { request: req('/b/B2/a.bin') })).body, '/b/B2/a.bin');
  assert.equal((await w.run('fetch', { request: req('/', 'navigate') })).body, '/');
  assert.equal((await w.run('fetch', { request: req('/?replay=1', 'navigate') })).body, '/');
  w.setOnline(true);
  const before = w.fetched.length;
  await w.run('fetch', { request: req('/b/B2/a.bin') });
  assert.equal(w.fetched.length, before);
  assert.equal((await w.run('fetch', { request: req('/b/B2/late.bin') })).body, '/b/B2/late.bin');
  assert.ok(w.stores.get('tappa-B2').has('/b/B2/late.bin'));
  w.network.set('/', 'new');
  assert.equal((await w.run('fetch', { request: req('/', 'navigate') })).body, 'new');
  assert.equal(w.run('fetch', { request: req('/privacy-policy', 'navigate') }), undefined, 'other pages are left to the browser');
  assert.equal(w.run('fetch', { request: req('/sign-in?code=1', 'navigate') }), undefined);
  assert.equal(w.run('fetch', { request: req('/b/B2/a.bin', 'cors', 'POST') }), undefined);
  assert.equal(w.run('fetch', { request: { url: 'https://other.test/b/x', method: 'GET', mode: 'cors' } }), undefined);
}
{
  const w = loadWorker(['/', '/b/B2/a.bin']);
  w.network.set('/', 'page of B2');
  w.network.set('/b/B2/a.bin', 'a');
  await w.run('install', {});
  await w.run('activate', {});
  w.network.set('/', 'page of B3');
  assert.equal((await w.run('fetch', { request: req('/', 'navigate') })).body, 'page of B3');
  await tick();
  w.setOnline(false);
  assert.equal((await w.run('fetch', { request: req('/', 'navigate') })).body, 'page of B2', 'until the next build is fully stored, an offline launch opens the page whose files are');
}
{
  const w = loadWorker(['/b/B2/a.bin', '/b/B2/missing.bin']);
  w.network.set('/b/B2/a.bin', 'a');
  await assert.rejects(w.run('install', {}));
}
console.log('pwa ok');
