//! How what you wrote felt, over the years. Every post, and everything personal you told
//! ChatGPT, is judged one by one by Apple's model on this Mac (`helper/main.swift`); the
//! words never leave it, and the verdicts are kept in the Vault, encrypted like the rest.

use crate::{chats, helper::Helper, safe::{Entry, Safe}, store::Store};
use anyhow::{Result, bail};
use chrono::{Datelike, Local, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, HashMap, HashSet}, time::Duration};

/// The entry the verdicts are kept in.
pub const MOODS: &str = "moods";
/// A post made here out of something told to ChatGPT.
pub const TOLD: &str = "post-gpt-";
/// Shorter than this is "yes, the second one".
const SHORT: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    /// Of the text that was judged, so an edited post is judged again.
    pub h: u64,
    /// About their own life. A post always is.
    pub p: bool,
    /// -2 despair, -1 low, 0 flat, 1 good, 2 joyful. None if it could not be told.
    pub m: Option<i8>,
}
pub type Marks = HashMap<String, Mark>;

/// One thing written: a post, something added to one, or a message to ChatGPT.
#[derive(Clone, Debug)]
pub struct Bit {
    pub id: String,
    /// The entry it is in, and for a message which one.
    pub entry: String,
    pub n: Option<usize>,
    pub at: i64,
    pub text: String,
    /// It repeats a post and adds to it.
    pub quotes: bool,
}

fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

/// Their own words in a post: no pictures, and nothing they reblogged.
fn own(s: &str) -> String {
    s.lines().filter(|l| !l.starts_with('>') && !l.starts_with("![") && !l.starts_with("[picture](")).collect::<Vec<_>>().join("\n").trim().to_string()
}

pub fn bits(all: &[Entry]) -> Vec<Bit> {
    let posts: HashMap<&str, &Entry> = all.iter().filter(|e| e.kind == "post").map(|e| (e.id.as_str(), e)).collect();
    let mut v = vec![];
    for e in all {
        match e.kind.as_str() {
            "post" => v.push(Bit { id: e.id.clone(), entry: e.id.clone(), n: None, at: e.at, text: own(&e.body), quotes: false }),
            "add" if e.from == "me" => v.push(Bit { id: e.id.clone(), entry: e.about.clone(), n: None, at: e.at, text: own(&e.body), quotes: false }),
            "chat" => v.extend(e.talk.iter().enumerate().filter(|(_, m)| m.me && !posts.contains_key(format!("{TOLD}{}", m.id).as_str())).map(|(n, m)| {
                // What a message repeats from a post was counted when it was posted.
                let post = posts.get(m.post.as_str());
                let text = post.map_or_else(|| m.text.clone(), |p| chats::added(&p.body, &m.text));
                Bit { id: m.id.clone(), entry: e.id.clone(), n: Some(n), at: m.at, text: text.trim().into(), quotes: post.is_some() }
            }).filter(|b| b.text.chars().count() >= SHORT)),
            _ => {}
        }
    }
    v.retain(|b| b.at > 0 && b.text.chars().any(char::is_alphabetic));
    v.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.id.cmp(&b.id)));
    v
}

pub fn marks(all: &[Entry]) -> Marks {
    all.iter().find(|e| e.id == MOODS).and_then(|e| serde_json::from_str(&e.body).ok()).unwrap_or_default()
}

pub fn keep(safe: &Safe, s: &mut Store, m: &Marks) -> Result<()> {
    safe.put(s, &Entry { id: MOODS.into(), kind: "state".into(), body: serde_json::to_string(m)?, ..Default::default() })
}

/// What has not been judged yet, newest first.
pub fn left(all: &[Entry], m: &Marks) -> Vec<Bit> {
    bits(all).into_iter().filter(|b| m.get(&b.id).is_none_or(|x| x.h != hash(&b.text))).collect()
}

/// The model reads about two pages at once: the start, and how it ended.
fn cut(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    if c.len() <= 3000 { s.into() } else { format!("{}\n…\n{}", c[..1800].iter().collect::<String>(), c[c.len() - 1200..].iter().collect::<String>()) }
}

