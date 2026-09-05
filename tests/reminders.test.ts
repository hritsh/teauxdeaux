import { describe, expect, test, beforeEach } from 'bun:test';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const DIR = mkdtempSync(join(tmpdir(), 'tdx-rem-'));
process.env.TEAUXDEAUX_DIR = DIR;
// osascript off so the suite never pops real notifications
writeFileSync(join(DIR, 'config.toml'),
  '[reminders]\nenabled = true\npoll_seconds = 30\nosascript = false\n[ingest]\nsecret = "x"\n');

const { openDb } = await import('../server/db/index.ts');
const { createItem, setStatus, softDelete } = await import('../server/lib/items.ts');
const { schedule, snooze, dismiss, due, tick, history } = await import('../server/reminders/scheduler.ts');

let db: any;
const HOUR = 3600_000;
beforeEach(() => { db = openDb(':memory:'); });
const mk = (title = 'poke me') => createItem(db, { title });

describe('scheduling', () => {
  test('a reminder is distinct from the due date', () => {
    const item = createItem(db, { title: 'ship it', due_date: '2026-09-10' });
    const at = Date.now() + 6 * HOUR;
    schedule(db, item.id, at);
    const back = db.query('SELECT due_date, remind_at FROM item WHERE id=?').get(item.id) as any;
    expect(back.due_date).toBe('2026-09-10');   // when it is due
    expect(back.remind_at).toBe(at);            // when to poke about it
  });

  test('nothing is due before its time', () => {
    schedule(db, mk().id, Date.now() + HOUR);
    expect(due(db)).toHaveLength(0);
  });

  test('an overdue reminder is due, so sleeping through it still fires', () => {
    schedule(db, mk().id, Date.now() - 3 * HOUR);
    expect(due(db)).toHaveLength(1);
  });
});

describe('firing', () => {
  test('a fired reminder does not fire twice', async () => {
    schedule(db, mk().id, Date.now() - HOUR);
    expect(await tick(db)).toBe(1);
    expect(await tick(db)).toBe(0);
  });

  test('several overdue reminders collapse into one wake-up', async () => {
    for (const t of ['a', 'b', 'c']) schedule(db, mk(t).id, Date.now() - HOUR);
    expect(due(db)).toHaveLength(3);
    expect(await tick(db)).toBe(3);          // one call, three marked
    expect(due(db)).toHaveLength(0);
  });

  test('completed, deleted and dismissed items stop nagging', async () => {
    const done = mk('done'); const gone = mk('gone'); const off = mk('dismissed');
    schedule(db, done.id, Date.now() - HOUR);
    const offId = schedule(db, off.id, Date.now() - HOUR);
    schedule(db, gone.id, Date.now() - HOUR);

    setStatus(db, done.id, 'done');
    softDelete(db, gone.id);
    dismiss(db, offId);

    expect(due(db)).toHaveLength(0);
  });

  test("a won't-do item stops nagging too", () => {
    const w = mk('skip');
    schedule(db, w.id, Date.now() - HOUR);
    setStatus(db, w.id, 'wont_do');
    expect(due(db)).toHaveLength(0);
  });
});

describe('snooze', () => {
  test('snoozing chains rather than overwriting, so history survives', () => {
    const item = mk();
    const first = schedule(db, item.id, Date.now() - HOUR);
    const second = snooze(db, first, Date.now() + HOUR);
    const third = snooze(db, second, Date.now() + 2 * HOUR);

    const h = history(db, item.id) as any[];
    expect(h).toHaveLength(3);
    expect(h[1].snooze_of).toBe(first);
    expect(h[2].snooze_of).toBe(second);
    // the superseded ones are dismissed, not deleted
    expect(h[0].dismissed_at).toBeGreaterThan(0);
    expect(h[1].dismissed_at).toBeGreaterThan(0);
    expect(h[2].dismissed_at).toBeNull();
  });

  test('only the newest link in the chain can fire', () => {
    const item = mk();
    const first = schedule(db, item.id, Date.now() - HOUR);
    snooze(db, first, Date.now() - 60_000);   // still in the past, but a new row
    const list = due(db);
    expect(list).toHaveLength(1);
    expect(list[0].id).not.toBe(first);
  });

  test('snoozing updates the item so the popup shows the live time', () => {
    const item = mk();
    const at = Date.now() + 5 * HOUR;
    snooze(db, schedule(db, item.id, Date.now()), at);
    expect((db.query('SELECT remind_at FROM item WHERE id=?').get(item.id) as any).remind_at).toBe(at);
  });
});

describe('scheduler shape', () => {
  test('reminders live in a polled table, not in per-reminder timers', () => {
    // 500 reminders must cost 500 rows and zero timers.
    for (let i = 0; i < 500; i++) schedule(db, mk(`r${i}`).id, Date.now() + i * 1000);
    expect((db.query('SELECT COUNT(*) n FROM reminder').get() as any).n).toBe(500);
    // due() is a single indexed query regardless of how many exist
    expect(due(db, Date.now() + 250_000).length).toBe(251);
  });
});
