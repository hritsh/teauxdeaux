import { describe, expect, test, beforeEach } from 'bun:test';
import { Database } from 'bun:sqlite';
import { openDb } from '../server/db/index.ts';
import { place, unplace, visiblePlacements, placementsOf, keyBetween, endOf, setImportant, hiddenPlacementIds } from '../server/lib/placements.ts';

let db: Database;
let clock = 1_700_000_000_000;
const tick = () => (clock += 1000);

function mkItem(id: string, extra: Partial<Record<string, any>> = {}) {
  db.query(
    `INSERT INTO item (id, title, status, created_at, updated_at, parent_id, deleted_at)
     VALUES (?, ?, ?, ?, ?, ?, ?)`,
  ).run(id, extra.title ?? id, extra.status ?? 'open', clock, clock, extra.parent_id ?? null, extra.deleted_at ?? null);
  return id;
}

const ids = (rows: { item_id: string }[]) => rows.map(r => r.item_id);

beforeEach(() => {
  db = openDb(':memory:');
  clock = 1_700_000_000_000;
});

// ── the invariant the whole app rests on ───────────────────────────────────
describe('a drag never destroys a placement', () => {
  test('sublist → day leaves the sublist placement intact; the item is in both', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'sublist', containerId: 'sl1', at: tick() });
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });

    const all = placementsOf(db, 'a');
    expect(all).toHaveLength(2);
    expect(all.map(p => p.container_type).sort()).toEqual(['day', 'sublist']);
  });

  test('dragging into Important adds an appearance rather than moving the item', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });
    place(db, { itemId: 'a', containerType: 'important', containerId: null, at: tick() });

    expect(placementsOf(db, 'a')).toHaveLength(2);
    expect(ids(visiblePlacements(db, { containerType: 'day' }))).toEqual(['a']);
    expect(ids(visiblePlacements(db, { containerType: 'important' }))).toEqual(['a']);
  });

  test('across three days the item appears three times, all preserved', () => {
    mkItem('a');
    for (const d of ['2026-09-07', '2026-09-09', '2026-09-11'])
      place(db, { itemId: 'a', containerType: 'day', containerId: d, at: tick() });
    expect(placementsOf(db, 'a').filter(p => p.container_type === 'day')).toHaveLength(3);
  });

  test('re-dropping into the same container re-stamps instead of duplicating', () => {
    mkItem('a');
    const first = place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });
    const again = place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });

    expect(placementsOf(db, 'a')).toHaveLength(1);
    expect(again.id).toBe(first.id);
    expect(again.created_at).toBeGreaterThan(first.created_at);
  });
});

