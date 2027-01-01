//! One-way copy of the v1 (SvelteKit) database. Opened read-only; v1 keeps working.
//! Only ids the native store has never seen are written, so re-running is safe.

use crate::{model::*, store::{Store, now_ms}};
use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub items: usize,
    pub placements: usize,
    pub lists: usize,
    pub skipped: usize,
}

pub fn default_path() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/teauxdeaux/data.db")
}

fn rows(c: &Connection, sql: &str) -> Result<Vec<serde_json::Map<String, Value>>> {
    let mut st = c.prepare(sql)?;
    let names: Vec<String> = st.column_names().into_iter().map(|s| s.to_string()).collect();
    let out = st
        .query_map([], |r| {
            names
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    Ok((n.clone(), match r.get_ref(i)? {
                        rusqlite::types::ValueRef::Integer(v) => json!(v),
                        rusqlite::types::ValueRef::Real(v) => json!(v),
                        rusqlite::types::ValueRef::Text(v) => json!(String::from_utf8_lossy(v)),
                        _ => Value::Null,
                    }))
                })
                .collect()
        })?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

pub fn import(s: &mut Store, path: &Path) -> Result<Report> {
    let old = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).with_context(|| format!("opening {}", path.display()))?;
    s.ensure_defaults()?;
    s.batch("", |s| {
        let mut rep = Report::default();
        // Tables are copied column for column; only the names that changed are mapped.
        for (from, to, map) in [
            ("category", "category", &[("name", "name"), ("ord", "sort_order"), ("color", "color"), ("created_at", "created_at")][..]),
            ("sublist", "list", &[("name", "name"), ("emoji", "emoji"), ("ord", "sort_order"), ("color", "color"), ("texture", "texture"), ("color_scope", "color_scope"), ("category_id", "category_id"), ("created_at", "created_at")][..]),
            ("tray", "tray", &[("name", "name"), ("emoji", "emoji"), ("ord", "sort_order"), ("color", "color"), ("built_in", "built_in"), ("created_at", "created_at")][..]),
        ] {
            for r in rows(&old, &format!("SELECT * FROM {from} WHERE deleted_at IS NULL"))? {
                let id = r["id"].as_str().unwrap_or_default().to_string();
                if s.exists(to, &id)? {
                    continue;
                }
                let cols: Vec<(&str, Value)> = map.iter().map(|(n, o)| (*n, r.get(*o).cloned().unwrap_or(Value::Null))).collect();
                s.write(to, &id, &cols)?;
                rep.lists += (to == "list") as usize;
            }
        }
        let mut fresh = std::collections::HashSet::new();
        for r in rows(&old, "SELECT * FROM item WHERE deleted_at IS NULL")? {
            let id = r["id"].as_str().unwrap_or_default().to_string();
            if s.exists("item", &id)? {
                rep.skipped += 1;
                continue;
            }
            let body = r["notes_doc"].as_str().and_then(|d| serde_json::from_str::<Value>(d).ok()).map(|d| to_markdown(&d)).unwrap_or_default();
            let g = |k: &str| r.get(k).cloned().unwrap_or(Value::Null);
            s.write("item", &id, &[
                ("kind", g("type")), ("title", g("title")), ("body", json!(body)), ("parent_id", g("parent_id")), ("status", g("status")),
                ("closed_at", g("closed_at")), ("due_date", g("due_date")), ("due_time", g("due_time")), ("daypart", g("daypart")),
                ("remind_at", g("remind_at")), ("urgent", g("is_urgent")), ("important", g("is_important")), ("color", g("bg_color")),
                ("texture", g("texture")), ("overdue_since", g("overdue_since")), ("collapsed", g("collapsed")), ("source", json!("v1")),
                ("created_at", g("created_at")), ("updated_at", g("updated_at")),
            ])?;
            fresh.insert(id);
            rep.items += 1;
        }
        // Latest day wins, as v1 treated `due_date`.
        for r in rows(&old, "SELECT * FROM placement ORDER BY created_at")? {
            let item = r["item_id"].as_str().unwrap_or_default();
            if !fresh.contains(item) {
                continue;
            }
            let cid = r["container_id"].as_str().unwrap_or("");
            let (ctype, cid) = match r["container_type"].as_str().unwrap_or("") {
                "day" => {
                    if s.get("item", item, "due_date")?.as_str() != Some(cid) {
                        continue;
                    }
                    (DAY, cid)
                }
                "sublist" => (LIST, cid),
                "important" if cid.is_empty() => (IMPORTANT, ""),
                "inbox" => (TRAY, if cid.is_empty() { INBOX } else { cid }),
                _ => continue,
            };
            s.write("placement", &place_id(item, ctype, cid), &[("item_id", json!(item)), ("ctype", json!(ctype)), ("cid", json!(cid)), ("ord", r["sort_order"].clone()), ("created_at", r["created_at"].clone())])?;
            rep.placements += 1;
        }
        for r in rows(&old, "SELECT * FROM time_entry WHERE ended_at IS NOT NULL")? {
            if fresh.contains(r["item_id"].as_str().unwrap_or_default()) {
                let id = r["id"].as_str().unwrap_or_default().to_string();
                s.write("time_entry", &id, &[("item_id", r["item_id"].clone()), ("who", json!("me")), ("started_at", r["started_at"].clone()), ("ended_at", r["ended_at"].clone())])?;
            }
        }
        s.set_meta("v1_import", &now_ms().to_string())?;
        Ok(rep)
    })
}

