//! ChatGPT conversations from its own data export, for the Vault. Read straight out of the
//! zip into memory; nothing is unpacked to disk. Forks inside a conversation are kept and
//! marked, a "Branch of" conversation starts where it left the one it came from, and a
//! message that quotes a journal post is tied to that post.

use crate::{safe::{Entry, Safe, Said}, store::{Store, now_ms}};
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::{collections::{HashMap, HashSet, hash_map::DefaultHasher}, hash::{Hash, Hasher}, path::Path, process::Command};

pub struct Convo {
    pub id: String,
    pub title: String,
    pub made: i64,
    pub changed: i64,
    pub said: Vec<Said>,
}

/// A zip as it was emailed, or a `conversations.json` out of one. Newest first.
pub fn read(p: &Path) -> Result<Vec<Convo>> {
    let mut files: Vec<Vec<u8>> = vec![];
    if p.extension().is_some_and(|e| e == "zip") {
        let names = Command::new("/usr/bin/unzip").arg("-Z1").arg(p).output()?;
        let names = String::from_utf8_lossy(&names.stdout).into_owned();
        for n in names.lines().filter(|n| n.rsplit('/').next().is_some_and(|f| f.starts_with("conversations") && f.ends_with(".json"))) {
            let o = Command::new("/usr/bin/unzip").arg("-p").arg(p).arg(n).output()?;
            if !o.status.success() {
                bail!("could not read {n} in that zip");
            }
            files.push(o.stdout);
        }
    } else {
        files.push(std::fs::read(p)?);
    }
    if files.is_empty() {
        bail!("there are no conversations in that zip");
    }
    let mut v = vec![];
    for f in files {
        let j: Vec<Value> = serde_json::from_slice(&f).context("that is not a ChatGPT export")?;
        v.extend(j.iter().filter_map(convo));
    }
    v.sort_by_key(|c| std::cmp::Reverse(c.changed));
    Ok(v)
}

fn ms(v: &Value) -> i64 {
    (v.as_f64().unwrap_or(0.) * 1000.) as i64
}

fn convo(c: &Value) -> Option<Convo> {
    let map = c["mapping"].as_object()?;
    // The path that is on screen; everything else is a branch that was left.
    let (mut main, mut at) = (HashSet::new(), c["current_node"].as_str());
    while let Some(n) = at.filter(|n| main.insert(n.to_string())) {
        at = map.get(n).and_then(|n| n["parent"].as_str());
    }
    let mut said: Vec<Said> = map
        .iter()
        .filter_map(|(id, n)| {
            let m = &n["message"];
            let who = m["author"]["role"].as_str()?;
            if !["user", "assistant"].contains(&who) || m["metadata"]["is_visually_hidden_from_conversation"] == true || !["text", "multimodal_text"].contains(&m["content"]["content_type"].as_str()?) {
                return None;
            }
            let text = m["content"]["parts"].as_array()?.iter().filter_map(|p| p.as_str().or(p["text"].as_str())).collect::<Vec<_>>().join("\n\n");
            let text = if who == "assistant" { crate::reader::clean(&text).text } else { text.trim().to_string() };
            (!text.is_empty()).then(|| Said { id: id.clone(), me: who == "user", at: ms(&m["create_time"]), text, side: !main.contains(id), post: String::new() })
        })
        .collect();
    said.sort_by_key(|s| s.at);
    (!said.is_empty()).then(|| Convo {
        id: c["conversation_id"].as_str().or(c["id"].as_str()).unwrap_or("").into(),
        title: c["title"].as_str().filter(|t| !t.is_empty()).unwrap_or("Untitled").into(),
        made: ms(&c["create_time"]),
        changed: ms(&c["update_time"]),
        said,
    })
    .filter(|c| !c.id.is_empty())
}

fn norm(s: &str) -> Vec<String> {
    s.split_whitespace().map(|w| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()).filter(|w| !w.is_empty()).collect()
}

/// Every run of four words.
fn runs(s: &str) -> HashSet<u64> {
    norm(s).windows(4).map(|w| { let mut h = DefaultHasher::new(); w.hash(&mut h); h.finish() }).collect()
}

/// The post a message quotes: at least half of a post is in it, or most of it is from one.
fn quoted(m: &HashSet<u64>, posts: &[(String, HashSet<u64>)]) -> Option<String> {
    let best = posts
        .iter()
        .filter(|p| p.1.len() >= 6)
        .map(|p| (p.1.intersection(m).count(), p))
        .filter(|(n, p)| *n >= 6 && (*n * 2 >= p.1.len() || *n * 10 >= m.len() * 6))
        .max_by_key(|(n, _)| *n)?;
    Some(best.1.0.clone())
}