// ── the redundancy toggle is a view filter, never a mutation ───────────────
describe('redundancy display predicate', () => {
  const spread = () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-08', at: tick() });
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-09', at: tick() });
  };

  test("'all' renders every appearance", () => {
    spread();
    const rows = visiblePlacements(db, { containerType: 'day', mode: 'all' });
    expect(rows.map(r => r.container_id)).toEqual(['2026-09-07', '2026-09-08', '2026-09-09']);
  });

  test("'latest' renders only the most recent appearance", () => {
    spread();
    const rows = visiblePlacements(db, { containerType: 'day', mode: 'latest' });
    expect(rows).toHaveLength(1);
    expect(rows[0].container_id).toBe('2026-09-09');
  });

  test('flipping the setting back restores the hidden appearances exactly', () => {
    spread();
    const before = visiblePlacements(db, { containerType: 'day', mode: 'all' });
    visiblePlacements(db, { containerType: 'day', mode: 'latest' }); // read under 'latest'
    const after = visiblePlacements(db, { containerType: 'day', mode: 'all' });

    expect(after).toEqual(before);
    expect(db.query('SELECT COUNT(*) n FROM placement').get()).toEqual({ n: 3 } as any);
  });

  test('reading under any mode never writes', () => {
    spread();
    const snapshot = () => JSON.stringify(db.query('SELECT * FROM placement ORDER BY id').all());
    const s0 = snapshot();
    for (const mode of ['all', 'latest', 'all', 'latest'] as const)
      visiblePlacements(db, { containerType: 'day', mode });
    expect(snapshot()).toBe(s0);
  });

  // The subtle one: ranking must happen before the container filter.
  test("'latest' hides an in-window appearance when the newest is outside the window", () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() }); // in window
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-10-30', at: tick() }); // newest, outside

    const window = ['2026-09-07', '2026-09-08', '2026-09-09'];
    expect(visiblePlacements(db, { containerType: 'day', mode: 'all', containerIds: window })).toHaveLength(1);
    // ranked-then-filtered: the old appearance is correctly gone, not promoted
    expect(visiblePlacements(db, { containerType: 'day', mode: 'latest', containerIds: window })).toHaveLength(0);
  });

  test('the days and Important compete as one timeline under latest', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });
    place(db, { itemId: 'a', containerType: 'important', containerId: null, at: tick() });

    // flagged Important after it was scheduled: the day appearance is the stale one
    expect(visiblePlacements(db, { containerType: 'day', mode: 'latest' })).toHaveLength(0);
    expect(visiblePlacements(db, { containerType: 'important', mode: 'latest' })).toHaveLength(1);
    // each surface still obeys only its own setting
    expect(visiblePlacements(db, { containerType: 'day', mode: 'all' })).toHaveLength(1);

    // re-scheduling makes the day the newest again, and Important is the stale one
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-08', at: tick(),
                from: { containerType: 'day', containerId: '2026-09-07' } });
    expect(visiblePlacements(db, { containerType: 'day', mode: 'latest' })).toHaveLength(1);
    expect(visiblePlacements(db, { containerType: 'important', mode: 'latest' })).toHaveLength(0);
    expect(hiddenPlacementIds(db, { important: 'latest' } as any).size).toBe(1);
  });

  test('sublist membership survives a day drag under latest-only', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'sublist', containerId: 'sl1', at: tick() });
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });

    // collapsing the timeline must not evict the item from its category
    expect(ids(visiblePlacements(db, { containerType: 'sublist', mode: 'all' }))).toEqual(['a']);
    expect(ids(visiblePlacements(db, { containerType: 'day', mode: 'latest' }))).toEqual(['a']);
  });

  test('explicit removal is the only thing that deletes an appearance', () => {
    mkItem('a');
    const p = place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });
    place(db, { itemId: 'a', containerType: 'sublist', containerId: 'sl1', at: tick() });
    unplace(db, p.id);
    expect(placementsOf(db, 'a')).toHaveLength(1);
    expect(placementsOf(db, 'a')[0].container_type).toBe('sublist');
  });
});

// ── ordering ───────────────────────────────────────────────────────────────
describe('fractional ordering', () => {
  test('a drop between neighbours is a single row update', () => {
    mkItem('a'); mkItem('b'); mkItem('c');
    const A = place(db, { itemId: 'a', containerType: 'day', containerId: 'd', at: tick() });
    const B = place(db, { itemId: 'b', containerType: 'day', containerId: 'd', at: tick() });
    const orders = () => visiblePlacements(db, { containerType: 'day' }).map(r => r.item_id);
    expect(orders()).toEqual(['a', 'b']);

    place(db, { itemId: 'c', containerType: 'day', containerId: 'd', beforeId: A.id, afterId: B.id, at: tick() });
    expect(orders()).toEqual(['a', 'c', 'b']);

    // nobody else's key changed
    expect((db.query('SELECT sort_order FROM placement WHERE id=?').get(A.id) as any).sort_order).toBe(A.sort_order);
    expect((db.query('SELECT sort_order FROM placement WHERE id=?').get(B.id) as any).sort_order).toBe(B.sort_order);
  });

  test('repeated insertion at the same gap never exhausts precision', () => {
    mkItem('a'); mkItem('b');
    const A = place(db, { itemId: 'a', containerType: 'day', containerId: 'd', at: tick() });
    const B = place(db, { itemId: 'b', containerType: 'day', containerId: 'd', at: tick() });
    let lo = A.sort_order, hi = B.sort_order;
    for (let i = 0; i < 200; i++) {
      const k = keyBetween(lo, hi);
      expect(k > lo).toBe(true);
      expect(k < hi).toBe(true);
      hi = k;
    }
  });

  test('endOf appends after the current last key', () => {
    mkItem('a'); mkItem('b');
    place(db, { itemId: 'a', containerType: 'day', containerId: 'd', at: tick() });
    const last = place(db, { itemId: 'b', containerType: 'day', containerId: 'd', at: tick() });
    expect(endOf(db, 'day', 'd') > last.sort_order).toBe(true);
  });

  test('each container orders independently', () => {
    mkItem('a'); mkItem('b');
    place(db, { itemId: 'a', containerType: 'day', containerId: 'd1', at: tick() });
    place(db, { itemId: 'b', containerType: 'day', containerId: 'd2', at: tick() });
    expect(ids(visiblePlacements(db, { containerType: 'day', containerIds: ['d1'] }))).toEqual(['a']);
    expect(ids(visiblePlacements(db, { containerType: 'day', containerIds: ['d2'] }))).toEqual(['b']);
  });
});

