//! Notes that are views. A note with `bedroq: view` at the top describes a table, a board or
//! a review deck over other notes, in Obsidian's own Bases syntax plus a small `bedroq`
//! block. One note per record; everything a view changes is a line of front matter.

use crate::vault::{self, File, Vault, front};
use chrono::NaiveDate;
use serde_json::{Map, Value, json};
use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq)]
pub struct Rec {
    pub path: String,
    pub name: String,
    pub mtime: i64,
    pub f: Map<String, Value>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: String,
    /// text, number, date, bool, select, tags, url
    pub kind: String,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Look {
    pub name: String,
    /// table, list, cards or kanban
    pub kind: String,
    pub order: Vec<String>,
    sort: Vec<(String, bool)>,
    pub group: Option<String>,
    pub group_order: Vec<String>,
    limit: usize,
    filter: Value,
}

#[derive(Debug, Clone)]
pub struct Review {
    pub ladder: Vec<i64>,
    pub cap: usize,
    skip: String,
    pub ask: Vec<String>,
    pub show: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Spec {
    pub title: String,
    pub icon: String,
    filter: Value,
    pub looks: Vec<Look>,
    pub folder: String,
    pub template: String,
    pub fields: Vec<Field>,
    stats: Vec<(String, String)>,
    pub review: Option<Review>,
    /// (label, field, value): one button that sets one field. `$today` works in the value.
    pub actions: Vec<(String, String, String)>,
    /// What could not be understood, with its line. The rest still works.
    pub errors: Vec<String>,
}

fn yaml(t: &str) -> Result<Value, String> {
    let v: serde_yaml_ng::Value = serde_yaml_ng::from_str(t).map_err(|e| e.to_string())?;
    serde_json::to_value(v).map_err(|e| e.to_string())
}

/// A fenced block by its language, and the line it starts on.
fn block<'a>(text: &'a str, lang: &str) -> Option<(&'a str, usize)> {
    let open = format!("```{lang}\n");
    let i = text.find(&open)?;
    let rest = &text[i + open.len()..];
    Some((&rest[..rest.find("\n```").map_or(rest.len(), |e| e + 1)], text[..i].matches('\n').count() + 2))
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Array(a) => a.iter().map(text).collect::<Vec<_>>().join(", "),
        v => v.to_string(),
    }
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(text).collect()).unwrap_or_default()
}

pub fn is_view(text: &str) -> bool {
    front(text).is_some_and(|f| f.lines().any(|l| l.split_once(':').is_some_and(|(k, v)| k.trim() == "bedroq" && v.trim() == "view")))
}

