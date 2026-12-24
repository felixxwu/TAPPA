// Run with `node web/game/loader.test.mjs`: checks the progress aggregator and the preload cache with synthetic data.
import assert from 'node:assert/strict';
import http from 'node:http';
import { createProgress, preload, serveFromCache } from './loader.js';

const p = createProgress([{ url: 'a', size: 100 }, { url: 'b', size: 300 }]);
p.add('a', 100);
p.add('b', 100);
assert.equal(p.snapshot().fraction, 0.5);
assert.equal(p.snapshot().indeterminate, false);
p.finish('b');
assert.equal(p.snapshot().fraction, 1);

const q = createProgress([{ url: 'x', size: 0 }, { url: 'y', size: 100 }]);
q.add('x', 50);
assert.equal(q.snapshot().indeterminate, true);
q.finish('x');
q.add('y', 100);
assert.equal(q.snapshot().fraction, 1);

// A server that sends more than the manifest said never pushes the bar past 100%.
const r = createProgress([{ url: 'z', size: 10 }]);
r.add('z', 50);
assert.equal(r.snapshot().fraction, 1);

const realFetch = globalThis.fetch;
const body = (n) => new Response(new Blob([new Uint8Array(n)])).body;
const fails = new Set(['bad']);
globalThis.fetch = async (url) => fails.has(url) ? new Response('', { status: 404 }) : { ok: true, status: 200, body: body(url === 'big' ? 200 : 10) };
const cache = new Map();
const seen = [];
await assert.rejects(preload([{ url: 'big', size: 200 }, { url: 'bad', size: 5 }], cache, (s) => seen.push(s.fraction)));
fails.clear();
await preload([{ url: 'big', size: 200 }, { url: 'bad', size: 5 }], cache, (s) => seen.push(s.fraction));
assert.equal(cache.get('big').length, 200);
assert.equal(cache.get('bad').length, 10);
assert.equal(seen.at(-1), 1);
// A connection that goes silent partway through a file fails instead of freezing the bar, and a retry fetches only what is missing.
globalThis.fetch = realFetch;
let silent = true;
const asked = [];
const server = http.createServer((req, res) => {
  asked.push(req.url);
  res.writeHead(200, { 'Content-Length': 10 });
  if (req.url === '/stuck' && silent) res.write('12345');
  else res.end('1234567890');
});
await new Promise((ready) => server.listen(0, '127.0.0.1', ready));
const files = ['/stuck', '/fine'].map((u) => ({ url: `http://127.0.0.1:${server.address().port}${u}`, size: 10 }));
const kept = new Map();
const frozen = new Promise((_, no) => setTimeout(no, 3000, new Error('preload never gave up on a silent connection')).unref());
await assert.rejects(Promise.race([preload(files, kept, () => {}, 100), frozen]), /download stopped/);
assert.deepEqual([...kept.keys()], [files[1].url]);
silent = false;
asked.length = 0;
await preload(files, kept, () => {}, 100);
assert.deepEqual(asked, ['/stuck']);
assert.equal(kept.get(files[0].url).length, 10);

// A slow download that keeps moving is left alone, however long it takes.
server.removeAllListeners('request');
server.on('request', (req, res) => {
  let sent = 0;
  const drip = setInterval(() => { res.write('1'); if (++sent === 10) { clearInterval(drip); res.end(); } }, 50);
});
const slow = new Map();
await preload([files[0]], slow, () => {}, 300);
assert.equal(slow.get(files[0].url).length, 10);
server.closeAllConnections();
server.close();

// The level is read by the renderer and again by the game, so its bytes answer two reads; everything else is freed after one.
const network = [];
globalThis.location = { href: 'http://game.test/' };
globalThis.window = { fetch: async (url) => { network.push(url); return new Response('net'); } };
const held = new Map([['http://game.test/level', new Uint8Array([1, 2])], ['http://game.test/tree', new Uint8Array([3])]]);
serveFromCache(held, new Set(['http://game.test/level']));
for (let i = 0; i < 3; i++) await window.fetch('level');
for (let i = 0; i < 2; i++) await window.fetch('tree');
assert.deepEqual(network, ['level', 'tree']);
assert.equal(held.size, 0);
console.log('loader ok');
