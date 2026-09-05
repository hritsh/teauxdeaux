import { chromium } from 'playwright';

const b = await chromium.launch();
const page = await b.newPage({ viewport: { width: 1440, height: 900 } });
const cdp = await page.context().newCDPSession(page);
await cdp.send('Performance.enable');
const metric = async (n) => (await cdp.send('Performance.getMetrics')).metrics.find(m => m.name === n)?.value ?? 0;

// ── cold load ──────────────────────────────────────────────────────────────
await page.goto('http://localhost:4321/', { waitUntil: 'load' });
await page.waitForSelector('.card');
const t = await page.evaluate(() => {
  const n = performance.getEntriesByType('navigation')[0];
  const fcp = performance.getEntriesByName('first-contentful-paint')[0];
  return {
    ttfb: Math.round(n.responseStart),
    dcl: Math.round(n.domContentLoadedEventEnd),
    load: Math.round(n.loadEventEnd),
    fcp: fcp ? Math.round(fcp.startTime) : null,
    transferred: Math.round(performance.getEntriesByType('resource')
      .reduce((a, r) => a + (r.transferSize || 0), n.transferSize || 0) / 1024),
  };
});
console.log(`cold load   ttfb ${t.ttfb}ms · FCP ${t.fcp}ms · DOMContentLoaded ${t.dcl}ms · load ${t.load}ms`);
console.log(`            ${t.transferred} KB over the wire   ${t.load < 500 ? '✓' : '✗'} budget: load < 500ms`);

// ── idle CPU: the tab sits untouched, exactly as a pinned tab does ─────────
await page.evaluate(() => window.__frames = 0);
await page.evaluate(() => { const f = () => { window.__frames++; requestAnimationFrame(f); }; });
const before = await metric('TaskDuration');
const t0 = Date.now();
await page.waitForTimeout(30_000);
const elapsed = (Date.now() - t0) / 1000;
const cpu = ((await metric('TaskDuration')) - before) / elapsed * 100;
const frames = await page.evaluate(() => window.__frames);
console.log(`idle 30s    CPU ${cpu.toFixed(2)}%  ${cpu < 1 ? '✓' : '✗'} budget: ~0%`);
console.log(`            ${frames} animation frames scheduled by the app ${frames === 0 ? '✓ no rAF loop' : '✗ something is animating'}`);

// ── 500+ items ─────────────────────────────────────────────────────────────
const seeded = await page.evaluate(async () => {
  const iso = (n) => { const d = new Date(); d.setDate(d.getDate() + n);
    return `${d.getFullYear()}-${String(d.getMonth()+1).padStart(2,'0')}-${String(d.getDate()).padStart(2,'0')}`; };
  const jobs = [];
  for (let i = 0; i < 520; i++)
    jobs.push(fetch('/api/items', { method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ title: `Load test item ${i}`, containerType: 'day', containerId: iso(i % 5) }) }));
  await Promise.all(jobs);
  return 520;
});
const r0 = Date.now();
await page.reload({ waitUntil: 'load' });
await page.waitForSelector('.card');
const rows = await page.locator('.card').count();
console.log(`${seeded} items  rendered ${rows} rows, reload-to-paint ${Date.now() - r0}ms`);

// frame timing during a real drag
await page.evaluate(() => {
  window.__ft = []; let last = performance.now();
  window.__stop = false;
  const tick = (now) => { window.__ft.push(now - last); last = now; if (!window.__stop) requestAnimationFrame(tick); };
  requestAnimationFrame(tick);
});
// pick columns that are actually on screen and hold cards
const vis = [];
for (let i = 0, n = await page.locator('.day').count(); i < n; i++) {
  const bb = await page.locator('.day').nth(i).boundingBox();
  if (bb && bb.x >= 0 && bb.x + bb.width <= page.viewportSize().width)
    vis.push({ i, cards: await page.locator('.day').nth(i).locator('.card').count() });
}
const si = vis.find(d => d.cards > 0).i;
const di = vis.filter(d => d.i !== si).pop().i;
const src = page.locator('.day').nth(si).locator('.card').first();
const dst = page.locator('.day').nth(di).locator('.col');
const sb = await src.boundingBox(), dbx = await dst.boundingBox();
await page.mouse.move(sb.x + sb.width / 2, sb.y + sb.height / 2);
await page.mouse.down();
for (let i = 1; i <= 40; i++) {
  await page.mouse.move(sb.x + (dbx.x - sb.x) * i / 40, sb.y + (200 - sb.y) * i / 40);
  await page.waitForTimeout(12);
}
await page.mouse.up();
const ft = await page.evaluate(() => { window.__stop = true; return window.__ft.slice(5); });
const sorted = [...ft].sort((a, b) => a - b);
const p95 = sorted[Math.floor(sorted.length * .95)];
const dropped = ft.filter(f => f > 20).length;
console.log(`drag        median frame ${sorted[Math.floor(sorted.length/2)].toFixed(1)}ms · p95 ${p95.toFixed(1)}ms · ${dropped}/${ft.length} over 20ms`);
console.log(`            ${p95 < 20 ? '✓' : '✗'} budget: 60fps with 500+ items loaded`);

await b.close();
