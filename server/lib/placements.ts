import type { Database } from 'bun:sqlite';
import { generateKeyBetween, generateNKeysBetween } from 'fractional-indexing';
import { enqueue } from '../sync/queue.ts';

export type ContainerType = 'day' | 'sublist' | 'important' | 'kanban';
export type RedundancyMode = 'all' | 'latest';

export interface Placement {
  id: number;
  item_id: string;
  container_type: ContainerType;
  container_id: string | null;
  sort_order: string;
  created_at: number;
}

// ── ordering ────────────────────────────────────────────────────────────────
// Fractional indexing: a drop writes one row. We never reindex a list.

export function keyBetween(a: string | null, b: string | null): string {
  return generateKeyBetween(a ?? null, b ?? null);
}
export function keysAfter(a: string | null, n: number): string[] {
  return generateNKeysBetween(a ?? null, null, n);
}

/** sort_order that lands an item at the end of a container. */
export function endOf(db: Database, ct: ContainerType, cid: string | null): string {
  const row = db
    .query(
      `SELECT sort_order FROM placement
        WHERE container_type = ? AND IFNULL(container_id,'') = IFNULL(?,'')
        ORDER BY sort_order DESC LIMIT 1`,
    )
    .get(ct, cid) as { sort_order: string } | null;
  return keyBetween(row?.sort_order ?? null, null);
}

/** sort_order that lands an item between two existing placements (either may be null). */
export function orderBetween(
  db: Database,
  ct: ContainerType,
  cid: string | null,
  beforeId: number | null,
  afterId: number | null,
): string {
  const get = (id: number | null) =>
    id == null
      ? null
      : ((db.query('SELECT sort_order FROM placement WHERE id = ?').get(id) as any)?.sort_order ?? null);
  return keyBetween(get(beforeId), get(afterId));
}

// ── writes ──────────────────────────────────────────────────────────────────

/**
 * Place an item into a container.
 *
 * This is the ONLY way placements are created. It never deletes another placement:
 * dragging from a sublist to a day, or into Important, leaves the original in place
 * and the item then exists in both. The redundancy setting decides what is *rendered*
 * (see visiblePlacements) and is never allowed to influence what is stored.
 *
 * Re-dropping into a container the item already occupies re-stamps sort_order and
 * created_at rather than duplicating, so "latest wins" follows the most recent drag.
 */
export function place(
  db: Database,
  opts: {
    itemId: string;
    containerType: ContainerType;
    containerId?: string | null;
    sortOrder?: string;
    beforeId?: number | null;
    afterId?: number | null;
    at?: number;
  },
): Placement {
  const cid = opts.containerId ?? null;
  const now = opts.at ?? Date.now();
  const sort =
    opts.sortOrder ??
    (opts.beforeId != null || opts.afterId != null
      ? orderBetween(db, opts.containerType, cid, opts.beforeId ?? null, opts.afterId ?? null)
      : endOf(db, opts.containerType, cid));

  db.query(
    `INSERT INTO placement (item_id, container_type, container_id, sort_order, created_at)
     VALUES (?, ?, ?, ?, ?)
     ON CONFLICT(item_id, container_type, IFNULL(container_id,''))
     DO UPDATE SET sort_order = excluded.sort_order, created_at = excluded.created_at`,
  ).run(opts.itemId, opts.containerType, cid, sort, now);

  // A day column IS the due date. Without this, an item dragged onto Tuesday would
  // never reach the phone, which is the entire reason sync exists. When an item has
  // several day placements the newest one wins — the same "latest" rule the
  // redundancy filter uses.
  if (opts.containerType === 'day' && cid) syncDueDate(db, opts.itemId);

  return db
    .query(
      `SELECT * FROM placement
        WHERE item_id = ? AND container_type = ? AND IFNULL(container_id,'') = IFNULL(?,'')`,
    )
    .get(opts.itemId, opts.containerType, cid) as Placement;
}

/**
 * Recompute an item's due_date from its most recent day placement, or clear it when
 * it no longer sits on any day. Runs on every day placement change so the item's own
 * date and its position on the timeline can never disagree.
 */
