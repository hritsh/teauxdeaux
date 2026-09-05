/**
 * Reminder delivery.
 *
 * The browser cannot own this: Chrome throttles background tabs and fires nothing
 * if Arc is closed or the machine is asleep. So the server polls a table on a coarse
 * interval — never a setTimeout per reminder — which survives restarts and handles
 * anything that came due while the machine slept.
 *
 * Delivery paths, in the brief's order of preference:
 *   1. Push the reminder to TickTick so their mobile app fires it.   (needs Phase 0 Q8)
 *   2. Local macOS notification via osascript.                       (works tab-closed)
 *   3. Browser Notification API.                                     (tab focused only)
 */
import type { Database } from 'bun:sqlite';
import { newId } from '../lib/ids.ts';
import { loadConfig } from '../lib/config.ts';
import { log } from '../lib/log.ts';
import { broadcast } from '../lib/events.ts';

export interface Due { id: string; item_id: string; fire_at: number; title: string }

export function schedule(db: Database, itemId: string, fireAt: number, snoozeOf?: string): string {
  const id = newId();
  db.query('INSERT INTO reminder (id, item_id, fire_at, snooze_of, created_at) VALUES (?,?,?,?,?)')
    .run(id, itemId, fireAt, snoozeOf ?? null, Date.now());
  db.query('UPDATE item SET remind_at = ?, updated_at = ? WHERE id = ?').run(fireAt, Date.now(), itemId);
  return id;
}

/** Snoozing chains rather than overwrites, so repeated snoozing shows up in history. */
export function snooze(db: Database, reminderId: string, fireAt: number): string {
  const prev = db.query('SELECT * FROM reminder WHERE id = ?').get(reminderId) as any;
  if (!prev) throw new Error('no such reminder');
  db.query('UPDATE reminder SET dismissed_at = ? WHERE id = ?').run(Date.now(), reminderId);
  return schedule(db, prev.item_id, fireAt, reminderId);
}

export function dismiss(db: Database, reminderId: string) {
  db.query('UPDATE reminder SET dismissed_at = ? WHERE id = ?').run(Date.now(), reminderId);
}

export function due(db: Database, now = Date.now()): Due[] {
  return db
    .query(
      `SELECT r.id, r.item_id, r.fire_at, i.title
         FROM reminder r JOIN item i ON i.id = r.item_id
        WHERE r.fired_at IS NULL AND r.dismissed_at IS NULL
          AND i.deleted_at IS NULL AND i.status = 'open'
          AND r.fire_at <= ?
        ORDER BY r.fire_at`,
    )
    .all(now) as Due[];
}

export function history(db: Database, itemId: string) {
  return db.query('SELECT * FROM reminder WHERE item_id = ? ORDER BY created_at').all(itemId);
}

/**
 * Fire everything overdue. On wake this may be several at once; they are collapsed
 * into a single notification rather than a burst.
 */
export async function tick(db: Database, now = Date.now()): Promise<number> {
  const list = due(db, now);
  if (!list.length) return 0;

  const ids = list.map(r => r.id);
  db.query(`UPDATE reminder SET fired_at = ? WHERE id IN (${ids.map(() => '?').join(',')})`).run(now, ...ids);

  const title = list.length === 1 ? 'teauxdeaux' : `${list.length} reminders while you were away`;
  const body = list.length === 1 ? list[0].title : list.map(r => `• ${r.title}`).join('\n');

  if (loadConfig().reminders.osascript) await notifyMac(title, body);
  // Path 3: any connected tab gets it too, and can focus the item.
  broadcast({ type: 'reminders', reminders: list });
  log('reminders', `fired ${list.length}`, list.map(r => r.title));
  return list.length;
}

async function notifyMac(title: string, body: string) {
  if (process.platform !== 'darwin') return;
  const esc = (s: string) => s.replace(/["\\]/g, '\\$&').replace(/\n/g, ' — ');
  try {
    await Bun.$`osascript -e ${`display notification "${esc(body)}" with title "${esc(title)}" sound name "Ping"`}`.quiet();
  } catch (e: any) {
    log('reminders', `osascript failed: ${e.message}`);
  }
}

export function start(db: Database): () => void {
  const cfg = loadConfig().reminders;
  if (!cfg.enabled) return () => {};
  const every = Math.max(10, cfg.poll_seconds) * 1000;
  // A single coarse timer for the whole app. Not one per reminder.
  const t = setInterval(() => { tick(db).catch(e => log('reminders', `tick failed: ${e.message}`)); }, every);
  tick(db).catch(() => {});
  return () => clearInterval(t);
}
