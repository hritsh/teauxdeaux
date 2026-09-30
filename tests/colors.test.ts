import { describe, expect, test, beforeEach } from 'bun:test';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

process.env.TEAUXDEAUX_DIR = mkdtempSync(join(tmpdir(), 'tdx-col-'));
const { openDb } = await import('../server/db/index.ts');
const { todayISO } = await import('../server/lib/rollover.ts');
const { handleApi } = await import('../server/api/router.ts');

let db: any;
// Fixtures use fixed dates that are now in the past. Mark today's rollover as done so
// they stay where they were put; the rollover has its own suite.
beforeEach(() => {
  db = openDb(':memory:');
  db.query("INSERT OR REPLACE INTO setting (key, value) VALUES ('rollover.last', ?)").run(todayISO());
});

async function call(method: string, path: string, body?: unknown) {
  const url = new URL(`http://localhost:4321${path}`);
  const res = await handleApi(db, new Request(url, {
    method,
    headers: body ? { 'Content-Type': 'application/json' } : undefined,
    body: body ? JSON.stringify(body) : undefined,
  }), url);
  const text = await res!.text();
  return { status: res!.status, body: text ? JSON.parse(text) : null };
}

async function scaffold() {
  await call('POST', '/api/categories', { name: 'Work' });
  const cat = (await call('GET', '/api/categories')).body[0];
  await call('PATCH', `/api/categories/${cat.id}`, { color: 'sky' });
  await call('POST', '/api/sublists', { categoryId: cat.id, name: 'Admin', color: 'amber' });
  const sl = (await call('GET', '/api/categories')).body[0].sublists[0];
  return { cat, sl };
}

describe('a list colours its items', () => {
  test('items filed in a coloured list inherit that colour', async () => {
    const { sl } = await scaffold();
    const { body: item } = await call('POST', '/api/items', { title: 'file taxes', sublistId: sl.id });
    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.listColorByItem[item.id]).toBe('amber');
  });

  test('the colour follows the item onto the timeline too', async () => {
    const { sl } = await scaffold();
    const { body: item } = await call('POST', '/api/items', { title: 'x', sublistId: sl.id });
    await call('POST', '/api/placements', { itemId: item.id, containerType: 'day', containerId: '2026-09-07' });
    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.days[0].rows.map((r: any) => r.itemId)).toContain(item.id);
    expect(state.body.listColorByItem[item.id]).toBe('amber');
  });

  test('an uncoloured list contributes nothing', async () => {
    const { cat } = await scaffold();
    await call('POST', '/api/sublists', { categoryId: cat.id, name: 'Plain' });
    const plain = (await call('GET', '/api/categories')).body[0].sublists.find((s: any) => s.name === 'Plain');
    const { body: item } = await call('POST', '/api/items', { title: 'x', sublistId: plain.id });
    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.listColorByItem[item.id]).toBeUndefined();
  });

  test('filed in two coloured lists, the most recently filed one wins', async () => {
    const { cat, sl } = await scaffold();
    await call('POST', '/api/sublists', { categoryId: cat.id, name: 'Studio', color: 'violet' });
    const studio = (await call('GET', '/api/categories')).body[0].sublists.find((s: any) => s.name === 'Studio');

    const { body: item } = await call('POST', '/api/items', { title: 'x', sublistId: sl.id });
    await call('POST', '/api/placements', { itemId: item.id, containerType: 'sublist', containerId: studio.id });

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.listColorByItem[item.id]).toBe('violet');
  });

  test('a category colour is carried, but never applied to items', async () => {
    const { sl } = await scaffold();
    const { body: item } = await call('POST', '/api/items', { title: 'x', sublistId: sl.id });
    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.categories[0].color).toBe('sky');
    // the item takes the LIST's colour, not the category's
    expect(state.body.listColorByItem[item.id]).toBe('amber');
  });
});

describe('lists carry their own metadata', () => {
  test('open_count and last_added_at drive the All view sorts', async () => {
    const { sl } = await scaffold();
    const { body: a } = await call('POST', '/api/items', { title: 'a', sublistId: sl.id });
    await call('POST', '/api/items', { title: 'b', sublistId: sl.id });
    await call('POST', `/api/items/${a.id}/status`, { status: 'done' });

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    const list = state.body.categories[0].sublists[0];
    expect(list.open_count).toBe(1);          // the done one does not count
    expect(list.last_added_at).toBeGreaterThan(0);
  });
});

