//! Vim in every place where more than a line is written, and its cursor: a block in normal
//! mode, a thin line only while inserting. `vim.rs` decides what a key does; this does it.

use crate::{app::{Tdx, View}, vim::{self, Mode, Vim}};
use gpui_kit::{component::input::{EditorState, Redo, TextareaState, Undo}, *};
use std::ops::Range;

/// What vim needs from a text being written.
pub trait Text: Sized + Focusable + 'static {
    fn text(&self) -> String;
    fn sel(&self) -> Range<usize>;
    fn at(&self) -> usize;
    fn pick(&mut self, r: Range<usize>, cx: &mut Context<Self>);
    fn put(&mut self, r: Range<usize>, s: &str, window: &mut Window, cx: &mut Context<Self>);
    fn find(&mut self, _: &mut Context<Self>) {}
    fn place(&self, r: &Range<usize>) -> Option<Bounds<Pixels>>;
    fn frame(&self) -> Bounds<Pixels>;
}

macro_rules! text {
    ($t:ty, $put:expr $(, $find:expr)?) => {
        impl Text for $t {
            fn text(&self) -> String { self.value().to_string() }
            fn sel(&self) -> Range<usize> { self.selected_range() }
            fn at(&self) -> usize { self.cursor() }
            fn pick(&mut self, r: Range<usize>, cx: &mut Context<Self>) { self.set_selected_range(r, cx) }
            fn put(&mut self, r: Range<usize>, s: &str, window: &mut Window, cx: &mut Context<Self>) { $put(self, r, s, window, cx) }
            $(fn find(&mut self, cx: &mut Context<Self>) { $find(self, cx) })?
            fn place(&self, r: &Range<usize>) -> Option<Bounds<Pixels>> { self.range_to_bounds(r) }
            fn frame(&self) -> Bounds<Pixels> { self.input_bounds() }
        }
    };
}
text!(EditorState, |e: &mut EditorState, r, s: &str, w: &mut Window, cx: &mut Context<EditorState>| e.replace_ranges([(r, s)], w, cx), |e: &mut EditorState, cx: &mut Context<EditorState>| e.open_search(false, cx));
text!(TextareaState, |e: &mut TextareaState, r: Range<usize>, s: &str, w: &mut Window, cx: &mut Context<TextareaState>| {
    let t = e.value();
    let u = |i: usize| t[..i].encode_utf16().count();
    e.replace_text_in_range(Some(u(r.start)..u(r.end)), s, w, cx)
});

/// The key as vim names it.
pub fn name(k: &Keystroke) -> String {
    let m = &k.modifiers;
    if m.control {
        return format!("ctrl-{}", k.key);
    }
    match &k.key_char {
        Some(c) if c.chars().count() == 1 && !c.chars().all(char::is_control) && k.key != "space" => c.clone(),
        _ if m.shift && k.key.len() == 1 => k.key.to_uppercase(),
        _ => k.key.clone(),
    }
}

/// The cursor, or the start of the block drawn for it.
pub fn cursor<T: Text>(ed: &Entity<T>, cx: &App) -> usize {
    let e = ed.read(cx);
    let r = e.sel();
    if r.is_empty() { e.at() } else { r.start }
}

/// Normal mode's cursor is on a letter, never past the last one of its line. The letter is
/// selected, so that it can be drawn as a block.
pub fn block<T: Text>(vim: &Vim, ed: &Entity<T>, cx: &mut App) {
    if vim.mode != Mode::Normal {
        return;
    }
    ed.update(cx, |e, cx| {
        let t = e.text();
        let mut c = t.floor_char_boundary(e.sel().start.min(t.len()));
        let over = |c: usize| t[c..].chars().next().is_none_or(|x| x == '\n');
        if over(c) && !t[..c].is_empty() && !t[..c].ends_with('\n') {
            c = t[..c].char_indices().next_back().map_or(0, |x| x.0);
        }
        let w = if over(c) { 0 } else { t[c..].chars().next().map_or(0, char::len_utf8) };
        e.pick(c..c + w, cx);
    });
}

