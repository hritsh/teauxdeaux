import { describe, expect, test, beforeEach } from 'bun:test';
import { Database } from 'bun:sqlite';
import { openDb } from '../server/db/index.ts';
import { place, placementsOf, visiblePlacements } from '../server/lib/placements.ts';
import { rollOver, rollOverIfNewDay } from '../server/lib/rollover.ts';
import { updateItem } from '../server/lib/items.ts';

let db: Database;
let clock = 1_700_000_000_000;
const tick = () => (clock += 1000);
const TODAY = '2026-09-29';

function mk(id: string, day: string | null, status = 'open') {
  db.query(`INSERT INTO item (id, title, status, created_at, updated_at) VALUES (?, ?, ?, ?, ?)`)
    .run(id, id, status, clock, clock);
  if (day) place(db, { itemId: id, containerType: 'day', containerId: day, at: tick() });
}
const item = (id: string) => db.query('SELECT * FROM item WHERE id = ?').get(id) as any;
const today = () => visiblePlacements(db, { containerType: 'day', containerIds: [TODAY] }).map(r => r.item_id);

beforeEach(() => { db = openDb(':memory:'); clock = 1_700_000_000_000; });

describe('unfinished work rolls onto today', () => {
  test('an open item from a past day moves to today and is marked overdue since that day', () => {
    mk('late', '2026-09-27');
    expect(rollOver(db, TODAY)).toBe(1);

    expect(placementsOf(db, 'late').map(p => p.container_id)).toEqual([TODAY]);
    expect(item('late')).toMatchObject({ due_date: TODAY, overdue_since: '2026-09-27' });
  });

  test('done and won\'t-do stay on the day they belong to', () => {
    mk('done', '2026-09-27', 'done');
    mk('skip', '2026-09-27', 'wont_do');
    expect(rollOver(db, TODAY)).toBe(0);
    expect(placementsOf(db, 'done')[0].container_id).toBe('2026-09-27');
  });

  test('something also scheduled for a future day is planned, not late', () => {
    mk('planned', '2026-09-27');
    db.query(`INSERT INTO placement (item_id, container_type, container_id, sort_order, created_at)
              VALUES ('planned', 'day', '2026-10-02', 'a5', ?)`).run(tick());
    expect(rollOver(db, TODAY)).toBe(0);
  });

  test('rolled cards go on top, the longest-overdue first', () => {
    mk('already-today', TODAY);
    mk('from-sat', '2026-09-26');
    mk('from-mon', '2026-09-28');
    rollOver(db, TODAY);
    expect(today()).toEqual(['from-sat', 'from-mon', 'already-today']);
  });

  test('rolling again keeps the original overdue date', () => {
    mk('late', '2026-09-27');
    rollOver(db, '2026-09-28');
    rollOver(db, TODAY);
    expect(item('late').overdue_since).toBe('2026-09-27');
  });

  test('putting it on another day clears overdue; reordering within today does not', () => {
    mk('a', '2026-09-27');
    mk('b', '2026-09-27');
    rollOver(db, TODAY);

    place(db, { itemId: 'a', containerType: 'day', containerId: TODAY, at: tick(),
                from: { containerType: 'day', containerId: TODAY } });
    expect(item('a').overdue_since).toBe('2026-09-27');

    place(db, { itemId: 'b', containerType: 'day', containerId: '2026-10-01', at: tick(),
                from: { containerType: 'day', containerId: TODAY } });
    expect(item('b').overdue_since).toBeNull();
  });

  test('re-dating in the popup clears overdue', () => {
    mk('a', '2026-09-27');
    rollOver(db, TODAY);
    updateItem(db, 'a', { due_date: '2026-10-03' });
    expect(item('a').overdue_since).toBeNull();
  });

  test('it runs once per day, so a card dragged back onto a past day stays there', () => {
    mk('a', '2026-09-27');
    expect(rollOverIfNewDay(db, TODAY)).toBe(true);
    place(db, { itemId: 'a', containerType: 'day', containerId: '2026-09-20', at: tick(),
                from: { containerType: 'day', containerId: TODAY } });
    expect(rollOverIfNewDay(db, TODAY)).toBe(false);
    expect(placementsOf(db, 'a')[0].container_id).toBe('2026-09-20');
  });

  test('the setting turns it off', () => {
    db.query("INSERT OR REPLACE INTO setting (key, value) VALUES ('rollover.enabled', 'false')").run();
    mk('late', '2026-09-27');
    expect(rollOver(db, TODAY)).toBe(0);
  });
});
