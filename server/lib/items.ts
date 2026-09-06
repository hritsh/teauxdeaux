import type { Database } from 'bun:sqlite';
import { newId } from './ids.ts';
import { place, visiblePlacements, hiddenPlacementIds, setImportant, type ContainerType, type RedundancyMode } from './placements.ts';
import { getSettings } from '../db/index.ts';
import { toPlainText } from './notes.ts';
import { enqueue } from '../sync/queue.ts';

export type Status = 'open' | 'done' | 'wont_do';

export interface Item {
  id: string;
  type: 'task' | 'note';
  title: string;
  parent_id: string | null;
  status: Status;
  closed_at: number | null;
  notes_doc: string | null;
  texture: string | null;
  due_date: string | null;
  daypart: string | null;
  due_time: string | null;
  remind_at: number | null;
  is_urgent: number;
  is_important: number;
  bg_color: string | null;
  checkbox_color: string | null;
  collapsed: number;
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
  ticktick_id: string | null;
}

const WRITABLE = new Set([
  'type', 'title', 'parent_id', 'status', 'notes_doc', 'due_date', 'daypart', 'due_time',
  'remind_at', 'is_urgent', 'is_important', 'bg_color', 'checkbox_color', 'texture', 'collapsed',
]);

export function getItem(db: Database, id: string): Item | null {
  return db.query('SELECT * FROM item WHERE id = ?').get(id) as Item | null;
}

export function createItem(db: Database, fields: Partial<Item> & { title: string }): Item {
  const now = Date.now();
  const id = fields.id ?? newId();

  if (fields.parent_id) assertCanParent(db, fields.parent_id);

  db.query(
    `INSERT INTO item (id, type, title, parent_id, status, notes_doc, due_date, daypart,
                       due_time, remind_at, is_urgent, is_important, bg_color, checkbox_color,
                       created_at, updated_at)
     VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`,
  ).run(
    id, fields.type ?? 'task', fields.title, fields.parent_id ?? null, fields.status ?? 'open',
    fields.notes_doc ?? null, fields.due_date ?? null, fields.daypart ?? null, fields.due_time ?? null,
    fields.remind_at ?? null, fields.is_urgent ? 1 : 0, fields.is_important ? 1 : 0,
    fields.bg_color ?? null, fields.checkbox_color ?? null, now, now,
  );
  const item = getItem(db, id)!;
  enqueue(db, item.id, 'create');
  return item;
}

export function updateItem(db: Database, id: string, patch: Record<string, any>): Item | null {
  const keys = Object.keys(patch).filter(k => WRITABLE.has(k));
  if (!keys.length) return getItem(db, id);
  if ('parent_id' in patch && patch.parent_id) assertCanParent(db, patch.parent_id, id);

  const sets = keys.map(k => `${k} = ?`).join(', ');
  const vals = keys.map(k => {
    const v = patch[k];
    return typeof v === 'boolean' ? (v ? 1 : 0) : v;
  });
  db.query(`UPDATE item SET ${sets}, updated_at = ? WHERE id = ?`).run(...vals, Date.now(), id);
  // Flipping the flag in the popup must add or remove the Important appearance too.
  if ('is_important' in patch) setImportant(db, id, !!patch.is_important);
  const item = getItem(db, id);
  if (item) enqueue(db, id, 'update');
  return item;
}

/**
 * The checkbox only ever means 'done'. Won't-do is reachable from the context menu
 * and the detail popup, never the checkbox — it is a decision, not an achievement.
 */
export function setStatus(
  db: Database,
  id: string,
  status: Status,
  opts: { cascadeChildren?: boolean } = {},
): Item | null {
  const now = Date.now();
  const closed = status === 'open' ? null : now;
  db.query('UPDATE item SET status = ?, closed_at = ?, updated_at = ? WHERE id = ?')
    .run(status, closed, now, id);

  if (opts.cascadeChildren && status !== 'open') {
    db.query('UPDATE item SET status = ?, closed_at = ?, updated_at = ? WHERE parent_id = ? AND deleted_at IS NULL')
      .run(status, closed, now, id);
    for (const c of childrenOf(db, id)) enqueue(db, c.id, 'update');
  }
  enqueue(db, id, status === 'done' ? 'complete' : 'update');
  return getItem(db, id);
}

/** Soft delete. The row is never removed, so an undo is always possible. */
export function softDelete(db: Database, id: string): void {
  const now = Date.now();
  const item = getItem(db, id);
  if (!item) return;
  db.transaction(() => {
    db.query('UPDATE item SET deleted_at = ?, updated_at = ? WHERE id = ? OR parent_id = ?')
      .run(now, now, id, id);
    db.query('INSERT INTO tombstone (item_id, ticktick_id, deleted_at) VALUES (?,?,?)')
      .run(id, item.ticktick_id, now);
  })();
  enqueue(db, id, 'delete');
}

