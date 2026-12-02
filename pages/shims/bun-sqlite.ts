// bun:sqlite's surface, as far as server/ uses it, on top of sql.js. Every query in
// server/ runs unchanged against this — that is the whole point of the pages branch.
import type { Database as SqlJsDb, SqlJsStatic, Statement as SqlJsStmt } from 'sql.js';

let SQL: SqlJsStatic | null = null;
let initial: Uint8Array | null = null;

/** sql.js loads asynchronously; bun:sqlite's constructor is sync. Load first, then open. */
export function install(sql: SqlJsStatic, bytes: Uint8Array | null) {
  SQL = sql;
  initial = bytes;
}

type Param = string | number | null | Uint8Array;
const norm = (args: unknown[]): Param[] => {
  const list = args.length === 1 && Array.isArray(args[0]) ? args[0] : args;
  return list.map(v =>
    v === undefined ? null : typeof v === 'boolean' ? (v ? 1 : 0) : typeof v === 'bigint' ? Number(v) : (v as Param));
};

export class Database {
  raw: SqlJsDb;
  /** Anything written since the last persist. Cheaper than diffing total_changes(). */
  dirty = false;
  private stmts = new Map<string, SqlJsStmt>();
  private depth = 0;

  constructor(_file?: string, _opts?: unknown) {
    if (!SQL) throw new Error('bun:sqlite shim: install() was not called');
    this.raw = new SQL.Database(initial ?? undefined);
  }

  prepared(sql: string): SqlJsStmt {
    let s = this.stmts.get(sql);
    if (!s) { s = this.raw.prepare(sql); this.stmts.set(sql, s); }
    return s;
  }

  query(sql: string) { return new Statement(this, sql); }
  prepare(sql: string) { return new Statement(this, sql); }

  exec(sql: string) {
    this.dirty = true;
    this.raw.exec(sql);
  }

  run(sql: string, ...args: unknown[]) { return this.query(sql).run(...args); }

  transaction<A extends unknown[], R>(fn: (...a: A) => R) {
    return (...a: A): R => {
      // Savepoints nest, so this behaves like bun's BEGIN-or-SAVEPOINT either way.
      const name = `sp${this.depth++}`;
      this.raw.exec(`SAVEPOINT ${name}`);
      try {
        const r = fn(...a);
        this.raw.exec(`RELEASE ${name}`);
        return r;
      } catch (e) {
        this.raw.exec(`ROLLBACK TO ${name}`);
        this.raw.exec(`RELEASE ${name}`);
        throw e;
      } finally {
        this.depth--;
      }
    };
  }

  /**
   * sql.js's export() closes and reopens the connection: every prepared statement is
   * freed and connection pragmas reset. Drop the cache and restore foreign keys.
   */
  serialize(): Uint8Array {
    this.stmts.clear();
    const bytes = this.raw.export();
    this.raw.exec('PRAGMA foreign_keys = ON');
    this.dirty = false;
    return bytes;
  }

  close() { this.stmts.clear(); this.raw.close(); }
}

class Statement {
  constructor(private db: Database, private sql: string) {}

  private rows<T>(args: unknown[], read: (s: SqlJsStmt) => T, limit = Infinity): T[] {
    const s = this.db.prepared(this.sql);
    try {
      s.bind(norm(args));
      const out: T[] = [];
      while (out.length < limit && s.step()) out.push(read(s));
      return out;
    } finally {
      s.reset();
    }
  }

  all(...args: unknown[]) { return this.rows(args, s => s.getAsObject()); }
  get(...args: unknown[]) { return this.rows(args, s => s.getAsObject(), 1)[0] ?? null; }
  values(...args: unknown[]) { return this.rows(args, s => s.get()); }

  run(...args: unknown[]) {
    const s = this.db.prepared(this.sql);
    this.db.dirty = true;
    try {
      s.run(norm(args));
    } finally {
      s.reset();
    }
    const changes = this.db.raw.getRowsModified();
    const id = this.db.raw.exec('SELECT last_insert_rowid()')[0]?.values[0]?.[0] ?? 0;
    return { changes, lastInsertRowid: Number(id) };
  }
}