/// ProseMirror JSON to Markdown. An unknown node keeps its text.
pub fn to_markdown(doc: &Value) -> String {
    let mut out = String::new();
    for n in kids(doc) {
        block(n, "", &mut out);
    }
    out.trim().to_string()
}

fn kids(n: &Value) -> impl Iterator<Item = &Value> {
    n["content"].as_array().into_iter().flatten()
}

fn inline(n: &Value) -> String {
    kids(n)
        .map(|c| match c["type"].as_str().unwrap_or("") {
            "text" => {
                let mut t = c["text"].as_str().unwrap_or("").to_string();
                for m in c["marks"].as_array().into_iter().flatten() {
                    t = match m["type"].as_str().unwrap_or("") {
                        "bold" | "strong" => format!("**{t}**"),
                        "italic" | "em" => format!("*{t}*"),
                        "strike" => format!("~~{t}~~"),
                        "code" => format!("`{t}`"),
                        "link" => format!("[{t}]({})", m["attrs"]["href"].as_str().unwrap_or("")),
                        _ => t,
                    };
                }
                t
            }
            "hardBreak" => "  \n".into(),
            "image" => format!("![{}]({})", c["attrs"]["alt"].as_str().unwrap_or(""), c["attrs"]["src"].as_str().unwrap_or("")),
            _ => inline(c),
        })
        .collect()
}

fn block(n: &Value, pad: &str, out: &mut String) {
    let a = &n["attrs"];
    let s = |k: &str| a[k].as_str().unwrap_or("").to_string();
    match n["type"].as_str().unwrap_or("") {
        "heading" => out.push_str(&format!("{} {}\n\n", "#".repeat(a["level"].as_u64().unwrap_or(1) as usize), inline(n))),
        "bulletList" | "orderedList" | "taskList" => {
            for (i, li) in kids(n).enumerate() {
                let mark = match n["type"].as_str() {
                    Some("orderedList") => format!("{}. ", i + 1),
                    Some("taskList") => format!("- [{}] ", if li["attrs"]["checked"] == json!(true) { "x" } else { " " }),
                    _ => "- ".into(),
                };
                let mut first = true;
                for c in kids(li) {
                    if first {
                        out.push_str(&format!("{pad}{mark}{}\n", inline(c)));
                        first = false;
                    } else {
                        block(c, &format!("{pad}  "), out);
                    }
                }
            }
            if pad.is_empty() {
                out.push('\n');
            }
        }
        "codeBlock" => out.push_str(&format!("```{}\n{}\n```\n\n", s("language"), inline(n))),
        "blockquote" => {
            let mut inner = String::new();
            kids(n).for_each(|c| block(c, "", &mut inner));
            inner.trim().lines().for_each(|l| out.push_str(&format!("> {l}\n")));
            out.push('\n');
        }
        "linkCard" => {
            let title = s("title").split_whitespace().collect::<Vec<_>>().join(" ").replace(['[', ']'], "");
            out.push_str(&format!("[{}]({})\n\n", if title.is_empty() { s("href") } else { title }, s("href")));
        }
        "image" => out.push_str(&format!("![{}]({})\n\n", s("alt"), s("src"))),
        "horizontalRule" => out.push_str("---\n\n"),
        _ => {
            let t = inline(n);
            if !t.trim().is_empty() {
                out.push_str(&format!("{pad}{t}\n{}", if pad.is_empty() { "\n" } else { "" }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prosemirror_to_markdown() {
        let d = json!({"type":"doc","content":[
            {"type":"heading","attrs":{"level":2},"content":[{"type":"text","text":"Hi"}]},
            {"type":"bulletList","content":[{"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"a","marks":[{"type":"bold"}]}]},
                {"type":"bulletList","content":[{"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"b"}]}]}]}]}]},
            {"type":"linkCard","attrs":{"href":"https://x.y","title":"T\n[x]"}},
            {"type":"mystery","content":[{"type":"text","text":"kept"}]}]});
        assert_eq!(to_markdown(&d), "## Hi\n\n- **a**\n  - b\n\n[T x](https://x.y)\n\nkept");
    }
}
