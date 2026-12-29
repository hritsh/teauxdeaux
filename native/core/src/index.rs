//! Search over notes and tasks: exact words (SQLite full text) and meaning (vectors from
//! Apple's on-device embedding), merged by rank. It is a cache in its own file, built from
//! the vault and the task database; delete it and it comes back.

use crate::{helper::Helper, model::Board, store::data_dir, vault::{self, Vault}};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::{collections::{HashMap, HashSet}, path::Path};

pub struct Index {
    c: Connection,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Hit {
    /// A vault path, or `item:<id>`.
    pub key: String,
    pub title: String,
    pub heading: String,
    pub text: String,
    #[serde(skip)]
    pub private: bool,
}

struct Doc {
    key: String,
    title: String,
    stamp: i64,
    private: bool,
}

const CHUNK: usize = 900;

/// Split at headings, then at paragraphs, so a hit is a passage and not a whole file.
fn chunks(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    let (mut head, mut buf) = (String::new(), String::new());
    let mut flush = |h: &str, b: &mut String| {
        if !b.trim().is_empty() {
            out.push((h.into(), b.trim().into()));
        }
        b.clear();
    };
    for l in text.lines() {
        if l.starts_with('#') && l.trim_start_matches('#').starts_with(' ') {
            flush(&head, &mut buf);
            head = l.trim_start_matches(['#', ' ']).into();
            continue;
        }
        if buf.len() + l.len() > CHUNK && !buf.is_empty() {
            flush(&head, &mut buf);
        }
        // One endless line (pasted data) is still cut into pieces.
        for part in l.as_bytes().chunks(CHUNK) {
            buf.push_str(&String::from_utf8_lossy(part));
            if part.len() == CHUNK {
                flush(&head, &mut buf);
            }
        }
        buf.push('\n');
    }
    flush(&head, &mut buf);
    out
}

impl Index {
    pub fn open() -> Result<Self> {
        Self::at(&data_dir().join("index.db"))
    }

    pub fn at(p: &Path) -> Result<Self> {
        let c = Connection::open(p)?;
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        c.pragma_update(None, "journal_mode", "WAL").ok();
        // A note that was deleted, or sealed in the Vault, must not linger in here.
        c.pragma_update(None, "secure_delete", true).ok();
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS doc(key TEXT PRIMARY KEY, title TEXT, stamp INTEGER, private INTEGER);
             CREATE TABLE IF NOT EXISTS link(src TEXT, dst TEXT); CREATE INDEX IF NOT EXISTS link_src ON link(src);
             CREATE TABLE IF NOT EXISTS vec(id INTEGER PRIMARY KEY, v BLOB);
             CREATE TABLE IF NOT EXISTS part(id INTEGER PRIMARY KEY AUTOINCREMENT, key TEXT, heading TEXT, text TEXT);
             CREATE INDEX IF NOT EXISTS part_key ON part(key);
             CREATE VIRTUAL TABLE IF NOT EXISTS fts USING fts5(title, heading, text, tokenize='porter unicode61');",
        )?;
        if c.query_row("SELECT 1 FROM fts_config WHERE k='secure-delete'", [], |_| Ok(())).is_err() {
            c.execute("INSERT INTO fts(fts, rank) VALUES('secure-delete', 1)", [])?;
        }
        Ok(Self { c })
    }

    fn drop_doc(&self, key: &str) -> Result<()> {
        for t in ["fts WHERE rowid", "vec WHERE id"] {
            self.c.execute(&format!("DELETE FROM {t} IN (SELECT id FROM part WHERE key=?1)"), [key])?;
        }
        self.c.execute("DELETE FROM part WHERE key=?1", [key])?;
        self.c.execute("DELETE FROM link WHERE src=?1", [key])?;
        self.c.execute("DELETE FROM doc WHERE key=?1", [key])?;
        Ok(())
    }

    fn put(&self, d: &Doc, text: &str) -> Result<()> {
        self.drop_doc(&d.key)?;
        self.c.execute("INSERT INTO doc VALUES(?1,?2,?3,?4)", params![d.key, d.title, d.stamp, d.private])?;
        for l in vault::links(text) {
            self.c.execute("INSERT INTO link VALUES(?1,?2)", params![d.key, l.to_lowercase()])?;
        }
        let mut parts = chunks(text);
        if parts.is_empty() {
            parts.push((String::new(), String::new()));
        }
        for (h, t) in parts {
            self.c.execute("INSERT INTO part(key,heading,text) VALUES(?1,?2,?3)", params![d.key, h, t])?;
            self.c.execute("INSERT INTO fts(rowid,title,heading,text) VALUES(?1,?2,?3,?4)", params![self.c.last_insert_rowid(), d.title, h, t])?;
        }
        Ok(())
    }

