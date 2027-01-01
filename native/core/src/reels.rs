//! Reels sent to goysleoop's DM. Hermes on the Air reads them and calls `keep`; the items
//! travel through the hub, and `file` on the Mac with the app turns the ones for the moodboard
//! or for reading into ordinary notes. Items stay the one record, so "move that to my inbox"
//! works after the note was made.

use crate::{canvas::{Doc, Node}, model::*, parse::Parsed, reader, store::Store, vault::{self, Saved, Vault}};
use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};

pub const MOOD: &str = "moodboard";
pub const NOTES: &str = "reels";
/// The canvas that fills up, and the folder for the written ones.
pub const BOARD: &str = "Moodboard.canvas";
const FOLDER: &str = "Reels";
const META: &str = "reels";

/// Save a reel, or change and move one saved before. `to` is inbox, moodboard, both of
/// those at once, note or gone.
pub fn keep(s: &mut Store, id: &str, v: &Value, source: &str, when: Parsed) -> Result<()> {
    if !id.starts_with("reel-") {
        bail!("the id starts with reel-");
    }
    let to = v["to"].as_str().context("to is inbox, moodboard, both, note or gone")?;
    if !["inbox", "moodboard", "both", "note", "gone"].contains(&to) {
        bail!("to is inbox, moodboard, both, note or gone");
    }
    s.batch("save reel", |s| {
        if to == "gone" {
            return if s.exists("item", id)? { s.delete(id) } else { Ok(()) };
        }
        let todo = ["inbox", "both"].contains(&to);
        let kind = if todo { "task" } else { "note" };
        let mut cols = vec![("kind", json!(kind)), ("deleted_at", Value::Null)];
        for (k, f) in [("title", "title"), ("body", "body"), ("url", "source_url"), ("image", "image")] {
            if let Some(t) = v[k].as_str().map(str::trim).filter(|t| !t.is_empty()) {
                cols.push((f, json!(t)));
            }
        }
        if !s.exists("item", id)? {
            let title = v["title"].as_str().context("a new one needs a title")?;
            let now = crate::store::now_ms();
            s.write("item", id, &[("title", json!(title)), ("status", json!("open")), ("source", json!(source)), ("created_at", json!(now))])?;
        }
        s.edit(id, "", &cols)?;
        let list = match to {
            "moodboard" | "both" => Some(MOOD),
            "note" => Some(NOTES),
            _ => None,
        };
        // Into the new place first: an item with none falls back into the inbox by itself.
        if let Some(l) = list {
            s.tag(id, l)?;
        }
        if !todo {
            s.unplace(id, TRAY, INBOX)?;
            if when.date.is_none() {
                for p in Board::load(s)?.places.iter().filter(|p| p.item_id == id && p.ctype == DAY) {
                    s.unplace(id, DAY, &p.cid)?;
                }
            }
        } else if when.date.is_none() {
            s.place(id, TRAY, INBOX, None)?;
        }
        if let Some(d) = when.date {
            s.schedule(id, Some(&d.to_string()), when.time.as_deref(), when.daypart.as_deref())?;
        }
        for l in Board::load(s)?.tags(id) {
            if [MOOD, NOTES].contains(&l.name.as_str()) && Some(l.name.as_str()) != list {
                s.unplace(id, LIST, &l.id)?;
            }
        }
        Ok(())
    })
}

/// Where the next card goes: under the shortest of five columns.
fn spot(d: &Doc) -> (f32, f32) {
    let col = |c: usize| {
        let x = c as f32 * (WIDE + GAP);
        d.nodes.iter().filter(|n| n.kind != "group" && n.x < x + WIDE && n.x + n.w > x).map(|n| n.y + n.h + GAP).fold(0., f32::max)
    };
    let c = (0..5).min_by(|a, b| col(*a).total_cmp(&col(*b))).unwrap();
    (c as f32 * (WIDE + GAP), col(c))
}
const WIDE: f32 = 260.;
const GAP: f32 = 24.;

