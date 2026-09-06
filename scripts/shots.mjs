import { chromium } from 'playwright';
const OUT = process.argv[2];
const b = await chromium.launch();
const page = await b.newPage({ viewport: { width: 1500, height: 940 }, deviceScaleFactor: 2 });
const errs = [];
page.on('pageerror', e => errs.push('PAGEERROR: ' + e.message));
const set = async (o) => {
  await page.evaluate(o => fetch('/api/settings', { method:'PATCH',
    headers:{'Content-Type':'application/json'}, body: JSON.stringify(o)}), o);
  await page.reload({ waitUntil: 'networkidle' });
  await page.waitForSelector('.card'); await page.waitForTimeout(450);
};
await page.goto('http://localhost:4321/', { waitUntil: 'networkidle' });
await page.waitForSelector('.card'); await page.waitForTimeout(400);
await page.screenshot({ path: `${OUT}/board.png` });
await set({ 'view.skin': 'notebook' });
await page.screenshot({ path: `${OUT}/notebook.png` });
await page.emulateMedia({ colorScheme: 'dark' });
await page.waitForTimeout(300);
await page.screenshot({ path: `${OUT}/notebook-dark.png` });
await page.emulateMedia({ colorScheme: 'light' });
await set({ 'view.skin': 'notebook', 'view.compact': 'true' });
await page.screenshot({ path: `${OUT}/notebook-compact.png` });
await set({ 'view.skin': 'board', 'view.compact': 'false' });
console.log(errs.length ? 'ERRORS:\n' + errs.join('\n') : 'no console errors');
await b.close();
