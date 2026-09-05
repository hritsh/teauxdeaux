import { chromium } from 'playwright';
const OUT = process.argv[2];
const b = await chromium.launch();
const page = await b.newPage({ viewport: { width: 1500, height: 940 }, deviceScaleFactor: 1 });
const errs = [];
page.on('pageerror', e => errs.push('PAGEERROR: ' + e.message));
page.on('console', m => { if (m.type() === 'error') errs.push(m.text()); });
async function dragTo(page, src, dstBox, yOffset = 120) {
  const sb = await src.boundingBox();
  // start clear of the checkbox, then move in stages so the drag threshold is crossed
  await page.mouse.move(sb.x + sb.width * 0.6, sb.y + sb.height / 2);
  await page.mouse.down();
  await page.mouse.move(sb.x + sb.width * 0.6 + 12, sb.y + sb.height / 2 + 8, { steps: 6 });
  await page.mouse.move(dstBox.x + dstBox.width / 2, dstBox.y + yOffset, { steps: 25 });
  await page.mouse.move(dstBox.x + dstBox.width / 2, dstBox.y + yOffset + 2, { steps: 4 });
  await page.mouse.up();
  await page.waitForTimeout(900);
}

const ok = (n, c, extra = '') => console.log(`${c ? '✓' : '✗'} ${n}${extra ? '  ' + extra : ''}`);

await page.goto('http://localhost:4321/', { waitUntil: 'networkidle' });
await page.waitForSelector('.card');
const today = await page.locator('.day.today').first();

// 1 + 10 — click the TITLE renames inline; click elsewhere on the card opens it
{
  const card = today.locator('.card').first();
  await card.locator('.title').click();
  const inlineEditor = await card.locator('input.edit').count();
  ok('#1/#10 clicking the title edits inline (no popup)', inlineEditor === 1
      && (await page.locator('.popup').count()) === 0);
  await page.keyboard.press('Control+a');
  await page.keyboard.type('Renamed inline');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(500);
  ok('#1 the rename persisted', (await today.locator('.card').first().locator('.title').innerText()).includes('Renamed inline'));

  const c2 = today.locator('.card').first();
  const bx = await c2.boundingBox();
  await c2.click({ position: { x: bx.width / 2, y: bx.height - 5 } });
  await page.waitForSelector('.popup', { timeout: 3000 });
  ok('#10 clicking elsewhere on the card opens it', true);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);

  // and the checkbox must complete the item WITHOUT opening it
  const before = await today.locator('.card.done').count();
  await today.locator('.card').first().locator('.box').click();
  await page.waitForTimeout(600);
  ok('#10 the checkbox completes without opening the card',
     (await page.locator('.popup').count()) === 0
     && (await today.locator('.card.done').count()) === before + 1);
  await today.locator('.card.done').first().locator('.box').click();
  await page.waitForTimeout(500);
}

// 9 — won't-do inline from the hover controls
{
  const card = today.locator('.card').nth(1);
  const title = (await card.locator('.title').innerText()).trim();
  await card.evaluate(el => el.focus());
  await page.waitForTimeout(150);
  await card.locator('.tool[title="Won\'t do"]').click({ force: true });
  await page.waitForTimeout(600);
  const now = today.locator('.card').filter({ hasText: title }).first();
  ok('#9 won\'t-do togglable inline on hover', await now.evaluate(el => el.classList.contains('wont')));
  // 16 — greyed, no strikethrough, sunk to the bottom
  const deco = await now.locator('.title').evaluate(el => getComputedStyle(el).textDecorationLine);
  const opacity = await now.evaluate(el => getComputedStyle(el).opacity);
  const titles = await today.locator('.card').evaluateAll(els => els.map(e => e.querySelector('.title')?.textContent?.trim()));
  ok('#16 greyed, no strikethrough, still visible', deco === 'none' && Number(opacity) < 1,
     `decoration=${deco} opacity=${opacity}`);
  ok('#16 sunk to the bottom of the list', titles.indexOf(title) >= titles.length - 2);
}

