import type { Database } from 'bun:sqlite';
import { generateKeyBetween, generateNKeysBetween } from 'fractional-indexing';
import { enqueue } from '../sync/queue.ts';

export type ContainerType = 'day' | 'sublist' | 'important' | 'kanban' | 'inbox';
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

/**
 * Minutes into the day an item reads as: its clock, the middle of its part of the
 * day, or the very end when it has neither. Used both to seed a new card's position
 * and (when the strict setting is on) to order a column outright.
 */
export const CLOCK_MINUTES = `
    CASE
      WHEN i.due_time IS NOT NULL
        THEN CAST(substr(i.due_time, 1, 2) AS INTEGER) * 60 + CAST(substr(i.due_time, 4, 2) AS INTEGER)
      WHEN i.daypart = 'morning'   THEN 540
      WHEN i.daypart = 'afternoon' THEN 840
      WHEN i.daypart = 'evening'   THEN 1080
      WHEN i.daypart = 'night'     THEN 1260
      ELSE 1440
    END`;

/**
 * sort_order that drops an item into a day at the spot its clock argues for: just
 * above the first card currently rendering later than it.
 *
 * The clock SEEDS a position; it does not own it. Scanning in rendered (sort_order)
 * order rather than clock order is what makes that safe — once a card has been
 * dragged somewhere the clock disagrees with, the two orders diverge, and picking
 * neighbours out of clock order could hand `keyBetween` a pair that is backwards.
 */
export function chronoOrder(db: Database, containerId: string | null, itemId: string): string {
  const mins =
    (db.query(`SELECT ${CLOCK_MINUTES} AS m FROM item i WHERE i.id = ?`).get(itemId) as any)?.m ?? 1440;
  const rows = db
    .query(
      `SELECT p.sort_order AS s, ${CLOCK_MINUTES} AS m
         FROM placement p JOIN item i ON i.id = p.item_id
        WHERE p.container_type = 'day' AND IFNULL(p.container_id,'') = IFNULL(?,'')
          AND i.deleted_at IS NULL AND p.item_id <> ?
        ORDER BY p.sort_order`,
    )
    .all(containerId, itemId) as { s: string; m: number }[];

  let i = rows.findIndex(r => r.m > mins);
  if (i < 0) i = rows.length;
  return keyBetween(rows[i - 1]?.s ?? null, rows[i]?.s ?? null);
}

/**
 * Re-seat every day appearance of an item at its clock position. Called when the
 * time or daypart changes, because saying "this is at 4pm" is a statement about
 * where it belongs — unlike every other edit, which leaves the hand order alone.
 */
export function reslotByClock(db: Database, itemId: string): void {
  const rows = db
    .query("SELECT container_id FROM placement WHERE item_id = ? AND container_type = 'day'")
    .all(itemId) as { container_id: string | null }[];
  for (const r of rows)
    db.query(
      `UPDATE placement SET sort_order = ?
        WHERE item_id = ? AND container_type = 'day' AND IFNULL(container_id,'') = IFNULL(?,'')`,
    ).run(chronoOrder(db, r.container_id, itemId), itemId, r.container_id);
}

// ── writes ──────────────────────────────────────────────────────────────────

