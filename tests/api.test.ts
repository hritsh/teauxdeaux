import { describe, expect, test, beforeEach } from 'bun:test';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

process.env.TEAUXDEAUX_DIR = mkdtempSync(join(tmpdir(), 'tdx-'));

const { openDb } = await import('../server/db/index.ts');
const { handleApi, todayISO } = await import('../server/api/router.ts');
const { loadConfig } = await import('../server/lib/config.ts');

let db: any;
// Fixtures use fixed dates that are now in the past. Mark today's rollover as done so
// they stay where they were put; the rollover has its own suite.
beforeEach(() => {
  db = openDb(':memory:');
  db.query("INSERT OR REPLACE INTO setting (key, value) VALUES ('rollover.last', ?)").run(todayISO());
});

async function call(method: string, path: string, body?: unknown) {
  const url = new URL(`http://localhost:4321${path}`);
  const req = new Request(url, {
    method,
    headers: body ? { 'Content-Type': 'application/json' } : undefined,
    body: body ? JSON.stringify(body) : undefined,
  });
  const res = await handleApi(db, req, url);
  if (!res) throw new Error('router did not handle ' + path);
  const text = await res.text();
  return { status: res.status, body: text ? JSON.parse(text) : null };
}

describe('items', () => {
  test('create → read → patch → complete → delete → restore', async () => {
    const c = await call('POST', '/api/items', { title: 'Ship the spike', containerType: 'day', containerId: '2026-09-07' });
    expect(c.status).toBe(201);
    const id = c.body.id;
    expect(c.body.title).toBe('Ship the spike');
    expect(c.body.placements).toHaveLength(1);

    const g = await call('GET', `/api/items/${id}`);
    expect(g.body.id).toBe(id);

    const p = await call('PATCH', `/api/items/${id}`, { title: 'Ship it', is_urgent: true, bg_color: '#ffe9d6' });
    expect(p.body).toMatchObject({ title: 'Ship it', is_urgent: 1, bg_color: '#ffe9d6' });

    const done = await call('POST', `/api/items/${id}/status`, { status: 'done' });
    expect(done.body.status).toBe('done');
    expect(done.body.closed_at).toBeGreaterThan(0);

    await call('DELETE', `/api/items/${id}`);
    expect((await call('GET', `/api/items/${id}`)).body.deleted_at).toBeGreaterThan(0);
    // the row survives, so undo is always possible
    expect(db.query('SELECT COUNT(*) n FROM item').get().n).toBe(1);
    expect(db.query('SELECT COUNT(*) n FROM tombstone').get().n).toBe(1);

    const r = await call('POST', `/api/items/${id}/restore`);
    expect(r.body.deleted_at).toBeNull();
  });

  test("won't-do stays visible but sinks to the bottom", async () => {
    const day = '2026-09-07';
    const { body: skip } = await call('POST', '/api/items', { title: 'skip gym', containerType: 'day', containerId: day });
    const { body: keep } = await call('POST', '/api/items', { title: 'do gym', containerType: 'day', containerId: day });

    const w = await call('POST', `/api/items/${skip.id}/status`, { status: 'wont_do' });
    expect(w.body.status).toBe('wont_do');

    // it does not vanish — it drops below the open work
    const state = await call('GET', `/api/state?start=${day}&days=1`);
    expect(state.body.days[0].rows.map((r: any) => r.itemId)).toEqual([keep.id, skip.id]);
  });

  test("won't-do can still be filtered out entirely", async () => {
    const day = '2026-09-07';
    const { body: skip } = await call('POST', '/api/items', { title: 'skip', containerType: 'day', containerId: day });
    await call('POST', `/api/items/${skip.id}/status`, { status: 'wont_do' });
    await call('PATCH', '/api/settings', { 'wontdo.show': 'false' });
    const state = await call('GET', `/api/state?start=${day}&days=1`);
    expect(state.body.days[0].rows).toHaveLength(0);
  });
});

