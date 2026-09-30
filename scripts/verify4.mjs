import { chromium } from 'playwright';
const OUT = process.argv[2];
const b = await chromium.launch();
const page = await b.newPage({ viewport: { width: 1500, height: 940 }, deviceScaleFactor: 1 });
const errs = [];
page.on('pageerror', e => { errs.push('PAGEERROR: ' + e.message); console.log('✗ PAGE ERROR: ' + e.message); });
page.on('console', m => { if (m.type() === 'error') errs.push(m.text()); });
const ok = (n, c, extra = '') => console.log(`${c ? '✓' : '✗'} ${n}${extra ? '  ' + extra : ''}`);
const set = async (o) => {
  await page.evaluate(o => fetch('/api/settings', { method: 'PATCH',
    headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(o) }), o);
  await page.reload({ waitUntil: 'networkidle' });
  await page.waitForSelector('.day');
  await page.waitForTimeout(350);
};

await page.goto('http://localhost:4321/', { waitUntil: 'networkidle' });
await page.waitForSelector('.card');
// a title guaranteed not to fit
await page.evaluate(() => fetch('/api/capture/commit', { method: 'POST',
  headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify({ text: 'a deliberately very long task title that will not fit in one narrow column today' }) }));

// ── columns are fixed width in every mode ────────────────────────────────
const colWidths = async () => page.evaluate(() =>
  [...document.querySelectorAll('.day')].map(d => Math.round(d.getBoundingClientRect().width)));
await set({ 'view.compact': 'false' });
const normal = await colWidths();
await set({ 'view.compact': 'true', 'compact.overflow': 'truncate' });
const trunc = await colWidths();
await set({ 'compact.overflow': 'wrap' });
const wrap = await colWidths();
const uniform = a => new Set(a).size === 1;
ok('columns keep a fixed width in every mode',
   uniform(normal) && uniform(trunc) && uniform(wrap)
   && normal[0] === trunc[0] && trunc[0] === wrap[0],
   `normal ${normal[0]} · truncate ${trunc[0]} · wrap ${wrap[0]}`);

// ── the two compact overflow modes ───────────────────────────────────────
{
  const long = () => page.locator('.card').filter({ hasText: 'deliberately very long' }).first();
  ok('wrap mode wraps rather than clipping',
     await long().locator('.title').evaluate(el => getComputedStyle(el).whiteSpace) === 'normal');

  await set({ 'compact.overflow': 'truncate' });
  const clip = await long().locator('.title').evaluate(el => ({
    ws: getComputedStyle(el).whiteSpace, ov: getComputedStyle(el).textOverflow }));
  ok('truncate mode clips with an ellipsis', clip.ws === 'nowrap' && clip.ov === 'ellipsis');

  const before = await long().evaluate(el => Math.round(el.getBoundingClientRect().height));
  await long().hover();
  await page.waitForTimeout(300);
  const after = await long().evaluate(el => Math.round(el.getBoundingClientRect().height));
  const shown = await long().locator('.title').evaluate(el => getComputedStyle(el).whiteSpace);
  ok('…and shows the whole thing on hover', after > before && shown === 'normal', `${before}px → ${after}px`);
  await page.mouse.move(4, 4);
  await set({ 'view.compact': 'false' });
}

