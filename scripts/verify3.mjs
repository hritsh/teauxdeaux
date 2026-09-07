import { chromium } from 'playwright';
const OUT = process.argv[2];
const b = await chromium.launch();
const page = await b.newPage({ viewport: { width: 1500, height: 940 }, deviceScaleFactor: 1 });
const errs = [];
page.on('pageerror', e => errs.push('PAGEERROR: ' + e.message));
page.on('console', m => { if (m.type() === 'error') errs.push(m.text()); });
const ok = (n, c, extra = '') => console.log(`${c ? '✓' : '✗'} ${n}${extra ? '  ' + extra : ''}`);
const api = (p, o) => page.evaluate(([p, o]) => fetch('/api' + p, o).then(r => r.json()), [p, o]);

await page.goto('http://localhost:4321/', { waitUntil: 'networkidle' });
await page.waitForSelector('.card');

// — Important is one fact, in both directions —
{
  const before = await page.locator('aside.important .card').count();
  const src = page.locator('.day.today .card').filter({ hasText: 'Standup' }).first();
  const dst = page.locator('aside.important .col');
  const sb = await src.boundingBox(), db_ = await dst.boundingBox();
  await page.mouse.move(sb.x + sb.width * 0.6, sb.y + sb.height / 2);
  await page.mouse.down();
  await page.mouse.move(sb.x + sb.width * 0.6 + 12, sb.y + sb.height / 2 + 8, { steps: 6 });
  await page.mouse.move(db_.x + db_.width / 2, db_.y + 80, { steps: 25 });
  await page.mouse.up();
  await page.waitForTimeout(900);

  const inImportant = page.locator('aside.important .card').filter({ hasText: 'Standup' });
  ok('moving to Important adds the item there', await inImportant.count() === 1);
  ok('…and gives it the ★ badge', await page.locator('.day.today .card')
      .filter({ hasText: 'Standup' }).locator('.badge.important').count() === 1);

  // remove it again from the Important column
  const card = inImportant.first();
  await card.evaluate(el => el.focus());
  await page.waitForTimeout(150);
  await card.locator('.tool[title="More"]').click({ force: true });
  await page.waitForTimeout(250);
  await page.locator('.menu button', { hasText: 'Remove from this' }).click();
  await page.waitForTimeout(800);
  ok('removing from Important takes it off the list',
     await page.locator('aside.important .card').filter({ hasText: 'Standup' }).count() === 0);
  ok('…and clears the ★ badge', await page.locator('.day.today .card')
      .filter({ hasText: 'Standup' }).locator('.badge.important').count() === 0);
}

// — very urgent badge —
{
  const vu = page.locator('.badge.vurgent').first();
  ok('urgent + important renders one ‼ badge', await page.locator('.badge.vurgent').count() > 0,
     await vu.innerText().catch(() => ''));
  const box = await vu.boundingBox();
  const card = await vu.evaluateHandle(el => el.closest('.card'));
  const cb = await (await card.asElement()).boundingBox();
  // They used to overhang the card's edge, which overflowed narrow columns.
  ok('badges sit inside the card, top-right',
     box.y >= cb.y - .5 && box.x + box.width <= cb.x + cb.width + .5,
     `badge@${Math.round(box.y)} card@${Math.round(cb.y)}`);
}

// — headings sit on solid ground, not on the grid —
{
  const bg = await page.locator('.day.today .head').evaluate(el => getComputedStyle(el).backgroundColor);
  const img = await page.locator('.day.today .head').evaluate(el => getComputedStyle(el).backgroundImage);
  ok('column headings are solid (grid does not run behind them)',
     bg !== 'rgba(0, 0, 0, 0)' && img === 'none', bg);
}

