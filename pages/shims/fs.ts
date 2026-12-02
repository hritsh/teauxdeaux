// An in-memory filesystem, just big enough for server/: migrations are read from the
// bundle, config.toml and logs live and die with the worker. Images do not come
// through here — the service worker keeps them in the Cache API.
const migrations = import.meta.glob('../../server/db/migrations/*.sql', {
  query: '?raw', import: 'default', eager: true,
}) as Record<string, string>;
const MIGRATIONS = Object.fromEntries(
  Object.entries(migrations).map(([p, sql]) => [p.split('/').pop()!, sql]),
);

const files = new Map<string, string>();
const isMigrations = (dir: string) => /(^|\/)migrations\/?$/.test(dir);

export function readdirSync(dir: string): string[] {
  return isMigrations(dir) ? Object.keys(MIGRATIONS) : [];
}
export function readFileSync(p: string, _enc?: unknown): string {
  const name = p.split('/').pop()!;
  if (isMigrations(p.slice(0, -name.length)) && name in MIGRATIONS) return MIGRATIONS[name];
  if (files.has(p)) return files.get(p)!;
  throw new Error(`ENOENT: ${p}`);
}
export const existsSync = (p: string) => files.has(p);
export const writeFileSync = (p: string, data: unknown) => void files.set(p, String(data));
export const appendFileSync = (p: string, data: unknown) => void files.set(p, (files.get(p) ?? '') + String(data));
export const statSync = (p: string) => ({ size: files.get(p)?.length ?? 0, isFile: () => files.has(p) });
export const renameSync = (a: string, b: string) => { files.set(b, files.get(a) ?? ''); files.delete(a); };
export const mkdirSync = (_p: string, _o?: unknown) => undefined;
export default { readdirSync, readFileSync, existsSync, writeFileSync, appendFileSync, statSync, renameSync, mkdirSync };