describe('list ordering and lifecycle', () => {
  test('lists reorder among each other', async () => {
    const { cat } = await scaffold();
    await call('POST', '/api/sublists', { categoryId: cat.id, name: 'Second' });
    let subs = (await call('GET', '/api/categories')).body[0].sublists;
    expect(subs.map((s: any) => s.name)).toEqual(['Admin', 'Second']);

    await call('PATCH', `/api/sublists/${subs[1].id}`, { beforeId: null, afterId: subs[0].id });
    subs = (await call('GET', '/api/categories')).body[0].sublists;
    expect(subs.map((s: any) => s.name)).toEqual(['Second', 'Admin']);
  });

  test('lists move between categories', async () => {
    const { cat, sl } = await scaffold();
    await call('POST', '/api/categories', { name: 'Personal' });
    const other = (await call('GET', '/api/categories')).body.find((c: any) => c.name === 'Personal');

    await call('PATCH', `/api/sublists/${sl.id}`, { categoryId: other.id });
    const tree = (await call('GET', '/api/categories')).body;
    expect(tree.find((c: any) => c.id === cat.id).sublists).toHaveLength(0);
    expect(tree.find((c: any) => c.id === other.id).sublists.map((s: any) => s.name)).toEqual(['Admin']);
  });

  test('deleting a list is soft and reversible', async () => {
    const { sl } = await scaffold();
    await call('DELETE', `/api/sublists/${sl.id}`);
    expect((await call('GET', '/api/categories')).body[0].sublists).toHaveLength(0);

    await call('PATCH', `/api/sublists/${sl.id}`, { restore: true });
    expect((await call('GET', '/api/categories')).body[0].sublists).toHaveLength(1);
  });

  test('deleting a list does not delete the items filed in it', async () => {
    const { sl } = await scaffold();
    const { body: item } = await call('POST', '/api/items', { title: 'survivor', sublistId: sl.id });
    await call('POST', '/api/placements', { itemId: item.id, containerType: 'day', containerId: '2026-09-07' });
    await call('DELETE', `/api/sublists/${sl.id}`);

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.days[0].rows.map((r: any) => r.itemId)).toContain(item.id);
  });
});

describe('textures are a second, colour-independent axis', () => {
  test('a list texture flows to its items, like its colour', async () => {
    const { cat } = await scaffold();
    await call('POST', '/api/sublists', { categoryId: cat.id, name: 'Ship', color: 'sky', texture: 'stripes' });
    const ship = (await call('GET', '/api/categories')).body[0].sublists.find((s: any) => s.name === 'Ship');
    const { body: item } = await call('POST', '/api/items', { title: 'x', sublistId: ship.id });

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.listTextureByItem[item.id]).toBe('stripes');
    expect(state.body.listColorByItem[item.id]).toBe('sky');
  });

  test('an item can carry its own texture', async () => {
    const { body: item } = await call('POST', '/api/items', { title: 'x' });
    const patched = await call('PATCH', `/api/items/${item.id}`, { texture: 'dots' });
    expect(patched.body.texture).toBe('dots');
  });

  test('texture is independent of colour — either can be set alone', async () => {
    const { cat } = await scaffold();
    await call('POST', '/api/sublists', { categoryId: cat.id, name: 'Plain', texture: 'grid' });
    const plain = (await call('GET', '/api/categories')).body[0].sublists.find((s: any) => s.name === 'Plain');
    const { body: item } = await call('POST', '/api/items', { title: 'x', sublistId: plain.id });

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.listTextureByItem[item.id]).toBe('grid');
    expect(state.body.listColorByItem[item.id]).toBeUndefined();
  });
});

