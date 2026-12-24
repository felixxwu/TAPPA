// Saves a 1280x720 still of every mockup beside ../index.html. Run build.py first; needs Playwright installed globally.
import { execSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { writeFileSync } from 'node:fs';
const { chromium } = createRequire(`${execSync('npm root -g').toString().trim()}/noop.js`)('playwright');
const browser = await chromium.launch();
const page = await browser.newPage();
page.on('pageerror', (e) => { console.error(e.message); process.exitCode = 1; });
await page.goto(new URL('../index.html#still', import.meta.url).href);
await page.waitForFunction(() => window.ready);
for (const name of await page.evaluate(() => Object.keys(SCREENS))) {
  const url = await page.evaluate((n) => {
    const c = document.createElement('canvas');
    [c.width, c.height] = [1280, 720];
    render(n, c, 10.1);
    return c.toDataURL('image/webp', 0.9);
  }, name);
  writeFileSync(new URL(`../${name.toLowerCase().replace(':', '').replaceAll(' ', '-')}.webp`, import.meta.url), Buffer.from(url.split(',')[1], 'base64'));
}
await browser.close();
