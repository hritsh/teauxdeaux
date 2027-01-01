//! Local store plus the change log that makes sync and undo the same mechanism.
//!
//! Every write goes through [`Store::write`]. Each (table, row, column) keeps one `change`
//! row holding the clock of its last writer, so the log compacts itself and merging two
//! machines is "newest writer wins, per field". Nothing is ever physically deleted.

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, params, types::ValueRef};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The synced schema. Adding a column here is the whole migration.
pub const TABLES: &[(&str, &[&str])] = &[
    ("item", &[
        "kind", "title", "body", "parent_id", "status", "closed_at", "stage", "stage_ord", "due_date", "due_time",
        "daypart", "deadline", "estimate", "urgent", "important", "color", "texture", "remind_at", "overdue_since",
        "source", "source_url", "capture_id", "image", "private", "collapsed", "category", "icon", "auto", "size", "sub_ord", "read_at", "created_at", "updated_at", "deleted_at",
    ]),
    ("placement", &["item_id", "ctype", "cid", "ord", "span", "free", "x", "y", "w", "h", "fx", "fw", "created_at", "deleted_at"]),
    ("list", &["category_id", "name", "emoji", "ord", "color", "texture", "color_scope", "private", "created_at", "deleted_at"]),
    ("category", &["name", "ord", "color", "created_at", "deleted_at"]),
    ("tray", &["name", "emoji", "ord", "color", "built_in", "created_at", "deleted_at"]),
    ("pad", &["body", "updated_at", "deleted_at"]),
    ("capture", &["text", "source", "at", "deleted_at"]),
    ("stage_log", &["item_id", "stage", "at", "deleted_at"]),
    ("time_entry", &["item_id", "who", "started_at", "ended_at", "deleted_at"]),
    ("pref", &["value", "deleted_at"]),
];

/// Bytes in one round of syncing, give or take the last row. The hub refuses 64 MB.
const HEAVY: usize = 8 << 20;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Change {
    pub t: String,
    pub r: String,
    pub c: String,
    pub h: String,
    pub v: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Edit {
    t: String,
    r: String,
    c: String,
    old: Value,
    new: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub label: String,
    pub actor: String,
    pub at: i64,
}

pub struct Store {
    pub conn: Connection,
    pub node: String,
    pub actor: String,
    pub path: PathBuf,
    frame: Vec<Edit>,
    depth: u32,
    last_clock: (i64, u32),
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn new_id() -> String {
    // Time-prefixed so ids sort roughly by creation, which keeps the B-trees compact.
    format!("{:011x}{}", now_ms(), &uuid::Uuid::new_v4().simple().to_string()[..12])
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("TDX_DIR").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/teauxdeaux/native")
    })
}

fn to_json(v: ValueRef) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
        ValueRef::Blob(_) => Value::Null,
    }
}

fn to_sql(v: &Value) -> rusqlite::types::Value {
    use rusqlite::types::Value as S;
    match v {
        Value::Null => S::Null,
        Value::Bool(b) => S::Integer(*b as i64),
        Value::Number(n) => n.as_i64().map(S::Integer).unwrap_or_else(|| S::Real(n.as_f64().unwrap_or(0.0))),
        Value::String(s) => S::Text(s.clone()),
        other => S::Text(other.to_string()),
    }
}

fn known(t: &str, c: &str) -> bool {
    TABLES.iter().any(|(n, cols)| *n == t && cols.contains(&c))
}

