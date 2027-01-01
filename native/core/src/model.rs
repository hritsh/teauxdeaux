//! Items, where they sit, and every rule about moving them. Identity is separate from
//! placement: the same item can sit on a day, in a list and in Important at once.

use crate::{frac, parse::{self, Parsed}, split, store::{Store, new_id, now_ms}};
use anyhow::{Result, bail};
use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, Timelike};
use rusqlite::Row;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;

pub const DAY: &str = "day";
pub const LIST: &str = "list";
pub const IMPORTANT: &str = "important";
pub const TRAY: &str = "tray";
pub const INBOX: &str = "inbox";
/// The Space: a page where cards lie anywhere. Their `x` and `y` are points on that page, `w`
/// the width and `h` how many times bigger than ordinary everything in the card is drawn.
pub const SPACE: &str = "space";
/// The same cards while the Space is split in three: `x` is the section, 0 to 2, plus how far
/// across it, so a card keeps its spot in any window. What is being done decides the section.
pub const SPLIT: &str = "split";
pub const COLORS: [&str; 7] = ["amber", "sky", "mint", "violet", "pink", "orange", "lime"];

/// What a thing is about. Fixed and short on purpose: the on-device model picks from this
/// list, every category has one colour everywhere, and nobody has to maintain it.
/// (id, name, colour, icon, what the model is told)
pub const CATS: [(&str, &str, &str, &str, &str); 11] = [
    ("buy", "Buy", "yellow", "cart", "something to buy, order or return"),
    ("errand", "Errands", "orange", "pin", "a place to go, a pickup, a form, paperwork, an appointment"),
    ("school", "School", "blue", "grad", "classes, exams, homework, professors, advisors, university"),
    ("work", "Work", "slate", "briefcase", "jobs, applications, interviews, clients, meetings"),
    ("code", "Code", "cyan", "terminal", "programming, servers, apps, devices, side projects"),
    ("money", "Money", "green", "dollar", "bills, fees, banks, rent, refunds, taxes"),
    ("health", "Health", "red", "heart", "doctor, medicine, supplements, gym, sleep"),
    ("people", "People", "pink", "chat", "calling, messaging or meeting someone"),
    ("media", "Media", "purple", "play", "watching, reading, listening, music, video editing, posting"),
    ("home", "Home", "teal", "home", "cleaning, laundry, cooking, repairs, the house"),
    ("idea", "Ideas", "purple", "bulb", "a thought or something to make someday"),
];

/// How much of a day a floating card must cover before that day counts as its own.
const COVER: f64 = 0.25;

/// The days a floating card belongs to, as (first day, how many), from its left edge and
/// width measured in days. A sliver over the line does not count; a small card belongs to
/// the day its middle is in.
pub fn cover(x: f64, w: f64) -> (i64, i64) {
    let on = |d: i64| (x + w).min(d as f64 + 1.) - x.max(d as f64) >= COVER;
    let (a, b) = (x.floor() as i64, (x + w).ceil() as i64);
    match ((a..b).find(|d| on(*d)), (a..b).rev().find(|d| on(*d))) {
        (Some(f), Some(l)) => (f, (l - f + 1).clamp(1, 60)),
        _ => ((x + w / 2.).floor() as i64, 1),
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub parent_id: Option<String>,
    pub status: String,
    pub closed_at: Option<i64>,
    pub stage: Option<String>,
    pub stage_ord: Option<String>,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub daypart: Option<String>,
    pub deadline: Option<String>,
    pub estimate: Option<i64>,
    pub urgent: bool,
    pub important: bool,
    pub color: Option<String>,
    pub remind_at: Option<i64>,
    pub overdue_since: Option<String>,
    pub source: Option<String>,
    pub source_url: Option<String>,
    pub image: Option<String>,
    pub private: bool,
    pub category: Option<String>,
    pub icon: Option<String>,
    /// The category was guessed, not chosen.
    pub auto: bool,
    /// Height in points of a card pulled bigger than it needs to be. None is ordinary.
    pub size: Option<f64>,
    /// Its place among the subtasks it is with, once somebody has put them in order.
    pub sub_ord: Option<String>,
    pub read_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Item {
    pub fn open(&self) -> bool {
        self.status == "open"
    }
    pub fn is_task(&self) -> bool {
        self.kind == "task"
    }
    pub fn minute(&self) -> u32 {
        minute(self.due_time.as_deref(), self.daypart.as_deref())
    }
    pub fn badge(&self) -> &'static str {
        match (self.urgent, self.important) {
            (true, true) => "‼",
            (true, false) => "!",
            (false, true) => "★",
            _ => "",
        }
    }
}

/// The parts a day is drawn in. The first is the morning and whatever has no time.
pub const PARTS: [&str; 4] = ["", "afternoon", "evening", "night"];

pub fn part_of(time: Option<&str>, part: Option<&str>) -> usize {
    match minute(time, part) {
        720..1020 => 1,
        1020..1260 => 2,
        1260..1440 => 3,
        _ => 0,
    }
}

/// How close something is, most pressing first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Heat {
    Late,
    Soon,
    Today,
    Tomorrow,
    Week,
    Far,
    None,
}

/// How pressing an item is at this minute, and how to say so.
pub fn heat(i: &Item, now: NaiveDateTime) -> (Heat, String) {
    let day = |d: &Option<String>| d.as_ref().and_then(|d| d.parse::<NaiveDate>().ok());
    let (due, last) = (day(&i.due_date), day(&i.deadline));
    let today = now.date();
    if !i.open() {
        return (Heat::None, String::new());
    }
    if let Some(s) = day(&i.overdue_since).filter(|s| *s < today) {
        return (Heat::Late, format!("{}d late", (today - s).num_days()));
    }
    // Whichever comes first; a deadline has no hour.
    let by_deadline = last.is_some_and(|l| due.is_none_or(|d| l < d));
    let Some(d) = (if by_deadline { last } else { due }) else { return (Heat::None, String::new()) };
    let (time, part) = if by_deadline { (None, None) } else { (i.due_time.as_deref(), i.daypart.as_deref()) };
    let at = time.map(|t| parse::format_time(t)).or(part.map(String::from));
    let with = |s: String| match &at { Some(a) => format!("{s} {a}"), None => s };
    match (d - today).num_days() {
        n if n < 0 => (Heat::Late, format!("{}d late", -n)),
        0 => {
            let m = now.hour() as i64 * 60 + now.minute() as i64;
            let long = |m: i64| if m < 60 { format!("{m} min") } else if m % 60 < 10 || m >= 180 { format!("{} h", m / 60) } else { format!("{} h {} min", m / 60, m % 60) };
            if time.is_some() {
                return match minute(time, None) as i64 - m {
                    n if n < 0 => (Heat::Late, format!("{} late", long(-n))),
                    0 => (Heat::Soon, "now".into()),
                    n if n <= 180 => (Heat::Soon, format!("in {}", long(n))),
                    _ => (Heat::Today, with("today".into())),
                };
            }
            let hours = match part { Some("morning") => (0, 720), Some("afternoon") => (720, 1020), Some("evening") => (1020, 1260), Some("night") => (1260, 1440), _ => return (Heat::Today, if by_deadline { "due today".into() } else { "today".into() }) };
            let said = match part { Some("night") => "tonight".to_string(), p => format!("this {}", p.unwrap_or("")) };
            (if m >= hours.1 { Heat::Late } else if m >= hours.0 { Heat::Soon } else { Heat::Today }, if m >= hours.1 { format!("was {said}") } else { said })
        }
        1 => (Heat::Tomorrow, with("tomorrow".into())),
        n if n < 7 => (Heat::Week, with(d.format("%A").to_string())),
        _ => (Heat::Far, short_date(&d.to_string(), &today.to_string())),
    }
}

