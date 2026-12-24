// Renders explainer.html frame by frame: node render.js <html> <outdir> <fps> [times...]
const { chromium } = require('playwright');
const path = require('path');
const fs = require('fs');
(async () => {
  const [html, out, fpsArg, ...rest] = process.argv.slice(2);
  const times = rest[0] === '--at' ? rest.slice(1) : [];
  const seconds = rest[0] && rest[0] !== '--at' ? Number(rest[0]) : 51;
  const fps = Number(fpsArg || 30);
  fs.mkdirSync(out, { recursive: true });
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1280, height: 720 }, deviceScaleFactor: 1.5 });
  await page.goto('file://' + path.resolve(html));
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(300);
  await page.evaluate(() => document.getAnimations().forEach((a) => a.pause()));
  const seek = (ms) => page.evaluate((t) => document.getAnimations().forEach((a) => { a.currentTime = t; }), ms);
  const list = times.length ? times.map(Number) : Array.from({ length: Math.round(seconds * fps) }, (_, i) => i / fps);
  let n = 0;
  for (const t of list) {
    await seek(t * 1000);
    const name = times.length ? `t${t}.png` : `f${String(n).padStart(5, '0')}.png`;
    await page.screenshot({ path: path.join(out, name) });
    n += 1;
  }
  await browser.close();
  console.log('frames', n);
})();
