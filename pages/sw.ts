/// <reference lib="webworker" />
// The pages build: the real server/api/router.ts, running in a service worker over
// SQLite compiled to wasm. The UI is untouched — its fetch('/api/...'), EventSource
// and <img src="/images/..."> calls land here instead of on Bun.
import './globals.ts';
import initSqlJs from 'sql.js/dist/sql-wasm.js';
import { install, type Database } from './shims/bun-sqlite.ts';
import { openDb } from '../server/db/index.ts';
import { handleApi } from '../server/api/router.ts';

declare const self: ServiceWorkerGlobalScope;

const IDB = 'teauxdeaux';
const IMAGES = 'teauxdeaux-images';

function idb(): Promise<IDBDatabase> {
  return new Promise((ok, fail) => {
    const r = indexedDB.open(IDB, 1);
    r.onupgradeneeded = () => r.result.createObjectStore('kv');
    r.onsuccess = () => ok(r.result);
    r.onerror = () => fail(r.error);
  });
}
async function kv<T>(mode: IDBTransactionMode, op: (s: IDBObjectStore) => IDBRequest): Promise<T> {
  const d = await idb();
  return new Promise((ok, fail) => {
    const req = op(d.transaction('kv', mode).objectStore('kv'));
    req.onsuccess = () => ok(req.result as T);
    req.onerror = () => fail(req.error);
  });
}

let db: Database;
const ready = (async () => {
  const SQL = await initSqlJs({ locateFile: (f: string) => new URL(f, self.registration.scope).href });
  install(SQL, (await kv<Uint8Array | undefined>('readonly', s => s.get('db'))) ?? null);
  db = openDb() as unknown as Database;
  await persist();
})();

// The worker can be stopped at any moment once a response is out, so a write is not
// answered until it is on disk. Chained, so two quick writes cannot land out of order.
let saving = Promise.resolve();
function persist() {
  if (!db.dirty) return saving;
  const bytes = db.serialize();
  return (saving = saving.then(() => kv('readwrite', s => s.put(bytes, 'db'))));
}

async function images(req: Request, url: URL): Promise<Response> {
  const cache = await caches.open(IMAGES);
  if (req.method === 'POST') {
    const file = (await req.formData()).get('file');
    if (!(file instanceof File)) return Response.json({ error: 'file required' }, { status: 422 });
    const ext = file.name.match(/\.[^.]+$/)?.[0] ?? '.png';
    const path = `/images/${crypto.randomUUID()}${ext}`;
    await cache.put(path, new Response(file, { headers: { 'Content-Type': file.type || 'image/png' } }));
    return Response.json({ url: path }, { status: 201 });
  }
  return (await cache.match(url.pathname)) ?? new Response('not found', { status: 404 });
}

async function handle(req: Request): Promise<Response> {
  await ready;
  const url = new URL(req.url);
  if (url.pathname === '/api/images' || url.pathname.startsWith('/images/')) return images(req, url);
  const res = (await handleApi(db as any, req, url)) ?? new Response('not found', { status: 404 });
  await persist();
  return res;
}

self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', e => e.waitUntil(self.clients.claim()));
self.addEventListener('fetch', e => {
  const url = new URL(e.request.url);
  if (url.origin !== location.origin) return;
  if (url.pathname.startsWith('/api/') || url.pathname.startsWith('/images/')) e.respondWith(handle(e.request));
});
