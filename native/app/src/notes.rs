//! Notes: the vault's own Markdown files, edited in place. Obsidian's links, embeds and
//! checkboxes work the same here. Saving never overwrites a change made elsewhere, and
//! private notes open only after Touch ID.

use crate::{app::{*, View}, brain::Job, canvas::Canvas, docview, tabs::Grid, keys::run, pix::{pix, tile}, theme::*, vim::{self, Mode, Vim}};
use gpui_kit::{component::{input::{Editor, EditorState, Input, InputEvent, Redo, TextDecoration, TextDecorationCollection, Undo}, native_menu::NativeMenu}, prelude::FluentBuilder, *};
use regex::Regex;
use std::{collections::HashSet, ops::Range, sync::LazyLock, time::{Duration, Instant}};
use tdx_core::{helper::Helper, vault::{self, Place, Saved, hash}};

/// A note in the Vault has this before its id, and no file.
pub const SEALED: &str = "sealed:";

pub struct Note {
    pub path: String,
    /// The file as last read or written.
    base: String,
    pub ed: Entity<EditorState>,
    marks: TextDecorationCollection,
    /// Vim's block cursor and what is drawn for it now.
    spot: (TextDecorationCollection, Vec<TextDecoration>),
    dirty: bool,
    /// What the file says now, when both sides changed the same lines.
    clash: Option<String>,
    pub reading: bool,
    pub private: bool,
    pub links: Vec<String>,
    pub vim: Vim,
    /// Where a visual selection's moving end is.
    at: usize,
    /// The reading view's Markdown, made when it is needed.
    md: Option<String>,
    pub page: Option<crate::views::Page>,
    scroll: ScrollHandle,
}

impl Note {
    pub fn unsaved(&self) -> bool {
        self.dirty || self.clash.is_some()
    }
}

/// Completing a `[[link`: where the name starts, and the row chosen.
pub struct Pop {
    from: usize,
    sel: usize,
    names: Vec<(String, String)>,
}

#[derive(Default)]
pub struct Files {
    pub note: Option<Note>,
    pub canvas: Option<Canvas>,
    pub back: Vec<String>,
    pub fwd: Vec<String>,
    /// Every tab, this one's place included.
    pub grid: Grid,
    /// Private by where they are.
    pub shut: HashSet<String>,
    /// Touch ID has been given; until the app has been away a while.
    pub open: bool,
    away: Option<Instant>,
    /// Waiting for Touch ID to open this.
    pub want: Option<String>,
    pub pop: Option<Pop>,
    /// Made just now and not named yet.
    pub nameless: Option<String>,
}

pub fn styles(text: &str, k: Ink) -> Vec<TextDecoration> {
    static INLINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?P<code>`[^`\n]+`)|(?P<link>!?\[\[[^\]\n]+\]\]|!?\[[^\]\n]*\]\([^)\n]+\)|https?://[^\s<>)\]]+)|(?P<bold>\*\*[^*\n]+\*\*|__[^_\n]+__)|(?P<mark>==[^=\n]+==)|(?P<strike>~~[^~\n]+~~)|(?P<it>\*[^*\s][^*\n]*\*|\b_[^_\s][^_\n]*_\b)|(?P<tag>(?:^|\s)#[A-Za-z][\w/-]*)").unwrap()
    });
    static BULLET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(?:[-*+] (?:\[.\] )?|\d+[.)] |>+ ?)").unwrap());
    let mut v = vec![];
    if text.len() > 400_000 {
        return v;
    }
    let mut put = |r: Range<usize>, s: HighlightStyle| v.push(TextDecoration::new(r, s));
    let col = |c: Hsla| HighlightStyle { color: Some(c), ..Default::default() };
    let bold = HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() };
    let purple = if k.dark { rgb(0xb08cff) } else { rgb(0x6b34c9) }.into();
    let front = vault::front(text).map_or(0, |f| f.len() + 8);
    let (mut at, mut fence) = (0, false);
    for l in text.split_inclusive('\n') {
        let (s, line) = (at, l.trim_end_matches('\n'));
        let e = s + line.len();
        at += l.len();
        if line.is_empty() {
            continue;
        }
        if s < front {
            put(s..e, col(k.faint));
            continue;
        }
        if line.trim_start().starts_with("```") {
            fence = !fence;
            put(s..e, col(k.faint));
            continue;
        }
        if fence {
            put(s..e, HighlightStyle { color: Some(k.soft), background_color: Some(k.hover), ..Default::default() });
            continue;
        }
        let hashes = line.bytes().take_while(|b| *b == b'#').count();
        if (1..7).contains(&hashes) && line[hashes..].starts_with(' ') {
            put(s..s + hashes, col(k.faint));
            put(s + hashes..e, HighlightStyle { color: Some(k.go), ..bold });
            continue;
        }
        let mut from = 0;
        if let Some(m) = BULLET.find(line) {
            from = m.end();
            let done = m.as_str().contains("[x]") || m.as_str().contains("[X]");
            put(s..s + from, HighlightStyle { color: Some(if done { k.green } else { k.go }), ..bold });
            if done && from < line.len() {
                put(s + from..e, HighlightStyle { color: Some(k.faint), strikethrough: Some(StrikethroughStyle { thickness: px(1.), color: None }), ..Default::default() });
                continue;
            }
        }
        for c in INLINE.captures_iter(&line[from..]) {
            let r = c.get(0).unwrap().range();
            let r = s + from + r.start..s + from + r.end;
            let st = if c.name("code").is_some() {
                HighlightStyle { background_color: Some(k.rule), ..Default::default() }
            } else if c.name("link").is_some() {
                HighlightStyle { color: Some(k.go), underline: Some(UnderlineStyle { thickness: px(1.), color: Some(k.go.opacity(0.4)), wavy: false }), ..Default::default() }
            } else if c.name("bold").is_some() {
                bold
            } else if c.name("mark").is_some() {
                HighlightStyle { background_color: Some(k.today), color: Some(black()), ..Default::default() }
            } else if c.name("strike").is_some() {
                HighlightStyle { strikethrough: Some(StrikethroughStyle { thickness: px(1.), color: None }), color: Some(k.soft), ..Default::default() }
            } else if c.name("it").is_some() {
                HighlightStyle { font_style: Some(FontStyle::Italic), ..Default::default() }
            } else {
                col(purple)
            };
            put(r, st);
        }
    }
    v
}

/// Every task's `x` or space, in order. The reading view's text is not the file's, but its
/// boxes come in the same order.
fn boxes(text: &str) -> Vec<Range<usize>> {
    static BOX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^[ \t>]*(?:[-*+]|\d+[.)])[ \t]+\[([ xX])\](?:[ \t]|$)").unwrap());
    BOX.captures_iter(text).map(|c| c.get(1).unwrap().range()).collect()
}

/// The `[ ]` at this place in a task line, if the click was on it.
fn box_at(text: &str, at: usize) -> Option<Range<usize>> {
    let at = text.floor_char_boundary(at);
    let b = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let l = text[b..].lines().next()?;
    let i = l.len() - l.trim_start().len();
    let r = l[i..].strip_prefix(['-', '*', '+']).and_then(|r| r.strip_prefix(" ["))?;
    let m = b + i + 3;
    (r.get(1..2) == Some("]") && (m - 1..=m + 1).contains(&at)).then_some(m..m + 1)
}

/// Headings: how deep, what they say, and where. Not the ones in code or front matter.
fn heads(text: &str) -> Vec<(usize, String, usize)> {
    let front = vault::front(text).map_or(0, |f| f.len() + 8);
    let (mut v, mut at, mut fence) = (vec![], 0, false);
    for l in text.split_inclusive('\n') {
        let deep = l.bytes().take_while(|b| *b == b'#').count();
        if l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~") {
            fence = !fence;
        } else if !fence && at >= front && (1..7).contains(&deep) && l[deep..].starts_with(' ') && !l[deep..].trim().is_empty() {
            v.push((deep, l[deep..].trim().replace("**", "").replace("[[", "").replace("]]", "").replace('`', ""), at));
        }
        at += l.len();
    }
    v
}

impl Tdx {
    pub fn note_path(&self) -> Option<&str> {
        self.n.canvas.as_ref().map(|c| c.path.as_str()).or_else(|| self.n.note.as_ref().map(|n| n.path.as_str()))
    }

    /// The tab in use is a canvas, so the letters are its tools.
    pub fn on_canvas(&self) -> bool {
        self.view == View::Notes && self.n.canvas.is_some()
    }

    pub fn shut_note(&self, path: &str) -> bool {
        self.n.shut.contains(path)
    }

    pub fn note_focused(&self, window: &Window, cx: &App) -> bool {
        matches!(self.view, View::Notes | View::Vault) && self.n.note.as_ref().is_some_and(|n| n.ed.read(cx).focus_handle(cx).is_focused(window))
    }