/// Where a card sits on the clock: a time, else its daypart, else after everything.
pub fn minute(time: Option<&str>, part: Option<&str>) -> u32 {
    if let Some((h, m)) = time.and_then(|t| t.split_once(':')) {
        return h.parse::<u32>().unwrap_or(24) * 60 + m.parse::<u32>().unwrap_or(0);
    }
    match part {
        Some("morning") => 540,
        Some("afternoon") => 840,
        Some("evening") => 1080,
        Some("night") => 1260,
        _ => 1440,
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Placement {
    pub id: String,
    pub item_id: String,
    pub ctype: String,
    pub cid: String,
    pub ord: String,
    pub span: i64,
    pub free: bool,
    /// For a floating card: left edge and width in days (so zooming or another screen never
    /// moves it), top and height in points.
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct List {
    pub id: String,
    pub category_id: Option<String>,
    pub name: String,
    pub emoji: Option<String>,
    pub ord: String,
    pub color: Option<String>,
    pub tag_scope: bool,
    pub private: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Named {
    pub id: String,
    pub name: String,
    pub emoji: Option<String>,
    pub ord: String,
}

/// Everything the UI draws, loaded in one go. A few thousand rows load in milliseconds,
/// so the app re-reads after each change instead of patching a second copy of the truth.
#[derive(Debug, Clone, Default)]
pub struct Board {
    /// Where each item is in `places`, so a card does not read through all of them.
    held: HashMap<String, Vec<usize>>,
    pub items: HashMap<String, Item>,
    pub places: Vec<Placement>,
    pub lists: Vec<List>,
    pub categories: Vec<Named>,
    pub trays: Vec<Named>,
    pub children: HashMap<String, Vec<String>>,
    /// Finished focus time per item in ms, and the entry running now.
    pub focus: HashMap<String, i64>,
    pub running: Option<(String, i64)>,
}

fn flag(r: &Row, c: &str) -> rusqlite::Result<bool> {
    Ok(r.get::<_, Option<i64>>(c)?.unwrap_or(0) != 0)
}
fn text(r: &Row, c: &str) -> rusqlite::Result<String> {
    Ok(r.get::<_, Option<String>>(c)?.unwrap_or_default())
}
fn num(r: &Row, c: &str) -> rusqlite::Result<f64> {
    Ok(match r.get_ref(c)? {
        rusqlite::types::ValueRef::Integer(i) => i as f64,
        rusqlite::types::ValueRef::Real(f) => f,
        _ => 0.0,
    })
}

fn item_row(r: &Row) -> rusqlite::Result<Item> {
    Ok(Item {
        id: r.get("id")?,
        kind: r.get::<_, Option<String>>("kind")?.unwrap_or_else(|| "task".into()),
        title: text(r, "title")?,
        body: text(r, "body")?,
        parent_id: r.get("parent_id")?,
        status: r.get::<_, Option<String>>("status")?.unwrap_or_else(|| "open".into()),
        closed_at: r.get("closed_at")?,
        stage: r.get("stage")?,
        stage_ord: r.get("stage_ord")?,
        due_date: r.get("due_date")?,
        due_time: r.get("due_time")?,
        daypart: r.get("daypart")?,
        deadline: r.get("deadline")?,
        estimate: r.get("estimate")?,
        urgent: flag(r, "urgent")?,
        important: flag(r, "important")?,
        color: r.get("color")?,
        remind_at: r.get("remind_at")?,
        overdue_since: r.get("overdue_since")?,
        source: r.get("source")?,
        source_url: r.get("source_url")?,
        image: r.get("image")?,
        private: flag(r, "private")?,
        category: r.get("category")?,
        icon: r.get("icon")?,
        auto: flag(r, "auto")?,
        size: r.get("size")?,
        sub_ord: r.get("sub_ord")?,
        read_at: r.get("read_at")?,
        created_at: r.get::<_, Option<i64>>("created_at")?.unwrap_or(0),
        updated_at: r.get::<_, Option<i64>>("updated_at")?.unwrap_or(0),
    })
}

fn place_row(r: &Row) -> rusqlite::Result<Placement> {
    Ok(Placement {
        id: r.get("id")?,
        item_id: text(r, "item_id")?,
        ctype: text(r, "ctype")?,
        cid: text(r, "cid")?,
        ord: text(r, "ord")?,
        span: r.get::<_, Option<i64>>("span")?.unwrap_or(1).max(1),
        free: flag(r, "free")?,
        // Before days, these were points on a 220-point day.
        x: r.get::<_, Option<f64>>("fx")?.unwrap_or(num(r, "x")? / 220.),
        y: num(r, "y")?,
        w: r.get::<_, Option<f64>>("fw")?.unwrap_or(num(r, "w")? / 220.),
        h: num(r, "h")?,
    })
}

impl Board {
    pub fn load(s: &Store) -> Result<Self> {
        let c = &s.conn;
        let mut b = Board::default();
        for i in c.prepare_cached("SELECT * FROM item WHERE deleted_at IS NULL")?.query_map([], item_row)? {
            let i = i?;
            if let Some(p) = &i.parent_id {
                b.children.entry(p.clone()).or_default().push(i.id.clone());
            }
            b.items.insert(i.id.clone(), i);
        }
        let items = &b.items;
        for kids in b.children.values_mut() {
            // A new one has no place yet and goes last.
            let key = |i: &String| { let t = &items[i]; (t.sub_ord.clone().unwrap_or("~".into()), t.created_at, i.clone()) };
            kids.sort_by_cached_key(key);
        }
        b.places = c
            .prepare_cached("SELECT * FROM placement WHERE deleted_at IS NULL ORDER BY ord, CASE WHEN ctype IN ('space','split') THEN created_at END, id")?
            .query_map([], place_row)?
            .collect::<Result<_, _>>()?;
        b.places.retain(|p| items.contains_key(&p.item_id));
        b.index();
        b.lists = c
            .prepare_cached("SELECT * FROM list WHERE deleted_at IS NULL ORDER BY ord, id")?
            .query_map([], |r| {
                Ok(List {
                    id: r.get("id")?,
                    category_id: r.get("category_id")?,
                    name: text(r, "name")?,
                    emoji: r.get("emoji")?,
                    ord: text(r, "ord")?,
                    color: r.get("color")?,
                    tag_scope: text(r, "color_scope")? == "tag",
                    private: flag(r, "private")?,
                })
            })?
            .collect::<Result<_, _>>()?;
        for (t, out) in [("category", &mut b.categories), ("tray", &mut b.trays)] {
            let emoji = if t == "tray" { "emoji" } else { "NULL AS emoji" };
            *out = c
                .prepare_cached(&format!("SELECT id,name,{emoji},ord FROM {t} WHERE deleted_at IS NULL ORDER BY ord, id"))?
                .query_map([], |r| Ok(Named { id: r.get(0)?, name: text(r, "name")?, emoji: r.get(2)?, ord: text(r, "ord")? }))?
                .collect::<Result<_, _>>()?;
        }
        for row in c
            .prepare_cached("SELECT item_id,sum(ended_at-started_at) FROM time_entry WHERE deleted_at IS NULL AND ended_at IS NOT NULL AND who IS NOT 'agent' GROUP BY item_id")?
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        {
            let (id, ms) = row?;
            b.focus.insert(id, ms);
        }
        b.running = running(s)?.map(|(_, item, at)| (item, at));
        Ok(b)
    }

    fn index(&mut self) {
        self.held.clear();
        for (n, p) in self.places.iter().enumerate() {
            self.held.entry(p.item_id.clone()).or_default().push(n);
        }
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.get(id)
    }

    /// Cards of one container in display order: hand order, then done, then won't-do.
    pub fn cards(&self, ctype: &str, cid: &str) -> Vec<&Placement> {
        let mut v: Vec<&Placement> =
            self.places.iter().filter(|p| p.ctype == ctype && p.cid == cid && !p.free).collect();
        v.sort_by_key(|p| match self.items[&p.item_id].status.as_str() {
            "open" => 0,
            "done" => 1,
            _ => 2,
        });
        v
    }

    pub fn free_cards(&self, day: &str) -> Vec<&Placement> {
        self.places.iter().filter(|p| p.ctype == DAY && p.cid == day && p.free).collect()
    }

    pub fn tags(&self, item: &str) -> Vec<&List> {
        let Some(at) = self.held.get(item) else { return vec![] };
        self.lists.iter().filter(|l| at.iter().any(|n| self.places[*n].ctype == LIST && self.places[*n].cid == l.id)).collect()
    }

    pub fn is_private(&self, item: &Item) -> bool {
        item.private
            || self.tags(&item.id).iter().any(|l| l.private)
            || item.parent_id.as_ref().and_then(|p| self.items.get(p)).is_some_and(|p| self.is_private(p))
    }

    pub fn hide_private(&mut self) {
        let gone: Vec<String> = self.items.values().filter(|i| self.is_private(i)).map(|i| i.id.clone()).collect();
        for id in gone {
            self.items.remove(&id);
        }
        let items = &self.items;
        self.places.retain(|p| items.contains_key(&p.item_id));
        self.children.retain(|k, _| items.contains_key(k));
        self.children.values_mut().for_each(|v| v.retain(|c| items.contains_key(c)));
        self.lists.retain(|l| !l.private);
        if self.running.as_ref().is_some_and(|r| !items.contains_key(&r.0)) {
            self.running = None;
        }
        self.index();
    }

    /// The card's own colour, else the first list that colours whole cards.
    pub fn color(&self, item: &Item) -> Option<String> {
        item.color.clone().or_else(|| self.tags(&item.id).iter().find(|l| !l.tag_scope && l.color.is_some())?.color.clone())
    }

    pub fn cat(&self, i: &Item) -> Option<&'static (&'static str, &'static str, &'static str, &'static str, &'static str)> {
        i.category.as_ref().and_then(|c| CATS.iter().find(|x| x.0 == c)).or_else(|| (i.kind == "idea").then(|| &CATS[10]))
    }

    /// Open tasks nobody has touched for two weeks that are not waiting for a future day,
    /// oldest first.
    pub fn quiet(&self, today: &str) -> Vec<&Item> {
        let old = now_ms() - 14 * 86_400_000;
        let mut v: Vec<&Item> = self
            .items
            .values()
            .filter(|i| i.is_task() && i.open() && i.parent_id.is_none() && i.updated_at.max(i.created_at) < old)
            .filter(|i| i.due_date.as_deref().is_none_or(|d| d <= today) && self.running.as_ref().is_none_or(|r| r.0 != i.id))
            .collect();
        v.sort_by_key(|i| (i.created_at, i.id.clone()));
        v
    }

    pub fn placed(&self, item: &str, ctype: &str) -> Option<&Placement> {
        self.held.get(item)?.iter().map(|n| &self.places[*n]).find(|p| p.ctype == ctype)
    }

    pub fn focus_ms(&self, item: &str) -> i64 {
        let live = self.running.as_ref().filter(|r| r.0 == item).map_or(0, |r| now_ms() - r.1);
        self.focus.get(item).copied().unwrap_or(0) + live.max(0)
    }

    /// Board column for an item. Nobody has to file anything: "next" fills itself with what
    /// is due, late or flagged, and a hand-placed stage always wins.
    pub fn stage(&self, i: &Item, today: &str) -> &'static str {
        if !i.open() {
            return "done";
        }
        match i.stage.as_deref() {
            Some("doing") => "doing",
            Some("waiting") => "waiting",
            Some("next") => "next",
            Some("later") => "later",
            _ if i.due_date.as_deref().is_some_and(|d| d <= today) || i.urgent || i.important => "next",
            _ => "later",
        }
    }

    pub fn column(&self, stage: &str, today: &str) -> Vec<&Item> {
        let week = now_ms() - 7 * 86_400_000;
        let mut v: Vec<&Item> = self
            .items
            .values()
            .filter(|i| i.is_task() && i.parent_id.is_none() && self.stage(i, today) == stage)
            .filter(|i| stage != "done" || i.closed_at.is_some_and(|t| t > week))
            .collect();
        if stage == "done" {
            v.sort_by_cached_key(|i| (std::cmp::Reverse(i.closed_at), i.id.clone()));
        } else {
            v.sort_by_cached_key(|i| {
                // Hand-ordered first, then late/dated, then flagged, newest last.
                (i.stage_ord.is_none(), i.stage_ord.clone(), i.due_date.clone().unwrap_or("9".into()), i.minute(), !i.urgent, !i.important, i.created_at, i.id.clone())
            });
        }
        v
    }

    /// Eisenhower quadrant: 0 do, 1 plan, 2 quick, 3 drop.
    pub fn quadrant(&self, q: usize) -> Vec<&Item> {
        let (u, i) = [(true, true), (false, true), (true, false), (false, false)][q];
        let mut v: Vec<&Item> = self
            .items
            .values()
            .filter(|x| x.is_task() && x.open() && x.parent_id.is_none() && x.urgent == u && x.important == i)
            .collect();
        v.sort_by_cached_key(|x| (x.due_date.clone().unwrap_or("9".into()), x.minute(), x.created_at, x.id.clone()));
        v
    }

    /// The one thing to look at: what is running, else today's first open card, else late, else flagged.
    pub fn now(&self, today: &str) -> Option<&Item> {
        if let Some((id, _)) = &self.running {
            return self.items.get(id);
        }
        let open = |p: &&Placement| self.items[&p.item_id].open() && self.items[&p.item_id].is_task();
        self.column("doing", today)
            .first()
            .copied()
            .or_else(|| self.cards(DAY, today).into_iter().find(open).map(|p| &self.items[&p.item_id]))
            .or_else(|| self.cards(IMPORTANT, "").into_iter().find(open).map(|p| &self.items[&p.item_id]))
    }
}

fn running(s: &Store) -> Result<Option<(String, String, i64)>> {
    use rusqlite::OptionalExtension;
    Ok(s.conn
        .prepare_cached("SELECT id,item_id,started_at FROM time_entry WHERE ended_at IS NULL AND deleted_at IS NULL AND who IS NOT 'agent' ORDER BY started_at DESC LIMIT 1")?
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?)
}

pub fn today() -> String {
    Local::now().date_naive().to_string()
}

pub fn now_local() -> NaiveDateTime {
    Local::now().naive_local()
}

pub fn place_id(item: &str, ctype: &str, cid: &str) -> String {
    format!("{item}|{ctype}|{cid}")
}

/// "late · 3d" for a card carried over from an earlier day.
pub fn late_days(since: &str, today: &str) -> i64 {
    match (since.parse::<NaiveDate>(), today.parse::<NaiveDate>()) {
        (Ok(a), Ok(b)) => (b - a).num_days(),
        _ => 0,
    }
}

impl Store {
    /// The clock where the person is: the app records the Mac's zone, so a hub sitting in
    /// another city still knows which day "tomorrow" is.
    pub fn now_there(&self) -> NaiveDateTime {
        let tz = self.get("pref", "tz", "value").ok().and_then(|v| v.as_str()?.parse::<chrono_tz::Tz>().ok());
        tz.map_or_else(now_local, |z| chrono::Utc::now().with_timezone(&z).naive_local())
    }

    fn str(&self, t: &str, id: &str, c: &str) -> Result<Option<String>> {
        Ok(self.get(t, id, c)?.as_str().map(String::from))
    }

    fn touch(&mut self, id: &str, cols: &[(&str, Value)]) -> Result<()> {
        if !self.exists("item", id)? {
            bail!("no item {id}");
        }
        let mut cols = cols.to_vec();
        cols.push(("updated_at", json!(now_ms())));
        self.write("item", id, &cols)
    }

    /// Edit plain fields. Fields with side effects have their own methods below.
    pub fn edit(&mut self, id: &str, label: &str, cols: &[(&str, Value)]) -> Result<()> {
        self.batch(label, |s| s.touch(id, cols))
    }

    pub fn ensure_defaults(&mut self) -> Result<()> {
        self.batch("", |s| {
            if !s.exists("tray", INBOX)? {
                s.write("tray", INBOX, &[("name", json!("Inbox")), ("emoji", json!("📥")), ("ord", json!("a0")), ("built_in", json!(1))])?;
                s.write("tray", "later", &[("name", json!("Saved for later")), ("emoji", json!("🔖")), ("ord", json!("a1")), ("built_in", json!(1))])?;
            }
            Ok(())
        })
    }

    fn live(&self, ctype: &str, cid: &str) -> Result<Vec<Placement>> {
        Ok(self
            .conn
            .prepare_cached("SELECT * FROM placement WHERE deleted_at IS NULL AND ctype=?1 AND cid=?2 ORDER BY ord, id")?
            .query_map([ctype, cid], place_row)?
            .collect::<Result<_, _>>()?)
    }

    fn of_item(&self, item: &str) -> Result<Vec<Placement>> {
        Ok(self
            .conn
            .prepare_cached("SELECT * FROM placement WHERE deleted_at IS NULL AND item_id=?1")?
            .query_map([item], place_row)?
            .collect::<Result<_, _>>()?)
    }

    fn lift(&mut self, p: &str) -> Result<()> {
        self.write("placement", p, &[("deleted_at", json!(now_ms()))])
    }

    /// Put `item` in a container, before another card (or last). One appearance per
    /// container; a day is exclusive and owns `due_date`; Important owns `important`.
    pub fn place(&mut self, item: &str, ctype: &str, cid: &str, before: Option<&str>) -> Result<()> {
        self.batch("move", |s| {
            let peers: Vec<_> = s.live(ctype, cid)?.into_iter().filter(|p| p.item_id != item).collect();
            let at = before.and_then(|b| peers.iter().position(|p| p.item_id == b)).unwrap_or(peers.len());
            let ord = frac::between(
                at.checked_sub(1).map(|i| peers[i].ord.as_str()),
                peers.get(at).map(|p| p.ord.as_str()),
            );
            let id = place_id(item, ctype, cid);
            let mut keep = vec![("item_id", json!(item)), ("ctype", json!(ctype)), ("cid", json!(cid)), ("ord", json!(ord)), ("created_at", json!(now_ms())), ("deleted_at", Value::Null)];
            if ctype == DAY {
                for p in s.of_item(item)?.into_iter().filter(|p| p.ctype == DAY && p.cid != cid) {
                    // A stretched or free card keeps its shape when it changes day.
                    keep.extend([("span", json!(p.span)), ("free", json!(p.free)), ("fx", json!(p.x)), ("y", json!(p.y)), ("fw", json!(p.w)), ("h", json!(p.h))]);
                    s.lift(&p.id)?;
                }
                let since = s.str("item", item, "overdue_since")?;
                let mut cols = vec![("due_date", json!(cid))];
                if since.is_some() && cid >= today().as_str() {
                    cols.push(("overdue_since", Value::Null));
                }
                s.touch(item, &cols)?;
            }
            if ctype == IMPORTANT {
                s.touch(item, &[("important", json!(1))])?;
            }
            s.write("placement", &id, &keep)
        })
    }

    pub fn unplace(&mut self, item: &str, ctype: &str, cid: &str) -> Result<()> {
        self.batch("remove", |s| {
            s.lift(&place_id(item, ctype, cid))?;
            match ctype {
                DAY => s.touch(item, &[("due_date", Value::Null), ("due_time", Value::Null), ("daypart", Value::Null), ("overdue_since", Value::Null)])?,
                IMPORTANT => s.touch(item, &[("important", json!(0))])?,
                _ => {}
            }
            s.never_homeless(item)
        })
    }

    /// An open top-level item with no placement would be invisible, so it lands in the inbox.
    fn never_homeless(&mut self, item: &str) -> Result<()> {
        if self.of_item(item)?.is_empty() && self.str("item", item, "parent_id")?.is_none() {
            self.place(item, TRAY, INBOX, None)?;
        }
        Ok(())
    }

    /// A drag, with v1's rules: copy across kinds, move within one kind, and leaving a tray
    /// (or going from a day to a tray) always moves.
    pub fn drop_on(&mut self, item: &str, from: Option<(&str, &str)>, to: (&str, &str), before: Option<&str>) -> Result<()> {
        self.batch("move", |s| {
            s.place(item, to.0, to.1, before)?;
            if let Some((ft, fc)) = from
                && (ft, fc) != to
                && (ft == to.0 || ft == TRAY || (ft == DAY && to.0 == TRAY))
                && ft != IMPORTANT
            {
                s.lift(&place_id(item, ft, fc))?;
                if ft == DAY && to.0 != DAY {
                    s.touch(item, &[("due_date", Value::Null), ("due_time", Value::Null), ("daypart", Value::Null), ("overdue_since", Value::Null)])?;
                }
            }
            if to.0 == DAY {
                // Scheduling something is triaging it.
                for p in s.of_item(item)?.into_iter().filter(|p| p.ctype == TRAY) {
                    s.lift(&p.id)?;
                }
            }
            Ok(())
        })
    }

    /// Set or clear the scheduled day. Seats by the clock once; after that the hand decides.
    pub fn schedule(&mut self, item: &str, date: Option<&str>, time: Option<&str>, part: Option<&str>) -> Result<()> {
        self.batch("schedule", |s| {
            let Some(date) = date else {
                for p in s.of_item(item)?.into_iter().filter(|p| p.ctype == DAY) {
                    s.unplace(item, DAY, &p.cid)?;
                }
                return Ok(());
            };
            if date.parse::<NaiveDate>().is_err() {
                bail!("not a date: {date}");
            }
            s.touch(item, &[("due_time", json!(time)), ("daypart", json!(part))])?;
            let me = minute(time, part);
            let mut before = None;
            if me < 1440 {
                for p in s.live(DAY, date)?.into_iter().filter(|p| p.item_id != item) {
                    let (t, d) = (s.str("item", &p.item_id, "due_time")?, s.str("item", &p.item_id, "daypart")?);
                    if minute(t.as_deref(), d.as_deref()) > me {
                        before = Some(p.item_id);
                        break;
                    }
                }
            }
            s.drop_on(item, None, (DAY, date), before.as_deref())
        })
    }

    pub fn set_span(&mut self, item: &str, day: &str, span: i64) -> Result<()> {
        self.batch("stretch", |s| s.write("placement", &place_id(item, DAY, day), &[("span", json!(span.clamp(1, 60)))]))
    }

    /// Lift a day card off the grid (or back on). `x` and `w` are in days from `day`.
    pub fn set_free(&mut self, item: &str, day: &str, rect: Option<(f64, f64, f64, f64)>) -> Result<()> {
        self.batch("move", |s| {
            let id = place_id(item, DAY, day);
            match rect {
                Some((x, y, w, h)) => s.write("placement", &id, &[("free", json!(1)), ("fx", json!(x)), ("y", json!(y)), ("fw", json!(w)), ("h", json!(h))]),
                None => s.write("placement", &id, &[("free", json!(0))]),
            }
        })
    }

    /// Put a card anywhere on the timeline: `x` and `w` in days from `origin`. The days under
    /// it become its dates, so where you drop it is when it is.
    pub fn float(&mut self, item: &str, from: Option<(&str, &str)>, origin: &str, rect: (f64, f64, f64, f64)) -> Result<String> {
        let (x, y, w, h) = rect;
        let (first, span) = cover(x, w);
        let day = (origin.parse::<NaiveDate>()? + chrono::Duration::days(first)).to_string();
        self.batch("move", |s| {
            s.drop_on(item, from, (DAY, &day), None)?;
            s.set_free(item, &day, Some((x - first as f64, y.max(0.), w.max(0.1), h.max(24.))))?;
            s.set_span(item, &day, span)?;
            Ok(day.clone())
        })
    }

    /// Move something to another part of its day. A time that is already in that part stays.
    pub fn set_part(&mut self, item: &str, part: usize) -> Result<()> {
        let (t, p) = (self.str("item", item, "due_time")?, self.str("item", item, "daypart")?);
        if part_of(t.as_deref(), p.as_deref()) == part {
            return Ok(());
        }
        let name = PARTS.get(part).filter(|p| !p.is_empty());
        self.batch("move", |s| s.touch(item, &[("due_time", Value::Null), ("daypart", json!(name))]))
    }

    // ---- the Space ------------------------------------------------------------------------

    /// Lay a card on the Space, or move and resize it there: (x, y, width, how big).
    /// Putting something there is dealing with it, so it leaves the inbox.
    pub fn space_put(&mut self, item: &str, split: bool, at: (f64, f64, f64, f64)) -> Result<()> {
        if !self.exists("item", item)? {
            bail!("no item {item}");
        }
        let t = if split { SPLIT } else { SPACE };
        self.batch("move", |s| {
            // On the page by itself, so not inside another card any more.
            if s.str("item", item, "parent_id")?.is_some() {
                s.touch(item, &[("parent_id", Value::Null), ("sub_ord", Value::Null)])?;
            }
            s.write("placement", &place_id(item, t, ""), &[
                ("item_id", json!(item)), ("ctype", json!(t)), ("cid", json!("")), ("ord", json!("")), ("free", json!(1)), ("created_at", json!(now_ms())), ("deleted_at", Value::Null),
                ("fx", json!(at.0)), ("y", json!(at.1)), ("fw", json!(at.2.clamp(40., 4000.))), ("h", json!(at.3.clamp(0.3, 12.))),
            ])?;
            for p in s.of_item(item)?.into_iter().filter(|p| p.ctype == TRAY) {
                s.lift(&p.id)?;
            }
            Ok(())
        })
    }

    /// Take a card off the Space. If it is nowhere else it goes back to the inbox.
    pub fn space_out(&mut self, item: &str) -> Result<()> {
        self.batch("take off the Space", |s| {
            for p in s.of_item(item)?.into_iter().filter(|p| p.ctype == SPACE || p.ctype == SPLIT) {
                s.lift(&p.id)?;
            }
            if s.str("item", item, "status")?.as_deref() == Some("open") { s.never_homeless(item) } else { Ok(()) }
        })
    }

    /// Take everything finished off the Space.
    pub fn space_clear(&mut self) -> Result<usize> {
        let b = Board::load(self)?;
        let ids: Vec<String> = b.places.iter().filter(|p| p.ctype == SPACE && !b.items[&p.item_id].open()).map(|p| p.item_id.clone()).collect();
        self.batch("clear finished", |s| ids.iter().try_for_each(|i| s.space_out(i)))?;
        Ok(ids.len())
    }

    // ---- what a thing is about ----------------------------------------------------------

    /// A category picked by hand. The model never touches it again.
    pub fn set_category(&mut self, item: &str, cat: Option<&str>) -> Result<()> {
        if cat.is_some_and(|c| !CATS.iter().any(|x| x.0 == c)) {
            bail!("unknown category");
        }
        self.batch("category", |s| s.touch(item, &[("category", json!(cat.unwrap_or("none"))), ("icon", Value::Null), ("auto", json!(0))]))
    }

    /// A guess from the on-device model. Only fills a gap, and is not an undo step or an edit.
    pub fn guess(&mut self, item: &str, cat: &str, icon: Option<&str>) -> Result<bool> {
        if cat != "none" && !CATS.iter().any(|x| x.0 == cat) || !self.get("item", item, "category")?.is_null() {
            return Ok(false);
        }
        self.batch("", |s| s.write("item", item, &[("category", json!(cat)), ("icon", json!(icon)), ("auto", json!(1))]))?;
        Ok(true)
    }

    /// "Still want this": resets the clock that makes a task count as gone quiet.
    pub fn keep(&mut self, item: &str) -> Result<()> {
        self.batch("keep", |s| s.touch(item, &[]))
    }

    pub fn set_flags(&mut self, item: &str, urgent: bool, important: bool) -> Result<()> {
        self.batch("priority", |s| {
            s.touch(item, &[("urgent", json!(urgent)), ("important", json!(important))])?;
            let placed = s.of_item(item)?.iter().any(|p| p.ctype == IMPORTANT);
            if important && !placed {
                s.place(item, IMPORTANT, "", None)?;
            } else if !important && placed {
                s.lift(&place_id(item, IMPORTANT, ""))?;
                s.never_homeless(item)?;
            }
            Ok(())
        })
    }

    // ---- lists are tags ---------------------------------------------------------------

    pub fn list_named(&mut self, name: &str) -> Result<String> {
        let norm = |s: &str| s.to_lowercase().replace([' ', '_'], "-");
        let want = norm(name.trim_start_matches(['#', '@']).trim());
        if want.is_empty() {
            bail!("empty list name");
        }
        let mut st = self.conn.prepare_cached("SELECT id,name,ord FROM list WHERE deleted_at IS NULL ORDER BY ord")?;
        let all: Vec<(String, String, String)> =
            st.query_map([], |r| Ok((r.get(0)?, text(r, "name")?, text(r, "ord")?)))?.collect::<Result<_, _>>()?;
        drop(st);
        if let Some((id, ..)) = all.iter().find(|(_, n, _)| norm(n) == want) {
            return Ok(id.clone());
        }
        // Same name on two offline machines gives the same id, so they merge.
        let id = format!("l-{want}");
        // It was renamed since: the old word still means that list, and must not undo the rename.
        if all.iter().any(|l| l.0 == id) {
            return Ok(id);
        }
        let ord = frac::between(all.last().map(|l| l.2.as_str()), None);
        self.write("list", &id, &[("name", json!(name.trim_start_matches(['#', '@']).trim())), ("ord", json!(ord)), ("created_at", json!(now_ms())), ("deleted_at", Value::Null)])?;
        Ok(id)
    }

    pub fn tag(&mut self, item: &str, name: &str) -> Result<()> {
        self.batch(&format!("tag #{name}"), |s| {
            let l = s.list_named(name)?;
            s.place(item, LIST, &l, None)
        })
    }

    /// Lists and trays are looked after the same way; `t` is LIST or TRAY.
    fn named(&self, t: &str) -> Result<Vec<(String, String, String)>> {
        if t != LIST && t != TRAY {
            bail!("not a list");
        }
        let mut st = self.conn.prepare(&format!("SELECT id,name,ord FROM {t} WHERE deleted_at IS NULL ORDER BY ord,id"))?;
        Ok(st.query_map([], |r| Ok((r.get(0)?, text(r, "name")?, text(r, "ord")?)))?.collect::<Result<_, _>>()?)
    }

    fn free_name(&self, t: &str, id: &str, name: &str) -> Result<String> {
        let name = name.trim_start_matches(['#', '@']).trim();
        if name.is_empty() {
            bail!("A list needs a name");
        }
        if self.named(t)?.iter().any(|l| l.0 != id && l.1.eq_ignore_ascii_case(name)) {
            bail!("There is already a list called {name}");
        }
        Ok(name.into())
    }

    /// A new empty list at the end.
    pub fn list_new(&mut self, name: &str) -> Result<String> {
        let name = self.free_name(LIST, "", name)?;
        let last = self.named(LIST)?.pop().map(|l| l.2);
        let id = new_id();
        self.batch(&format!("new list {name}"), |s| s.write(LIST, &id, &[("name", json!(name)), ("ord", json!(frac::between(last.as_deref(), None))), ("created_at", json!(now_ms())), ("deleted_at", Value::Null)]))?;
        Ok(id)
    }

    pub fn list_rename(&mut self, t: &str, id: &str, name: &str) -> Result<()> {
        let name = self.free_name(t, id, name)?;
        self.batch(&format!("rename list to {name}"), |s| s.write(t, id, &[("name", json!(name))]))
    }

    pub fn list_colour(&mut self, id: &str, colour: Option<&str>) -> Result<()> {
        self.batch("list colour", |s| s.write(LIST, id, &[("color", colour.map_or(Value::Null, |c| json!(c)))]))
    }

    /// Move a list to the place of another: past it when going on, before it when going back.
    pub fn list_move(&mut self, t: &str, id: &str, to: &str) -> Result<()> {
        let mut all = self.named(t)?;
        let at = |x: &str| all.iter().position(|l| l.0 == x);
        let (Some(from), Some(dest)) = (at(id), at(to)) else { bail!("That list is gone") };
        if from == dest {
            return Ok(());
        }
        let one = all.remove(from);
        all.insert(dest, one);
        self.batch("move list", |s| {
            let edge = |i: Option<usize>| i.and_then(|i| all.get(i)).map(|l| l.2.as_str());
            let (a, b) = (edge(dest.checked_sub(1)), edge(Some(dest + 1)));
            // Two made at once on two Macs can share a place, and nothing fits between equals.
            if a.is_some() && a == b {
                let mut last: Option<String> = None;
                for l in &all {
                    let o = frac::between(last.as_deref(), None);
                    s.write(t, &l.0, &[("ord", json!(o))])?;
                    last = Some(o);
                }
                return Ok(());
            }
            s.write(t, id, &[("ord", json!(frac::between(a, b)))])
        })
    }

    /// Delete a list but never what is in it: a task that was nowhere else goes to the inbox.
    /// Says how many did. One undo brings it all back.
    pub fn list_delete(&mut self, t: &str, id: &str) -> Result<usize> {
        if t == TRAY && id == INBOX {
            bail!("The inbox stays: it is where everything lands");
        }
        let name = self.named(t)?.into_iter().find(|l| l.0 == id).map(|l| l.1).unwrap_or_default();
        self.batch(&format!("delete list {name}"), |s| {
            let mut n = 0;
            for p in s.live(t, id)? {
                s.lift(&p.id)?;
                n += s.of_item(&p.item_id)?.is_empty() as usize;
                s.never_homeless(&p.item_id)?;
            }
            s.write(t, id, &[("deleted_at", json!(now_ms()))])?;
            Ok(n)
        })
    }

    // ---- creating ---------------------------------------------------------------------

    pub fn add(&mut self, kind: &str, p: &Parsed, source: &str) -> Result<String> {
        self.batch("add", |s| s.add_as(&new_id(), kind, p, source, None))
    }

    fn add_as(&mut self, id: &str, kind: &str, p: &Parsed, source: &str, capture: Option<&str>) -> Result<String> {
        let now = now_ms();
        self.write("item", id, &[
            ("kind", json!(kind)), ("title", json!(p.title)), ("status", json!("open")), ("urgent", json!(p.urgent)),
            ("source", json!(source)), ("capture_id", json!(capture)), ("created_at", json!(now)), ("updated_at", json!(now)),
        ])?;
        if p.important {
            self.place(id, IMPORTANT, "", None)?;
        }
        for t in &p.tags {
            self.tag(id, t)?;
        }
        match p.date {
            Some(d) => self.schedule(id, Some(&d.to_string()), p.time.as_deref(), p.daypart.as_deref())?,
            None => self.place(id, TRAY, INBOX, None)?,
        }
        Ok(id.into())
    }

    /// Everything said to the watch, Hermes, Raymarch or the CLI comes through here.
    /// `cap` makes retries harmless; the raw words are stored before anything is guessed.
    pub fn capture(&mut self, cap: &str, text: &str, source: &str, now: NaiveDateTime) -> Result<Vec<String>> {
        let pieces = split::split(text, now);
        self.capture_as(cap, text, source, &pieces)
    }

    pub fn capture_as(&mut self, cap: &str, text: &str, source: &str, pieces: &[split::Piece]) -> Result<Vec<String>> {
        self.batch("capture", |s| {
            if s.exists("capture", cap)? {
                return Ok(s
                    .conn
                    .prepare("SELECT id FROM item WHERE capture_id=?1 ORDER BY id")?
                    .query_map([cap], |r| r.get(0))?
                    .collect::<Result<_, _>>()?);
            }
            s.write("capture", cap, &[("text", json!(text)), ("source", json!(source)), ("at", json!(now_ms()))])?;
            let mut ids = vec![];
            for (n, p) in pieces.iter().enumerate() {
                let id = format!("{cap}-{n:02}");
                s.add_as(&id, p.kind, &p.parsed, source, Some(cap))?;
                if p.kind == "link"
                    && let Some(u) = p.parsed.title.split_whitespace().find(|w| w.starts_with("http"))
                {
                    s.touch(&id, &[("source_url", json!(u))])?;
                }
                ids.push(id);
            }
            Ok(ids)
        })
    }

    /// Swap a capture's pieces for a better split. Refuses once any piece has been edited, moved,
    /// finished or removed, so a slow model can never undo something done by hand.
    pub fn resplit(&mut self, cap: &str, pieces: &[split::Piece]) -> Result<Option<Vec<String>>> {
        let old: Vec<(String, bool)> = self
            .conn
            .prepare(
                "SELECT i.id, i.deleted_at IS NULL AND i.status='open' AND i.updated_at - i.created_at < 1000
                   AND NOT EXISTS(SELECT 1 FROM item c WHERE c.parent_id=i.id)
                   AND NOT EXISTS(SELECT 1 FROM time_entry t WHERE t.item_id=i.id)
                   AND NOT EXISTS(SELECT 1 FROM placement p WHERE p.item_id=i.id AND p.created_at - i.created_at > 1000)
                 FROM item i WHERE i.capture_id=?1 ORDER BY i.id",
            )?
            .query_map([cap], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        if old.is_empty() || pieces.is_empty() || old.iter().any(|(id, ok)| !ok || id.starts_with(&format!("{cap}-m"))) {
            return Ok(None);
        }
        let source = self.str("item", &old[0].0, "source")?.unwrap_or_default();
        self.batch("split again", |s| {
            for (id, _) in &old {
                s.delete(id)?;
            }
            let mut ids = vec![];
            for (n, p) in pieces.iter().enumerate() {
                let id = format!("{cap}-m{n:02}");
                s.add_as(&id, p.kind, &p.parsed, &source, Some(cap))?;
                ids.push(id);
            }
            Ok(Some(ids))
        })
    }

    pub fn add_child(&mut self, parent: &str, title: &str) -> Result<String> {
        self.batch("add subtask", |s| {
            if s.str("item", parent, "parent_id")?.is_some() {
                bail!("subtasks stay one level deep");
            }
            let id = new_id();
            let now = now_ms();
            s.write("item", &id, &[("kind", json!("task")), ("title", json!(title)), ("status", json!("open")), ("parent_id", json!(parent)), ("created_at", json!(now)), ("updated_at", json!(now))])?;
            Ok(id)
        })
    }

    /// A subtask from a line of text: "draft tomorrow" has a day, as it would anywhere else.
    pub fn add_sub(&mut self, parent: &str, line: &str) -> Result<String> {
        let p = parse::parse(line, now_local());
        let title = if p.title.is_empty() { line.trim() } else { p.title.as_str() };
        if title.is_empty() {
            bail!("a subtask needs a title");
        }
        self.batch("add subtask", |s| {
            let id = s.add_child(parent, title)?;
            if let Some(d) = p.date.filter(|_| !p.title.is_empty()) {
                s.schedule(&id, Some(&d.to_string()), p.time.as_deref(), p.daypart.as_deref())?;
            }
            Ok(id)
        })
    }

    /// Put something on the Space from outside the app: in the first gap, reading from the top
    /// left card. Heights are only known while drawing, so they are guessed, a little high.
    pub fn space_add(&mut self, item: &str) -> Result<()> {
        let b = Board::load(self)?;
        if b.placed(item, SPACE).is_some() {
            return Ok(());
        }
        let tall = |id: &str| 76. + b.children.get(id).map_or(0, Vec::len) as f64 * 38.;
        let taken: Vec<[f64; 4]> = b.places.iter().filter(|p| p.ctype == SPACE).map(|p| [p.x, p.y, p.w, tall(&p.item_id) * p.h]).collect();
        let (x0, y0) = taken.iter().fold((f64::MAX, f64::MAX), |m, t| (m.0.min(t[0]), m.1.min(t[1])));
        let (x0, y0) = if taken.is_empty() { (40., 40.) } else { (x0, y0) };
        let (w, h) = (230., tall(item));
        let clear = |x: f64, y: f64| taken.iter().all(|t| x + w + 12. <= t[0] || t[0] + t[2] + 12. <= x || y + h + 12. <= t[1] || t[1] + t[3] + 12. <= y);
        let at = (0..200).flat_map(|r| (0..4).map(move |c| (x0 + c as f64 * 246., y0 + r as f64 * 40.))).find(|p| clear(p.0, p.1)).unwrap_or((x0, y0));
        self.space_put(item, false, (at.0, at.1, w, 1.))
    }

    /// Snap a task into another as its subtask, at place `at` of them. It leaves the page and the
    /// inbox, since it is inside now; its day and lists it keeps. Its own subtasks come along
    /// right after it: they stay one level deep.
    pub fn nest(&mut self, item: &str, parent: &str, at: usize) -> Result<()> {
        if item == parent {
            return Ok(());
        }
        self.batch("snap together", |s| {
            if s.str("item", parent, "parent_id")?.is_some() {
                bail!("subtasks stay one level deep");
            }
            let b = Board::load(s)?;
            if !b.item(item).is_some_and(|i| i.is_task()) || b.item(parent).is_none() {
                bail!("only tasks snap together");
            }
            let kids = |p: &str| b.children.get(p).cloned().unwrap_or_default();
            let old = kids(parent);
            let gone = old.iter().take(at).filter(|k| *k == item).count();
            let mut all: Vec<String> = old.into_iter().filter(|k| k != item).collect();
            let at = (at - gone.min(at)).min(all.len());
            all.splice(at..at, std::iter::once(item.to_string()).chain(kids(item)));
            for p in s.of_item(item)?.into_iter().filter(|p| [SPACE, SPLIT, TRAY].contains(&p.ctype.as_str())) {
                s.lift(&p.id)?;
            }
            for (n, k) in all.iter().enumerate() {
                let ord = json!(format!("{n:04}"));
                if s.get("item", k, "sub_ord")? != ord || s.str("item", k, "parent_id")?.as_deref() != Some(parent) {
                    s.touch(k, &[("parent_id", json!(parent)), ("sub_ord", ord)])?;
                }
            }
            Ok(())
        })
    }

    /// Pull a subtask out: a task of its own again, in the inbox unless it is put somewhere.
    pub fn pull_out(&mut self, item: &str) -> Result<()> {
        self.batch("pull apart", |s| {
            s.touch(item, &[("parent_id", Value::Null), ("sub_ord", Value::Null)])?;
            s.never_homeless(item)
        })
    }

    // ---- lifecycle ----------------------------------------------------------------------

    pub fn set_status(&mut self, item: &str, status: &str) -> Result<()> {
        if !["open", "done", "wont_do"].contains(&status) {
            bail!("unknown status {status}");
        }
        let label = match status { "done" => "complete", "open" => "reopen", _ => "won't do" };
        self.batch(label, |s| {
            let now = now_ms();
            let closed = if status == "open" { Value::Null } else { json!(now) };
            let kids: Vec<String> = s
                .conn
                .prepare_cached("SELECT id FROM item WHERE parent_id=?1 AND deleted_at IS NULL AND status='open'")?
                .query_map([item], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            let mut all = vec![item.to_string()];
            if status != "open" {
                all.extend(kids);
            }
            for id in all {
                s.touch(&id, &[("status", json!(status)), ("closed_at", closed.clone())])?;
                if status != "open" && running(s)?.is_some_and(|r| r.1 == id) {
                    s.stop_timer()?;
                }
            }
            if status != "open" && s.str("item", item, "stage")?.as_deref() == Some("doing") {
                s.log_stage(item, "done")?;
                s.touch(item, &[("stage", Value::Null), ("stage_ord", Value::Null)])?;
            }
            Ok(())
        })
    }

    pub fn delete(&mut self, item: &str) -> Result<()> {
        self.batch("delete", |s| {
            if running(s)?.is_some_and(|r| r.1 == item) {
                s.stop_timer()?;
            }
            s.touch(item, &[("deleted_at", json!(now_ms()))])
        })
    }

    fn log_stage(&mut self, item: &str, stage: &str) -> Result<()> {
        self.write("stage_log", &new_id(), &[("item_id", json!(item)), ("stage", json!(stage)), ("at", json!(now_ms()))])
    }

    /// Move across the kanban. Entering Doing starts the focus timer; leaving it stops it.
    /// The stage log keeps elapsed time, which is a different number from focused time.
    pub fn set_stage(&mut self, item: &str, stage: &str, before: Option<&str>) -> Result<()> {
        self.batch("move", |s| {
            let was = s.str("item", item, "stage")?;
            if stage == "done" {
                return s.set_status(item, "done");
            }
            if !["later", "next", "doing", "waiting"].contains(&stage) {
                bail!("unknown stage {stage}");
            }
            if s.str("item", item, "status")?.as_deref() != Some("open") {
                s.set_status(item, "open")?;
            }
            let mut st = s.conn.prepare_cached("SELECT id,stage_ord FROM item WHERE stage=?1 AND id<>?2 AND deleted_at IS NULL AND stage_ord IS NOT NULL ORDER BY stage_ord,id")?;
            let peers: Vec<(String, String)> = st.query_map([stage, item], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            drop(st);
            let at = before.and_then(|b| peers.iter().position(|p| p.0 == b)).unwrap_or(peers.len());
            let ord = frac::between(at.checked_sub(1).map(|i| peers[i].1.as_str()), peers.get(at).map(|p| p.1.as_str()));
            s.touch(item, &[("stage", json!(stage)), ("stage_ord", json!(ord))])?;
            if was.as_deref() != Some(stage) {
                s.log_stage(item, stage)?;
                if stage == "doing" {
                    s.start_timer(item)?;
                } else if running(s)?.is_some_and(|r| r.1 == item) {
                    s.stop_timer()?;
                }
            }
            Ok(())
        })
    }

    /// One thing at a time: starting a timer stops the previous one.
    pub fn start_timer(&mut self, item: &str) -> Result<()> {
        self.batch("start timer", |s| {
            if !s.exists("item", item)? {
                bail!("no item {item}");
            }
            if running(s)?.is_some_and(|r| r.1 == item) {
                return Ok(());
            }
            s.stop_timer()?;
            s.write("time_entry", &new_id(), &[("item_id", json!(item)), ("who", json!("me")), ("started_at", json!(now_ms()))])
        })
    }

    pub fn stop_timer(&mut self) -> Result<Option<String>> {
        self.batch("stop timer", |s| {
            let mut last = None;
            // Two offline machines can each have started one; close them all.
            while let Some((id, item, _)) = running(s)? {
                s.write("time_entry", &id, &[("ended_at", json!(now_ms()))])?;
                last = Some(item);
            }
            Ok(last)
        })
    }

    /// Once a day, carry unfinished day cards to the top of today, oldest first. A card
    /// stretched across days is only late once its last day has passed.
    pub fn rollover(&mut self, today: &str) -> Result<usize> {
        if self.meta("rollover").as_deref().is_some_and(|d| d >= today) {
            return Ok(0);
        }
        let day: NaiveDate = today.parse()?;
        self.batch("", |s| {
            let b = Board::load(s)?;
            let mut late: Vec<&Placement> = b
                .places
                .iter()
                .filter(|p| p.ctype == DAY && b.items[&p.item_id].open() && b.items[&p.item_id].is_task())
                .filter(|p| p.cid.parse::<NaiveDate>().is_ok_and(|d| d + chrono::Duration::days(p.span - 1) < day))
                .collect();
            late.sort_by(|x, y| (&x.cid, &x.ord).cmp(&(&y.cid, &y.ord)));
            let first = b.places.iter().find(|p| p.ctype == DAY && p.cid == today).map(|p| p.item_id.clone());
            for p in &late {
                let since = b.items[&p.item_id].overdue_since.clone().unwrap_or(p.cid.clone());
                s.place(&p.item_id, DAY, today, first.as_deref())?;
                s.touch(&p.item_id, &[("overdue_since", json!(since)), ("due_time", Value::Null), ("daypart", Value::Null)])?;
                s.write("placement", &place_id(&p.item_id, DAY, today), &[("span", json!(1)), ("free", json!(0))])?;
            }
            s.set_meta("rollover", today)?;
            Ok(late.len())
        })
    }

    // ---- scratchpad ---------------------------------------------------------------------

    pub fn pad(&self) -> Result<String> {
        Ok(self.str("pad", "main", "body")?.unwrap_or_default())
    }

    pub fn set_pad(&mut self, body: &str) -> Result<()> {
        self.batch("", |s| s.write("pad", "main", &[("body", json!(body)), ("updated_at", json!(now_ms()))]))
    }

    /// Turn a line of the pad into real items, the same way speech is.
    pub fn quick_add(&mut self, line: &str) -> Result<String> {
        let p = parse::parse(line, now_local());
        if p.title.is_empty() {
            bail!("nothing to add");
        }
        self.add("task", &p, "app")
    }
}

/// "today", "tomorrow", "Fri", "Fri 8", "8 Jan" — short enough for a card.
pub fn short_date(date: &str, today: &str) -> String {
    let (Ok(d), Ok(t)) = (date.parse::<NaiveDate>(), today.parse::<NaiveDate>()) else { return date.into() };
    match (d - t).num_days() {
        0 => "today".into(),
        1 => "tomorrow".into(),
        -1 => "yesterday".into(),
        2..=6 => d.format("%a").to_string(),
        _ if d.year() == t.year() => d.format("%-d %b").to_string(),
        _ => d.format("%-d %b %Y").to_string(),
    }
}

pub fn clock(ms: i64) -> String {
    let m = ms / 60_000;
    if m < 60 { format!("{m}m") } else { format!("{}h{:02}", m / 60, m % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s() -> Store {
        let mut s = Store::memory().unwrap();
        s.ensure_defaults().unwrap();
        s
    }
    fn add(s: &mut Store, t: &str) -> String {
        s.add("task", &Parsed { title: t.into(), ..Default::default() }, "test").unwrap()
    }
    fn at(s: &Store, c: &str, id: &str) -> Vec<String> {
        let b = Board::load(s).unwrap();
        b.cards(c, id).iter().map(|p| b.items[&p.item_id].title.clone()).collect()
    }

    #[test]
    fn the_space_from_outside() {
        let mut s = s();
        let (a, b) = (s.quick_add("one").unwrap(), s.quick_add("two").unwrap());
        s.space_add(&a).unwrap();
        s.space_add(&b).unwrap();
        s.space_add(&b).unwrap();
        let bd = Board::load(&s).unwrap();
        let (p, q) = (bd.placed(&a, SPACE).unwrap(), bd.placed(&b, SPACE).unwrap());
        assert!((p.x, p.y) != (q.x, q.y), "not on top of each other");
        let k = s.add_sub(&a, "draft tomorrow 5pm").unwrap();
        let bd = Board::load(&s).unwrap();
        let k = bd.item(&k).unwrap();
        assert_eq!((k.title.as_str(), k.due_time.as_deref(), k.parent_id.as_deref()), ("draft", Some("17:00"), Some(a.as_str())));
        assert!(k.due_date.is_some());
    }

    #[test]
    fn resplit_only_touches_untouched_captures() {
        let mut s = s();
        let better = [split::Piece { kind: "task", parsed: Parsed { title: "one".into(), ..Default::default() } }, split::Piece { kind: "idea", parsed: Parsed { title: "two".into(), ..Default::default() } }];
        let now = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap().and_hms_opt(10, 0, 0).unwrap();
        s.capture("c1", "one long blob", "t", now).unwrap();
        assert_eq!(s.resplit("c1", &better).unwrap().unwrap().len(), 2);
        assert_eq!(at(&s, TRAY, INBOX), ["one", "two"]);
        assert!(s.resplit("c1", &better).unwrap().is_none(), "a retry changes nothing");
        assert!(s.capture("c1", "one long blob", "t", now).is_ok());
        assert_eq!(at(&s, TRAY, INBOX), ["one", "two"], "a repeated capture adds nothing");
        let id = s.capture("c2", "another blob", "t", now).unwrap()[0].clone();
        s.set_status(&id, "done").unwrap();
        assert!(s.resplit("c2", &better).unwrap().is_none());
    }

    #[test]
    fn undated_goes_to_inbox_and_scheduling_takes_it_out() {
        let mut s = s();
        let a = add(&mut s, "a");
        assert_eq!(at(&s, TRAY, INBOX), ["a"]);
        s.schedule(&a, Some("2030-01-02"), None, None).unwrap();
        assert!(at(&s, TRAY, INBOX).is_empty());
        assert_eq!(at(&s, DAY, "2030-01-02"), ["a"]);
        s.schedule(&a, None, None, None).unwrap();
        assert_eq!(at(&s, TRAY, INBOX), ["a"], "never homeless");
    }

    #[test]
    fn drag_copies_across_kinds_and_moves_within() {
        let mut s = s();
        let a = add(&mut s, "a");
        s.drop_on(&a, Some((TRAY, INBOX)), (DAY, "2030-01-02"), None).unwrap();
        let l = s.list_named("uni").unwrap();
        s.drop_on(&a, Some((DAY, "2030-01-02")), (LIST, &l), None).unwrap();
        assert_eq!(at(&s, DAY, "2030-01-02").len() + at(&s, LIST, &l).len(), 2);
        s.drop_on(&a, Some((DAY, "2030-01-02")), (DAY, "2030-01-03"), None).unwrap();
        assert!(at(&s, DAY, "2030-01-02").is_empty());
        assert_eq!(s.get("item", &a, "due_date").unwrap(), json!("2030-01-03"));
        s.drop_on(&a, Some((DAY, "2030-01-03")), (TRAY, "later"), None).unwrap();
        assert!(at(&s, DAY, "2030-01-03").is_empty());
        assert!(s.get("item", &a, "due_date").unwrap().is_null());
    }

    #[test]
    fn clock_seats_then_hand_keeps() {
        let mut s = s();
        let (a, b, c) = (add(&mut s, "9am"), add(&mut s, "noon"), add(&mut s, "any"));
        let d = Some("2030-01-02");
        s.schedule(&c, d, None, None).unwrap();
        s.schedule(&b, d, Some("12:00"), None).unwrap();
        s.schedule(&a, d, Some("09:00"), None).unwrap();
        assert_eq!(at(&s, DAY, "2030-01-02"), ["9am", "noon", "any"]);
        s.place(&c, DAY, "2030-01-02", Some(&a)).unwrap();
        assert_eq!(at(&s, DAY, "2030-01-02"), ["any", "9am", "noon"]);
        s.set_status(&c, "done").unwrap();
        assert_eq!(at(&s, DAY, "2030-01-02"), ["9am", "noon", "any"], "done sinks");
        s.undo().unwrap();
        assert_eq!(at(&s, DAY, "2030-01-02"), ["any", "9am", "noon"]);
    }

    #[test]
    fn important_flag_and_placement_agree() {
        let mut s = s();
        let a = add(&mut s, "a");
        s.set_flags(&a, true, true).unwrap();
        assert_eq!(at(&s, IMPORTANT, ""), ["a"]);
        s.unplace(&a, IMPORTANT, "").unwrap();
        assert_eq!(s.get("item", &a, "important").unwrap(), json!(0));
        assert_eq!(Board::load(&s).unwrap().quadrant(2).len(), 1);
    }

    #[test]
    fn rollover_once_oldest_first_respecting_spans() {
        let mut s = s();
        let (a, b, c, t) = (add(&mut s, "a"), add(&mut s, "b"), add(&mut s, "long"), add(&mut s, "t"));
        s.schedule(&b, Some("2030-01-02"), None, None).unwrap();
        s.schedule(&a, Some("2030-01-01"), None, None).unwrap();
        s.schedule(&c, Some("2030-01-02"), None, None).unwrap();
        s.set_span(&c, "2030-01-02", 5).unwrap();
        s.schedule(&t, Some("2030-01-04"), None, None).unwrap();
        assert_eq!(s.rollover("2030-01-04").unwrap(), 2);
        assert_eq!(at(&s, DAY, "2030-01-04"), ["a", "b", "t"]);
        assert_eq!(s.get("item", &a, "overdue_since").unwrap(), json!("2030-01-01"));
        assert_eq!(at(&s, DAY, "2030-01-02"), ["long"]);
        assert_eq!(s.rollover("2030-01-04").unwrap(), 0);
        assert_eq!(late_days("2030-01-01", "2030-01-04"), 3);
    }

    #[test]
    fn floating_cards_know_their_days() {
        assert_eq!(cover(0.1, 0.8), (0, 1));
        assert_eq!(cover(0.9, 1.2), (1, 1), "a sliver of the day before does not count");
        assert_eq!(cover(0.5, 2.6), (0, 3), "0.1 of the last day is a sliver too");
        assert_eq!(cover(-0.6, 1.), (-1, 2));
        assert_eq!(cover(0.95, 0.2), (1, 1), "small cards follow their middle");
        let mut s = s();
        let a = add(&mut s, "a");
        let day = s.float(&a, Some((TRAY, INBOX)), "2030-01-10", (1.9, 50., 2.2, 80.)).unwrap();
        assert_eq!(day, "2030-01-12");
        let b = Board::load(&s).unwrap();
        let p = b.placed(&a, DAY).unwrap();
        assert!(p.free && p.span == 2 && (p.x + 0.1).abs() < 1e-9 && b.placed(&a, TRAY).is_none());
        assert_eq!(s.get("item", &a, "due_date").unwrap(), json!("2030-01-12"));
        assert_eq!(s.rollover("2030-01-13").unwrap(), 0, "not late until its last day is over");
        assert_eq!(s.rollover("2030-01-14").unwrap(), 1);
    }

    #[test]
    fn tasks_snap_together_and_come_apart() {
        let mut s = s();
        let [a, b, c, d] = ["trip", "pack", "tickets", "socks"].map(|t| add(&mut s, t));
        s.space_put(&a, false, (0., 0., 230., 1.)).unwrap();
        s.nest(&d, &b, 0).unwrap();
        s.nest(&c, &a, 0).unwrap();
        // Brings its own subtask along, in front of the one that was there.
        s.nest(&b, &a, 0).unwrap();
        let kids = |s: &Store| Board::load(s).unwrap().children.get(&a).cloned().unwrap_or_default();
        assert_eq!(kids(&s), [b.clone(), d.clone(), c.clone()]);
        assert!(s.of_item(&b).unwrap().is_empty(), "not in the inbox any more");
        s.nest(&b, &a, 3).unwrap();
        assert_eq!(kids(&s), [d.clone(), c.clone(), b.clone()]);
        let new = s.add_child(&a, "map").unwrap();
        assert_eq!(kids(&s).last(), Some(&new));
        assert!(s.nest(&a, &b, 0).is_err() && s.nest(&a, &a, 0).is_ok());
        s.pull_out(&d).unwrap();
        assert_eq!(s.of_item(&d).unwrap()[0].ctype, TRAY);
        assert_eq!(kids(&s).len(), 3);
        s.undo().unwrap();
        assert_eq!(kids(&s).len(), 4);
    }

    #[test]
    fn the_space_holds_cards_anywhere_and_loses_none() {
        let mut s = s();
        let a = add(&mut s, "call the vet");
        let home = |s: &Store| Board::load(s).unwrap().places.iter().filter(|p| p.item_id == a).map(|p| p.ctype.clone()).collect::<Vec<_>>();
        s.space_put(&a, false, (-300., 40., 230., 2.)).unwrap();
        s.space_put(&a, true, (1.25, 40., 230., 1.)).unwrap();
        let mut h = home(&s);
        h.sort();
        assert_eq!(h, [SPACE, SPLIT], "out of the inbox");
        let b = Board::load(&s).unwrap();
        let p = b.placed(&a, SPACE).unwrap();
        assert_eq!((p.x, p.y, p.w, p.h), (-300., 40., 230., 2.));
        assert!(b.cards(SPACE, "").is_empty(), "never in a list");
        s.space_out(&a).unwrap();
        assert_eq!(home(&s), [TRAY]);
        s.undo().unwrap();
        assert_eq!(home(&s).len(), 2);
        s.schedule(&a, Some("2030-01-02"), None, None).unwrap();
        s.space_out(&a).unwrap();
        assert_eq!(home(&s), [DAY], "on a day already, so not in the inbox too");
        s.space_put(&a, false, (0., 0., 230., 1.)).unwrap();
        assert_eq!(s.space_clear().unwrap(), 0);
        s.set_status(&a, "done").unwrap();
        assert_eq!((s.space_clear().unwrap(), home(&s)), (1, vec![DAY.to_string()]));
    }

    #[test]
    fn colours_follow_the_clock() {
        let now: NaiveDateTime = "2030-01-02T15:30:00".parse().unwrap();
        let of = |d: &str, t: Option<&str>, p: Option<&str>| heat(&Item { status: "open".into(), due_date: Some(d.into()), due_time: t.map(Into::into), daypart: p.map(Into::into), ..Default::default() }, now);
        let is = |h: Heat, s: &str| (h, s.to_string());
        assert_eq!(of("2030-01-01", None, None), is(Heat::Late, "1d late"));
        assert_eq!(of("2030-01-02", Some("15:00"), None), is(Heat::Late, "30 min late"));
        assert_eq!(of("2030-01-02", Some("16:10"), None), is(Heat::Soon, "in 40 min"));
        assert_eq!(of("2030-01-02", Some("20:00"), None).0, Heat::Today);
        assert_eq!(of("2030-01-02", None, Some("morning")), is(Heat::Late, "was this morning"));
        assert_eq!(of("2030-01-02", None, Some("afternoon")), is(Heat::Soon, "this afternoon"));
        assert_eq!(of("2030-01-02", None, Some("night")), is(Heat::Today, "tonight"));
        assert_eq!(of("2030-01-02", None, None), is(Heat::Today, "today"));
        assert_eq!(of("2030-01-03", None, None).0, Heat::Tomorrow);
        assert_eq!(of("2030-01-05", None, None), is(Heat::Week, "Saturday"));
        assert_eq!(of("2030-02-05", None, None).0, Heat::Far);
        // A deadline before the day it is planned for is what counts; a task carried over stays late.
        let i = Item { status: "open".into(), due_date: Some("2030-01-09".into()), deadline: Some("2030-01-03".into()), ..Default::default() };
        assert_eq!(heat(&i, now), is(Heat::Tomorrow, "tomorrow"));
        assert_eq!(heat(&Item { overdue_since: Some("2029-12-30".into()), ..i.clone() }, now), is(Heat::Late, "3d late"));
        assert_eq!(heat(&Item { status: "done".into(), ..i }, now).0, Heat::None);
    }

    #[test]
    fn a_part_of_the_day_keeps_a_time_that_fits() {
        let mut s = s();
        let a = add(&mut s, "call the vet");
        let now = |s: &Store| { let i = Board::load(s).unwrap().items[&a].clone(); (i.due_time, i.daypart) };
        s.schedule(&a, Some("2030-01-02"), Some("14:30"), None).unwrap();
        s.set_part(&a, 1).unwrap();
        assert_eq!(now(&s), (Some("14:30".into()), None));
        s.set_part(&a, 2).unwrap();
        assert_eq!(now(&s), (None, Some("evening".into())));
        s.set_part(&a, 0).unwrap();
        assert_eq!(now(&s), (None, None));
        for (n, p) in PARTS.iter().enumerate() {
            assert_eq!(part_of(None, Some(p).filter(|p| !p.is_empty()).copied()), n);
        }
    }

    #[test]
    fn a_guess_never_beats_a_choice() {
        let mut s = s();
        let a = add(&mut s, "a");
        assert!(s.guess(&a, "buy", Some("cart")).unwrap());
        assert!(!s.guess(&a, "code", None).unwrap());
        s.set_category(&a, None).unwrap();
        assert!(!s.guess(&a, "buy", None).unwrap(), "clearing it is a choice too");
        let b = Board::load(&s).unwrap();
        assert!(b.cat(&b.items[&a]).is_none());
    }

    #[test]
    fn capture_retry_is_harmless_and_ideas_stay_ideas() {
        let mut s = s();
        let now = NaiveDate::from_ymd_opt(2030, 1, 1).unwrap().and_hms_opt(9, 0, 0).unwrap();
        let t = "tomorrow I need to email sam and wash the car. I had an idea for a video";
        let x = s.capture("c1", t, "pebble", now).unwrap();
        assert_eq!(x.len(), 3);
        assert_eq!(s.capture("c1", t, "pebble", now).unwrap(), x);
        let b = Board::load(&s).unwrap();
        assert_eq!(b.items.len(), 3);
        assert_eq!(b.cards(DAY, "2030-01-02").len(), 2);
        assert!(b.items.values().any(|i| i.kind == "idea"));
        assert_eq!(s.get("capture", "c1", "text").unwrap(), json!(t));
        s.undo().unwrap();
        assert!(Board::load(&s).unwrap().items.is_empty(), "one undo removes the whole capture");
    }

    #[test]
    fn hidden_items_leave_no_dangling_references() {
        let mut s = s();
        let a = add(&mut s, "secret");
        s.add_child(&a, "child").unwrap();
        s.start_timer(&a).unwrap();
        add(&mut s, "open");
        s.edit(&a, "private", &[("private", json!(1))]).unwrap();
        let mut b = Board::load(&s).unwrap();
        b.hide_private();
        assert_eq!(b.items.len(), 1);
        assert!(b.running.is_none() && b.children.is_empty() && b.cards(TRAY, INBOX).len() == 1);
    }

    #[test]
    fn kanban_runs_one_timer() {
        let mut s = s();
        let (a, b) = (add(&mut s, "a"), add(&mut s, "b"));
        s.set_stage(&a, "doing", None).unwrap();
        s.set_stage(&b, "doing", Some(&a)).unwrap();
        let bd = Board::load(&s).unwrap();
        assert_eq!(bd.running.as_ref().unwrap().0, b);
        assert_eq!(bd.column("doing", "2030-01-01").iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        s.set_status(&b, "done").unwrap();
        let bd = Board::load(&s).unwrap();
        assert!(bd.running.is_none());
        assert_eq!(bd.column("done", "2030-01-01").len(), 1);
    }

    #[test]
    fn same_tag_made_offline_twice_merges() {
        let (mut a, mut b) = (s(), s());
        let x = add(&mut a, "x");
        a.tag(&x, "New Tag").unwrap();
        let y = add(&mut b, "y");
        b.tag(&y, "new-tag").unwrap();
        let (_, c) = a.changes(0, false, None, 9999).unwrap();
        b.apply(&c).unwrap();
        let bd = Board::load(&b).unwrap();
        assert_eq!(bd.lists.len(), 1);
        assert_eq!(bd.cards(LIST, &bd.lists[0].id).len(), 2);
    }

    #[test]
    fn lists_are_renamed_moved_and_deleted_without_losing_tasks() {
        let mut s = Store::memory().unwrap();
        s.ensure_defaults().unwrap();
        let a = s.list_named("personal").unwrap();
        let (b, c) = (s.list_new("Shop").unwrap(), s.list_new("Uni").unwrap());
        assert!(s.list_new("shop").is_err());
        s.list_rename(LIST, &a, "Me").unwrap();
        assert_eq!(s.list_named("personal").unwrap(), a);
        let names = |s: &Store| Board::load(s).unwrap().lists.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&s), ["Me", "Shop", "Uni"]);
        s.list_move(LIST, &c, &a).unwrap();
        assert_eq!(names(&s), ["Uni", "Me", "Shop"]);
        s.list_move(LIST, &c, &b).unwrap();
        assert_eq!(names(&s), ["Me", "Shop", "Uni"]);
        s.list_move(LIST, &a, &b).unwrap();
        assert_eq!(names(&s), ["Shop", "Me", "Uni"]);
        s.list_colour(&b, Some("red")).unwrap();
        let p = crate::parse::parse("milk", chrono::Local::now().naive_local());
        let i = s.add("task", &p, "t").unwrap();
        s.drop_on(&i, Some((TRAY, INBOX)), (LIST, &b), None).unwrap();
        assert!(Board::load(&s).unwrap().cards(TRAY, INBOX).is_empty());
        assert_eq!(s.list_delete(LIST, &b).unwrap(), 1);
        assert_eq!(names(&s), ["Me", "Uni"]);
        assert_eq!(Board::load(&s).unwrap().cards(TRAY, INBOX).len(), 1);
        s.undo().unwrap();
        let bd = Board::load(&s).unwrap();
        assert_eq!((bd.lists[0].color.as_deref(), bd.cards(LIST, &b).len(), bd.cards(TRAY, INBOX).len()), (Some("red"), 1, 0));
        assert!(s.list_delete(TRAY, INBOX).is_err());
    }
}
