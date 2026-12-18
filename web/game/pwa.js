// The install offer for the web build: when the browser can install the game as an app and the offline worker is ready, offer it once, and remember a "Not now".
export const DISMISS_KEY = 'tappa.installPrompt.dismissedAt';
export const DISMISS_MS = 7 * 86400000;

export function shouldOffer({ standalone, canPrompt, workerReady, dismissedAt, now }) {
  if (standalone || !canPrompt || !workerReady) return false;
  return !dismissedAt || now - dismissedAt >= DISMISS_MS;
}

export function manualInstallHint(ua, standalone, maxTouchPoints) {
  if (standalone) return null;
  const ipad = /iPad/.test(ua) || (/Macintosh/.test(ua) && maxTouchPoints > 1);
  return ipad ? 'ios' : null;
}

async function keepStorage(persistence) {
  try {
    if (persistence && !(await persistence.persisted())) await persistence.persist();
  } catch (e) {}
}

export function watchInstall({ win, storage, now, standalone, workerReady, persistence, onChange }) {
  let deferred = null;
  let ready = false;
  let installed = false;
  const dismissedAt = () => Number(storage.getItem(DISMISS_KEY)) || 0;
  const offer = () => !installed && shouldOffer({ standalone, canPrompt: deferred !== null, workerReady: ready, dismissedAt: dismissedAt(), now: now() });
  win.addEventListener('beforeinstallprompt', (e) => {
    e.preventDefault();
    deferred = e;
    onChange(offer());
  });
  win.addEventListener('appinstalled', () => { installed = true; onChange(false); keepStorage(persistence); });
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
      else storage.setItem(DISMISS_KEY, now());
      onChange(offer());
    },
    dismiss() {
      storage.setItem(DISMISS_KEY, now());
      onChange(offer());
    },
  };
}
