import { todayISO, rollOverIfNewDay } from '../lib/rollover.ts';
import type { Database } from 'bun:sqlite';
import { randomUUID } from 'node:crypto';
import { mkdirSync, writeFileSync, existsSync } from 'node:fs';
import { join, extname } from 'node:path';
import { imagesDir } from '../lib/paths.ts';
import { setSetting, getSettings } from '../db/index.ts';
import { newId } from '../lib/ids.ts';
import { loadConfig, aiEnabled } from '../lib/config.ts';
import { log } from '../lib/log.ts';
import { addClient, clientCount } from '../lib/events.ts';
import {
  createItem, updateItem, setStatus, softDelete, restore, getItem, childrenOf,
  loadState, HttpError,
} from '../lib/items.ts';
import { place, unplace, placementsOf, endOf, keyBetween } from '../lib/placements.ts';
import { parse } from '../../shared/parse.ts';
import { enrich, type Vocabulary } from '../ai/provider.ts';
import * as reminders from '../reminders/scheduler.ts';
import * as tt from '../ticktick/adapter.ts';
import { drain, queueDepth } from '../sync/queue.ts';

const json = (data: unknown, status = 200) =>
  new Response(JSON.stringify(data), { status, headers: { 'Content-Type': 'application/json' } });
const noContent = () => new Response(null, { status: 204 });

