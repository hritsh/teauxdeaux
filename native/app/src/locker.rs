//! The Vault: the blog, private notes, and the conversations around them. It is in no menu
//! and no search, opens by its shortcut and a fingerprint, and shuts when you leave it or
//! the app has been in the background for a minute. What is shown is only ever in memory.

use crate::{app::{*, View}, docview, mood::Mood, notes::SEALED, pix::{pix, tile}, theme::*};
use chrono::{Datelike, NaiveDate};
use gpui_kit::{component::{input::{Input, InputEvent, InputState, Textarea, TextareaState}, native_menu::NativeMenu}, prelude::FluentBuilder, *};
use std::{collections::{BTreeMap, HashSet}, sync::Arc, time::{Duration, Instant}};
use tdx_core::{chats::{self, Convo}, helper::Helper, mood::{self, TOLD}, reader, safe::{self, Entry, Safe, touch}, store::{Store, now_ms}, tumblr, vault};

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Part {
    #[default]
    Blog,
    Notes,
    Chats,
    Mood,
}

/// Something being added to a post.
struct Draft {
    post: String,
    ed: Entity<TextareaState>,
    /// The post's own words are being changed, not added to.
    own: bool,
}

pub struct Locker {
    pub safe: Option<Safe>,
    pub all: Vec<Entry>,
    pub part: Part,
    /// The post, note, conversation or month chosen, one for each part.
    pub at: [String; 4],
    tag: String,
    pub find: Entity<InputState>,
    pass: Entity<InputState>,
    again: Entity<InputState>,
    /// What the unlock page says: waiting, or what went wrong.
    note: String,
    busy: bool,
    pub syncing: bool,
    /// The app is in the background, so nothing private is drawn.
    veil: bool,
    away: Option<Instant>,
    /// Bumped by every lock, so a late answer to an unlock is dropped.
    turn: u64,
    draft: Option<Draft>,
    /// What was deleted since it was opened, for ⌘Z.
    gone: Vec<Entry>,
    /// What the search and the tag leave, in order.
    order: Vec<String>,
    pub feed: ListState,
    pub talk: ListState,
    /// Posts whose earlier versions are unfolded.
    old: HashSet<String>,
    /// An export read, waiting for conversations to be ticked.
    pub picks: Option<(Vec<Convo>, HashSet<String>)>,
    pub mood: Mood,
    /// A note to move in once it is open.
    pub take: Option<String>,
    back: View,
}

fn day(d: &str) -> Option<NaiveDate> {
    d.parse().ok()
}

fn date_of(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).unwrap_or_default().with_timezone(&chrono::Local).format("%-d %b %Y").to_string()
}

pub fn button(id: impl Into<ElementId>, s: impl Into<SharedString>, k: Ink) -> Stateful<Div> {
    div().id(id).px_2().h(px(24.)).flex().items_center().flex_none().border_1().border_color(k.ink).cursor_pointer().hover(|d| d.border_color(k.go)).child(chicago(s))
}

impl Locker {
    /// What is being added to a post.
    pub fn writing(&self) -> Option<Entity<TextareaState>> {
        self.draft.as_ref().map(|d| d.ed.clone())
    }

    pub fn new(window: &mut Window, cx: &mut Context<Tdx>) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
        let pass = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("Password"));
        let again = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("The same again"));
        cx.subscribe_in(&find, window, |t, _, e: &InputEvent, w, cx| match e {
            InputEvent::Change => t.refill(cx),
            InputEvent::PressEnter { .. } => w.focus(&t.focus, cx),
            _ => {}
        })
        .detach();
        for i in [&pass, &again] {
            cx.subscribe_in(i, window, |t, _, e: &InputEvent, w, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    t.password(w, cx);
                }
            })
            .detach();
        }
        let list = || ListState::new(0, ListAlignment::Top, px(900.));
        Self { safe: None, all: vec![], part: Part::Blog, at: Default::default(), tag: String::new(), find, pass, again, note: String::new(), busy: false, syncing: false, veil: false, away: None, turn: 0, draft: None, gone: vec![], order: vec![], feed: list(), talk: list(), old: HashSet::new(), picks: None, mood: Mood::default(), take: None, back: View::Board }
    }

    pub fn open(&self) -> bool {
        self.safe.is_some()
    }

    fn entry(&self, id: &str) -> Option<&Entry> {
        self.all.iter().find(|e| e.id == id)
    }
}

impl Tdx {
    // ---- opening and shutting ----------------------------------------------------------------