// ── the list tag sits inside the card, right-aligned ─────────────────────
{
  const tag = page.locator('.card .tag').first();
  ok('cards carry a LIST tag', await tag.count() > 0, (await tag.innerText().catch(() => '')).trim());

  const owner = page.locator('.card').filter({ has: page.locator('.tag') }).first();
  const card = await owner.boundingBox();
  const tags = await owner.locator('.tags').boundingBox();
  ok('…inside the card, not stapled over its edge',
     tags.y + tags.height <= card.y + card.height + 1,
     `tags end ${Math.round(tags.y + tags.height)}, card ends ${Math.round(card.y + card.height)}`);

  const meta = await owner.locator('.meta').boundingBox();
  ok('…right-aligned on the metadata row', Math.abs(meta.x + meta.width - (tags.x + tags.width)) < 3,
     `row ends ${Math.round(meta.x + meta.width)}, tags end ${Math.round(tags.x + tags.width)}`);

  // Priority is top-right, tags bottom-right, and both stay inside the card.
  const both = page.locator('.card').filter({ has: page.locator('.tag') })
                   .filter({ has: page.locator('.badges') }).first();
  if (await both.count()) {
    const top = await both.locator('.badges').boundingBox();
    const cardBox = await both.boundingBox();
    ok('priority sits at the top of the card, above the tags',
       top.y >= cardBox.y - .5 && top.y < tags.y,
       `badge@${Math.round(top.y)} card@${Math.round(cardBox.y)}`);
  }

  // The reported bug: a badge that overhangs spills out of a narrow column, and out
  // of the app entirely on the leftmost pane.
  const escaped = await page.evaluate(() => {
    const out = [];
    for (const card of document.querySelectorAll('.card')) {
      const bs = card.querySelector(':scope > .badges');
      if (!bs) continue;
      const c = card.getBoundingClientRect(), b = bs.getBoundingClientRect();
      const col = card.closest('.pinned, .day, .list, .panel');
      const cr = col?.getBoundingClientRect();
      if (b.top < c.top - .5 || b.right > c.right + .5 || b.bottom > c.bottom + .5)
        out.push('card:' + card.querySelector('.title')?.textContent.trim().slice(0, 16));
      if (cr && (b.right > cr.right + .5 || b.left < cr.left - .5))
        out.push('column:' + card.querySelector('.title')?.textContent.trim().slice(0, 16));
    }
    return [...new Set(out)];
  });
  ok('no badge escapes its card or its column', escaped.length === 0, JSON.stringify(escaped));
}

// ── nothing in a row may break across two lines ──────────────────────────
{
  const broken = () => page.evaluate(() => {
    const bad = [];
    for (const meta of document.querySelectorAll('.meta'))
      for (const el of meta.children)
        if (el.getBoundingClientRect().height > 24)
          bad.push(meta.closest('.card')?.querySelector('.title')?.textContent?.trim().slice(0, 20)
                   + ':' + el.className.split(' ')[0]);
    return [...new Set(bad)];
  });
  await set({ 'view.compact': 'false' });
  const n = await broken();
  ok('metadata never wraps inside itself (normal)', n.length === 0, JSON.stringify(n));
  await set({ 'view.compact': 'true' });
  const c = await broken();
  ok('…nor in compact', c.length === 0, JSON.stringify(c));
  await set({ 'view.compact': 'false' });
}

// ── the stylesheet actually reaches the elements ─────────────────────────
// Editing this component by replacing blocks of CSS has silently dropped rules three
// times; each time the markup still rendered and only a screenshot showed it. These
// assert that a handful of load-bearing declarations are really in effect.
{
  const style = (sel, prop) => page.locator(sel).first().evaluate(
    (el, p) => getComputedStyle(el)[p], prop).catch(() => null);

  ok('hover tools are hidden and click-through at rest',
     await style('.card .tools', 'opacity') === '0'
     && await style('.card .tools', 'pointerEvents') === 'none');
  ok('subtask progress cannot break across lines',
     await style('.card .quiet', 'whiteSpace') === 'nowrap');
  ok('the disclosure caret is sized',
     await style('.card .caret', 'width') === '8px');
  ok('tags are pushed to the right of their row',
     await style('.card .tags', 'marginLeft') !== '0px');
  ok('cards carry the neobrutalist border and shadow',
     (await style('.card.brut', 'borderTopWidth')) === '2px'
     && (await style('.card.brut', 'boxShadow') ?? '').includes('px'));
}

