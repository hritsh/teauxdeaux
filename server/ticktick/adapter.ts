/**
 * The ONLY module that talks to TickTick.
 *
 * Every V2 call is isolated here with its own types, so a breaking change upstream
 * is a one-file fix. Nothing outside this file may import `fetch` against
 * api.ticktick.com.
 *
 * STATUS: the wire calls are written against the documented V2 shapes but are
 * UNVERIFIED — Phase 0 could not run without credentials. `spikes/ticktick-spike.mjs`
 * answers the eight open questions; run it first, then reconcile anything this file
 * assumes. Assumptions are marked ASSUMPTION and each names the spike question that
 * settles it.
 */

import { loadConfig, syncEnabled } from '../lib/config.ts';

const V2 = 'https://api.ticktick.com/api/v2';

/**
 * Eisenhower ↔ TickTick priority. Explicit and round-tripped, per the brief.
 *   urgent + important → 5 (high)
 *   important          → 3 (medium)
 *   urgent             → 1 (low)
 *   neither            → 0 (none)
 */
export function toPriority(isUrgent: boolean, isImportant: boolean): 0 | 1 | 3 | 5 {
  if (isUrgent && isImportant) return 5;
  if (isImportant) return 3;
  if (isUrgent) return 1;
  return 0;
}
export function fromPriority(p: number): { is_urgent: 0 | 1; is_important: 0 | 1 } {
  switch (p) {
    case 5: return { is_urgent: 1, is_important: 1 };
    case 3: return { is_urgent: 0, is_important: 1 };
    case 1: return { is_urgent: 1, is_important: 0 };
    default: return { is_urgent: 0, is_important: 0 };
  }
}

/** ASSUMPTION (spike Q6): -1 is won't-do, 0 open, 2 completed, and -1 round-trips. */
export const STATUS_TO_TT = { open: 0, done: 2, wont_do: -1 } as const;
export function statusFromTT(n: number): 'open' | 'done' | 'wont_do' {
  if (n === 2) return 'done';
  if (n === -1) return 'wont_do';
  return 'open';
}

export interface TickTickTask {
  id: string; projectId: string; title: string; content?: string; desc?: string;
  status: number; priority: number; tags?: string[];
  dueDate?: string; startDate?: string; isAllDay?: boolean;
  parentId?: string; childIds?: string[];
  reminders?: { id: string; trigger: string }[];
  etag?: string; modifiedTime?: string; completedTime?: string;
}

export class TickTickError extends Error {
  constructor(message: string, public status?: number, public body?: string) { super(message); }
}

let session: { cookie: string; inboxId: string | null } | null = null;

const device = () => JSON.stringify({
  platform: 'web', os: 'macOS 10.15.7', device: 'Chrome 121.0.0.0',
  name: '', version: 6070, id: crypto.randomUUID().replace(/-/g, '').slice(0, 24),
  channel: 'website', campaign: '', websocket: '',
});

export function configured(): boolean { return syncEnabled(); }

export async function login(force = false): Promise<void> {
  if (session && !force) return;
  const c = loadConfig().ticktick;
  if (c.cookie) { session = { cookie: c.cookie.startsWith('t=') ? c.cookie : `t=${c.cookie}`, inboxId: null }; return; }

  const res = await fetch(`${V2}/user/signon?wc=true&remember=true`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'x-device': device() },
    body: JSON.stringify({ username: c.username, password: c.password }),
  });
  const text = await res.text();
  if (!res.ok) throw new TickTickError('signon failed', res.status, text.slice(0, 400));
  const json = JSON.parse(text);
  if (!json.token) throw new TickTickError('signon returned no token', res.status, text.slice(0, 200));
  session = { cookie: `t=${json.token}`, inboxId: json.inboxId ?? null };
}

async function call(path: string, init: RequestInit = {}, retry = true): Promise<any> {
  await login();
  const res = await fetch(V2 + path, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      'x-device': device(),
      Cookie: session!.cookie,
      ...init.headers,
    },
  });
  if (res.status === 401 && retry) { session = null; return call(path, init, false); }
  const text = await res.text();
  if (!res.ok) throw new TickTickError(`${init.method ?? 'GET'} ${path}`, res.status, text.slice(0, 400));
  return text ? JSON.parse(text) : null;
}

/**
 * Full or incremental pull. ASSUMPTION (spike Q5): batch/check/<checkPoint> returns
 * only what changed since that checkpoint. If the spike finds no working checkpoint,
 * pass 0 here every time and accept a full refetch per poll.
 */
export async function pull(checkPoint = 0): Promise<{
  inboxId: string; tasks: TickTickTask[]; deleted: string[]; checkPoint: number; projects: any[]; tags: any[];
}> {
  const r = await call(`/batch/check/${checkPoint}`);
  if (session && r.inboxId) session.inboxId = r.inboxId;
  return {
    inboxId: r.inboxId,
    tasks: r.syncTaskBean?.update ?? [],
    deleted: (r.syncTaskBean?.delete ?? []).map((d: any) => d.taskId ?? d.id),
    checkPoint: r.checkPoint ?? checkPoint,
    projects: r.projectProfiles ?? [],
    tags: r.tags ?? [],
  };
}

/** Completed tasks are not in batch/check. ASSUMPTION (spike Q4): this is the route. */
export const pullCompleted = (limit = 100) =>
  call(`/project/all/completedInAll/?from=&to=&limit=${limit}`) as Promise<TickTickTask[]>;

export const createTask = (t: Partial<TickTickTask>) => batch({ add: [t] });
export const updateTask = (t: Partial<TickTickTask>) => batch({ update: [t] });
export const deleteTask = (projectId: string, taskId: string) => batch({ delete: [{ projectId, taskId }] });

async function batch(payload: Record<string, any>) {
  const r = await call('/batch/task', {
    method: 'POST',
    body: JSON.stringify({ add: [], update: [], delete: [], ...payload }),
  });
  const errs = r?.id2error && Object.keys(r.id2error);
  if (errs?.length) throw new TickTickError(`batch rejected: ${JSON.stringify(r.id2error)}`);
  return r;
}

/** ASSUMPTION (spike Q7): nesting is parentId + this endpoint, not the items[] array. */
export const setParent = (projectId: string, taskId: string, parentId: string | null) =>
  call('/batch/taskParent', { method: 'POST', body: JSON.stringify([{ projectId, taskId, parentId }]) });

export async function inboxId(): Promise<string> {
  await login();
  if (session?.inboxId) return session.inboxId;
  return (await pull(0)).inboxId;
}

/** Cheap liveness probe for the settings screen. */
export async function probe(): Promise<{ ok: boolean; detail: string }> {
  if (!configured()) return { ok: false, detail: 'not configured' };
  try {
    const r = await pull(0);
    return { ok: true, detail: `inbox ${r.inboxId}, ${r.tasks.length} open tasks, checkpoint ${r.checkPoint}` };
  } catch (e: any) {
    return { ok: false, detail: `${e.message}${e.body ? ` — ${e.body}` : ''}` };
  }
}