describe('subtasks', () => {
  test('two levels are allowed, three are refused with a real error', async () => {
    const { body: p } = await call('POST', '/api/items', { title: 'parent' });
    const c = await call('POST', `/api/items/${p.id}/subtask`, { title: 'child' });
    expect(c.status).toBe(201);
    expect(c.body.parent_id).toBe(p.id);

    const g = await call('POST', `/api/items/${c.body.id}/subtask`, { title: 'grandchild' });
    expect(g.status).toBe(422);
    expect(g.body.error).toMatch(/two levels/);
  });

  test('completing a parent leaves children alone unless asked', async () => {
    const { body: p } = await call('POST', '/api/items', { title: 'parent' });
    const { body: c } = await call('POST', `/api/items/${p.id}/subtask`, { title: 'child' });

    await call('POST', `/api/items/${p.id}/status`, { status: 'done' });
    expect((await call('GET', `/api/items/${c.body?.id ?? c.id}`)).body.status).toBe('open');

    await call('POST', `/api/items/${p.id}/status`, { status: 'done', cascadeChildren: true });
    expect((await call('GET', `/api/items/${c.id}`)).body.status).toBe('done');
  });

  test('a subtask carries its own placement and shows there in its own right', async () => {
    const { body: p } = await call('POST', '/api/items', { title: 'parent', containerType: 'day', containerId: '2026-09-07' });
    const { body: c } = await call('POST', `/api/items/${p.id}/subtask`, { title: 'child' });
    await call('POST', '/api/placements', { itemId: c.id, containerType: 'day', containerId: '2026-09-08' });

    const state = await call('GET', '/api/state?start=2026-09-07&days=2');
    expect(state.body.days[0].rows.map((r: any) => r.itemId)).toEqual([p.id]);
    expect(state.body.days[1].rows.map((r: any) => r.itemId)).toEqual([c.id]);
    expect(state.body.childrenByParent[p.id]).toEqual([c.id]);
  });

  test('a child is not drawn twice in a column it shares with its parent', async () => {
    const { body: p } = await call('POST', '/api/items', { title: 'parent', containerType: 'day', containerId: '2026-09-07' });
    const { body: c } = await call('POST', `/api/items/${p.id}/subtask`, { title: 'child' });
    await call('POST', '/api/placements', { itemId: c.id, containerType: 'day', containerId: '2026-09-07' });

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.days[0].rows.map((r: any) => r.itemId)).toEqual([p.id]);
  });
});

describe('drag semantics through the API', () => {
  test('dragging to a day keeps the sublist membership', async () => {
    await call('POST', '/api/categories', { name: 'Work' });
    const cats = (await call('GET', '/api/categories')).body;
    const sl = (await call('POST', '/api/sublists', { categoryId: cats[0].id, name: 'Admin', emoji: '🧾' })).body[0].sublists[0];

    const { body: item } = await call('POST', '/api/items', { title: 'file taxes', sublistId: sl.id });
    await call('POST', '/api/placements', { itemId: item.id, containerType: 'day', containerId: '2026-09-07' });

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.days[0].rows.map((r: any) => r.itemId)).toEqual([item.id]);
    expect(state.body.categories[0].sublists[0].rows.map((r: any) => r.itemId)).toEqual([item.id]);
    // and the emoji follows it everywhere
    expect(state.body.emojiByItem[item.id]).toEqual(['🧾']);
  });

  test('the redundancy setting changes rendering only, never storage', async () => {
    const { body: item } = await call('POST', '/api/items', { title: 'smeared' });
    for (const d of ['2026-09-07', '2026-09-08', '2026-09-09'])
      await call('POST', '/api/placements', { itemId: item.id, containerType: 'day', containerId: d });

    let state = await call('GET', '/api/state?start=2026-09-07&days=3');
    expect(state.body.days.flatMap((d: any) => d.rows)).toHaveLength(3);

    await call('PATCH', '/api/settings', { 'redundancy.day': 'latest' });
    state = await call('GET', '/api/state?start=2026-09-07&days=3');
    expect(state.body.days.flatMap((d: any) => d.rows)).toHaveLength(1);
    expect(db.query('SELECT COUNT(*) n FROM placement').get().n).toBe(3);

    await call('PATCH', '/api/settings', { 'redundancy.day': 'all' });
    state = await call('GET', '/api/state?start=2026-09-07&days=3');
    expect(state.body.days.flatMap((d: any) => d.rows)).toHaveLength(3);
  });

  test('removing one appearance leaves the others', async () => {
    const { body: item } = await call('POST', '/api/items', { title: 'x' });
    const a = (await call('POST', '/api/placements', { itemId: item.id, containerType: 'day', containerId: '2026-09-07' })).body;
    await call('POST', '/api/placements', { itemId: item.id, containerType: 'important' });
    await call('DELETE', `/api/placements/${a.id}`);

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.days[0].rows).toHaveLength(0);
    expect(state.body.important.rows).toHaveLength(1);
  });
});