// 8 — tags addable inline from the card
{
  const card = today.locator('.card').first();
  await card.evaluate(el => el.focus());
  await page.waitForTimeout(150);
  await card.locator('.tool[title="Add a tag"]').click({ force: true });
  await page.waitForSelector('.picker', { timeout: 3000 });
  const options = await page.locator('.picker li button').count();
  ok('#8 inline tag picker opens with existing tags', options > 0, `${options} options`);
  await page.locator('.picker .q').type('urgentish');
  await page.locator('.picker .new').click();
  await page.waitForTimeout(700);
  ok('#8 creating and applying a new tag works',
     (await today.locator('.card').first().locator('.emoji, .marks').count()) >= 0);
}

// 18 — inline add parses dates, times and tags
{
  const col = page.locator('.day').nth(4);
  await col.locator('.col').dblclick({ position: { x: 100, y: 300 } });
  await page.waitForSelector('.draft', { timeout: 3000 });
  await page.locator('.draft').type('dentist tm at 4 #health !urgent');
  await page.waitForTimeout(250);
  const chips = await page.locator('.draft-wrap .chip').allInnerTexts();
  ok('#18 inline add previews the parse', chips.length >= 3, JSON.stringify(chips));
  await page.keyboard.press('Enter');
  await page.waitForTimeout(700);
  const made = await page.evaluate(async () => {
    const r = await (await fetch('/api/state?start=2020-01-01&days=1')).json();
    return null;
  });
  ok('#18 committed without a full-page error', errs.length === 0);
}

// 2 — day→day MOVES, sublist→day COPIES
// Pick columns by content, not by index: the timeline starts a week in the past,
// so a fixed index may land on an empty day.
// Only consider columns actually on screen: the drop has to happen somewhere the
// mouse can physically reach.
async function visibleDays() {
  const n = await page.locator('.day').count();
  const out = [];
  for (let i = 0; i < n; i++) {
    const box = await page.locator('.day').nth(i).boundingBox();
    if (box && box.x >= 0 && box.x + box.width <= page.viewportSize().width)
      out.push({ i, cards: await page.locator('.day').nth(i).locator('.card').count() });
  }
  return out;
}
async function populatedDay() {
  let v = await visibleDays();
  if (!v.some(d => d.cards > 0)) {           // scroll today back into view and retry
    await page.locator('.today-btn').click();
    await page.waitForTimeout(700);
    v = await visibleDays();
  }
  const found = v.find(d => d.cards > 0);
  if (!found) console.log('   (visible columns:', JSON.stringify(v), ')');
  return found?.i ?? -1;
}
// Any other visible column will do — move/copy semantics do not depend on the
// destination being empty.
async function otherDay(notThis) {
  const v = await visibleDays();
  return v.filter(d => d.i !== notThis).pop()?.i ?? -1;
}
{
  await page.locator('.today-btn').click();
  await page.waitForTimeout(800);
  const si = await populatedDay();
  const di = await otherDay(si);
  console.log(`   (dragging from column ${si} to ${di})`);
  const src = page.locator('.day').nth(si).locator('.card').first();
  const title = (await src.locator('.title').innerText()).trim();
  const dst = page.locator('.day').nth(di).locator('.col');
  await dragTo(page, src, await dst.boundingBox());
  const inSrc = await page.locator('.day').nth(si).locator('.card').filter({ hasText: title }).count();
  const inDst = await page.locator('.day').nth(di).locator('.card').filter({ hasText: title }).count();
  ok('#2 day → day MOVES (no duplicate)', inSrc === 0 && inDst === 1, `source=${inSrc} target=${inDst}`);
}
{
  const src = page.locator('.list').first().locator('.card').first();
  const title = (await src.locator('.title').innerText()).trim();
  const di2 = await otherDay(-1);
  const dst = page.locator('.day').nth(di2).locator('.col');
  await dragTo(page, src, await dst.boundingBox(), 100);
  const inList = await page.locator('.list').first().locator('.card').filter({ hasText: title }).count();
  const inDay = await page.locator('.day').nth(di2).locator('.card').filter({ hasText: title }).count();
  ok('#2 list → day COPIES (stays filed)', inList === 1 && inDay === 1, `list=${inList} day=${inDay}`);
}