// ── status & visibility ────────────────────────────────────────────────────
describe('task states', () => {
  test("won't-do is hidden from the timeline by default and revealed by the filter", () => {
    mkItem('a'); mkItem('w', { status: 'wont_do' });
    place(db, { itemId: 'a', containerType: 'day', containerId: 'd', at: tick() });
    place(db, { itemId: 'w', containerType: 'day', containerId: 'd', at: tick() });

    expect(ids(visiblePlacements(db, { containerType: 'day' }))).toEqual(['a']);
    expect(ids(visiblePlacements(db, { containerType: 'day', includeWontDo: true })).sort()).toEqual(['a', 'w']);
  });

  test('soft delete hides the item everywhere without removing placements', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'day', containerId: 'd', at: tick() });
    db.query('UPDATE item SET deleted_at = ? WHERE id = ?').run(Date.now(), 'a');

    expect(visiblePlacements(db, { containerType: 'day' })).toHaveLength(0);
    expect(db.query('SELECT COUNT(*) n FROM placement').get()).toEqual({ n: 1 } as any);
    expect(db.query('SELECT COUNT(*) n FROM item').get()).toEqual({ n: 1 } as any);
  });

  test('completed items sink to the bottom when the setting is on', () => {
    mkItem('a'); mkItem('done', { status: 'done' }); mkItem('b');
    place(db, { itemId: 'a', containerType: 'day', containerId: 'd', at: tick() });
    place(db, { itemId: 'done', containerType: 'day', containerId: 'd', at: tick() });
    place(db, { itemId: 'b', containerType: 'day', containerId: 'd', at: tick() });

    expect(ids(visiblePlacements(db, { containerType: 'day', sinkCompleted: false })))
      .toEqual(['a', 'done', 'b']);
    expect(ids(visiblePlacements(db, { containerType: 'day', sinkCompleted: true })))
      .toEqual(['a', 'b', 'done']);
  });
});

// ── subtask depth cap ──────────────────────────────────────────────────────
describe('two-level nesting cap', () => {
  test('a parent may have children', () => {
    mkItem('p');
    expect(() => mkItem('c', { parent_id: 'p' })).not.toThrow();
  });

  test('a grandchild is rejected at the database level', () => {
    mkItem('p'); mkItem('c', { parent_id: 'p' });
    expect(() => mkItem('g', { parent_id: 'c' })).toThrow(/depth/);
  });

  test('a task that already has children cannot become a subtask', () => {
    mkItem('p'); mkItem('c', { parent_id: 'p' }); mkItem('other');
    expect(() => db.query('UPDATE item SET parent_id = ? WHERE id = ?').run('other', 'p')).toThrow(/depth/);
  });

  test('a subtask carries its own placement without extra machinery', () => {
    mkItem('p'); mkItem('c', { parent_id: 'p' });
    place(db, { itemId: 'p', containerType: 'day', containerId: '2026-09-07', at: tick() });
    place(db, { itemId: 'c', containerType: 'day', containerId: '2026-09-08', at: tick() });

    expect(ids(visiblePlacements(db, { containerType: 'day', containerIds: ['2026-09-08'] }))).toEqual(['c']);
    // still nested under its parent
    expect((db.query('SELECT parent_id FROM item WHERE id=?').get('c') as any).parent_id).toBe('p');
  });

  test('deleting a parent cascades its children', () => {
    mkItem('p'); mkItem('c', { parent_id: 'p' });
    db.query('DELETE FROM item WHERE id = ?').run('p');
    expect(db.query('SELECT COUNT(*) n FROM item').get()).toEqual({ n: 0 } as any);
  });
});

