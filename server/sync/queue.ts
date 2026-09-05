/**
 * Outbound sync. Writes go to sync_queue; a worker drains it with exponential
 * backoff. The UI never waits on a network call.
 *
 * While TickTick is unconfigured nothing is enqueued at all — an inert app must not
 * accumulate a queue of work it can never do. Turning sync on later does a full
 * reconcile rather than replaying a stale backlog.
 */
import type { Database } from 'bun:sqlite';
import { syncEnabled, loadConfig } from '../lib/config.ts';
import * as tt from '../ticktick/adapter.ts';
import { log } from '../lib/log.ts';
import { toMarkdown } from '../lib/notes.ts';

export type Op = 'create' | 'update' | 'complete' | 'delete';

export function enqueue(db: Database, itemId: string, op: Op, payload?: unknown) {
  if (!syncEnabled()) return;
  db.query(
    `INSERT INTO sync_queue (item_id, op, payload, created_at, next_try_at) VALUES (?,?,?,?,?)`,
  ).run(itemId, op, payload ? JSON.stringify(payload) : null, Date.now(), 0);
}

const BACKOFF = [0, 5e3, 30e3, 2 * 60e3, 10 * 60e3, 30 * 60e3];

export async function drain(db: Database, limit = 25): Promise<{ done: number; failed: number }> {
  if (!syncEnabled()) return { done: 0, failed: 0 };
  const rows = db
    .query('SELECT * FROM sync_queue WHERE next_try_at <= ? ORDER BY id LIMIT ?')
    .all(Date.now(), limit) as any[];

  let done = 0, failed = 0;
  for (const row of rows) {
    try {
      await push(db, row);
      db.query('DELETE FROM sync_queue WHERE id = ?').run(row.id);
      done++;
    } catch (e: any) {
      failed++;
      const attempts = row.attempts + 1;
      const wait = BACKOFF[Math.min(attempts, BACKOFF.length - 1)];
      db.query('UPDATE sync_queue SET attempts = ?, last_error = ?, next_try_at = ? WHERE id = ?')
        .run(attempts, `${e.message}${e.body ? ` — ${e.body}` : ''}`, Date.now() + wait, row.id);
      // Never fail silently.
      log('sync', `push failed (attempt ${attempts}) item=${row.item_id} op=${row.op}: ${e.message}`, e.body);
    }
  }
  return { done, failed };
}

async function push(db: Database, row: any) {
  const item = db.query('SELECT * FROM item WHERE id = ?').get(row.item_id) as any;
  const projectId = loadConfig().ticktick.project_id || (await tt.inboxId());

  if (row.op === 'delete') {
    if (item?.ticktick_id) await tt.deleteTask(item.ticktick_project_id ?? projectId, item.ticktick_id);
    return;
  }
  if (!item || item.deleted_at) return;

  const payload = toRemote(item, projectId);
  if (item.ticktick_id) {
    await tt.updateTask({ ...payload, id: item.ticktick_id, projectId: item.ticktick_project_id ?? projectId });
  } else {
    const r = await tt.createTask(payload);
    const remoteId = payload.id as string;
    const etag = r?.id2etag?.[remoteId];
    db.query('UPDATE item SET ticktick_id = ?, ticktick_project_id = ?, ticktick_etag = ?, sync_state = ? WHERE id = ?')
      .run(remoteId, projectId, etag ?? null, 'synced', item.id);
  }

  if (item.parent_id) {
    const parent = db.query('SELECT ticktick_id FROM item WHERE id = ?').get(item.parent_id) as any;
    if (parent?.ticktick_id) {
      const self = db.query('SELECT ticktick_id FROM item WHERE id = ?').get(item.id) as any;
      if (self?.ticktick_id) await tt.setParent(projectId, self.ticktick_id, parent.ticktick_id);
    }
  }
}

/** Local item → TickTick task. The Eisenhower mapping lives in the adapter. */
function toRemote(item: any, projectId: string): Partial<tt.TickTickTask> & { id: string } {
  const id = item.ticktick_id ?? crypto.randomUUID().replace(/-/g, '').slice(0, 24);
  const due = item.due_date
    ? new Date(`${item.due_date}T${item.due_time ?? '09:00'}:00`).toISOString().replace('Z', '+0000')
    : undefined;
  return {
    id,
    projectId,
    title: item.title,
    // Images do not round-trip. The markdown body carries a visible note saying so
    // rather than silently dropping content — see notes.ts:toMarkdown.
    content: toMarkdown(item.notes_doc) || undefined,
    status: tt.STATUS_TO_TT[item.status as keyof typeof tt.STATUS_TO_TT] ?? 0,
    priority: tt.toPriority(!!item.is_urgent, !!item.is_important),
    dueDate: due,
    startDate: due,
    isAllDay: !item.due_time,
    reminders: item.remind_at ? [{ id: crypto.randomUUID().replace(/-/g, '').slice(0, 24), trigger: 'TRIGGER:PT0S' }] : undefined,
  };
}

export function queueDepth(db: Database): number {
  return (db.query('SELECT COUNT(*) n FROM sync_queue').get() as any).n;
}