export function restore(db: Database, id: string): Item | null {
  db.transaction(() => {
    db.query('UPDATE item SET deleted_at = NULL, updated_at = ? WHERE id = ? OR parent_id = ?')
      .run(Date.now(), id, id);
    db.query('DELETE FROM tombstone WHERE item_id = ?').run(id);
  })();
  return getItem(db, id);
}

export const childrenOf = (db: Database, parentId: string): Item[] =>
  db.query('SELECT * FROM item WHERE parent_id = ? AND deleted_at IS NULL ORDER BY created_at')
    .all(parentId) as Item[];

/** Two-level cap, enforced here as well as by database triggers. */
function assertCanParent(db: Database, parentId: string, childId?: string) {
  const parent = getItem(db, parentId);
  if (!parent) throw new HttpError(404, 'parent not found');
  if (parent.parent_id) throw new HttpError(422, 'subtasks may not have subtasks (two levels max)');
  if (childId) {
    if (childId === parentId) throw new HttpError(422, 'an item cannot be its own parent');
    const kids = childrenOf(db, childId);
    if (kids.length) throw new HttpError(422, 'a task with subtasks cannot become a subtask');
  }
}

export class HttpError extends Error {
  constructor(public status: number, message: string) { super(message); }
}

// ── state assembly ──────────────────────────────────────────────────────────

export interface Column {
  key: string;
  containerType: ContainerType;
  containerId: string | null;
  rows: { placementId: number; itemId: string; sortOrder: string }[];
}