export function syncDueDate(db: Database, itemId: string): void {
  const latest = db
    .query(
      `SELECT container_id FROM placement
        WHERE item_id = ? AND container_type = 'day'
        ORDER BY created_at DESC, id DESC LIMIT 1`,
    )
    .get(itemId) as { container_id: string } | null;

  const current = (db.query('SELECT due_date FROM item WHERE id = ?').get(itemId) as any)?.due_date ?? null;
  const next = latest?.container_id ?? null;
  if (current === next) return;

  db.query('UPDATE item SET due_date = ?, updated_at = ? WHERE id = ?').run(next, Date.now(), itemId);
  enqueue(db, itemId, 'update');
}

/**
 * Remove a single appearance. This is an explicit user action ("remove from this
 * day"), never a side effect of a drag and never a consequence of the redundancy
 * setting.
 */
export function unplace(db: Database, placementId: number): void {
  const row = db.query('SELECT item_id, container_type FROM placement WHERE id = ?').get(placementId) as any;
  db.query('DELETE FROM placement WHERE id = ?').run(placementId);
  if (row?.container_type === 'day') syncDueDate(db, row.item_id);
}

// ── the display predicate ───────────────────────────────────────────────────

/**
 * The redundancy toggle, expressed once, at query time.
 *
 *   'all'    → every placement renders.
 *   'latest' → only the most recent placement per (item, container_type) renders;
 *              the rest are hidden, not deleted. Flipping back restores them exactly.
 *
 * Ranking happens over ALL placements of that container_type before any container
 * filter is applied. That ordering matters: if an item's newest placement is on a
 * day outside the visible window, 'latest' must hide its older in-window placement
 * rather than promoting it. Ranking after filtering would silently do the wrong thing.
 */
export function visiblePlacements(
  db: Database,
  opts: {
    containerType: ContainerType;
    mode?: RedundancyMode;
    containerIds?: (string | null)[];
    includeWontDo?: boolean;
    includeDone?: boolean;
    sinkCompleted?: boolean;
  },
): (Placement & { item_id: string })[] {
  const mode = opts.mode ?? 'all';
  const params: any[] = [opts.containerType];

  let containerClause = '';
  if (opts.containerIds) {
    if (opts.containerIds.length === 0) return [];
    containerClause = ` AND IFNULL(r.container_id,'') IN (${opts.containerIds.map(() => '?').join(',')})`;
    params.push(...opts.containerIds.map(c => c ?? ''));
  }

  let statusClause = '';
  if (!opts.includeWontDo) statusClause += " AND i.status <> 'wont_do'";
  if (opts.includeDone === false) statusClause += " AND i.status <> 'done'";

  const sink = opts.sinkCompleted
    ? "CASE WHEN i.status = 'open' THEN 0 ELSE 1 END, "
    : '';

  return db
    .query(
      `WITH ranked AS (
         SELECT p.*,
                ROW_NUMBER() OVER (
                  PARTITION BY p.item_id, p.container_type
                  ORDER BY p.created_at DESC, p.id DESC
                ) AS rn
           FROM placement p
       )
       SELECT r.id, r.item_id, r.container_type, r.container_id, r.sort_order, r.created_at
         FROM ranked r
         JOIN item i ON i.id = r.item_id
        WHERE r.container_type = ?
          AND i.deleted_at IS NULL
          ${containerClause}
          ${statusClause}
          AND (${mode === 'latest' ? 'r.rn = 1' : '1'})
        ORDER BY r.container_id, ${sink}r.sort_order`,
    )
    .all(...params) as any;
}

/** Every appearance of one item, for the detail popup's "appears in" list. */
export function placementsOf(db: Database, itemId: string): Placement[] {
  return db
    .query('SELECT * FROM placement WHERE item_id = ? ORDER BY container_type, created_at')
    .all(itemId) as any;
}

/** Which appearances the current settings would hide — drives the "also in…" hint. */
export function hiddenPlacementIds(db: Database, mode: Record<ContainerType, RedundancyMode>): Set<number> {
  const hidden = new Set<number>();
  for (const [ct, m] of Object.entries(mode) as [ContainerType, RedundancyMode][]) {
    if (m !== 'latest') continue;
    const rows = db
      .query(
        `WITH ranked AS (
           SELECT p.id, ROW_NUMBER() OVER (
             PARTITION BY p.item_id, p.container_type
             ORDER BY p.created_at DESC, p.id DESC) AS rn
           FROM placement p WHERE p.container_type = ?
         ) SELECT id FROM ranked WHERE rn > 1`,
      )
      .all(ct) as { id: number }[];
    for (const r of rows) hidden.add(r.id);
  }
  return hidden;
}
