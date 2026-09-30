import { Database } from 'bun:sqlite';
import { readdirSync, readFileSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { dataDir } from '../lib/paths.ts';
import { bakeClockOrder } from '../lib/placements.ts';

const MIGRATIONS = join(dirname(fileURLToPath(import.meta.url)), 'migrations');

export const DEFAULT_SETTINGS: Record<string, string> = {
  // The redundancy toggle. 'all' renders every placement; 'latest' renders only the
  // most recent one per (item, container_type). Stored independently per surface,
  // exactly as the brief requires. Never a mutation — see lib/placements.ts.
  'redundancy.day': 'all',
  'redundancy.important': 'all',

  'completed.sink': 'true',           // completed items sink to the bottom of their list
  // Won't-do stays visible: it sinks to the bottom of its list and greys out, which
  // stops it consuming attention without erasing the decision.
  'wontdo.show': 'true',
  'parent.completes_children': 'ask', // 'ask' | 'always' | 'never'
  // How a day column orders itself. 'hand': the clock seats a new card, then the
  // order is yours and a drag sticks. 'clock': the clock outranks the hand always.
  'order.timeline': 'hand',           // 'hand' | 'clock'
  // Unfinished items from a past day move onto today, marked overdue (WeekToDo's rule).
  'rollover.enabled': 'true',
  'timeline.days': '7',
  'timeline.start': 'today',          // 'today' | 'week'

  // Per-view attribute visibility. Every attribute is independently toggleable.
  'show.dates': 'true',
  'show.dayparts': 'true',
  'show.priority': 'true',
  'show.emoji': 'true',
  'show.colors': 'true',
  'show.subtask_progress': 'true',

  // Important items can paint themselves red, for people who want urgency to shout.
  'important.red': 'false',
  // How the "All" view orders lists: custom (their own order), recent, or open count.
  'lists.sort': 'custom',
  // Denser cards, for when the board is full.
  'view.compact': 'false',
  // Which skin: 'board' is the neobrutalist whiteboard; 'notebook' is ruled paper
  // with the volume turned all the way down. Orthogonal to light/dark.
  'view.skin': 'board',
  // What a compact card does with a title that does not fit:
  // 'truncate' → ellipsis, full text on hover; 'wrap' → flow onto another line.
  'compact.overflow': 'truncate',
  // Where the two pinned panes live: 'top' beside the days, 'bottom' beside the
  // categories, or 'floating' as a tab in the floating panel. Each can also carry a
  // colour, so it reads as separate from the ordinary columns.
  'pane.inbox.place': 'top',
  'pane.important.place': 'bottom',
  'pane.inbox.color': '',
  'pane.important.color': '',
};

export function openDb(path?: string): Database {
  let file = path;
  if (!file) {
    const dir = dataDir();
    mkdirSync(dir, { recursive: true });
    file = join(dir, 'data.db');
  }
  const db = new Database(file, { create: true, strict: false });

  // WAL: concurrent reads while the sync worker writes. NORMAL sync is the right
  // durability tradeoff for a single-user local app.
  if (file !== ':memory:') db.exec('PRAGMA journal_mode = WAL');
  db.exec('PRAGMA synchronous = NORMAL');
  db.exec('PRAGMA foreign_keys = ON');
  db.exec('PRAGMA busy_timeout = 5000');

  migrate(db);
  seedSettings(db);
  backfill(db);
  return db;
}

function migrate(db: Database) {
  db.exec('CREATE TABLE IF NOT EXISTS migration (name TEXT PRIMARY KEY, applied_at INTEGER NOT NULL)');
  const done = new Set(
    db.query('SELECT name FROM migration').all().map((r: any) => r.name as string),
  );
  const files = readdirSync(MIGRATIONS).filter(f => f.endsWith('.sql')).sort();
  for (const f of files) {
    if (done.has(f)) continue;
    const sql = readFileSync(join(MIGRATIONS, f), 'utf8');
    db.transaction(() => {
      db.exec(sql);
      db.query('INSERT INTO migration (name, applied_at) VALUES (?, ?)').run(f, Date.now());
    })();
    if (process.env.NODE_ENV !== 'test') console.log(`  migrated ${f}`);
  }
}

/**
 * Backfills that need real code rather than SQL. Recorded in the same migration
 * table as the .sql files, so each runs exactly once.
 */
function backfill(db: Database) {
  const steps: [string, (db: Database) => void][] = [['008_bake_clock_order', bakeClockOrder]];
  for (const [name, run] of steps) {
    if (db.query('SELECT 1 FROM migration WHERE name = ?').get(name)) continue;
    db.transaction(() => {
      run(db);
      db.query('INSERT INTO migration (name, applied_at) VALUES (?, ?)').run(name, Date.now());
    })();
    if (process.env.NODE_ENV !== 'test') console.log(`  backfilled ${name}`);
  }
}

function seedSettings(db: Database) {
  const ins = db.query('INSERT OR IGNORE INTO setting (key, value) VALUES (?, ?)');
  db.transaction(() => {
    for (const [k, v] of Object.entries(DEFAULT_SETTINGS)) ins.run(k, v);
  })();
}

export function getSettings(db: Database): Record<string, string> {
  const rows = db.query('SELECT key, value FROM setting').all() as { key: string; value: string }[];
  return { ...DEFAULT_SETTINGS, ...Object.fromEntries(rows.map(r => [r.key, r.value])) };
}

export function setSetting(db: Database, key: string, value: string) {
  db.query('INSERT INTO setting (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value')
    .run(key, value);
}