/// What a message says that the post did not, by paragraph.
pub fn added(post: &str, text: &str) -> String {
    let had = runs(post);
    let known: HashSet<String> = post.lines().map(|l| norm(l).join(" ")).collect();
    text.split('\n')
        .filter(|l| {
            let r = runs(l);
            if r.is_empty() { !l.trim().is_empty() && !known.contains(&norm(l).join(" ")) } else { r.iter().filter(|x| had.contains(x)).count() * 2 < r.len() }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Bring conversations in, or bring ones already here up to date.
pub fn import(safe: &Safe, s: &mut Store, mut convos: Vec<Convo>) -> Result<usize> {
    let all = safe.all(s)?;
    let posts: Vec<(String, HashSet<u64>)> = all.iter().filter(|e| e.kind == "post" && e.from != "ChatGPT").map(|e| (e.id.clone(), runs(&e.body))).collect();
    // Who said each thing first, so a branch does not repeat what it began with.
    let mut first: HashMap<(bool, i64, String), (String, String)> = HashMap::new();
    let coming: HashSet<String> = convos.iter().map(|c| format!("chat-{}", c.id)).collect();
    let key = |m: &Said| (m.me, m.at, m.text.chars().take(200).collect::<String>());
    for e in all.iter().filter(|e| e.kind == "chat" && !coming.contains(&e.id)) {
        for m in &e.talk {
            first.entry(key(m)).or_insert((e.id.clone(), e.title.clone()));
        }
    }
    convos.sort_by_key(|c| c.made);
    let n = convos.len();
    for c in convos {
        let id = format!("chat-{}", c.id);
        let shared = c.said.iter().take_while(|m| first.contains_key(&key(m))).count();
        let from = (shared > 0).then(|| first[&key(&c.said[shared - 1])].clone());
        let mut talk: Vec<Said> = c.said.into_iter().skip(shared).collect();
        for m in &mut talk {
            first.entry(key(m)).or_insert((id.clone(), c.title.clone()));
            if m.me && m.text.len() > 60 {
                m.post = quoted(&runs(&m.text), &posts).unwrap_or_default();
            }
        }
        let at = talk.first().map_or(c.made, |m| m.at);
        safe.put(s, &Entry {
            id,
            kind: "chat".into(),
            title: c.title,
            day: chrono::DateTime::from_timestamp_millis(at).unwrap_or_default().with_timezone(&chrono::Local).format("%Y-%m-%d").to_string(),
            from: "ChatGPT".into(),
            about: from.as_ref().map(|f| f.0.clone()).unwrap_or_default(),
            body: from.map(|f| format!("Branches off “{}” after {shared} messages", f.1)).unwrap_or_default(),
            talk,
            at,
            changed: if c.changed > 0 { c.changed } else { now_ms() },
            ..Default::default()
        })?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(parent: Option<&str>, who: &str, at: i64, text: &str) -> Value {
        json!({"parent": parent, "message": {"author": {"role": who}, "create_time": at, "content": {"content_type": "text", "parts": [text]}}})
    }

    #[test]
    fn forks_are_kept_and_posts_are_found() {
        let post = "Walked home the long way tonight. The lake was completely flat and I thought about the summer we never had.";
        let quote = format!("ok so this is the post: {post}\n\nwhat I left out is that I called her first and hung up");
        let a = json!({"conversation_id": "a", "title": "Megathread", "create_time": 1, "update_time": 9, "current_node": "4", "mapping": {
            "1": node(None, "system", 0, "hidden"), "2": node(Some("1"), "user", 2, &quote), "3": node(Some("2"), "assistant", 3, "left behind"), "4": node(Some("2"), "assistant", 4, "kept")}});
        let b = json!({"conversation_id": "b", "title": "Branch · Megathread", "create_time": 5, "update_time": 9, "current_node": "z", "mapping": {
            "x": node(None, "user", 2, &quote), "y": node(Some("x"), "assistant", 4, "kept"), "z": node(Some("y"), "user", 6, "rambling elsewhere")}});
        let dir = std::env::temp_dir().join(format!("bedroq-chats-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("conversations-000.json"), json!([b, a]).to_string()).unwrap();
        Command::new("/usr/bin/zip").arg("-qj").arg(dir.join("e.zip")).arg(dir.join("conversations-000.json")).status().unwrap();
        let v = read(&dir.join("e.zip")).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(v.len(), 2);

        let mut s = Store::memory().unwrap();
        let safe = Safe::create(&mut s, "correct horse").unwrap();
        safe.put(&mut s, &Entry { id: "post-1".into(), kind: "post".into(), body: post.into(), ..Default::default() }).unwrap();
        import(&safe, &mut s, v).unwrap();
        let all = safe.all(&s).unwrap();
        let get = |id: &str| all.iter().find(|e| e.id == id).unwrap();
        assert_eq!(get("chat-a").talk.iter().map(|m| (m.me, m.side)).collect::<Vec<_>>(), [(true, false), (false, true), (false, false)]);
        assert_eq!(get("chat-a").talk[0].post, "post-1");
        assert_eq!((get("chat-b").talk.len(), get("chat-b").about.as_str()), (1, "chat-a"), "only what the branch added");
        assert_eq!(added(post, &get("chat-a").talk[0].text).trim(), "what I left out is that I called her first and hung up");
    }
}