impl Spec {
    pub fn parse(path: &str, t: &str) -> Option<Self> {
        if !is_view(t) {
            return None;
        }
        let head = front(t).and_then(|f| yaml(f).ok()).unwrap_or_default();
        let mut s = Spec { title: head["title"].as_str().unwrap_or(vault::stem(path)).into(), icon: head["icon"].as_str().unwrap_or("board").into(), ..Default::default() };
        let read = |lang: &str, errors: &mut Vec<String>| match block(t, lang) {
            Some((b, at)) => yaml(b).unwrap_or_else(|e| {
                errors.push(format!("{lang} block at line {at}: {e}"));
                Value::Null
            }),
            None => Value::Null,
        };
        let mut errors = vec![];
        let (base, more) = (read("base", &mut errors), read("bedroq", &mut errors));
        if base.is_null() && more.is_null() && errors.is_empty() {
            errors.push("There is no ```base block saying what to show".into());
        }
        s.filter = base["filters"].clone();
        for v in base["views"].as_array().unwrap_or(&vec![]) {
            let g = &v["groupBy"];
            s.looks.push(Look {
                name: v["name"].as_str().unwrap_or("View").into(),
                kind: v["type"].as_str().unwrap_or("table").into(),
                order: strs(&v["order"]).iter().map(|o| bare(o).to_string()).collect(),
                sort: v["sort"].as_array().map(|a| a.iter().map(|x| (bare(x["property"].as_str().unwrap_or("")).to_string(), x["direction"].as_str().is_some_and(|d| d.eq_ignore_ascii_case("desc")))).collect()).unwrap_or_default(),
                group: g["property"].as_str().or(g.as_str()).map(|g| bare(g).to_string()),
                group_order: strs(&v["groupOrder"]),
                limit: v["limit"].as_u64().unwrap_or(500) as usize,
                filter: v["filters"].clone(),
            });
        }
        if s.looks.is_empty() {
            s.looks.push(Look { name: "All".into(), kind: "table".into(), limit: 500, order: vec!["file.name".into()], ..Default::default() });
        }
        s.folder = more["folder"].as_str().unwrap_or("").trim_matches('/').into();
        s.template = more["template"].as_str().unwrap_or("").into();
        if let Some(m) = more["fields"].as_object() {
            for (k, v) in m {
                let (kind, options) = if v.is_array() { ("select".to_string(), strs(v)) } else { (v["type"].as_str().or(v.as_str()).unwrap_or("text").to_string(), strs(&v["options"])) };
                s.fields.push(Field { name: k.clone(), kind, options });
            }
        }
        for x in more["stats"].as_array().unwrap_or(&vec![]).iter().take(4) {
            s.stats.push((x["label"].as_str().unwrap_or("").into(), x["count_where"].as_str().unwrap_or("").into()));
        }
        let r = &more["review"];
        if r["enabled"] == true || r.is_object() && r["enabled"].is_null() {
            let ladder: Vec<i64> = r["ladder"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).filter(|x| *x > 0).collect()).unwrap_or_default();
            s.review = Some(Review {
                ladder: if ladder.is_empty() { vec![1, 3, 7, 14, 30, 60, 120] } else { ladder },
                cap: r["daily_cap"].as_u64().unwrap_or(5) as usize,
                skip: r["exclude_where"].as_str().unwrap_or("").into(),
                ask: strs(&r["prompt_fields"]),
                show: strs(&r["reveal_fields"]),
            });
        }
        for a in more["actions"].as_array().unwrap_or(&vec![]) {
            if let Some(m) = a["set"].as_object() {
                for (k, v) in m.iter().take(1) {
                    s.actions.push((a["label"].as_str().unwrap_or(k).into(), k.clone(), text(v)));
                }
            }
        }
        // Say what is wrong with every expression now, not when a row happens to need it.
        let probe = Rec { path: String::new(), name: String::new(), mtime: 0, f: Map::new(), tags: vec![] };
        let mut check = |e: &str| {
            if !e.is_empty()
                && let Err(x) = test(e, &probe, "2026-01-01")
            {
                errors.push(x);
            }
        };
        let mut all = vec![];
        exprs(&s.filter, &mut all);
        s.looks.iter().for_each(|l| exprs(&l.filter, &mut all));
        all.extend(s.stats.iter().map(|x| x.1.clone()));
        all.extend(s.review.iter().map(|r| r.skip.clone()));
        all.iter().for_each(|e| check(e));
        s.errors = errors;
        Some(s)
    }

    /// Every record this view is about.
    pub fn records(&self, v: &Vault, files: &[File], me: &str, today: &str) -> Vec<Rec> {
        let mut out = vec![];
        for f in files.iter().filter(|f| f.path.ends_with(".md") && f.path != me && f.size < 1 << 20) {
            // Reading every note to throw most away is slow; a folder rules them out by name.
            let blank = Rec { path: f.path.clone(), name: f.name().into(), mtime: f.mtime, f: Map::new(), tags: vec![] };
            if folder_says_no(&self.filter, &blank) || self.filter.is_null() && (self.folder.is_empty() || !under(&f.path, &self.folder)) {
                continue;
            }
            let Ok(t) = v.read(&f.path) else { continue };
            let mut r = blank;
            r.f = front(&t).and_then(|y| yaml(y).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default();
            r.tags = vault::tags(&t);
            r.tags.extend(strs(&r.f.get("tags").cloned().unwrap_or_default()));
            if !is_view(&t) && all(&self.filter, &r, today) {
                out.push(r);
            }
        }
        out
    }

    pub fn show(&self, look: usize, recs: &[Rec], today: &str) -> Vec<(String, Vec<Rec>)> {
        let Some(l) = self.looks.get(look) else { return vec![] };
        let mut v: Vec<Rec> = recs.iter().filter(|r| all(&l.filter, r, today)).cloned().collect();
        v.sort_by(|a, b| {
            for (p, down) in &l.sort {
                let (x, y) = (a.get(p), b.get(p));
                // Blank goes last whichever way it is sorted.
                let o = match (x.is_null(), y.is_null()) {
                    (true, false) => Ordering::Greater,
                    (false, true) => Ordering::Less,
                    _ if *down => self.cmp(p, &y, &x),
                    _ => self.cmp(p, &x, &y),
                };
                if o != Ordering::Equal {
                    return o;
                }
            }
            a.name.to_lowercase().cmp(&b.name.to_lowercase())
        });
        v.truncate(l.limit);
        let Some(g) = &l.group else { return vec![(String::new(), v)] };
        let mut out: Vec<(String, Vec<Rec>)> = l.group_order.iter().map(|n| (n.clone(), vec![])).collect();
        if out.is_empty() {
            out = self.field(g).map(|f| f.options.iter().map(|n| (n.clone(), vec![])).collect()).unwrap_or_default();
        }
        for r in v {
            let n = text(&r.get(g));
            match out.iter_mut().find(|x| x.0 == n) {
                Some(x) => x.1.push(r),
                None => out.push((n, vec![r])),
            }
        }
        out
    }

    pub fn field(&self, n: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.name == n)
    }

    /// Options sort in the order they are written, everything else by value.
    fn cmp(&self, p: &str, a: &Value, b: &Value) -> Ordering {
        if let Some(f) = self.field(p).filter(|f| !f.options.is_empty()) {
            let at = |v: &Value| f.options.iter().position(|o| *o == text(v)).unwrap_or(99);
            return at(a).cmp(&at(b));
        }
        cmp(a, b)
    }

    pub fn stats(&self, recs: &[Rec], today: &str) -> Vec<(String, usize)> {
        self.stats.iter().map(|(l, e)| (l.clone(), recs.iter().filter(|r| e.is_empty() || test(e, r, today).unwrap_or(false)).count())).collect()
    }

    /// Records to go over today, oldest due first, up to the day's cap.
    pub fn due(&self, recs: &[Rec], today: &str) -> Vec<Rec> {
        let Some(v) = &self.review else { return vec![] };
        let done = recs.iter().filter(|r| text(&r.get("last_reviewed")) == today).count();
        let mut out: Vec<Rec> = recs
            .iter()
            .filter(|r| text(&r.get("last_reviewed")) != today && (v.skip.is_empty() || !test(&v.skip, r, today).unwrap_or(false)))
            .filter(|r| r.get("next_review").as_str().is_none_or(|d| d <= today))
            .cloned()
            .collect();
        out.sort_by_key(|r| (text(&r.get("next_review")).is_empty(), text(&r.get("next_review")), r.name.clone()));
        out.truncate(v.cap.saturating_sub(done));
        out
    }

    /// What a grade (0 again, 1 hard, 2 good, 3 easy) writes.
    pub fn grade(&self, r: &Rec, how: usize, today: &str) -> Vec<(String, Value)> {
        let Some(v) = &self.review else { return vec![] };
        let new = r.get("next_review").is_null();
        let step = r.get("review_step").as_i64().unwrap_or(0);
        let step = match how {
            0 => 0,
            1 => step - 1,
            2 => step + if new { 0 } else { 1 },
            _ => step + if new { 1 } else { 2 },
        }
        .clamp(0, v.ladder.len() as i64 - 1);
        let next = today.parse::<NaiveDate>().map(|d| (d + chrono::Duration::days(v.ladder[step as usize])).to_string()).unwrap_or_default();
        vec![("review_step".into(), json!(step)), ("next_review".into(), json!(next)), ("last_reviewed".into(), json!(today)), ("reviews".into(), json!(r.get("reviews").as_i64().unwrap_or(0) + 1))]
    }

    /// A new record from one line: words that name an option fill that field.
    pub fn record(&self, line: &str, today: &str) -> (String, String) {
        let mut words: Vec<&str> = line.split_whitespace().collect();
        let mut set: Vec<(String, Value)> = vec![];
        for f in &self.fields {
            let hit = words.iter().skip(1).position(|w| f.options.iter().any(|o| o.eq_ignore_ascii_case(w) || f.kind == "url" && w.starts_with("http"))).or_else(|| (f.kind == "url").then(|| words.iter().skip(1).position(|w| w.starts_with("http"))).flatten());
            if let Some(i) = hit {
                let w = words.remove(i + 1);
                set.push((f.name.clone(), json!(f.options.iter().find(|o| o.eq_ignore_ascii_case(w)).map_or(w, |o| o.as_str()))));
            }
        }
        let mut t = if self.template.is_empty() { "---\n---\n".to_string() } else { fill(&self.template, today) };
        if front(&t).is_none() {
            t = format!("---\n---\n{t}");
        }
        for f in &self.fields {
            let v = set.iter().find(|x| x.0 == f.name).map(|x| x.1.clone());
            let has = front(&t).is_some_and(|h| h.lines().any(|l| l.split_once(':').is_some_and(|x| x.0 == f.name)));
            if let Some(v) = v.or((!has).then_some(Value::Null)) {
                t = set_front(&t, &f.name, &v);
            }
        }
        (vault::clean_name(&words.join(" ")), t)
    }
}