// ── the day column IS the due date ─────────────────────────────────────────
describe('due date follows the timeline', () => {
  const dueOf = (id: string) => (db.query('SELECT due_date FROM item WHERE id=?').get(id) as any).due_date;

  test('dropping onto a day sets the due date, so it can reach the phone', () => {
    mkItem('a');
    expect(dueOf('a')).toBeNull();
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });
    expect(dueOf('a')).toBe('2026-09-07');
  });

  test('moving to another day updates it; the newest placement wins', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-09', at: tick() });
    expect(dueOf('a')).toBe('2026-09-09');
    // both appearances still exist — only the date resolved to one of them
    expect(placementsOf(db, 'a')).toHaveLength(2);
  });

  test('removing the last day appearance clears the date', () => {
    mkItem('a');
    const p = place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });
    unplace(db, p.id);
    expect(dueOf('a')).toBeNull();
  });

  test('removing one of several day appearances falls back to the next newest', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });
    const newer = place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-09', at: tick() });
    unplace(db, newer.id);
    expect(dueOf('a')).toBe('2026-09-07');
  });

  test('sublist and Important placements never touch the due date', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'sublist', containerId: 'sl1', at: tick() });
    place(db, { itemId: 'a', containerType: 'important', containerId: null, at: tick() });
    expect(dueOf('a')).toBeNull();
  });
});

// ── Important and the flag are one fact ────────────────────────────────────
describe('Important placement and is_important stay in step', () => {
  const flag = (id: string) => (db.query('SELECT is_important FROM item WHERE id=?').get(id) as any).is_important;
  const hasPlacement = (id: string) =>
    !!db.query("SELECT 1 FROM placement WHERE item_id=? AND container_type='important'").get(id);

  test('dragging into Important marks the item important', () => {
    mkItem('a');
    expect(flag('a')).toBe(0);
    place(db, { itemId: 'a', containerType: 'important', containerId: null, at: tick() });
    expect(flag('a')).toBe(1);
  });

  test('removing it from Important clears the flag', () => {
    mkItem('a');
    const p = place(db, { itemId: 'a', containerType: 'important', containerId: null, at: tick() });
    unplace(db, p.id);
    expect(flag('a')).toBe(0);
    expect(hasPlacement('a')).toBe(false);
  });

  test('setting the flag adds the appearance', () => {
    mkItem('a');
    setImportant(db, 'a', true);
    expect(hasPlacement('a')).toBe(true);
    expect(flag('a')).toBe(1);
  });

  test('clearing the flag removes the appearance', () => {
    mkItem('a');
    setImportant(db, 'a', true);
    setImportant(db, 'a', false);
    expect(hasPlacement('a')).toBe(false);
    expect(flag('a')).toBe(0);
  });

  test('it is idempotent and never duplicates the appearance', () => {
    mkItem('a');
    setImportant(db, 'a', true);
    setImportant(db, 'a', true);
    place(db, { itemId: 'a', containerType: 'important', containerId: null, at: tick() });
    expect(db.query("SELECT COUNT(*) n FROM placement WHERE container_type='important'").get()).toEqual({ n: 1 } as any);
  });

  test('day placements are untouched by the important flag', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });
    setImportant(db, 'a', true);
    setImportant(db, 'a', false);
    expect(placementsOf(db, 'a').map(p => p.container_type)).toEqual(['day']);
  });
});

