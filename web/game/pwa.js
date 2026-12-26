// The install offer for the web build: when the browser can install the game as an app and the offline worker is ready, offer it once, and remember a "Not now".
export const DISMISS_KEY = 'tappa.installPrompt.dismissedAt';
export const DISMISS_MS = 7 * 86400000;

export function shouldOffer({ standalone, canPrompt, workerReady, dismissedAt, now }) {
  if (standalone || !canPrompt || !workerReady) return false;
  return !dismissedAt || now - dismissedAt >= DISMISS_MS;
}

// Safari on an iPad has no install event: the player has to use its Share menu.
export function installsByShare(ua, maxTouchPoints) {
  return /iPad/.test(ua) || (/Macintosh/.test(ua) && maxTouchPoints > 1);
}

async function keepStorage(persistence) {
  try {
    if (persistence && !(await persistence.persisted())) await persistence.persist();
  } catch (e) {}
}

// `offer()` is 'prompt' when the browser can install the game, 'share' when the player has to, and null when nothing should be offered.
export function watchInstall({ win, now, standalone, byShare, workerReady, persistence, onChange }) {
  let deferred = null;
  let ready = false;
  let installed = false;
  let dismissedAt = 0;
  // Reading `localStorage` throws when the player blocks site data.
  try { dismissedAt = Number(win.localStorage.getItem(DISMISS_KEY)) || 0; } catch (e) {}
  const notNow = () => {
    dismissedAt = now();
    try { win.localStorage.setItem(DISMISS_KEY, dismissedAt); } catch (e) {}
  };
  const offer = () => {
    const canPrompt = deferred !== null;
    if (installed || !shouldOffer({ standalone, canPrompt: canPrompt || byShare, workerReady: ready, dismissedAt, now: now() })) return null;
    return canPrompt ? 'prompt' : 'share';
  };
  win.addEventListener('beforeinstallprompt', (e) => {
    e.preventDefault();
    deferred = e;
    onChange(offer());
  });
  win.addEventListener('appinstalled', () => { installed = true; onChange(null); keepStorage(persistence); });
  Promise.resolve(workerReady).then(() => { ready = true; onChange(offer()); keepStorage(persistence); }, () => {});
  return {
    offer,
    async install() {
      const e = deferred;
      if (!e) return;
      deferred = null;
      await e.prompt();
      const choice = await e.userChoice;
      if (choice.outcome === 'accepted') installed = true;
      else notNow();
      onChange(offer());
    },
    dismiss() {
      notNow();
      onChange(offer());
    },
  };
}

// True in an Android browser tab when the game is also installed as an app on that phone.
export async function appInstalled(nav, standalone) {
  if (standalone || !/Android/.test(nav.userAgent) || !nav.getInstalledRelatedApps) return false;
  try { return (await nav.getInstalledRelatedApps()).length > 0; } catch (e) { return false; }
}

// The Android package Chrome gave the installed game.
const APP_PACKAGE = 'org.chromium.webapk.a53ab867f684329ed_v2';

// Opens this address in the installed app, or back in the browser when the phone has no such package.
export function openAppLink({ origin, host, pathname, search }) {
  const fallback = encodeURIComponent(origin + pathname + search);
  return `intent://${host}${pathname}${search}#Intent;scheme=https;action=android.intent.action.VIEW;category=android.intent.category.BROWSABLE;package=${APP_PACKAGE};S.browser_fallback_url=${fallback};end`;
}

export function gateAction(key) {
  if (key.startsWith('Arrow')) return 'move';
  return key === 'Escape' ? 'back' : null;
}

export function padAction(pads) {
  const down = (...buttons) => pads.some((pad) => pad && buttons.some((b) => pad.buttons[b]?.pressed));
  if (down(12, 13, 14, 15)) return 'move';
  if (down(0)) return 'enter';
  return down(1) ? 'back' : null;
}