impl Store {
    pub fn open_default() -> Result<Self> {
        Self::open(&data_dir().join("tdx.db"))
    }

    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
            // Everything in there is personal; nobody else on the machine needs to see it.
            #[cfg(unix)]
            if path.file_name().is_some_and(|n| n == "tdx.db") {
                use std::os::unix::fs::PermissionsExt;
                if std::fs::metadata(dir).is_ok_and(|m| m.permissions().mode() & 0o077 != 0) {
                    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).ok();
                }
            }
        }
        Self::init(Connection::open(path).with_context(|| format!("opening {}", path.display()))?, path)
    }

    pub fn memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?, Path::new(""))
    }

    fn init(conn: Connection, path: &Path) -> Result<Self> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL").ok();
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             CREATE TABLE IF NOT EXISTS change(t TEXT, r TEXT, c TEXT, h TEXT NOT NULL, seq INTEGER NOT NULL, mine INTEGER NOT NULL,
                PRIMARY KEY(t, r, c)) WITHOUT ROWID;
             CREATE UNIQUE INDEX IF NOT EXISTS change_seq ON change(seq);
             CREATE INDEX IF NOT EXISTS change_h ON change(h);
             CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS history(id INTEGER PRIMARY KEY AUTOINCREMENT, label TEXT, actor TEXT, at INTEGER,
                edits TEXT NOT NULL, undone INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS tt_link(item_id TEXT PRIMARY KEY, tt_id TEXT NOT NULL, snap TEXT NOT NULL);",
        )?;
        for (t, cols) in TABLES {
            conn.execute_batch(&format!("CREATE TABLE IF NOT EXISTS {t}(id TEXT PRIMARY KEY)"))?;
            let have: Vec<String> =
                conn.prepare(&format!("PRAGMA table_info({t})"))?.query_map([], |r| r.get(1))?.collect::<Result<_, _>>()?;
            for c in cols.iter().filter(|c| !have.iter().any(|h| h == *c)) {
                conn.execute_batch(&format!("ALTER TABLE {t} ADD COLUMN {c}"))?;
            }
        }
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS placement_item ON placement(item_id);
             CREATE INDEX IF NOT EXISTS time_item ON time_entry(item_id);",
        )?;
        conn.execute("INSERT OR IGNORE INTO meta VALUES('node', ?1)", [&uuid::Uuid::new_v4().simple().to_string()[..8]])?;
        conn.execute_batch("COMMIT")?;
        let node = conn.query_row("SELECT v FROM meta WHERE k='node'", [], |r| r.get(0))?;
        Ok(Self { conn, node, actor: "me".into(), path: path.into(), frame: vec![], depth: 0, last_clock: (0, 0) })
    }

    pub fn meta(&self, k: &str) -> Option<String> {
        self.conn.query_row("SELECT v FROM meta WHERE k=?1", [k], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn set_meta(&self, k: &str, v: &str) -> Result<()> {
        self.conn.execute("INSERT INTO meta VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=?2", [k, v])?;
        Ok(())
    }

    // ---- transactions -------------------------------------------------------------

    /// Run `f` atomically as one undo step. An empty label means "not undoable".
    /// Nested calls join the outer step.
    pub fn batch<T>(&mut self, label: &str, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.depth > 0 {
            return f(self);
        }
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        self.depth = 1;
        self.frame.clear();
        let out = f(self).and_then(|v| {
            let edits = std::mem::take(&mut self.frame);
            if !label.is_empty() && !edits.is_empty() {
                self.conn.execute("DELETE FROM history WHERE undone=1", [])?;
                self.conn.execute(
                    "INSERT INTO history(label,actor,at,edits) VALUES(?1,?2,?3,?4)",
                    params![label, self.actor, now_ms(), serde_json::to_string(&edits)?],
                )?;
                self.conn.execute("DELETE FROM history WHERE id <= (SELECT max(id) FROM history) - 300", [])?;
            }
            Ok(v)
        });
        self.depth = 0;
        self.frame.clear();
        match out {
            Ok(v) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(v)
            }
            Err(e) => {
                self.conn.execute_batch("ROLLBACK").ok();
                Err(e)
            }
        }
    }

    fn tick(&mut self) -> Result<String> {
        // Read the newest clock from disk: another process may have written since.
        let newest: Option<String> = self.conn.query_row("SELECT max(h) FROM change", [], |r| r.get(0))?;
        if let Some((ms, n)) = newest.as_deref().and_then(parse_clock) {
            self.last_clock = self.last_clock.max((ms, n));
        }
        let now = now_ms();
        self.last_clock = if now > self.last_clock.0 { (now, 0) } else { (self.last_clock.0, self.last_clock.1 + 1) };
        Ok(format!("{:012x}-{:06x}-{}", self.last_clock.0, self.last_clock.1, self.node))
    }

    fn log(&self, t: &str, r: &str, c: &str, h: &str, mine: bool) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO change(t,r,c,h,seq,mine) VALUES(?1,?2,?3,?4,(SELECT coalesce(max(seq),0)+1 FROM change),?5)
                 ON CONFLICT(t,r,c) DO UPDATE SET h=excluded.h, seq=excluded.seq, mine=excluded.mine",
            )?
            .execute(params![t, r, c, h, mine])?;
        Ok(())
    }

    pub fn get(&self, t: &str, id: &str, c: &str) -> Result<Value> {
        if !known(t, c) {
            bail!("unknown column {t}.{c}");
        }
        Ok(self
            .conn
            .prepare_cached(&format!("SELECT {c} FROM {t} WHERE id=?1"))?
            .query_row([id], |r| Ok(to_json(r.get_ref(0)?)))
            .optional()?
            .unwrap_or(Value::Null))
    }

    pub fn exists(&self, t: &str, id: &str) -> Result<bool> {
        if !TABLES.iter().any(|(n, _)| *n == t) {
            bail!("unknown table {t}");
        }
        Ok(self.conn.prepare_cached(&format!("SELECT 1 FROM {t} WHERE id=?1"))?.exists([id])?)
    }

    fn set(&self, t: &str, id: &str, c: &str, v: &Value) -> Result<()> {
        self.conn.prepare_cached(&format!("INSERT OR IGNORE INTO {t}(id) VALUES(?1)"))?.execute([id])?;
        self.conn.prepare_cached(&format!("UPDATE {t} SET {c}=?2 WHERE id=?1"))?.execute(params![id, to_sql(v)])?;
        Ok(())
    }

    /// The only way local data changes. Unchanged values write nothing.
    pub fn write(&mut self, t: &str, id: &str, cols: &[(&str, Value)]) -> Result<()> {
        if self.depth == 0 {
            return self.batch("edit", |s| s.write(t, id, cols));
        }
        let fresh = !self.exists(t, id)?;
        let mut h = None;
        for (c, v) in cols {
            let v = if let Value::Bool(b) = v { json!(*b as i64) } else { v.clone() };
            let old = self.get(t, id, c)?;
            if old == v {
                continue;
            }
            if h.is_none() {
                h = Some(self.tick()?);
            }
            self.set(t, id, c, &v)?;
            self.log(t, id, c, h.as_deref().unwrap(), true)?;
            self.frame.push(Edit { t: t.into(), r: id.into(), c: c.to_string(), old, new: v });
        }
        if fresh && h.is_some() {
            // Undoing a creation is a delete, not a row of nulls.
            self.frame.retain(|e| !(e.t == t && e.r == id));
            self.frame.push(Edit { t: t.into(), r: id.into(), c: "deleted_at".into(), old: json!(now_ms()), new: Value::Null });
        }
        Ok(())
    }

    // ---- undo ---------------------------------------------------------------------

    fn replay(&mut self, back: bool) -> Result<Option<String>> {
        let sql = if back {
            "SELECT id,label,actor,edits FROM history WHERE undone=0 ORDER BY id DESC LIMIT 1"
        } else {
            "SELECT id,label,actor,edits FROM history WHERE undone=1 ORDER BY id ASC LIMIT 1"
        };
        self.batch("", |s| {
            let row = s
                .conn
                .query_row(sql, [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))
                .optional()?;
            let Some((id, label, actor, edits)) = row else { return Ok(None) };
            let mut edits: Vec<Edit> = serde_json::from_str(&edits)?;
            if back {
                edits.reverse();
            }
            for e in edits {
                let (from, to) = if back { (e.new, e.old) } else { (e.old, e.new) };
                // A field changed since (here or on another machine) keeps its newer value.
                let cur = s.get(&e.t, &e.r, &e.c)?;
                if cur == from || (e.c == "deleted_at" && cur.is_null() == from.is_null()) {
                    s.write(&e.t, &e.r, &[(&e.c, to)])?;
                }
            }
            s.conn.execute("UPDATE history SET undone=?2 WHERE id=?1", params![id, back])?;
            Ok(Some(if actor == "me" { label } else { format!("{label} ({actor})") }))
        })
    }

    pub fn undo(&mut self) -> Result<Option<String>> {
        self.replay(true)
    }

    pub fn redo(&mut self) -> Result<Option<String>> {
        self.replay(false)
    }

    pub fn history(&self, n: usize) -> Result<Vec<HistoryEntry>> {
        Ok(self
            .conn
            .prepare("SELECT id,label,actor,at FROM history WHERE undone=0 ORDER BY id DESC LIMIT ?1")?
            .query_map([n as i64], |r| Ok(HistoryEntry { id: r.get(0)?, label: r.get(1)?, actor: r.get(2)?, at: r.get(3)? }))?
            .collect::<Result<_, _>>()?)
    }

    // ---- sync ---------------------------------------------------------------------

    pub fn seq(&self) -> Result<i64> {
        Ok(self.conn.query_row("SELECT coalesce(max(seq),0) FROM change", [], |r| r.get(0))?)
    }

    /// Changes after `since`, oldest first, with the cursor to resume from.
    /// `mine` limits to this machine's writes; `skip` leaves out one node's own writes.
    pub fn changes(&self, since: i64, mine: bool, skip: Option<&str>, limit: usize) -> Result<(i64, Vec<Change>)> {
        let mut st = self.conn.prepare_cached("SELECT seq,t,r,c,h,mine FROM change WHERE seq>?1 ORDER BY seq LIMIT ?2")?;
        let rows: Vec<(i64, String, String, String, String, bool)> = st
            .query_map(params![since, limit as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?
            .collect::<Result<_, _>>()?;
        let mut cursor = since;
        let mut out = vec![];
        let mut size = 0;
        for (seq, t, r, c, h, m) in rows {
            // Years of conversations at once would be more than the hub takes.
            if size > HEAVY {
                break;
            }
            cursor = seq;
            if (mine && !m) || skip.is_some_and(|n| h.ends_with(n)) {
                continue;
            }
            let v = self.get(&t, &r, &c)?;
            size += v.as_str().map_or(0, str::len);
            out.push(Change { t, r, c, h, v });
        }
        Ok((cursor, out))
    }

    /// Merge changes from another machine. Applying the same batch twice is a no-op.
    pub fn apply(&mut self, changes: &[Change]) -> Result<usize> {
        self.batch("", |s| {
            let mut n = 0;
            for ch in changes {
                // An older build may not know a newer column; skip it rather than fail the sync.
                if !known(&ch.t, &ch.c) || parse_clock(&ch.h).is_none() {
                    continue;
                }
                let have: Option<String> = s
                    .conn
                    .prepare_cached("SELECT h FROM change WHERE t=?1 AND r=?2 AND c=?3")?
                    .query_row([&ch.t, &ch.r, &ch.c], |r| r.get(0))
                    .optional()?;
                if have.is_some_and(|h| h >= ch.h) {
                    continue;
                }
                s.set(&ch.t, &ch.r, &ch.c, &ch.v)?;
                s.log(&ch.t, &ch.r, &ch.c, &ch.h, false)?;
                n += 1;
            }
            Ok(n)
        })
    }

    pub fn backup(&self, to: &Path) -> Result<()> {
        self.conn.execute("VACUUM INTO ?1", [to.to_string_lossy()])?;
        Ok(())
    }
}

fn parse_clock(h: &str) -> Option<(i64, u32)> {
    let mut p = h.splitn(3, '-');
    let ms = i64::from_str_radix(p.next()?, 16).ok()?;
    let n = u32::from_str_radix(p.next()?, 16).ok()?;
    p.next()?;
    Some((ms, n))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exchange(a: &mut Store, b: &mut Store) {
        let (_, x) = a.changes(0, false, None, 9999).unwrap();
        let (_, y) = b.changes(0, false, None, 9999).unwrap();
        b.apply(&x).unwrap();
        a.apply(&y).unwrap();
    }

    #[test]
    fn a_heavy_import_syncs_in_rounds() {
        let mut a = Store::memory().unwrap();
        let big = "x".repeat(HEAVY / 2);
        for n in 0..5 {
            a.batch("", |s| s.write("pref", &format!("safe:{n}"), &[("value", json!(big))])).unwrap();
        }
        let (mut at, mut sizes) = (0, vec![]);
        while at < a.seq().unwrap() {
            let (to, c) = a.changes(at, true, None, 9999).unwrap();
            assert!(to > at);
            at = to;
            sizes.push(c.len());
        }
        assert_eq!((sizes.len() > 1, sizes.iter().sum::<usize>()), (true, 5), "{sizes:?}");
    }

    #[test]
    fn offline_edits_to_different_fields_both_survive() {
        let (mut a, mut b) = (Store::memory().unwrap(), Store::memory().unwrap());
        a.write("item", "1", &[("title", json!("x")), ("color", json!("sky"))]).unwrap();
        exchange(&mut a, &mut b);
        a.write("item", "1", &[("title", json!("from a"))]).unwrap();
        b.write("item", "1", &[("color", json!("mint"))]).unwrap();
        exchange(&mut a, &mut b);
        for s in [&a, &b] {
            assert_eq!(s.get("item", "1", "title").unwrap(), json!("from a"));
            assert_eq!(s.get("item", "1", "color").unwrap(), json!("mint"));
        }
    }

    #[test]
    fn same_field_converges_and_replays_are_noops() {
        let (mut a, mut b) = (Store::memory().unwrap(), Store::memory().unwrap());
        a.write("item", "1", &[("title", json!("a"))]).unwrap();
        b.write("item", "1", &[("title", json!("b"))]).unwrap();
        exchange(&mut a, &mut b);
        assert_eq!(a.get("item", "1", "title").unwrap(), b.get("item", "1", "title").unwrap());
        let (_, x) = a.changes(0, false, None, 9999).unwrap();
        assert_eq!(b.apply(&x).unwrap(), 0);
    }

    #[test]
    fn undo_redo_creation_and_edit() {
        let mut s = Store::memory().unwrap();
        s.batch("add", |s| s.write("item", "1", &[("title", json!("a"))])).unwrap();
        s.batch("rename", |s| s.write("item", "1", &[("title", json!("b"))])).unwrap();
        assert_eq!(s.undo().unwrap().as_deref(), Some("rename"));
        assert_eq!(s.get("item", "1", "title").unwrap(), json!("a"));
        s.undo().unwrap();
        assert!(!s.get("item", "1", "deleted_at").unwrap().is_null());
        s.redo().unwrap();
        assert!(s.get("item", "1", "deleted_at").unwrap().is_null());
        s.redo().unwrap();
        assert_eq!(s.get("item", "1", "title").unwrap(), json!("b"));
        assert!(s.redo().unwrap().is_none());
    }

    #[test]
    fn undo_does_not_clobber_a_newer_remote_edit() {
        let (mut a, mut b) = (Store::memory().unwrap(), Store::memory().unwrap());
        a.write("item", "1", &[("title", json!("one"))]).unwrap();
        a.batch("rename", |s| s.write("item", "1", &[("title", json!("two"))])).unwrap();
        exchange(&mut a, &mut b);
        b.write("item", "1", &[("title", json!("three"))]).unwrap();
        exchange(&mut a, &mut b);
        a.undo().unwrap();
        assert_eq!(a.get("item", "1", "title").unwrap(), json!("three"));
    }

    #[test]
    fn failed_batch_leaves_nothing() {
        let mut s = Store::memory().unwrap();
        let r: Result<()> = s.batch("x", |s| {
            s.write("item", "1", &[("title", json!("a"))])?;
            bail!("boom")
        });
        assert!(r.is_err() && !s.exists("item", "1").unwrap() && s.seq().unwrap() == 0);
        assert!(s.write("item", "1", &[("title; drop", json!(1))]).is_err());
    }
}
