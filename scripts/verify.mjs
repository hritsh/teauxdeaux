import { chromium } from 'playwright';
const OUT = process.argv[2];
const b = await chromium.launch();
const page = await b.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 });
const errors = [];
page.on('console', m => { if (m.type() === 'error') errors.push(m.text()); });
page.on('pageerror', e => errors.push('PAGEERROR: ' + e.message));

await page.goto('http://localhost:4321/', { waitUntil: 'networkidle' });
await page.waitForSelector('.day');

// column headers must share a baseline
const heads = await page.locator('.head .weekday').evaluateAll(
  els => els.map(e => Math.round(e.getBoundingClientRect().bottom)));
console.log('weekday label baselines:', heads.join(', '), heads.every(h => h === heads[0]) ? '✓ aligned' : '✗ MISALIGNED');
const bodies = await page.locator('.timeline .body').evaluateAll(
  els => els.map(e => Math.round(e.getBoundingClientRect().top)));
console.log('list tops              :', bodies.join(', '), bodies.every(h => h === bodies[0]) ? '✓ aligned' : '✗ MISALIGNED');

// the big numeral must not collide with its weekday label
const collide = await page.evaluate(() => {
  const head = document.querySelector('.day.today .head');
  const w = head.querySelector('.weekday').getBoundingClientRect();
  const n = head.querySelector('.num').getBoundingClientRect();
  return { gap: Math.round(n.top - w.bottom), overlap: n.top < w.bottom };
});
console.log(`today numeral vs weekday: gap ${collide.gap}px`, collide.overlap ? '\u2717 OVERLAPPING' : '\u2713 clear');

// reveal won't-do and check it reads differently from done
await page.evaluate(() => fetch('/api/settings', { method: 'PATCH',
  headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ 'wontdo.show': 'true' }) }));
await page.reload({ waitUntil: 'networkidle' });
await page.waitForSelector('.day');
const wont = page.locator('.row.wont').first();
await wont.waitFor({ timeout: 3000 });
console.log("won't-do  strike:", await wont.locator('.title').evaluate(e => getComputedStyle(e).textDecorationLine));
console.log("won't-do  border:", await wont.evaluate(e => getComputedStyle(e).borderLeftStyle + ' ' + getComputedStyle(e).borderLeftColor));
const done = page.locator('.row.done').first();
console.log('done      strike:', await done.locator('.title').evaluate(e => getComputedStyle(e).textDecorationLine));
await page.screenshot({ path: `${OUT}/06-states.png`, clip: { x: 0, y: 50, width: 900, height: 420 } });

// the drop indicator must actually paint (its CSS was being compiled away)
{
  const a = page.locator('.day').nth(1).locator('.row').first();
  const bRow = page.locator('.day').nth(1).locator('.row').nth(1);
  const ab = await a.boundingBox(), bb = await bRow.boundingBox();
  if (bb) {
    await page.mouse.move(ab.x + ab.width / 2, ab.y + ab.height / 2);
    await page.mouse.down();
    await page.mouse.move(bb.x + bb.width / 2, bb.y + bb.height - 3, { steps: 12 });
    await page.waitForTimeout(120);
    const painted = await bRow.evaluate(el => {
      const edge = el.getAttribute('data-edge');
      const cs = getComputedStyle(el, edge === 'top' ? '::before' : '::after');
      return { edge, h: cs.height, bg: cs.backgroundColor, content: cs.content };
    });
    console.log(`drop indicator: edge=${painted.edge} height=${painted.h} ${painted.bg}`,
      painted.content !== 'none' && painted.h !== 'auto' && painted.h !== '0px' ? '\u2713 painted' : '\u2717 NOT RENDERED');
    await page.mouse.up();
    await page.waitForTimeout(600);
  }
}

// drag: Monday item -> Wednesday. Copy semantics mean it must appear in BOTH.
const before = await page.locator('.day').nth(2).locator('.row').count();
const src = page.locator('.day').nth(2).locator('.row').first();
const title = (await src.locator('.title').innerText()).trim();
const dst = page.locator('.day').nth(4).locator('.col');
const sb = await src.boundingBox(), db_ = await dst.boundingBox();
await page.mouse.move(sb.x + sb.width / 2, sb.y + sb.height / 2);
await page.mouse.down();
await page.mouse.move(db_.x + db_.width / 2, db_.y + 120, { steps: 25 });
await page.mouse.up();
await page.waitForTimeout(900);
const inSrc = await page.locator('.day').nth(2).locator('.row').filter({ hasText: title }).count();
const inDst = await page.locator('.day').nth(4).locator('.row').filter({ hasText: title }).count();
console.log(`drag "${title}": still in source=${inSrc}, now in target=${inDst}`,
  inSrc >= 1 && inDst >= 1 ? '✓ copy semantics' : '✗ MOVED not copied');

// the redundancy toggle must hide the older appearance without deleting it
await page.evaluate(() => fetch('/api/settings', { method:'PATCH',
  headers:{'Content-Type':'application/json'}, body: JSON.stringify({'redundancy.day':'latest'})}));
await page.reload({ waitUntil: 'networkidle' });
await page.waitForSelector('.day');
const latestSrc = await page.locator('.day').nth(2).locator('.row').filter({ hasText: title }).count();
const latestDst = await page.locator('.day').nth(4).locator('.row').filter({ hasText: title }).count();
console.log(`latest-only : source=${latestSrc}, target=${latestDst}`,
  latestSrc === 0 && latestDst === 1 ? '✓ collapsed to newest' : '✗ wrong');
const placements = await page.evaluate(async () => (await (await fetch('/api/state?start=2000-01-01&days=1')).json()) && 0);
await page.evaluate(() => fetch('/api/settings', { method:'PATCH',
  headers:{'Content-Type':'application/json'}, body: JSON.stringify({'redundancy.day':'all'})}));
await page.reload({ waitUntil: 'networkidle' });
await page.waitForSelector('.day');
const restored = await page.locator('.row').filter({ hasText: title }).count();
console.log(`restored after flipping back: ${restored} appearance(s)`, restored >= 2 ? '✓ nothing was destroyed' : '✗ DATA LOST');

await page.screenshot({ path: `${OUT}/07-timeline.png` });
await page.emulateMedia({ colorScheme: 'dark' });
await page.waitForTimeout(250);

// a tinted row must stay legible in dark mode
const contrast = await page.evaluate(() => {
  const lum = (c) => {
    const [r, g, b] = c.match(/\d+(\.\d+)?/g).slice(0, 3).map(Number)
      .map(v => { v /= 255; return v <= .03928 ? v / 12.92 : Math.pow((v + .055) / 1.055, 2.4); });
    return .2126 * r + .7152 * g + .0722 * b;
  };
  const row = document.querySelector('.row.tinted');
  if (!row) return null;
  const fg = lum(getComputedStyle(row.querySelector('.title')).color);
  const bg = lum(getComputedStyle(row).backgroundColor);
  const ratio = (Math.max(fg, bg) + .05) / (Math.min(fg, bg) + .05);
  return Math.round(ratio * 10) / 10;
});
console.log(`tinted row contrast in dark mode: ${contrast}:1`,
  contrast >= 4.5 ? '\u2713 legible' : '\u2717 UNREADABLE');
await page.screenshot({ path: `${OUT}/08-dark.png` });

console.log(errors.length ? `\nCONSOLE ERRORS:\n${errors.join('\n')}` : '\nno console errors');
await b.close();