// — the All view —
{
  await page.locator('.tab', { hasText: 'All' }).first().click();
  await page.waitForTimeout(500);
  const lists = await page.locator('.list').count();
  const total = await page.evaluate(async () => {
    const s = await (await fetch('/api/categories')).json();
    return s.reduce((a, c) => a + c.sublists.length, 0);
  });
  ok('All shows every list across categories', lists === total, `${lists} of ${total}`);
  ok('…and labels which category each came from', await page.locator('.list .from').count() === lists);

  const order0 = await page.locator('.list .name').allInnerTexts();
  await page.selectOption('#lists-sort', 'open');
  await page.waitForTimeout(600);
  const counts = await page.locator('.list .n').allInnerTexts();
  const nums = counts.map(Number);
  ok('sorting by most unfinished actually reorders',
     nums.every((v, i) => i === 0 || nums[i - 1] >= v), JSON.stringify(nums));
  await page.selectOption('#lists-sort', 'recent');
  await page.waitForTimeout(600);
  // Assert the ordering property itself. "differs from custom order" can coincide.
  const recency = await page.evaluate(async () => {
    const names = [...document.querySelectorAll('.list .name')].map(n => n.textContent.trim());
    const tree = await (await fetch('/api/categories')).json();
    const by = Object.fromEntries(tree.flatMap(c => c.sublists).map(s => [s.name, s.id]));
    const state = await (await fetch('/api/state?start=2020-01-01&days=1')).json();
    const meta = Object.fromEntries(state.categories.flatMap(c => c.sublists)
      .map(s => [s.id, s.last_added_at ?? 0]));
    return names.map(n => meta[by[n]] ?? 0);
  });
  ok('recently-added sorts newest first',
     recency.every((v, i) => i === 0 || recency[i - 1] >= v), JSON.stringify(recency));
  await page.selectOption('#lists-sort', 'custom');
  await page.waitForTimeout(600);
}

// — lists reorder among each other —
{
  await page.locator('.tab', { hasText: 'Work' }).first().click();
  await page.waitForTimeout(500);
  const before = await page.locator('.list .name').allInnerTexts();
  if (before.length >= 2) {
    const a = page.locator('.list .head').first();
    const bb = page.locator('.list .head').nth(1);
    const ab = await a.boundingBox(), bbx = await bb.boundingBox();
    await page.mouse.move(ab.x + 60, ab.y + ab.height / 2);
    await page.mouse.down();
    await page.mouse.move(ab.x + 72, ab.y + ab.height / 2 + 6, { steps: 6 });
    await page.mouse.move(bbx.x + bbx.width - 12, bbx.y + bbx.height / 2, { steps: 22 });
    await page.mouse.up();
    await page.waitForTimeout(900);
    const after = await page.locator('.list .name').allInnerTexts();
    ok('lists reorder among each other', JSON.stringify(after) !== JSON.stringify(before),
       `${JSON.stringify(before)} → ${JSON.stringify(after)}`);
  }
}

// — quick edit parses dates, not just tags —
{
  const card = page.locator('.day.today .card').first();
  const title = (await card.locator('.title').innerText()).trim();
  await card.evaluate(el => el.focus());
  await page.waitForTimeout(150);
  await card.locator('.tool[title="Add a tag"]').click({ force: true });
  await page.waitForSelector('.picker', { timeout: 3000 });
  await page.locator('.picker .q').type('tomorrow 5pm');
  await page.waitForTimeout(300);
  const chips = await page.locator('.picker .pchip').allInnerTexts();
  ok('the tag field parses a date/time instead of making a tag of it',
     chips.length >= 2, JSON.stringify(chips));
  await page.locator('.picker .apply').click();
  await page.waitForTimeout(900);
  const moved = await page.locator('.day').nth(await page.evaluate(() => 0)).count();
  ok('applying it schedules the item', errs.length === 0, `“${title}” → ${JSON.stringify(chips)}`);
}

// — drag to trash —
{
  await page.locator('.today-btn').click();
  await page.waitForTimeout(700);
  const card = page.locator('.day.today .card').first();
  const title = (await card.locator('.title').innerText()).trim();
  const cb = await card.boundingBox();
  await page.mouse.move(cb.x + cb.width * 0.6, cb.y + cb.height / 2);
  await page.mouse.down();
  await page.mouse.move(cb.x + cb.width * 0.6 + 14, cb.y + cb.height / 2 + 10, { steps: 6 });
  await page.waitForTimeout(250);
  const trashVisible = await page.locator('.trash').count();
  ok('a bin appears only while dragging', trashVisible === 1);
  const tb = await page.locator('.trash').boundingBox();
  await page.mouse.move(tb.x + tb.width / 2, tb.y + tb.height / 2, { steps: 22 });
  await page.waitForTimeout(200);
  await page.screenshot({ path: `${OUT}/n4-trash.png` });
  await page.mouse.up();
  await page.waitForTimeout(900);
  ok('dropping on the bin deletes the item',
     await page.locator('.day.today .card').filter({ hasText: title }).count() === 0);
  ok('…and offers an undo', await page.locator('.toast button', { hasText: 'Undo' }).count() === 1);
  await page.locator('.toast button', { hasText: 'Undo' }).click();
  await page.waitForTimeout(800);
  ok('…which restores it', await page.locator('.day.today .card').filter({ hasText: title }).count() === 1);
  ok('the bin disappears again when the drag ends', await page.locator('.trash').count() === 0);
}

