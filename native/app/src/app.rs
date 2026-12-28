//! State and every command. Rendering lives in `board`, `panes` and `overlay`.

use crate::{keys::Run, pi::{Line, Pi}, theme::*};
use anyhow::{Result, bail};
use chrono::{Duration as Days, NaiveDate};
use gpui_kit::{component::input::{InputEvent, InputState, TextareaState}, *};
use serde_json::json;
use std::{cell::Cell, collections::HashMap, path::PathBuf, rc::Rc, time::{Duration, Instant}};
use tdx_core::{hub::Hub, model::*, parse, poke, reader, store::{Store, data_dir}, v1};

pub const STAGE: &str = "stage";
pub const QUAD: &str = "quad";
pub const SHELF: &str = "shelf";
pub const STAGES: [(&str, &str); 5] = [("later", "Later"), ("next", "Up next"), ("doing", "Doing"), ("waiting", "Waiting"), ("done", "Done")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Board,
    Kanban,
    Matrix,
    Shelf,
}
pub const VIEWS: [(View, &str); 4] = [(View::Board, "Board"), (View::Kanban, "Kanban"), (View::Matrix, "Matrix"), (View::Shelf, "Shelf")];

/// The keyboard cursor: a container, and a card in it if it has any.
#[derive(Clone, PartialEq, Debug)]
pub struct Cur {
    pub ctype: String,
    pub cid: String,
    pub item: Option<String>,
}

#[derive(Clone, PartialEq)]
pub enum Edit {
    Rename(String),
    Add { ctype: String, cid: String },
    Sub(String),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Pal {
    Commands,
    Tag(String),
    When(String),
    Deadline(String),
    Estimate(String),
}

pub struct Palette {
    pub kind: Pal,
    pub sel: usize,
    /// Where it opens; None centres it.
    pub at: Option<Point<Pixels>>,
}

pub struct Detail {
    pub id: String,
    pub title: Entity<InputState>,
    pub body: Entity<TextareaState>,
    pub reading: bool,
    pub dirty: bool,
}

/// What a drag carries.
#[derive(Clone)]
pub struct Card {
    pub item: String,
    pub ctype: String,
    pub cid: String,
    pub title: String,
    pub free: bool,
}

pub enum Pull {
    /// Stretching a card's right edge over more days.
    Span { item: String, day: String, span: i64 },
    /// Resizing a floating card.
    Free { item: String, day: String, w0: f32, h0: f32, from: Point<Pixels>, w: f32, h: f32 },
    Lower { from: f32, h0: f32 },
}

pub enum Msg {
    Poke(String),
    Synced(Result<tdx_core::hub::Synced>),
    Imported(Result<reader::Imported>),
}

pub struct Tdx {
    pub store: Store,
    pub b: Board,
    pub today: String,
    pub view: View,
    pub focus: FocusHandle,
    pub cur: Cur,
    pub scroll_x: f32,
    pub glide: Option<(Instant, f32)>,
    pub day_w: f32,
    pub lower_h: f32,
    pub show_pad: bool,
    pub show_lower: bool,
    pub show_pi: bool,
    pub pad: Entity<TextareaState>,
    pub pad_dirty: bool,
    pub input: Entity<InputState>,
    pub edit: Option<Edit>,
    pub pal: Option<Palette>,
    pub detail: Option<Detail>,
    pub help: bool,
    pub slide: Option<(Instant, f32)>,
    pub born: HashMap<String, Instant>,
    pub toast: Option<(String, Instant)>,
    pub pull: Option<Pull>,
    pub grab_day: i64,
    pub grab_at: Point<Pixels>,
    pub body: Rc<Cell<Bounds<Pixels>>>,
    pub doc: Option<String>,
    pub pi: Pi,
    pub pi_input: Entity<TextareaState>,
    pub pi_out: async_channel::Sender<Line>,
    pub pi_scroll: ScrollHandle,
    pub tx: async_channel::Sender<Msg>,
    sync_now: Option<std::sync::mpsc::Sender<()>>,
    pub sync_note: Option<String>,
    ticking: bool,
    dark: Option<bool>,
}

impl Focusable for Tdx {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Tdx {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut store = Store::open_default().expect("the database at ~/.config/teauxdeaux/native could not be opened");
        store.ensure_defaults().ok();
        let mut first = None;
        // First run: bring v1's data over. v1's own file is only ever read.
        if store.meta("v1_import").is_none() && std::env::var_os("TDX_DIR").is_none() && v1::default_path().exists() {
            first = v1::import(&mut store, &v1::default_path()).ok().map(|r| format!("Copied {} items from v1. The old app and its data are untouched.", r.items));
        }
        if let Ok(tz) = iana_time_zone::get_timezone() {
            store.batch("", |s| s.write("pref", "tz", &[("value", json!(tz))])).ok();
        }
        let today = today();
        store.rollover(&today).ok();
        let b = Board::load(&store).unwrap_or_default();

