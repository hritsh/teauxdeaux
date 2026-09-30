import type { Database } from 'bun:sqlite';
import { keyBetween, syncDueDate } from './placements.ts';
import { getSettings, setSetting } from '../db/index.ts';

export function todayISO(d = new Date()): string {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

/**
 * Carry every unfinished item whose day has passed onto today, marked overdue.
 *
 * Only items whose LATEST day is in the past roll: something also scheduled for
 * Thursday is planned, not late. Rolled cards go to the top of today, oldest first,
 * because the thing you have been putting off longest is the thing to look at first.
 *
 * `overdue_since` keeps the earliest date an item was due, so a task that rolls three
 * mornings running still says it has been late since Monday.
 *
 * Idempotent and cheap when there is nothing to do; returns how many items moved.
 */
export function rollOver(db: Database, today = todayISO()): number {
  if (getSettings(db)['rollover.enabled'] === 'false') return 0;

  const late = db
    .query(
      `SELECT p.item_id, MAX(p.container_id) AS last_day, MIN(p.container_id) AS first_day
         FROM placement p JOIN item i ON i.id = p.item_id
        WHERE p.container_type = 'day'
          AND i.status = 'open' AND i.deleted_at IS NULL
        GROUP BY p.item_id
       HAVING MAX(p.container_id) < ?
        ORDER BY first_day DESC, p.item_id DESC`,
    )
    .all(today) as { item_id: string; last_day: string; first_day: string }[];
  if (!late.length) return 0;

  db.transaction(() => {
    // Newest-late first, each inserted above the last, leaves the oldest on top.
    for (const r of late) {
      const top = db
        .query(
          `SELECT sort_order FROM placement WHERE container_type = 'day' AND container_id = ?
            ORDER BY sort_order LIMIT 1`,
        )
        .get(today) as { sort_order: string } | null;

      db.query("DELETE FROM placement WHERE item_id = ? AND container_type = 'day'").run(r.item_id);
      db.query(
        `INSERT INTO placement (item_id, container_type, container_id, sort_order, created_at)
         VALUES (?, 'day', ?, ?, ?)`,
      ).run(r.item_id, today, keyBetween(null, top?.sort_order ?? null), Date.now());
      db.query('UPDATE item SET overdue_since = COALESCE(overdue_since, ?) WHERE id = ?')
        .run(r.first_day, r.item_id);
      syncDueDate(db, r.item_id);
    }
  })();
  return late.length;
}

/**
 * Run the rollover once per calendar day. Called on every state load and by the
 * server's day watcher, so a laptop that slept through midnight catches up the moment
 * the tab is focused again.
 */
export function rollOverIfNewDay(db: Database, today = todayISO()): boolean {
  if (getSettings(db)['rollover.last'] === today) return false;
  rollOver(db, today);
  setSetting(db, 'rollover.last', today);
  return true;
}