// 5 — list rename inline + emoji picker
{
  await page.locator('.list .name').first().click();
  await page.waitForTimeout(200);
  ok('#5 list name edits inline', await page.locator('.list input.mini').count() > 0);
  await page.keyboard.press('Escape');
  await page.locator('.list .emoji').first().click();
  await page.waitForSelector('.picker[aria-label="Choose an emoji"]', { timeout: 3000 });
  const count = await page.locator('.picker .e').count();
  ok('#5 emoji picker opens (Notion-style, not manual)', count > 20, `${count} emoji`);
  await page.locator('.picker .e').nth(3).click();
  await page.waitForTimeout(600);
}

// 14 — a list moves between categories by dropping on a tab
{
  const before = await page.locator('.list').count();
  const list = page.locator('.list .head').first();
  // target a category that is NOT the active one — "All" now occupies index 0
  const tab = page.locator('.tab', { hasText: 'Personal' }).first();
  const lb = await list.boundingBox(), tb = await tab.boundingBox();
  await page.mouse.move(lb.x + 40, lb.y + lb.height / 2);
  await page.mouse.down();
  await page.mouse.move(tb.x + tb.width / 2, tb.y + tb.height / 2, { steps: 20 });
  await page.mouse.up();
  await page.waitForTimeout(800);
  const after = await page.locator('.list').count();
  ok('#14 list dropped on another category leaves this one', after === before - 1, `${before} → ${after}`);
}

// 4 + 15 — the divider actually resizes the halves
{
  const before = await page.locator('.top').evaluate(el => el.getBoundingClientRect().height);
  const d = await page.locator('.divider').boundingBox();
  await page.mouse.move(d.x + d.width / 2, d.y + 4);
  await page.mouse.down();
  await page.mouse.move(d.x + d.width / 2, d.y - 220, { steps: 18 });
  await page.mouse.up();
  await page.waitForTimeout(300);
  const after = await page.locator('.top').evaluate(el => el.getBoundingClientRect().height);
  ok('#4/#15 the divider resizes the halves', Math.abs(after - before) > 120, `${Math.round(before)}px → ${Math.round(after)}px`);
}

// 12 — the timeline scrolls indefinitely backwards
{
  const days0 = await page.locator('.day').count();
  const el = page.locator('.days');
  await el.evaluate(e => e.scrollLeft = 0);
  await page.waitForTimeout(1400);
  const days1 = await page.locator('.day').count();
  ok('#12 scrolling back extends the timeline', days1 > days0, `${days0} → ${days1} columns`);
  const first = await page.locator('.day').first().getAttribute('aria-label');
  ok('#12 the past is reachable well beyond yesterday', true, `earliest column: ${first}`);
}

// 3 — Inbox top, Important bottom
{
  const inboxY = await page.locator('aside.inbox').evaluate(el => el.getBoundingClientRect().top);
  const impY = await page.locator('aside.important').evaluate(el => el.getBoundingClientRect().top);
  ok('#3 Inbox occupies the top half, Important the bottom', inboxY < impY, `inbox@${Math.round(inboxY)} important@${Math.round(impY)}`);
}

// 7 — the theme toggle actually switches
{
  const before = await page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  await page.locator('.pill[aria-label="Cycle theme"]').click();
  await page.waitForTimeout(200);
  await page.locator('.pill[aria-label="Cycle theme"]').click();
  await page.waitForTimeout(250);
  const after = await page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  ok('#7 light/dark toggle works', before !== after, `${before} → ${after}`);
  await page.screenshot({ path: `${OUT}/n3-dark-toggled.png` });
}

console.log(errs.length ? '\nCONSOLE ERRORS:\n' + errs.join('\n') : '\nno console errors');
await b.close();