// ── the notebook skin ────────────────────────────────────────────────────
{
  const style = (sel, prop) => page.locator(sel).first().evaluate(
    (el, p) => getComputedStyle(el)[p], prop).catch(() => null);

  await set({ 'view.skin': 'notebook' });
  ok('the skin applies to the document root',
     await page.evaluate(() => document.documentElement.dataset.skin) === 'notebook');
  ok('cards lose their border and shadow',
     (await style('.card.brut', 'borderTopWidth')) === '0px'
     && !(await style('.card.brut', 'boxShadow') ?? '').includes('2px 2px'));
  ok('every row sits on a rule',
     (await style('.card.brut', 'borderBottomWidth')) === '1px');
  ok('empty space below the last row stays ruled',
     (await style('.col', 'backgroundImage') ?? '').includes('repeating-linear-gradient'));
  ok('headings are centred, weekday over date',
     (await style('.day .head', 'textAlign')) === 'center'
     && (await style('.day .weekday', 'position')) === 'static');
  ok('checkboxes are round', (await style('.box', 'borderRadius')) === '50%');
  ok('priority is a mark, not a filled staple',
     (await style('.badge', 'backgroundColor')) === 'rgba(0, 0, 0, 0)'
     && (await style('.badge', 'transform')) === 'none');
  ok('metadata is plain text', (await style('.tag', 'backgroundColor')) === 'rgba(0, 0, 0, 0)'
     && (await style('.tag', 'borderTopWidth')) === '0px');
  // The cell shading is the point — a coloured card is still a coloured card here.
  ok('cell shading survives the skin', await page.evaluate(() => {
    const tinted = [...document.querySelectorAll('.card')]
      .find(c => c.style.getPropertyValue('--bg')?.includes('--c-'));
    if (!tinted) return false;
    const bg = getComputedStyle(tinted).backgroundColor;
    return bg !== 'rgba(0, 0, 0, 0)' && bg !== 'rgb(255, 255, 255)';
  }));
  ok('and it is high contrast, not washed out',
     (await page.evaluate(() => getComputedStyle(document.body).color)) === 'rgb(0, 0, 0)');
  ok('it is a separate axis from light/dark — dark notebook still reads',
     await (async () => {
       await page.emulateMedia({ colorScheme: 'dark' });
       await page.waitForTimeout(250);
       const bg = await page.evaluate(() => getComputedStyle(document.body).backgroundColor);
       await page.emulateMedia({ colorScheme: 'light' });
       return bg !== 'rgb(251, 250, 245)';
     })());

  await set({ 'view.skin': 'board' });
  ok('switching back restores the board',
     await page.evaluate(() => !document.documentElement.dataset.skin)
     && (await style('.card.brut', 'boxShadow') ?? '').includes('px'));
}

// ── the floating tray panel ──────────────────────────────────────────────
{
  const panel = page.locator('.panel');
  ok('the tray panel floats bottom-left', await panel.count() === 1);
  ok('it starts collapsed, so it does not cover the board',
     await panel.evaluate(el => el.classList.contains('collapsed')));

  const tabs = await page.locator('.panel .tab .n').allInnerTexts();
  ok('“Saved for later” is one of its tabs', tabs.includes('Saved for later'), JSON.stringify(tabs));
  ok('the Inbox is NOT a tab while it is pinned to its column', !tabs.includes('Inbox'));

  await page.locator('.panel .tab').first().click();
  await page.waitForTimeout(300);
  ok('clicking a tab expands the panel', !(await panel.evaluate(el => el.classList.contains('collapsed'))));

  // move it
  const before = await panel.boundingBox();
  const strip = await page.locator('.panel .tabs').boundingBox();
  await page.mouse.move(strip.x + strip.width - 60, strip.y + strip.height / 2);
  await page.mouse.down();
  await page.mouse.move(strip.x + strip.width - 60 + 160, strip.y + strip.height / 2 - 90, { steps: 18 });
  await page.mouse.up();
  await page.waitForTimeout(250);
  const moved = await panel.boundingBox();
  ok('it can be dragged around', Math.abs(moved.x - before.x) > 100,
     `x ${Math.round(before.x)} → ${Math.round(moved.x)}`);

  // resize it
  const rz = await page.locator('.panel .resize').boundingBox();
  await page.mouse.move(rz.x + rz.width / 2, rz.y + rz.height / 2);
  await page.mouse.down();
  await page.mouse.move(rz.x + 120, rz.y - 80, { steps: 18 });
  await page.mouse.up();
  await page.waitForTimeout(250);
  const sized = await panel.boundingBox();
  ok('it can be resized', sized.width > moved.width + 60 && sized.height > moved.height + 40,
     `${Math.round(moved.width)}×${Math.round(moved.height)} → ${Math.round(sized.width)}×${Math.round(sized.height)}`);

  // add a tab
  await page.locator('.panel .plus').click();
  await page.locator('.panel input.mini').type('Someday');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(700);
  const after = await page.locator('.panel .tab .n').allInnerTexts();
  ok('more tabs can be added, browser-style', after.includes('Someday'), JSON.stringify(after));

  // close it again
  await page.locator('.panel .tab', { hasText: 'Someday' }).locator('.x').click();
  await page.waitForTimeout(700);
  ok('…and closed', !(await page.locator('.panel .tab .n').allInnerTexts()).includes('Someday'));
  ok('built-in tabs have no close button',
     await page.locator('.panel .tab', { hasText: 'Saved for later' }).locator('.x').count() === 0);
}