/// A key in normal or visual mode, or Escape. True if vim used it. `at` is the moving end of
/// a visual selection.
pub fn press<T: Text>(vim: &mut Vim, at: &mut usize, ed: &Entity<T>, key: &str, window: &mut Window, cx: &mut App) -> bool {
    let (text, sel) = ed.read_with(cx, |e, _| (e.text(), e.sel()));
    let one = text[sel.start.min(text.len())..].chars().next().map_or(0, |c| c.len_utf8());
    let mut cur = cursor(ed, cx);
    match vim.mode {
        Mode::Visual | Mode::Line => cur = *at,
        // Text selected with the mouse is a visual selection.
        Mode::Normal if sel.len() > one => {
            vim.key("v", &text, sel.start);
            cur = text[..sel.end].char_indices().next_back().map_or(sel.start, |c| c.0);
        }
        _ => {}
    }
    if key == "." && vim.mode == Mode::Normal {
        let keys = vim.repeat();
        vim.replay(true);
        for k in keys {
            if vim.mode == Mode::Insert && k != "escape" {
                let c = cursor(ed, cx);
                let s = match k.as_str() { "space" => " ", "enter" => "\n", "tab" => "\t", k if k.chars().count() == 1 => k, _ => "" };
                ed.update(cx, |e, cx| {
                    let p = if k == "backspace" { e.text()[..c].char_indices().next_back().map_or(0, |x| x.0) } else { c };
                    e.put(p..c, s, window, cx);
                    e.pick(p + s.len()..p + s.len(), cx);
                });
            } else {
                press(vim, at, ed, &k, window, cx);
            }
        }
        vim.replay(false);
        return true;
    }
    let Some(o) = vim.key(key, &text, cur) else { return false };
    if key == "y" && o.to.is_some() && vim.mode == Mode::Normal && !vim.yank.0.is_empty() {
        cx.write_to_clipboard(ClipboardItem::new_string(vim.yank.0.clone()));
    }
    if o.undo || o.redo {
        window.dispatch_action(if o.undo { Box::new(Undo) } else { Box::new(Redo) }, cx);
        return true;
    }
    if o.find {
        ed.update(cx, |e, cx| e.find(cx));
        return true;
    }
    if let Some((r, s)) = o.edit {
        ed.update(cx, |e, cx| e.put(r, &s, window, cx));
    }
    if let Some(to) = o.to {
        let text = ed.read(cx).text();
        *at = text.floor_char_boundary(vim.head(to.start).min(text.len()));
        let show = vim.show(&text, *at);
        ed.update(cx, |e, cx| e.pick(show, cx));
    }
    block(vim, ed, cx);
    true
}

/// Enter in a list: the next line starts with its bullet, and an empty bullet ends the list.
/// True if it was dealt with here.
pub fn enter<T: Text>(ed: &Entity<T>, window: &mut Window, cx: &mut App) -> bool {
    let (text, r) = ed.read_with(cx, |e, _| (e.text(), e.sel()));
    let b = text[..r.start].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[b..r.start];
    let lead = vim::lead(line);
    if lead.trim().is_empty() || !r.is_empty() {
        return false;
    }
    // Only the bullet and nothing after it.
    let bare = line.trim_start().trim_end().trim_start_matches(['-', '*', '+', '>', '[', ']', 'x', ' ', '.', ')']).trim_start_matches(|c: char| c.is_ascii_digit()).trim_matches(['.', ' ']).is_empty();
    let (r, s) = if bare { (b..r.start, String::new()) } else { (r.clone(), format!("\n{lead}")) };
    ed.update(cx, |e, cx| {
        let to = r.start + s.len();
        e.put(r, &s, window, cx);
        e.pick(to..to, cx);
    });
    true
}

/// The block, laid over the text. On a letter it is thin enough to read through, unless the
/// editor colours that letter itself (`own`); on an empty line there is nothing to read.
pub fn caret<T: Text>(ed: &Entity<T>, colour: Hsla, own: bool) -> impl IntoElement + use<T> {
    let ed = ed.clone();
    canvas(|_, _, _| {}, move |_, _, window, cx| {
        let e = ed.read(cx);
        let (t, r) = (e.text(), e.sel());
        let Some(rest) = t.get(r.start..) else { return };
        let c = rest.chars().next().filter(|c| *c != '\n');
        let w = c.map_or(0, char::len_utf8);
        if !(r.is_empty() || r.len() == w && !own) {
            return;
        }
        let Some(b) = e.place(&(r.start..r.start)) else { return };
        // The end of a letter at a soft wrap is on the next row.
        let wide = e.place(&(r.start..r.start + w)).map(|x| x.size.width).filter(|x| *x > px(2.) && *x < px(60.)).unwrap_or(px(8.));
        let b = Bounds { origin: b.origin, size: size(wide, b.size.height) };
        let f = e.frame();
        if b.top() + px(4.) < f.top() || b.bottom() - px(4.) > f.bottom() {
            return;
        }
        window.paint_quad(fill(b, colour.opacity(if c.is_some() { 0.5 } else { 1. })));
    })
    .absolute()
    .size_full()
}