/**
 * Place an item into a container.
 *
 * Copy vs move is decided by whether the drag crosses *kinds* of container:
 *
 *   - Across kinds (a sublist onto a day, anything into Important) it COPIES. The
 *     item now exists in both, which is what the brief asks for: filing something
 *     under Reading and also scheduling it for Tuesday are two different statements.
 *   - Within one kind (Monday to Wednesday, Admin to Shipping) it MOVES. Nobody
 *     means "this is due on two days" or "this lives in two categories"; they mean
 *     they changed their mind. Pass `from` to get this.
 *
 * Re-dropping into the same container re-stamps sort_order and created_at rather
 * than duplicating, so it is a plain reorder.
 *
 * The redundancy setting still only decides what is *rendered* (see
 * visiblePlacements) and never influences what is stored.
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
    /** Where the drag started. Same kind of container => this is a move, not a copy. */
    from?: { containerType: ContainerType; containerId: string | null } | null;
  },
): Placement {
  const cid = opts.containerId ?? null;

  // A move within one kind of container: drop the old appearance first, so the
  // item does not end up smeared across two days it was never meant to be on.
  // Trays (the Inbox and its sibling tabs) are staging areas, not homes.
  //   · Dragging OUT of a tray empties it — triage means the item leaves, otherwise
  //     the Inbox never drains.
  //   · Dragging a DAY into a tray also moves: parking something for later is exactly
  //     the act of taking it off that day.
  // Filing is different: a sublist dragged into a tray still copies, because being
  // filed under Reading and flagged to look at later are both true at once.
  const from = opts.from;
  if (from && from.containerType === 'inbox' && opts.containerType !== 'inbox') {
    db.query("DELETE FROM placement WHERE item_id = ? AND container_type = 'inbox'").run(opts.itemId);
  }
  if (from && from.containerType === 'day' && opts.containerType === 'inbox') {
    db.query("DELETE FROM placement WHERE item_id = ? AND container_type = 'day' AND container_id = ?")
      .run(opts.itemId, from.containerId ?? null);
    syncDueDate(db, opts.itemId);
  }
  if (from && from.containerType === opts.containerType && (from.containerId ?? null) !== cid) {
    db.query(
      `DELETE FROM placement
        WHERE item_id = ? AND container_type = ? AND IFNULL(container_id,'') = IFNULL(?,'')`,
    ).run(opts.itemId, from.containerType, from.containerId ?? null);
  }
  // Putting an overdue card on a different day is a decision about it, so it stops
  // being late. Reordering it within the day it rolled onto is not.
  if (opts.containerType === 'day' && cid)
    db.query('UPDATE item SET overdue_since = NULL WHERE id = ? AND overdue_since IS NOT NULL AND IFNULL(due_date,\'\') <> ?')
      .run(opts.itemId, cid);

  const now = opts.at ?? Date.now();
  const sort =
    opts.sortOrder ??
    (opts.beforeId != null || opts.afterId != null
      ? orderBetween(db, opts.containerType, cid, opts.beforeId ?? null, opts.afterId ?? null)
      // No position asked for: a day seats the card by its clock, everything else
      // appends. A drag always names its position, so this only fires on capture.
      : opts.containerType === 'day' && cid
        ? chronoOrder(db, cid, opts.itemId)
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
  // The Important column and the important flag are the same fact stated two ways.
  if (opts.containerType === 'important') setImportant(db, opts.itemId, true);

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
  if (row?.container_type === 'important') setImportant(db, row.item_id, false);
}

/**
 * Keep `is_important` and the Important placement in step, in both directions.
 * Dragging something into Important marks it important; taking it out unmarks it;
 * and flipping the flag in the detail popup adds or removes the appearance. They are
 * one fact, so they must never be able to disagree.
 */
export function setImportant(db: Database, itemId: string, important: boolean): void {
  const cur = (db.query('SELECT is_important FROM item WHERE id = ?').get(itemId) as any)?.is_important;
  if (cur === undefined) return;
  if (!!cur !== important)
    db.query('UPDATE item SET is_important = ?, updated_at = ? WHERE id = ?')
      .run(important ? 1 : 0, Date.now(), itemId);

  const has = db
    .query("SELECT id FROM placement WHERE item_id = ? AND container_type = 'important'")
    .get(itemId) as any;

  if (important && !has) {
    db.query(
      `INSERT INTO placement (item_id, container_type, container_id, sort_order, created_at)
       VALUES (?, 'important', NULL, ?, ?)`,
    ).run(itemId, endOf(db, 'important', null), Date.now());
  } else if (!important && has) {
    db.query('DELETE FROM placement WHERE id = ?').run(has.id);
  }
}

/**
 * One-time backfill for boards written before the hand order existed.
 *
 * Until now a day was sorted by the clock at query time, so sort_order carried
 * capture order and nothing else. Now that sort_order is what renders, it has to be
 * given the arrangement the board was already showing — otherwise upgrading would
 * shuffle every column for no reason the user asked for.
 */
export function bakeClockOrder(db: Database): void {
  for (const ct of ['day', 'important'] as const) {
    const rows = db
      .query(
        `SELECT p.id, IFNULL(p.container_id,'') AS c
           FROM placement p JOIN item i ON i.id = p.item_id
          WHERE p.container_type = ?
          ORDER BY c, ${CLOCK_MINUTES}, p.sort_order`,
      )
      .all(ct) as { id: number; c: string }[];

    const byContainer = new Map<string, number[]>();
    for (const r of rows) {
      if (!byContainer.has(r.c)) byContainer.set(r.c, []);
      byContainer.get(r.c)!.push(r.id);
    }

    const upd = db.query('UPDATE placement SET sort_order = ? WHERE id = ?');
    for (const ids of byContainer.values()) {
      const keys = keysAfter(null, ids.length);
      ids.forEach((id, i) => upd.run(keys[i], id));
    }
  }
}

/**
 * What "latest" competes across. The days and the Important column are one timeline —
 * an item on Tuesday that you then flag Important is the same plan restated, so
 * "latest only" shows it in whichever you did most recently. Lists and trays are
 * filing, not planning, and each stays its own group: being filed under Reading never
 * hides a card from the day it is scheduled on.
 *
 * (Ranking per container_type alone made the toggle inert once a drag between days
 * started to move rather than copy: nothing ever had two day appearances to collapse.)
 */
const SURFACE = `CASE WHEN p.container_type IN ('day', 'important') THEN 'timeline' ELSE p.container_type END`;

// ── the display predicate ───────────────────────────────────────────────────

/**
 * The redundancy toggle, expressed once, at query time.
 *
 *   'all'    → every placement renders.
 *   'latest' → only the most recent placement per (item, SURFACE) renders;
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
    /** Set true to make the clock outrank the hand order (the strict timeline mode). */
    clockFirst?: boolean;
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

  // Won't-do always sinks: it is a decision that has been made, and it should stop
  // consuming attention without being erased. Completed sinking is a setting.
  const statusRank = opts.sinkCompleted
    ? "CASE i.status WHEN 'open' THEN 0 WHEN 'done' THEN 1 ELSE 2 END, "
    : "CASE WHEN i.status = 'wont_do' THEN 1 ELSE 0 END, ";

  // Ordinarily the hand wins: sort_order alone decides, and the clock has already had
  // its say by seating the card when it arrived (chronoOrder). Under the strict
  // setting the clock outranks the hand instead, and a drag cannot move a timed card
  // out of its slot at all.
  const timeRank = opts.clockFirst ? `${CLOCK_MINUTES}, ` : '';

  return db
    .query(
      `WITH ranked AS (
         SELECT p.*,
                ROW_NUMBER() OVER (
                  PARTITION BY p.item_id, ${SURFACE}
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
        ORDER BY r.container_id, ${statusRank}${timeRank}r.sort_order`,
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
           SELECT p.id, p.container_type, ROW_NUMBER() OVER (
             PARTITION BY p.item_id, ${SURFACE}
             ORDER BY p.created_at DESC, p.id DESC) AS rn
           FROM placement p
         ) SELECT id FROM ranked WHERE container_type = ? AND rn > 1`,
      )
      .all(ct) as { id: number }[];
    for (const r of rows) hidden.add(r.id);
  }
  return hidden;
}