/// `$today` and `$today+3d`.
pub fn fill(t: &str, today: &str) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find("$today") {
        out += &rest[..i];
        rest = &rest[i + 6..];
        let n: String = rest.strip_prefix('+').map(|r| r.chars().take_while(|c| c.is_ascii_digit()).collect()).unwrap_or_default();
        let plus = !n.is_empty() && rest[1 + n.len()..].starts_with('d');
        let days = if plus { n.parse().unwrap_or(0) } else { 0 };
        if plus {
            rest = &rest[n.len() + 2..];
        }
        out += &today.parse::<NaiveDate>().map(|d| (d + chrono::Duration::days(days)).to_string()).unwrap_or_default();
    }
    out + rest
}

/// Change one front matter value and nothing else in the note.
pub fn set_front(t: &str, key: &str, v: &Value) -> String {
    let plain = |s: &str| !s.is_empty() && !s.contains([':', '#', '"', '\'', '\n', '[', ']', '{', '}', ',', '&', '*', '!', '|', '>', '%', '@', '`']) && s.trim() == s && !s.starts_with(['-', '?']) && !["true", "false", "null", "yes", "no", "~"].contains(&s.to_lowercase().as_str()) && (s.parse::<f64>().is_err());
    let one = |v: &Value| match v {
        Value::Null => String::new(),
        Value::String(s) if plain(s) || s.parse::<NaiveDate>().is_ok() => s.clone(),
        v => v.to_string(),
    };
    let val = match v {
        Value::Array(a) => format!("[{}]", a.iter().map(one).collect::<Vec<_>>().join(", ")),
        v => one(v),
    };
    let line = format!("{key}: {val}").trim_end().to_string();
    let (head, body) = match front(t) {
        Some(f) => (f, &t[4 + f.len()..]),
        // `---` right after `---` is front matter with nothing in it.
        None if t.starts_with("---\n---") => ("", &t[3..]),
        None => return format!("---\n{line}\n---\n{t}"),
    };
    let mut out: Vec<String> = vec![];
    let mut found = false;
    let mut skip = false;
    for l in head.lines() {
        if skip && (l.starts_with([' ', '\t']) || l.starts_with("- ")) {
            continue;
        }
        skip = false;
        if l.split_once(':').is_some_and(|x| x.0 == key) {
            // A list written over several lines goes with its key.
            skip = true;
            if !std::mem::replace(&mut found, true) {
                out.push(line.clone());
            }
            continue;
        }
        out.push(l.into());
    }
    if !found {
        out.push(line);
    }
    format!("---\n{}{body}", out.join("\n"))
}

