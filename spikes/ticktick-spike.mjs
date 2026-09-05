#!/usr/bin/env node
/**
 * Phase 0 spike — throwaway. Answers the 8 questions in BRIEF.md against the
 * TickTick V2 (unofficial) API, and probes V1 if a token is supplied.
 *
 * Usage:
 *   cp .env.example .env && $EDITOR .env
 *   node ticktick-spike.mjs               # run all probes
 *   node ticktick-spike.mjs --keep        # don't delete the tasks it creates
 *   node ticktick-spike.mjs --latency 300 # after probes, watch for mobile edits for N seconds
 *
 * Everything it creates is prefixed [SPIKE] and deleted at the end unless --keep.
 */

import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { randomBytes } from 'node:crypto';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const V2 = 'https://api.ticktick.com/api/v2';
const V1 = 'https://api.ticktick.com/open/v1';

// ── env ────────────────────────────────────────────────────────────────────
function loadEnv() {
  const p = join(HERE, '.env');
  if (!existsSync(p)) return;
  for (const line of readFileSync(p, 'utf8').split('\n')) {
    const m = line.match(/^\s*([A-Z0-9_]+)\s*=\s*(.*)$/);
    if (!m) continue;
    let v = m[2].trim().replace(/^["']|["']$/g, '');
    if (!process.env[m[1]]) process.env[m[1]] = v;
  }
}
loadEnv();

const ARGS = process.argv.slice(2);
const KEEP = ARGS.includes('--keep');
const LATENCY_SECS = ARGS.includes('--latency')
  ? Number(ARGS[ARGS.indexOf('--latency') + 1] || 300)
  : 0;

// ── output helpers ─────────────────────────────────────────────────────────
const C = { d: '\x1b[2m', r: '\x1b[0m', b: '\x1b[1m', g: '\x1b[32m', y: '\x1b[33m', x: '\x1b[31m', c: '\x1b[36m' };
const findings = {};
let q = null;
const section = (n, t) => { q = n; console.log(`\n${C.b}${C.c}── Q${n}. ${t}${C.r}`); };
const ok    = (m, d) => { console.log(`  ${C.g}✓${C.r} ${m}`); if (d !== undefined) dump(d); note('ok', m); };
const bad   = (m, d) => { console.log(`  ${C.x}✗${C.r} ${m}`); if (d !== undefined) dump(d); note('fail', m); };
const warn  = (m, d) => { console.log(`  ${C.y}!${C.r} ${m}`); if (d !== undefined) dump(d); note('warn', m); };
const info  = (m, d) => { console.log(`  ${C.d}·${C.r} ${m}`); if (d !== undefined) dump(d); };
const dump  = (d) => console.log(C.d + indent(typeof d === 'string' ? d : JSON.stringify(d, null, 2)) + C.r);
const indent = (s) => String(s).split('\n').map(l => '      ' + l).join('\n');
function note(level, msg) {
  if (q == null) return;
  (findings[`Q${q}`] ||= []).push({ level, msg });
}
const sleep = (ms) => new Promise(r => setTimeout(r, ms));
const oid = () => randomBytes(12).toString('hex'); // TickTick uses Mongo-style 24-hex ids

// ── V2 client ──────────────────────────────────────────────────────────────
const DEVICE = JSON.stringify({
  platform: 'web', os: 'macOS 10.15.7', device: 'Chrome 121.0.0.0',
  name: '', version: 6070, id: oid(), channel: 'website', campaign: '', websocket: '',
});

let cookie = null;
const calls = []; // crude request log, useful for the writeup

async function v2(path, { method = 'GET', body, raw = false } = {}) {
  const headers = {
    'Content-Type': 'application/json',
    'x-device': DEVICE,
    'User-Agent': 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/121.0.0.0 Safari/537.36',
  };
  if (cookie) headers.Cookie = cookie;
  const t0 = Date.now();
  const res = await fetch(V2 + path, { method, headers, body: body ? JSON.stringify(body) : undefined });
  const text = await res.text();
  calls.push({ method, path, status: res.status, ms: Date.now() - t0, bytes: text.length });
  if (raw) return { res, text };
  if (!res.ok) {
    const err = new Error(`V2 ${method} ${path} → ${res.status}`);
    err.status = res.status; err.body = text.slice(0, 600);
    throw err;
  }
  return text ? JSON.parse(text) : null;
}

async function v1(path, { method = 'GET', body } = {}) {
  const token = process.env.TICKTICK_V1_TOKEN;
  if (!token) return { skipped: true };
  const res = await fetch(V1 + path, {
    method,
    headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
    body: body ? JSON.stringify(body) : undefined,
  });
  const text = await res.text();
  return { status: res.status, ok: res.ok, body: text ? safeJson(text) : null };
}
const safeJson = (t) => { try { return JSON.parse(t); } catch { return t.slice(0, 400); } };

// ── batch helpers ──────────────────────────────────────────────────────────
const batchTask = (payload) =>
  v2('/batch/task', { method: 'POST', body: { add: [], update: [], delete: [], ...payload } });

const created = []; // {id, projectId} for cleanup

async function createTask(fields) {
  const task = {
    id: oid(),
    projectId: fields.projectId,
    title: fields.title,
    status: 0,
    sortOrder: -(Date.now() * 1000),
    timeZone: 'Asia/Kolkata',
    isAllDay: false,
    ...fields,
  };
  const r = await batchTask({ add: [task] });
  const err = r?.id2error?.[task.id];
  if (err) throw new Error(`create rejected: ${JSON.stringify(err)}`);
  task.etag = r?.id2etag?.[task.id];
  created.push({ id: task.id, projectId: task.projectId });
  return task;
}

async function updateTask(task, patch) {
  const merged = { ...task, ...patch };
  const r = await batchTask({ update: [merged] });
  const err = r?.id2error?.[task.id];
  if (err) throw new Error(`update rejected: ${JSON.stringify(err)}`);
  merged.etag = r?.id2etag?.[task.id] ?? merged.etag;
  return merged;
}

const getTask = (projectId, taskId) => v2(`/task/${taskId}`).catch(() => v2(`/project/${projectId}/task/${taskId}`));

async function deleteTasks(list) {
  if (!list.length) return;
  await batchTask({ delete: list.map(t => ({ taskId: t.id, projectId: t.projectId })) });
}

// ── the spike ──────────────────────────────────────────────────────────────
async function main() {
  console.log(`${C.b}TickTick Phase 0 spike${C.r} ${C.d}${new Date().toISOString()}${C.r}`);

  // ── Auth ────────────────────────────────────────────────────────────────
  section(0, 'Authenticate against V2');
  const { TICKTICK_USERNAME: user, TICKTICK_PASSWORD: pass, TICKTICK_COOKIE: rawCookie } = process.env;

  if (rawCookie) {
    cookie = rawCookie.startsWith('t=') ? rawCookie : `t=${rawCookie}`;
    info('using TICKTICK_COOKIE from env (skipping signon)');
  } else if (user && pass) {
    const { res, text } = await v2('/user/signon?wc=true&remember=true', {
      method: 'POST', body: { username: user, password: pass }, raw: true,
    });
    if (!res.ok) {
      bad(`signon failed → ${res.status}`, text.slice(0, 500));
      console.log(`\n${C.y}V2 auth failed. Per the brief: stopping here — the whole feature set changes.${C.r}`);
      console.log(`${C.d}If this is a captcha/2FA wall, grab the 't' cookie from a logged-in ticktick.com tab`);
      console.log(`and put it in .env as TICKTICK_COOKIE, then re-run.${C.r}`);
      process.exit(1);
    }
    const json = JSON.parse(text);
    const token = json.token;
    if (!token) { bad('signon returned no token', json); process.exit(1); }
    cookie = `t=${token}`;
    ok(`signon OK — userId=${json.userId}, token=${token.slice(0, 8)}…`);
    info('inbox id from signon', json.inboxId);
  } else {
    bad('no credentials. Set TICKTICK_USERNAME/TICKTICK_PASSWORD or TICKTICK_COOKIE in spikes/.env');
    process.exit(1);
  }

  // ── The one call that returns everything ────────────────────────────────
  const t0 = Date.now();
  const check = await v2('/batch/check/0');
  const checkMs = Date.now() - t0;
  const inboxId = check.inboxId;
  const projects = check.projectProfiles || [];
  const allTasks = check.syncTaskBean?.update || [];
  ok(`batch/check/0 OK in ${checkMs}ms — ${projects.length} projects, ${allTasks.length} undone tasks`);
  info('top-level keys on the check response', Object.keys(check));

  // ── Q1 ──────────────────────────────────────────────────────────────────
  section(1, 'Fetch the Inbox project\'s tasks');
  if (!inboxId) bad('no inboxId on the check response');
  else {
    const inboxTasks = allTasks.filter(t => t.projectId === inboxId);
    ok(`inboxId = ${inboxId} — ${inboxTasks.length} open tasks in Inbox`);
    info('sample titles', inboxTasks.slice(0, 5).map(t => t.title));

    const v1p = await v1('/project');
    if (v1p.skipped) info('V1 not probed (no TICKTICK_V1_TOKEN set)');
    else {
      const names = Array.isArray(v1p.body) ? v1p.body.map(p => p.id) : v1p.body;
      const v1SeesInbox = Array.isArray(v1p.body) && v1p.body.some(p => p.id === inboxId);
      (v1SeesInbox ? ok : warn)(
        `V1 GET /project → ${v1p.status}; Inbox ${v1SeesInbox ? 'IS' : 'is NOT'} listed (brief expects NOT)`,
        names);
    }
  }

  // ── Q3 (create first, so later questions have something to poke) ────────
  section(3, 'Create a task with due date, priority and a tag');
  const existingTags = (check.tags || []).map(t => t.name);
  info(`account has ${existingTags.length} tags`, existingTags.slice(0, 20));
  const tagName = existingTags[0] || 'spike';

  const tomorrow4pm = new Date();
  tomorrow4pm.setDate(tomorrow4pm.getDate() + 1);
  tomorrow4pm.setHours(16, 0, 0, 0);

  let main1;
  try {
    main1 = await createTask({
      projectId: inboxId,
      title: '[SPIKE] due + priority + tag',
      content: 'created by the phase 0 spike',
      dueDate: tomorrow4pm.toISOString().replace('Z', '+0000'),
      startDate: tomorrow4pm.toISOString().replace('Z', '+0000'),
      priority: 5,
      tags: [tagName],
    });
    ok(`created ${main1.id} in Inbox, etag=${main1.etag}`);
    console.log(`  ${C.y}→ check your TickTick mobile app now for "[SPIKE] due + priority + tag"${C.r}`);
  } catch (e) {
    bad('create failed', e.body || e.message);
  }

  // ── Q2 ──────────────────────────────────────────────────────────────────
  section(2, 'Fetch a task\'s tags and its notes/content field');
  if (main1) {
    await sleep(800);
    const fetched = await getTask(inboxId, main1.id);
    if (!fetched) bad('could not re-fetch the created task');
    else {
      const hasTags = Array.isArray(fetched.tags) && fetched.tags.length > 0;
      (hasTags ? ok : warn)(`tags round-trip: sent [${tagName}] → got ${JSON.stringify(fetched.tags)}`);
      const hasContent = !!fetched.content;
      (hasContent ? ok : warn)(`content round-trip: ${JSON.stringify(fetched.content)}`);
      info('priority round-trip', `sent 5 → got ${fetched.priority}`);
      info('dueDate round-trip', `sent ${main1.dueDate} → got ${fetched.dueDate}`);
      info('full task shape (field names matter for the adapter)', Object.keys(fetched));
      info('desc field present?', 'desc' in fetched ? JSON.stringify(fetched.desc) : 'absent');
    }
  }

  // ── Q8 ──────────────────────────────────────────────────────────────────
  section(8, 'Can a reminder time be set through the API?');
  try {
    const rt = await createTask({
      projectId: inboxId,
      title: '[SPIKE] reminder',
      dueDate: tomorrow4pm.toISOString().replace('Z', '+0000'),
      startDate: tomorrow4pm.toISOString().replace('Z', '+0000'),
      isAllDay: false,
      reminders: [{ id: oid(), trigger: 'TRIGGER:PT0S' }],
    });
    await sleep(800);
    const back = await getTask(inboxId, rt.id);
    const kept = back?.reminders?.length > 0;
    (kept ? ok : bad)(`reminders round-trip: ${JSON.stringify(back?.reminders)}`);
    if (kept) info('→ snooze can be delivered via TickTick mobile notifications (delivery path 1 is viable)');
    else warn('→ delivery path 1 is NOT viable; fall back to osascript + browser Notification');
  } catch (e) {
    bad('reminder task create/update failed', e.body || e.message);
  }

  // ── Q6 ──────────────────────────────────────────────────────────────────
  section(6, "Won't Do status — confirm the value and that it round-trips");
  try {
    let wd = await createTask({ projectId: inboxId, title: "[SPIKE] won't do" });
    await sleep(500);
    for (const candidate of [-1, 2]) {
      wd = await updateTask(wd, { status: candidate });
      await sleep(900);
      const back = await getTask(inboxId, wd.id);
      const roundTripped = back && back.status === candidate;
      (roundTripped ? ok : warn)(
        `wrote status=${candidate} → read back status=${back?.status}` +
        (candidate === -1 ? "  (-1 is the believed won't-do code)" : '  (2 = completed, control)'));
      if (back) wd = { ...wd, ...back };
    }
    info('→ if -1 round-trips, won\'t-do is a synced status, not a local-only flag');
  } catch (e) {
    bad("won't-do probe failed", e.body || e.message);
  }

  // ── Q4 ──────────────────────────────────────────────────────────────────
  section(4, 'Complete a task and confirm the completion propagates');
  try {
    let ct = await createTask({ projectId: inboxId, title: '[SPIKE] complete me' });
    await sleep(500);
    ct = await updateTask(ct, { status: 2, completedTime: new Date().toISOString().replace('Z', '+0000') });
    await sleep(1200);

    const after = await v2('/batch/check/0');
    const stillOpen = (after.syncTaskBean?.update || []).some(t => t.id === ct.id);
    (!stillOpen ? ok : warn)(`task ${stillOpen ? 'still appears' : 'no longer appears'} in the open-task set after status=2`);

    const done = await v2('/project/all/completedInAll/?from=&to=&limit=20').catch(() => null);
    if (Array.isArray(done)) {
      const found = done.some(t => t.id === ct.id);
      (found ? ok : warn)(`completed-history endpoint returned ${done.length} rows; our task ${found ? 'is' : 'is NOT'} among them`);
      info('→ completed tasks need a separate fetch; they are not in batch/check');
    } else {
      warn('completed-history endpoint shape unknown — inbound "done" sync needs another route');
    }
  } catch (e) {
    bad('complete probe failed', e.body || e.message);
  }

  // ── Q7 ──────────────────────────────────────────────────────────────────
  section(7, 'Subtasks — parentId vs items[], and max nesting depth');
  try {
    const parent = await createTask({ projectId: inboxId, title: '[SPIKE] parent' });
    const child  = await createTask({ projectId: inboxId, title: '[SPIKE] child' });
    await sleep(600);

    const link = await v2('/batch/taskParent', {
      method: 'POST',
      body: [{ parentId: parent.id, taskId: child.id, projectId: inboxId }],
    }).catch(e => ({ error: e.body || e.message }));

    if (link?.error) warn('batch/taskParent failed', link.error);
    else ok('batch/taskParent accepted parent→child link');

    await sleep(1000);
    const childBack = await getTask(inboxId, child.id);
    const parentBack = await getTask(inboxId, parent.id);
    (childBack?.parentId === parent.id ? ok : warn)(`child.parentId = ${childBack?.parentId} (expected ${parent.id})`);
    info('parent.childIds', parentBack?.childIds);

    // depth: try to nest a grandchild under the child
    const grand = await createTask({ projectId: inboxId, title: '[SPIKE] grandchild' });
    await sleep(600);
    const deep = await v2('/batch/taskParent', {
      method: 'POST',
      body: [{ parentId: child.id, taskId: grand.id, projectId: inboxId }],
    }).catch(e => ({ error: e.body || e.message }));
    await sleep(1000);
    const grandBack = await getTask(inboxId, grand.id);
    const childAfter = await getTask(inboxId, child.id);
    if (deep?.error) {
      ok('server REJECTED a 3rd level — depth is capped at parent→child, matching the brief', deep.error);
    } else if (grandBack?.parentId === child.id && childAfter?.parentId === parent.id) {
      warn(`server ACCEPTED 3 levels (grandchild.parentId=${grandBack.parentId}). ` +
           'The 2-level cap is then our choice, not a TickTick limit.');
    } else {
      warn(`ambiguous: grandchild.parentId=${grandBack?.parentId}, child.parentId=${childAfter?.parentId} — likely flattened`);
    }

    // items[] checklist — the other representation
    const checklist = await createTask({
      projectId: inboxId,
      title: '[SPIKE] checklist',
      kind: 'CHECKLIST',
      items: [
        { id: oid(), title: 'item one', status: 0, sortOrder: -1099511627776 },
        { id: oid(), title: 'item two', status: 0, sortOrder: -2199023255552 },
      ],
    });
    await sleep(900);
    const clBack = await getTask(inboxId, checklist.id);
    (clBack?.items?.length ? ok : warn)(`items[] checklist round-trip: ${clBack?.items?.length ?? 0} items, kind=${clBack?.kind}`);
    info('→ two distinct representations: parentId (real tasks, own dates) vs items[] (flat checklist strings).');
    info('→ our model uses parent_id, so map to parentId + batch/taskParent, not items[].');
  } catch (e) {
    bad('subtask probe failed', e.body || e.message);
  }

  // ── Q5 ──────────────────────────────────────────────────────────────────
  section(5, 'Incremental sync: is there a checkpoint / etag / modifiedTime?');
  const cp = check.checkPoint;
  info(`batch/check/0 → checkPoint = ${cp}, payload ${JSON.stringify(check).length} bytes, ${checkMs}ms`);
  if (cp) {
    const t1 = Date.now();
    const inc = await v2(`/batch/check/${cp}`);
    const incBytes = JSON.stringify(inc).length;
    ok(`batch/check/${cp} → ${incBytes} bytes in ${Date.now() - t1}ms ` +
       `(${(100 - incBytes / JSON.stringify(check).length * 100).toFixed(1)}% smaller)`);
    info(`incremental returned ${(inc.syncTaskBean?.update || []).length} updated / ` +
         `${(inc.syncTaskBean?.delete || []).length} deleted tasks`);
    info('→ poll with the last checkPoint; full refetch is only needed on first run');
  } else {
    warn('no checkPoint on the response — inbound sync must full-refetch each poll');
  }
  const sample = allTasks[0];
  if (sample) info('per-task change markers available', {
    etag: sample.etag, modifiedTime: sample.modifiedTime, createdTime: sample.createdTime,
  });

  // ── optional: measure mobile→poll latency ───────────────────────────────
  if (LATENCY_SECS > 0) {
    console.log(`\n${C.b}${C.c}── Q5b. Mobile → poll latency${C.r}`);
    console.log(`  ${C.y}Go change something in the TickTick app on your phone now.${C.r}`);
    console.log(`  ${C.d}Polling every 5s for ${LATENCY_SECS}s…${C.r}`);
    let point = cp;
    const start = Date.now();
    while ((Date.now() - start) / 1000 < LATENCY_SECS) {
      await sleep(5000);
      const r = await v2(`/batch/check/${point}`);
      const ups = r.syncTaskBean?.update || [];
      const dels = r.syncTaskBean?.delete || [];
      if (ups.length || dels.length) {
        const secs = ((Date.now() - start) / 1000).toFixed(0);
        ok(`change visible after ~${secs}s of polling: ${ups.length} updated, ${dels.length} deleted`,
           ups.slice(0, 3).map(t => ({ title: t.title, status: t.status, modifiedTime: t.modifiedTime })));
        break;
      }
      process.stdout.write(`  ${C.d}·${C.r}`);
      point = r.checkPoint || point;
    }
    console.log('');
  }

  // ── cleanup ─────────────────────────────────────────────────────────────
  console.log(`\n${C.b}── cleanup${C.r}`);
  if (KEEP) {
    info(`--keep set; leaving ${created.length} tasks in your Inbox`, created.map(c => c.id));
  } else {
    await deleteTasks(created).catch(e => warn('cleanup failed, delete [SPIKE] tasks by hand', e.message));
    ok(`deleted ${created.length} spike tasks`);
  }

  // ── writeup ─────────────────────────────────────────────────────────────
  const out = join(HERE, 'findings.json');
  writeFileSync(out, JSON.stringify({ at: new Date().toISOString(), findings, calls }, null, 2));
  console.log(`\n${C.d}request log + findings → ${out}${C.r}`);

  console.log(`\n${C.b}── summary${C.r}`);
  for (const [k, v] of Object.entries(findings)) {
    const f = v.filter(x => x.level === 'fail').length;
    const w = v.filter(x => x.level === 'warn').length;
    const mark = f ? `${C.x}FAIL${C.r}` : w ? `${C.y}PARTIAL${C.r}` : `${C.g}OK${C.r}`;
    console.log(`  ${k.padEnd(4)} ${mark}`);
  }
}

main().catch(async (e) => {
  console.error(`\n${C.x}spike aborted:${C.r} ${e.message}`);
  if (e.body) console.error(indent(e.body));
  if (created.length && !KEEP) {
    console.error(`${C.d}cleaning up ${created.length} created tasks…${C.r}`);
    await deleteTasks(created).catch(() => {});
  }
  process.exit(1);
});
