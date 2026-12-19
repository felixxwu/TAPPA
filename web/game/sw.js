const BUILD = '__BUILD_ID__';
const FILES = __FILES__;
const CACHE = 'tappa-' + BUILD;

const key = (request) => new URL(request.url).pathname;

async function precache() {
  const cache = await caches.open(CACHE);
  const queue = FILES.slice();
  const worker = async () => {
    while (queue.length) await cache.add(queue.shift());
  };
  await Promise.all(Array.from({ length: 6 }, worker));
}

async function forget() {
  for (const name of await caches.keys()) if (name.startsWith('tappa-') && name !== CACHE) await caches.delete(name);
  await self.clients.claim();
}

async function buildFile(request) {
  const hit = await caches.match(request);
  if (hit) return hit;
  const response = await fetch(request);
  if (response.ok && response.status === 200) (await caches.open(CACHE)).put(request, response.clone());
  return response;
}

async function page(request) {
  const cache = await caches.open(CACHE);
  const name = key(request);
  try {
    const response = await fetch(name);
    if (response.ok && response.status === 200) cache.put(name, response.clone());
    return response;
  } catch (e) {
    const hit = await cache.match(name);
    if (hit) return hit;
    throw e;
  }
}

self.addEventListener('install', (e) => { self.skipWaiting(); e.waitUntil(precache()); });
self.addEventListener('activate', (e) => e.waitUntil(forget()));
self.addEventListener('fetch', (e) => {
  const request = e.request;
  const url = new URL(request.url);
  if (request.method !== 'GET' || url.origin !== self.location.origin) return;
  // Other pages (sign-in, privacy policy) are left to the browser, which follows the host's redirects.
  if (request.mode === 'navigate' && url.pathname !== '/') return;
  if (url.pathname.startsWith('/b/')) e.respondWith(buildFile(request));
  else e.respondWith(page(request));
});
