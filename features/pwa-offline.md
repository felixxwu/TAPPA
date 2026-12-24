# Web: offline play and the install prompt

The deployed web build (https://tappa.felixwu.me) installs as an app and plays with no network. Dev builds from `web_start.sh` do neither: the page only registers the worker when `ROOT` is not `./`, i.e. after `tools/deploy_pages.sh` rewrote it.

Related: [release-pipeline.md](release-pipeline.md) (the deploy layout), [loading.md](loading.md) (the first-visit download).

**Tests:** `node web/game/pwa.test.mjs` (install offer rules, and the worker run in a fake `self` with fake caches).

| Piece | Where |
|---|---|
| The worker | `web/game/sw.js`; `tools/deploy_pages.sh` writes it to `/sw.js` with `__BUILD_ID__` and `__FILES__` filled in |
| The install offer | `web/game/pwa.js` (`shouldOffer`, `watchInstall`, `installsByShare`), wired in `web/game/index.html` (`#install`, `showInstall`) |
| Manifest and icons | `web/game/manifest.webmanifest`; `icons/icon_192.png`, `icons/icon_512.png` (a smooth upscale of the 192 one, replace it with real art) |
| `/sw.js` never cached | `cloudflare/_headers` |

## How it works

- **Precache.** `FILES` is `/`, `/hafren.rec`, the icons, the manifest, and every `/b/<build-id>/...` file `deploy_pages.sh` uploaded (the list is collected in `put`, so it includes the music and the R2 files the preload skips). `install` adds them to the cache `tappa-<build-id>`; if one fails, the install fails and the old worker stays.
- **Fetching.** `/b/*` is cache-first, filled from the network on a miss (the paths never change content). Everything else same-origin is network-first with the cache as fallback; the only navigation it handles is `/` (looked up without its query, so `/?replay=1` and `/` share one entry and an offline launch gets the last good page); other pages on the origin (`sign-in.html`, `privacy-policy.html`) are left to the browser. (Not `/index.html`: Pages redirects it, and a redirected response can't answer a navigation.)
- **Updates.** The new page is fetched on launch, the new worker `skipWaiting`s and `activate` deletes other `tappa-*` caches. Only `install` stores `/` and the other root files, so if the update's download is cut short, an offline launch still opens the old build's page, whose files are all cached. Cross-origin isolation survives offline because a cached `Response` keeps its COOP/COEP headers.
- **First visit.** The page's own `preload` already downloads everything into memory for that visit; the worker's install fetches the same URLs (HTTP cache hits for the immutable ones) plus the music, so the first visit ends fully offline-capable.

## The install prompt

`watchInstall` keeps the browser's `beforeinstallprompt` event, and `showInstall` shows the `#install` chip (bottom left) once all of these hold: the game is up (`__gameReady`), the worker is `ready`, the event arrived (not needed on an iPad), the app isn't already standalone, and "Not now" wasn't pressed in the last 7 days (`tappa.installPrompt.dismissedAt` in `localStorage`). "Install" calls `prompt()` from that click; a declined native dialog counts as "Not now". iPhone is already gated behind Add to Home Screen; iPad Safari and touch Macs have no install event, so there the chip shows the Share → Add to Home Screen hint instead (`installsByShare`), under the same conditions, "Not now" included. With site data blocked, reading `localStorage` throws: the game still starts, and "Not now" lasts until the page is closed. Firefox desktop has no install event and gets no chip.

The chip is page DOM, not a game menu: it is mouse/touch only, and keyboard focus stays on the canvas.

## Fullscreen

The manifest asks for `display_override: ["fullscreen", "standalone"]` (`display` stays `standalone` for browsers that ignore the override). Android Chrome opens the installed app with no status or navigation bar; desktop Chrome and ChromeOS fall back to a standalone window. iOS has no fullscreen display mode, so a home-screen app there keeps the status bar. Chrome applies a changed manifest to an installed app only after its next manifest check (about a day) or after reinstalling.

## Limits

- Cache Storage is evictable under disk pressure. `watchInstall` asks `navigator.storage.persist()` (skipped when `persisted()` is already true, failures ignored) when the worker is ready and on `appinstalled`. Chrome decides silently (installed apps are normally granted), Firefox shows a permission prompt, Safari's answer is unpredictable, so a `false` is not handled.
- Cloud save, multiplayer and sign-in still need the network; local saves work offline.
- Cache API ignores `Range` requests; the game decodes audio from whole-file fetches, so this hasn't mattered.