describe('ingest', () => {
  test('rejects a wrong secret', async () => {
    const r = await call('POST', '/api/ingest', { text: 'hi' });
    expect(r.status).toBe(401);
  });

  test('accepts the shared secret and runs the same parse as ⌘K', async () => {
    const secret = loadConfig().ingest.secret;
    const url = new URL('http://localhost:4321/api/ingest');
    const res = await handleApi(db, new Request(url, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'x-teauxdeaux-secret': secret },
      body: JSON.stringify({ text: 'Call the bank tomorrow at 4pm #finance !urgent', source: 'raycast', ai: false }),
    }), url);
    const item = await res!.json() as any;

    expect(res!.status).toBe(201);
    expect(item.title).toBe('Call the bank');
    expect(item.due_time).toBe('16:00');
    expect(item.is_urgent).toBe(1);
    expect(item.placements.some((p: any) => p.container_type === 'day')).toBe(true);
    // the #finance tag became a sublist, so the item is filed as well as dated
    expect(item.placements.some((p: any) => p.container_type === 'sublist')).toBe(true);
  });

  test('an undated but important capture lands in Important', async () => {
    const secret = loadConfig().ingest.secret;
    const url = new URL('http://localhost:4321/api/ingest');
    const res = await handleApi(db, new Request(url, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'x-teauxdeaux-secret': secret },
      body: JSON.stringify({ text: 'rethink the sync design !important', ai: false }),
    }), url);
    const item = await res!.json() as any;
    expect(item.placements.map((p: any) => p.container_type)).toContain('important');
  });
});

describe('reminders', () => {
  test('scheduling, snoozing and history chain', async () => {
    const { body: item } = await call('POST', '/api/items', { title: 'poke me' });
    const at = Date.now() + 3600_000;
    const { body: r1 } = await call('POST', '/api/reminders', { itemId: item.id, fireAt: at });
    const { body: r2 } = await call('POST', `/api/reminders/${r1.id}/snooze`, { fireAt: at + 3600_000 });

    const hist = (await call('GET', `/api/items/${item.id}`)).body.reminders;
    expect(hist).toHaveLength(2);
    expect(hist[1].snooze_of).toBe(r1.id);
    expect(hist[0].dismissed_at).toBeGreaterThan(0);
  });
});

describe('health', () => {
  test('reports what is wired up', async () => {
    const r = await call('GET', '/api/health');
    expect(r.body).toMatchObject({ ok: true, ai: false, sync: false });
  });
});

describe('every capture gets a home', () => {
  const commit = (text: string) => call('POST', '/api/capture/commit', { text });

  test('a dated capture lands on its day', async () => {
    const { body } = await commit('ship it dec 25');
    expect(body.placements.map((p: any) => [p.container_type, p.container_id]))
      .toContainEqual(['day', body.due_date]);
  });

  test('a flagged but undated capture lands in Important', async () => {
    const { body } = await commit('rethink the model !important');
    expect(body.placements.map((p: any) => p.container_type)).toContain('important');
  });

  test('a filed but undated capture lives in its list and needs no day', async () => {
    const { body } = await commit('finish the Pynchon @Reading');
    const types = body.placements.map((p: any) => p.container_type);
    expect(types).toContain('sublist');
    expect(types).not.toContain('day');
  });

  // The failure this app exists to fix: something saved that is never seen again.
  test('a bare capture with no date, list or flag still lands somewhere visible', async () => {
    const { body } = await commit('think about the thing');
    expect(body.placements.length).toBeGreaterThan(0);
    expect(body.placements.map((p: any) => p.container_type)).toContain('inbox');
  });

  test('no capture can ever end up with zero placements', async () => {
    for (const text of ['a', 'buy milk', 'x !urgent', 'read #books', 'call mum tomorrow',
                        'this evening', 'something at 4pm']) {
      const { body } = await commit(text);
      expect({ text, n: body.placements.length }).toMatchObject({ text });
      expect(body.placements.length).toBeGreaterThan(0);
    }
  });

  test('⌘K and /api/ingest produce the same placement for the same text', async () => {
    const secret = loadConfig().ingest.secret;
    const text = 'draft the release notes friday #shipping';
    const viaK = (await commit(text)).body;

    const u = new URL('http://localhost:4321/api/ingest');
    const res = await handleApi(db, new Request(u, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'x-teauxdeaux-secret': secret },
      body: JSON.stringify({ text, ai: false }),
    }), u);
    const viaIngest = await res!.json() as any;

    const shape = (i: any) => i.placements.map((p: any) => p.container_type).sort();
    expect(shape(viaIngest)).toEqual(shape(viaK));
    expect(viaIngest.title).toBe(viaK.title);
    expect(viaIngest.due_date).toBe(viaK.due_date);
  });
});