// ── panes move between the halves and into the panel ─────────────────────
{
  ok('Inbox starts in the top half and Important in the bottom',
     await page.locator('.top .pinned.inbox').count() === 1
     && await page.locator('.bottom .pinned.important').count() === 1);

  // drag Important's heading up into the top half
  const head = page.locator('.bottom .pinned.important .head');
  const topHalf = await page.locator('.top').boundingBox();
  const hb = await head.boundingBox();
  await page.mouse.move(hb.x + hb.width / 2, hb.y + hb.height / 2);
  await page.mouse.down();
  await page.mouse.move(hb.x + hb.width / 2 + 10, hb.y + hb.height / 2 - 10, { steps: 5 });
  await page.mouse.move(topHalf.x + 400, topHalf.y + 200, { steps: 22 });
  await page.mouse.up();
  await page.waitForTimeout(900);
  ok('a pane can be dragged into the other half',
     await page.locator('.top .pinned.important').count() === 1
     && await page.locator('.bottom .pinned.important').count() === 0);

  // and from there into the floating panel's tab strip
  const h2 = await page.locator('.top .pinned.important .head').boundingBox();
  const strip = await page.locator('.panel .tabs').boundingBox();
  await page.mouse.move(h2.x + h2.width / 2, h2.y + h2.height / 2);
  await page.mouse.down();
  await page.mouse.move(h2.x + h2.width / 2 + 10, h2.y + h2.height / 2 + 10, { steps: 5 });
  await page.mouse.move(strip.x + strip.width / 2, strip.y + strip.height / 2, { steps: 22 });
  await page.mouse.up();
  await page.waitForTimeout(900);
  ok('…or into the floating panel as a tab',
     await page.locator('.pinned.important').count() === 0
     && (await page.locator('.panel .tab .n').allInnerTexts()).includes('Important'));

  await set({ 'pane.important.place': 'bottom' });
  ok('and put back where it was', await page.locator('.bottom .pinned.important').count() === 1);

  // panes are colourable, which is what sets them apart from ordinary columns
  await set({ 'pane.inbox.color': 'sky' });
  ok('a pane can be given its own colour',
     await page.locator('.pinned.inbox').evaluate(el => el.classList.contains('tinted'))
     && await page.locator('.pinned.inbox').evaluate(el => getComputedStyle(el).backgroundColor)
        !== await page.locator('.day').first().evaluate(el => getComputedStyle(el).backgroundColor));
  await set({ 'pane.inbox.color': '' });
}

// ── parking a day's task defers it ───────────────────────────────────────
{
  await page.locator('.panel .tab', { hasText: 'Saved for later' }).click();
  await page.waitForTimeout(350);
  // clicking the tab that is already active toggles the panel shut — make sure it is open
  if (await page.locator('.panel.collapsed').count()) {
    await page.locator('.panel .fold').click();
    await page.waitForTimeout(350);
  }
  await page.waitForSelector('.panel .body');
  const src = page.locator('.day.today .card').first();
  const title = (await src.locator('.title').innerText()).trim();
  const body = await page.locator('.panel .body').boundingBox();
  const sb = await src.boundingBox();
  await page.mouse.move(sb.x + sb.width * 0.6, sb.y + sb.height / 2);
  await page.mouse.down();
  await page.mouse.move(sb.x + sb.width * 0.6 + 12, sb.y + sb.height / 2 + 8, { steps: 6 });
  await page.mouse.move(body.x + body.width / 2, body.y + 40, { steps: 24 });
  await page.mouse.up();
  await page.waitForTimeout(900);
  const inTray = await page.locator('.panel .card').filter({ hasText: title }).count();
  const stillOnDay = await page.locator('.day.today .card').filter({ hasText: title }).count();
  ok('dragging a day\'s task into a tray parks it (moves, not copies)',
     inTray === 1 && stillOnDay === 0, `tray=${inTray} day=${stillOnDay}`);
}