    // ---- opening ---------------------------------------------------------------------------

    pub fn open_file(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_settings(cx);
        self.tree = None;
        if vault::is_image(path) {
            if let Some(p) = self.vault.as_ref().and_then(|v| v.at(path).ok()) {
                cx.open_with_system(&p);
            }
            return;
        }
        self.set_view(View::Notes, cx);
        // Already open somewhere: go there, rather than open it twice.
        if let Some((id, t)) = self.find_tab(path).filter(|_| self.note_path() != Some(path)) {
            self.go_tab(id, t, window, cx);
        }
        if self.note_path() == Some(path) {
            return self.focus_leaf(window, cx);
        }
        self.load_leaves(window, cx);
        if let Some(was) = self.note_path().filter(|w| *w != path).map(String::from) {
            self.n.back.push(was);
            self.n.fwd.clear();
        }
        self.show_file(path, true, window, cx);
        self.keep_tabs();
    }

    /// Put a file in the tab in use. `ask`: a person wants it, so Touch ID may be asked for.
    pub fn show_file(&mut self, path: &str, ask: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.vault.clone() else { return };
        self.set_view(View::Notes, cx);
        self.save_note(window, cx);
        self.save_canvas(cx);
        if path.ends_with(".canvas") {
            if v.private(path, "") && !self.n.open {
                return self.shut_out(path, ask, cx);
            }
            self.n.want = None;
            return self.open_canvas(path, window, cx);
        }
        self.n.pop = None;
        let text = match v.read(path) {
            Ok(t) => t,
            Err(e) => return self.say(e.to_string(), cx),
        };
        let private = v.private(path, &text);
        if private && !self.n.open {
            return self.shut_out(path, ask, cx);
        }
        self.n.want = None;
        self.n.canvas = None;
        self.edit_text(path, text, private, window, cx);
        self.go.send(Job::Links(path.into())).ok();
    }

    fn shut_out(&mut self, path: &str, ask: bool, cx: &mut Context<Self>) {
        (self.n.note, self.n.canvas) = (None, None);
        self.n.want = Some(path.into());
        if ask {
            self.unlock(cx);
        }
    }