/// Vim in a box that is not a note: the scratchpad, a task's notes, a card. They are for
/// writing something down, so they start in insert mode every time.
#[derive(Default)]
pub struct Pen {
    who: Option<EntityId>,
    pub vim: Vim,
    at: usize,
}

impl Pen {
    /// True if vim used the key.
    pub fn key<T: Text>(&mut self, ed: &Entity<T>, k: &Keystroke, window: &mut Window, cx: &mut App) -> bool {
        if self.who != Some(ed.entity_id()) {
            *self = Self { who: Some(ed.entity_id()), ..Default::default() };
            self.vim.mode = Mode::Insert;
        }
        if k.modifiers.platform || k.modifiers.alt || k.modifiers.function {
            return false;
        }
        let key = name(k);
        if self.vim.mode == Mode::Insert && key != "escape" && key != "ctrl-[" {
            self.vim.key(&key, "", 0);
            return key == "enter" && enter(ed, window, cx);
        }
        let used = press(&mut self.vim, &mut self.at, ed, &key, window, cx);
        // A second Escape leaves the box; the next visit starts afresh.
        if !used && key == "escape" {
            self.who = None;
        }
        used
    }

    pub fn normal(&self, who: EntityId) -> bool {
        self.who == Some(who) && self.vim.mode == Mode::Normal
    }
}

impl Tdx {
    /// Vim in whichever box has the keys.
    pub fn pen_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.lay.vim {
            return false;
        }
        let all = [Some(self.pad.clone()), self.detail.as_ref().map(|d| d.body.clone()), self.n.canvas.as_ref().and_then(|c| c.editing()), self.v.writing()];
        let all: Vec<_> = all.into_iter().flatten().collect();
        let here = all.iter().find(|e| e.focus_handle(cx).is_focused(window)).cloned();
        let used = match &here {
            Some(ed) => self.pen.key(ed, k, window, cx),
            None => {
                self.pen = Pen::default();
                false
            }
        };
        for e in all {
            let normal = self.pen.normal(e.entity_id());
            e.update(cx, |e, _| e.no_caret = normal);
        }
        if here.is_some() {
            cx.notify();
        }
        used
    }

    /// The block cursor for one of those boxes, when it is in normal mode.
    pub fn pen_caret(&self, ed: &Entity<TextareaState>, colour: Hsla) -> Option<AnyElement> {
        (self.lay.vim && self.pen.normal(ed.entity_id())).then(|| caret(ed, colour, false).into_any_element())
    }

    /// Left, centre or right, for all of the note in front. Kept here, not in the file:
    /// Markdown has no word for it.
    pub fn align(&mut self, to: u8, cx: &mut Context<Self>) {
        let Some(n) = self.n.note.as_ref().filter(|_| matches!(self.view, View::Notes | View::Vault)) else { return };
        self.lay.aligned.remove(&n.path);
        if to != 0 {
            self.lay.aligned.insert(n.path.clone(), to);
        }
        self.lay.save();
        cx.notify();
    }
}

/// ⌘⇧{, ⌘⇧| and ⌘⇧}, as in TextEdit.
pub fn align_key(k: &Keystroke) -> Option<u8> {
    let m = &k.modifiers;
    if !m.platform || m.control || m.alt {
        return None;
    }
    match (k.key.as_str(), m.shift) {
        ("{", _) | ("[", true) => Some(0),
        ("|", _) | ("\\", true) => Some(1),
        ("}", _) | ("]", true) => Some(2),
        _ => None,
    }
}

pub fn side(a: u8) -> TextAlign {
    match a { 1 => TextAlign::Center, 2 => TextAlign::Right, _ => TextAlign::Left }
}
