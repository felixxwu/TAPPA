// Run with `node web/game/loader.test.mjs`: checks the progress aggregator and the preload cache with synthetic data.
import assert from 'node:assert/strict';
import { createProgress, preload } from './loader.js';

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
console.log('loader ok');