    /// Bring the index up to date. Only what changed is read again. Returns how many did.
    pub fn refresh(&mut self, v: Option<&Vault>, b: &Board) -> Result<usize> {
        let have: HashMap<String, i64> = self.c.prepare("SELECT key,stamp FROM doc")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        let mut seen = HashSet::new();
        let (mut n, mut gone) = (0, false);
        self.c.execute_batch("BEGIN IMMEDIATE")?;
        let r = (|| -> Result<()> {
            if let Some(v) = v {
                for f in v.files().into_iter().filter(|f| vault::ext(&f.path) == "md" && f.size < 2 << 20) {
                    seen.insert(f.path.clone());
                    if have.get(&f.path) == Some(&f.mtime) {
                        continue;
                    }
                    let Ok(t) = v.read(&f.path) else { continue };
                    self.put(&Doc { key: f.path.clone(), title: f.name().into(), stamp: f.mtime, private: v.hidden(&f.path, &t) }, &t)?;
                    n += 1;
                }
            }
            for i in b.items.values().filter(|i| i.parent_id.is_none()) {
                let key = format!("item:{}", i.id);
                seen.insert(key.clone());
                let private = b.is_private(i);
                let stamp = i.updated_at * 2 + private as i64;
                if have.get(&key) != Some(&stamp) {
                    self.put(&Doc { key, title: i.title.clone(), stamp, private }, &i.body)?;
                    n += 1;
                }
            }
            // Without a vault in reach, its notes are out of sight, not deleted.
            for k in have.keys().filter(|k| !seen.contains(*k) && (v.is_some() || k.starts_with("item:"))) {
                self.drop_doc(k)?;
                gone = true;
                n += 1;
            }
            Ok(())
        })();
        self.c.execute_batch(if r.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        if gone {
            // The journal holds copies too.
            self.c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).ok();
        }
        r.map(|_| n)
    }

    /// The private list changed: judge every note again.
    pub fn forget(&self) -> Result<()> {
        self.c.execute("UPDATE doc SET stamp=0", [])?;
        Ok(())
    }

    /// Add meaning vectors to passages that have none. Stops when `go` says so.
    pub fn embed(&mut self, h: &mut Helper, mut go: impl FnMut() -> bool) -> Result<usize> {
        let mut n = 0;
        while go() {
            let batch: Vec<(i64, String)> = self
                .c
                .prepare_cached("SELECT p.id, d.title||'. '||p.heading||'. '||p.text FROM part p JOIN doc d ON d.key=p.key WHERE p.id NOT IN (SELECT id FROM vec) ORDER BY p.id DESC LIMIT 16")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            if batch.is_empty() {
                break;
            }
            let texts: Vec<String> = batch.iter().map(|x| x.1.clone()).collect();
            let vs = h.embed(&texts)?;
            for ((id, _), v) in batch.iter().zip(&vs) {
                self.c.execute("INSERT OR REPLACE INTO vec VALUES(?1,?2)", params![id, v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>()])?;
            }
            n += batch.len();
            if vs.len() != batch.len() {
                break;
            }
        }
        Ok(n)
    }