impl Rec {
    pub fn get(&self, p: &str) -> Value {
        match p {
            "file.name" | "file.basename" => json!(self.name),
            "file.path" => json!(self.path),
            "file.folder" => json!(self.path.rsplit_once('/').map_or("", |x| x.0)),
            "file.mtime" => json!(self.mtime),
            "file.tags" => json!(self.tags),
            p => self.f.get(p).cloned().unwrap_or(Value::Null),
        }
    }
    pub fn text(&self, p: &str) -> String {
        text(&self.get(p))
    }
}

/// `note.x` and `x` are the same property.
fn bare(p: &str) -> &str {
    p.strip_prefix("note.").unwrap_or(p)
}

fn cmp(a: &Value, b: &Value) -> Ordering {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        _ => text(a).to_lowercase().cmp(&text(b).to_lowercase()),
    }
}

fn exprs(f: &Value, out: &mut Vec<String>) {
    match f {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| exprs(x, out)),
        Value::Object(m) => m.values().for_each(|x| exprs(x, out)),
        _ => {}
    }
}

fn all(f: &Value, r: &Rec, today: &str) -> bool {
    match f {
        Value::String(s) => test(s, r, today).unwrap_or(false),
        Value::Array(a) => a.iter().all(|x| all(x, r, today)),
        Value::Object(m) => m.iter().all(|(k, v)| {
            let list = v.as_array().cloned().unwrap_or(vec![v.clone()]);
            match k.as_str() {
                "or" => list.is_empty() || list.iter().any(|x| all(x, r, today)),
                "not" => !list.iter().any(|x| all(x, r, today)),
                _ => list.iter().all(|x| all(x, r, today)),
            }
        }),
        _ => true,
    }
}