describe('drag semantics: copy across kinds, move within a kind', () => {
  const drag = (itemId: string, to: any, from: any) =>
    call('POST', '/api/placements', { itemId, ...to, from });

  test('day to day MOVES — it is not due on two days', async () => {
    const { body: item } = await call('POST', '/api/items', {
      title: 'ship it', containerType: 'day', containerId: '2026-09-07' });

    await drag(item.id, { containerType: 'day', containerId: '2026-09-09' },
                        { containerType: 'day', containerId: '2026-09-07' });

    const d = (await call('GET', `/api/items/${item.id}`)).body;
    const days = d.placements.filter((p: any) => p.container_type === 'day');
    expect(days).toHaveLength(1);
    expect(days[0].container_id).toBe('2026-09-09');
    expect(d.due_date).toBe('2026-09-09');
  });

  test('sublist to sublist MOVES — it does not live in two categories', async () => {
    await call('POST', '/api/categories', { name: 'Work' });
    const cats = (await call('GET', '/api/categories')).body;
    await call('POST', '/api/sublists', { categoryId: cats[0].id, name: 'Admin' });
    await call('POST', '/api/sublists', { categoryId: cats[0].id, name: 'Shipping' });
    const [admin, shipping] = (await call('GET', '/api/categories')).body[0].sublists;

    const { body: item } = await call('POST', '/api/items', { title: 'file it', sublistId: admin.id });
    await drag(item.id, { containerType: 'sublist', containerId: shipping.id },
                        { containerType: 'sublist', containerId: admin.id });

    const subs = (await call('GET', `/api/items/${item.id}`)).body
      .placements.filter((p: any) => p.container_type === 'sublist');
    expect(subs).toHaveLength(1);
    expect(subs[0].container_id).toBe(shipping.id);
  });

  test('sublist to day COPIES — filing it and scheduling it are different claims', async () => {
    await call('POST', '/api/categories', { name: 'Personal' });
    const cat = (await call('GET', '/api/categories')).body[0];
    await call('POST', '/api/sublists', { categoryId: cat.id, name: 'Reading' });
    const sl = (await call('GET', '/api/categories')).body[0].sublists[0];

    const { body: item } = await call('POST', '/api/items', { title: 'chapter 3', sublistId: sl.id });
    await drag(item.id, { containerType: 'day', containerId: '2026-09-08' },
                        { containerType: 'sublist', containerId: sl.id });

    const types = (await call('GET', `/api/items/${item.id}`)).body
      .placements.map((p: any) => p.container_type).sort();
    expect(types).toEqual(['day', 'sublist']);
  });

  test('day into Important COPIES — it stays on its day', async () => {
    const { body: item } = await call('POST', '/api/items', {
      title: 'the big one', containerType: 'day', containerId: '2026-09-07' });
    await drag(item.id, { containerType: 'important', containerId: null },
                        { containerType: 'day', containerId: '2026-09-07' });

    const types = (await call('GET', `/api/items/${item.id}`)).body
      .placements.map((p: any) => p.container_type).sort();
    expect(types).toEqual(['day', 'important']);
  });

  test('dropping back into the same container is a reorder, not a duplicate', async () => {
    const { body: a } = await call('POST', '/api/items', { title: 'a', containerType: 'day', containerId: '2026-09-07' });
    const { body: b } = await call('POST', '/api/items', { title: 'b', containerType: 'day', containerId: '2026-09-07' });
    const bp = b.placements[0].id;

    await call('POST', '/api/placements', {
      itemId: a.id, containerType: 'day', containerId: '2026-09-07',
      beforeId: bp, afterId: null, from: { containerType: 'day', containerId: '2026-09-07' } });

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.days[0].rows.map((r: any) => r.itemId)).toEqual([b.id, a.id]);
    expect(db.query('SELECT COUNT(*) n FROM placement').get().n).toBe(2);
  });
});

