import { existsSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { openDb } from './db/index.ts';
import { loadConfig, syncEnabled, aiEnabled } from './lib/config.ts';
import { imagesDir, dataDir } from './lib/paths.ts';
import { handleApi } from './api/router.ts';
import { start as startReminders } from './reminders/scheduler.ts';
import { drain } from './sync/queue.ts';
import { clientCount, broadcast } from './lib/events.ts';
import { log } from './lib/log.ts';
import { todayISO, rollOverIfNewDay } from './lib/rollover.ts';
import * as tt from './ticktick/adapter.ts';

const cfg = loadConfig();

// Refuse to start while another server holds the port, and do it BEFORE opening the
// database. Otherwise the new process migrates the schema, dies on EADDRINUSE, and the
// old one carries on serving stale code — which looks exactly like a fix not working.
const holder = Bun.spawnSync(['lsof', '-ti', `tcp:${cfg.server.port}`, '-sTCP:LISTEN']).stdout.toString().trim();
if (holder) {
  console.error(`
  port ${cfg.server.port} is already taken (pid ${holder.split('\n').join(', ')}) — probably an older teauxdeaux.
  stop it, then start again:

    kill ${holder.split('\n').join(' ')} && bun run start
`);
  process.exit(1);
}

const db = openDb();
const BUILD = join(import.meta.dir, '..', 'build');
const DEV = process.env.NODE_ENV !== 'production' && !existsSync(BUILD);

const server = Bun.serve({
  port: cfg.server.port,
  idleTimeout: 0,
  async fetch(req) {
    const url = new URL(req.url);

    const api = await handleApi(db, req, url);
    if (api) return api;

    // Locally stored note images.
    if (url.pathname.startsWith('/images/')) {
      const f = join(imagesDir(), url.pathname.slice(8));
      if (existsSync(f) && statSync(f).isFile()) return new Response(Bun.file(f));
      return new Response('not found', { status: 404 });
    }

    if (DEV) {
      // Vite owns the UI in dev; only the API lives here.
      return new Response(
        'teauxdeaux api is up. The UI is served by vite on :5173 during development.',
        { status: 200, headers: { 'Content-Type': 'text/plain' } },
      );
    }

    // Built SPA.
    const rel = url.pathname === '/' ? '/index.html' : url.pathname;
    const f = join(BUILD, rel);
    if (existsSync(f) && statSync(f).isFile()) return new Response(Bun.file(f));
    return new Response(Bun.file(join(BUILD, 'index.html')));
  },
});

startReminders(db);

// The day watcher. When the calendar turns over, carry unfinished work onto the new
// day and tell every open tab, so the highlight and the overdue cards move without a
// reload. A string compare every 30s; the browser itself schedules nothing.
rollOverIfNewDay(db);
let day = todayISO();
setInterval(() => {
  if (todayISO() === day) return;
  day = todayISO();
  const moved = rollOverIfNewDay(db);
  broadcast({ type: 'day', today: day, rolled: moved });
}, 30_000);

// Sync polling lives on the server, and pauses entirely when no tab is connected.
if (syncEnabled()) {
  const every = Math.max(30, cfg.ticktick.poll_seconds) * 1000;
  setInterval(async () => {
    if (clientCount() === 0) return;              // idle app costs nothing
    try {
      const { done, failed } = await drain(db);
      if (done || failed) broadcast({ type: 'sync', done, failed });
    } catch (e: any) { log('sync', `poll failed: ${e.message}`); }
  }, every);
}

console.log(`
  teauxdeaux  →  http://localhost:${server.port}
  data        →  ${dataDir()}
  ai          →  ${aiEnabled() ? `${cfg.ai.model} via ${cfg.ai.base_url}` : 'disabled (local parse only)'}
  ticktick    →  ${tt.configured() ? 'configured' : 'not configured — run spikes/ticktick-spike.mjs first'}
  ${DEV ? 'dev mode: UI on http://localhost:5173' : ''}`);
