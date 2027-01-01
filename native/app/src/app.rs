//! State and every command. Rendering lives in `board`, `panes` and `overlay`.

use crate::{brain::{self, Job}, keys::{self, Own, Run}, layout::*, motion::{Motion, Stage, Tap, moook, ms, tap}, pi::{Line, Pi}, theme::*};
use anyhow::{Result, bail};
use chrono::{Datelike, Duration as Days, NaiveDate};
use gpui_kit::{component::input::{InputEvent, InputState, TextareaState}, *};
use serde_json::json;
use std::{cell::Cell, collections::HashSet, path::PathBuf, rc::Rc, time::{Duration, Instant}};
use tdx_core::{helper::{Cal, Event}, hub::Hub, index::Hit, vault::{File, Vault}, model::*, parse, poke, reader, store::{Store, data_dir}, v1};

pub const STAGE: &str = "stage";
pub const QUAD: &str = "quad";
pub const SHELF: &str = "shelf";
/// Dropping on a category in the sidebar.
pub const CAT: &str = "cat";
pub const STAGES: [(&str, &str); 5] = [("later", "Later"), ("next", "Up next"), ("doing", "Doing"), ("waiting", "Waiting"), ("done", "Done")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Space,
    Board,
    Kanban,
    Month,
    Notes,
    Matrix,
    Shelf,
    /// Has a tab only if asked for in Settings; see `locker`.
    Vault,
}

/// Each view, its icon, and its colour in light and dark with the text that goes on it.
pub struct Tab {
    pub view: View,
    pub name: &'static str,
    pub icon: &'static str,
    pub go: (u32, u32, u32),
}
const fn tab(view: View, name: &'static str, icon: &'static str, go: (u32, u32, u32)) -> Tab {
    Tab { view, name, icon, go }
}
pub const VIEWS: [Tab; 8] = [
    tab(View::Space, "Space", "space", (0x00708a, 0x3cc7e8, 0xffffff)),
    tab(View::Board, "Board", "board", (0x0066cc, 0x4da3ff, 0xffffff)),
    tab(View::Kanban, "Kanban", "kanban", (0xc92a1d, 0xff6b57, 0xffffff)),
    tab(View::Month, "Month", "calendar", (0xb84a00, 0xff9f45, 0xffffff)),
    tab(View::Notes, "Notes", "note", (0x00735c, 0x2cc9a4, 0xffffff)),
    tab(View::Matrix, "Matrix", "matrix", (0xffdd33, 0xffdd33, 0x000000)),
    tab(View::Shelf, "Shelf", "shelf", (0x4e525e, 0xb9bdc9, 0xffffff)),
    tab(View::Vault, "Vault", "lock", (0x6b34c9, 0xb08cff, 0xffffff)),
];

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
    /// A file in the vault, by its path.
    File(String),
    /// A new record in a view, and one field of an old one.
    Record,
    Cell(String, String),
    /// The name of a list or tray; no id is a new list. `side` is the one in the sidebar.
    List { t: &'static str, id: String, side: bool },
}

#[derive(Clone, PartialEq, Debug)]
pub enum Pal {
    Commands,
    Tag(String),
    When(String),
    Deadline(String),
    Estimate(String),
    Category(String),
    Icon(String),
    Files,
    /// Looking around in a folder of the vault; "" is the top.
    Folder(String),
    /// Which model, and how hard it thinks: Pi's, or (true) Hermes'.
    Model(bool),
    Effort(bool),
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
    /// When work on it first began, and the words it came from.
    pub since: Option<i64>,
    pub raw: Option<String>,
}

/// What a drag carries.
#[derive(Clone)]
pub struct Card {
    pub item: String,
    pub ctype: String,
    pub cid: String,
    pub title: String,
    /// Its size on the board: width in days, height in points.
    pub w: f32,
    pub h: f32,
}

/// Where a card being dragged over the board would land.
#[derive(Clone, PartialEq)]
pub enum Land {
    Dock { day: String, part: usize, before: Option<String>, y: f32 },
    /// Left edge and width in days from today; `lines` are what it has lined up with.
    Free { x: f32, y: f32, w: f32, h: f32, lines: (Option<f32>, Option<f32>) },
}

pub struct Drag {
    pub card: Card,
    pub land: Option<Land>,
}

/// A panel's header being moved.
#[derive(Clone)]
pub struct PanelDrag(pub Panel);

