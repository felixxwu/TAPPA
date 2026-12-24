// Download loader for the web page: fetches every file the game needs with one aggregated progress, then hands the bytes to the game's own fetches so nothing is downloaded twice.

// Sums bytes across files. `size` is the expected (decompressed) size; a file whose size is unknown (0) counts once it has arrived.
export function createProgress(files) {
  const got = new Map(files.map((f) => [f.url, 0]));
  const size = new Map(files.map((f) => [f.url, f.size || 0]));
  return {
    add(url, bytes) { got.set(url, (got.get(url) || 0) + bytes); },
    finish(url) {
      if (!size.get(url)) size.set(url, got.get(url));
      got.set(url, size.get(url));
    },
    snapshot() {
      let loaded = 0, total = 0, unknown = 0;
      for (const [u, s] of size) { total += s; loaded += Math.min(got.get(u), s || got.get(u)); if (!s) unknown++; }
      // Unknown sizes make the total a guess; report the fraction only when every size is known or loaded.
      const fraction = total > 0 ? Math.min(1, loaded / total) : 0;
      return { loaded, total, fraction, indeterminate: total === 0 || unknown > 0 };
    },
  };
}

// Fetches one file, streaming it so progress is live; resolves to its bytes.
async function fetchBytes(url, progress, signal) {
  const resp = await fetch(url, { signal });
  if (!resp.ok) throw new Error(`${url}: HTTP ${resp.status}`);
  const chunks = [];
  let length = 0;
  const reader = resp.body.getReader();
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    length += value.length;
    progress.add(url, value.length);
  }
  const bytes = new Uint8Array(length);
  let at = 0;
  for (const c of chunks) { bytes.set(c, at); at += c.length; }
  progress.finish(url);
  return bytes;
}

// Downloads `files` ({url, size}) a few at a time into `cache` (Map of absolute URL -> bytes), skipping what `cache` already holds.
// `onProgress(snapshot, currentUrl)` fires as bytes arrive. Rejects with the first failure, or when nothing at all arrives for `stallMs`; call again to resume.
export async function preload(files, cache, onProgress, stallMs = 30000) {
  const progress = createProgress(files);
  for (const f of files) if (cache.has(f.url)) { progress.add(f.url, f.size); progress.finish(f.url); }
  const queue = files.filter((f) => !cache.has(f.url));
  let failure = null;
  const stall = new AbortController();
  let timer;
  const alive = () => {
    clearTimeout(timer);
    timer = setTimeout(() => stall.abort(new Error('The download stopped. Check your connection and try again.')), stallMs);
  };
  const worker = async () => {
    while (queue.length && !failure) {
      const f = queue.shift();
      try {
        const tick = { add: (u, n) => { alive(); progress.add(u, n); onProgress(progress.snapshot(), f.url); }, finish: (u) => progress.finish(u) };
        cache.set(f.url, await fetchBytes(f.url, tick, stall.signal));
        onProgress(progress.snapshot(), f.url);
      } catch (e) { failure = failure || e; }
    }
  };
  alive();
  await Promise.all(Array.from({ length: 6 }, worker));
  clearTimeout(timer);
  if (failure) throw failure;
}

// Makes `fetch` answer from `cache` the first time a URL is asked for (the first two times for those in `readTwice`), then frees the bytes.
export function serveFromCache(cache, readTwice = new Set()) {
  const real = window.fetch.bind(window);
  window.fetch = (input, init) => {
    const url = new URL(input.url ?? input, location.href).href;
    const bytes = cache.get(url);
    if (!bytes) return real(input, init);
    if (!readTwice.delete(url)) cache.delete(url);
    const headers = url.endsWith('.wasm') ? { 'Content-Type': 'application/wasm' } : {};
    return Promise.resolve(new Response(bytes, { status: 200, headers }));
  };
}