/// The model answers in a word of its own choosing now and then, near the ones it was given.
pub fn score(word: &str) -> Option<i8> {
    let w: String = word.trim().to_lowercase().chars().take_while(|c| c.is_alphabetic()).collect();
    Some(match w.as_str() {
        "despair" | "despairing" | "hopeless" | "panic" | "suicidal" | "desperate" | "devastated" | "worthless" | "self" => -2,
        "sad" | "low" | "hurt" | "lonely" | "angry" | "ashamed" | "anxious" | "frustrated" | "worried" | "tired" | "overwhelmed" | "guilty" | "scared" | "afraid" | "jealous" | "confused" | "stressed" | "upset" | "disappointed" | "bitter" | "exhausted" | "numb" | "empty" => -1,
        "flat" | "neutral" | "ordinary" | "mixed" | "nostalgic" | "bored" | "curious" => 0,
        "good" | "calm" | "hopeful" | "content" | "relieved" | "grateful" | "peaceful" | "happy" | "amused" => 1,
        "joyful" | "joy" | "excited" | "love" | "proud" | "elated" | "ecstatic" => 2,
        _ => return None,
    })
}

/// One word from the model. Empty if it would not say.
fn ask(h: &mut Helper, what: &str, text: &str) -> Result<String> {
    for wait in [2, 5, 15, 30] {
        match h.feel(what, &cut(text)) {
            // macOS holds the model back when it has better things to do.
            Err(e) if e.to_string() == "busy" => std::thread::sleep(Duration::from_secs(wait)),
            r => return r,
        }
    }
    bail!("this Mac's own model is busy; it carries on next time the Vault is opened")
}

/// Judge what is left. `tell` hears how far it is and says whether to go on.
pub fn judge(h: &mut Helper, all: &[Entry], m: &mut Marks, tell: &mut dyn FnMut(&Marks, usize, usize) -> bool) -> Result<()> {
    let todo = left(all, m);
    // What was deleted leaves no trace here either.
    let there: HashSet<String> = bits(all).into_iter().map(|b| b.id).collect();
    m.retain(|id, _| there.contains(id));
    for (n, b) in todo.iter().enumerate() {
        if !tell(m, n, todo.len()) {
            return Ok(());
        }
        // Where it refuses to look, that is worth knowing too: those are counted as unsure.
        let p = b.n.is_none() || { let w = ask(h, "personal", &b.text)?.to_lowercase(); w.is_empty() || w.starts_with("personal") };
        let mood = if p { score(&ask(h, "mood", &b.text)?) } else { None };
        m.insert(b.id.clone(), Mark { h: hash(&b.text), p, m: mood });
    }
    tell(m, todo.len(), todo.len());
    Ok(())
}

/// The three longest things said in a conversation, which is enough to tell what it was.
pub fn gist(c: &chats::Convo) -> Vec<String> {
    let mut v: Vec<&String> = c.said.iter().filter(|m| m.me && m.text.chars().count() >= SHORT).map(|m| &m.text).collect();
    v.sort_by_key(|t| std::cmp::Reverse(t.len().min(3000)));
    v.into_iter().take(3).map(|t| cut(t)).collect()
}

/// Whether a conversation is about their own life: most of its gist is.
pub fn personal(h: &mut Helper, gist: &[String]) -> Result<bool> {
    let mut yes = 0;
    for t in gist {
        yes += ask(h, "personal", t)?.to_lowercase().starts_with("personal") as usize;
    }
    Ok(yes * 2 > gist.len())
}

/// What was told to ChatGPT and never posted, long enough to be a post.
pub fn stories(all: &[Entry], m: &Marks) -> Vec<Bit> {
    bits(all).into_iter().filter(|b| b.n.is_some() && !b.quotes && b.text.chars().count() >= 200 && m.get(&b.id).is_some_and(|x| x.p)).collect()
}

fn local(ms: i64) -> chrono::DateTime<Local> {
    chrono::DateTime::from_timestamp_millis(ms).unwrap_or_default().with_timezone(&Local)
}

/// Which of it to count.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum From {
    #[default]
    All,
    Blog,
    Chats,
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Sum {
    pub mean: f32,
    /// Days of a month, or things written on a day.
    pub n: usize,
}

#[derive(Default, Debug)]
pub struct Tally {
    pub days: BTreeMap<NaiveDate, Sum>,
    /// By the first of the month. A day counts once however much was written on it.
    pub months: BTreeMap<NaiveDate, Sum>,
    /// Between midnight and five, and the rest of the day.
    pub night: Sum,
    pub day: Sum,
    /// Personal, but the model could not say.
    pub unsure: usize,
}

fn means<K: Ord>(v: impl Iterator<Item = (K, f32)>) -> BTreeMap<K, Sum> {
    let mut o: BTreeMap<K, Sum> = BTreeMap::new();
    for (k, x) in v {
        let s = o.entry(k).or_default();
        s.mean += x;
        s.n += 1;
    }
    o.values_mut().for_each(|s| s.mean /= s.n as f32);
    o
}