describe('lists travel with their items as tags', () => {
  test('an item carries the list name and emoji — both go on its badge', async () => {
    const { cat } = await scaffold();
    await call('PATCH', `/api/sublists/${(await call('GET', '/api/categories')).body[0].sublists[0].id}`,
               { emoji: '🧾' });
    const sl = (await call('GET', '/api/categories')).body[0].sublists[0];
    const { body: item } = await call('POST', '/api/items', { title: 'x', sublistId: sl.id });

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.listsByItem[item.id]).toEqual([
      { id: sl.id, name: 'Admin', emoji: '🧾', color: 'amber' },
    ]);
  });

  test('an item filed in several lists carries all of them', async () => {
    const { cat, sl } = await scaffold();
    await call('POST', '/api/sublists', { categoryId: cat.id, name: 'Second' });
    const second = (await call('GET', '/api/categories')).body[0].sublists.find((s: any) => s.name === 'Second');
    const { body: item } = await call('POST', '/api/items', { title: 'x', sublistId: sl.id });
    await call('POST', '/api/placements', { itemId: item.id, containerType: 'sublist', containerId: second.id });

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.listsByItem[item.id].map((l: any) => l.name)).toEqual(['Admin', 'Second']);
  });
});

describe('notes advertise themselves', () => {
  const doc = (text: string) => JSON.stringify({
    type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text }] }] });

  test('an item with notes exposes a Markdown preview, so lists and links survive', async () => {
    const { body: item } = await call('POST', '/api/items', {
      title: 'x', containerType: 'day', containerId: '2026-09-07',
      notes_doc: doc('the sync design lives here'),
    });
    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.items[item.id].note_preview).toBe('the sync design lives here');
  });

  test('an item without notes exposes null, so the indicator stays off', async () => {
    const { body: item } = await call('POST', '/api/items', {
      title: 'x', containerType: 'day', containerId: '2026-09-07' });
    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.items[item.id].note_preview).toBeNull();
  });

  test('the preview is bounded, so a long note cannot bloat the payload', async () => {
    const { body: item } = await call('POST', '/api/items', {
      title: 'x', containerType: 'day', containerId: '2026-09-07',
      notes_doc: doc('lorem ipsum '.repeat(300)),
    });
    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.items[item.id].note_preview.length).toBeLessThanOrEqual(600);
  });
});

describe('trays', () => {
  test('the two built-ins exist and cannot be closed', async () => {
    const trays = (await call('GET', '/api/trays')).body;
    expect(trays.map((t: any) => t.id)).toEqual(['inbox', 'later']);
    expect(trays.every((t: any) => t.built_in === 1)).toBe(true);

    const r = await call('DELETE', '/api/trays/inbox');
    expect(r.status).toBe(422);
    expect((await call('GET', '/api/trays')).body).toHaveLength(2);
  });

  test('more tabs can be added, renamed and closed', async () => {
    const { body: made } = await call('POST', '/api/trays', { name: 'Reading queue' });
    expect((await call('GET', '/api/trays')).body).toHaveLength(3);

    await call('PATCH', `/api/trays/${made.id}`, { name: 'Someday' });
    expect((await call('GET', '/api/trays')).body.find((t: any) => t.id === made.id).name).toBe('Someday');

    await call('DELETE', `/api/trays/${made.id}`);
    expect((await call('GET', '/api/trays')).body).toHaveLength(2);
  });

  test('a built-in can be renamed even though it cannot be closed', async () => {
    await call('PATCH', '/api/trays/later', { name: 'Someday / maybe' });
    expect((await call('GET', '/api/trays')).body.find((t: any) => t.id === 'later').name)
      .toBe('Someday / maybe');
  });

  test('trays appear in the state payload with their rows', async () => {
    const { body: item } = await call('POST', '/api/items', { title: 'park me' });
    await call('POST', '/api/placements', { itemId: item.id, containerType: 'inbox', containerId: 'later' });

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    const later = state.body.trays.find((t: any) => t.id === 'later');
    expect(later.rows.map((r: any) => r.itemId)).toContain(item.id);
  });

  test('an unfiled capture still lands in the Inbox tray specifically', async () => {
    const { body } = await call('POST', '/api/capture/commit', { text: 'think about it' });
    expect(body.placements.map((p: any) => [p.container_type, p.container_id]))
      .toContainEqual(['inbox', 'inbox']);
  });

});