pub enum Pull {
    /// Stretching a card's right edge over more days; `w` follows the pointer in points.
    Span { item: String, day: String, w: f32, span: i64 },
    /// Resizing a floating card by any edge. The rect is (left, top, width, height) in points.
    Free { item: String, edge: Edge, from: Point<Pixels>, was: [f32; 4], now: [f32; 4] },
    /// Pulling a card in a list bigger by its corner: the list it is in, where the hand began,
    /// the card then, its height now and its ordinary one, and whether it is a bar over days.
    Size { item: String, at: (String, String), from: Point<Pixels>, was: Bounds<Pixels>, now: f32, plain: f32, long: bool },
    /// A card on the Space: by its right edge only, where the hand began, then width and size.
    Space { item: String, edge: bool, from: Point<Pixels>, was: (f32, f32), now: (f32, f32) },
    /// The line where the afternoon, evening or night begins on the board.
    Part(usize),
    /// A divider, and what it measured when the pull began.
    Dock(Side, Point<Pixels>, f32),
    Split(f32, f32),
    SideW(f32, f32),
    AgentW(f32, f32),
    /// Between two panes in Notes: the column, the row if it lies between rows, and their shares.
    Pane(usize, Option<usize>, Point<Pixels>, (f32, f32)),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Edge {
    Left,
    Right,
    Bottom,
    Corner,
}

pub enum Msg {
    Poke(String),
    Synced(Result<tdx_core::hub::Synced>),
    Imported(Result<reader::Imported>),
    Labelled(String, String, String),
    Files(Vec<File>),
    Indexed,
    Found(u64, Vec<Hit>),
    Links(String, Vec<String>),
    Events(std::result::Result<(Vec<Event>, Vec<Cal>), String>),
    /// Run a command once the window is free.
    Go(String),
    Hermes(crate::agent::Say),
    Models(Result<serde_json::Value>),
}

pub struct Tdx {
    pub store: Store,
    pub b: Board,
    pub today: String,
    pub view: View,
    pub focus: FocusHandle,
    pub cur: Cur,
    pub scroll_x: f32,
    /// How far each list is scrolled, and whether the next drawing brings what is
    /// selected into sight. Only commands ask for that; the wheel and the mouse do not.
    pub scrolls: std::cell::RefCell<std::collections::HashMap<String, ScrollHandle>>,
    /// Counted in drawings: scrolling can make a day flow differently, so it looks again.
    pub follow: Cell<u8>,
    pub glide: Option<(Instant, f32)>,
    pub lay: Layout,
    pub motion: Stage,
    /// What the frame looked like last time; when it changes, things move without springing.
    pub frame: u64,
    pub drag: Option<Drag>,
    pub grab: Rc<Cell<Point<Pixels>>>,
    /// The pointer is over the board, which draws the dragged card itself.
    pub over: Rc<Cell<bool>>,
    /// A stretched edge springing back to its line: card, start, points still to go.
    pub settle: Option<(String, Instant, f32, f32)>,
    /// The same for this frame: which card, and the points it still has to go.
    pub bump: (String, f32, f32),
    pub own: Own,
    pub events: Vec<Event>,
    /// Every event and calendar, the hidden ones too.
    pub all_events: Vec<Event>,
    pub cals: Vec<Cal>,
    pub events_note: Option<String>,
    pub files: Vec<File>,
    pub vault: Option<Vault>,
    pub go: std::sync::mpsc::Sender<Job>,
    pub find: (u64, String, Vec<Hit>),
    pub tray: String,
    pub sp: crate::space::Space,
    /// The part of the day a new task is being written in.
    pub add_part: usize,
    pub month: NaiveDate,
    pub month_box: Rc<Cell<Bounds<Pixels>>>,
    pub month_open: Option<String>,
    /// Where one has been, latest first, and the switcher while its key is held: since
    /// when, what is in it, which one.
    pub recent: Vec<crate::lists::Place>,
    pub switch: Option<(Instant, Vec<crate::lists::Place>, usize)>,
    /// In Month j or k was pressed; true once the task it reached turns out not to fit its square.
    pub spill: Cell<Option<bool>>,
    pub swipe: (f32, Option<Instant>),
    pub open_dirs: HashSet<String>,
    /// The line of the sidebar's tree the keys are on, and the note it last showed the way to.
    pub tree: Option<String>,
    pub tree_seen: String,
    /// Notes that are views: path, name, icon.
    pub pages: Vec<(String, String, String)>,
    pub panel_drag: Rc<Cell<bool>>,
    /// Height of the stretched-card rows above every day.
    pub lane_h: f32,
    asked: HashSet<String>,
    pub n: crate::notes::Files,
    pub agent: crate::agent::Agent,
    pub pad: Entity<TextareaState>,
    pub pad_dirty: bool,
    pub input: Entity<InputState>,
    pub edit: Option<Edit>,
    pub pal: Option<Palette>,
    pub detail: Option<Detail>,
    pub settings: Option<crate::settings::Settings>,
    pub sweep: Option<crate::sweep::Sweep>,
    pub slide: Option<(Instant, f32)>,
    /// How wide each panel is meant to be, and its way there.
    pub doors: [(f32, Option<(Instant, f32)>); 5],
    pub doors_at: Option<View>,
    /// ⌘ is being held, so buttons show their letter. The number tells one hold from the next.
    pub hints: bool,
    pub hold: u64,
    /// Added just now, by hand or by sync: these bounce in.
    pub born: HashSet<String>,
    pub toast: Option<(String, Instant)>,
    pub pull: Option<Pull>,
    pub body: Rc<Cell<Bounds<Pixels>>>,
    /// The shelf's open thing: an item, or `file:` and a path.
    pub doc: Option<String>,
    /// Which part of the shelf: "" the queue, or "ai" the saved answers.
    pub seg: String,
    /// The open file on the shelf, ready to draw. `None` while it is locked.
    pub leaf: Option<(String, Option<String>)>,
    /// The last little window deleted, for ⌘Z in the next one. In memory only.
    pub pen: crate::pen::Pen,
    pub shredded: std::rc::Rc<std::cell::RefCell<Option<String>>>,
    pub v: crate::locker::Locker,
    /// The little windows open now.
    pub stickies: Vec<(String, AnyWindowHandle, WeakEntity<crate::compose::Sticky>)>,
    pub doc_raw: Option<String>,
    pub pi: Pi,
    pub pi_input: Entity<TextareaState>,
    pub pi_out: async_channel::Sender<Line>,
    pub pi_scroll: ScrollHandle,
    pub tx: async_channel::Sender<Msg>,
    sync_now: Option<std::sync::mpsc::Sender<()>>,
    pub sync_note: Option<String>,
    /// Theme and view the component library was last coloured for.
    dark: Option<(bool, View)>,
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
        let pad = cx.new(|cx| TextareaState::new(window, cx).placeholder("Anything at all").default_value(pad_text));
        let input = cx.new(|cx| InputState::new(window, cx));
        let pi_input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 6).placeholder("Ask…"));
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
                t.find_again(cx);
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
        // By name: gpui's idea of "its window" is whichever last drew something of it.
        let home = window.window_handle();
        cx.spawn(async move |t, cx| {
            while let Ok(m) = rx.recv().await {
                if home.update(cx, |_, w, cx| t.update(cx, |t, cx| t.message(m, w, cx))).is_err() {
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
        let go = brain::start(tx.clone());
        let lay = Layout::load();
        let own: Own = store.get("pref", "keys", "value").ok().and_then(|v| serde_json::from_str(v.as_str()?).ok()).unwrap_or_default();
        cx.bind_keys(keys::bindings(&own, &Own::new()));

        // Before any shortcut: recording a new one, the sweep's letters, vim.
        let (me, mine) = (cx.entity().downgrade(), window.window_handle());
        cx.intercept_keystrokes(move |e, window, cx| {
            // The little windows have keys of their own.
            if window.window_handle() != mine {
                return;
            }
            let k = e.keystroke.clone();
            if me.update(cx, |t, cx| t.first_key(&k, window, cx)).unwrap_or(false) {
                cx.stop_propagation();
            }
        })
        .detach();

        cx.on_app_quit(|t, cx| {
            t.flush(cx);
            async {}
        })
        .detach();
        // Closing only hides it, so the next ⌥E shows it at once, as it was.
        let me = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            me.update(cx, |t, cx| t.flush(cx)).ok();
            cx.hide();
            false
        });
        cx.observe_window_bounds(window, |t, window, _| {
            if let WindowBounds::Windowed(b) = window.window_bounds() {
                t.lay.window = Some([b.origin.x, b.origin.y, b.size.width, b.size.height].map(f32::from));
            }
        })
        .detach();
        cx.observe_window_activation(window, |t, window, cx| {
            if window.is_window_active() {
                t.note_away(false, window, cx);
                t.new_day(cx);
                t.sync();
                t.look(cx);
                t.vault_away(false, window, cx);
            } else {
                (t.hints, t.hold) = (false, t.hold + 1);
                t.note_away(true, window, cx);
                t.vault_away(true, window, cx);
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
            cur: Cur { ctype: SPACE.into(), cid: String::new(), item: None },
            store, b, today, view: View::Space, focus, scroll_x: -8., glide: None, pi: Pi::new(lay.minds[0].clone()), lay,
            scrolls: Default::default(), follow: Cell::new(3), motion: Rc::new(std::cell::RefCell::new(Motion::default())), frame: 0, drag: None, grab: Rc::default(), over: Rc::default(), settle: None, bump: Default::default(), own,
            events: vec![], all_events: vec![], cals: vec![], events_note: None, files: vec![], vault: Vault::open(), go, find: Default::default(), tray: INBOX.into(), sp: Default::default(), add_part: 0, month: now_local().date().with_day(1).unwrap_or_default(), month_box: Rc::default(), month_open: None, recent: vec![], switch: None, spill: Cell::new(None), swipe: (0., None), open_dirs: HashSet::new(), tree: None, tree_seen: String::new(), pages: vec![], panel_drag: Rc::default(), lane_h: 0., asked: HashSet::new(), n: Default::default(), agent: Default::default(), pad, pad_dirty: false, input, edit: None, pal: None, detail: None, settings: None, sweep: None,
            slide: None, doors: Default::default(), doors_at: None, hints: false, hold: 0, born: HashSet::new(), toast: first.map(|m| (m, Instant::now())), pull: None,
            body: Rc::new(Cell::new(Bounds::default())), doc: None, seg: String::new(), leaf: None, v: crate::locker::Locker::new(window, cx), stickies: vec![], pen: Default::default(), shredded: Default::default(), doc_raw: None, pi_input, pi_out, pi_scroll: ScrollHandle::new(), tx, sync_now,
            sync_note: None, dark: None,
        };
        // It opens on whichever tab is first. Not the Vault: that is for when it is asked for.
        t.view = t.order().into_iter().map(|i| VIEWS[i].view).find(|v| *v != View::Vault).unwrap_or(View::Space);
        if t.view != View::Space {
            let v = std::mem::replace(&mut t.view, View::Space);
            t.set_view(v, cx);
            t.slide = None;
        }
        if let Some(v) = &t.vault {
            t.n.grid = crate::tabs::Grid::from(&t.lay.tabs, t.lay.tab_at, |p| v.at(p).is_ok_and(|p| p.exists()));
        }
        t.sync();
        t.look(cx);
        t.label();
        t.minute(cx);
        t.old_stickies(cx);
        if t.lay.agent {
            t.wake_mind(cx);
        }
        t
    }

    /// Look at what may have changed while away: notes on disk and the calendar.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        self.go.send(Job::Index(Box::new(self.b.clone()))).ok();
        self.ask_events(cx);
    }

    fn ask_events(&mut self, _: &mut Context<Self>) {
        if !self.lay.hide_events {
            let (a, b) = self.event_window();
            self.go.send(Job::Events(a, b)).ok();
        }
    }

    /// Unlabelled tasks go to the on-device model, once each.
    fn label(&mut self) {
        let mut v: Vec<(i64, (String, String, String))> = self
            .b
            .items
            .values()
            .filter(|i| i.category.is_none() && i.open() && i.is_task() && i.parent_id.is_none() && !i.title.is_empty() && !self.asked.contains(&i.id))
            .map(|i| (-i.created_at, (i.id.clone(), i.title.clone(), i.body.chars().take(200).collect())))
            .collect();
        v.sort_by_key(|x| x.0);
        self.asked.extend(v.iter().map(|x| x.1.0.clone()));
        if !v.is_empty() {
            self.go.send(Job::Label(v.into_iter().map(|x| x.1).collect())).ok();
        }
    }

    /// The running timer shows minutes, so it needs one redraw a minute and none when stopped.
    fn minute(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |t, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(60 - now_local().and_utc().timestamp() as u64 % 60)).await;
                let r = t.update(cx, |t, cx| {
                    // On the Space colours follow the clock.
                    if t.b.running.is_some() || t.view == View::Space {
                        cx.notify();
                    }
                });
                if r.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn first_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let bare = !k.modifiers.platform && !k.modifiers.control && !k.modifiers.alt;
        self.catch_key(k, cx) || self.art_key(k, window, cx) || self.draft_key(k, window, cx) || self.pal.is_none() && self.settings.is_none() && (self.pen_key(k, window, cx) || bare && self.sweep_key(&k.key, cx) || !self.tree_on(window) && (self.canvas_key(k, window, cx) || self.page_key(k, window, cx)) || self.note_key(k, window, cx))
    }

    /// Ask the search for what is typed in the palette.
    pub fn find_again(&mut self, cx: &mut Context<Self>) {
        if self.pal.as_ref().is_none_or(|p| !matches!(p.kind, Pal::Commands | Pal::Files)) {
            return;
        }
        let q = self.input.read(cx).value().trim().to_string();
        if q.len() > 1 && q != self.find.1 {
            self.find = (self.find.0 + 1, q.clone(), vec![]);
            self.go.send(Job::Find(self.find.0, q, true)).ok();
        }
    }

    pub fn tap(&self, t: Tap) {
        if self.lay.haptics {
            tap(t);
        }
    }

    pub fn key(&self, cmd: &str) -> String {
        keys::shown(cmd, &self.own)
    }

    pub fn tab(&self) -> &'static Tab {
        VIEWS.iter().find(|t| t.view == self.view).unwrap()
    }

    /// Whether a card's category is switched on.
    pub fn lit(&self, id: &str) -> bool {
        !self.lay.sifted() || self.b.item(id).is_none_or(|i| self.lay.shows(self.b.cat(i).map_or("none", |c| c.0)))
    }

    pub fn ink(&mut self, cx: &mut Context<Self>) -> Ink {
        let g = self.tab().go;
        let k = Ink::of(cx).accent(g.0, g.1, g.2);
        if self.dark != Some((k.dark, self.view)) {
            self.dark = Some((k.dark, self.view));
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
        // What just appeared bounces in, unless it is a whole load arriving from another Mac.
        let new: Vec<String> = b.items.keys().filter(|i| !self.b.items.contains_key(*i)).cloned().collect();
        self.born = if new.len() < 7 { new.into_iter().collect() } else { HashSet::new() };
        self.b = b;
        if self.cur.item.as_ref().is_some_and(|i| !self.b.items.contains_key(i)) {
            self.cur.item = None;
        }
        self.load_art();
        self.label();
        self.sift(cx);
    }

    /// How much of a panel shows. Opening and shutting springs; resizing follows the hand, and
    /// another view starts with its panels in place.
    pub fn door(&mut self, i: usize, want: f32, window: &mut Window, cx: &App) -> f32 {
        let (was, way) = self.doors[i];
        if want != was {
            let now = was + self.moving(way, window, cx);
            let spring = self.doors_at == Some(self.view) && (want == 0. || was == 0.);
            self.doors[i] = (want, spring.then(|| (Instant::now(), now - want)));
        }
        (want + self.moving(self.doors[i].1, window, cx)).max(0.)
    }

    /// ⌘ went down or up. Held on its own for a moment, everything it opens shows its key.
    pub fn held(&mut self, m: &Modifiers, window: &mut Window, cx: &mut Context<Self>) {
        if self.switch.is_some() && !(m.control || m.alt || m.platform) {
            self.switch_go(window, cx);
        }
        self.hold += 1;
        if std::mem::take(&mut self.hints) {
            cx.notify();
        }
        if !m.platform || m.shift || m.alt || m.control {
            return;
        }
        let me = self.hold;
        cx.spawn(async move |t, cx| {
            cx.background_executor().timer(Duration::from_millis(320)).await;
            t.update(cx, |t, cx| {
                if t.hold == me {
                    t.hints = true;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// An icon, or while ⌘ is held the key that does the same.
    pub fn cap(&self, cmd: &str, icon: &str, k: Ink) -> AnyElement {
        let own = crate::keys::of(cmd, &self.own);
        match own.split_whitespace().find_map(|x| x.strip_prefix("cmd-")).filter(|_| self.hints) {
            Some(x) => {
                let t = x.replace("shift-", "⇧").to_uppercase();
                div().h(px(16.)).min_w(px(16.)).px(px(3.)).flex_none().flex().items_center().justify_center().bg(k.today).text_color(black()).child(chicago(t).text_size(px(12.))).into_any_element()
            }
            None => crate::pix::pix(icon, 16.),
        }
    }

    /// Points still to go for something that began at `t`, asking for another frame if any.
    pub fn moving(&self, m: Option<(Instant, f32)>, window: &mut Window, cx: &App) -> f32 {
        match m.filter(|_| !cx.reduce_motion()).and_then(|(t, d)| moook(ms(t), d)) {
            Some(o) => {
                window.request_animation_frame();
                o
            }
            None => 0.,
        }
    }

    fn message(&mut self, m: Msg, window: &mut Window, cx: &mut Context<Self>) {
        match m {
            Msg::Poke(m) => {
                self.reload(cx);
                self.pull_pad(window, cx);
                match m.split_once(' ').unwrap_or((&m, "")) {
                    ("sync", _) => self.sync(),
                    ("sticky", _) => self.sticky(cx),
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
                    self.vault_synced(cx);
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
            Msg::Labelled(id, cat, icon) => {
                let icon = Some(icon.as_str()).filter(|i| crate::pix::has(i) && *i != "box");
                if self.store.guess(&id, &cat, icon).unwrap_or(false) {
                    self.reload(cx);
                    self.sync();
                }
            }
            Msg::Files(f) => {
                self.files = f;
                tdx_core::vault::sort(&mut self.files);
                self.files_changed(window, cx);
                cx.notify();
            }
            Msg::Indexed => self.find_again(cx),
            Msg::Found(n, hits) => {
                if n == self.find.0 {
                    self.find.2 = hits;
                    cx.notify();
                }
            }
            Msg::Go(c) => self.run(&c, window, cx),
            Msg::Hermes(s) => self.hermes_said(s, cx),
            Msg::Models(r) => self.hermes_models(r, cx),
            Msg::Links(p, v) => self.got_links(p, v, cx),
            Msg::Events(Ok((v, cals))) => {
                self.events_note = None;
                if self.all_events != v || self.cals != cals {
                    (self.all_events, self.cals) = (v, cals);
                    self.sift(cx);
                }
            }
            Msg::Events(Err(e)) => {
                self.events_note = Some(e);
                cx.notify();
            }
        }
    }

    fn sift(&mut self, cx: &mut Context<Self>) {
        // TickTick puts its tasks on a calendar too. The ones already here as tasks are not shown twice.
        // Nor are ones deleted here: its calendar is hours behind and keeps showing them.
        let gone: HashSet<String> = self
            .store
            .conn
            .prepare_cached("SELECT title FROM item WHERE deleted_at > ?1 AND title <> ''")
            .and_then(|mut s| s.query_map([tdx_core::store::now_ms() - 60 * 86_400_000], |r| r.get::<_, String>(0))?.collect())
            .unwrap_or_default();
        let gone: HashSet<&str> = gone.iter().map(|t| t.trim()).collect();
        let twin = |e: &Event| e.calendar.contains("TickTick") && (gone.contains(e.title.trim()) || self.b.items.values().any(|i| i.is_task() && i.title.trim() == e.title.trim()));
        let v: Vec<Event> = self.all_events.iter().filter(|e| !self.lay.cals_off.contains(&e.cal) && !twin(e)).cloned().collect();
        // A birthday both in Contacts and on a calendar is one birthday.
        let plain = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
        let loud: HashSet<(String, String)> = v.iter().filter(|e| !e.quiet).map(|e| (e.day.clone(), plain(&e.title))).collect();
        let mut v = v;
        v.retain(|e| !e.quiet || !loud.contains(&(e.day.clone(), plain(&e.title))));
        if v != self.events {
            self.events = v;
        }
        cx.notify();
    }

    /// Show or hide one calendar, here only.
    pub fn flip_cal(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.lay.cals_off.iter().any(|c| c == key) {
            self.lay.cals_off.retain(|c| c != key);
        } else {
            self.lay.cals_off.push(key.into());
        }
        self.lay.save();
        self.sift(cx);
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
            let hidden = if !self.lay.sifted() { "" } else { ". Hidden categories stay hidden" };
            self.say(if n.len() == 1 { format!("Added{hidden}") } else { format!("Added {}{hidden}", n.len()) }, cx);
        }
    }

    // ---- moving the cursor ------------------------------------------------------------

    pub fn list(&self, ctype: &str, cid: &str) -> Vec<String> {
        let mut v = self.whole_list(ctype, cid);
        let folds = folds(ctype, cid) && !(self.lay.done && self.lay.done_open.iter().any(|d| *d == format!("{ctype}:{cid}")));
        v.retain(|i| self.lit(i) && !(folds && self.b.item(i).is_some_and(|i| !i.open())));
        if self::folds(ctype, cid) {
            // Drawn under the rest, so walked after the rest.
            let parts = ctype == DAY && self.view == View::Board;
            v.sort_by_key(|i| self.b.item(i).map(|i| (!i.open(), if parts { self.day_part(i) } else { 0 })));
        }
        v
    }

    /// How many finished tasks a list has, folded away or not.
    pub fn done_in(&self, ctype: &str, cid: &str) -> usize {
        if !folds(ctype, cid) || !self.lay.done { 0 } else { self.whole_list(ctype, cid).iter().filter(|i| self.lit(i) && self.b.item(i).is_some_and(|i| !i.open())).count() }
    }

    fn whole_list(&self, ctype: &str, cid: &str) -> Vec<String> {
        match ctype {
            STAGE => self.b.column(cid, &self.today).iter().map(|i| i.id.clone()).collect(),
            QUAD => self.b.quadrant(cid.parse().unwrap_or(0)).iter().map(|i| i.id.clone()).collect(),
            SHELF => self.shelf(cid).iter().map(|i| i.id.clone()).chain(self.shelf_files(cid).iter().map(|f| format!("file:{}", f.path))).collect(),
            SPACE => self.space_ids(),
            CAT => self.space_side(cid),
            DAY => self.b.cards(ctype, cid).iter().map(|p| p.item_id.clone()).collect(),
            // A day is a record, so it keeps what was finished. Lists are for what is left.
            _ => {
                let recent = tdx_core::store::now_ms() - 12 * 3_600_000;
                let mut v: Vec<String> = self.b.cards(ctype, cid).iter().filter(|p| self.b.items[&p.item_id].closed_at.is_none_or(|t| t > recent)).map(|p| p.item_id.clone()).collect();
                if ctype == TRAY {
                    self.order_inbox(&mut v);
                }
                v
            }
        }
    }

    pub fn shelf(&self, seg: &str) -> Vec<&Item> {
        if seg == "ai" {
            // Everything ever saved, finished or not.
            let mut v: Vec<&Item> = self.b.items.values().filter(|i| i.kind == "doc" && i.parent_id.is_none()).collect();
            v.sort_by_key(|i| std::cmp::Reverse(i.created_at));
            return v;
        }
        let mut v: Vec<&Item> = self.b.items.values().filter(|i| ["doc", "research", "idea", "note"].contains(&i.kind.as_str()) && i.open() && i.parent_id.is_none()).collect();
        let rank = |i: &Item| ["doc", "research", "idea", "note"].iter().position(|k| *k == i.kind).unwrap_or(9);
        v.sort_by_key(|i| (rank(i), i.read_at.is_some(), std::cmp::Reverse(i.created_at)));
        v
    }

    /// Answers kept in the vault's folder, newest first.
    pub fn shelf_files(&self, seg: &str) -> Vec<&File> {
        let mut v: Vec<&File> = self.files.iter().filter(|f| f.path.ends_with(".md") && match seg {
            "ai" => f.path.starts_with("Library/AI/"),
            _ => false,
        }).collect();
        v.sort_by_key(|f| std::cmp::Reverse(f.mtime));
        v
    }

    pub fn read_leaf(&mut self) {
        let path = self.doc.as_deref().and_then(|d| d.strip_prefix("file:")).map(String::from);
        self.leaf = path.zip(self.vault.as_ref()).and_then(|(p, v)| {
            let t = v.read(&p).ok()?;
            let shut = v.private(&p, &t) && !self.n.open;
            Some((p, (!shut).then(|| tdx_core::vault::to_markdown(&self.files, &t))))
        });
    }

    pub fn select(&mut self, ctype: &str, cid: &str, mut item: Option<String>, cx: &mut Context<Self>) {
        if ctype == SHELF {
            self.seg = cid.into();
            self.doc = item.clone();
            self.read_leaf();
            // A file is not an item, so nothing meant for tasks can act on it.
            item = item.filter(|i| !i.starts_with("file:"));
            self.doc_raw = item.as_ref().and_then(|i| self.said(i));
        }
        if ctype == TRAY {
            self.tray = cid.into();
        }
        self.cur = Cur { ctype: ctype.into(), cid: cid.into(), item };
        self.sp.art.sel = None;
        self.tree = None;
        if ctype == DAY {
            if self.view == View::Month {
                self.month_to(cid);
            } else {
                self.reveal_day(cx);
            }
        }
        cx.notify();
    }

    /// The words an item was made from, if it was spoken or pasted.
    fn said(&self, id: &str) -> Option<String> {
        self.store.conn.query_row("SELECT text FROM capture WHERE id=(SELECT capture_id FROM item WHERE id=?1)", [id], |r| r.get(0)).ok()
    }

    pub fn day_index(&self, d: &str) -> i64 {
        late_days(&self.today, d)
    }

    pub fn day_at(&self, i: i64) -> String {
        self.today.parse::<NaiveDate>().map(|d| (d + Days::days(i)).to_string()).unwrap_or_default()
    }

    pub fn scroll_to(&mut self, x: f32, cx: &mut Context<Self>) {
        if (x - self.scroll_x).abs() > 1. {
            // The view lands at once; the drawing slides the last few pixels into place.
            let d = (x - self.scroll_x).signum() * self.lay.day_w.min((x - self.scroll_x).abs());
            self.scroll_x = x;
            self.glide = Some((Instant::now(), d));
            cx.notify();
        }
    }

    fn reveal_day(&mut self, cx: &mut Context<Self>) {
        let x = self.day_index(&self.cur.cid) as f32 * self.lay.day_w;
        let w = f32::from(self.body.get().size.width);
        if w < 1. {
            // Never drawn yet: nothing to scroll in.
            self.scroll_x = x - 8.;
        } else if x < self.scroll_x {
            self.scroll_to(x - 8., cx);
        } else if x + self.lay.day_w > self.scroll_x + w {
            self.scroll_to(x + self.lay.day_w - w + 8., cx);
        }
    }

    /// Containers left to right, for the area the cursor is in.
    fn siblings(&self) -> Vec<String> {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect();
        match self.cur.ctype.as_str() {
            STAGE => s(&["later", "next", "doing", "waiting", "done"]),
            QUAD => s(&["0", "1", "2", "3"]),
            LIST => self.b.lists.iter().map(|l| l.id.clone()).collect(),
            SHELF => s(&["", "ai"]),
            TRAY => self.b.trays.iter().map(|t| t.id.clone()).collect(),
            _ => vec![self.cur.cid.clone()],
        }
    }

    /// Whether the sidebar is open here. Notes keeps its own answer.
    pub fn side(&self) -> bool {
        match self.view {
            View::Notes => self.lay.side_notes,
            View::Space => !self.lay.space_side.is_empty(),
            _ => self.lay.sidebar,
        }
    }

    /// The handle of one scrolling list. `at` is which of its children is selected, if any.
    pub fn track(&self, key: &str, at: Option<usize>) -> ScrollHandle {
        let h = self.scrolls.borrow_mut().entry(key.into()).or_default().clone();
        if let Some(i) = at.filter(|_| self.follow.get() > 0) {
            // The first one shows the very top, padding and all.
            if i == 0 { h.set_offset(Point::default()) } else { h.scroll_to_item(i) }
        }
        h
    }

    /// What j and k walk: a list in the order it is drawn.
    fn walk(&self, ctype: &str, cid: &str) -> Vec<String> {
        if ctype != DAY || self.view != View::Month {
            return self.list(ctype, cid);
        }
        if self.month_open.as_deref() == Some(cid) {
            return self.list(ctype, cid).into_iter().filter(|i| self.b.placed(i, DAY).is_none_or(|p| p.span < 2)).collect();
        }
        self.month_ids(cid)
    }

    fn step(&mut self, dx: i64, dy: i64, cx: &mut Context<Self>) {
        if self.view == View::Month {
            self.spill.set(Some(false));
        }
        let here = self.walk(&self.cur.ctype, &self.cur.cid);
        let at = if self.cur.ctype == SHELF { self.doc.as_ref() } else { self.cur.item.as_ref() }.and_then(|i| here.iter().position(|x| x == i));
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
        if self.month_open.as_ref().is_some_and(|o| *o != c) {
            self.month_open = None;
        }
        let there = self.walk(&t, &c);
        let i = at.unwrap_or(0).min(there.len().saturating_sub(1));
        self.select(&t, &c, there.get(i).cloned(), cx);
    }

    fn region(&mut self, cx: &mut Context<Self>) {
        let mut areas: Vec<(&str, String)> = vec![match self.view {
            View::Space => (SPACE, String::new()),
            View::Board | View::Month | View::Notes | View::Vault => (DAY, self.today.clone()),
            View::Kanban => (STAGE, "next".into()),
            View::Matrix => (QUAD, "0".into()),
            View::Shelf => (SHELF, self.seg.clone()),
        }];
        let space = self.view == View::Space;
        if space && !self.lay.space_side.is_empty() {
            areas.push((CAT, self.lay.space_side.clone()));
        }
        if !space && self.lay.shown(Panel::Lists) {
            areas.push((IMPORTANT, String::new()));
        }
        if self.lay.shown(Panel::Inbox) {
            areas.push((TRAY, self.tray.clone()));
        }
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
        if self.view == View::Vault {
            self.lock_vault(cx);
            self.unpark();
        }
        if v == View::Vault {
            self.park();
        }
        let order = self.order();
        let i = |v: View| order.iter().position(|i| VIEWS[*i].view == v).unwrap_or(VIEWS.len()) as f32;
        self.slide = Some((Instant::now(), if i(v) > i(self.view) { 40. } else { -40. }));
        self.view = v;
        self.motion.borrow_mut().clear();
        self.leave_note(cx);
        let day = if self.cur.ctype == DAY { self.cur.cid.clone() } else { self.today.clone() };
        let (t, c) = match v {
            View::Space => (SPACE, String::new()),
            View::Board | View::Month => (DAY, day),
            View::Notes | View::Vault => {
                self.enter_files(v);
                return cx.notify();
            }
            View::Kanban => (STAGE, if self.b.column("doing", &self.today).is_empty() { "next".into() } else { "doing".to_string() }),
            View::Matrix => (QUAD, "0".into()),
            View::Shelf => (SHELF, self.seg.clone()),
        };
        // Keep the same card under the cursor if the new view shows it here.
        let l = self.list(t, &c);
        let item = self.cur.item.clone().filter(|x| l.contains(x)).or(l.first().cloned());
        self.select(t, &c, item, cx);
    }

    // ---- commands -----------------------------------------------------------------------

    pub fn on_run(&mut self, r: &Run, window: &mut Window, cx: &mut Context<Self>) {
        self.run(&r.0, window, cx);
    }

    /// The task a command is about: the open one, else the selected one if it can be seen.
    pub fn aimed(&self) -> Option<String> {
        let seen = !matches!(self.view, View::Notes | View::Vault) || match self.cur.ctype.as_str() {
            TRAY => self.lay.shown(Panel::Inbox),
            LIST | IMPORTANT => self.lay.shown(Panel::Lists),
            _ => false,
        };
        self.detail.as_ref().map(|d| d.id.clone()).or_else(|| self.cur.item.clone().filter(|_| seen))
    }

    pub fn run(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.follow.set(3);
        if cmd == "recent" || cmd == "recent-back" {
            return self.switch_step(if cmd == "recent" { 1 } else { -1 }, window, cx);
        }
        if cmd == "vault" {
            return self.vault_key(window, cx);
        }
        // Settings cover everything: a letter must not act on a task nobody can see, and
        // going somewhere closes them.
        if self.settings.is_some() && !["settings", "tabs", "help", "changelog", "reset-layout", "sync"].contains(&cmd) {
            let group = keys::KEYS.iter().find(|k| k.0 == cmd).map_or("", |k| k.3);
            if matches!(group, "Task" | "Move") || ["down", "up", "left", "right", "first", "last", "region", "undo", "redo", "paste"].contains(&cmd) {
                return;
            }
            self.close_settings(cx);
        }
        if self.view == View::Vault && self.run_vault(cmd, window, cx) {
            return;
        }
        if cmd == "space-write" {
            return self.space_write(window, cx);
        }
        if cmd.starts_with("zoom-") && self.zoom_panel(cmd, window, cx) {
            return;
        }
        if self.run_space(cmd, window, cx) {
            return;
        }
        if self.run_tree(cmd, window, cx) || self.run_list(cmd, window, cx) || self.run_file(cmd, window, cx) || self.run_menu(cmd, window, cx) {
            return;
        }
        let item = self.aimed();
        let it = item.as_ref().and_then(|i| self.b.item(i)).cloned();
        match cmd {
            // Reaching for the text of a note that is being read: vim's i, a and o, and Enter.
            "new" | "rename" | "sub" | "open" if item.is_none() && self.view == View::Notes && !self.on_canvas() && self.n.note.as_ref().is_some_and(|n| n.page.is_none()) => return self.write_note(cmd, window, cx),
            // With no list on screen to write in.
            "new" if self.view == View::Notes && item.is_none() => return self.run("new-inbox", window, cx),
            // In Notes it finds notes; pressed again it finds everything, with the same words.
            "palette" | "commands" => {
                let notes = self.view == View::Notes;
                let was = self.pal.take().map(|p| p.kind).filter(|k| matches!(k, Pal::Commands | Pal::Files));
                let words = was.as_ref().map(|_| self.input.read(cx).value().to_string());
                let files = cmd == "palette" && match was { Some(Pal::Files) => false, Some(_) => notes, None => notes };
                self.open_pal(if files { Pal::Files } else { Pal::Commands }, None, window, cx);
                if let Some(w) = words {
                    self.input.update(cx, |i, cx| i.set_value(w, window, cx));
                    self.find_again(cx);
                }
                return;
            }
            "new" => {
                let (ctype, cid) = (self.cur.ctype.clone(), self.cur.cid.clone());
                self.add_part = item.as_ref().and_then(|i| self.b.item(i)).filter(|_| ctype == DAY && self.view == View::Board).map_or(0, |i| self.day_part(i));
                return self.begin(Edit::Add { ctype, cid }, "", window, cx);
            }
            "new-inbox" if self.view == View::Notes => return self.run("new-note", window, cx),
            "new-inbox" => {
                self.lay.show(Panel::Inbox);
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
                if self.view == View::Month {
                    let d = self.today.clone();
                    return self.select(DAY, &d, None, cx);
                }
                self.set_view(View::Board, cx);
                self.scroll_to(-8., cx);
                let (d, i) = (self.today.clone(), self.list(DAY, &self.today).first().cloned());
                return self.select(DAY, &d, i, cx);
            }
            "week-back" | "week-on" if self.view == View::Month => return self.month_step(if cmd == "week-on" { 1 } else { -1 }, cx),
            "week-back" | "week-on" => {
                let d = if cmd == "week-on" { 7. } else { -7. };
                return self.scroll_to(self.scroll_x + d * self.lay.day_w, cx);
            }
            "toggle-parts" => {
                self.lay.parts = !self.lay.parts;
                self.lay.save();
                return cx.notify();
            }
            "toggle-done" => {
                self.lay.done = !self.lay.done;
                self.lay.save();
                return cx.notify();
            }
            "view-next" | "view-prev" => {
                // Stepping along never opens the Vault.
                let v: Vec<usize> = self.shown_tabs().into_iter().filter(|i| VIEWS[*i].view != View::Vault).collect();
                let (i, n) = (v.iter().position(|i| VIEWS[*i].view == self.view).unwrap_or(0), v.len().max(1));
                if v.is_empty() {
                    return;
                }
                return self.set_view(VIEWS[v[if cmd == "view-next" { (i + 1) % n } else { (i + n - 1) % n }]].view, cx);
            }
            v if v.starts_with("view-") => {
                if let Some(t) = v[5..].parse::<usize>().ok().and_then(|i| self.order().get(i).map(|i| &VIEWS[*i])) {
                    if t.view == View::Vault {
                        // The same door as the shortcut, fingerprint and all.
                        return if self.view == View::Vault { self.close_settings(cx); } else { self.vault_key(window, cx) };
                    }
                    window.focus(&self.focus, cx);
                    self.set_view(t.view, cx);
                }
                return;
            }
            "pad" => {
                self.lay.show(Panel::Pad);
                self.lay.save();
                self.pad.update(cx, |p, cx| p.focus(window, cx));
                return cx.notify();
            }
            "toggle-pad" | "toggle-inbox" | "toggle-lists" => {
                let p = match cmd {
                    "toggle-pad" => Panel::Pad,
                    "toggle-inbox" => Panel::Inbox,
                    _ => Panel::Lists,
                };
                if self.lay.shown(p) { self.lay.hide(p) } else { self.lay.show(p) }
                self.lay.save();
                window.focus(&self.focus, cx);
                return cx.notify();
            }
            "reset-layout" => {
                // Only where things are: what is chosen elsewhere stays chosen.
                let d = Layout::default();
                self.lay = Layout { left: d.left, right: d.right, bottom: d.bottom, left_w: d.left_w, right_w: d.right_w, bottom_h: d.bottom_h, split: d.split, side_w: d.side_w, agent_w: d.agent_w, day_w: d.day_w, ..self.lay.clone() };
                self.lay.save();
                return cx.notify();
            }
            "sidebar" => {
                let s = if self.view == View::Notes { &mut self.lay.side_notes } else { &mut self.lay.sidebar };
                *s = !*s;
                self.lay.save();
                if self.tree.is_some() {
                    self.tree_leave(window, cx);
                }
                return cx.notify();
            }
            "agent" | "pi" => {
                self.lay.agent = !self.lay.agent;
                self.lay.save();
                if self.lay.agent {
                    self.wake_mind(cx);
                    self.pi_input.update(cx, |p, cx| p.focus(window, cx));
                } else {
                    window.focus(&self.focus, cx);
                }
                return cx.notify();
            }
            "ask" => {
                self.lay.agent = true;
                self.wake_mind(cx);
                self.pi_input.update(cx, |p, cx| p.focus(window, cx));
                return cx.notify();
            }
            "agent-model" | "agent-effort" => {
                self.lay.agent = true;
                self.ask_models(cx);
                let h = self.lay.hermes;
                return self.open_pal(if cmd == "agent-model" { Pal::Model(h) } else { Pal::Effort(h) }, None, window, cx);
            }
            "folder" => {
                let d = self.folder();
                return self.open_pal(Pal::Folder(d), None, window, cx);
            }
            "files" => return self.open_pal(Pal::Files, None, window, cx),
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
            "help" => return self.open_settings(crate::settings::Page::Shortcuts, window, cx),
            "tabs" => return self.open_settings(crate::settings::Page::Tabs, window, cx),
            "settings" => return self.open_settings(crate::settings::Page::General, window, cx),
            "changelog" => return self.open_settings(crate::settings::Page::Changelog, window, cx),
            "sweep" => return self.start_sweep(window, cx),
            "zoom-in" | "zoom-out" | "zoom-fit" if self.view == View::Board => {
                let w = match cmd {
                    "zoom-in" => self.lay.day_w * 1.2,
                    "zoom-out" => self.lay.day_w / 1.2,
                    _ => 230.,
                };
                let mid = f32::from(self.body.get().size.width) / 2.;
                return self.zoom(w, mid, cx);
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
            "open" if self.view == View::Shelf && self.cur.ctype == SHELF && self.leaf.is_some() => {
                let p = self.leaf.as_ref().unwrap().0.clone();
                return self.open_file(&p, window, cx);
            }
            "research" => {
                self.seg = String::new();
                self.set_view(View::Shelf, cx);
                return self.begin(Edit::Add { ctype: SHELF.into(), cid: "research".into() }, "", window, cx);
            }
            "timer" if it.is_none() || self.b.running.is_some() && item.as_ref() == self.b.running.as_ref().map(|r| &r.0) => {
                if let Some(Some(id)) = self.act(cx, |s| s.stop_timer()) {
                    let m = format!("Stopped at {}", clock(self.b.focus_ms(&id)));
                    self.tap(Tap::Land);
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
            "category" => self.open_pal(Pal::Category(id), None, window, cx),
            "icon" => self.open_pal(Pal::Icon(id), None, window, cx),
            "make-note" => self.note_from(&id, window, cx),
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
                self.say(if it.private { "Agents and TickTick can see it again" } else { "Hidden from agents and TickTick" }, cx);
            }
            "float" => {
                if let Some(p) = self.b.placed(&id, DAY).cloned() {
                    let y = if self.day_part(&it) > 0 { crate::board::PART_HEAD as f64 + 4. } else { self.clear_y(&p.cid) as f64 };
                    let r = if p.free { None } else { Some((0.03, y, if p.w > 0.2 { p.w } else { 0.86 }, it.size.unwrap_or(70.))) };
                    self.act(cx, |s| s.set_free(&id, &p.cid, r));
                }
            }
            "bigger" | "smaller" => self.resize_step(&id, cmd == "bigger", cx),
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
                            self.drop_card(&Card { item: id.clone(), ctype: ct.clone(), cid: cc, title: String::new(), w: 0.9, h: 40. }, &ct, &to, None, cx);
                            self.select(&ct, &to, Some(id), cx);
                        }
                    }
                    _ => {}
                }
            }
            "move-up" | "move-down" => {
                if ct == TRAY && self.sorted_inbox(cx) {
                    return;
                }
                let l = self.list(&ct, &cc);
                let Some(i) = l.iter().position(|x| *x == id) else { return };
                // At the edge of a part of the day it goes on into the next one.
                if ct == DAY && self.view == View::Board && self.lay.parts {
                    let (p, down) = (self.day_part(&it), cmd == "move-down");
                    let next = if down { l.get(i + 1) } else { i.checked_sub(1).and_then(|i| l.get(i)) }.and_then(|n| self.b.item(n)).filter(|n| n.open()).map(|n| self.day_part(n));
                    if next != Some(p) {
                        if if down { p < 3 } else { p > 0 } {
                            let to = if down { p + 1 } else { p - 1 };
                            self.act(cx, |s| s.set_part(&id, to));
                        }
                        return;
                    }
                }
                let before = if cmd == "move-up" { if i == 0 { return } else { l.get(i - 1) } } else { if i + 1 >= l.len() { return } else { l.get(i + 2) } }.cloned();
                self.drop_card(&Card { item: id, ctype: ct.clone(), cid: cc.clone(), title: String::new(), w: 0.9, h: 40. }, &ct, &cc, before.as_deref(), cx);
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
        self.tap(Tap::Land);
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
        if ctype == TRAY && c.ctype == TRAY && c.cid == cid && self.sorted_inbox(cx) {
            return;
        }
        if c.ctype == crate::space::SUB {
            // Out of the card it was in, and there, in one step.
            let day = self.today.clone();
            let done = match ctype {
                TRAY => self.act(cx, |s| s.batch("move", |s| {
                    s.pull_out(&c.item)?;
                    s.place(&c.item, TRAY, cid, before)
                })),
                CAT if cid == crate::space::SOON => self.act(cx, |s| s.batch("move", |s| {
                    s.pull_out(&c.item)?;
                    s.schedule(&c.item, Some(&day), None, None)
                })),
                CAT => self.act(cx, |s| s.batch("category", |s| {
                    s.pull_out(&c.item)?;
                    s.set_category(&c.item, Some(cid).filter(|c| *c != "none"))
                })),
                _ => self.act(cx, |s| s.pull_out(&c.item)),
            };
            if done.is_none() || ctype == TRAY || ctype == CAT {
                return;
            }
        }
        match ctype {
            STAGE => {
                self.act(cx, |s| s.set_stage(&c.item, cid, before));
            }
            CAT if cid == crate::space::SOON => {
                let d = self.today.clone();
                self.act(cx, |s| s.batch("move", |s| {
                    s.space_out(&c.item)?;
                    s.schedule(&c.item, Some(&d), None, None)
                }));
            }
            CAT => {
                self.act(cx, |s| s.batch("category", |s| {
                    if c.ctype == SPACE {
                        s.space_out(&c.item)?;
                    }
                    s.set_category(&c.item, Some(cid).filter(|c| *c != "none"))
                }));
            }
            TRAY if c.ctype == SPACE => {
                self.act(cx, |s| s.batch("move", |s| {
                    s.space_out(&c.item)?;
                    s.place(&c.item, TRAY, cid, before)
                }));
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
        // A field nobody draws would swallow every key. Two frames on, it must be on screen.
        cx.on_next_frame(window, |_, window, cx| cx.on_next_frame(window, |t, window, cx| t.homeless(window, cx)));
        cx.notify();
    }

    /// The field has no place in this view: open the task, or write in the inbox instead.
    fn homeless(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.is_none() || !self.input.read(cx).focus_handle(cx).is_focused(window) || self.focus.contains_focused(window, cx) {
            return;
        }
        let text = self.input.read(cx).value().to_string();
        window.focus(&self.focus, cx);
        match self.edit.take() {
            Some(Edit::Rename(id)) if self.detail.is_none() => self.open(&id, window, cx),
            Some(Edit::Sub(id)) if self.detail.is_none() => {
                self.open(&id, window, cx);
                self.begin(Edit::Sub(id), &text, window, cx);
            }
            Some(Edit::Add { ctype, .. }) if ctype != TRAY => {
                self.lay.show(Panel::Inbox);
                self.begin(Edit::Add { ctype: TRAY.into(), cid: INBOX.into() }, &text, window, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Enter saves. After adding, the field stays open for the next one (empty Enter ends).
    fn commit_edit(&mut self, _shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.edit.take() else { return };
        self.follow.set(3);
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
            Edit::File(p) => self.rename_file(p, &v, window, cx),
            Edit::Cell(p, f) => self.commit_cell(p, f, &v, cx),
            Edit::List { t, id, .. } => self.list_named(t, id, &v, cx),
            Edit::Record => {
                self.commit_record(&v, cx);
                again = Some(e.clone());
            }
            Edit::Rename(id) => {
                self.act(cx, |s| s.edit(id, "rename", &[("title", json!(v))]));
            }
            Edit::Sub(p) => {
                // "draft tomorrow" has a day, as it would anywhere else.
                let d = parse::parse(&v, now_local());
                let title = if d.title.is_empty() { &v } else { &d.title };
                self.act(cx, |s| {
                    s.batch("add subtask", |s| {
                        let id = s.add_child(p, title)?;
                        if let Some(day) = d.date.filter(|_| !d.title.is_empty()) {
                            s.schedule(&id, Some(&day.to_string()), d.time.as_deref(), d.daypart.as_deref())?;
                        }
                        Ok(())
                    })
                });
                again = Some(e.clone());
            }
            Edit::Add { ctype, cid } => {
                let p = parse::parse(&v, now_local());
                let (ctype, cid) = (ctype.clone(), cid.clone());
                let today = self.today.clone();
                let part = PARTS.get(self.add_part).copied().filter(|n| !n.is_empty() && p.time.is_none());
                let id = self.act(cx, |s| {
                    s.batch("add", |s| {
                        if p.title.is_empty() {
                            bail!("that is only a date; what is the task?");
                        }
                        let kind = if ctype == SHELF { cid.as_str() } else { "task" };
                        let id = s.add(if kind.is_empty() { "note" } else { kind }, &p, "app")?;
                        match ctype.as_str() {
                            // A date typed into the text beats the column it was typed in.
                            DAY if p.date.is_none() => s.schedule(&id, Some(&cid), p.time.as_deref(), p.daypart.as_deref().or(part))?,
                            CAT if cid == crate::space::SOON => if p.date.is_none() { s.schedule(&id, Some(&today), p.time.as_deref(), p.daypart.as_deref())? },
                            CAT => s.set_category(&id, Some(cid.as_str()).filter(|c| *c != "none"))?,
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
                    // A date in the words takes it out of sight, so say where it went.
                    if let Some(d) = p.date.map(|d| d.to_string()).filter(|d| ctype != DAY || *d != cid) {
                        self.say(format!("“{}” is on {}", p.title, short_date(&d, &self.today)), cx);
                    }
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
        if self.pal.is_none() && self.edit.is_none() && self.settings.is_none() && self.tree_on(window) {
            return self.tree_leave(window, cx);
        }
        if self.pal.take().is_some() || self.edit.take().is_some() || self.close_settings(cx) || self.sweep.take().is_some() || self.note_escape(window, cx) {
        } else if self.detail.is_some() && !self.pi_input.read(cx).focus_handle(cx).is_focused(window) {
            self.close_detail(window, cx);
        } else if self.view == View::Vault && !self.v.open() {
            return self.vault_key(window, cx);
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
        self.detail = Some(Detail { id: id.into(), title, body, reading: !i.body.is_empty(), dirty: false, since: self.began(id), raw: self.said(id) });
        self.slide = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn began(&self, id: &str) -> Option<i64> {
        self.store.conn.query_row("SELECT at FROM stage_log WHERE item_id=?1 AND stage='doing' AND deleted_at IS NULL ORDER BY at LIMIT 1", [id], |r| r.get(0)).ok()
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
            Pal::Category(_) => "What is it about?",
            Pal::Icon(_) => "Icon",
            Pal::Files => "Find a note, or words inside one",
            Pal::Folder(_) => "Type to narrow, ↵ opens, ⌫ goes up",
            Pal::Model(_) => "Which model? Prices are for a million tokens",
            Pal::Effort(_) => "How hard should it think?",
        };
        // The way up is listed first, but it is not what ↵ should mean.
        let sel = matches!(&kind, Pal::Folder(d) if !d.is_empty()) as usize;
        self.pal = Some(Palette { kind, sel, at });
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
    pub fn clear_y(&self, day: &str) -> f32 {
        crate::board::HEAD + self.b.cards(DAY, day).len() as f32 * 40. + 16.
    }

    pub fn paste(&mut self, cx: &mut Context<Self>) {
        // A test run pastes a picture from a file, and leaves the real clipboard alone.
        #[cfg(feature = "driver")]
        let clip = std::env::var("BEDROQ_CLIP").ok().and_then(|p| std::fs::read(p).ok()).map(|b| ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, b)));
        #[cfg(not(feature = "driver"))]
        let clip: Option<ClipboardItem> = None;
        let Some(c) = clip.or_else(|| cx.read_from_clipboard()) else { return };
        if self.on_canvas() && self.paste_canvas(&c, cx) {
            return;
        }
        if self.view == View::Space && self.detail.is_none() {
            return self.paste_space(&c, cx);
        }
        for e in c.entries() {
            match e {
                ClipboardEntry::Image(i) => {
                    let day = if self.cur.ctype == DAY { self.cur.cid.clone() } else { self.today.clone() };
                    let bytes = i.bytes().to_vec();
                    let y = self.clear_y(&day);
                    return self.add_image(&bytes, "Pasted image", &day, 0.04, y, false, cx);
                }
                ClipboardEntry::ExternalPaths(p) => {
                    let (paths, day) = (p.paths().to_vec(), self.today.clone());
                    let y = self.clear_y(&day);
                    return self.add_files(paths, &day, 0.04, y, false, cx);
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
                    t.add_files(paths, &day, 0.04, 60., false, cx)
                })
                .ok();
            }
        })
        .detach();
    }

    pub fn add_files(&mut self, paths: Vec<PathBuf>, day: &str, x: f32, y: f32, by_hand: bool, cx: &mut Context<Self>) {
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
                        self.add_image(&b, &name, day, x + n as f32 * 0.1, y + n as f32 * 24., by_hand, cx)
                    }
                    Err(e) => self.say(e.to_string(), cx),
                }
            }
        }
    }

    fn add_image(&mut self, bytes: &[u8], title: &str, day: &str, x: f32, y: f32, by_hand: bool, cx: &mut Context<Self>) {
        let ratio = imagesize::blob_size(bytes).map_or(0.75, |s| s.height as f64 / s.width.max(1) as f64);
        let w = 0.86f64;
        let h = w * self.lay.day_w as f64 * ratio;
        let title = title.to_string();
        // Let go over the evening, it is for the evening.
        let part = if by_hand { self.part_at(y) } else { 0 };
        let y = self.rest_at(part, y);
        let id = self.act(cx, |s| {
            let name = reader::save_blob(bytes)?;
            s.batch("add image", |s| {
                let id = s.add("image", &parse::Parsed { title, ..Default::default() }, "app")?;
                s.edit(&id, "", &[("image", json!(name))])?;
                s.schedule(&id, Some(day), None, PARTS.get(part).copied().filter(|p| !p.is_empty()))?;
                s.set_free(&id, day, Some((x as f64, y as f64, w, h)))?;
                Ok(id)
            })
        });
        if let Some(id) = id {
            self.set_view(View::Board, cx);
            self.select(DAY, day, Some(id), cx);
        }
    }

    // ---- pi --------------------------------------------------------------------------------

    pub fn ask_pi(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let q = self.pi_input.read(cx).value().trim().to_string();
        if q.is_empty() {
            return;
        }
        self.pi_input.update(cx, |p, cx| p.set_value("", window, cx));
        if self.lay.hermes {
            self.ask_hermes(&q, cx);
        } else {
            let (_, text) = self.context(cx);
            self.pi.ask(&q, &text, self.pi_out.clone());
        }
        self.pi_scroll.scroll_to_bottom();
        cx.notify();
    }
}

/// Whether a list keeps its finished tasks apart. The Done column is nothing else, and what
/// is on the shelf is not done with.
fn folds(ctype: &str, cid: &str) -> bool {
    ctype != SHELF && !(ctype == STAGE && cid == "done")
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
            Store::open(&data_dir().join("tdx.db")).and_then(|mut s| {
                let r = hub.sync(&mut s)?;
                // Reels that arrived become notes here; a failure only waits for the next sync.
                if let Some(v) = tdx_core::vault::Vault::open()
                    && let Err(e) = tdx_core::reels::file(&s, &v)
                {
                    eprintln!("reels: {e:#}");
                }
                Ok(r)
            })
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