    /// Put a text in the editor. Where it is saved follows from its path.
    pub fn edit_text(&mut self, path: &str, text: String, private: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_note(cx);
        let sealed = path.starts_with(SEALED);
        let ed = cx.new(|cx| EditorState::new(window, cx).soft_wrap(true).line_number(false).folding(false).placeholder("Write. [[ links to a note.").default_value(text.clone()));
        cx.subscribe_in(&ed, window, |t, ed, e: &InputEvent, window, cx| match e {
            InputEvent::Change => t.note_changed(ed.clone(), window, cx),
            InputEvent::Blur => {
                t.n.pop = None;
                t.save_note(window, cx);
                t.name_it(true, window, cx)
            }
            _ => {}
        })
        .detach();
        let k = Ink::of(cx).accent(self.tab().go.0, self.tab().go.1, self.tab().go.2);
        let marks = ed.update(cx, |e, cx| e.create_decorations_collection(styles(&text, k), cx));
        let spot = (ed.update(cx, |e, cx| e.create_decorations_collection(vec![], cx)), vec![]);
        cx.observe(&ed, |t, _, cx| t.spot(cx)).detach();
        let page = if sealed { None } else { crate::views::Page::open(path, &text) };
        self.n.note = Some(Note { path: path.into(), ed, marks, spot, dirty: false, clash: None, reading: self.lay.reading && !text.trim().is_empty() || page.is_some(), private, links: vec![], vim: Vim::default(), at: 0, md: None, page, scroll: ScrollHandle::new(), base: text });
        self.load_page(cx);
        if let Some(n) = self.n.note.as_ref().filter(|n| !n.reading) {
            n.ed.clone().update(cx, |e, cx| e.set_cursor_position(gpui_kit::component::input::Position::new(0, 0), window, cx));
            self.block(cx);
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// The Vault's open note, if it has changes to save. They count as saved from here on.
    pub fn sealed_edit(&mut self, cx: &App) -> Option<(String, String)> {
        let n = self.n.note.as_mut().filter(|n| n.dirty)?;
        let id = n.path.strip_prefix(SEALED)?.to_string();
        n.dirty = false;
        n.base = n.ed.read(cx).value().to_string();
        Some((id, n.base.clone()))
    }

    pub fn start_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(n) = &mut self.n.note else { return };
        if n.reading {
            return self.toggle_read(window, cx);
        }
        if n.base.is_empty() {
            n.vim.mode = Mode::Insert;
        }
        n.ed.clone().update(cx, |e, cx| e.focus(window, cx));
        cx.notify();
    }

    fn unlock(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |t, cx| {
            let r = cx.background_executor().spawn(async { Helper::start().map(|mut h| h.unlock("open your private notes")) }).await;
            t.update(cx, |t, cx| match r {
                Some(Ok(())) => {
                    t.n.open = true;
                    t.read_leaf();
                    t.tx.try_send(Msg::Go("tabs-load".into())).ok();
                    cx.notify();
                }
                Some(Err(e)) => t.say(format!("Still locked: {e}"), cx),
                None => t.say("Private notes need the helper inside the app to ask for Touch ID", cx),
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The app went away or came back. After a quarter of an hour, private notes lock.
    pub fn note_away(&mut self, away: bool, window: &mut Window, cx: &mut Context<Self>) {
        if away {
            self.save_note(window, cx);
            self.save_canvas(cx);
            self.n.away = Some(Instant::now());
        } else if self.n.away.take().is_some_and(|t| t.elapsed() > Duration::from_secs(900)) && self.n.open {
            self.n.open = false;
            self.read_leaf();
            let shut = |t: &mut Self| {
                if t.n.note.as_ref().is_some_and(|n| n.private && !n.path.starts_with(SEALED)) {
                    t.n.want = t.n.note.take().map(|n| n.path);
                }
                if t.n.canvas.as_ref().is_some_and(|c| t.n.shut.contains(&c.path)) {
                    t.n.want = t.n.canvas.take().map(|c| c.path);
                }
            };
            shut(self);
            self.each_leaf(shut);
            cx.notify();
        }
    }

    /// The list of files was read again: take in changes made elsewhere.
    pub fn files_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.vault.clone() else { return };
        self.n.shut = v.shut(&self.files);
        self.pages = crate::views::pages(&v, &self.files);
        self.read_leaf();
        self.leaf_changed(window, cx);
        self.each_leaf(|t| t.leaf_changed(window, cx));
    }

    /// Take in what changed on disk, for the tab whose contents are in place.
    fn leaf_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.vault.clone() else { return };
        if self.n.note.as_ref().is_some_and(|n| n.path.starts_with(SEALED)) {
            return;
        }
        if self.n.note.as_ref().is_some_and(|n| n.dirty) {
            self.save_note(window, cx);
        }
        if let Some(n) = &mut self.n.note {
            match v.read(&n.path) {
                // Words not saved yet are never replaced.
                Ok(t) if t != n.base && n.clash.is_none() && !n.dirty => {
                    n.base = t.clone();
                    (n.md, n.dirty) = (None, false);
                    let at = n.ed.read(cx).cursor();
                    n.ed.clone().update(cx, |e, cx| {
                        e.replace_ranges([(0..e.value().len(), t.as_str())], window, cx);
                        let at = t.floor_char_boundary(at);
                        e.set_selected_range(at..at, cx);
                    });
                }
                _ => {}
            }
        }
        self.load_page(cx);
        self.canvas_changed(window, cx);
    }

    pub fn got_links(&mut self, p: String, v: Vec<String>, cx: &mut Context<Self>) {
        let g = self.n.grid.cols.iter_mut().flat_map(|c| &mut c.panes).flat_map(|p| &mut p.tabs).filter_map(|l| l.note.as_mut());
        for n in self.n.note.as_mut().into_iter().chain(g).filter(|n| n.path == p) {
            // A private note's name stays out of sight until it is unlocked.
            n.links = v.iter().filter(|l| self.n.open || !self.n.shut.contains(*l)).cloned().collect();
            cx.notify();
        }
    }

    pub fn leave_note(&mut self, cx: &mut Context<Self>) {
        self.n.pop = None;
        self.save_canvas(cx);
        // The window is needed to save text, so ask for it on the way out.
        self.tx.try_send(Msg::Go("note-save".into())).ok();
    }

    pub fn enter_files(&mut self, v: View) {
        if v == View::Notes {
            self.tx.try_send(Msg::Go("tabs-load".into())).ok();
        }
    }

    pub fn note_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.n.pop.take().is_some() {
            if let Some(n) = &self.n.note {
                n.ed.clone().update(cx, |e, cx| e.focus(window, cx));
            }
            return true;
        }
        self.on_canvas() && self.canvas_escape(window, cx)
    }

    // ---- saving ----------------------------------------------------------------------------

    fn note_changed(&mut self, ed: Entity<EditorState>, window: &mut Window, cx: &mut Context<Self>) {
        let k = self.ink(cx);
        let Some(n) = self.n.note.as_mut().filter(|n| n.ed == ed) else { return };
        let text = ed.read(cx).value().to_string();
        n.marks.set(styles(&text, k), cx);
        n.md = None;
        let was = n.dirty;
        n.dirty = text != n.base;
        self.look_for_link(&text, cx);
        if self.n.note.as_ref().is_some_and(|n| n.dirty) && !was {
            cx.spawn_in(window, async move |t, cx| {
                cx.background_executor().timer(Duration::from_millis(800)).await;
                t.update_in(cx, |t, w, cx| {
                    t.save_tabs(w, cx);
                    t.name_it(false, w, cx)
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    /// Everything typed, in whichever tab.
    fn save_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_note(window, cx);
        self.each_leaf(|t| {
            t.save_note(window, cx);
            t.save_canvas(cx);
        });
    }

    pub fn save_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.n.note.as_ref().is_some_and(|n| n.path.starts_with(SEALED)) {
            return self.keep_note(cx);
        }
        let (Some(v), Some(n)) = (self.vault.clone(), self.n.note.as_mut()) else { return };
        if !n.dirty || n.clash.is_some() {
            return;
        }
        let text = n.ed.read(cx).value().to_string();
        n.dirty = false;
        let path = n.path.clone();
        match v.write(&n.path, &text, Some(&hash(&n.base))) {
            Ok(Saved::Ok(_)) => {
                n.base = text;
                // The same note in another pane follows.
                self.each_leaf(|t| if t.n.note.as_ref().is_some_and(|n| n.path == path && !n.dirty) { t.leaf_changed(window, cx) });
            }
            Ok(Saved::Changed(theirs)) => match vault::merge(&n.base, &text, &theirs) {
                Some(both) => {
                    // Changed yet again in between: still unsaved, so it is tried once more.
                    n.dirty = true;
                    if let Ok(Saved::Ok(_)) = v.write(&n.path, &both, Some(&hash(&theirs))) {
                        n.dirty = false;
                        let at = n.ed.read(cx).cursor();
                        n.base = both.clone();
                        n.ed.clone().update(cx, |e, cx| {
                            e.replace_ranges([(0..text.len(), both.as_str())], window, cx);
                            let at = both.floor_char_boundary(at);
                            e.set_selected_range(at..at, cx);
                        });
                        self.say("Changed elsewhere too; both edits are in", cx);
                    } else {
                        cx.spawn_in(window, async move |t, cx| {
                            cx.background_executor().timer(Duration::from_millis(800)).await;
                            t.update_in(cx, |t, w, cx| {
                    t.save_tabs(w, cx);
                    t.name_it(false, w, cx)
                })
                .ok();
                        })
                        .detach();
                    }
                }
                None => {
                    n.clash = Some(theirs);
                    cx.notify();
                }
            },
            Err(e) => {
                // Gone from disk (renamed or deleted in Obsidian): put the words back.
                let e = e.to_string();
                n.dirty = true;
                self.say(format!("Could not save: {e}"), cx);
            }
        }
    }

    /// The app or window is going away: everything still unsaved goes to disk now. A note
    /// changed at the same spot elsewhere is kept beside the other one.
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        self.lay.save();
        self.save_pad(cx);
        self.save_detail(cx);
        self.save_canvas(cx);
        self.each_leaf(|t| {
            t.save_canvas(cx);
            t.flush_note(cx);
        });
        self.keep_tabs();
        if self.view == View::Vault {
            // Saves what is open, and shuts it.
            return self.lock_vault(cx);
        }
        self.flush_note(cx);
    }

    fn flush_note(&mut self, cx: &mut Context<Self>) {
        let (Some(v), Some(n)) = (self.vault.clone(), self.n.note.as_mut()) else { return };
        if !std::mem::replace(&mut n.dirty, false) {
            return;
        }
        let text = n.ed.read(cx).value().to_string();
        let aside = |v: &vault::Vault, text: &str| {
            v.write(&v.fresh("", &format!("{} (from this Mac)", vault::stem(&n.path)), "md"), text, None).ok();
        };
        match v.write(&n.path, &text, Some(&hash(&n.base))) {
            Ok(Saved::Ok(_)) => n.base = text,
            Ok(Saved::Changed(theirs)) => match vault::merge(&n.base, &text, &theirs) {
                Some(both) if n.clash.is_none() => {
                    if !matches!(v.write(&n.path, &both, Some(&hash(&theirs))), Ok(Saved::Ok(_))) {
                        aside(&v, &text)
                    }
                }
                _ => aside(&v, &text),
            },
            Err(_) => aside(&v, &text),
        }
    }

    fn settle_clash(&mut self, mine: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(v), Some(n)) = (self.vault.clone(), self.n.note.as_mut()) else { return };
        let Some(theirs) = n.clash.take() else { return };
        if mine {
            let text = n.ed.read(cx).value().to_string();
            // Theirs is kept in the versions folder by `write`.
            if let Ok(Saved::Ok(_)) = v.write(&n.path, &text, Some(&hash(&theirs))) {
                n.base = text;
            }
        } else {
            let len = n.ed.read(cx).value().len();
            n.base = theirs.clone();
            n.ed.clone().update(cx, |e, cx| e.replace_ranges([(0..len, theirs.as_str())], window, cx));
        }
        cx.notify();
    }

    pub fn new_note(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.vault.clone() else { return self.say("No vault here to put it in", cx) };
        let (dir, name) = name.rsplit_once('/').unwrap_or(("", name));
        let p = v.fresh(dir, name, "md");
        match v.write(&p, "", None) {
            Ok(_) => {
                self.added(&p);
                self.open_file(&p, window, cx);
                // Straight to the page; its first line becomes its name.
                if name.is_empty() || name == "Untitled" {
                    self.n.nameless = Some(p);
                }
                if let Some(n) = &mut self.n.note {
                    n.reading = false;
                }
                self.start_typing(window, cx);
            }
            Err(e) => self.say(e.to_string(), cx),
        }
    }

    /// Name a new note after its first line, once that is written. `whole`: it is as written
    /// as it will be for now.
    fn name_it(&mut self, whole: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.n.nameless.clone() else { return };
        // Being named by hand, or gone from in front: hands off.
        if self.edit.is_some() || self.n.note.as_ref().is_none_or(|n| n.path != p || n.unsaved()) {
            return;
        }
        let text = self.n.note.as_ref().map(|n| n.ed.read(cx).value().to_string()).unwrap_or_default();
        let (Some(name), Some(v)) = (crate::compose::first_line(&text, whole), self.vault.clone()) else { return };
        self.n.nameless = None;
        let to = v.fresh(p.rsplit_once('/').map_or("", |d| d.0), &name, "md");
        self.put_file(&p, &to, window, cx);
    }

    /// Known at once, without waiting for the vault to be read again.
    pub fn added(&mut self, p: &str) {
        self.files.push(vault::File { path: p.into(), mtime: tdx_core::store::now_ms(), size: 0 });
        vault::sort(&mut self.files);
        self.go.send(Job::Index(Box::new(self.b.clone()))).ok();
    }

    /// A task's words become a note, and the task links to it.
    pub fn note_from(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(v), Some(i)) = (self.vault.clone(), self.b.item(id).cloned()) else { return };
        let p = v.fresh("", &i.title, "md");
        if let Err(e) = v.write(&p, &i.body, None) {
            return self.say(e.to_string(), cx);
        }
        self.act(cx, |s| s.edit(id, "make a note", &[("body", serde_json::json!(format!("[[{}]]", vault::stem(&p))))]));
        self.detail = None;
        self.added(&p);
        self.open_file(&p, window, cx);
    }

    pub fn rename_file(&mut self, from: &str, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = from.strip_prefix(SEALED) {
            return self.sealed_rename(id, name, cx);
        }
        let dir = from.rsplit_once('/').map_or(String::new(), |d| format!("{}/", d.0));
        let to = format!("{dir}{}.{}", vault::clean_name(name), vault::ext(from));
        self.put_file(from, &to, window, cx);
    }

    /// Into another folder, "" for the top.
    pub fn move_file(&mut self, from: &str, dir: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = from.rsplit('/').next().unwrap_or(from);
        let to = if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") };
        self.n.grid.drag.set(false);
        if to != from && !from.is_empty() {
            self.put_file(from, &to, window, cx);
        }
    }

    fn put_file(&mut self, from: &str, to: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.vault.clone() else { return };
        if to == from {
            return;
        }
        self.save_tabs(window, cx);
        self.save_canvas(cx);
        let to = to.to_string();
        if let Err(e) = v.rename(from, &to) {
            return self.say(e.to_string(), cx);
        }
        // Every note that linked to it now links to the new name.
        let mut n = 0;
        for f in self.files.iter().filter(|f| (f.path.ends_with(".md") || f.path.ends_with(".canvas")) && f.path != from) {
            let Ok(t) = v.read(&f.path) else { continue };
            let new = if f.path.ends_with(".canvas") { t.replace(&serde_json::json!(from).to_string(), &serde_json::json!(to).to_string()) } else { vault::relink(&t, &self.files, from, &to) };
            if new != t && matches!(v.write(&f.path, &new, Some(&hash(&t))), Ok(Saved::Ok(_))) {
                n += 1;
            }
        }
        self.files.retain(|f| f.path != from);
        self.added(&to);
        self.tabs_renamed(from, &to);
        if n > 0 {
            self.say(format!("Renamed. {n} {} the new name", if n == 1 { "note now links to" } else { "notes now link to" }), cx);
        }
        cx.notify();
    }

    fn trash_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(v) = &self.vault else { return };
        match v.trash(path) {
            Ok(()) => {
                self.files.retain(|f| f.path != path);
                self.tabs_forget(path);
                self.go.send(Job::Index(Box::new(self.b.clone()))).ok();
                self.say(format!("Moved {} to the vault's .trash folder", vault::stem(path)), cx);
            }
            Err(e) => self.say(e.to_string(), cx),
        }
    }

    // ---- commands --------------------------------------------------------------------------

    /// Commands about files. True if it was one.
    pub fn run_file(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.on_canvas() && self.run_canvas(cmd, window, cx) {
            return true;
        }
        if self.run_tabs(cmd, window, cx) {
            return true;
        }
        let here = self.note_path().map(String::from);
        if let Some((verb, p)) = cmd.split_once(':') {
            match verb {
                "place" => self.go_place(p, window, cx),
                "goto" => match p.strip_prefix('?') {
                    Some(name) => self.new_note(name, window, cx),
                    None => self.open_file(p, window, cx),
                },
                "f-rename" if p.starts_with(SEALED) => {
                    let t = self.sealed_title(&p[SEALED.len()..]).unwrap_or_default();
                    self.begin(Edit::File(p.into()), &t, window, cx);
                }
                "f-vault" => {
                    self.v.take = Some(p.into());
                    self.vault_key(window, cx);
                }
                "f-rename" => {
                    self.open_file(p, window, cx);
                    self.begin(Edit::File(p.into()), vault::stem(p), window, cx);
                }
                "f-link" => cx.write_to_clipboard(ClipboardItem::new_string(format!("[[{}]]", vault::stem(p)))),
                "f-trash" => self.trash_file(p, cx),
                "f-finder" => {
                    if let Some(p) = self.vault.as_ref().and_then(|v| v.at(p).ok()) {
                        cx.reveal_path(&p);
                    }
                }
                "f-obsidian" => {
                    if let Some(p) = self.vault.as_ref().and_then(|v| v.at(p).ok()) {
                        cx.open_url(&format!("obsidian://open?path={}", docview::encode(&p.to_string_lossy())));
                    }
                }
                "tick" => {
                    let Some(n) = &self.n.note else { return true };
                    let text = n.ed.read(cx).value().to_string();
                    if let Some(r) = p.parse::<usize>().ok().and_then(|i| boxes(&text).get(i).cloned()) {
                        self.tick_box(&text, r.start, window, cx);
                    }
                }
                "cell" => self.run_page(p, cx),
                "f-new" => self.new_note(&format!("{p}/Untitled"), window, cx),
                _ => return false,
            }
            return true;
        }
        let on = |v: &str| here.as_ref().map(|p| format!("{v}:{p}"));
        let then = match cmd {
            "new-note" => {
                self.new_note("Untitled", window, cx);
                return true;
            }
            "new-canvas" => {
                self.new_canvas(window, cx);
                return true;
            }
            "note-save" => {
                self.each_leaf(|t| {
                    t.save_note(window, cx);
                    t.save_canvas(cx);
                });
                if self.view != View::Notes {
                    self.save_note(window, cx);
                }
                return true;
            }
            "note-back" | "note-on" => {
                let (from, to) = if cmd == "note-back" { (&mut self.n.back, &mut self.n.fwd) } else { (&mut self.n.fwd, &mut self.n.back) };
                if let Some(p) = from.pop() {
                    to.extend(here);
                    self.show_file(&p, true, window, cx);
                    self.keep_tabs();
                }
                return true;
            }
            "daily" => {
                self.daily(window, cx);
                return true;
            }
            "read" if matches!(self.view, View::Notes | View::Vault) => {
                self.toggle_read(window, cx);
                return true;
            }
            "follow" => {
                self.follow(window, cx);
                return true;
            }
            "view-leetcode" | "view-jobs" => {
                self.ship_view((cmd == "view-jobs") as usize, window, cx);
                return true;
            }
            "note-tasks" => {
                self.note_tasks(cx);
                return true;
            }
            "undo" | "redo" if matches!(self.view, View::Notes | View::Vault) && self.n.note.as_ref().is_some_and(|n| !n.reading) => {
                if let Some(n) = &self.n.note {
                    n.ed.clone().update(cx, |e, cx| e.focus(window, cx));
                }
                window.dispatch_action(if cmd == "undo" { Box::new(Undo) } else { Box::new(Redo) }, cx);
                return true;
            }
            "rename" if matches!(self.view, View::Notes | View::Vault) && here.is_some() && (self.on_canvas() || self.n.note.as_ref().is_none_or(|n| n.page.is_some())) => on("f-rename"),
            "note-reveal" => on("f-finder"),
            "note-obsidian" => on("f-obsidian"),
            "note-delete" => on("f-trash"),
            "note-vault" if self.view == View::Notes => on("f-vault"),
            _ => return false,
        };
        match then {
            Some(c) => self.run_file(&c, window, cx),
            None => {
                self.say("No note is open", cx);
                true
            }
        }
    }

    pub fn file_menu(&mut self, path: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let c = |v: &str| run(format!("{v}:{path}"));
        if let Some(id) = path.strip_prefix(SEALED) {
            return NativeMenu::new().menu("Rename…", c("f-rename")).separator().menu("Delete", run(format!("s-delete:{id}"))).show(at, window, cx);
        }
        let dir = path.rsplit_once('/').map_or("", |d| d.0);
        NativeMenu::new()
            .menu("Open", c("goto"))
            .menu("Open in a new tab", c("t-new"))
            .menu("Open to the right", c("t-right"))
            .menu("Open below", c("t-down"))
            .separator()
            .menu("Rename…", c("f-rename"))
            .menu("Copy link", c("f-link"))
            .menu("New note beside it", run(format!("f-new:{dir}")))
            .separator()
            .menu("Show in Finder", c("f-finder"))
            .menu("Open in Obsidian", c("f-obsidian"))
            .menu("Move into the Vault (encrypts it)", c("f-vault"))
            .separator()
            .menu("Move to trash", c("f-trash"))
            .show(at, window, cx);
    }

    /// Today's note, named and kept the way Obsidian's own daily notes are.
    fn daily(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.vault.clone() else { return };
        let set: serde_json::Value = std::fs::read_to_string(v.root.join(".obsidian/daily-notes.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let day: Vec<&str> = self.today.split('-').collect();
        let name = set["format"].as_str().filter(|f| f.contains("YYYY") && f.contains("MM") && f.contains("DD")).unwrap_or("YYYY-MM-DD").replace("YYYY", day[0]).replace("MM", day[1]).replace("DD", day[2]);
        // Any other letter is one of Obsidian's date words this does not know.
        let name = if name.contains(|c: char| c.is_ascii_alphabetic()) { self.today.clone() } else { name };
        let dir = set["folder"].as_str().unwrap_or("").trim_matches('/');
        let p = if dir.is_empty() { format!("{name}.md") } else { format!("{dir}/{name}.md") };
        if v.at(&p).is_ok_and(|p| !p.exists()) {
            if let Err(e) = v.write(&p, "", None) {
                return self.say(e.to_string(), cx);
            }
            self.added(&p);
        }
        self.open_file(&p, window, cx);
    }

    /// To a heading, by its number.
    fn jump(&mut self, i: usize, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(n) = &self.n.note else { return };
        if n.reading {
            // What comes before the first heading is the first piece.
            n.scroll.scroll_to_top_of_item(i + 1);
        } else {
            let text = n.ed.read(cx).value().to_string();
            let line = text[..at].matches('\n').count() as u32;
            n.ed.clone().update(cx, |e, cx| {
                e.focus(window, cx);
                e.set_cursor_position(gpui_kit::component::input::Position::new(line, 0), window, cx);
            });
            self.block(cx);
        }
        cx.notify();
    }

    fn toggle_read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_note(window, cx);
        let Some(n) = &mut self.n.note else { return };
        n.reading = !n.reading;
        if n.page.is_none() {
            self.lay.reading = n.reading;
            self.lay.save();
        }
        if n.reading {
            let text = n.ed.read(cx).value().to_string();
            n.page = crate::views::Page::open(&n.path, &text);
            window.focus(&self.focus, cx);
            self.load_page(cx);
        } else {
            n.ed.clone().update(cx, |e, cx| e.focus(window, cx));
        }
        cx.notify();
    }

    /// i, a, o or Enter on a note being read: edit it, ready to type. Leaving vim in Normal
    /// here would run the next word typed as commands. A cursor still at the very top goes
    /// past the front matter for i, and to the end for a and o.
    pub fn write_note(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Being edited already, only the keys are elsewhere: then the cursor stays put.
        let reading = self.n.note.as_ref().is_some_and(|n| n.reading);
        if reading {
            self.toggle_read(window, cx);
        }
        let at = self.cursor(cx);
        let Some(n) = self.n.note.as_ref().filter(|n| !n.reading) else { return };
        let ed = n.ed.clone();
        let text = ed.read(cx).value().to_string();
        let top = vault::front(&text).map_or(0, |f| text[4 + f.len() + 4..].find('\n').map_or(text.len(), |i| 4 + f.len() + 4 + i + 1));
        if !reading {
            ed.update(cx, |e, cx| e.focus(window, cx));
        } else if at < top || at == 0 {
            let to = if matches!(cmd, "sub" | "new") { text.trim_end().len().max(top) } else { top };
            ed.update(cx, |e, cx| e.set_selected_range(to..to, cx));
        }
        if self.lay.vim
            && let Some(k) = match cmd { "rename" => Some("i"), "sub" => Some("A"), "new" => Some("o"), _ => None }
        {
            self.vim_key(k, window, cx);
        }
    }

    /// Open the link under the cursor, or tick the task on its line.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(n) = &self.n.note else { return };
        let (text, at) = (n.ed.read(cx).value().to_string(), self.cursor(cx));
        match vault::link_at(&text, at) {
            Some((l, true)) => {
                let to = vault::resolve(&self.files, &l).map_or(format!("?{l}"), |f| f.path.clone());
                self.run_file(&format!("goto:{to}"), window, cx);
            }
            Some((u, false)) => cx.open_url(&u),
            None if vault::path_at(&text, at).is_some() => {
                let p = vault::path_at(&text, at).unwrap_or_default();
                self.go_place(&p, window, cx);
            }
            None => {
                let b = text[..at].rfind('\n').map_or(0, |i| i + 1);
                let l = text[b..].lines().next().unwrap_or("");
                let i = b + l.len() - l.trim_start().len();
                self.tick_box(&text, i + 3, window, cx);
            }
        }
    }

    /// A path written in a note: a note opens, a folder is listed, and anything else on this
    /// Mac is shown in Finder. Nothing is ever launched from here.
    fn go_place(&mut self, p: &str, window: &mut Window, cx: &mut Context<Self>) {
        let near = self.folder();
        match self.vault.as_ref().and_then(|v| vault::place(v, &self.files, p, &near)) {
            Some(Place::Note(p)) => self.open_file(&p, window, cx),
            Some(Place::Folder(d)) => self.open_pal(Pal::Folder(d), None, window, cx),
            Some(Place::Disk(p)) => cx.reveal_path(&p),
            None => self.say(format!("Nothing at {p}"), cx),
        }
    }

    /// The folder of the note or canvas in front, "" for the top.
    pub fn folder(&self) -> String {
        self.note_path().filter(|p| !p.starts_with(SEALED)).and_then(|p| p.rsplit_once('/')).map_or(String::new(), |d| d.0.into())
    }

    fn tick_box(&mut self, text: &str, at: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (Some(r), Some(n)) = (box_at(text, at), &self.n.note) else { return false };
        let new = if &text[r.clone()] == " " { "x" } else { " " };
        let c = self.cursor(cx);
        n.ed.clone().update(cx, |e, cx| {
            e.replace_ranges([(r, new)], window, cx);
            e.set_selected_range(c..c, cx);
        });
        self.tap(crate::motion::Tap::Land);
        true
    }

    /// Open checkboxes become tasks. Sending the same line twice adds nothing.
    fn note_tasks(&mut self, cx: &mut Context<Self>) {
        let Some(n) = &self.n.note else { return };
        if n.private {
            return self.say("This note is private, so its tasks stay in it", cx);
        }
        let (path, text) = (n.path.clone(), n.ed.read(cx).value().to_string());
        let mut added = 0;
        for l in text.lines().filter_map(|l| l.trim_start().strip_prefix("- [ ] ")).filter(|l| !l.trim().is_empty()) {
            let id = format!("note-{}", hash(&format!("{path}{l}")));
            let had = self.store.conn.query_row("SELECT 1 FROM capture WHERE id=?1", [&id], |_| Ok(())).is_ok();
            if !had && self.act(cx, |s| s.capture(&id, &format!("todo {l}"), "note", tdx_core::model::now_local())).is_some() {
                added += 1;
            }
        }
        self.say(if added == 0 { "Nothing new to add".to_string() } else { format!("Added {added} to the inbox") }, cx);
    }

    // ---- typing ----------------------------------------------------------------------------

    /// The cursor, or the start of the block drawn for it in vim's normal mode.
    fn cursor(&self, cx: &App) -> usize {
        self.n.note.as_ref().map_or(0, |n| {
            let e = n.ed.read(cx);
            let r = e.selected_range();
            if self.lay.vim && !r.is_empty() { r.start } else { e.cursor() }
        })
    }

    /// Draw the block cursor and the visual selection. The editor's own selection is only drawn
    /// in the front window, and too faintly to be a cursor.
    fn spot(&mut self, cx: &mut Context<Self>) {
        let g = self.tab().go;
        let k = Ink::of(cx).accent(g.0, g.1, g.2);
        let vim = self.lay.vim;
        let Some(n) = &mut self.n.note else { return };
        let r = n.ed.read(cx).selected_range();
        let v = match n.vim.mode {
            _ if !vim || r.is_empty() => vec![],
            Mode::Normal if n.ed.read(cx).value().get(r.clone()).is_some_and(|s| s.chars().count() == 1) => vec![TextDecoration::new(r, HighlightStyle { color: Some(k.on_go), background_color: Some(k.go), ..Default::default() })],
            Mode::Visual | Mode::Line => vec![TextDecoration::new(r, HighlightStyle { background_color: Some(k.go.opacity(0.3)), ..Default::default() })],
            _ => vec![],
        };
        if n.spot.1.len() != v.len() || n.spot.1.iter().zip(&v).any(|(a, b)| a.range != b.range || a.style != b.style) {
            n.spot.1 = v.clone();
            n.spot.0.set(v, cx);
        }
    }

    /// Show the block cursor of vim's normal mode as a selected letter.
    fn block(&mut self, cx: &mut Context<Self>) {
        let Some(n) = self.n.note.as_ref().filter(|n| self.lay.vim && n.vim.mode == Mode::Normal) else { return };
        n.ed.clone().update(cx, |e, cx| {
            let t = e.value();
            let c = e.selected_range().start.min(t.len());
            let w = t[c..].chars().next().filter(|c| *c != '\n').map_or(0, |c| c.len_utf8());
            e.set_selected_range(c..c + w, cx);
        });
    }

    /// Keys while the editor has them: the link list, then vim. True if used.
    pub fn note_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.note_focused(window, cx) {
            return false;
        }
        let m = &k.modifiers;
        if let Some(p) = &mut self.n.pop {
            let len = p.names.len().max(1);
            match k.key.as_str() {
                "down" => p.sel = (p.sel + 1) % len,
                "up" => p.sel = (p.sel + len - 1) % len,
                "enter" | "tab" if !p.names.is_empty() => {
                    let s = p.sel;
                    self.pick_link(s, window, cx);
                }
                "left" | "right" | "home" | "end" => {
                    self.n.pop = None;
                    cx.notify();
                    return false;
                }
                _ => return false,
            }
            cx.notify();
            return true;
        }
        if m.platform && k.key == "enter" {
            self.follow(window, cx);
            return true;
        }
        if !self.lay.vim || m.platform || m.alt || m.function {
            return false;
        }
        let key = if m.control {
            format!("ctrl-{}", k.key)
        } else {
            match &k.key_char {
                Some(c) if c.chars().count() == 1 && !c.chars().all(char::is_control) && k.key != "space" => c.clone(),
                _ if m.shift && k.key.len() == 1 => k.key.to_uppercase(),
                _ => k.key.clone(),
            }
        };
        self.vim_key(&key, window, cx)
    }

    fn vim_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(n) = &mut self.n.note else { return false };
        if n.vim.mode == Mode::Insert && key != "escape" && key != "ctrl-[" {
            n.vim.key(key, "", 0);
            // A new line in a list starts with its bullet; an empty bullet ends the list.
            return key == "enter" && self.enter(window, cx);
        }
        let ed = n.ed.clone();
        let text = ed.read(cx).value().to_string();
        let sel = ed.read(cx).selected_range();
        let block = text[sel.start.min(text.len())..].chars().next().map_or(0, |c| c.len_utf8());
        let mut cur = if sel.is_empty() { ed.read(cx).cursor() } else { sel.start };
        match n.vim.mode {
            Mode::Visual | Mode::Line => cur = n.at,
            // Text selected with the mouse is a visual selection.
            Mode::Normal if sel.len() > block => {
                n.vim.key("v", &text, sel.start);
                cur = text[..sel.end].char_indices().next_back().map_or(sel.start, |c| c.0);
            }
            _ => {}
        }
        // As in vim-vinegar: up to the folder this note is in.
        if key == "-" && n.vim.mode == Mode::Normal {
            self.run("folder", window, cx);
            return true;
        }
        if key == "." && n.vim.mode == Mode::Normal {
            let keys = n.vim.repeat();
            n.vim.replay(true);
            for k in keys {
                let ins = self.n.note.as_ref().is_some_and(|n| n.vim.mode == Mode::Insert);
                if ins && k != "escape" {
                    let c = self.cursor(cx);
                    let s = match k.as_str() { "space" => " ", "enter" => "\n", "tab" => "\t", k if k.chars().count() == 1 => k, _ => "" };
                    ed.update(cx, |e, cx| {
                        if k == "backspace" {
                            let p = e.value()[..c].char_indices().next_back().map_or(0, |x| x.0);
                            e.replace_ranges([(p..c, "")], window, cx);
                            e.set_selected_range(p..p, cx);
                        } else {
                            e.replace_ranges([(c..c, s)], window, cx);
                            e.set_selected_range(c + s.len()..c + s.len(), cx);
                        }
                    });
                } else {
                    self.vim_key(&k, window, cx);
                }
            }
            if let Some(n) = &mut self.n.note {
                n.vim.replay(false);
            }
            return true;
        }
        let Some(o) = n.vim.key(key, &text, cur) else { return false };
        if key == "y" || key == "d" {
            let y = n.vim.yank.0.clone();
            if !y.is_empty() && n.vim.mode == Mode::Normal && (o.to.is_some() && key == "y") {
                cx.write_to_clipboard(ClipboardItem::new_string(y));
            }
        }
        if o.undo || o.redo {
            window.dispatch_action(if o.undo { Box::new(Undo) } else { Box::new(Redo) }, cx);
            return true;
        }
        if o.find {
            ed.update(cx, |e, cx| e.open_search(false, cx));
            return true;
        }
        if let Some(e) = o.edit {
            ed.update(cx, |x, cx| x.replace_ranges([e], window, cx));
        }
        if let Some(to) = o.to {
            let text = ed.read(cx).value().to_string();
            let at = text.floor_char_boundary(n.vim.head(to.start));
            n.at = at;
            let show = n.vim.show(&text, at);
            ed.update(cx, |e, cx| e.set_selected_range(show, cx));
        }
        self.block(cx);
        cx.notify();
        true
    }