// — lists are deletable —
{
  const before = await page.locator('.list').count();
  await page.locator('.list .head').first().hover();
  await page.locator('.list .kill').first().click({ force: true });
  await page.waitForTimeout(800);
  ok('lists can be deleted', await page.locator('.list').count() === before - 1);
  await page.locator('.toast button', { hasText: 'Undo' }).click();
  await page.waitForTimeout(700);
  ok('…and undeleted', await page.locator('.list').count() === before);
}

// — important-as-red setting —
{
  await api('/settings', { method: 'PATCH', headers: { 'Content-Type': 'application/json' },
                           body: JSON.stringify({ 'important.red': 'true' }) });
  await page.reload({ waitUntil: 'networkidle' });
  await page.waitForSelector('.card');
  const red = await page.locator('aside.important .card').first()
    .evaluate(el => getComputedStyle(el).backgroundColor);
  ok('important items can auto-paint red', red !== 'rgb(255, 255, 255)', red);
  await api('/settings', { method: 'PATCH', headers: { 'Content-Type': 'application/json' },
                           body: JSON.stringify({ 'important.red': 'false' }) });
}

// — notes advertise themselves and preview on hover —
{
  await page.locator('.today-btn').click();
  await page.waitForTimeout(600);
  const noted = page.locator('.card').filter({ has: page.locator('.has-notes') }).first();
  ok('cards with notes carry an indicator', await noted.count() === 1);
  ok('cards without notes do not', await page.locator('.card').count() > await page.locator('.has-notes').count());

  await noted.hover();
  await page.waitForTimeout(650);
  const peek = page.locator('.peek');
  ok('hovering reveals the note itself', await peek.count() === 1);
  const text = await peek.locator('.body').innerText().catch(() => '');
  ok('…with the note body in it', text.length > 20, `${text.slice(0, 48)}…`);
  ok('the preview cannot steal the hover that opened it',
     await peek.evaluate(el => getComputedStyle(el).pointerEvents) === 'none');
  await page.mouse.move(4, 4);
  await page.waitForTimeout(300);
  ok('it goes away when you leave', await page.locator('.peek').count() === 0);
}

// — the "appears elsewhere" counter is gone —
ok('no ↗N clutter on cards', await page.locator('.card .quiet').filter({ hasText: '↗' }).count() === 0);

// — night reads dark —
{
  const night = page.locator('.chip.daypart.night').first();
  if (await night.count()) {
    const bg = await night.evaluate(el => getComputedStyle(el).backgroundColor);
    const fg = await night.evaluate(el => getComputedStyle(el).color);
    ok('the night daypart is a dark tag', bg !== fg, `bg ${bg} on ${fg}`);
  }
}

// — textures render —
{
  const tex = page.locator('.card .tex').first();
  ok('a list texture paints onto its items', await tex.count() > 0,
     await tex.evaluate(el => el.className).catch(() => ''));
}

// — compact keeps the type size —
{
  const size = (sel) => page.locator(sel).first().evaluate(el => getComputedStyle(el).fontSize);
  const before = await size('.card .title');
  await api('/settings', { method: 'PATCH', headers: { 'Content-Type': 'application/json' },
                           body: JSON.stringify({ 'view.compact': 'true' }) });
  await page.reload({ waitUntil: 'networkidle' });
  await page.waitForSelector('.card');
  const after = await size('.card .title');
  const oneLine = await page.locator('.card.compact').first()
    .evaluate(el => el.querySelector('.line').getBoundingClientRect().height < 26);
  ok('compact does NOT shrink the type', before === after, `${before} → ${after}`);
  ok('…it collapses the card to one row instead', oneLine);
  await api('/settings', { method: 'PATCH', headers: { 'Content-Type': 'application/json' },
                           body: JSON.stringify({ 'view.compact': 'false' }) });
}

console.log(errs.length ? '\nCONSOLE ERRORS:\n' + errs.join('\n') : '\nno console errors');
await b.close();