fn under(path: &str, dir: &str) -> bool {
    path.to_lowercase().starts_with(&format!("{}/", dir.trim_matches('/').to_lowercase()))
}

/// True if an `inFolder` that must hold already does not.
fn folder_says_no(f: &Value, r: &Rec) -> bool {
    let no = |v: &Value| v.as_str().is_some_and(|s| s.starts_with("file.inFolder(") && test(s, r, "") == Ok(false));
    no(f) || f["and"].as_array().is_some_and(|a| a.iter().any(no))
}

fn call<'a>(e: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let inner = e.strip_prefix(name)?.strip_prefix('(')?.strip_suffix(')')?;
    Some(inner.split(',').map(|x| x.trim().trim_matches(['"', '\''])).collect())
}

/// One Bases expression: a function, a comparison, or a property that must not be empty.
fn test(e: &str, r: &Rec, today: &str) -> Result<bool, String> {
    let e = e.trim();
    for (op, any) in [("||", true), ("&&", false)] {
        if e.contains(op) {
            let v: Vec<bool> = e.split(op).map(|x| test(x, r, today)).collect::<Result<_, _>>()?;
            return Ok(if any { v.iter().any(|x| *x) } else { v.iter().all(|x| *x) });
        }
    }
    if let Some(x) = e.strip_prefix('!').filter(|x| !x.starts_with('=')) {
        return Ok(!test(x, r, today)?);
    }
    if let Some(a) = call(e, "file.inFolder") {
        return Ok(under(&r.path, a[0]));
    }
    if let Some(a) = call(e, "file.hasTag") {
        return Ok(a.iter().any(|t| r.tags.iter().any(|x| x.trim_start_matches('#').eq_ignore_ascii_case(t.trim_start_matches('#')))));
    }
    if let Some((p, f)) = e.split_once(".isEmpty") {
        return if f == "()" { Ok(text(&r.get(bare(p))).is_empty()) } else { Err(format!("cannot read “{e}”")) };
    }
    if let Some((p, a)) = e.split_once(".contains(") {
        let want = a.trim_end_matches(')').trim_matches(['"', '\'']).to_lowercase();
        return Ok(text(&r.get(bare(p))).to_lowercase().contains(&want));
    }
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || "_-. ".contains(c));
    for op in ["==", "!=", ">=", "<=", ">", "<"] {
        let Some((l, v)) = e.split_once(op) else { continue };
        let (l, v) = (l.trim(), v.trim());
        if !word(l) {
            break;
        }
        let a = r.get(bare(l));
        let b = match v {
            "today()" => json!(today),
            "true" => json!(true),
            "false" => json!(false),
            "null" => Value::Null,
            v if v.starts_with(['"', '\'']) => json!(v.trim_matches(['"', '\''])),
            v => match v.parse::<f64>() {
                Ok(n) => json!(n),
                Err(_) if word(v) => r.get(bare(v)),
                Err(_) => return Err(format!("cannot read “{v}” in “{e}”")),
            },
        };
        let blank = a.is_null() || text(&a).is_empty();
        let o = if a == b || blank && b.is_null() { Ordering::Equal } else { cmp(&a, &b) };
        return Ok(match op {
            "==" => o == Ordering::Equal,
            "!=" => o != Ordering::Equal,
            // Nothing is neither before nor after anything.
            _ if blank => false,
            ">=" => o != Ordering::Less,
            "<=" => o != Ordering::Greater,
            ">" => o == Ordering::Greater,
            _ => o == Ordering::Less,
        });
    }
    if word(e) {
        let v = r.get(bare(e));
        return Ok(v == true || !v.is_boolean() && !text(&v).is_empty());
    }
    Err(format!("cannot read “{e}”"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEET: &str = include_str!("../../docs/views/LeetCode.md");
    const JOBS: &str = include_str!("../../docs/views/Job Applications.md");

    #[test]
    fn the_examples_that_ship_are_right() {
        for (n, t) in [("LeetCode", LEET), ("Job Applications", JOBS)] {
            let s = Spec::parse(&format!("Views/{n}.md"), t).unwrap();
            assert!(s.errors.is_empty(), "{n}: {:?}", s.errors);
            assert!(s.looks.len() > 1 && !s.folder.is_empty() && !s.fields.is_empty());
        }
        assert!(Spec::parse("a.md", "---\nx: 1\n---\nhello").is_none());
    }

    #[test]
    fn a_problem_is_added_found_and_reviewed() {
        let s = Spec::parse("Views/LeetCode.md", LEET).unwrap();
        let (name, t) = s.record("146 LRU Cache medium design https://leetcode.com/problems/lru-cache", "2026-12-29");
        assert_eq!(name, "146 LRU Cache");
        let d = std::env::temp_dir().join(format!("bedroq-views-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(d.join("LeetCode")).unwrap();
        let v = Vault { root: d.canonicalize().unwrap() };
        let t = set_front(&t, "status", &json!("Solved"));
        std::fs::write(d.join("LeetCode/146 LRU Cache.md"), &t).unwrap();
        std::fs::write(d.join("other.md"), "---\ndifficulty: Easy\n---\n").unwrap();
        let recs = s.records(&v, &v.files(), "Views/LeetCode.md", "2026-12-29");
        assert_eq!(recs.len(), 1, "{t}");
        assert_eq!((recs[0].text("difficulty"), recs[0].text("url")), ("Medium".into(), "https://leetcode.com/problems/lru-cache".into()));
        assert_eq!(s.due(&recs, "2026-12-29").len(), 1, "a solved one is due at once");
        let mut now = t.clone();
        for (k, x) in s.grade(&recs[0], 2, "2026-12-29") {
            now = set_front(&now, &k, &x);
        }
        std::fs::write(d.join("LeetCode/146 LRU Cache.md"), &now).unwrap();
        let recs = s.records(&v, &v.files(), "", "2026-12-29");
        assert_eq!(recs[0].text("next_review"), "2026-12-30");
        assert!(s.due(&recs, "2026-12-29").is_empty());
        assert_eq!(s.due(&recs, "2026-12-31").len(), 1);
        assert_eq!(s.grade(&recs[0], 2, "2026-12-30")[1].1, json!("2027-01-02"));
        assert_eq!(s.grade(&recs[0], 0, "2026-12-30")[1].1, json!("2026-12-31"));
        assert_eq!(s.grade(&recs[0], 3, "2026-12-30")[0].1, json!(2));
    }

    #[test]
    fn front_matter_changes_one_line() {
        let t = "---\ntitle: A # keep\ntags:\n  - x\n  - y\ndone: false\n---\nbody\n---\n";
        assert_eq!(set_front(t, "done", &json!(true)), t.replace("false", "true"));
        assert_eq!(set_front(t, "tags", &json!(["z", "w w"])), "---\ntitle: A # keep\ntags: [z, w w]\ndone: false\n---\nbody\n---\n");
        assert_eq!(set_front("hi", "a", &json!("b: c")), "---\na: \"b: c\"\n---\nhi");
        assert_eq!(set_front(t, "n", &json!("12")), t.replace("done: false\n", "done: false\nn: \"12\"\n"));
        assert_eq!(set_front("---\n---\nx", "a", &json!(1)), "---\na: 1\n---\nx");
        assert_eq!(fill("due: $today+3d, $today", "2026-12-30"), "due: 2027-01-02, 2026-12-30");
    }

    #[test]
    fn expressions_and_mistakes() {
        let r = Rec { path: "Jobs/A.md".into(), name: "A".into(), mtime: 5, f: json!({"n": 3, "d": "2026-12-01", "s": "Applied", "e": null}).as_object().unwrap().clone(), tags: vec!["x".into()] };
        for (e, want) in [("n > 2", true), ("note.n <= 2", false), ("d < today()", true), ("s == \"Applied\"", true), ("s != 'Applied'", false), ("e < today()", false), ("e.isEmpty()", true), ("!e.isEmpty()", false), ("file.hasTag(\"x\")", true), ("s.contains(\"app\")", true), ("n > 5 || s == \"Applied\"", true), ("e == null", true), ("s", true)] {
            assert_eq!(test(e, &r, "2026-12-29"), Ok(want), "{e}");
        }
        assert!(test("frob(x)", &r, "").is_err());
        let s = Spec::parse("v.md", "---\nbedroq: view\n---\n```base\nfilters: 'wat(1)'\nviews: []\n```\n").unwrap();
        assert!(s.errors[0].contains("wat"));
        let s = Spec::parse("v.md", "---\nbedroq: view\n---\n```base\nviews: [\n```\n").unwrap();
        assert!(s.errors[0].contains("line 5") || s.errors[0].contains("line 4"), "{:?}", s.errors);
    }
}