    /// The shortcut: in, or back out to where you were.
    pub fn vault_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_settings(cx);
        if self.view == View::Vault {
            let b = self.v.back;
            window.focus(&self.focus, cx);
            return self.set_view(b, cx);
        }
        self.save_note(window, cx);
        self.v.back = self.view;
        window.focus(&self.focus, cx);
        self.detail = None;
        self.set_view(View::Vault, cx);
        self.v.veil = false;
        self.v.note.clear();
        for i in [self.v.pass.clone(), self.v.again.clone()] {
            i.update(cx, |i, cx| i.set_value("", window, cx));
        }
        if touch::ready() && safe::exists(&self.store) {
            self.finger(cx);
        } else {
            self.v.pass.update(cx, |p, cx| p.focus(window, cx));
        }
    }

    fn finger(&mut self, cx: &mut Context<Self>) {
        if self.v.busy {
            return;
        }
        self.v.busy = true;
        self.v.note = "Touch the sensor".into();
        let turn = self.v.turn;
        cx.spawn(async move |t, cx| {
            let r = cx.background_executor().spawn(async { Helper::start().ok_or(anyhow::anyhow!("the helper is missing from the app")).and_then(|mut h| touch::open(&mut h, "open your Vault")) }).await;
            t.update(cx, |t, cx| {
                t.v.busy = false;
                if t.v.turn != turn || t.view != View::Vault {
                    return cx.notify();
                }
                match r.and_then(|k| Safe::with_key(&t.store, &k)) {
                    Ok(s) => t.opened(s, cx),
                    Err(e) => t.v.note = match e.to_string().as_str() { "cancelled" => "Use the password, or try the sensor again".into(), e => format!("{e}. The password works too.") },
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Enter on the password page: open the vault, or make it.
    fn password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.v.busy || self.v.open() {
            return;
        }
        let (p, q) = (self.v.pass.read(cx).value().to_string(), self.v.again.read(cx).value().to_string());
        let fresh = !safe::exists(&self.store);
        if fresh && p.chars().count() < 8 {
            self.v.note = "At least eight characters. A few words you will remember is best.".into();
            return cx.notify();
        }
        if fresh && p != q {
            self.v.note = if q.is_empty() { "Type it once more below.".into() } else { "The two are not the same.".into() };
            self.v.again.update(cx, |p, cx| p.focus(window, cx));
            return cx.notify();
        }
        self.v.busy = true;
        self.v.note = "Opening…".into();
        let (turn, path) = (self.v.turn, self.store.path.clone());
        cx.spawn_in(window, async move |t, cx| {
            // Stretching the password takes a moment on purpose.
            let r = cx
                .background_executor()
                .spawn(async move {
                    let mut s = Store::open(&path)?;
                    let safe = if fresh { Safe::create(&mut s, &p)? } else { Safe::with_password(&s, &p)? };
                    // From now on a finger is enough on this Mac.
                    let touch = Helper::start().is_some_and(|mut h| touch::enrol(&mut h, &safe).is_ok());
                    anyhow::Ok((safe, touch))
                })
                .await;
            t.update_in(cx, |t, w, cx| {
                t.v.busy = false;
                for i in [t.v.pass.clone(), t.v.again.clone()] {
                    i.update(cx, |i, cx| i.set_value("", w, cx));
                }
                if t.v.turn != turn || t.view != View::Vault {
                    return cx.notify();
                }
                match r {
                    Ok((s, touch)) => {
                        w.focus(&t.focus, cx);
                        t.opened(s, cx);
                        if fresh {
                            t.say(if touch { "Your Vault is ready. Next time a finger opens it; the password is the spare." } else { "Your Vault is ready" }, cx);
                        }
                    }
                    Err(e) => t.v.note = e.to_string(),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn opened(&mut self, s: Safe, cx: &mut Context<Self>) {
        // What was dropped in while it was locked, and the slot for next time.
        let came = s.slot(&mut self.store).and_then(|_| s.collect(&mut self.store)).unwrap_or(0);
        if came > 0 {
            self.say(format!("{came} waiting outside {} now in Notes", if came == 1 { "is" } else { "are" }), cx);
        }
        self.v.safe = Some(s);
        self.v.note.clear();
        self.v.veil = false;
        if let Err(e) = self.reopen(cx) {
            self.lock_vault(cx);
            self.v.note = format!("Could not read it: {e:#}");
            return;
        }
        self.sync();
        if self.v.part == Part::Notes && !self.v.at[1].is_empty() {
            self.tx.try_send(Msg::Go(format!("sealed:{}", self.v.at[1]))).ok();
        }
        if let Some(p) = self.v.take.take() {
            self.move_in(&p, cx);
        }
        // Coming in asks Tumblr for new posts, at most every six hours.
        if now_ms() - tumblr::asked(&self.v.all) > 6 * 3_600_000 {
            self.posts(false, cx);
        }
        self.read_moods(cx);
    }

    /// Read everything again, newest first.
    pub fn reopen(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let Some(s) = &self.v.safe else { return Ok(()) };
        let mut all = s.all(&self.store)?;
        all.sort_by(|a, b| b.at.cmp(&a.at).then(b.id.cmp(&a.id)));
        let mut want = HashSet::new();
        for e in &all {
            for t in [&e.body].into_iter().chain(e.old.iter().map(|o| &o.1)) {
                want.extend(t.match_indices("(sealed:").filter_map(|(i, _)| t[i + 8..].split(')').next()).map(String::from));
            }
        }
        docview::keep_sealed(want, |id| {
            let b = s.pic(&self.store, id).ok()?;
            let f = match reader::sniff(&b)? { "png" => ImageFormat::Png, "webp" => ImageFormat::Webp, "gif" => ImageFormat::Gif, _ => ImageFormat::Jpeg };
            Some(Arc::new(Image::from_bytes(f, b.to_vec())))
        });
        self.v.all = all;
        let m = mood::marks(&self.v.all);
        // While it is reading, what is in hand is newer than what was saved.
        if self.v.mood.work.is_none() || self.v.mood.marks.is_empty() {
            self.v.mood.marks = m;
        }
        self.remood(cx);
        self.refill(cx);
        Ok(())
    }

    /// Other Macs' changes arrive with the ordinary sync.
    pub fn vault_synced(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = &self.v.safe {
            s.collect(&mut self.store).ok();
            self.reopen(cx).ok();
        }
    }

    pub fn lock_vault(&mut self, cx: &mut Context<Self>) {
        self.keep_draft(cx);
        self.keep_note(cx);
        if self.n.note.as_ref().is_some_and(|n| n.path.starts_with(SEALED)) {
            self.n.note = None;
        }
        docview::drop_sealed();
        let v = &mut self.v;
        v.turn += 1;
        v.safe = None;
        v.all.clear();
        v.gone.clear();
        // An export being gone through is kept, unseen, so sorting it can finish.
        v.mood = Mood { work: v.mood.work.take(), sort: v.mood.sort.take(), sorted: v.mood.sorted, from: v.mood.from, ..Default::default() };
        v.old.clear();
        v.tag.clear();
        v.at = Default::default();
        v.feed.reset(0);
        v.talk.reset(0);
        cx.notify();
    }

    /// In the background nothing is shown, and after a minute it is locked.
    pub fn vault_away(&mut self, away: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.view != View::Vault {
            return;
        }
        if !away {
            self.v.veil = false;
            if self.v.away.take().is_some_and(|t| t.elapsed() > Duration::from_secs(60)) {
                self.lock_vault(cx);
            }
            // The Touch ID sheet itself takes the window's focus for a moment.
            if !self.v.open() && !self.v.busy && self.v.note.is_empty() && touch::ready() {
                self.finger(cx);
            }
            return cx.notify();
        }
        if !self.v.open() {
            return;
        }
        self.keep_note(cx);
        self.v.veil = true;
        self.v.away = Some(Instant::now());
        cx.spawn_in(window, async move |t, cx| {
            cx.background_executor().timer(Duration::from_secs(61)).await;
            t.update(cx, |t, cx| {
                if t.v.away.is_some_and(|a| a.elapsed() > Duration::from_secs(60)) {
                    t.lock_vault(cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    // ---- contents ------------------------------------------------------------------------------

    fn kind(&self) -> &'static str {
        match self.v.part { Part::Blog => "post", Part::Notes => "note", Part::Chats => "chat", Part::Mood => "" }
    }

    /// What the list on the left shows.
    fn shown(&self, cx: &App) -> Vec<&Entry> {
        let q = self.v.find.read(cx).value().trim().to_lowercase();
        let kind = self.kind();
        let has = |t: &str| t.to_lowercase().contains(&q);
        self.v
            .all
            .iter()
            .filter(|e| e.kind == kind && (self.v.tag.is_empty() || kind != "post" || e.tags.contains(&self.v.tag)))
            .filter(|e| q.is_empty() || has(&e.title) || has(&e.body) || e.tags.iter().any(|t| has(t)) || e.talk.iter().any(|m| has(&m.text)) || self.v.all.iter().any(|a| a.kind == "add" && a.about == e.id && has(&a.body)))
            .collect()
    }

    /// What the arrow keys go through: the list on the left, or the months of the graph.
    fn ids(&self, cx: &App) -> Vec<String> {
        if self.v.part == Part::Mood { self.mood_months() } else { self.shown(cx).iter().map(|e| e.id.clone()).collect() }
    }

    pub fn refill(&mut self, cx: &mut Context<Self>) {
        let ids = self.ids(cx);
        let at = &mut self.v.at[self.v.part as usize];
        if !ids.contains(at) {
            *at = if self.v.part == Part::Mood { ids.last() } else { ids.first() }.cloned().unwrap_or_default();
        }
        if self.v.part == Part::Blog && self.v.mood.fill.is_none() {
            let top = self.v.feed.logical_scroll_top();
            self.v.feed.reset(ids.len());
            if top.item_ix < ids.len() {
                self.v.feed.scroll_to(top);
            }
        }
        if self.v.mood.fill.is_some() {
            self.restory(cx);
        }
        self.v.order = ids;
        self.fill_talk();
        cx.notify();
    }

    fn fill_talk(&mut self) {
        if self.v.part == Part::Chats {
            let n = self.v.entry(&self.v.at[2]).map_or(0, |e| e.talk.len());
            if self.v.talk.item_count() != n {
                self.v.talk.reset(n);
            }
        }
    }

    pub fn part(&mut self, p: Part, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_draft(cx);
        self.keep_note(cx);
        self.shut_fill(cx);
        self.v.part = p;
        window.focus(&self.focus, cx);
        self.refill(cx);
        if p == Part::Notes {
            let id = self.v.at[1].clone();
            self.pick(&id, window, cx);
        }
    }

    pub fn pick(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.v.at[self.v.part as usize] = id.into();
        match self.v.part {
            Part::Blog => {
                self.shut_fill(cx);
                self.v.at[0] = id.into();
                if let Some(i) = self.shown(cx).iter().position(|e| e.id == id) {
                    self.v.feed.scroll_to(ListOffset { item_ix: i, offset_in_item: px(0.) });
                }
            }
            Part::Notes => {
                if let Some(e) = self.v.entry(id).cloned() {
                    self.edit_text(&format!("{SEALED}{id}"), e.body, true, window, cx);
                    window.focus(&self.focus, cx);
                    // Notes started and never written in do not pile up.
                    let blank: Vec<String> = self.v.all.iter().filter(|e| e.kind == "note" && e.id != id && e.body.trim().is_empty() && e.title == "Untitled").map(|e| e.id.clone()).collect();
                    for b in blank {
                        if self.v.safe.as_ref().is_some_and(|s| s.delete(&mut self.store, &b).is_ok()) {
                            self.v.all.retain(|e| e.id != b);
                        }
                    }
                }
            }
            Part::Chats => {
                self.v.talk.reset(0);
                self.fill_talk();
            }
            Part::Mood => {}
        }
        cx.notify();
    }

    fn put_entry(&mut self, e: Entry, cx: &mut Context<Self>) -> bool {
        let Some(s) = &self.v.safe else { return false };
        match s.put(&mut self.store, &e) {
            Ok(()) => {
                match self.v.all.iter_mut().find(|x| x.id == e.id) {
                    Some(x) => *x = e,
                    None => self.v.all.insert(0, e),
                }
                self.sync();
                true
            }
            Err(e) => {
                self.say(format!("Could not save: {e}"), cx);
                false
            }
        }
    }

    /// Save the open private note. Its text goes nowhere but the encrypted store.
    pub fn keep_note(&mut self, cx: &mut Context<Self>) {
        let Some((id, text)) = self.sealed_edit(cx) else { return };
        let Some(mut e) = self.v.entry(&id).cloned() else { return };
        if e.title == "Untitled" && !text.trim().is_empty() {
            e.title = reader::title_of(&text);
        }
        e.body = text;
        e.changed = now_ms();
        self.put_entry(e, cx);
    }

    pub fn sealed_title(&self, id: &str) -> Option<String> {
        self.v.entry(id).map(|e| e.title.clone())
    }

    pub fn sealed_rename(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        if let Some(mut e) = self.v.entry(id).cloned() {
            e.title = name.into();
            e.changed = now_ms();
            self.put_entry(e, cx);
        }
        cx.notify();
    }

    fn new_sealed(&mut self, title: &str, body: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_note(cx);
        self.v.part = Part::Notes;
        let e = Entry { title: title.into(), body: body.into(), day: self.today.clone(), from: "me".into(), ..Entry::new("note") };
        let id = e.id.clone();
        if self.put_entry(e, cx) {
            self.refill(cx);
            self.pick(&id, window, cx);
            self.start_typing(window, cx);
        }
    }

    pub fn sealed_delete(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(s) = &self.v.safe else { return };
        if let Err(e) = s.delete(&mut self.store, id) {
            return self.say(e.to_string(), cx);
        }
        if self.n.note.as_ref().is_some_and(|n| n.path.strip_prefix(SEALED) == Some(id)) {
            self.n.note = None;
        }
        if let Some(i) = self.v.all.iter().position(|e| e.id == id) {
            let e = self.v.all.remove(i);
            self.v.gone.push(e);
        }
        self.sync();
        self.refill(cx);
        if let Some(n) = self.shown(cx).first().filter(|n| self.v.part == Part::Notes && n.kind == "note") {
            self.tx.try_send(Msg::Go(format!("sealed:{}", n.id))).ok();
        }
        self.say("Deleted. ⌘Z brings it back until the Vault locks; then it is gone for good.", cx);
    }

    fn sealed_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.v.gone.pop() else { return };
        let (id, note) = (e.id.clone(), e.kind == "note");
        if self.put_entry(e, cx) {
            self.refill(cx);
            if note && self.v.part == Part::Notes {
                self.pick(&id, window, cx);
            }
        }
    }

    /// A note from the Obsidian folder, encrypted here and removed there.
    pub fn move_in(&mut self, path: &str, cx: &mut Context<Self>) {
        let (Some(v), Some(s)) = (self.vault.clone(), &self.v.safe) else { return };
        let r = (|| -> anyhow::Result<Entry> {
            let text = v.read(path)?;
            let e = Entry { title: vault::stem(path).into(), body: text, day: self.today.clone(), from: "me".into(), ..Entry::new("note") };
            s.put(&mut self.store, &e)?;
            // Only once it reads back does the plain one go.
            anyhow::ensure!(s.all(&self.store)?.iter().any(|x| x.id == e.id && x.body == e.body), "it did not read back");
            v.erase(path)?;
            Ok(e)
        })();
        match r {
            Ok(e) => {
                self.files.retain(|f| f.path != path);
                self.tabs_forget(path);
                self.look(cx);
                self.v.part = Part::Notes;
                self.v.at[1] = e.id.clone();
                self.v.all.insert(0, e);
                self.sync();
                self.refill(cx);
                let id = self.v.at[1].clone();
                self.tx.try_send(Msg::Go(format!("sealed:{id}"))).ok();
                self.say("Moved in and encrypted. Obsidian's own sync may keep old versions on the server for a while.", cx);
            }
            Err(e) => self.say(format!("Not moved: {e}"), cx),
        }
    }

    // ---- adding to a post ----------------------------------------------------------------------

    /// Change a post that was made here. One from Tumblr is only ever changed there.
    pub fn edit_post(&mut self, post: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.start_draft(post, text, window, cx);
        if let Some(d) = &mut self.v.draft {
            d.own = true;
        }
    }

    fn start_draft(&mut self, post: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_draft(cx);
        let ed = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 16).placeholder("What you left out, or what you think now. ⌘↵ saves.").default_value(text.to_string()));
        cx.subscribe_in(&ed, window, |t, _, e: &InputEvent, w, cx| {
            if let InputEvent::PressEnter { secondary: true, .. } = e {
                t.keep_draft(cx);
                w.focus(&t.focus, cx);
            }
        })
        .detach();
        ed.update(cx, |e, cx| e.focus(window, cx));
        self.v.at[0] = post.into();
        self.v.draft = Some(Draft { post: post.into(), ed, own: false });
        self.remeasure();
        cx.notify();
    }

    /// Whatever is typed is kept, also when the Vault shuts under it.
    fn keep_draft(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.v.draft.take() else { return };
        let text = d.ed.read(cx).value().trim().to_string();
        if d.own {
            if let Some(mut e) = self.v.entry(&d.post).filter(|e| !text.is_empty() && e.body != text).cloned() {
                e.title = reader::title_of(&text);
                e.body = text;
                e.changed = now_ms();
                self.put_entry(e, cx);
                self.remood(cx);
                self.read_moods(cx);
            }
        } else if !text.is_empty() {
            self.add_to(&d.post, text, "me", cx);
        }
        self.remeasure();
    }

    fn add_to(&mut self, post: &str, body: String, from: &str, cx: &mut Context<Self>) {
        let e = Entry { about: post.into(), body, from: from.into(), day: self.today.clone(), ..Entry::new("add") };
        self.put_entry(e, cx);
        self.remeasure();
        cx.notify();
    }

    fn remeasure(&self) {
        self.v.feed.remeasure();
    }

    /// ⌘V: onto the chosen post, or as a new private note.
    fn vault_paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = cx.read_from_clipboard() else { return };
        let pic = c.entries().iter().find_map(|e| match e { ClipboardEntry::Image(i) => Some(i.bytes().to_vec()), _ => None });
        let text = match pic {
            Some(b) => match self.v.safe.as_ref().map(|s| s.put_pic(&mut self.store, &b)) {
                Some(Ok(id)) => format!("![](sealed:{id})"),
                Some(Err(e)) => return self.say(e.to_string(), cx),
                None => return,
            },
            // Whole pages come with their tables and diagrams.
            None => reader::clean(&reader::clipboard().unwrap_or_default()).text,
        };
        if text.trim().is_empty() {
            return;
        }
        let post = self.v.at[0].clone();
        if self.v.part == Part::Blog && !post.is_empty() {
            // Said by you if it is short; an answer is longer and has headings or lists.
            let theirs = text.len() > 1500 || text.contains("\n#") || text.contains("```");
            self.add_to(&post, text, if theirs { "ChatGPT" } else { "me" }, cx);
            let title = self.v.entry(&post).map(|e| e.title.clone()).unwrap_or_default();
            self.say(format!("Added to “{title}”"), cx);
        } else {
            let title = reader::title_of(&text);
            self.new_sealed(&title, &text, window, cx);
        }
        self.reopen(cx).ok();
    }

    /// A picture pasted into a private note.
    pub fn sealed_picture(&mut self, b: &[u8]) -> Option<String> {
        let id = self.v.safe.as_ref()?.put_pic(&mut self.store, b).ok()?;
        Some(format!("![](sealed:{id})"))
    }

    // ---- Tumblr and ChatGPT ----------------------------------------------------------------------

    pub fn posts(&mut self, now: bool, cx: &mut Context<Self>) {
        let Some(s) = self.v.safe.as_ref().filter(|_| !self.v.syncing) else { return };
        let (key, path, turn) = (s.hex(), self.store.path.clone(), self.v.turn);
        self.v.syncing = true;
        cx.spawn(async move |t, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    if !tumblr::ready() {
                        return Ok(None);
                    }
                    let mut s = Store::open(&path)?;
                    let safe = Safe::with_key(&s, &key)?;
                    tumblr::sync(&safe, &mut s, now).map(Some)
                })
                .await;
            t.update(cx, |t, cx| {
                t.v.syncing = false;
                if t.v.turn != turn {
                    return;
                }
                t.reopen(cx).ok();
                t.sync();
                t.read_moods(cx);
                match r {
                    Ok(Some((n, e))) if now || n + e > 0 => t.say(format!("{n} new, {e} edited on Tumblr"), cx),
                    Ok(None) if now => t.say("No blog is connected. In a terminal: bedroq tumblr <blog>", cx),
                    Err(e) => t.say(format!("Tumblr: {e}"), cx),
                    _ => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn pick_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "driver")]
        if let Some(v) = std::env::var_os("BEDROQ_EXPORT").and_then(|p| chats::read(std::path::Path::new(&p)).ok()) {
            return self.show_export(v, window, cx);
        }
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Read".into()) });
        let turn = self.v.turn;
        cx.spawn_in(window, async move |t, cx| {
            let Ok(Ok(Some(p))) = rx.await else { return };
            let Some(p) = p.into_iter().next() else { return };
            t.update(cx, |t, cx| t.say("Reading the export…", cx)).ok();
            let r = cx.background_executor().spawn(async move { chats::read(&p) }).await;
            t.update_in(cx, |t, w, cx| {
                if t.v.turn != turn {
                    return;
                }
                match r {
                    Ok(v) => t.show_export(v, w, cx),
                    Err(e) => t.say(format!("{e}"), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn show_export(&mut self, v: Vec<Convo>, window: &mut Window, cx: &mut Context<Self>) {
        // The ones already here are ticked, so a newer export brings them up to date.
        let on = v.iter().filter(|c| self.v.entry(&format!("chat-{}", c.id)).is_some()).map(|c| c.id.clone()).collect();
        self.v.part = Part::Chats;
        self.v.picks = Some((v, on));
        self.v.mood.sorted = false;
        self.v.find.update(cx, |f, cx| {
            f.set_value("", window, cx);
            f.focus(window, cx)
        });
        cx.notify();
    }

    fn take_chats(&mut self, cx: &mut Context<Self>) {
        let (Some((v, on)), Some(s)) = (self.v.picks.take(), &self.v.safe) else { return };
        let r = chats::import(s, &mut self.store, v.into_iter().filter(|c| on.contains(&c.id)).collect());
        self.stop_sort();
        self.reopen(cx).ok();
        self.sync();
        self.read_moods(cx);
        match r {
            Ok(n) => {
                let tied = self.v.all.iter().flat_map(|e| &e.talk).filter(|m| !m.post.is_empty()).count();
                self.say(format!("{n} in. Messages that quote a post: {tied}, now shown under it. Delete the zip when you are done; it is not encrypted."), cx)
            }
            Err(e) => self.say(e.to_string(), cx),
        }
    }

    // ---- commands ------------------------------------------------------------------------------

    /// Commands while the Vault is up. True if it was dealt with, which is everything that
    /// would otherwise act on a task you cannot see.
    pub fn run_vault(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(id) = cmd.strip_prefix("sealed:") {
            self.v.part = Part::Notes;
            self.pick(id, window, cx);
            return true;
        }
        if let Some(id) = cmd.strip_prefix("s-delete:") {
            self.sealed_delete(id, cx);
            return true;
        }
        if cmd.starts_with("view-") || cmd.starts_with("goto:") || cmd.starts_with("tab-hide:") || ["vault", "tabs", "note-save", "help", "settings", "changelog", "sync", "zoom-in", "zoom-out", "zoom-fit"].contains(&cmd) {
            return false;
        }
        if !self.v.open() {
            return true;
        }
        let ids = self.ids(cx);
        let at = ids.iter().position(|i| *i == self.v.at[self.v.part as usize]).unwrap_or(0);
        let step = |n: i64| ids.get((at as i64 + n).clamp(0, ids.len().max(1) as i64 - 1) as usize).cloned();
        let turn = |p: Part, by: usize| [Part::Blog, Part::Notes, Part::Chats, Part::Mood][(p as usize + by) % 4];
        match cmd {
            "down" | "up" | "first" | "last" => {
                let to = match cmd { "down" => step(1), "up" => step(-1), "first" => step(-1_000_000), _ => step(1_000_000) };
                if let Some(id) = to {
                    self.pick(&id, window, cx);
                }
            }
            // The graph runs sideways, so its months do too. Tab still changes the page.
            "right" | "left" if self.v.part == Part::Mood => {
                if let Some(id) = step(if cmd == "right" { 1 } else { -1 }) {
                    self.pick(&id, window, cx);
                }
            }
            "right" | "region" => self.part(turn(self.v.part, 1), window, cx),
            "left" => self.part(turn(self.v.part, 3), window, cx),
            "new" | "new-inbox" | "new-note" => self.new_sealed("Untitled", "", window, cx),
            "sub" if self.v.part == Part::Blog && !ids.is_empty() => self.start_draft(&ids[at].clone(), "", window, cx),
            "paste" => self.vault_paste(window, cx),
            "palette" | "files" => self.v.find.update(cx, |f, cx| f.focus(window, cx)),
            "posts" => self.posts(true, cx),
            "open" if self.v.part == Part::Notes => self.start_typing(window, cx),
            "delete" if self.v.part == Part::Notes && !ids.is_empty() => self.sealed_delete(&ids[at].clone(), cx),
            "undo" if !self.v.gone.is_empty() => self.sealed_undo(window, cx),
            "rename" if self.v.part == Part::Notes && self.n.note.is_some() => self.write_note(cmd, window, cx),
            "read" | "undo" | "redo" | "follow" if self.v.part == Part::Notes => return false,
            _ => {}
        }
        true
    }

    // ---- drawing -------------------------------------------------------------------------------

    pub fn render_vault(&mut self, k: Ink, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.v.veil || !self.v.open() {
            return self.render_lock(k, cx);
        }
        let main = match self.v.part {
            Part::Blog if self.v.mood.fill.is_some() => self.render_fill(k, cx),
            Part::Blog => self.render_feed(k, cx),
            Part::Mood => self.render_mood(k, cx),
            Part::Notes if self.n.note.as_ref().is_some_and(|n| n.path.starts_with(SEALED)) => self.render_file(k, window, cx),
            Part::Notes => self.nothing("note", "Nothing private here yet", "⌘N starts a note. In Notes, right-click one to move it in.", k).into_any_element(),
            Part::Chats if self.v.picks.is_some() => self.render_picks(k, cx),
            Part::Chats => self.render_talk(k, cx),
        };
        div().size_full().flex().bg(k.paper).child(self.render_rail(k, cx)).child(div().flex_1().min_w_0().h_full().child(main)).into_any_element()
    }

    pub fn nothing(&self, icon: &str, head: &'static str, more: &'static str, k: Ink) -> Div {
        div().size_full().flex().flex_col().items_center().justify_center().gap_2().child(tile(icon, Some("purple"), 56., k)).child(chicago(head).text_size(px(17.))).child(div().max_w(px(420.)).text_center().text_color(k.soft).child(more))
    }

    fn render_lock(&mut self, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let fresh = !safe::exists(&self.store);
        let v = &self.v;
        let field = |i: &Entity<InputState>| div().w(px(300.)).px_2().py_1().border_2().border_color(k.ink).bg(k.sheet).child(Input::new(i).appearance(false).bordered(false));
        div()
            .size_full()
            .bg(k.paper)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(tile("lock", Some("purple"), 56., k))
            .child(chicago("Vault").text_size(px(20.)))
            .when(v.veil && v.open(), |d| d.child(div().text_color(k.soft).child("Hidden while you are away")))
            .when(!v.open(), |d| {
                d.when(fresh, |d| d.child(div().max_w(px(430.)).text_center().text_color(k.soft).child("Choose a password. A finger opens it after this; the password is the spare, and the way in from another Mac. Nobody can reset it, so write it down somewhere safe.")))
                    .child(field(&v.pass))
                    .when(fresh, |d| d.child(field(&v.again)))
                    .child(div().h(px(20.)).text_color(k.soft).child(v.note.clone()))
                    .child(
                        div().flex().gap_2().child(button("vault-go", if fresh { "Make my Vault" } else { "Open" }, k).on_click(cx.listener(|t, _, w, cx| t.password(w, cx)))).when(!fresh && touch::ready(), |d| d.child(button("vault-touch", "Touch ID", k).on_click(cx.listener(|t, _, _, cx| t.finger(cx))))).child(button("vault-no", "Cancel  esc", k).on_click(cx.listener(|t, _, w, cx| t.vault_key(w, cx)))),
                    )
            })
            .into_any_element()
    }

    fn render_rail(&mut self, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let part = self.v.part;
        let count = |kind: &str| self.v.all.iter().filter(|e| e.kind == kind).count();
        let tab = |p: Part, name: &'static str, n: usize| {
            let on = part == p;
            div().id(name).flex_1().h(px(32.)).flex().gap_1().items_center().justify_center().cursor_pointer().when(on, |d| d.bg(k.go).text_color(k.on_go)).when(!on, |d| d.hover(|d| d.bg(k.hover))).child(chicago(name)).when(n > 0, |d| d.child(div().text_size(px(11.)).child(n.to_string()))).on_click(cx.listener(move |t, _, w, cx| t.part(p, w, cx)))
        };
        let tabs = div().flex().flex_none().border_b_1().border_color(k.rule).child(tab(Part::Blog, "Blog", count("post"))).child(tab(Part::Notes, "Notes", count("note"))).child(tab(Part::Chats, "Chats", count("chat"))).child(tab(Part::Mood, "Mood", 0));
        let find = div().flex_none().px_2().py_1().flex().gap_2().items_center().border_b_1().border_color(k.rule).child(pix("search", 16.)).child(div().flex_1().child(Input::new(&self.v.find).appearance(false).bordered(false).h(px(24.))));
        let rows: Vec<(String, String, String)> = self.v.order.iter().filter_map(|id| self.v.entry(id)).map(|e| (e.id.clone(), e.title.clone(), if part == Part::Notes { date_of(e.changed) } else { day(&e.day).map(|d| d.format("%-d %b %y").to_string()).unwrap_or_default() })).collect();
        let at = self.v.at[part as usize].clone();
        let ix = rows.iter().position(|r| r.0 == at);
        let mut list: Vec<_> = rows
            .into_iter()
            .map(|(id, title, when)| {
                let on = id == at;
                let (a, b) = (id.clone(), id.clone());
                div()
                    .id(SharedString::from(format!("v-{id}")))
                    .px_2()
                    .py(px(5.))
                    .flex()
                    .gap_2()
                    .border_b_1()
                    .border_color(k.rule)
                    .cursor_pointer()
                    .when(on, |d| d.bg(k.go).text_color(k.on_go))
                    .when(!on, |d| d.hover(|d| d.bg(k.hover)))
                    .child(div().flex_1().min_w_0().truncate().child(if title.is_empty() { "Untitled".to_string() } else { title }))
                    .child(div().flex_none().text_size(px(11.5)).text_color(if on { k.on_go } else { k.soft }).child(when))
                    .on_click(cx.listener(move |t, _, w, cx| {
                        w.focus(&t.focus, cx);
                        t.pick(&a, w, cx)
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |_, e: &MouseDownEvent, w, cx| NativeMenu::new().menu("Delete", crate::keys::run(format!("s-delete:{b}"))).show(e.position, w, cx)))
            })
            .collect();
        if part == Part::Mood {
            list = self.render_mood_rows(k, cx);
        }
        let none = list.is_empty();
        let foot = match part {
            Part::Blog => button("v-posts", if self.v.syncing { "Asking Tumblr…" } else { "Check Tumblr" }, k).on_click(cx.listener(|t, _, _, cx| t.posts(true, cx))),
            Part::Notes => button("v-new", "New private note", k).on_click(cx.listener(|t, _, w, cx| t.new_sealed("Untitled", "", w, cx))),
            Part::Mood => button("v-to-chats", "Add ChatGPT chats", k).on_click(cx.listener(|t, _, w, cx| t.part(Part::Chats, w, cx))),
            Part::Chats => button("v-chats", "Bring in a ChatGPT export", k).on_click(cx.listener(|t, _, w, cx| t.pick_export(w, cx))),
        };
        div()
            .w(px(272.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(k.panel)
            .border_r_1()
            .border_color(k.rule)
            .child(tabs)
            .child(find)
            .when(part == Part::Blog, |d| d.child(self.render_months(k, cx)))
            .child(div().id("v-list").track_scroll(&self.track(&format!("vault:{}", part as usize), ix)).flex_1().min_h_0().overflow_y_scroll().when(none, |d| d.child(div().p_3().text_color(k.soft).child(if self.v.find.read(cx).value().is_empty() { "Nothing here yet" } else { "Nothing matches" }))).children(list))
            .when(part == Part::Blog && count("chat") > 0 && self.v.mood.fill.is_none(), |d| d.child(div().flex_none().p_2().flex().border_t_1().border_color(k.rule).child(button("v-fill", "Fill in from ChatGPT", k).on_click(cx.listener(|t, _, _, cx| t.open_fill(cx))))))
            .child(div().flex_none().p_2().flex().border_t_1().border_color(k.rule).child(foot).child(div().flex_1()).child(button("v-lock", "Lock", k).tooltip(self.tip("vault")).on_click(cx.listener(|t, _, w, cx| t.vault_key(w, cx)))))
    }

    /// Every month of the blog as a square, darker the more was written. A click goes there.
    fn render_months(&self, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut n: BTreeMap<(i32, u32), usize> = BTreeMap::new();
        for d in self.v.all.iter().filter(|e| e.kind == "post").filter_map(|e| day(&e.day)) {
            *n.entry((d.year(), d.month())).or_default() += 1;
        }
        let most = n.values().copied().max().unwrap_or(1) as f32;
        let years: Vec<i32> = n.keys().map(|k| k.0).collect::<std::collections::BTreeSet<_>>().into_iter().rev().collect();
        div().flex_none().px_2().py_2().flex().flex_col().gap(px(3.)).border_b_1().border_color(k.rule).children(years.into_iter().map(|y| {
            div().flex().gap(px(3.)).items_center().child(div().w(px(36.)).text_size(px(11.)).text_color(k.soft).child(y.to_string())).children((1..=12).map(|m| {
                let c = n.get(&(y, m)).copied().unwrap_or(0);
                let name = NaiveDate::from_ymd_opt(y, m, 1).map(|d| d.format("%B %Y").to_string()).unwrap_or_default();
                div()
                    .id(SharedString::from(format!("m-{y}-{m}")))
                    .size(px(15.))
                    .bg(if c == 0 { k.hover } else { k.go.opacity(0.3 + 0.7 * (c as f32 / most).sqrt()) })
                    .when(c > 0, |d| {
                        d.cursor_pointer().hover(|d| d.border_1().border_color(k.ink)).tooltip(move |w, cx| component::tooltip::Tooltip::new(format!("{name}: {c}")).build(w, cx)).on_click(cx.listener(move |t, _, w, cx| {
                            let id = t.shown(cx).iter().find(|e| e.day.starts_with(&format!("{y}-{m:02}"))).map(|e| e.id.clone());
                            if let Some(id) = id {
                                t.pick(&id, w, cx);
                            }
                        }))
                    })
            }))
        }))
    }

    fn render_feed(&mut self, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let n = self.v.feed.item_count();
        if n == 0 {
            return self.nothing("book", if self.v.syncing { "Fetching your posts" } else { "No posts" }, if self.v.syncing { "The first time takes a few seconds." } else { "Connect a blog in a terminal with: bedroq tumblr <blog>" }, k).into_any_element();
        }
        let tag = self.v.tag.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(!tag.is_empty(), |d| d.child(div().id("untag").flex_none().px_4().py_1().bg(k.today).text_color(black()).cursor_pointer().child(chicago(format!("Only #{tag}. Show all"))).on_click(cx.listener(|t, _, _, cx| {
                t.v.tag.clear();
                t.refill(cx)
            }))))
            .child(list(self.v.feed.clone(), cx.processor(move |t, i: usize, _, cx| t.render_post(i, k, cx))).flex_1().w_full())
            .into_any_element()
    }

    fn render_post(&mut self, i: usize, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let Some(e) = self.v.order.get(i).and_then(|id| self.v.entry(id)).cloned() else { return div().into_any_element() };
        let on = self.v.at[0] == e.id;
        let id = e.id.clone();
        let when = day(&e.day).map(|d| d.format("%A %-d %B %Y").to_string()).unwrap_or_default();
        let today = day(&self.today).zip(day(&e.day)).filter(|(a, b)| a.month() == b.month() && a.day() == b.day() && a.year() > b.year()).map(|(a, b)| a.year() - b.year());
        let mut later: Vec<(i64, AnyElement)> = vec![];
        let block = |colour: &'static str, head: String| div().mt_3().pl_3().border_l_4().border_color(k.solid(colour).0).child(div().flex().gap_2().items_center().pb_1().text_color(k.soft).text_size(px(12.)).child(head));
        for a in self.v.all.iter().filter(|a| a.kind == "add" && a.about == e.id) {
            let gpt = a.from == "ChatGPT";
            let id = a.id.clone();
            later.push((a.at, block(if gpt { "green" } else { "purple" }, format!("{}, {}", if gpt { "From ChatGPT" } else { "Added" }, date_of(a.at))).id(SharedString::from(format!("add-{id}"))).child(docview::view(SharedString::from(format!("add-md-{id}")), &a.body, k)).on_mouse_down(MouseButton::Right, cx.listener(move |_, e: &MouseDownEvent, w, cx| NativeMenu::new().menu("Delete", crate::keys::run(format!("s-delete:{id}"))).show(e.position, w, cx))).into_any_element()));
        }
        for c in self.v.all.iter().filter(|c| c.kind == "chat") {
            for (n, m) in c.talk.iter().enumerate().filter(|(_, m)| m.post == e.id) {
                let more = chats::added(&e.body, &m.text);
                let (chat, more) = (c.id.clone(), more.trim().to_string());
                later.push((m.at, block("blue", format!("You told ChatGPT, {}", date_of(m.at))).id(SharedString::from(format!("in-{}", m.id))).cursor_pointer().child(div().child(if more.is_empty() { "Pasted it as it was".to_string() } else { more })).child(div().pt_1().text_size(px(12.)).text_color(k.go).child(format!("{} →", c.title))).on_click(cx.listener(move |t, _, w, cx| {
                    t.part(Part::Chats, w, cx);
                    t.pick(&chat, w, cx);
                    t.v.talk.scroll_to(ListOffset { item_ix: n, offset_in_item: px(0.) });
                })).into_any_element()));
            }
        }
        later.sort_by_key(|l| l.0);
        let old = self.v.old.contains(&e.id);
        let olds: Vec<AnyElement> = if old { e.old.iter().rev().enumerate().map(|(n, (at, t))| block("slate", format!("Until {}", date_of(*at))).child(docview::view(SharedString::from(format!("old-{n}-{}", e.id)), t, k)).into_any_element()).collect() } else { vec![] };
        let draft = self.v.draft.as_ref().filter(|d| d.post == e.id).map(|d| div().mt_3().border_2().border_color(k.go).p_1().relative().child(Textarea::new(&d.ed).appearance(false).bordered(false)).children(self.pen_caret(&d.ed, k.go)));
        let (a, b, c, url) = (id.clone(), id.clone(), id.clone(), e.url.clone());
        div()
            .w_full()
            .px_5()
            .pt_4()
            .when(i == 0, |d| d.pt_5())
            .child(
                div()
                    .id(SharedString::from(format!("card-{id}")))
                    .mx_auto()
                    .max_w(px(680.))
                    .bg(k.panel)
                    .border_2()
                    .border_color(if on { k.go } else { k.rule })
                    .on_mouse_down(MouseButton::Left, cx.listener(move |t, _, _, cx| {
                        if t.v.at[0] != a {
                            t.v.at[0] = a.clone();
                            cx.notify();
                        }
                    }))
                    .child(div().px_4().py_2().flex().gap_2().items_center().border_b_1().border_color(k.rule).child(tile("book", Some("purple"), 24., k)).child(chicago(when).flex_1()).when(e.id.starts_with(TOLD), |d| d.child(div().text_size(px(12.)).text_color(k.soft).child("told to ChatGPT"))).children(today.map(|n| div().px_2().bg(k.today).text_color(black()).child(chicago(if n == 1 { "A year ago today".to_string() } else { format!("{n} years ago today") })))))
                    .child(
                        div()
                            .px_4()
                            .py_3()
                            .text_size(px(15.))
                            .line_height(px(23.))
                            .child(docview::view(SharedString::from(format!("post-md-{id}")), &e.body, k))
                            .children(olds)
                            .children(later.into_iter().map(|l| l.1))
                            .children(draft),
                    )
                    .when(!e.tags.is_empty(), |d| {
                        d.child(div().px_4().pb_2().flex().flex_wrap().gap_2().children(e.tags.iter().map(|t| {
                            let tag = t.clone();
                            div().id(SharedString::from(format!("t-{id}-{t}"))).cursor_pointer().text_color(k.soft).hover(|d| d.text_color(k.go)).child(format!("#{t}")).on_click(cx.listener(move |t, _, _, cx| {
                                t.v.tag = tag.clone();
                                t.refill(cx)
                            }))
                        })))
                    })
                    .child(
                        div()
                            .px_4()
                            .py_2()
                            .flex()
                            .gap_2()
                            .border_t_1()
                            .border_color(k.rule)
                            .child(button(SharedString::from(format!("w-{id}")), "Add to this", k).on_click(cx.listener(move |t, _, w, cx| t.start_draft(&b, "", w, cx))))
                            .child(div().flex_1())
                            .when(!e.old.is_empty(), |d| {
                                d.child(button(SharedString::from(format!("o-{id}")), if old { "Hide older".to_string() } else { format!("{} older", e.old.len()) }, k).on_click(cx.listener(move |t, _, _, cx| {
                                    if !t.v.old.remove(&c) {
                                        t.v.old.insert(c.clone());
                                    }
                                    t.remeasure();
                                    cx.notify()
                                })))
                            })
                            .when(e.id.starts_with(TOLD), |d| d.child(self.told_buttons(&e, k, cx)))
                            .when(url.starts_with("https://"), |d| d.child(button(SharedString::from(format!("u-{id}")), "On Tumblr", k).on_click(move |_, _, cx| cx.open_url(&url)))),
                    ),
            )
            .into_any_element()
    }

    fn render_talk(&mut self, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let Some(e) = self.v.entry(&self.v.at[2]) else {
            return self.nothing("chat", "No conversations yet", "In ChatGPT: Settings, Data controls, Export data. When the email comes, bring the zip in here and tick the megathread and its forks. Messages that quote a post show up under that post.", k).into_any_element();
        };
        let n = e.talk.len();
        let (title, from, body) = (e.title.clone(), e.about.clone(), e.body.clone());
        if self.v.talk.item_count() != n {
            self.v.talk.reset(n);
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_none().h(px(36.)).px_4().flex().gap_3().items_center().border_b_1().border_color(k.rule).bg(k.sheet).child(pix("chat", 16.)).child(chicago(title).text_size(px(14.))).when(!body.is_empty(), |d| {
                d.child(div().id("from").text_color(k.go).cursor_pointer().truncate().child(body).on_click(cx.listener(move |t, _, w, cx| t.pick(&from, w, cx))))
            }))
            .child(list(self.v.talk.clone(), cx.processor(move |t, i: usize, _, cx| t.render_said(i, k, cx))).flex_1().w_full())
            .into_any_element()
    }

    fn render_said(&mut self, i: usize, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let Some(m) = self.v.entry(&self.v.at[2]).and_then(|e| e.talk.get(i)).cloned() else { return div().into_any_element() };
        let post = self.v.entry(&m.post).map(|p| (p.id.clone(), p.title.clone()));
        let head = format!("{}, {}{}", if m.me { "You" } else { "ChatGPT" }, date_of(m.at), if m.side { "  ·  a fork you left" } else { "" });
        div()
            .w_full()
            .px_5()
            .pt_4()
            .child(
                div()
                    .mx_auto()
                    .max_w(px(740.))
                    .when(m.side, |d| d.pl_6().opacity(0.75))
                    .child(
                        div()
                            .pl_3()
                            .border_l_4()
                            .border_color(k.solid(if m.me { "purple" } else { "green" }).0)
                            .child(div().text_size(px(12.)).text_color(k.soft).pb_1().child(head))
                            .child(div().text_size(px(14.5)).line_height(px(22.)).child(docview::view(SharedString::from(format!("said-{}", m.id)), &m.text, k)))
                            .children(post.map(|(id, title)| {
                                div().id(SharedString::from(format!("to-{}", m.id))).pt_1().text_size(px(12.)).text_color(k.go).cursor_pointer().child(format!("About “{title}” →")).on_click(cx.listener(move |t, _, w, cx| {
                                    t.part(Part::Blog, w, cx);
                                    t.pick(&id, w, cx)
                                }))
                            })),
                    ),
            )
            .into_any_element()
    }

    /// The export's conversations, to tick the ones that belong here.
    fn render_picks(&mut self, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let q = self.v.find.read(cx).value().trim().to_lowercase();
        let Some((v, on)) = &self.v.picks else { return div().into_any_element() };
        let found: Vec<usize> = v.iter().enumerate().filter(|(_, c)| q.is_empty() || c.title.to_lowercase().contains(&q)).map(|c| c.0).collect();
        let rows = uniform_list("picks", found.len(), cx.processor(move |t, r: std::ops::Range<usize>, _, cx| {
            let Some((v, on)) = &t.v.picks else { return vec![] };
            r.filter_map(|i| v.get(*found.get(i)?)).map(|c| {
                let (id, yes) = (c.id.clone(), on.contains(&c.id));
                div().id(SharedString::from(format!("p-{id}"))).w_full().px_3().py(px(6.)).flex().gap_3().items_center().border_b_1().border_color(k.rule).cursor_pointer().hover(|d| d.bg(k.hover)).child(div().size(px(14.)).flex_none().border_2().border_color(k.ink).when(yes, |d| d.bg(k.go))).child(div().flex_1().min_w_0().truncate().child(c.title.clone())).child(div().text_color(k.soft).text_size(px(12.)).child(format!("{} message{}  ·  {}", c.said.len(), if c.said.len() == 1 { "" } else { "s" }, date_of(c.changed)))).on_click(cx.listener(move |t, _, _, cx| {
                    if let Some((_, on)) = &mut t.v.picks
                        && !on.remove(&id)
                    {
                        on.insert(id.clone());
                    }
                    cx.notify()
                }))
            }).collect()
        }));
        let n = on.len();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div().flex_none().p_3().flex().gap_3().items_center().border_b_2().border_color(k.ink).bg(k.sheet).child(div().flex_1().min_w_0().child(format!("{} conversations in this export. {}", v.len(), match &self.v.mood.sort {
                    Some(w) => format!("Read {} of {}, {} left. It carries on if you leave.", w.done, w.total, w.left()),
                    None if self.v.mood.sorted => "The ones about your own life are ticked; look them over.".into(),
                    None => "Tick what belongs in the Vault, or let this Mac find the ones about your life. Type in Find to narrow it down.".into(),
                }))).when(self.v.mood.sort.is_some(), |d| d.child(button("sort-stop", "Stop", k).on_click(cx.listener(|t, _, _, _| t.stop_sort())))).when(self.v.mood.sort.is_none() && !self.v.mood.sorted, |d| d.child(button("sort", "Tick the personal ones", k).on_click(cx.listener(|t, _, _, cx| t.sort_export(cx))))).when(n > 0 && self.v.mood.sort.is_none(), |d| d.child(button("take", format!("Bring in {n}"), k).on_click(cx.listener(|t, _, _, cx| t.take_chats(cx))))).child(button("no-take", "Cancel", k).on_click(cx.listener(|t, _, _, cx| {
                    t.stop_sort();
                    t.v.picks = None;
                    cx.notify()
                }))),
            )
            .child(rows.flex_1().min_h_0())
            .into_any_element()
    }
}