pub fn tally(bits: &[Bit], m: &Marks, from: From) -> Tally {
    let of = bits.iter().filter(|b| match from { From::All => true, From::Blog => b.n.is_none(), From::Chats => b.n.is_some() });
    let judged: Vec<_> = of.filter_map(|b| Some((local(b.at), m.get(&b.id).filter(|x| x.p)?.m))).collect();
    let felt = || judged.iter().filter_map(|(t, m)| Some((t, m.as_ref().copied()? as f32)));
    let days = means(felt().map(|(t, m)| (t.date_naive(), m)));
    let months = means(days.iter().filter_map(|(d, s)| Some((d.with_day(1)?, s.mean))));
    let mut by = means(felt().map(|(t, m)| (t.hour() < 5, m)));
    Tally { days, months, night: by.remove(&true).unwrap_or_default(), day: by.remove(&false).unwrap_or_default(), unsure: judged.iter().filter(|j| j.1.is_none()).count() }
}

pub fn date(ms: i64) -> NaiveDate {
    local(ms).date_naive()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safe::Said;

    fn at(d: &str, h: u32) -> i64 {
        d.parse::<NaiveDate>().unwrap().and_hms_opt(h, 0, 0).unwrap().and_local_timezone(Local).unwrap().timestamp_millis()
    }

    #[test]
    fn each_thing_counts_once_and_a_day_counts_once() {
        let post = "Walked home the long way tonight. The lake was completely flat and I thought about the summer.";
        let long = "I have been going back over what happened at dinner. ".repeat(6);
        let say = |id: &str, t: &str, post: &str, ms| Said { id: id.into(), me: true, at: ms, text: t.into(), post: post.into(), ..Default::default() };
        let mut all = vec![
            Entry { id: "post-1".into(), kind: "post".into(), body: format!("> **moth**\n>\n> not mine\n\n{post}\n\n![](sealed:pic-1)"), at: at("2024-03-02", 2), ..Default::default() },
            Entry { id: "post-2".into(), kind: "post".into(), body: "![](sealed:pic-2)".into(), at: at("2024-03-02", 2), ..Default::default() },
            Entry { id: "chat-a".into(), kind: "chat".into(), talk: vec![say("a", post, "post-1", at("2024-03-03", 12)), say("b", &long, "", at("2024-03-02", 12)), say("c", "yes, do the second one", "", at("2024-03-02", 12)), say("d", &long, "", at("2024-04-09", 12))], ..Default::default() },
        ];
        let b = bits(&all);
        assert_eq!(b.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["d", "b", "post-1"], "a repeated post, a picture and a short answer are left out");
        assert!(b[2].text.starts_with("Walked") && b[2].text.ends_with("summer."));

        let mut m: Marks = b.iter().zip([1, -2, 0]).map(|(b, x)| (b.id.clone(), Mark { h: hash(&b.text), p: true, m: Some(x) })).collect();
        assert!(left(&all, &m).is_empty());
        let t = tally(&b, &m, From::All);
        assert_eq!(t.months.values().map(|s| (s.mean, s.n)).collect::<Vec<_>>(), [(-1., 1), (1., 1)]);
        assert_eq!((t.night, t.day), (Sum { mean: 0., n: 1 }, Sum { mean: -0.5, n: 2 }));
        assert_eq!(tally(&b, &m, From::Blog).months.len(), 1);

        assert_eq!(stories(&all, &m).len(), 2);
        m.get_mut("d").unwrap().p = false;
        assert_eq!(stories(&all, &m).len(), 1, "only what is personal");
        all.push(Entry { id: format!("{TOLD}b"), kind: "post".into(), body: long.clone(), at: at("2024-03-02", 12), ..Default::default() });
        assert!(stories(&all, &m).is_empty(), "already a post");
        assert_eq!(bits(&all).len(), 3, "and it is not counted twice");
        all[0].body += "\n\nEdited.";
        assert_eq!(left(&all, &m).len(), 2, "an edited post is judged again");
    }

    #[test]
    fn words_near_the_ones_asked_for_count() {
        assert_eq!([score("Sad."), score("hopeless"), score(" joyful\n"), score("banana"), score("")], [Some(-1), Some(-2), Some(2), None, None]);
        assert!(cut(&"é".repeat(9000)).chars().count() < 3010);
    }
}