describe('the clock seats a card; the hand keeps it', () => {
  const day = '2026-09-07';
  const order = async () => {
    const state = await call('GET', `/api/state?start=${day}&days=1`);
    return state.body.days[0].rows.map((r: any) => state.body.items[r.itemId].title);
  };
  const mk = (title: string, extra: any = {}) =>
    call('POST', '/api/items', { title, containerType: 'day', containerId: day, ...extra });

  test('a drag sticks even when it contradicts the clock', async () => {
    const { body: nine } = await mk('nine am', { due_time: '09:00' });
    const { body: four } = await mk('four pm', { due_time: '16:00' });
    expect(await order()).toEqual(['nine am', 'four pm']);

    // four pm above nine am — nonsense to a timetable, ordinary to a person
    await call('POST', '/api/placements', {
      itemId: four.id, containerType: 'day', containerId: day,
      beforeId: null, afterId: nine.placements[0].id,
      from: { containerType: 'day', containerId: day } });

    expect(await order()).toEqual(['four pm', 'nine am']);
  });

  test('an untimed card can be dragged above a timed one', async () => {
    const { body: timed } = await mk('nine am', { due_time: '09:00' });
    const { body: loose } = await mk('whenever');
    await call('POST', '/api/placements', {
      itemId: loose.id, containerType: 'day', containerId: day,
      beforeId: null, afterId: timed.placements[0].id,
      from: { containerType: 'day', containerId: day } });

    expect(await order()).toEqual(['whenever', 'nine am']);
  });

  test('changing the time re-seats the card', async () => {
    await mk('nine am', { due_time: '09:00' });
    await mk('noon', { due_time: '12:00' });
    const { body: late } = await mk('five pm', { due_time: '17:00' });
    expect(await order()).toEqual(['nine am', 'noon', 'five pm']);

    await call('PATCH', `/api/items/${late.id}`, { due_time: '10:00' });
    expect(await order()).toEqual(['nine am', 'five pm', 'noon']);
  });

  test('strict mode pins timed cards to the clock, and a drag cannot move them', async () => {
    await call('PATCH', '/api/settings', { 'order.timeline': 'clock' });
    const { body: nine } = await mk('nine am', { due_time: '09:00' });
    const { body: four } = await mk('four pm', { due_time: '16:00' });

    await call('POST', '/api/placements', {
      itemId: four.id, containerType: 'day', containerId: day,
      beforeId: null, afterId: nine.placements[0].id,
      from: { containerType: 'day', containerId: day } });

    expect(await order()).toEqual(['nine am', 'four pm']);
  });

  test('a hand-ordered column still seats a new card by its clock', async () => {
    const { body: nine } = await mk('nine am', { due_time: '09:00' });
    const { body: six } = await mk('six pm', { due_time: '18:00' });
    // pull six pm to the top by hand
    await call('POST', '/api/placements', {
      itemId: six.id, containerType: 'day', containerId: day,
      beforeId: null, afterId: nine.placements[0].id,
      from: { containerType: 'day', containerId: day } });
    expect(await order()).toEqual(['six pm', 'nine am']);

    // noon lands above the first card later than it — six pm — not in clock order
    await mk('noon', { due_time: '12:00' });
    expect(await order()).toEqual(['noon', 'six pm', 'nine am']);
  });
});

describe('a day reads chronologically', () => {
  test('times sort by the clock, dayparts by their part of the day, untimed last', async () => {
    const day = '2026-09-07';
    const mk = (title: string, extra: any) =>
      call('POST', '/api/items', { title, containerType: 'day', containerId: day, ...extra });

    await mk('whenever', {});
    await mk('evening thing', { daypart: 'evening' });
    await mk('nine am', { due_time: '09:00' });
    await mk('morning thing', { daypart: 'morning' });
    await mk('four pm', { due_time: '16:00' });

    const state = await call('GET', `/api/state?start=${day}&days=1`);
    const titles = state.body.days[0].rows.map((r: any) => state.body.items[r.itemId].title);
    expect(titles).toEqual(['nine am', 'morning thing', 'four pm', 'evening thing', 'whenever']);
  });

  test('completed and won\'t-do sink below the schedule', async () => {
    const day = '2026-09-07';
    const { body: open } = await call('POST', '/api/items', { title: 'open', containerType: 'day', containerId: day, due_time: '23:00' });
    const { body: done } = await call('POST', '/api/items', { title: 'done', containerType: 'day', containerId: day, due_time: '01:00' });
    const { body: skip } = await call('POST', '/api/items', { title: 'skip', containerType: 'day', containerId: day, due_time: '02:00' });
    await call('POST', `/api/items/${done.id}/status`, { status: 'done' });
    await call('POST', `/api/items/${skip.id}/status`, { status: 'wont_do' });

    const state = await call('GET', `/api/state?start=${day}&days=1`);
    // an early completed item still sits below a late open one
    expect(state.body.days[0].rows.map((r: any) => r.itemId)).toEqual([open.id, done.id, skip.id]);
  });
});