/// Make the notes that are missing and take back the ones that moved elsewhere. A card or note
/// deleted by hand stays deleted, and a note edited by hand is never taken back.
pub fn file(s: &Store, v: &Vault) -> Result<usize> {
    let b = Board::load(s)?;
    let mut done: Map<String, Value> = s.meta(META).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let want = |i: &Item| b.tags(&i.id).iter().find_map(|l| [MOOD, NOTES].into_iter().find(|n| *n == l.name));
    let mut reels: Vec<&Item> = b.items.values().filter(|i| i.id.starts_with("reel-")).collect();
    reels.sort_by_key(|i| (i.created_at, i.id.clone()));
    let mut n = 0;

    let gone: Vec<String> = done.iter().filter(|(id, d)| b.item(id).and_then(want) != d["as"].as_str()).map(|(id, _)| id.clone()).collect();
    let new: Vec<(&Item, &str)> = reels.into_iter().filter(|i| !done.contains_key(&i.id) || gone.contains(&i.id)).filter_map(|i| Some((i, want(i)?))).collect();
    if gone.is_empty() && new.is_empty() {
        return Ok(0);
    }

    let old = v.read(BOARD).ok();
    let mut doc = match &old {
        Some(t) => Doc::parse(t).map_err(|e| anyhow::anyhow!("{BOARD}: {e}"))?,
        None => Doc::default(),
    };
    let mut after = done.clone();
    let mut drawn = false;
    for id in gone {
        let Some(d) = after.remove(&id) else { continue };
        for c in d["cards"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            doc.remove(c);
            drawn = true;
        }
        if let (Some(p), Some(h)) = (d["note"].as_str(), d["hash"].as_str())
            && v.read(p).is_ok_and(|t| vault::hash(&t) == h)
        {
            v.trash(p)?;
        }
        n += 1;
    }
    for (i, as_) in new {
        let pic = match &i.image {
            Some(name) => match std::fs::read(reader::blob_dir().join(name)) {
                Ok(bytes) => Some((name, bytes)),
                // Still on its way from the hub.
                Err(_) => continue,
            },
            None => None,
        };
        let pic = pic
            .map(|(name, bytes)| -> Result<_> {
                let rel = format!("attachments/reel-{}.{}", vault::clean_name(i.id.trim_start_matches("reel-")), vault::ext(name));
                let p = v.at(&rel)?;
                std::fs::create_dir_all(p.parent().context("no folder")?)?;
                std::fs::write(p, &bytes)?;
                let ratio = imagesize::blob_size(&bytes).map_or(1.5, |s| s.height as f32 / s.width.max(1) as f32);
                Ok((rel, ratio))
            })
            .transpose()?;
        if as_ == MOOD {
            let words = match &i.source_url {
                Some(u) => format!("[{}]({u})", i.title.replace(['[', ']'], "")),
                None => i.title.clone(),
            };
            let h = pic.as_ref().map_or(0., |p| (WIDE * p.1).clamp(100., 480.));
            let (x, y) = spot(&doc);
            let mut cards = vec![];
            if let Some((rel, _)) = &pic {
                let c = Node::new("file", rel, x, y, WIDE, h);
                cards.push(c.id.clone());
                doc.nodes.push(c);
            }
            let c = Node::new("text", &words, x, y + h, WIDE, 70.);
            cards.push(c.id.clone());
            doc.nodes.push(c);
            drawn = true;
            after.insert(i.id.clone(), json!({"as": MOOD, "cards": cards}));
        } else {
            let mut t = String::new();
            if let Some((rel, _)) = &pic {
                t += &format!("![[{rel}]]\n\n");
            }
            t += i.body.trim();
            t.push('\n');
            let rel = v.fresh(FOLDER, &vault::clean_name(&i.title), "md");
            let Saved::Ok(h) = v.write(&rel, &t, None)? else { continue };
            after.insert(i.id.clone(), json!({"as": NOTES, "note": rel, "hash": h}));
        }
        n += 1;
    }
    if drawn {
        let was = old.as_deref().map(vault::hash);
        // Changed in the meantime: nothing is recorded, so the next sync tries again.
        let Saved::Ok(_) = v.write(BOARD, &doc.text(), was.as_deref())? else { return Ok(0) };
    }
    if after != done {
        done = after;
        s.set_meta(META, &Value::Object(done).to_string())?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set() -> (Store, Vault, std::path::PathBuf) {
        let mut s = Store::memory().unwrap();
        s.ensure_defaults().unwrap();
        let d = std::env::temp_dir().join(format!("reels-{}", crate::store::new_id()));
        std::fs::create_dir_all(&d).unwrap();
        (s, Vault { root: d.canonicalize().unwrap() }, d)
    }
    fn put(s: &mut Store, id: &str, to: &str) {
        keep(s, id, &json!({"to": to, "title": "A lamp", "body": "Nice.", "url": "https://example.com/reel/a"}), "instagram", Parsed::default()).unwrap();
    }
    fn places(s: &Store, id: &str) -> Vec<String> {
        let b = Board::load(s).unwrap();
        b.places.iter().filter(|p| p.item_id == id).map(|p| p.ctype.clone()).collect()
    }

    #[test]
    fn a_reel_has_one_place_and_can_move() {
        let (mut s, ..) = set();
        put(&mut s, "reel-a", "inbox");
        assert_eq!(places(&s, "reel-a"), [TRAY]);
        put(&mut s, "reel-a", "moodboard");
        assert_eq!(places(&s, "reel-a"), [LIST]);
        put(&mut s, "reel-a", "note");
        assert_eq!(places(&s, "reel-a"), [LIST]);
        assert_eq!(Board::load(&s).unwrap().tags("reel-a")[0].name, NOTES);
        put(&mut s, "reel-a", "both");
        let mut p = places(&s, "reel-a");
        p.sort();
        assert_eq!(p, [LIST, TRAY]);
        let b = Board::load(&s).unwrap();
        assert!(b.item("reel-a").unwrap().is_task() && b.tags("reel-a").len() == 1 && b.tags("reel-a")[0].name == MOOD);
        put(&mut s, "reel-a", "moodboard");
        assert_eq!(places(&s, "reel-a"), [LIST]);
        put(&mut s, "reel-a", "both");
        put(&mut s, "reel-a", "gone");
        assert!(Board::load(&s).unwrap().item("reel-a").is_none());
        put(&mut s, "reel-a", "inbox");
        assert_eq!(places(&s, "reel-a"), [TRAY]);
        assert!(Board::load(&s).unwrap().item("reel-a").unwrap().is_task());
        assert!(keep(&mut s, "x", &json!({"to": "inbox", "title": "t"}), "t", Parsed::default()).is_err());
    }

    #[test]
    fn notes_follow_the_item_and_hand_edits_win() {
        let (mut s, v, d) = set();
        put(&mut s, "reel-a", "moodboard");
        put(&mut s, "reel-b", "note");
        assert_eq!(file(&s, &v).unwrap(), 2);
        assert_eq!(file(&s, &v).unwrap(), 0, "nothing twice");
        assert_eq!(Doc::parse(&v.read(BOARD).unwrap()).unwrap().nodes.len(), 1);
        assert_eq!(v.read("Reels/A lamp.md").unwrap(), "Nice.\n");

        // Deleted by hand: it stays away.
        v.write(BOARD, "{}", Some(&vault::hash(&v.read(BOARD).unwrap()))).ok();
        assert_eq!(file(&s, &v).unwrap(), 0);

        // Moved elsewhere: an untouched note goes, an edited one stays.
        put(&mut s, "reel-b", "inbox");
        file(&s, &v).unwrap();
        assert!(v.read("Reels/A lamp.md").is_err());
        put(&mut s, "reel-b", "note");
        file(&s, &v).unwrap();
        v.write("Reels/A lamp.md", "Mine now", Some(&vault::hash("Nice.\n"))).ok();
        put(&mut s, "reel-b", "gone");
        file(&s, &v).unwrap();
        assert_eq!(v.read("Reels/A lamp.md").unwrap(), "Mine now");
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn cards_fill_the_shortest_column() {
        let (mut s, v, d) = set();
        for n in 0..7 {
            put(&mut s, &format!("reel-{n}"), "moodboard");
        }
        file(&s, &v).unwrap();
        let doc = Doc::parse(&v.read(BOARD).unwrap()).unwrap();
        for (i, a) in doc.nodes.iter().enumerate() {
            assert!(doc.nodes[i + 1..].iter().all(|b| a.x != b.x || a.y + a.h <= b.y || b.y + b.h <= a.y), "cards overlap");
        }
        std::fs::remove_dir_all(d).ok();
    }
}
