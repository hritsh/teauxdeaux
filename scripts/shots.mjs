import { chromium } from 'playwright';
const OUT = process.argv[2];
const b = await chromium.launch();
const page = await b.newPage({ viewport: { width: 1500, height: 940 }, deviceScaleFactor: 2 });
const errs = [];
page.on('pageerror', e => errs.push('PAGEERROR: ' + e.message));
const compact = (v) => page.evaluate(v => fetch('/api/settings', { method: 'PATCH',
  headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ 'view.compact': String(v) }) }), v);

await page.goto('http://localhost:4321/', { waitUntil: 'networkidle' });
await page.waitForSelector('.card');
await page.waitForTimeout(400);
await page.screenshot({ path: `${OUT}/board.png` });

// notes peek
const noted = page.locator('.card').filter({ has: page.locator('.has-notes') }).first();
await noted.hover();
await page.waitForTimeout(700);
await page.screenshot({ path: `${OUT}/peek.png` });
await page.mouse.move(5, 5);

await compact(true);
await page.reload({ waitUntil: 'networkidle' });
await page.waitForSelector('.card');
await page.waitForTimeout(400);
await page.screenshot({ path: `${OUT}/compact.png` });
await compact(false);

await page.emulateMedia({ colorScheme: 'dark' });
await page.reload({ waitUntil: 'networkidle' });
await page.waitForSelector('.card');
await page.waitForTimeout(400);
await page.screenshot({ path: `${OUT}/board-dark.png` });
console.log(errs.length ? 'ERRORS:\n' + errs.join('\n') : 'no console errors');
await b.close();