// ── the Inbox is a staging area ────────────────────────────────────────────
describe('dragging out of the Inbox empties the slot', () => {
  const types = (id: string) => placementsOf(db, id).map(p => p.container_type).sort();

  test('inbox → day moves, so the Inbox drains as you triage', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'inbox', containerId: null, at: tick() });
    place(db, {
      itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick(),
      from: { containerType: 'inbox', containerId: null },
    });
    expect(types('a')).toEqual(['day']);
  });

  test('inbox → sublist also moves', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'inbox', containerId: null, at: tick() });
    place(db, {
      itemId: 'a', containerType: 'sublist', containerId: 'sl1', at: tick(),
      from: { containerType: 'inbox', containerId: null },
    });
    expect(types('a')).toEqual(['sublist']);
  });

  test('inbox → Important moves too, and still flags the item', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'inbox', containerId: null, at: tick() });
    place(db, {
      itemId: 'a', containerType: 'important', containerId: null, at: tick(),
      from: { containerType: 'inbox', containerId: null },
    });
    expect(types('a')).toEqual(['important']);
    expect((db.query('SELECT is_important FROM item WHERE id=?').get('a') as any).is_important).toBe(1);
  });

  test('a drag that did not start in the Inbox leaves the Inbox alone', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'inbox', containerId: null, at: tick() });
    place(db, { itemId: 'a', containerType: 'sublist', containerId: 'sl1', at: tick() });
    place(db, {
      itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick(),
      from: { containerType: 'sublist', containerId: 'sl1' },
    });
    expect(types('a')).toEqual(['day', 'inbox', 'sublist']);
  });

  test('reordering inside the Inbox does not empty it', () => {
    mkItem('a'); mkItem('b');
    place(db, { itemId: 'a', containerType: 'inbox', containerId: null, at: tick() });
    place(db, { itemId: 'b', containerType: 'inbox', containerId: null, at: tick() });
    place(db, {
      itemId: 'a', containerType: 'inbox', containerId: null, at: tick(),
      from: { containerType: 'inbox', containerId: null },
    });
    expect(visiblePlacements(db, { containerType: 'inbox' })).toHaveLength(2);
  });
});

// ── trays are staging areas ────────────────────────────────────────────────
describe('parking something in a tray', () => {
  const types = (id: string) => placementsOf(db, id).map(p => `${p.container_type}:${p.container_id ?? ''}`).sort();

  test('a day dragged into a tray MOVES — parking it is taking it off that day', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });
    place(db, {
      itemId: 'a', containerType: 'inbox', containerId: 'later', at: tick(),
      from: { containerType: 'day', containerId: '2026-09-07' },
    });
    expect(types('a')).toEqual(['inbox:later']);
    expect((db.query('SELECT due_date FROM item WHERE id=?').get('a') as any).due_date).toBeNull();
  });

  test('a filed item dragged into a tray COPIES — it is still filed', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'sublist', containerId: 'sl1', at: tick() });
    place(db, {
      itemId: 'a', containerType: 'inbox', containerId: 'later', at: tick(),
      from: { containerType: 'sublist', containerId: 'sl1' },
    });
    expect(types('a')).toEqual(['inbox:later', 'sublist:sl1']);
  });

  test('tray → tray moves, like any same-kind drag', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'inbox', containerId: 'inbox', at: tick() });
    place(db, {
      itemId: 'a', containerType: 'inbox', containerId: 'later', at: tick(),
      from: { containerType: 'inbox', containerId: 'inbox' },
    });
    expect(types('a')).toEqual(['inbox:later']);
  });

  test('tray → day moves, so the tray drains as you schedule out of it', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'inbox', containerId: 'later', at: tick() });
    place(db, {
      itemId: 'a', containerType: 'day', containerId: '2026-09-09', at: tick(),
      from: { containerType: 'inbox', containerId: 'later' },
    });
    expect(types('a')).toEqual(['day:2026-09-09']);
  });

  test('only the day it came from is cleared, not every day', () => {
    mkItem('a');
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-07', at: tick() });
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-09', at: tick() });
    place(db, {
      itemId: 'a', containerType: 'inbox', containerId: 'later', at: tick(),
      from: { containerType: 'day', containerId: '2026-09-07' },
    });
    expect(types('a')).toEqual(['day:2026-09-09', 'inbox:later']);
  });
});