describe('note previews keep their structure', () => {
  const doc = (...content: any[]) => JSON.stringify({ type: 'doc', content });
  const p = (text: string) => ({ type: 'paragraph', content: [{ type: 'text', text }] });

  const preview = async (notes_doc: string) => {
    const { body } = await call('POST', '/api/items', {
      title: 'x', containerType: 'day', containerId: '2026-09-07', notes_doc });
    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    return state.body.items[body.id].note_preview as string;
  };

  test('bullets survive as list markers', async () => {
    const md = await preview(doc({ type: 'bulletList', content: [
      { type: 'listItem', content: [p('first')] },
      { type: 'listItem', content: [p('second')] }] }));
    expect(md).toContain('- first');
    expect(md).toContain('- second');
  });

  test('links survive with their target', async () => {
    const md = await preview(doc({ type: 'paragraph', content: [
      { type: 'text', text: 'the docs', marks: [{ type: 'link', attrs: { href: 'https://x.dev' } }] }] }));
    expect(md).toContain('[the docs](https://x.dev)');
  });

  test('headings and checkboxes survive', async () => {
    const md = await preview(doc(
      { type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'Plan' }] },
      { type: 'taskList', content: [
        { type: 'taskItem', attrs: { checked: true }, content: [p('done bit')] }] }));
    expect(md).toContain('## Plan');
    expect(md).toContain('- [x] done bit');
  });
});

describe("how far a list's colour reaches", () => {
  test("scope 'card' tints every item filed in the list", async () => {
    const { cat } = await scaffold();
    await call('POST', '/api/sublists', { categoryId: cat.id, name: 'Loud', color: 'sky' });
    const sl = (await call('GET', '/api/categories')).body[0].sublists.find((s: any) => s.name === 'Loud');
    const { body: item } = await call('POST', '/api/items', { title: 'x', sublistId: sl.id });

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.listColorByItem[item.id]).toBe('sky');
  });

  test("scope 'tag' colours the tag but leaves the card alone", async () => {
    const { cat } = await scaffold();
    await call('POST', '/api/sublists', { categoryId: cat.id, name: 'Quiet', color: 'violet' });
    const sl = (await call('GET', '/api/categories')).body[0].sublists.find((s: any) => s.name === 'Quiet');
    await call('PATCH', `/api/sublists/${sl.id}`, { color_scope: 'tag' });
    const { body: item } = await call('POST', '/api/items', { title: 'x', sublistId: sl.id });

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    // the card is untinted...
    expect(state.body.listColorByItem[item.id]).toBeUndefined();
    // ...but the tag still knows its colour
    expect(state.body.listsByItem[item.id][0].color).toBe('violet');
  });

  test('card scope is the default', async () => {
    const { sl } = await scaffold();
    const tree = (await call('GET', '/api/categories')).body;
    expect(tree[0].sublists.find((s: any) => s.id === sl.id).color_scope).toBe('card');
  });

  test('a tag-scoped list still contributes its emoji and texture', async () => {
    const { cat } = await scaffold();
    await call('POST', '/api/sublists', {
      categoryId: cat.id, name: 'Q', color: 'mint', emoji: '🌿', texture: 'dots' });
    const sl = (await call('GET', '/api/categories')).body[0].sublists.find((s: any) => s.name === 'Q');
    await call('PATCH', `/api/sublists/${sl.id}`, { color_scope: 'tag' });
    const { body: item } = await call('POST', '/api/items', { title: 'x', sublistId: sl.id });

    const state = await call('GET', '/api/state?start=2026-09-07&days=1');
    expect(state.body.emojiByItem[item.id]).toEqual(['🌿']);
    expect(state.body.listTextureByItem[item.id]).toBe('dots');
    expect(state.body.listColorByItem[item.id]).toBeUndefined();
  });

  test('switching scope back re-tints the card', async () => {
    const { cat } = await scaffold();
    await call('POST', '/api/sublists', { categoryId: cat.id, name: 'Toggle', color: 'pink' });
    const sl = (await call('GET', '/api/categories')).body[0].sublists.find((s: any) => s.name === 'Toggle');
    const { body: item } = await call('POST', '/api/items', { title: 'x', sublistId: sl.id });

    await call('PATCH', `/api/sublists/${sl.id}`, { color_scope: 'tag' });
    expect((await call('GET', '/api/state?start=2026-09-07&days=1'))
      .body.listColorByItem[item.id]).toBeUndefined();

    await call('PATCH', `/api/sublists/${sl.id}`, { color_scope: 'card' });
    expect((await call('GET', '/api/state?start=2026-09-07&days=1'))
      .body.listColorByItem[item.id]).toBe('pink');
  });
});
