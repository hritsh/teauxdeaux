import { appendFileSync, mkdirSync, existsSync, statSync, renameSync } from 'node:fs';
import { join } from 'node:path';
import { logsDir } from './paths.ts';

const MAX = 2 * 1024 * 1024; // rotate at 2MB, keep one previous

/** Loud, durable logging. Sync failures and AI round-trips must never vanish. */
export function log(channel: string, message: string, detail?: unknown) {
  const line = `${new Date().toISOString()} [${channel}] ${message}` +
    (detail !== undefined ? `\n${typeof detail === 'string' ? detail : JSON.stringify(detail, null, 2)}` : '');
  console.error(line);
  try {
    const dir = logsDir();
    mkdirSync(dir, { recursive: true });
    const f = join(dir, `${channel}.log`);
    if (existsSync(f) && statSync(f).size > MAX) renameSync(f, `${f}.1`);
    appendFileSync(f, line + '\n');
  } catch { /* logging must never take the server down */ }
}