// ── the clock seats a card, the hand keeps it ────────────────────────────
{
  await set({ 'order.timeline': 'hand' });
  const mk = (text) => page.evaluate(t => fetch('/api/capture/commit', { method: 'POST',
    headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ text: t }) }), text);
  await mk('zzz early standup td at 8am');
  await mk('zzz late retro td at 6pm');
  await page.reload({ waitUntil: 'networkidle' });
  await page.waitForSelector('.day.today .card');

  const titles = async () => (await page.locator('.day.today .card .title').allInnerTexts())
    .map(t => t.trim()).filter(t => t.startsWith('zzz'));
  const seated = await titles();
  ok('a new timed card is seated by its clock',
     seated.indexOf('zzz early standup') < seated.indexOf('zzz late retro'), seated.join(' | '));

  // drag the 6pm card above the 8am one — the clock says no, the hand says yes
  const src = page.locator('.day.today .card').filter({ hasText: 'zzz late retro' }).first();
  const dst = page.locator('.day.today .card').filter({ hasText: 'zzz early standup' }).first();
  const sb = await src.boundingBox();
  const db_ = await dst.boundingBox();
  await page.mouse.move(sb.x + sb.width * 0.6, sb.y + sb.height / 2);
  await page.mouse.down();
  await page.mouse.move(sb.x + sb.width * 0.6 + 12, sb.y + sb.height / 2 + 8, { steps: 6 });
  await page.mouse.move(db_.x + db_.width / 2, db_.y + 3, { steps: 22 });
  await page.mouse.move(db_.x + db_.width / 2, db_.y + 2, { steps: 4 });
  await page.mouse.up();
  await page.waitForTimeout(900);

  await page.reload({ waitUntil: 'networkidle' });
  await page.waitForSelector('.day.today .card');
  const moved = await titles();
  ok('dragging a timed card above an earlier one sticks across a reload',
     moved.indexOf('zzz late retro') < moved.indexOf('zzz early standup'), moved.join(' | '));

  await set({ 'order.timeline': 'clock' });
  const strict = await titles();
  ok('strict clock mode puts the timetable back',
     strict.indexOf('zzz early standup') < strict.indexOf('zzz late retro'), strict.join(' | '));
  await set({ 'order.timeline': 'hand' });
  const back = await titles();
  ok('switching back restores the hand order (nothing was rewritten)',
     back.indexOf('zzz late retro') < back.indexOf('zzz early standup'), back.join(' | '));
}

// ── latest-only, the day rolling over, and overdue ───────────────────────
{
  const api = (m, path, body) => page.evaluate(([m, path, body]) => fetch('/api' + path, { method: m,
    headers: { 'Content-Type': 'application/json' }, body: body ? JSON.stringify(body) : undefined })
    .then(r => r.status === 204 ? null : r.json()), [m, path, body]);
  const iso = (d) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
  const now = new Date(), yest = new Date(now); yest.setDate(now.getDate() - 1);

  // scheduled today, then flagged Important: under latest-only it shows once
  const it = await api('POST', '/items', { title: 'zzz twice', containerType: 'day', containerId: iso(now) });
  await api('POST', '/placements', { itemId: it.id, containerType: 'important' });
  await set({ 'redundancy.day': 'all', 'redundancy.important': 'all' });
  const both = await page.locator('.card', { hasText: 'zzz twice' }).count();
  await set({ 'redundancy.day': 'latest', 'redundancy.important': 'latest' });
  const inDay = await page.locator('.day .card', { hasText: 'zzz twice' }).count();
  const inImp = await page.locator('.pinned.important .card', { hasText: 'zzz twice' }).count();
  ok('latest-only shows an item once across the days and Important',
     both === 2 && inDay === 0 && inImp === 1, `all=${both} day=${inDay} important=${inImp}`);
  await set({ 'redundancy.day': 'all', 'redundancy.important': 'all' });

  // an unfinished item left on yesterday rolls onto today, marked late
  await api('POST', '/items', { title: 'zzz left behind', containerType: 'day', containerId: iso(yest) });
  await set({ 'rollover.last': '' });
  const rolled = page.locator('.day.today .card.overdue', { hasText: 'zzz left behind' });
  ok('yesterday\'s unfinished item is on today, marked overdue',
     await rolled.count() === 1
     && await page.locator('.day:not(.today) .card', { hasText: 'zzz left behind' }).count() === 0);
  ok('…with a rail and a late chip', await rolled.locator('.late-rail').count() === 1
     && (await rolled.locator('.chip.late').innerText()).startsWith('late'));
  ok('exactly one day is highlighted, and it is today',
     await page.locator('.day.today').count() === 1
     && (await page.locator('.day.today').getAttribute('aria-label')).includes(String(now.getDate())));
}

await page.screenshot({ path: `${OUT}/panel.png` });
console.log(errs.length ? '\nCONSOLE ERRORS:\n' + errs.join('\n') : '\nno console errors');
await b.close();
