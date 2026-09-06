import { chromium } from 'playwright';
const OUT = process.argv[2];
const b = await chromium.launch();
const page = await b.newPage({ viewport: { width: 1500, height: 940 }, deviceScaleFactor: 2 });
const errs = [];
page.on('pageerror', e => errs.push('PAGEERROR: ' + e.message));
const set = (o) => page.evaluate(o => fetch('/api/settings', { method:'PATCH',
  headers:{'Content-Type':'application/json'}, body: JSON.stringify(o)}), o);

await page.goto('http://localhost:4321/', { waitUntil: 'networkidle' });
await page.waitForSelector('.card');
// park something in Saved for later so the panel has content
await page.evaluate(async () => {
  const s = await (await fetch('/api/state?start=2020-01-01&days=1')).json();
  const id = Object.keys(s.items)[0];
  await fetch('/api/placements', { method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ itemId: id, containerType: 'inbox', containerId: 'later' }) });
});
await page.reload({ waitUntil: 'networkidle' });
await page.waitForSelector('.card');
await page.waitForTimeout(400);
await page.screenshot({ path: `${OUT}/board.png` });

await set({ 'view.compact': 'true' });
await page.reload({ waitUntil: 'networkidle' });
await page.waitForSelector('.card');
await page.waitForTimeout(400);
await page.screenshot({ path: `${OUT}/compact.png` });
await set({ 'view.compact': 'false' });

await set({ 'inbox.place': 'floating' });
await page.reload({ waitUntil: 'networkidle' });
await page.waitForSelector('.card');
await page.waitForTimeout(400);
await page.screenshot({ path: `${OUT}/floating.png` });
await set({ 'inbox.place': 'pinned' });

await page.emulateMedia({ colorScheme: 'dark' });
await page.reload({ waitUntil: 'networkidle' });
await page.waitForSelector('.card');
await page.waitForTimeout(400);
await page.screenshot({ path: `${OUT}/board-dark.png` });
console.log(errs.length ? 'ERRORS:\n' + errs.join('\n') : 'no console errors');
await b.close();