    /// Best passages, one per document. `agent` leaves out everything private.
    pub fn search(&self, q: &str, near: Option<&[f32]>, agent: bool, limit: usize) -> Result<Vec<Hit>> {
        let words: Vec<String> = q.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1 || w.chars().any(|c| !c.is_ascii())).map(|w| format!("\"{w}\"")).collect();
        let mut rank: HashMap<i64, f64> = HashMap::new();
        if !words.is_empty() {
            // All the words first; any of them if that finds little.
            let mut run = |expr: String, w: f64| -> Result<usize> {
                let ids: Vec<i64> = self
                    .c
                    .prepare_cached("SELECT rowid FROM fts WHERE fts MATCH ?1 ORDER BY bm25(fts, 6.0, 3.0, 1.0) LIMIT 60")?
                    .query_map([expr], |r| r.get(0))?
                    .collect::<Result<_, _>>()?;
                for (n, id) in ids.iter().enumerate() {
                    *rank.entry(*id).or_default() += w / (60. + n as f64);
                }
                Ok(ids.len())
            };
            let mut all = words.clone();
            if let Some(l) = all.last_mut() {
                l.push('*');
            }
            if run(all.join(" AND "), 1.5)? < 8 && words.len() > 1 {
                run(all.join(" OR "), 0.7)?;
            }
        }
        if let Some(q) = near {
            let all: Vec<(i64, Vec<f32>)> = self.c.prepare_cached("SELECT id,v FROM vec")?.query_map([], |r| Ok((r.get(0)?, r.get_ref(1)?.as_blob()?.chunks_exact(4).map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]])).collect())))?.collect::<Result<_, _>>()?;
            // Every passage points much the same way until what they share is taken out.
            let mut mid = vec![0f32; q.len()];
            for (_, x) in &all {
                mid.iter_mut().zip(x).for_each(|(m, x)| *m += x / all.len() as f32);
            }
            let lean = |v: &[f32]| {
                let w: Vec<f32> = v.iter().zip(&mid).map(|(a, b)| a - b).collect();
                let n = w.iter().map(|a| a * a).sum::<f32>().sqrt().max(1e-6);
                (w, n)
            };
            let (w, wn) = lean(q);
            let few = all.len() < 8;
            let mut v: Vec<(f32, i64)> = all
                .iter()
                .map(|(id, x)| {
                    let (y, yn) = lean(x);
                    (if few { x.iter().zip(q).map(|(a, b)| a * b).sum() } else { y.iter().zip(&w).map(|(a, b)| a * b).sum::<f32>() / (wn * yn) }, *id)
                })
                .collect();
            v.sort_by(|a, b| b.0.total_cmp(&a.0));
            // Far from the best, or not close at all, is not an answer.
            let floor = v.first().map_or(0., |x| (x.0 - 0.18).max(0.3));
            for (n, (_, id)) in v.iter().take(40).filter(|x| x.0 >= floor).enumerate() {
                *rank.entry(*id).or_default() += 1. / (60. + n as f64);
            }
        }
        let mut v: Vec<(i64, f64)> = rank.into_iter().collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.0.cmp(&a.0)));
        let mut out: Vec<Hit> = vec![];
        for (id, _) in v {
            let h = self
                .c
                .prepare_cached("SELECT p.key,d.title,p.heading,p.text,d.private FROM part p JOIN doc d ON d.key=p.key WHERE p.id=?1")?
                .query_row([id], |r| Ok(Hit { key: r.get(0)?, title: r.get(1)?, heading: r.get(2)?, text: r.get(3)?, private: r.get(4)? }))
                .optional()?;
            if let Some(h) = h.filter(|h| !(agent && h.private) && !out.iter().any(|o| o.key == h.key)) {
                out.push(h);
                if out.len() == limit {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// Notes that link to this one.
    pub fn backlinks(&self, path: &str) -> Result<Vec<String>> {
        let (full, name) = (path.trim_end_matches(".md").to_lowercase(), vault::stem(path).to_lowercase());
        Ok(self.c.prepare_cached("SELECT DISTINCT src FROM link WHERE dst IN (?1,?2,?3) AND src<>?4 ORDER BY src")?.query_map(params![full, name, path.to_lowercase(), path], |r| r.get(0))?.collect::<Result<_, _>>()?)
    }

    /// Passages, and how many have vectors.
    pub fn size(&self) -> Result<(i64, i64)> {
        Ok(self.c.query_row("SELECT (SELECT count(*) FROM part),(SELECT count(*) FROM vec)", [], |r| Ok((r.get(0)?, r.get(1)?)))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_passages_and_hides_private_ones_from_agents() {
        let d = std::env::temp_dir().join(format!("bedroq-index-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(d.join("Memory")).unwrap();
        let v = Vault { root: d.canonicalize().unwrap() };
        std::fs::write(d.join("Essay.md"), "# Plan\nwrite about tides\n# Sources\nThe moon pulls the sea. See [[Moon]]").unwrap();
        std::fs::write(d.join("Moon.md"), "craters").unwrap();
        std::fs::write(d.join("Memory/People.md"), "the sea captain owes me money").unwrap();
        let mut x = Index::at(&d.join("i.db")).unwrap();
        assert_eq!(x.refresh(Some(&v), &Board::default()).unwrap(), 3);
        assert_eq!(x.refresh(Some(&v), &Board::default()).unwrap(), 0, "nothing changed, nothing read");
        let h = x.search("sea", None, false, 9).unwrap();
        assert_eq!(h.len(), 2);
        let h = x.search("sea", None, true, 9).unwrap();
        assert_eq!((h.len(), h[0].heading.as_str()), (1, "Sources"));
        assert_eq!(x.backlinks("Moon.md").unwrap(), ["Essay.md"]);
        assert!(x.search("\"; DROP -- *", None, false, 9).is_ok());
        std::fs::remove_file(d.join("Moon.md")).unwrap();
        assert_eq!(x.refresh(Some(&v), &Board::default()).unwrap(), 1);
        assert_eq!(chunks(&"é".repeat(2000)).len(), 5);
    }
}