        let pad_text = store.pad().unwrap_or_default();
        let pad = cx.new(|cx| TextareaState::new(window, cx).placeholder("Anything. ⌘↵ on a line makes it a task.").default_value(pad_text));
        let input = cx.new(|cx| InputState::new(window, cx));
        let pi_input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 6).placeholder("Ask Pi…"));
        cx.subscribe_in(&pad, window, |t, _, e: &InputEvent, window, cx| match e {
            InputEvent::Change => t.pad_changed(cx),
            InputEvent::Blur => t.save_pad(cx),
            InputEvent::PressEnter { secondary: true, .. } => t.promote_line(window, cx),
            _ => {}
        })
        .detach();
        cx.subscribe_in(&input, window, |t, _, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { .. } if t.pal.is_some() => t.pal_enter(window, cx),
            InputEvent::PressEnter { shift, .. } => t.commit_edit(*shift, window, cx),
            InputEvent::Blur if t.edit.is_some() => t.commit_edit(false, window, cx),
            InputEvent::Change => {
                if let Some(p) = &mut t.pal {
                    p.sel = 0;
                }
                cx.notify();
            }
            _ => {}
        })
        .detach();
        cx.subscribe_in(&pi_input, window, |t, _, e: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = e {
                t.ask_pi(window, cx);
            }
        })
        .detach();

        let (tx, rx) = async_channel::unbounded();
        let (pi_out, pi_rx) = async_channel::unbounded();
        cx.spawn_in(window, async move |t, cx| {
            while let Ok(m) = rx.recv().await {
                if t.update_in(cx, |t, w, cx| t.message(m, w, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |t, cx| {
            while let Ok(l) = pi_rx.recv().await {
                let r = t.update(cx, |t, cx| {
                    let changed = matches!(&l, Line::Event(_, v) if v["type"] == "tool_execution_end" && v["toolName"] == "change");
                    t.pi.event(l);
                    if changed {
                        t.reload(cx);
                        t.sync();
                    }
                    t.pi_scroll.scroll_to_bottom();
                    cx.notify();
                });
                if r.is_err() {
                    break;
                }
            }
        })
        .detach();
        let ear = tx.clone();
        std::thread::spawn(move || poke::listen("app", |m| { ear.send_blocking(Msg::Poke(m)).ok(); }));
        let sync_now = sync_threads(tx.clone());

        cx.observe_window_activation(window, |t, window, cx| {
            if window.is_window_active() {
                t.new_day(cx);
                t.sync();
            } else {
                t.save_pad(cx);
                t.save_detail(cx);
            }
        })
        .detach();
        follow(window, cx);
        cx.observe_window_appearance(window, |_, window, cx| {
            follow(window, cx);
            cx.notify()
        })
        .detach();
        cx.spawn(async move |t, cx| {
            loop {
                // Sleeps to midnight in steps, because a laptop's timers stop while it sleeps.
                let now = now_local();
                let left = (now.date() + Days::days(1)).and_hms_opt(0, 0, 1).map_or(3600, |m| (m - now).num_seconds().clamp(1, 3600));
                cx.background_executor().timer(Duration::from_secs(left as u64)).await;
                if t.update(cx, |t, cx| t.new_day(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut t = Self {
            cur: Cur { ctype: DAY.into(), cid: today.clone(), item: None },
            store, b, today, view: View::Board, focus, scroll_x: -8., glide: None, day_w: 220., lower_h: 250.,
            show_pad: true, show_lower: true, show_pi: false, pad, pad_dirty: false, input, edit: None, pal: None, detail: None, help: false,
            slide: None, born: HashMap::new(), toast: first.map(|m| (m, Instant::now())), pull: None, grab_day: 0, grab_at: Point::default(),
            body: Rc::new(Cell::new(Bounds::default())), doc: None, pi: Pi::new(), pi_input, pi_out, pi_scroll: ScrollHandle::new(), tx, sync_now,
            sync_note: None, ticking: false, dark: None,
        };
        t.cur.item = t.list(DAY, &t.today).first().cloned();
        t.sync();
        t
    }

    pub fn ink(&mut self, cx: &mut Context<Self>) -> Ink {
        let k = Ink::of(cx);
        if self.dark != Some(k.dark) {
            self.dark = Some(k.dark);
            k.apply(cx);
        }
        k
    }

    // ---- data in and out ------------------------------------------------------------

    pub fn say(&mut self, m: impl Into<String>, cx: &mut Context<Self>) {
        self.toast = Some((m.into(), Instant::now()));
        cx.spawn(async move |t, cx| {
            cx.background_executor().timer(Duration::from_millis(4200)).await;
            t.update(cx, |t, cx| {
                if t.toast.as_ref().is_some_and(|x| x.1.elapsed() > Duration::from_secs(4)) {
                    t.toast = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub fn act<T>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Store) -> Result<T>) -> Option<T> {
        match f(&mut self.store) {
            Ok(v) => {
                self.reload(cx);
                poke::bar();
                self.sync();
                Some(v)
            }
            Err(e) => {
                self.say(e.to_string(), cx);
                None
            }
        }
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let Ok(b) = Board::load(&self.store) else { return };
        // Cards that just appeared somewhere bounce in; the first load doesn't count.
        for p in &b.places {
            if !self.b.places.iter().any(|q| q.id == p.id) {
                self.born.insert(format!("{}|{}|{}", p.item_id, p.ctype, p.cid), Instant::now());
            }
        }
        self.b = b;
        if self.cur.item.as_ref().is_some_and(|i| !self.b.items.contains_key(i)) {
            self.cur.item = None;
        }
        self.animate(cx);
        cx.notify();
    }

    /// Redraw at the watch's 30 fps while something is moving, then stop completely.
    pub fn animate(&mut self, cx: &mut Context<Self>) {
        self.born.retain(|_, t| !settled(*t));
        if cx.reduce_motion() {
            self.born.clear();
            self.slide = None;
            self.glide = None;
        }
        if self.ticking || (self.born.is_empty() && self.slide.is_none() && self.glide.is_none()) {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |t, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                let more = t.update(cx, |t, cx| {
                    t.born.retain(|_, x| !settled(*x));
                    for s in [&mut t.slide, &mut t.glide] {
                        if s.is_some_and(|s| settled(s.0)) {
                            *s = None;
                        }
                    }
                    cx.notify();
                    t.ticking = !t.born.is_empty() || t.slide.is_some() || t.glide.is_some();
                    t.ticking
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn message(&mut self, m: Msg, window: &mut Window, cx: &mut Context<Self>) {
        match m {
            Msg::Poke(m) => {
                self.reload(cx);
                self.pull_pad(window, cx);
                match m.split_once(' ').unwrap_or((&m, "")) {
                    ("sync", _) => self.sync(),
                    ("open", id) if self.b.items.contains_key(id) => {
                        cx.activate(true);
                        window.activate_window();
                        self.open(id, window, cx);
                    }
                    ("show", _) => {
                        cx.activate(true);
                        window.activate_window();
                    }
                    _ => {}
                }
            }
            Msg::Synced(Ok(r)) => {
                self.sync_note = Some("synced".into());
                if r.received > 0 {
                    self.new_day(cx);
                    self.reload(cx);
                    self.pull_pad(window, cx);
                    poke::bar();
                }
                cx.notify();
            }
            Msg::Synced(Err(e)) => {
                self.sync_note = Some(e.to_string());
                cx.notify();
            }
            Msg::Imported(Ok(r)) => {
                self.reload(cx);
                self.sync();
                let mut m = format!("Saved to read: {}", r.title);
                if r.lost_diagrams > 0 {
                    m += &format!(". {} diagram(s) were lost in the copy; use ChatGPT's Copy button to keep them", r.lost_diagrams);
                }
                if r.missing_images > 0 {
                    m += &format!(". {} image(s) could not be saved", r.missing_images);
                }
                self.set_view(View::Shelf, cx);
                self.select(SHELF, "", Some(r.id), cx);
                self.say(m, cx);
            }
            Msg::Imported(Err(e)) => self.say(format!("Could not import: {e}"), cx),
        }
    }

    pub fn sync(&self) {
        if let Some(s) = &self.sync_now {
            s.send(()).ok();
        }
    }

    pub fn has_hub(&self) -> bool {
        self.sync_now.is_some()
    }

    fn new_day(&mut self, cx: &mut Context<Self>) {
        let now = today();
        if now != self.today {
            let was = std::mem::replace(&mut self.today, now.clone());
            if self.cur.cid == was {
                self.cur.cid = now;
            }
            self.scroll_x = -8.;
        }
        if self.store.rollover(&self.today).is_ok_and(|n| n > 0) {
            self.reload(cx);
        }
        cx.notify();
    }

    // ---- scratchpad -----------------------------------------------------------------

    fn pad_changed(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.pad_dirty, true) {
            return;
        }
        cx.spawn(async move |t, cx| {
            cx.background_executor().timer(Duration::from_millis(900)).await;
            t.update(cx, |t, cx| t.save_pad(cx)).ok();
        })
        .detach();
    }

    pub fn save_pad(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.pad_dirty, false) {
            let v = self.pad.read(cx).value().to_string();
            if self.store.set_pad(&v).is_ok() {
                self.sync();
            }
        }
    }

    /// Show a pad edited elsewhere, unless there is typing here that has not been saved.
    fn pull_pad(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v = self.store.pad().unwrap_or_default();
        if !self.pad_dirty && *self.pad.read(cx).value() != *v {
            self.pad.update(cx, |p, cx| p.set_value(v, window, cx));
            self.pad_dirty = false;
        }
    }

    /// The line under the cursor becomes items, split the way speech is, and leaves the pad.
    fn promote_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, at) = self.pad.read_with(cx, |p, _| (p.value().to_string(), p.cursor()));
        let at = at.min(text.len());
        let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
        let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
        let line = text[start..end].trim().trim_start_matches(['-', '*', ' ']).to_string();
        if line.is_empty() {
            return;
        }
        let id = tdx_core::store::new_id();
        let line = format!("todo {line}");
        if let Some(n) = self.act(cx, |s| s.capture(&id, &line, "pad", now_local())) {
            let rest = format!("{}{}", &text[..start], text[end..].strip_prefix('\n').unwrap_or(&text[end..]));
            self.pad.update(cx, |p, cx| p.set_value(rest, window, cx));
            self.pad_dirty = true;
            self.save_pad(cx);
            self.say(if n.len() == 1 { "Added".into() } else { format!("Added {}", n.len()) }, cx);
        }
    }

    // ---- moving the cursor ------------------------------------------------------------

    pub fn list(&self, ctype: &str, cid: &str) -> Vec<String> {
        match ctype {
            STAGE => self.b.column(cid, &self.today).iter().map(|i| i.id.clone()).collect(),
            QUAD => self.b.quadrant(cid.parse().unwrap_or(0)).iter().map(|i| i.id.clone()).collect(),
            SHELF => self.shelf().iter().map(|i| i.id.clone()).collect(),
            DAY => self.b.cards(ctype, cid).iter().map(|p| p.item_id.clone()).collect(),
            // A day is a record, so it keeps what was finished. Lists are for what is left.
            _ => {
                let recent = tdx_core::store::now_ms() - 12 * 3_600_000;
                self.b.cards(ctype, cid).iter().filter(|p| self.b.items[&p.item_id].closed_at.is_none_or(|t| t > recent)).map(|p| p.item_id.clone()).collect()
            }
        }
    }

    pub fn shelf(&self) -> Vec<&Item> {
        let mut v: Vec<&Item> = self.b.items.values().filter(|i| ["doc", "research", "idea", "note"].contains(&i.kind.as_str()) && i.open() && i.parent_id.is_none()).collect();
        let rank = |i: &Item| ["doc", "research", "idea", "note"].iter().position(|k| *k == i.kind).unwrap_or(9);
        v.sort_by_key(|i| (rank(i), i.read_at.is_some(), std::cmp::Reverse(i.created_at)));
        v
    }

    pub fn select(&mut self, ctype: &str, cid: &str, item: Option<String>, cx: &mut Context<Self>) {
        if ctype == SHELF {
            self.doc = item.clone();
        }
        self.cur = Cur { ctype: ctype.into(), cid: cid.into(), item };
        if ctype == DAY {
            self.reveal_day(cx);
        }
        cx.notify();
    }

    pub fn day_index(&self, d: &str) -> i64 {
        late_days(&self.today, d)
    }

    pub fn day_at(&self, i: i64) -> String {
        self.today.parse::<NaiveDate>().map(|d| (d + Days::days(i)).to_string()).unwrap_or_default()
    }

    fn scroll_to(&mut self, x: f32, cx: &mut Context<Self>) {
        if (x - self.scroll_x).abs() > 1. {
            // The view lands at once; the drawing slides the last few pixels into place.
            let d = (x - self.scroll_x).signum() * self.day_w.min((x - self.scroll_x).abs());
            self.scroll_x = x;
            self.glide = Some((Instant::now(), d));
            self.animate(cx);
        }
    }

    fn reveal_day(&mut self, cx: &mut Context<Self>) {
        let x = self.day_index(&self.cur.cid) as f32 * self.day_w;
        let w = f32::from(self.body.get().size.width).max(self.day_w);
        if x < self.scroll_x {
            self.scroll_to(x - 8., cx);
        } else if x + self.day_w > self.scroll_x + w {
            self.scroll_to(x + self.day_w - w + 8., cx);
        }
    }

    /// Containers left to right, for the area the cursor is in.
    fn siblings(&self) -> Vec<String> {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect();
        match self.cur.ctype.as_str() {
            STAGE => s(&["later", "next", "doing", "waiting", "done"]),
            QUAD => s(&["0", "1", "2", "3"]),
            LIST => self.b.lists.iter().map(|l| l.id.clone()).collect(),
            TRAY => self.b.trays.iter().map(|t| t.id.clone()).collect(),
            _ => vec![self.cur.cid.clone()],
        }
    }

    fn step(&mut self, dx: i64, dy: i64, cx: &mut Context<Self>) {
        let here = self.list(&self.cur.ctype, &self.cur.cid);
        let at = self.cur.item.as_ref().and_then(|i| here.iter().position(|x| x == i));
        if dy != 0 {
            let n = here.len() as i64;
            if n == 0 {
                return;
            }
            let i = at.map_or(if dy > 0 { 0 } else { n - 1 }, |a| (a as i64 + dy).clamp(0, n - 1));
            let (t, c) = (self.cur.ctype.clone(), self.cur.cid.clone());
            return self.select(&t, &c, Some(here[i as usize].clone()), cx);
        }
        let (t, c) = match self.cur.ctype.as_str() {
            DAY => (DAY.to_string(), self.day_at(self.day_index(&self.cur.cid) + dx)),
            // Important sits to the left of the lists.
            IMPORTANT if dx > 0 => match self.b.lists.first() {
                Some(l) => (LIST.into(), l.id.clone()),
                None => return,
            },
            LIST if dx < 0 && self.b.lists.first().is_some_and(|l| l.id == self.cur.cid) => (IMPORTANT.into(), String::new()),
            t => {
                let v = self.siblings();
                let i = v.iter().position(|x| *x == self.cur.cid).unwrap_or(0) as i64;
                (t.to_string(), v[(i + dx).clamp(0, v.len() as i64 - 1) as usize].clone())
            }
        };
        let there = self.list(&t, &c);
        let i = at.unwrap_or(0).min(there.len().saturating_sub(1));
        self.select(&t, &c, there.get(i).cloned(), cx);
    }

    fn region(&mut self, cx: &mut Context<Self>) {
        let areas: Vec<(&str, String)> = match self.view {
            View::Board => {
                let mut v = vec![(DAY, self.today.clone())];
                if self.show_lower {
                    v.push((IMPORTANT, String::new()));
                }
                if self.show_pad {
                    v.push((TRAY, INBOX.into()));
                }
                v
            }
            View::Kanban => vec![(STAGE, "next".into()), (TRAY, INBOX.into())],
            View::Matrix => vec![(QUAD, "0".into()), (TRAY, INBOX.into())],
            View::Shelf => vec![(SHELF, String::new()), (TRAY, INBOX.into())],
        };
        let kind = if self.cur.ctype == LIST { IMPORTANT } else { &self.cur.ctype };
        let i = areas.iter().position(|a| a.0 == kind).map_or(0, |i| (i + 1) % areas.len());
        let (t, c) = areas[i].clone();
        let item = self.list(t, &c).first().cloned();
        self.select(t, &c, item, cx);
    }

    pub fn set_view(&mut self, v: View, cx: &mut Context<Self>) {
        if v == self.view {
            return;
        }
        let i = |v: View| VIEWS.iter().position(|x| x.0 == v).unwrap() as f32;
        self.slide = Some((Instant::now(), if i(v) > i(self.view) { 40. } else { -40. }));
        self.view = v;
        let (t, c) = match v {
            View::Board => (DAY, self.today.clone()),
            View::Kanban => (STAGE, if self.b.column("doing", &self.today).is_empty() { "next".into() } else { "doing".to_string() }),
            View::Matrix => (QUAD, "0".into()),
            View::Shelf => (SHELF, String::new()),
        };
        // Keep the same card under the cursor if the new view shows it here.
        let l = self.list(t, &c);
        let item = self.cur.item.clone().filter(|x| l.contains(x)).or(l.first().cloned());
        self.select(t, &c, item, cx);
        self.animate(cx);
    }

    // ---- commands -----------------------------------------------------------------------

    pub fn on_run(&mut self, r: &Run, window: &mut Window, cx: &mut Context<Self>) {
        self.run(r.0, window, cx);
    }

    pub fn run(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.help = false;
        let item = self.detail.as_ref().map(|d| d.id.clone()).or(self.cur.item.clone());
        let it = item.as_ref().and_then(|i| self.b.item(i)).cloned();
        match cmd {
            "palette" => return self.open_pal(Pal::Commands, None, window, cx),
            "new" => {
                let (ctype, cid) = (self.cur.ctype.clone(), self.cur.cid.clone());
                return self.begin(Edit::Add { ctype, cid }, "", window, cx);
            }
            "new-inbox" => {
                self.show_pad = true;
                return self.begin(Edit::Add { ctype: TRAY.into(), cid: INBOX.into() }, "", window, cx);
            }
            "down" => return self.step(0, 1, cx),
            "up" => return self.step(0, -1, cx),
            "left" => return self.step(-1, 0, cx),
            "right" => return self.step(1, 0, cx),
            "first" => return self.step(0, -100_000, cx),
            "last" => return self.step(0, 100_000, cx),
            "region" => return self.region(cx),
            "today" => {
                self.set_view(View::Board, cx);
                self.scroll_to(-8., cx);
                let (d, i) = (self.today.clone(), self.list(DAY, &self.today).first().cloned());
                return self.select(DAY, &d, i, cx);
            }
            "week-back" | "week-on" => {
                let d = if cmd == "week-on" { 7. } else { -7. };
                return self.scroll_to(self.scroll_x + d * self.day_w, cx);
            }
            "view-next" | "view-prev" => {
                let i = VIEWS.iter().position(|v| v.0 == self.view).unwrap();
                let n = VIEWS.len();
                return self.set_view(VIEWS[if cmd == "view-next" { (i + 1) % n } else { (i + n - 1) % n }].0, cx);
            }
            "view-0" | "view-1" | "view-2" | "view-3" => return self.set_view(VIEWS[cmd.as_bytes()[5] as usize - 48].0, cx),
            "pad" => {
                self.show_pad = true;
                self.pad.update(cx, |p, cx| p.focus(window, cx));
                return cx.notify();
            }
            "toggle-pad" => {
                self.show_pad = !self.show_pad;
                window.focus(&self.focus, cx);
                return cx.notify();
            }
            "toggle-lower" => {
                self.show_lower = !self.show_lower;
                return cx.notify();
            }
            "pi" => {
                self.show_pi = !self.show_pi;
                if self.show_pi {
                    self.pi_input.update(cx, |p, cx| p.focus(window, cx));
                } else {
                    window.focus(&self.focus, cx);
                }
                return cx.notify();
            }
            "paste" => return self.paste(cx),
            "import" => return self.pick_file(cx),
            "undo" | "redo" => {
                let r = self.act(cx, |s| if cmd == "undo" { s.undo() } else { s.redo() });
                let m = match r.flatten() {
                    Some(l) => format!("{}: {l}", if cmd == "undo" { "Undid" } else { "Redid" }),
                    None => format!("Nothing to {cmd}"),
                };
                return self.say(m, cx);
            }
            "sync" => {
                self.sync();
                return self.say(if self.has_hub() { "Syncing" } else { "No hub is set up yet (tdx hub)" }, cx);
            }
            "help" => {
                self.help = true;
                return cx.notify();
            }
            "resume" => {
                // Running, then Doing, then whatever was last timed.
                let last = self.store.conn.query_row("SELECT item_id FROM time_entry WHERE deleted_at IS NULL ORDER BY started_at DESC LIMIT 1", [], |r| r.get::<_, String>(0)).ok();
                let id = self.b.running.as_ref().map(|r| r.0.clone()).or_else(|| self.b.column("doing", &self.today).first().map(|i| i.id.clone())).or(last.filter(|i| self.b.item(i).is_some_and(|x| x.open())));
                return match id {
                    Some(id) => {
                        self.act(cx, |s| s.start_timer(&id));
                        self.open(&id, window, cx)
                    }
                    None => self.say("Nothing in progress", cx),
                };
            }
            "research" => {
                self.set_view(View::Shelf, cx);
                return self.begin(Edit::Add { ctype: SHELF.into(), cid: "research".into() }, "", window, cx);
            }
            "timer" if it.is_none() || self.b.running.is_some() && item.as_ref() == self.b.running.as_ref().map(|r| &r.0) => {
                if let Some(Some(id)) = self.act(cx, |s| s.stop_timer()) {
                    let m = format!("Stopped at {}", clock(self.b.focus_ms(&id)));
                    self.say(m, cx);
                }
                return;
            }
            _ => {}
        }
        // Everything below acts on one item.
        let (Some(id), Some(it)) = (item, it) else { return self.say("Nothing selected", cx) };
        let (ct, cc) = (self.cur.ctype.clone(), self.cur.cid.clone());
        match cmd {
            "open" => self.open(&id, window, cx),
            "rename" => self.begin(Edit::Rename(id), &it.title, window, cx),
            "sub" => self.begin(Edit::Sub(it.parent_id.unwrap_or(id)), "", window, cx),
            "done" => self.toggle_done(&id, cx),
            "wont" => {
                self.act(cx, |s| s.set_status(&id, if it.status == "wont_do" { "open" } else { "wont_do" }));
            }
            "delete" => {
                let next = self.neighbour(&id);
                if self.detail.is_some() {
                    self.close_detail(window, cx);
                }
                self.act(cx, |s| s.delete(&id));
                self.cur.item = next;
                self.say(format!("Deleted “{}”. ⌘Z brings it back", it.title), cx);
            }
            "timer" => {
                self.act(cx, |s| s.batch("start timer", |s| {
                    s.set_stage(&id, "doing", None)?;
                    s.start_timer(&id)
                }));
            }
            "tag" => self.open_pal(Pal::Tag(id), None, window, cx),
            "when" => self.open_pal(Pal::When(id), None, window, cx),
            "deadline" => self.open_pal(Pal::Deadline(id), None, window, cx),
            "estimate" => self.open_pal(Pal::Estimate(id), None, window, cx),
            "unschedule" => {
                self.act(cx, |s| s.schedule(&id, None, None, None));
            }
            "urgent" => {
                self.act(cx, |s| s.set_flags(&id, !it.urgent, it.important));
            }
            "important" => {
                self.act(cx, |s| s.set_flags(&id, it.urgent, !it.important));
            }
            "color" => {
                let i = it.color.as_ref().and_then(|c| COLORS.iter().position(|x| x == c));
                let next = match i {
                    None => Some(COLORS[0]),
                    Some(i) => COLORS.get(i + 1).copied(),
                };
                self.act(cx, |s| s.edit(&id, "colour", &[("color", json!(next))]));
            }
            "private" => {
                self.act(cx, |s| s.edit(&id, "private", &[("private", json!(!it.private))]));
                self.say(if it.private { "Visible to Pi and TickTick again" } else { "Hidden from Pi and TickTick" }, cx);
            }
            "float" => {
                if let Some(p) = self.b.placed(&id, DAY).cloned() {
                    let r = if p.free { None } else { Some((12., 40., p.w.max(180.), p.h.max(90.))) };
                    self.act(cx, |s| s.set_free(&id, &p.cid, r));
                }
            }
            "stretch" | "shrink" => {
                if let Some(p) = self.b.placed(&id, DAY).cloned() {
                    self.act(cx, |s| s.set_span(&id, &p.cid, p.span + if cmd == "stretch" { 1 } else { -1 }));
                }
            }
            "move-left" | "move-right" => {
                let d = if cmd == "move-right" { 1 } else { -1 };
                match ct.as_str() {
                    DAY => {
                        let to = self.day_at(self.day_index(&cc) + d);
                        self.act(cx, |s| s.drop_on(&id, Some((DAY, &cc)), (DAY, &to), None));
                        self.select(DAY, &to, Some(id), cx);
                    }
                    STAGE | QUAD | LIST => {
                        let v = self.siblings();
                        let i = v.iter().position(|x| *x == cc).unwrap_or(0) as i64;
                        let to = v[(i + d).clamp(0, v.len() as i64 - 1) as usize].clone();
                        if to != cc {
                            self.drop_card(&Card { item: id.clone(), ctype: ct.clone(), cid: cc, title: String::new(), free: false }, &ct, &to, None, cx);
                            self.select(&ct, &to, Some(id), cx);
                        }
                    }
                    _ => {}
                }
            }
            "move-up" | "move-down" => {
                let l = self.list(&ct, &cc);
                let Some(i) = l.iter().position(|x| *x == id) else { return };
                let before = if cmd == "move-up" { if i == 0 { return } else { l.get(i - 1) } } else { if i + 1 >= l.len() { return } else { l.get(i + 2) } }.cloned();
                self.drop_card(&Card { item: id, ctype: ct.clone(), cid: cc.clone(), title: String::new(), free: false }, &ct, &cc, before.as_deref(), cx);
            }
            "copy" => {
                cx.write_to_clipboard(ClipboardItem::new_string(it.title));
                self.say("Copied", cx);
            }
            "export" => {
                cx.write_to_clipboard(ClipboardItem::new_string(reader::export(&it)));
                self.say("Copied as Markdown", cx);
            }
            _ => {}
        }
    }

    pub fn toggle_done(&mut self, id: &str, cx: &mut Context<Self>) {
        let open = self.b.item(id).is_some_and(|i| i.open());
        // The cursor stays where the work is instead of following the card down.
        let next = if open && self.cur.item.as_deref() == Some(id) { self.neighbour(id) } else { self.cur.item.clone() };
        self.act(cx, |s| s.set_status(id, if open { "done" } else { "open" }));
        self.cur.item = next.or(Some(id.into()));
    }

    fn neighbour(&self, id: &str) -> Option<String> {
        let l = self.list(&self.cur.ctype, &self.cur.cid);
        let i = l.iter().position(|x| x == id)?;
        l.get(i + 1).filter(|n| self.b.item(n).is_some_and(|x| x.open())).or(i.checked_sub(1).and_then(|p| l.get(p))).cloned()
    }

    /// Every drop, by mouse or keyboard, ends up here.
    pub fn drop_card(&mut self, c: &Card, ctype: &str, cid: &str, before: Option<&str>, cx: &mut Context<Self>) {
        if before == Some(c.item.as_str()) {
            return;
        }
        match ctype {
            STAGE => {
                self.act(cx, |s| s.set_stage(&c.item, cid, before));
            }
            QUAD => {
                let q: usize = cid.parse().unwrap_or(3);
                self.act(cx, |s| s.set_flags(&c.item, q == 0 || q == 2, q < 2));
            }
            SHELF => {}
            _ => {
                let from = [DAY, LIST, IMPORTANT, TRAY].contains(&c.ctype.as_str()).then_some((c.ctype.as_str(), c.cid.as_str()));
                self.act(cx, |s| s.drop_on(&c.item, from, (ctype, cid), before));
            }
        }
    }

    // ---- inline editing -------------------------------------------------------------------

    pub fn begin(&mut self, e: Edit, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.pal = None;
        self.edit = Some(e);
        self.input.update(cx, |i, cx| {
            i.set_placeholder("", window, cx);
            i.set_value(text.to_string(), window, cx);
            i.focus(window, cx);
        });
        cx.notify();
    }

    /// Enter saves. After adding, the field stays open for the next one (empty Enter ends).
    fn commit_edit(&mut self, _shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.edit.take() else { return };
        let v = self.input.read(cx).value().trim().to_string();
        let typing = self.input.read(cx).focus_handle(cx).is_focused(window);
        if v.is_empty() {
            if typing {
                window.focus(&self.focus, cx);
            }
            return cx.notify();
        }
        let mut again = None;
        match &e {
            Edit::Rename(id) => {
                self.act(cx, |s| s.edit(id, "rename", &[("title", json!(v))]));
            }
            Edit::Sub(p) => {
                self.act(cx, |s| s.add_child(p, &v));
                again = Some(e.clone());
            }
            Edit::Add { ctype, cid } => {
                let p = parse::parse(&v, now_local());
                let (ctype, cid) = (ctype.clone(), cid.clone());
                let id = self.act(cx, |s| {
                    s.batch("add", |s| {
                        if p.title.is_empty() {
                            bail!("that is only a date; what is the task?");
                        }
                        let kind = if ctype == SHELF { cid.as_str() } else { "task" };
                        let id = s.add(if kind.is_empty() { "note" } else { kind }, &p, "app")?;
                        match ctype.as_str() {
                            // A date typed into the text beats the column it was typed in.
                            DAY if p.date.is_none() => s.schedule(&id, Some(&cid), p.time.as_deref(), p.daypart.as_deref())?,
                            LIST | TRAY if p.date.is_none() || ctype == LIST => s.drop_on(&id, Some((TRAY, INBOX)), (&ctype, &cid), None)?,
                            IMPORTANT => s.set_flags(&id, p.urgent, true)?,
                            STAGE if cid != "done" => s.set_stage(&id, &cid, None)?,
                            QUAD => s.set_flags(&id, cid == "0" || cid == "2", cid == "0" || cid == "1")?,
                            _ => {}
                        }
                        Ok(id)
                    })
                });
                if let Some(id) = id {
                    if ctype == SHELF {
                        self.select(SHELF, "", Some(id), cx);
                    } else {
                        self.cur = Cur { ctype: ctype.clone(), cid: cid.clone(), item: Some(id) };
                        again = Some(e.clone());
                    }
                }
            }
        }
        match again.filter(|_| typing) {
            Some(e) => self.begin(e, "", window, cx),
            None if typing => window.focus(&self.focus, cx),
            None => {}
        }
        cx.notify();
    }

    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pal.take().is_some() || self.edit.take().is_some() {
        } else if self.help {
            self.help = false;
        } else if self.detail.is_some() && !self.pi_input.read(cx).focus_handle(cx).is_focused(window) {
            self.close_detail(window, cx);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    // ---- detail ---------------------------------------------------------------------------

    pub fn open(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.save_detail(cx);
        let Some(i) = self.b.item(id).cloned() else { return };
        if i.kind == "doc" {
            self.set_view(View::Shelf, cx);
            self.act(cx, |s| s.batch("", |s| s.edit(id, "", &[("read_at", json!(tdx_core::store::now_ms()))])));
            return self.select(SHELF, "", Some(id.into()), cx);
        }
        let title = cx.new(|cx| InputState::new(window, cx).default_value(i.title.clone()));
        let body = cx.new(|cx| TextareaState::new(window, cx).placeholder("Notes, in Markdown").default_value(i.body.clone()));
        cx.subscribe_in(&title, window, |t, _, e: &InputEvent, window, cx| match e {
            InputEvent::Change => t.detail_changed(cx),
            InputEvent::PressEnter { .. } => {
                if let Some(d) = &t.detail {
                    d.body.clone().update(cx, |b, cx| b.focus(window, cx));
                }
            }
            _ => {}
        })
        .detach();
        cx.subscribe(&body, |t, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                t.detail_changed(cx)
            }
        })
        .detach();
        self.detail = Some(Detail { id: id.into(), title, body, reading: !i.body.is_empty(), dirty: false });
        self.slide = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn detail_changed(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &mut self.detail else { return };
        if std::mem::replace(&mut d.dirty, true) {
            return;
        }
        cx.spawn(async move |t, cx| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            t.update(cx, |t, cx| t.save_detail(cx)).ok();
        })
        .detach();
    }

    pub fn save_detail(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.detail.as_mut().filter(|d| d.dirty) else { return };
        d.dirty = false;
        let (id, title, body) = (d.id.clone(), d.title.read(cx).value().trim().to_string(), d.body.read(cx).value().to_string());
        self.act(cx, |s| {
            let mut cols = vec![("body", json!(body))];
            if !title.is_empty() {
                cols.push(("title", json!(title)));
            }
            s.edit(&id, "notes", &cols)
        });
    }

    pub fn close_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_detail(cx);
        self.detail = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    // ---- palette --------------------------------------------------------------------------

    pub fn open_pal(&mut self, kind: Pal, at: Option<Point<Pixels>>, window: &mut Window, cx: &mut Context<Self>) {
        self.edit = None;
        let hint = match &kind {
            Pal::Commands => "Type a command, a task to find, or something to add",
            Pal::Tag(_) => "Tag",
            Pal::When(_) => "friday 3pm, tomorrow morning, jan 9, in 2 weeks…",
            Pal::Deadline(_) => "The day it is really due, or none",
            Pal::Estimate(_) => "30m, 2h, or none",
        };
        self.pal = Some(Palette { kind, sel: 0, at });
        self.input.update(cx, |i, cx| {
            i.set_placeholder(hint, window, cx);
            i.set_value("", window, cx);
            i.focus(window, cx);
        });
        cx.notify();
    }

    fn pal_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.pal_rows(cx);
        let sel = self.pal.as_ref().map_or(0, |p| p.sel).min(rows.len().saturating_sub(1));
        if let Some(r) = rows.into_iter().nth(sel) {
            self.pal_pick(r.act, window, cx);
        }
    }

    // ---- paste and import -------------------------------------------------------------------

    /// Just under a day's rows, so something pasted never hides a task.
    fn clear_y(&self, day: &str) -> f32 {
        (self.b.cards(DAY, day).iter().filter(|p| !p.free).count() + 2) as f32 * 27.
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(c) = cx.read_from_clipboard() else { return };
        for e in c.entries() {
            match e {
                ClipboardEntry::Image(i) => {
                    let day = if self.cur.ctype == DAY { self.cur.cid.clone() } else { self.today.clone() };
                    let bytes = i.bytes().to_vec();
                    let y = self.clear_y(&day);
                    return self.add_image(&bytes, "Pasted image", &day, 16., y, cx);
                }
                ClipboardEntry::ExternalPaths(p) => {
                    let (paths, day) = (p.paths().to_vec(), self.today.clone());
                    let y = self.clear_y(&day);
                    return self.add_files(paths, &day, 16., y, cx);
                }
                _ => {}
            }
        }
        let text = c.text().unwrap_or_default();
        if text.trim().is_empty() {
            return;
        }
        // A short paste is things to do; a long one is something to read.
        if text.len() < 600 && !text.contains("```") {
            let id = tdx_core::store::new_id();
            if let Some(n) = self.act(cx, |s| s.capture(&id, &text, "paste", now_local())) {
                self.say(format!("Added {} from the clipboard", n.len()), cx);
            }
            return;
        }
        self.import_with(|| reader::clipboard().map(|t| (t, None)), cx);
    }

    /// Read, clean, fetch the images and save, off the main thread.
    fn import_with(&mut self, get: impl FnOnce() -> Result<(String, Option<PathBuf>)> + Send + 'static, cx: &mut Context<Self>) {
        self.say("Saving it to read…", cx);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = get().and_then(|(md, base)| reader::import(&mut Store::open_default()?, &md, None, base.as_deref(), None));
            tx.send_blocking(Msg::Imported(r)).ok();
        });
    }

    fn pick_file(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Save to read".into()) });
        cx.spawn(async move |t, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                t.update(cx, |t, cx| {
                    let day = t.today.clone();
                    t.add_files(paths, &day, 16., 60., cx)
                })
                .ok();
            }
        })
        .detach();
    }

    pub fn add_files(&mut self, paths: Vec<PathBuf>, day: &str, x: f32, y: f32, cx: &mut Context<Self>) {
        for (n, p) in paths.into_iter().enumerate() {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            if ["md", "markdown", "txt", "html", "htm"].contains(&ext.as_str()) {
                self.import_with(
                    move || {
                        let t = std::fs::read_to_string(&p)?;
                        Ok((if ext.starts_with("htm") { reader::from_html(&t)? } else { t }, p.parent().map(Into::into)))
                    },
                    cx,
                );
            } else {
                match std::fs::read(&p) {
                    Ok(b) => {
                        let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                        self.add_image(&b, &name, day, x + n as f32 * 24., y + n as f32 * 24., cx)
                    }
                    Err(e) => self.say(e.to_string(), cx),
                }
            }
        }
    }

    fn add_image(&mut self, bytes: &[u8], title: &str, day: &str, x: f32, y: f32, cx: &mut Context<Self>) {
        let ratio = imagesize::blob_size(bytes).map_or(0.75, |s| s.height as f64 / s.width.max(1) as f64);
        let w = 200f64;
        let title = title.to_string();
        let id = self.act(cx, |s| {
            let name = reader::save_blob(bytes)?;
            s.batch("add image", |s| {
                let id = s.add("image", &parse::Parsed { title, ..Default::default() }, "app")?;
                s.edit(&id, "", &[("image", json!(name))])?;
                s.schedule(&id, Some(day), None, None)?;
                s.set_free(&id, day, Some((x as f64, y as f64, w, w * ratio)))?;
                Ok(id)
            })
        });
        if let Some(id) = id {
            self.set_view(View::Board, cx);
            self.select(DAY, day, Some(id), cx);
        }
    }

    // ---- pi --------------------------------------------------------------------------------

    fn ask_pi(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let q = self.pi_input.read(cx).value().trim().to_string();
        if q.is_empty() {
            return;
        }
        self.pi_input.update(cx, |p, cx| p.set_value("", window, cx));
        // The date saves a round trip and carries nothing about the list.
        let out = self.pi_out.clone();
        self.pi.ask(&q, out);
        self.pi_scroll.scroll_to_bottom();
        cx.notify();
    }
}

/// Two threads, both asleep unless something happens: one syncs when asked, the other
/// holds a request open at the hub that returns when another machine writes.
fn sync_threads(tx: async_channel::Sender<Msg>) -> Option<std::sync::mpsc::Sender<()>> {
    let hub = Hub::configured()?;
    let (go, rx) = std::sync::mpsc::channel::<()>();
    let turn = std::sync::Arc::new(std::sync::Mutex::new(()));
    let once = {
        let (hub, turn) = (hub.clone(), turn.clone());
        move || {
            let _t = turn.lock();
            Store::open(&data_dir().join("tdx.db")).and_then(|mut s| hub.sync(&mut s))
        }
    };
    let (o, t) = (once.clone(), tx.clone());
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            // Let a burst of edits finish, then send them together.
            while rx.recv_timeout(Duration::from_millis(1200)).is_ok() {}
            if t.send_blocking(Msg::Synced(o())).is_err() {
                return;
            }
        }
    });
    std::thread::spawn(move || {
        let mut rest = 5;
        loop {
            let at = Store::open_default().ok().and_then(|s| s.meta("pulled")).and_then(|v| v.parse().ok()).unwrap_or(0);
            match hub.wait(at) {
                Ok(true) => {
                    let r = once();
                    let ok = r.is_ok();
                    if tx.send_blocking(Msg::Synced(r)).is_err() {
                        return;
                    }
                    rest = if ok { 5 } else { (rest * 2).min(600) };
                    if !ok {
                        std::thread::sleep(Duration::from_secs(rest));
                    }
                }
                Ok(false) => rest = 5,
                Err(_) => {
                    std::thread::sleep(Duration::from_secs(rest));
                    rest = (rest * 2).min(600);
                }
            }
        }
    });
    Some(go)
}