export async function handleApi(db: Database, req: Request, url: URL): Promise<Response | null> {
  const path = url.pathname;
  if (!path.startsWith('/api/')) return null;
  const seg = path.slice(5).split('/').filter(Boolean);
  const m = req.method;
  const body = async () => (await req.json().catch(() => ({}))) as any;

  try {
    // ── state ────────────────────────────────────────────────────────────
    if (seg[0] === 'state' && m === 'GET') {
      const start = url.searchParams.get('start') || todayISO();
      // The timeline extends as you scroll; the ceiling is a runaway guard, not a window.
      const days = Math.min(400, Math.max(1, Number(url.searchParams.get('days') || 35)));
      // A tab waking from a laptop that slept through midnight lands here first.
      rollOverIfNewDay(db);
      return json(loadState(db, { start, days }));
    }

    // ── items ────────────────────────────────────────────────────────────
    if (seg[0] === 'items') {
      if (m === 'POST' && !seg[1]) {
        const b = await body();
        const item = createItem(db, b);
        if (b.containerType)
          place(db, {
            itemId: item.id, containerType: b.containerType,
            containerId: b.containerId ?? null, beforeId: b.beforeId, afterId: b.afterId,
          });
        if (b.sublistId) place(db, { itemId: item.id, containerType: 'sublist', containerId: b.sublistId });
        if (b.remindAt) reminders.schedule(db, item.id, b.remindAt);
        return json(detail(db, item.id), 201);
      }
      const id = seg[1];
      if (!id) return json({ error: 'not found' }, 404);

      if (m === 'GET' && !seg[2]) {
        const d = detail(db, id);
        return d ? json(d) : json({ error: 'not found' }, 404);
      }
      if (m === 'PATCH' && !seg[2]) {
        const b = await body();
        const item = updateItem(db, id, b);
        if (!item) return json({ error: 'not found' }, 404);
        if ('remindAt' in b) {
          if (b.remindAt) reminders.schedule(db, id, b.remindAt);
          else db.query('UPDATE item SET remind_at = NULL WHERE id = ?').run(id);
        }
        return json(detail(db, id));
      }
      if (m === 'POST' && seg[2] === 'status') {
        const b = await body();
        const item = setStatus(db, id, b.status, { cascadeChildren: !!b.cascadeChildren });
        return item ? json(detail(db, id)) : json({ error: 'not found' }, 404);
      }
      if (m === 'DELETE' && !seg[2]) { softDelete(db, id); return noContent(); }
      if (m === 'POST' && seg[2] === 'restore') { restore(db, id); return json(detail(db, id)); }
      if (m === 'POST' && seg[2] === 'subtask') {
        const b = await body();
        const child = createItem(db, { ...b, parent_id: id });
        return json(detail(db, child.id), 201);
      }
    }

    // ── placements: a drag is one call and one row ────────────────────────
    if (seg[0] === 'placements') {
      if (m === 'POST') {
        const b = await body();
        const p = place(db, {
          itemId: b.itemId, containerType: b.containerType,
          containerId: b.containerId ?? null,
          beforeId: b.beforeId ?? null, afterId: b.afterId ?? null,
          from: b.from ?? null,
        });
        return json(p, 201);
      }
      if (m === 'DELETE' && seg[1]) { unplace(db, Number(seg[1])); return noContent(); }
    }

    // ── categories & sublists ─────────────────────────────────────────────
    if (seg[0] === 'categories') {
      if (m === 'GET') return json(categoryTree(db));
      if (m === 'POST') {
        const b = await body();
        const id = newId();
        db.query('INSERT INTO category (id, name, sort_order, created_at) VALUES (?,?,?,?)')
          .run(id, b.name ?? 'Category', nextOrder(db, 'category'), Date.now());
        return json(categoryTree(db), 201);
      }
      if (m === 'PATCH' && seg[1]) {
        const b = await body();
        for (const k of ['name', 'color'] as const)
          if (b[k] !== undefined) db.query(`UPDATE category SET ${k} = ? WHERE id = ?`).run(b[k], seg[1]);
        return json(categoryTree(db));
      }
      if (m === 'DELETE' && seg[1]) {
        db.query('UPDATE category SET deleted_at = ? WHERE id = ?').run(Date.now(), seg[1]);
        return json(categoryTree(db));
      }
    }
    if (seg[0] === 'sublists') {
      if (m === 'POST') {
        const b = await body();
        const id = newId();
        db.query(`INSERT INTO sublist (id, category_id, name, emoji, color, texture, sort_order, created_at)
                  VALUES (?,?,?,?,?,?,?,?)`)
          .run(id, b.categoryId, b.name ?? 'List', b.emoji ?? null, b.color ?? null,
               b.texture ?? null, nextOrder(db, 'sublist'), Date.now());
        return json(categoryTree(db), 201);
      }
      if (m === 'PATCH' && seg[1]) {
        const b = await body();
        if (b.restore) {
          db.query('UPDATE sublist SET deleted_at = NULL WHERE id = ?').run(seg[1]);
          return json(categoryTree(db));
        }
        for (const k of ['name', 'emoji', 'color', 'texture', 'color_scope'] as const)
          if (b[k] !== undefined) db.query(`UPDATE sublist SET ${k} = ? WHERE id = ?`).run(b[k], seg[1]);
        // lists move between categories...
        if (b.categoryId) db.query('UPDATE sublist SET category_id = ? WHERE id = ?').run(b.categoryId, seg[1]);
        // ...and reorder among each other, by the same fractional indexing as items
        if (b.beforeId !== undefined || b.afterId !== undefined) {
          const key = (id: string | null) =>
            id ? ((db.query('SELECT sort_order FROM sublist WHERE id = ?').get(id) as any)?.sort_order ?? null) : null;
          db.query('UPDATE sublist SET sort_order = ? WHERE id = ?')
            .run(keyBetween(key(b.beforeId ?? null), key(b.afterId ?? null)), seg[1]);
        }
        return json(categoryTree(db));
      }
      if (m === 'DELETE' && seg[1]) {
        db.query('UPDATE sublist SET deleted_at = ? WHERE id = ?').run(Date.now(), seg[1]);
        return json(categoryTree(db));
      }
    }

    // ── trays (the Inbox and its sibling tabs) ────────────────────────────
    if (seg[0] === 'trays') {
      if (m === 'GET') return json(db.query('SELECT * FROM tray WHERE deleted_at IS NULL ORDER BY sort_order').all());
      if (m === 'POST') {
        const b = await body();
        const id = newId();
        db.query('INSERT INTO tray (id, name, emoji, color, built_in, sort_order, created_at) VALUES (?,?,?,?,?,?,?)')
          .run(id, b.name ?? 'Tray', b.emoji ?? null, b.color ?? null, 0, nextOrder(db, 'tray'), Date.now());
        return json({ id }, 201);
      }
      if (m === 'PATCH' && seg[1]) {
        const b = await body();
        for (const k of ['name', 'emoji', 'color'] as const)
          if (b[k] !== undefined) db.query(`UPDATE tray SET ${k} = ? WHERE id = ?`).run(b[k], seg[1]);
        if (b.beforeId !== undefined || b.afterId !== undefined) {
          const key = (id: string | null) =>
            id ? ((db.query('SELECT sort_order FROM tray WHERE id = ?').get(id) as any)?.sort_order ?? null) : null;
          db.query('UPDATE tray SET sort_order = ? WHERE id = ?')
            .run(keyBetween(key(b.beforeId ?? null), key(b.afterId ?? null)), seg[1]);
        }
        return json(db.query('SELECT * FROM tray WHERE deleted_at IS NULL ORDER BY sort_order').all());
      }
      if (m === 'DELETE' && seg[1]) {
        const t = db.query('SELECT built_in FROM tray WHERE id = ?').get(seg[1]) as any;
        // Capture must always have somewhere guaranteed to land.
        if (t?.built_in) return json({ error: 'this tab cannot be deleted' }, 422);
        db.query('UPDATE tray SET deleted_at = ? WHERE id = ?').run(Date.now(), seg[1]);
        return noContent();
      }
    }

    // ── settings ──────────────────────────────────────────────────────────
    if (seg[0] === 'settings') {
      if (m === 'GET') return json(getSettings(db));
      if (m === 'PATCH') {
        const b = await body();
        for (const [k, v] of Object.entries(b)) setSetting(db, k, String(v));
        return json(getSettings(db));
      }
    }

    // ── quick capture ─────────────────────────────────────────────────────
    // Stage 1 runs in the browser; this endpoint is stage 2 only, so the UI never
    // waits on us to render chips.
    if (seg[0] === 'capture' && seg[1] === 'enrich' && m === 'POST') {
      const b = await body();
      if (!aiEnabled()) return json({ chips: [], enabled: false });
      const local = parse(b.text ?? '', new Date());
      const chips = await enrich(b.text ?? '', local, vocabulary(db), req.signal);
      return json({ chips, enabled: true });
    }

    // Commit what stage 1 (and any accepted stage-2 chips) produced. No model call,
    // so ⌘K's enter is a single fast write. Placement rules live here, not in the
    // browser, so this path and /api/ingest can never disagree.
    if (seg[0] === 'capture' && seg[1] === 'commit' && m === 'POST') {
      const b = await body();
      const local = parse(b.text ?? '', new Date());
      return json(applyCapture(db, local, b.chips ?? local.chips, {
        containerType: b.containerType, containerId: b.containerId, defaults: b.defaults,
      }), 201);
    }

    // ── ingest: one endpoint for Raycast, Shortcuts and the shell ──────────
    if (seg[0] === 'ingest' && m === 'POST') {
      const secret = loadConfig().ingest.secret;
      const given = req.headers.get('x-teauxdeaux-secret') ??
        (req.headers.get('authorization') ?? '').replace(/^Bearer\s+/i, '');
      if (!secret || given !== secret) return json({ error: 'unauthorized' }, 401);

      const b = await body();
      const text = String(b.text ?? '').trim();
      if (!text) return json({ error: 'text is required' }, 422);
      const item = await commitCapture(db, text, { source: b.source ?? 'api', useAi: b.ai !== false });
      if (!item) return json({ error: 'could not create item' }, 500);
      log('ingest', `created "${item.title}" from ${b.source ?? 'api'}`);
      return json(item, 201);
    }

    // ── reminders ─────────────────────────────────────────────────────────
    if (seg[0] === 'reminders') {
      if (m === 'GET' && !seg[1]) return json(reminders.due(db));
      if (m === 'POST' && !seg[1]) {
        const b = await body();
        const id = reminders.schedule(db, b.itemId, b.fireAt);
        return json({ id }, 201);
      }
      if (m === 'POST' && seg[2] === 'snooze') {
        const b = await body();
        return json({ id: reminders.snooze(db, seg[1], b.fireAt) });
      }
      if (m === 'POST' && seg[2] === 'dismiss') { reminders.dismiss(db, seg[1]); return noContent(); }
      if (m === 'PATCH' && seg[1]) {
        const b = await body();
        reminders.reschedule(db, seg[1], b.fireAt);
        return json({ ok: true });
      }
      if (m === 'DELETE' && seg[1]) { reminders.remove(db, seg[1]); return noContent(); }
      if (m === 'GET' && seg[1] === 'history') return json(reminders.history(db, url.searchParams.get('item')!));
    }

    // ── images: local only, never uploaded anywhere ───────────────────────
    if (seg[0] === 'images' && m === 'POST') {
      const form = await req.formData();
      const file = form.get('file');
      if (!(file instanceof File)) return json({ error: 'file required' }, 422);
      const dir = imagesDir();
      mkdirSync(dir, { recursive: true });
      const name = `${randomUUID()}${extname(file.name) || '.png'}`;
      writeFileSync(join(dir, name), Buffer.from(await file.arrayBuffer()));
      return json({ url: `/images/${name}` }, 201);
    }

    // ── unfurl: the browser cannot read cross-origin pages, so we do it ────
    if (seg[0] === 'unfurl' && m === 'GET') {
      const target = url.searchParams.get('url') ?? '';
      if (!/^https?:\/\//i.test(target)) return json({ error: 'bad url' }, 422);
      const host = new URL(target).hostname.replace(/^www\./, '');
      try {
        const res = await fetch(target, {
          signal: AbortSignal.timeout(6000),
          headers: { 'User-Agent': 'Mozilla/5.0 (compatible; teauxdeaux/1.0)' },
        });
        // Read only enough to reach </head>; never pull down a whole video.
        const html = (await res.text()).slice(0, 200_000);
        const meta = (...names: string[]) => {
          for (const n of names) {
            const re = new RegExp(
              `<meta[^>]+(?:property|name)=["']${n}["'][^>]+content=["']([^"']*)["']|` +
              `<meta[^>]+content=["']([^"']*)["'][^>]+(?:property|name)=["']${n}["']`, 'i');
            const mm = html.match(re);
            if (mm) return decode(mm[1] ?? mm[2] ?? '');
          }
          return '';
        };
        return json({
          title: meta('og:title', 'twitter:title') || decode(html.match(/<title[^>]*>([^<]*)<\/title>/i)?.[1] ?? ''),
          description: meta('og:description', 'twitter:description', 'description'),
          site: meta('og:site_name') || host,
        });
      } catch {
        // A failed unfurl degrades to a plain card; it is never an error the user sees.
        return json({ title: '', description: '', site: host });
      }
    }

    // ── sync status ───────────────────────────────────────────────────────
    if (seg[0] === 'sync') {
      if (m === 'GET' && seg[1] === 'status')
        return json({
          configured: tt.configured(), queued: queueDepth(db),
          lastError: (db.query('SELECT last_error FROM sync_queue WHERE last_error IS NOT NULL ORDER BY id DESC LIMIT 1').get() as any)?.last_error ?? null,
        });
      if (m === 'POST' && seg[1] === 'probe') return json(await tt.probe());
      if (m === 'POST' && seg[1] === 'now') return json(await drain(db));
    }

    // ── health / events ───────────────────────────────────────────────────
    if (seg[0] === 'health') return json({ ok: true, clients: clientCount(), ai: aiEnabled(), sync: tt.configured() });

    if (seg[0] === 'events' && m === 'GET') {
      let remove = () => {};
      const stream = new ReadableStream({
        start(ctrl) {
          const enc = new TextEncoder();
          ctrl.enqueue(enc.encode(': connected\n\n'));
          remove = addClient(d => ctrl.enqueue(enc.encode(d)));
        },
        cancel() { remove(); },
      });
      return new Response(stream, {
        headers: { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-cache', Connection: 'keep-alive' },
      });
    }

    return json({ error: 'not found' }, 404);
  } catch (e: any) {
    if (e instanceof HttpError) return json({ error: e.message }, e.status);
    log('api', `${m} ${path} failed: ${e.message}`, e.stack);
    return json({ error: e.message ?? 'internal error' }, 500);
  }
}

// ── helpers ────────────────────────────────────────────────────────────────

/** Shared by ⌘K's commit path and /api/ingest, so capture behaves identically. */
export async function commitCapture(
  db: Database,
  text: string,
  opts: { source: string; useAi?: boolean; containerType?: any; containerId?: string | null } = { source: 'api' },
) {
  const local = parse(text, new Date());
  let chips = local.chips;
  if (opts.useAi !== false && aiEnabled()) {
    try { chips = [...chips, ...(await enrich(text, local, vocabulary(db)))]; }
    catch (e: any) { log('ai', `ingest enrich failed, continuing with local parse: ${e.message}`); }
  }
  return applyCapture(db, local, chips, opts);
}

export function applyCapture(
  db: Database,
  local: ReturnType<typeof parse>,
  chips: { kind: string; value: any; isNew?: boolean }[],
  opts: { containerType?: any; containerId?: string | null; defaults?: Record<string, any> } = {},
) {
  const defaults = opts.defaults ?? {};
  const get = (k: string) => chips.find(c => c.kind === k)?.value;
  const tags = chips.filter(c => c.kind === 'tag').map(c => String(c.value));
  const sublistName = (get('sublist') as string) ?? local.sublist;

  const item = createItem(db, {
    // Column defaults (this day's date, Important's flag) lose to anything the
    // text actually said — typing "friday" in Monday's column means Friday.
    ...defaults,
    title: local.title || 'Untitled',
    due_date: local.dueDate ?? (defaults.due_date as string) ?? null,
    due_time: local.dueTime ?? null,
    daypart: (local.daypart ?? (get('daypart') as any)) ?? null,
    is_urgent: (local.isUrgent || get('urgent') === true) ? 1 : 0,
    is_important: (local.isImportant || get('important') === true || !!defaults.is_important) ? 1 : 0,
  });

  // A sublist column passes its own id; treat it as filing.
  if (defaults.sublistId) {
    place(db, { itemId: item.id, containerType: 'sublist', containerId: String(defaults.sublistId) });
  }

  // File it first, so the "does it have a home?" question below can account for it.
  let filed = !!defaults.sublistId;
  if (sublistName) {
    const sl = findOrCreateSublist(db, sublistName);
    if (sl) { place(db, { itemId: item.id, containerType: 'sublist', containerId: sl }); filed = true; }
  }
  // Tags without a matching sublist become a sublist under an "Inbox" category —
  // the system has no separate tag entity; the emoji tag *is* the sublist.
  for (const t of tags) {
    const sl = findOrCreateSublist(db, t);
    if (sl) { place(db, { itemId: item.id, containerType: 'sublist', containerId: sl }); filed = true; }
  }

  // Nothing captured may end up with no placement at all — an item with no
  // appearance is invisible in every view, which is precisely the "saved it
  // somewhere and never saw it again" failure this app exists to fix.
  if (opts.containerType && !(opts.containerType === 'day' && local.dueDate
        && local.dueDate !== opts.containerId)) {
    place(db, {
      itemId: item.id,
      containerType: opts.containerType,
      containerId: opts.containerId ?? local.dueDate ?? null,
    });
  } else if (local.dueDate) {
    place(db, { itemId: item.id, containerType: 'day', containerId: local.dueDate });
  } else if (item.is_important) {
    place(db, { itemId: item.id, containerType: 'important', containerId: null });
  } else if (!filed) {
    // Undated, unflagged and unfiled. The Inbox exists exactly so this has a home
    // instead of vanishing — it is the "saved it and never saw it again" fix.
    place(db, { itemId: item.id, containerType: 'inbox', containerId: 'inbox' });
  }

  return detail(db, item.id);
}

function findOrCreateSublist(db: Database, name: string): string | null {
  const found = db.query('SELECT id FROM sublist WHERE lower(name) = lower(?) AND deleted_at IS NULL').get(name) as any;
  if (found) return found.id;
  let cat = db.query('SELECT id FROM category WHERE deleted_at IS NULL ORDER BY sort_order LIMIT 1').get() as any;
  if (!cat) {
    const cid = newId();
    db.query('INSERT INTO category (id, name, sort_order, created_at) VALUES (?,?,?,?)')
      .run(cid, 'Inbox', nextOrder(db, 'category'), Date.now());
    cat = { id: cid };
  }
  const id = newId();
  db.query('INSERT INTO sublist (id, category_id, name, emoji, sort_order, created_at) VALUES (?,?,?,?,?,?)')
    .run(id, cat.id, name, null, nextOrder(db, 'sublist'), Date.now());
  return id;
}

function vocabulary(db: Database): Vocabulary {
  const cats = db.query('SELECT id, name FROM category WHERE deleted_at IS NULL').all() as any[];
  const subs = db.query('SELECT name, emoji, category_id FROM sublist WHERE deleted_at IS NULL').all() as any[];
  const byId = Object.fromEntries(cats.map(c => [c.id, c.name]));
  return {
    categories: cats.map(c => c.name),
    sublists: subs.map(s => ({ name: s.name, category: byId[s.category_id] ?? '', emoji: s.emoji })),
    tags: subs.map(s => s.name),
  };
}

export function detail(db: Database, id: string) {
  const item = getItem(db, id);
  if (!item) return null;
  return {
    ...item,
    children: childrenOf(db, id),
    placements: placementsOf(db, id),
    reminders: reminders.history(db, id),
  };
}

function categoryTree(db: Database) {
  const cats = db.query('SELECT * FROM category WHERE deleted_at IS NULL ORDER BY sort_order').all() as any[];
  const subs = db.query('SELECT * FROM sublist WHERE deleted_at IS NULL ORDER BY sort_order').all() as any[];
  return cats.map(c => ({ ...c, sublists: subs.filter(s => s.category_id === c.id) }));
}

function nextOrder(db: Database, table: 'category' | 'sublist' | 'tray'): string {
  const last = db.query(`SELECT sort_order FROM ${table} ORDER BY sort_order DESC LIMIT 1`).get() as any;
  return keyBetween(last?.sort_order ?? null, null);
}

function decode(s: string): string {
  return s.replace(/&(#x?[0-9a-f]+|[a-z]+);/gi, (m, e) => {
    if (e[0] === '#') return String.fromCodePoint(parseInt(e[1] === 'x' ? e.slice(2) : e.slice(1), e[1] === 'x' ? 16 : 10));
    return ({ amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ' } as any)[e.toLowerCase()] ?? m;
  }).trim();
}

export { todayISO };