export function loadState(db: Database, opts: { start: string; days: number }) {
  const settings = getSettings(db);
  const dayMode = (settings['redundancy.day'] as RedundancyMode) ?? 'all';
  const impMode = (settings['redundancy.important'] as RedundancyMode) ?? 'all';
  const showWontDo = settings['wontdo.show'] === 'true';
  const sink = settings['completed.sink'] === 'true';

  const dates = dateRange(opts.start, opts.days);

  const dayRows = visiblePlacements(db, {
    containerType: 'day', mode: dayMode, containerIds: dates,
    includeWontDo: showWontDo, sinkCompleted: sink,
  });
  const impRows = visiblePlacements(db, {
    containerType: 'important', mode: impMode,
    includeWontDo: showWontDo, sinkCompleted: sink,
  });
  // Trays: the Inbox plus any other holding tab. One query serves all of them.
  const trays = db.query('SELECT * FROM tray WHERE deleted_at IS NULL ORDER BY sort_order').all() as any[];
  const trayRows = visiblePlacements(db, {
    containerType: 'inbox', mode: 'all', containerIds: trays.map(t => t.id),
    includeWontDo: showWontDo, sinkCompleted: sink, chronological: false,
  });

  const categories = db.query('SELECT * FROM category WHERE deleted_at IS NULL ORDER BY sort_order').all() as any[];
  // Each sublist carries the two numbers the "All" view can sort by, computed in SQL
  // rather than by counting rows in the browser.
  const sublists = db.query(`
    SELECT s.*,
           (SELECT MAX(p.created_at) FROM placement p
             WHERE p.container_type = 'sublist' AND p.container_id = s.id) AS last_added_at,
           (SELECT COUNT(*) FROM placement p JOIN item i ON i.id = p.item_id
             WHERE p.container_type = 'sublist' AND p.container_id = s.id
               AND i.deleted_at IS NULL AND i.status = 'open') AS open_count
      FROM sublist s
     WHERE s.deleted_at IS NULL
     ORDER BY s.sort_order`).all() as any[];
  const subRows = visiblePlacements(db, {
    containerType: 'sublist', mode: 'all',
    containerIds: sublists.map(s => s.id), includeWontDo: showWontDo, sinkCompleted: sink,
    chronological: false,   // a list is ordered by hand; the clock is a timeline concern
  });

  // Every item referenced anywhere, plus the children of any of them.
  const referenced = new Set([...dayRows, ...impRows, ...subRows, ...trayRows].map(r => r.item_id));
  const items: Record<string, any> = {};
  const collect = (id: string) => {
    if (items[id]) return;
    const it = getItem(db, id);
    if (!it || it.deleted_at) return;
    items[id] = it;
  };
  referenced.forEach(collect);
  // children render nested under a visible parent even without their own placement
  const childrenByParent: Record<string, string[]> = {};
  for (const id of [...referenced]) {
    for (const c of childrenOf(db, id)) {
      collect(c.id);
      (childrenByParent[id] ||= []).push(c.id);
    }
  }
  // a visible child's parent is needed for the "subtask of…" affordance
  for (const id of [...Object.keys(items)]) {
    const pid = items[id].parent_id;
    if (pid && !items[pid]) collect(pid);
  }

  // A list's emoji and colour follow its items everywhere they appear. When an item
  // is filed in several lists the most recently filed one wins the colour, so the
  // answer is always a single colour rather than an arbitrary pick.
  const emojiByItem: Record<string, string[]> = {};
  const listsByItem: Record<string, { id: string; name: string; emoji: string | null; color: string | null }[]> = {};
  const listColorByItem: Record<string, string> = {};
  const listTextureByItem: Record<string, string> = {};
  const byId = Object.fromEntries(sublists.map(s => [s.id, s]));
  const catById = Object.fromEntries(categories.map(c => [c.id, c]));
  // Which categories an item belongs to, via the lists it is filed in. Deduped,
  // because two lists in the same category should not stamp the card twice.
  const categoriesByItem: Record<string, { id: string; name: string; color: string | null }[]> = {};
  for (const r of db.query(
    // created_at alone is not a total order — two placements written in the same
    // millisecond would tie, and "most recently filed wins" would flake. The
    // autoincrement id breaks it deterministically.
    `SELECT p.item_id, p.container_id FROM placement p
      WHERE p.container_type = 'sublist' ORDER BY p.created_at, p.id`,
  ).all() as any[]) {
    const sl = byId[r.container_id];
    if (!sl) continue;
    // The list itself is the tag: name and emoji both travel with the item.
    (listsByItem[r.item_id] ||= []).push({ id: sl.id, name: sl.name, emoji: sl.emoji, color: sl.color });
    if (sl.emoji) (emojiByItem[r.item_id] ||= []).push(sl.emoji);
    if (sl.color) listColorByItem[r.item_id] = sl.color;
    if (sl.texture) listTextureByItem[r.item_id] = sl.texture;

    const cat = catById[sl.category_id];
    if (cat) {
      const seen = (categoriesByItem[r.item_id] ||= []);
      if (!seen.some(c => c.id === cat.id)) seen.push({ id: cat.id, name: cat.name, color: cat.color });
    }
  }

  // A one-line preview so a card can advertise that it has notes, and show them on
  // hover without a round trip.
  for (const it of Object.values(items) as any[]) {
    const text = toPlainText(it.notes_doc);
    it.note_preview = text ? text.slice(0, 400) : null;
  }

  const hidden = hiddenPlacementIds(db, {
    day: dayMode, important: impMode, sublist: 'all', kanban: 'all',
  } as Record<ContainerType, RedundancyMode>);

  // How many appearances each item has, so the UI can show "also on Tue, Thu".
  const appearances: Record<string, { type: ContainerType; id: string | null }[]> = {};
  for (const r of db.query('SELECT item_id, container_type, container_id FROM placement').all() as any[])
    (appearances[r.item_id] ||= []).push({ type: r.container_type, id: r.container_id });

  const column = (ct: ContainerType, cid: string | null, rows: any[]): Column => ({
    key: cid ?? ct,
    containerType: ct,
    containerId: cid,
    rows: dedupeNestedChildren(
      rows.filter(r => (r.container_id ?? null) === cid)
        .map(r => ({ placementId: r.id, itemId: r.item_id, sortOrder: r.sort_order })),
      items,
    ),
  });

  return {
    settings,
    range: { start: opts.start, days: opts.days, dates },
    items,
    childrenByParent,
    emojiByItem,
    listsByItem,
    categoriesByItem,
    listColorByItem,
    listTextureByItem,
    appearances,
    hiddenPlacements: [...hidden],
    important: column('important', null, impRows),
    trays: trays.map(t => ({ ...t, ...column('inbox', t.id, trayRows) })),
    days: dates.map(d => column('day', d, dayRows)),
    categories: categories.map(c => ({
      ...c,
      sublists: sublists.filter(s => s.category_id === c.id)
        .map(s => ({ ...s, ...column('sublist', s.id, subRows) })),
    })),
  };
}

/**
 * A child renders nested beneath its parent. If it also holds its own placement in
 * the *same* container, drop the standalone row so it isn't drawn twice. A placement
 * in a different container still renders in its own right — which is exactly the
 * behaviour the brief asks for and needs no extra machinery.
 */
function dedupeNestedChildren(
  rows: { placementId: number; itemId: string; sortOrder: string }[],
  items: Record<string, any>,
) {
  const present = new Set(rows.map(r => r.itemId));
  return rows.filter(r => {
    const pid = items[r.itemId]?.parent_id;
    return !(pid && present.has(pid));
  });
}

export function dateRange(start: string, days: number): string[] {
  const out: string[] = [];
  const [y, m, d] = start.split('-').map(Number);
  const cur = new Date(y, m - 1, d);
  for (let i = 0; i < days; i++) {
    out.push(`${cur.getFullYear()}-${String(cur.getMonth() + 1).padStart(2, '0')}-${String(cur.getDate()).padStart(2, '0')}`);
    cur.setDate(cur.getDate() + 1);
  }
  return out;
}

export { place };