    /// Enter in a list. True if it was dealt with here.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(n) = &self.n.note else { return false };
        let (text, r) = (n.ed.read(cx).value().to_string(), n.ed.read(cx).selected_range());
        let b = text[..r.start].rfind('\n').map_or(0, |i| i + 1);
        let line = &text[b..r.start];
        let lead = vim::lead(line);
        if lead.trim().is_empty() || !r.is_empty() {
            return false;
        }
        // Only the bullet and nothing after it.
        let bare = line.trim_start().trim_end().trim_start_matches(['-', '*', '+', '>', '[', ']', 'x', ' ', '.', ')']).trim_start_matches(|c: char| c.is_ascii_digit()).trim_matches(['.', ' ']).is_empty();
        let (r, s) = if bare { (b..r.start, String::new()) } else { (r.clone(), format!("\n{lead}")) };
        n.ed.clone().update(cx, |e, cx| {
            let to = r.start + s.len();
            e.replace_ranges([(r, s)], window, cx);
            e.set_selected_range(to..to, cx);
        });
        true
    }

    fn look_for_link(&mut self, text: &str, cx: &mut Context<Self>) {
        let at = self.cursor(cx).min(text.len());
        self.n.pop = None;
        let at = text.floor_char_boundary(at);
        let line = &text[text[..at].rfind('\n').map_or(0, |i| i + 1)..at];
        let Some(i) = line.rfind("[[").filter(|i| !line[*i..].contains("]]")) else { return };
        let q = line[i + 2..].to_lowercase();
        if q.contains(['|', '#']) {
            return;
        }
        let mut v: Vec<(bool, i64, String, String)> = self
            .files
            .iter()
            .filter(|f| self.n.open || !self.n.shut.contains(&f.path))
            .filter_map(|f| {
                let name = f.name().to_string();
                let l = name.to_lowercase();
                l.contains(&q).then(|| (!l.starts_with(&q), -f.mtime, if vault::is_image(&f.path) { f.path.rsplit('/').next().unwrap_or("").to_string() } else { name }, f.path.clone()))
            })
            .collect();
        v.sort();
        v.truncate(8);
        if !v.is_empty() {
            self.n.pop = Some(Pop { from: at - (line.len() - i - 2), sel: 0, names: v.into_iter().map(|x| (x.2, x.3)).collect() });
        }
    }

    fn pick_link(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(p), Some(n)) = (self.n.pop.take(), &self.n.note) else { return };
        let Some((name, _)) = p.names.get(i) else { return };
        n.ed.clone().update(cx, |e, cx| {
            let t = e.value();
            let c = e.cursor();
            // The cursor may have been moved out of the link since the list opened.
            if c < p.from || t.get(p.from..c).is_none_or(|s| s.contains(['\n', ']'])) {
                return;
            }
            let shut = t[c..].starts_with("]]");
            let s = if shut { name.clone() } else { format!("{name}]]") };
            let to = p.from + name.len() + 2;
            e.replace_ranges([(p.from..c, s)], window, cx);
            e.set_selected_range(to..to, cx);
            e.focus(window, cx);
        });
        self.n.pop = None;
        cx.notify();
    }

    /// A pasted or dropped picture is shrunk, stored in the vault and embedded here.
    pub fn note_paste(&mut self, c: &ClipboardItem, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(v) = self.vault.clone() else { return false };
        for e in c.entries() {
            let bytes = match e {
                ClipboardEntry::Image(i) => Some(i.bytes().to_vec()),
                ClipboardEntry::ExternalPaths(p) => p.paths().first().filter(|p| vault::is_image(&p.to_string_lossy())).and_then(|p| std::fs::read(p).ok()),
                _ => None,
            };
            let Some(b) = bytes else { continue };
            if self.n.note.as_ref().is_some_and(|n| n.path.starts_with(SEALED)) {
                let Some(s) = self.sealed_picture(&b) else { return true };
                let ed = self.n.note.as_ref().unwrap().ed.clone();
                ed.update(cx, |e, cx| {
                    let r = e.selected_range();
                    e.replace_ranges([(r, s)], window, cx);
                });
                self.vault_synced(cx);
                return true;
            }
            match v.attach(&b) {
                Ok(p) => {
                    self.added(&p);
                    if let Some(n) = &self.n.note {
                        let s = format!("![[{}]]", p.rsplit('/').next().unwrap_or(&p));
                        n.ed.clone().update(cx, |e, cx| {
                            let r = e.selected_range();
                            e.replace_ranges([(r, s)], window, cx);
                        });
                    }
                }
                Err(e) => self.say(e.to_string(), cx),
            }
            return true;
        }
        false
    }

    // ---- drawing ---------------------------------------------------------------------------

    /// What is in one tab.
    pub fn render_file(&mut self, k: Ink, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.n.canvas.is_some() && self.view == View::Notes {
            return self.render_canvas(k, window, cx);
        }
        if let Some(p) = self.n.want.clone() {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(tile("lock", Some("slate"), 56., k))
                .child(chicago(vault::stem(&p).to_string()).text_size(px(17.)))
                .child(div().text_color(k.soft).child("This note is private."))
                .child(div().id("unlock").px_3().py_1().border_2().border_color(k.ink).cursor_pointer().hover(|d| d.bg(k.ink).text_color(k.paper)).child(chicago("Unlock with Touch ID")).on_click(cx.listener(|t, _, _, cx| t.unlock(cx))))
                .into_any_element();
        }
        if self.n.note.is_none() {
            return self.notes_home(k, cx);
        }
        let head = self.note_head(k, cx);
        let me = cx.entity().downgrade();
        let files = &self.files;
        let mapped = self.lay.outline && self.n.grid.drawing == self.n.grid.act;
        let n = self.n.note.as_mut().unwrap();
        let mapped = mapped && n.page.is_none();
        let body = if n.reading && n.page.is_some() {
            self.render_page(k, window, cx)
        } else if n.reading {
            let md = n.md.get_or_insert_with(|| vault::to_markdown(files, &n.ed.read(cx).value())).clone();
            let path = n.path.clone();
            // With the outline open each heading starts a piece of its own, so it can be found.
            let mut cuts = vec![0];
            if mapped {
                cuts.extend(heads(&md).iter().map(|h| h.2));
            }
            cuts.push(md.len());
            let last = cuts.len() - 2;
            let pieces: Vec<_> = cuts.windows(2).enumerate().map(|(i, w)| {
                let (part, before) = (md[w[0]..w[1]].to_string(), boxes(&md[..w[0]]).len());
                let id = if mapped { format!("note-{path}-{i}") } else { format!("note-{path}") };
                div().w_full().child(div().mx_auto().max_w(px(760.)).px_6().pt(px(if i == 0 { 20. } else { 8. })).when(i == last, |d| d.pb(px(120.))).text_size(px(15.)).line_height(px(24.)).child(docview::view(SharedString::from(id), &part, k).on_task_toggle({
                    let part = part.clone();
                    move |e, w, cx| w.dispatch_action(run(format!("tick:{}", before + boxes(&part).iter().take_while(|b| b.end <= e.marker_range().start).count())), cx)
                })))
            }).collect();
            div()
                .id(SharedString::from(format!("read-{path}")))
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&n.scroll)
                .on_click(cx.listener(|t, e: &ClickEvent, w, cx| if e.click_count() == 2 { t.run("read", w, cx) }))
                .children(pieces)
                .into_any_element()
        } else {
            let ed = n.ed.clone();
            let private = n.path.starts_with(SEALED);
            let paste = me.clone();
            div()
                .size_full()
                .flex()
                .justify_center()
                .on_mouse_up(MouseButton::Left, cx.listener(|t, e: &MouseUpEvent, w, cx| {
                    let Some(n) = &t.n.note else { return };
                    let (text, r) = (n.ed.read(cx).value().to_string(), n.ed.read(cx).selected_range());
                    if e.modifiers.platform {
                        t.follow(w, cx);
                    } else if r.is_empty() && e.click_count == 1 && !t.tick_box(&text, r.start, w, cx) && t.lay.vim {
                        t.block(cx);
                    }
                }))
                .bg(k.desk)
                .child(
                    // A sheet of paper on the desk. What is private is prose, so it gets a prose letter.
                    div().w_full().max_w(px(820.)).h_full().flex().flex_col().bg(k.sheet).border_x_1().border_color(k.edge).child(crate::compose::ruler(k, 28.)).child(
                        div().flex_1().min_h_0().px_4().pt_2().line_height(px(23.)).child(
                            Editor::new(&ed).font_family(if private { ".SystemUIFont" } else { "Menlo" }).text_size(px(if private { 15.5 } else { 14.5 })).appearance(false).bordered(false).h(relative(1.)).on_paste(move |c, w, cx| paste.update(cx, |t, cx| t.note_paste(c, w, cx)).unwrap_or(false)),
                        ),
                    ),
                )
                .into_any_element()
        };
        let n = self.n.note.as_ref().unwrap();
        let map = mapped.then(|| {
            let hs = heads(&n.ed.read(cx).value());
            div().id("map").w(px(200.)).h_full().flex_none().overflow_y_scroll().border_l_1().border_color(k.rule).bg(k.panel).py_2().when(hs.is_empty(), |d| d.child(div().px_3().text_color(k.soft).child("No headings yet. A line starting with # is one."))).children(hs.into_iter().enumerate().map(|(i, (deep, name, at))| {
                div().id(("h", i)).pl(px(10. + (deep - 1) as f32 * 10.)).pr_2().py(px(3.)).text_size(px(12.5)).when(deep > 2, |d| d.text_color(k.soft)).cursor_pointer().hover(|d| d.bg(k.hover)).child(div().truncate().child(name)).on_click(cx.listener(move |t, _, w, cx| t.jump(i, at, w, cx)))
            }))
        });
        let me = cx.weak_entity();
        let bar = (!n.reading).then(|| crate::compose::bar(k, false, move |what, w, cx| {
            me.update(cx, |t, cx| t.format(what, w, cx)).ok();
        }));
        let foot = (!n.links.is_empty() && n.page.is_none()).then(|| {
            div().flex_none().px_4().py(px(6.)).flex().flex_wrap().gap_2().items_center().border_t_1().border_color(k.rule).bg(k.panel).child(pix("link", 16.)).child(chicago("Linked from")).children(n.links.iter().take(12).map(|l| {
                let p = l.clone();
                div().id(SharedString::from(format!("bl-{l}"))).px_2().border_1().border_color(k.rule).cursor_pointer().hover(|d| d.bg(k.hover)).child(vault::stem(l).to_string()).on_click(cx.listener(move |t, _, w, cx| match p.strip_prefix("item:") {
                    Some(id) => t.open(id, w, cx),
                    None => t.open_file(&p, w, cx),
                }))
            }))
        });
        let clash = n.clash.is_some().then(|| {
            let b = |id: &'static str, s: &'static str| div().id(id).px_2().py(px(2.)).border_1().border_color(black()).cursor_pointer().hover(|d| d.bg(black()).text_color(white())).child(chicago(s));
            div()
                .flex_none()
                .px_4()
                .py_2()
                .flex()
                .gap_3()
                .items_center()
                .bg(k.today)
                .text_color(black())
                .child(pix("warning", 16.))
                .child(div().flex_1().child("The same lines were changed somewhere else. Nothing is saved until you pick; the other one is kept in the versions folder."))
                .child(b("mine", "Keep this one").on_click(cx.listener(|t, _, w, cx| t.settle_clash(true, w, cx))))
                .child(b("theirs", "Take the other").on_click(cx.listener(|t, _, w, cx| t.settle_clash(false, w, cx))))
        });
        div().size_full().flex().flex_col().bg(k.paper).child(head).children(clash).children(bar).child(div().flex_1().min_h_0().w_full().flex().child(div().flex_1().min_w_0().h_full().child(body)).children(map)).children(foot).children(self.link_list(k, cx)).into_any_element()
    }

    fn note_head(&self, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let n = self.n.note.as_ref().unwrap();
        let b = |name: &'static str, cmd: &'static str, on: bool| div().id(cmd).p(px(5.)).when(on, |d| d.cursor_pointer().hover(|d| d.bg(k.hover))).when(!on, |d| d.opacity(0.3)).child(self.cap(cmd, name, k)).tooltip(self.tip(cmd)).on_click(cx.listener(move |t, _, w, cx| t.run(cmd, w, cx)));
        let naming = self.edit == Some(Edit::File(n.path.clone()));
        let title = match n.path.strip_prefix(SEALED) {
            Some(id) => self.sealed_title(id).unwrap_or_default(),
            None => vault::stem(&n.path).to_string(),
        };
        let mode = (self.lay.vim && !n.reading).then(|| match n.vim.mode {
            Mode::Normal => ("NORMAL", "blue"),
            Mode::Insert => ("INSERT", "green"),
            _ => ("VISUAL", "purple"),
        });
        let words = tdx_core::reader::words(&n.ed.read(cx).value());
        let path = n.path.clone();
        div()
            .h(px(36.))
            .flex_none()
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .bg(k.paper)
            .border_b_1()
            .border_color(k.rule)
            .child(b("back", "note-back", !self.n.back.is_empty()))
            .child(b("forward", "note-on", !self.n.fwd.is_empty()))
            // Each folder on the way here can be opened to look around in.
            .children((!n.path.starts_with(SEALED)).then(|| {
                let dir = n.path.rsplit_once('/').map_or("", |d| d.0);
                let step = |to: String, what: AnyElement| div().id(SharedString::from(format!("up-{to}"))).px(px(5.)).h(px(24.)).flex().items_center().cursor_pointer().hover(|d| d.bg(k.hover).text_color(k.ink)).child(what).on_click(cx.listener(move |t, e: &ClickEvent, w, cx| t.open_pal(Pal::Folder(to.clone()), Some(e.position()), w, cx)));
                let mut v = vec![step(String::new(), self.cap("folder", "folder", k)).tooltip(self.tip("folder")).into_any_element()];
                let mut at = String::new();
                for s in dir.split('/').filter(|s| !s.is_empty()) {
                    at = if at.is_empty() { s.into() } else { format!("{at}/{s}") };
                    v.push(div().text_color(k.faint).child("/").into_any_element());
                    v.push(step(at.clone(), s.to_string().into_any_element()).into_any_element());
                }
                v.push(div().text_color(k.faint).child("/").into_any_element());
                div().flex().items_center().min_w(px(40.)).flex_shrink(1.).overflow_hidden().text_color(k.soft).children(v)
            }))
            .child(if naming {
                div().flex_1().child(Input::new(&self.input).appearance(false).bordered(false).h(px(26.))).into_any_element()
            } else {
                let p = path.clone();
                div().id("title").px_1().min_w(px(110.)).flex_shrink(0.2).truncate().cursor_text().hover(|d| d.bg(k.hover)).child(chicago(title.clone()).text_size(px(14.))).on_click(cx.listener(move |t, _, w, cx| t.begin(Edit::File(p.clone()), &title, w, cx))).into_any_element()
            })
            .when(n.private, |d| d.child(pix("lock", 16.)))
            .when(!naming, |d| d.child(div().flex_1()))
            .child(div().text_size(px(12.)).text_color(k.soft).min_w_0().flex_shrink(4.).truncate().child(if n.dirty { "saving…".to_string() } else { format!("{words} words") }))
            .children(mode.map(|(m, c)| div().px(px(5.)).flex_none().bg(k.solid(c).0).text_color(k.solid(c).1).child(chicago(m).text_size(px(11.)))))
            .child(
                div().id("mode").px_2().h(px(24.)).flex().items_center().flex_none().border_1().border_color(k.ink).cursor_pointer().hover(|d| d.bg(k.ink).text_color(k.paper)).child(chicago(match (n.reading, n.page.is_some()) { (true, true) => "Edit view", (true, _) => "Edit", _ => "Read" })).tooltip(self.tip("read")).on_click(cx.listener(|t, _, w, cx| t.run("read", w, cx))),
            )
            .child(div().id("more").p(px(5.)).cursor_pointer().hover(|d| d.bg(k.hover)).child(pix("more", 16.)).on_click(cx.listener(move |t, e: &ClickEvent, w, cx| t.file_menu(&path, e.position(), w, cx))))
    }

    fn link_list(&self, k: Ink, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (p, n) = (self.n.pop.as_ref()?, self.n.note.as_ref()?);
        let at = n.ed.read(cx).range_to_bounds(&(p.from..p.from))?;
        Some(deferred(anchored().position(at.bottom_left() + point(px(0.), px(4.))).snap_to_window().child(div().w(px(320.)).bg(k.sheet).border_2().border_color(k.ink).shadow_lg().occlude().children(p.names.iter().enumerate().map(|(i, (name, path))| {
            let on = i == p.sel;
            div()
                .id(i)
                .px_2()
                .py(px(4.))
                .flex()
                .gap_2()
                .items_center()
                .cursor_pointer()
                .when(on, |d| d.bg(k.go).text_color(k.on_go))
                .child(pix(if vault::is_image(path) { "image" } else { "doc" }, 16.))
                .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                .child(div().text_size(px(11.5)).text_color(if on { k.on_go } else { k.soft }).child(path.rsplit_once('/').map_or(String::new(), |d| d.0.to_string())))
                .on_mouse_down(MouseButton::Left, cx.listener(move |t, _, w, cx| {
                    cx.stop_propagation();
                    t.pick_link(i, w, cx)
                }))
        })))))
    }

    /// Nothing open: what you touched last, and the specialised views.
    fn notes_home(&self, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        if self.vault.is_none() {
            return div().p_6().text_color(k.soft).child("No Obsidian vault was found on this Mac. Put its path in a file called “vault” in the data folder.").into_any_element();
        }
        let mut v: Vec<&vault::File> = self.files.iter().filter(|f| (f.path.ends_with(".md") || f.path.ends_with(".canvas")) && !self.pages.iter().any(|p| p.0 == f.path) && (self.n.open || !self.n.shut.contains(&f.path))).collect();
        v.sort_by_key(|f| -f.mtime);
        let card = |id: String, icon: AnyElement, name: String, sub: String| div().id(SharedString::from(id)).w(px(224.)).h(px(64.)).p_2().flex().gap_2().items_center().bg(k.sheet).border_1().border_color(k.rule).cursor_pointer().hover(|d| d.border_color(k.go).bg(k.hover)).child(icon).child(div().flex_1().min_w_0().child(div().line_clamp(2).child(name)).child(div().truncate().text_size(px(11.5)).text_color(k.soft).child(sub)));
        let now = tdx_core::store::now_ms();
        let ago = |t: i64| match (now - t) / 60_000 { m if m < 60 => format!("{} min ago", m.max(1)), m if m < 1440 => format!("{} h ago", m / 60), m => format!("{} d ago", m / 1440) };
        let recent: Vec<_> = v.iter().take(18).map(|f| {
            let p = f.path.clone();
            let icon = if f.path.ends_with(".canvas") { "canvas" } else { "doc" };
            card(format!("r-{p}"), pix(icon, 32.), f.name().into(), ago(f.mtime)).on_click(cx.listener(move |t, e: &ClickEvent, w, cx| if e.modifiers().platform { t.new_tab(&p, w, cx) } else { t.open_file(&p, w, cx) }))
        }).collect();
        let pages: Vec<_> = self.pages.iter().map(|(p, name, icon)| {
            let p2 = p.clone();
            card(format!("v-{p}"), tile(icon, Some("teal"), 40., k).into_any_element(), name.clone(), "view".into()).on_click(cx.listener(move |t, _, w, cx| t.open_file(&p2, w, cx)))
        }).collect();
        let b = |cmd: &'static str, s: String| div().id(cmd).px_3().py_1().border_2().border_color(k.ink).cursor_pointer().hover(|d| d.bg(k.ink).text_color(k.paper)).child(chicago(s)).on_click(cx.listener(move |t, _, w, cx| t.run(cmd, w, cx)));
        div()
            .id("notes-home")
            .size_full()
            .overflow_y_scroll()
            .p_6()
            .child(div().flex().gap_2().child(b("new-note", format!("New note  {}", self.key("new-note")))).child(b("new-canvas", "New canvas".into())).child(b("files", format!("Go to…  {}", self.key("files")))))
            .when(pages.is_empty(), |d| d.child(div().pt_4().flex().gap_2().items_center().child(b("view-leetcode", "Add a LeetCode tracker".into())).child(b("view-jobs", "Add a job tracker".into())).child(div().text_color(k.soft).child("Views are notes you can edit; these two are examples."))))
            .when(!pages.is_empty(), |d| d.child(div().pt_6().pb_2().child(chicago("Views").text_size(px(15.)))).child(div().flex().flex_wrap().gap_2().children(pages)))
            .child(div().pt_6().pb_2().child(chicago("Lately").text_size(px(15.))))
            .child(div().flex().flex_wrap().gap_2().children(recent))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn boxes_are_found_only_where_they_are() {
        let t = "a\n  - [ ] milk\n- [x] eggs\n- plain";
        let i = t.find("[ ]").unwrap();
        assert_eq!(box_at(t, i + 1), Some(i + 1..i + 2));
        // Letters wider than a byte, with the cursor anywhere, even inside one.
        for t in ["🚀", "- [ ] 🚀", "a—b", "é - [x] —"] {
            for i in 0..=t.len() + 1 {
                box_at(t, i);
            }
        }
        assert_eq!(box_at(t, i + 5), None);
        assert_eq!(box_at(t, t.find("[x]").unwrap() + 1).map(|r| &t[r]), Some("x"));
        assert_eq!(box_at(t, t.len()), None);
        assert_eq!(box_at("", 0), None);
        let t = "---\n# no: 1\n---\n# A\ntext\n```\n# not\n```\n### B [[c]]\n#tag\n# \n";
        assert_eq!(heads(t).into_iter().map(|h| (h.0, h.1, t[h.2..].starts_with('#'))).collect::<Vec<_>>(), [(1, "A".into(), true), (3, "B c".into(), true)]);
        assert_eq!(boxes("- [ ] a\n1. [x] b\n- [y] no\ntext - [ ] no\n> - [X] c").len(), 3);
    }
}
