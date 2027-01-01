//! The canvas: boxes of text, notes and pictures anywhere on an endless page, joined by
//! arrows, with a pen. Saved as Obsidian's own `.canvas` files.

use crate::{app::*, keys::run, motion::Tap, pix::pix, theme::*};
use gpui_kit::{component::{input::{InputEvent, Textarea, TextareaState}, native_menu::NativeMenu}, prelude::FluentBuilder, *};
use std::{cell::Cell, collections::{HashMap, HashSet}, rc::Rc, time::Duration};
use tdx_core::{canvas::{Doc, Edge as Line, Node, facing, stroke}, vault::{self, Saved, hash}};

#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    Pick,
    Pen,
    Text,
}

enum Act {
    Pan(Point<Pixels>, (f32, f32)),
    Move { from: (f32, f32), was: Vec<(String, f32, f32)>, moved: bool },
    Size { id: String, from: (f32, f32), was: (f32, f32) },
    Box { from: (f32, f32), to: (f32, f32) },
    Join { from: String, to: (f32, f32) },
    Ink(Vec<(f32, f32)>),
}

pub struct Canvas {
    pub path: String,
    base: String,
    doc: Doc,
    /// The page point in the top left corner, and the zoom.
    at: (f32, f32),
    z: f32,
    fitted: bool,
    /// Where fitting put it, and the size it was fitted to. Until moved by hand it stays fitted.
    fit: ((f32, f32), f32, Size<Pixels>),
    sel: HashSet<String>,
    tool: Tool,
    act: Option<Act>,
    guides: (Option<f32>, Option<f32>),
    edit: Option<(String, Entity<TextareaState>)>,
    undo: Vec<Doc>,
    redo: Vec<Doc>,
    dirty: bool,
    /// What each embedded note says.
    notes: HashMap<String, String>,
    space: Rc<Cell<Bounds<Pixels>>>,
}

const COLOURS: [&str; 6] = ["red", "orange", "yellow", "green", "cyan", "purple"];
const INK: &str = "#2f80ed";

fn colour(c: &Option<String>) -> Option<&'static str> {
    COLOURS.get(c.as_ref()?.parse::<usize>().ok()?.checked_sub(1)?).copied()
}

/// A card that is nothing but one named link, as the moodboard's captions are: its name and address.
fn named_link(t: &str) -> Option<(&str, &str)> {
    let (name, url) = t.trim().strip_prefix('[')?.strip_suffix(')')?.split_once("](")?;
    (url.starts_with("https://") && !url.contains([' ', ')', '\n']) && !name.contains(['[', ']', '\n'])).then_some((name, url))
}

/// Enough Markdown for a card, in sizes that follow the zoom.
pub fn mini(text: &str, z: f32, k: Ink) -> Div {
    let text = match vault::front(text) {
        Some(f) => text[(f.len() + 8).min(text.len())..].trim_start(),
        None => text,
    };
    div().flex().flex_col().gap(px(3. * z)).text_size(px(14. * z)).line_height(px(20. * z)).children(text.lines().take(120).map(|l| {
        let l = l.trim_end();
        let hashes = l.bytes().take_while(|b| *b == b'#').count();
        let clean = |s: &str| s.replace("**", "").replace("==", "").replace("[[", "").replace("]]", "").replace('`', "");
        if (1..7).contains(&hashes) && l[hashes..].starts_with(' ') {
            let s = [22., 19., 17., 15., 14., 14.][hashes - 1] * z;
            return div().text_size(px(s)).line_height(px(s * 1.3)).font_weight(FontWeight::BOLD).child(clean(&l[hashes + 1..]));
        }
        let t = l.trim_start();
        let pad = (l.len() - t.len()) as f32 * 6. * z;
        let row = |mark: AnyElement, s: &str, done: bool| div().pl(px(pad)).flex().gap(px(6. * z)).child(mark).child(div().flex_1().min_w_0().when(done, |d| d.text_color(k.faint).line_through()).child(clean(s)));
        let sq = |on: bool| div().mt(px(4. * z)).size(px(11. * z)).flex_none().border_1().border_color(k.ink).when(on, |d| d.bg(k.green)).into_any_element();
        if let Some(s) = t.strip_prefix("- [ ] ") {
            row(sq(false), s, false)
        } else if let Some(s) = t.strip_prefix("- [x] ") {
            row(sq(true), s, true)
        } else if let Some(s) = t.strip_prefix("- ").or(t.strip_prefix("* ")) {
            row(div().mt(px(8. * z)).size(px(4. * z)).flex_none().bg(k.ink).into_any_element(), s, false)
        } else {
            div().min_h(px(8. * z)).child(clean(l))
        }
    }))
}

impl Tdx {
    // ---- files -----------------------------------------------------------------------------

    pub fn open_canvas(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.n.canvas.as_ref().is_some_and(|c| c.path == path) {
            return cx.notify();
        }
        self.save_canvas(cx);
        self.save_note(window, cx);
        let Some(v) = self.vault.clone() else { return };
        match v.read(path).and_then(|t| Ok((Doc::parse(&t).map_err(|e| anyhow::anyhow!("{path}: {e}"))?, t))) {
            Ok((doc, base)) => {
                self.n.canvas = Some(Canvas { path: path.into(), base, doc, at: (0., 0.), z: 1., fitted: false, fit: Default::default(), sel: HashSet::new(), tool: Tool::Pick, act: None, guides: (None, None), edit: None, undo: vec![], redo: vec![], dirty: false, notes: HashMap::new(), space: Rc::default() });
                self.n.note = None;
                self.read_embeds();
                window.focus(&self.focus, cx);
            }
            Err(e) => self.say(e.to_string(), cx),
        }
        cx.notify();
    }

    fn read_embeds(&mut self) {
        let (Some(v), Some(c)) = (&self.vault, &mut self.n.canvas) else { return };
        c.notes.clear();
        for n in c.doc.nodes.iter().filter(|n| n.kind == "file" && n.text.ends_with(".md")) {
            let t = v.read(&n.text).unwrap_or_else(|_| "*this note is gone*".into());
            // A locked note must not be readable through a canvas.
            let t = if !self.n.open && v.private(&n.text, &t) { "\u{1}".into() } else { t.chars().take(4000).collect() };
            c.notes.insert(n.text.clone(), t);
        }
    }

    pub fn new_canvas(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.vault.clone() else { return self.say("No vault here to put it in", cx) };
        let p = v.fresh("", "Canvas", "canvas");
        match v.write(&p, &Doc::default().text(), None) {
            Ok(_) => {
                self.added(&p);
                self.open_file(&p, window, cx);
            }
            Err(e) => self.say(e.to_string(), cx),
        }
    }

    /// The vault was read again.
    pub fn canvas_changed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.read_embeds();
        let (Some(v), Some(c)) = (&self.vault, &mut self.n.canvas) else { return };
        if !c.dirty && c.act.is_none() && c.edit.is_none()
            && let Ok(t) = v.read(&c.path)
            && t != c.base
            && let Ok(d) = Doc::parse(&t)
        {
            (c.doc, c.base) = (d, t);
            cx.notify();
        }
    }

    pub fn save_canvas(&mut self, cx: &mut Context<Self>) {
        self.end_edit(cx);
        let (Some(v), Some(c)) = (self.vault.clone(), &mut self.n.canvas) else { return };
        if !std::mem::replace(&mut c.dirty, false) {
            return;
        }
        let text = c.doc.text();
        match v.write(&c.path, &text, Some(&hash(&c.base))) {
            Ok(Saved::Ok(_)) => c.base = text,
            // One box a line, so two people's boxes usually merge.
            Ok(Saved::Changed(theirs)) => match vault::merge(&c.base, &text, &theirs).and_then(|b| Doc::parse(&b).ok().map(|d| (d, b))) {
                Some((d, both)) => {
                    if v.write(&c.path, &both, Some(&hash(&theirs))).is_ok() {
                        (c.doc, c.base) = (d, both);
                    }
                }
                None => {
                    let p = v.fresh("", &format!("{} (from this Mac)", vault::stem(&c.path)), "canvas");
                    v.write(&p, &text, None).ok();
                    if let Ok(d) = Doc::parse(&theirs) {
                        (c.doc, c.base) = (d, theirs);
                    }
                    self.added(&p);
                    self.say(format!("Changed elsewhere at the same spot. Yours is saved as {}", vault::stem(&p)), cx);
                }
            },
            Err(e) => {
                c.dirty = true;
                self.say(format!("Could not save: {e}"), cx)
            }
        }
    }

    fn touch(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &mut self.n.canvas else { return };
        if !std::mem::replace(&mut c.dirty, true) {
            cx.spawn(async move |t, cx| {
                cx.background_executor().timer(Duration::from_millis(900)).await;
                t.update(cx, |t, cx| {
                    // Not in the middle of a drag or of typing.
                    if t.n.canvas.as_ref().is_some_and(|c| c.act.is_none() && c.edit.is_none()) {
                        t.save_canvas(cx)
                    } else if let Some(c) = t.n.canvas.as_mut().filter(|c| c.dirty) {
                        c.dirty = false;
                        t.touch(cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    /// Remember this moment, so ⌘Z comes back to it.
    fn mark(&mut self) {
        if let Some(c) = &mut self.n.canvas {
            c.undo.push(c.doc.clone());
            c.redo.clear();
            if c.undo.len() > 80 {
                c.undo.remove(0);
            }
        }
    }

    // ---- editing ---------------------------------------------------------------------------

    fn put(&mut self, n: Node, cx: &mut Context<Self>) -> String {
        self.mark();
        let id = n.id.clone();
        if let Some(c) = &mut self.n.canvas {
            // Groups sit behind everything.
            if n.kind == "group" { c.doc.nodes.insert(0, n) } else { c.doc.nodes.push(n) }
            c.sel = HashSet::from([id.clone()]);
        }
        self.read_embeds();
        self.touch(cx);
        id
    }

    fn begin_text(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.end_edit(cx);
        let Some(text) = self.n.canvas.as_ref().and_then(|c| c.doc.node(id)).filter(|n| n.kind != "file").map(|n| n.text.clone()) else { return };
        let ed = cx.new(|cx| TextareaState::new(window, cx).default_value(text));
        cx.subscribe(&ed, |t, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Blur) {
                t.end_edit(cx);
            }
        })
        .detach();
        ed.update(cx, |e, cx| e.focus(window, cx));
        if let Some(c) = &mut self.n.canvas {
            c.edit = Some((id.into(), ed));
            c.sel = HashSet::from([id.to_string()]);
        }
        cx.notify();
    }

    fn end_edit(&mut self, cx: &mut Context<Self>) {
        let Some((id, ed)) = self.n.canvas.as_mut().and_then(|c| c.edit.take()) else { return };
        let v = ed.read(cx).value().to_string();
        let was = self.n.canvas.as_ref().and_then(|c| c.doc.node(&id)).map(|n| (n.text.clone(), n.kind.clone()));
        let Some((was, kind)) = was else { return };
        if v.trim().is_empty() && kind == "text" {
            // An empty card is a mistake, not a note.
            if let Some(c) = &mut self.n.canvas {
                c.doc.remove(&id);
            }
            self.touch(cx);
        } else if v != was {
            self.mark();
            if let Some(n) = self.n.canvas.as_mut().and_then(|c| c.doc.nodes.iter_mut().find(|n| n.id == id)) {
                // Grow to fit what was typed; never shrink what was set by hand.
                let lines: f32 = v.lines().map(|l| (l.chars().count() as f32 * 7.4 / (n.w - 24.).max(40.)).ceil().max(1.)).sum();
                n.h = n.h.max(lines * 22. + 26.);
                n.text = v;
            }
            self.touch(cx);
        }
        cx.notify();
    }

    pub fn canvas_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(c) = &mut self.n.canvas else { return false };
        let had = c.edit.is_some() || !c.sel.is_empty() || c.tool != Tool::Pick || c.act.is_some();
        c.act = None;
        c.tool = Tool::Pick;
        if c.edit.is_none() {
            c.sel.clear();
        }
        self.end_edit(cx);
        window.focus(&self.focus, cx);
        cx.notify();
        had
    }

    fn middle(&self) -> (f32, f32) {
        self.n.canvas.as_ref().map_or((0., 0.), |c| {
            let s = c.space.get().size;
            (c.at.0 + f32::from(s.width) / 2. / c.z, c.at.1 + f32::from(s.height) / 2. / c.z)
        })
    }

    pub fn paste_canvas(&mut self, clip: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        let Some(v) = self.vault.clone().filter(|_| self.n.canvas.is_some()) else { return false };
        let at = self.middle();
        for e in clip.entries() {
            let bytes = match e {
                ClipboardEntry::Image(i) => i.bytes().to_vec(),
                ClipboardEntry::ExternalPaths(p) => {
                    self.canvas_files(p.paths().to_vec(), at, cx);
                    return true;
                }
                _ => continue,
            };
            match v.attach(&bytes) {
                Ok(p) => self.put_image(&p, &bytes, at, cx),
                Err(e) => self.say(e.to_string(), cx),
            }
            return true;
        }
        let t = clip.text().unwrap_or_default();
        if t.trim().is_empty() {
            return true;
        }
        let url = t.trim().starts_with("http") && !t.trim().contains(char::is_whitespace);
        let lines = t.lines().map(|l| (l.chars().count() as f32 / 38.).ceil().max(1.)).sum::<f32>();
        let (w, h) = if url { (300., 60.) } else { (320., (lines * 21. + 30.).clamp(60., 640.)) };
        self.put(Node::new(if url { "link" } else { "text" }, t.trim(), at.0 - w / 2., at.1 - h / 2., w, h), cx);
        true
    }

    fn put_image(&mut self, path: &str, bytes: &[u8], at: (f32, f32), cx: &mut Context<Self>) {
        let (w, h) = imagesize::blob_size(bytes).map_or((400., 300.), |s| (s.width as f32, s.height as f32));
        let w2 = w.clamp(80., 480.);
        let h2 = h * w2 / w.max(1.);
        self.added(path);
        self.put(Node::new("file", path, at.0 - w2 / 2., at.1 - h2 / 2., w2, h2), cx);
    }

    fn canvas_files(&mut self, paths: Vec<std::path::PathBuf>, at: (f32, f32), cx: &mut Context<Self>) {
        let Some(v) = self.vault.clone() else { return };
        for (i, p) in paths.iter().enumerate() {
            let at = (at.0 + i as f32 * 40., at.1 + i as f32 * 40.);
            let r = std::fs::read(p).map_err(anyhow::Error::from).and_then(|b| Ok((v.attach(&b)?, b)));
            match r {
                Ok((p, b)) => self.put_image(&p, &b, at, cx),
                Err(e) => self.say(e.to_string(), cx),
            }
        }
    }

    pub fn run_canvas(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.n.canvas.is_none() || self.detail.is_some() {
            return false;
        }
        if let Some(n) = cmd.strip_prefix("tint:") {
            self.mark();
            let c = self.n.canvas.as_mut().unwrap();
            for x in c.doc.nodes.iter_mut().filter(|x| c.sel.contains(&x.id)) {
                x.color = (n != "0").then(|| n.to_string());
            }
            for x in c.doc.edges.iter_mut().filter(|x| c.sel.contains(&x.id)) {
                x.color = (n != "0").then(|| n.to_string());
            }
            self.touch(cx);
            return true;
        }
        let mid = self.middle();
        let c = self.n.canvas.as_mut().unwrap();
        let picked = c.doc.nodes.iter().find(|n| c.sel.contains(&n.id)).cloned();
        match cmd {
            "new" => {
                let id = self.put(Node::new("text", "", mid.0 - 130., mid.1 - 40., 260., 80.), cx);
                self.begin_text(&id, window, cx);
            }
            "c-pick" => c.tool = Tool::Pick,
            "c-pen" => c.tool = if c.tool == Tool::Pen { Tool::Pick } else { Tool::Pen },
            "c-text" => c.tool = Tool::Text,
            "c-note" => {
                self.save_canvas(cx);
                let Some(v) = self.vault.clone() else { return true };
                let p = v.fresh("", "Untitled", "md");
                if v.write(&p, "", None).is_ok() {
                    self.added(&p);
                    self.put(Node::new("file", &p, mid.0 - 200., mid.1 - 140., 400., 280.), cx);
                }
            }
            "c-group" => {
                let b: Vec<&Node> = c.doc.nodes.iter().filter(|n| c.sel.contains(&n.id)).collect();
                let n = match b.iter().map(|n| (n.x, n.y, n.x + n.w, n.y + n.h)).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))) {
                    Some(b) => Node::new("group", "Group", b.0 - 24., b.1 - 24., b.2 - b.0 + 48., b.3 - b.1 + 48.),
                    None => Node::new("group", "Group", mid.0 - 250., mid.1 - 180., 500., 360.),
                };
                self.put(n, cx);
            }
            "c-dup" => {
                self.mark();
                let c = self.n.canvas.as_mut().unwrap();
                let new: Vec<Node> = c.doc.nodes.iter().filter(|n| c.sel.contains(&n.id)).map(|n| n.twin()).collect();
                c.sel = new.iter().map(|n| n.id.clone()).collect();
                c.doc.nodes.extend(new);
                self.touch(cx);
            }
            "c-task" => {
                if let Some(n) = picked.filter(|n| n.kind == "text") {
                    let id = tdx_core::store::new_id();
                    if let Some(v) = self.act(cx, |s| s.capture(&id, &format!("todo {}", n.text), "canvas", tdx_core::model::now_local())) {
                        self.say(format!("Added {} to the inbox", v.len()), cx);
                    }
                }
            }
            "c-front" => {
                self.mark();
                let c = self.n.canvas.as_mut().unwrap();
                let (a, b): (Vec<Node>, Vec<Node>) = c.doc.nodes.drain(..).partition(|n| !c.sel.contains(&n.id));
                c.doc.nodes = a.into_iter().chain(b).collect();
                self.touch(cx);
            }
            "select-all" => c.sel = c.doc.nodes.iter().map(|n| n.id.clone()).collect(),
            "delete" => {
                if c.sel.is_empty() {
                    return true;
                }
                self.mark();
                let c = self.n.canvas.as_mut().unwrap();
                for id in c.sel.drain() {
                    c.doc.remove(&id);
                }
                self.touch(cx);
            }
            "undo" | "redo" => {
                let (a, b) = if cmd == "undo" { (&mut c.undo, &mut c.redo) } else { (&mut c.redo, &mut c.undo) };
                match a.pop() {
                    Some(d) => {
                        b.push(std::mem::replace(&mut c.doc, d));
                        c.sel.clear();
                        self.read_embeds();
                        self.touch(cx);
                    }
                    None => self.say(format!("Nothing to {cmd}"), cx),
                }
            }
            "zoom-in" | "zoom-out" => self.canvas_zoom(if cmd == "zoom-in" { 1.25 } else { 0.8 }, None),
            "zoom-fit" => c.fitted = false,
            "open" => match picked {
                Some(n) if n.kind == "file" => self.open_file(&n.text, window, cx),
                Some(n) if n.kind == "link" => crate::docview::open_web(&n.text, cx),
                Some(n) if n.kind == "text" && named_link(&n.text).is_some() => cx.open_url(named_link(&n.text).unwrap().1),
                Some(n) => self.begin_text(&n.id, window, cx),
                None => {}
            },
            "rename" if picked.is_some() => {
                if let Some(n) = picked {
                    self.begin_text(&n.id, window, cx)
                }
            }
            "color" => {
                let n = picked.and_then(|n| n.color).and_then(|c| c.parse::<u8>().ok()).unwrap_or(0);
                return self.run_canvas(&format!("tint:{}", (n + 1) % 7), window, cx);
            }
            "left" | "right" | "up" | "down" | "move-left" | "move-right" | "move-up" | "move-down" => {
                let far = if cmd.starts_with("move-") { 40. } else { 10. };
                let (dx, dy) = match cmd.trim_start_matches("move-") { "left" => (-far, 0.), "right" => (far, 0.), "up" => (0., -far), _ => (0., far) };
                if c.sel.is_empty() {
                    c.at = (c.at.0 + dx * 6. / c.z, c.at.1 + dy * 6. / c.z);
                } else {
                    self.mark();
                    let c = self.n.canvas.as_mut().unwrap();
                    for n in c.doc.nodes.iter_mut().filter(|n| c.sel.contains(&n.id)) {
                        n.x += dx;
                        n.y += dy;
                    }
                    self.touch(cx);
                }
            }
            "done" | "wont" | "timer" | "when" | "unschedule" | "urgent" | "important" | "category" | "tag" | "float" | "stretch" | "shrink" | "sub" => {}
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Letters that pick a tool. True if used.
    pub fn canvas_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.on_canvas() || k.modifiers.control || k.modifiers.alt || !self.focus.is_focused(window) || self.settings.is_some() || self.detail.is_some() {
            return false;
        }
        let cmd = match (k.modifiers.platform, k.modifiers.shift, k.key.as_str()) {
            (false, false, "v") => "c-pick",
            (false, false, "p") => "c-pen",
            (false, false, "t") => "c-text",
            (false, false, "g") => "c-group",
            (false, false, "backspace" | "delete") => "delete",
            (true, false, "a") => "select-all",
            (true, false, "d") => "c-dup",
            _ => return false,
        };
        self.run_canvas(cmd, window, cx)
    }

    fn canvas_zoom(&mut self, by: f32, at: Option<Point<Pixels>>) {
        let Some(c) = &mut self.n.canvas else { return };
        let b = c.space.get();
        let p = at.unwrap_or(b.center()) - b.origin;
        let (px_, py_) = (f32::from(p.x), f32::from(p.y));
        let z = (c.z * by).clamp(0.08, 4.);
        c.at = (c.at.0 + px_ / c.z - px_ / z, c.at.1 + py_ / c.z - py_ / z);
        c.z = z;
    }

    // ---- the pointer -----------------------------------------------------------------------

    fn canvas_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The window would take the focus back from a card this click starts editing.
        window.prevent_default();
        window.focus(&self.focus, cx);
        self.end_edit(cx);
        let Some(c) = &mut self.n.canvas else { return };
        let p = c.spot(e.position);
        if e.button == MouseButton::Middle {
            c.act = Some(Act::Pan(e.position, c.at));
            return;
        }
        if c.tool == Tool::Pen {
            c.act = Some(Act::Ink(vec![p]));
            return cx.notify();
        }
        // The lines' own dots first: they stick out of the box.
        if c.sel.len() == 1
            && let Some(n) = c.doc.nodes.iter().find(|n| c.sel.contains(&n.id))
        {
            let near = |q: (f32, f32), r: f32| (q.0 - p.0).hypot(q.1 - p.1) * c.z < r;
            if near((n.x + n.w, n.y + n.h), 12.) {
                let (id, was) = (n.id.clone(), (n.w, n.h));
                self.mark();
                self.n.canvas.as_mut().unwrap().act = Some(Act::Size { id, from: p, was });
                return cx.notify();
            }
            if ["left", "right", "top", "bottom"].iter().any(|s| near(n.side(s), 11.)) {
                c.act = Some(Act::Join { from: n.id.clone(), to: p });
                return cx.notify();
            }
        }
        // A group is caught by its edge or name, so what is inside it can be reached.
        let hit = c.doc.nodes.iter().rev().find(|n| if n.kind == "group" { n.holds(p.0, p.1) && (p.1 < n.y + 26. / c.z || p.0 < n.x + 8. || p.0 > n.x + n.w - 8. || p.1 > n.y + n.h - 8.) } else { n.holds(p.0, p.1) }).cloned();
        let edge = if hit.is_none() { c.doc.edges.iter().find(|x| c.curve(x).is_some_and(|b| (0..=24).any(|i| { let q = along(&b, i as f32 / 24.); (q.0 - p.0).hypot(q.1 - p.1) * c.z < 8. }))).map(|x| x.id.clone()) } else { None };
        match (hit, edge) {
            (Some(n), _) if e.click_count == 2 => {
                if n.kind == "file" {
                    self.open_file(&n.text, window, cx);
                } else if n.kind == "link" {
                    crate::docview::open_web(&n.text, cx);
                } else if let Some((_, url)) = named_link(&n.text).filter(|_| n.kind == "text") {
                    cx.open_url(url);
                } else {
                    self.begin_text(&n.id, window, cx);
                }
            }
            (Some(n), _) => {
                if e.modifiers.shift {
                    if !c.sel.remove(&n.id) {
                        c.sel.insert(n.id.clone());
                    }
                } else if !c.sel.contains(&n.id) {
                    c.sel = HashSet::from([n.id.clone()]);
                }
                // A group carries what is inside it.
                let mut ids = c.sel.clone();
                for g in c.doc.nodes.iter().filter(|g| g.kind == "group" && c.sel.contains(&g.id)) {
                    ids.extend(c.doc.nodes.iter().filter(|n| n.x >= g.x && n.y >= g.y && n.x + n.w <= g.x + g.w && n.y + n.h <= g.y + g.h).map(|n| n.id.clone()));
                }
                let was = c.doc.nodes.iter().filter(|n| ids.contains(&n.id)).map(|n| (n.id.clone(), n.x, n.y)).collect();
                c.act = Some(Act::Move { from: p, was, moved: false });
            }
            (_, Some(id)) => c.sel = HashSet::from([id]),
            _ if e.click_count == 2 || c.tool == Tool::Text => {
                c.tool = Tool::Pick;
                let id = self.put(Node::new("text", "", p.0 - 20., p.1 - 20., 260., 80.), cx);
                self.begin_text(&id, window, cx);
            }
            _ => {
                if !e.modifiers.shift {
                    c.sel.clear();
                }
                c.act = Some(Act::Box { from: p, to: p });
            }
        }
        cx.notify();
    }

    fn canvas_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(c) = &mut self.n.canvas else { return };
        if c.act.is_none() {
            return;
        }
        if e.pressed_button.is_none() {
            return self.canvas_up(cx);
        }
        let p = c.spot(e.position);
        let z = c.z;
        let had = c.guides;
        let mut first = false;
        match c.act.as_mut().unwrap() {
            Act::Pan(from, at) => {
                let d = e.position - *from;
                c.at = (at.0 - f32::from(d.x) / z, at.1 - f32::from(d.y) / z);
            }
            Act::Box { to, .. } | Act::Join { to, .. } => *to = p,
            Act::Ink(v) => {
                if v.last().is_none_or(|l| (l.0 - p.0).hypot(l.1 - p.1) * z > 2.) {
                    v.push(p);
                }
            }
            Act::Size { id, from, was } => {
                let (id, w, h) = (id.clone(), (was.0 + p.0 - from.0).max(60.), (was.1 + p.1 - from.1).max(36.));
                let picture = c.doc.node(&id).is_some_and(|n| n.kind == "file" && vault::is_image(&n.text));
                let ratio = was.1 / was.0;
                if let Some(n) = c.doc.nodes.iter_mut().find(|n| n.id == id) {
                    (n.w, n.h) = if picture { (w, w * ratio) } else { (w, h) };
                }
                c.dirty = true;
            }
            Act::Move { from, was, moved } => {
                let (mut dx, mut dy) = (p.0 - from.0, p.1 - from.1);
                if (dx.hypot(dy)) * z < 3. && !*moved {
                    return;
                }
                first = true;
                let ids: HashSet<&String> = was.iter().map(|w| &w.0).collect();
                c.guides = (None, None);
                if !e.modifiers.platform {
                    // Line up the moved box's edges and middle with everything near it.
                    let lead = was.iter().find(|w| c.sel.contains(&w.0)).or(was.first()).cloned();
                    if let Some((n, x0, y0)) = lead.and_then(|(id, x, y)| Some((c.doc.node(&id)?.clone(), x, y))) {
                        let near = 7. / z;
                        let (mut bx, mut by) = (near, near);
                        let (x, y) = (x0 + dx, y0 + dy);
                        let (dx0, dy0) = (dx, dy);
                        for o in c.doc.nodes.iter().filter(|o| !ids.contains(&o.id)) {
                            for a in [0., n.w / 2., n.w] {
                                for b in [o.x, o.x + o.w / 2., o.x + o.w] {
                                    if (b - x - a).abs() < bx {
                                        (bx, dx, c.guides.0) = ((b - x - a).abs(), dx0 + b - x - a, Some(b));
                                    }
                                }
                            }
                            for a in [0., n.h / 2., n.h] {
                                for b in [o.y, o.y + o.h / 2., o.y + o.h] {
                                    if (b - y - a).abs() < by {
                                        (by, dy, c.guides.1) = ((b - y - a).abs(), dy0 + b - y - a, Some(b));
                                    }
                                }
                            }
                        }
                    }
                }
                if !std::mem::replace(moved, true) {
                    c.undo.push(c.doc.clone());
                    c.redo.clear();
                }
                for (id, x, y) in was.iter() {
                    if let Some(n) = c.doc.nodes.iter_mut().find(|n| n.id == *id) {
                        (n.x, n.y) = (x + dx, y + dy);
                    }
                }
                c.dirty = true;
            }
        }
        let now = c.guides;
        if first && (now.0.is_some() && now.0 != had.0 || now.1.is_some() && now.1 != had.1) {
            self.tap(Tap::Snap);
        }
        cx.notify();
    }

    fn canvas_up(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &mut self.n.canvas else { return };
        c.guides = (None, None);
        let Some(a) = c.act.take() else { return };
        match a {
            Act::Box { from, to } => {
                let (l, r, t, b) = (from.0.min(to.0), from.0.max(to.0), from.1.min(to.1), from.1.max(to.1));
                if r - l > 3. / c.z {
                    let v: Vec<String> = c.doc.nodes.iter().filter(|n| n.x < r && n.x + n.w > l && n.y < b && n.y + n.h > t && (n.kind != "group" || n.x > l && n.x + n.w < r)).map(|n| n.id.clone()).collect();
                    c.sel.extend(v);
                }
            }
            Act::Join { from, to } => {
                let hit = c.doc.nodes.iter().rev().find(|n| n.kind != "group" && n.id != from && n.holds(to.0, to.1)).map(|n| n.id.clone());
                let far = c.doc.node(&from).is_some_and(|n| !n.holds(to.0, to.1));
                if hit.is_some() || far {
                    self.mark();
                    let c = self.n.canvas.as_mut().unwrap();
                    let id = hit.unwrap_or_else(|| {
                        // Dropped on empty paper: a new card at the end of the arrow.
                        let n = Node::new("text", "New", to.0 - 110., to.1 - 30., 220., 60.);
                        let id = n.id.clone();
                        c.doc.nodes.push(n);
                        c.sel = HashSet::from([id.clone()]);
                        id
                    });
                    c.doc.join(&from, &id);
                    self.tap(Tap::Land);
                    self.touch(cx);
                }
            }
            Act::Ink(p) => {
                let Some(v) = self.vault.clone() else { return };
                if let Some((svg, b)) = stroke(&p, INK, 3.) {
                    let path = v.fresh("attachments", &format!("ink-{}", tdx_core::store::now_ms()), "svg");
                    match v.write(&path, &svg, None) {
                        Ok(_) => {
                            self.files.push(vault::File { path: path.clone(), mtime: tdx_core::store::now_ms(), size: svg.len() as u64 });
                            self.put(Node::new("file", &path, b.0, b.1, b.2, b.3), cx);
                            if let Some(c) = &mut self.n.canvas {
                                c.sel.clear();
                            }
                        }
                        Err(e) => self.say(e.to_string(), cx),
                    }
                }
            }
            Act::Move { .. } | Act::Size { .. } => {
                if c.dirty {
                    c.dirty = false;
                    self.touch(cx);
                }
            }
            Act::Pan(..) => {}
        }
        cx.notify();
    }

    fn canvas_menu(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = &mut self.n.canvas else { return };
        let p = c.spot(e.position);
        let hit = c.doc.nodes.iter().rev().find(|n| n.kind != "group" && n.holds(p.0, p.1)).or(c.doc.nodes.iter().rev().find(|n| n.holds(p.0, p.1))).cloned();
        if let Some(n) = &hit
            && !c.sel.contains(&n.id)
        {
            c.sel = HashSet::from([n.id.clone()]);
        }
        let on = !c.sel.is_empty();
        let tints = COLOURS.iter().enumerate().fold(NativeMenu::new().menu("None", run("tint:0")), |m, (i, n)| m.menu(format!("{}{}", n[..1].to_uppercase(), &n[1..]), run(format!("tint:{}", i + 1))));
        let m = if on {
            NativeMenu::new()
                .menu(if hit.is_some_and(|n| n.kind == "text" || n.kind == "group") { "Edit" } else { "Open" }, run("open"))
                .submenu("Colour", tints)
                .menu("Duplicate", run("c-dup"))
                .menu("Group", run("c-group"))
                .menu("Bring to front", run("c-front"))
                .menu("Add to inbox", run("c-task"))
                .separator()
                .menu("Delete", run("delete"))
        } else {
            NativeMenu::new().menu("New text", run("new")).menu("New note", run("c-note")).menu("New group", run("c-group")).menu("Paste", run("paste")).separator().menu("Fit everything", run("zoom-fit")).menu("Rename canvas…", run("rename"))
        };
        m.show(e.position, window, cx);
        cx.notify();
    }

    // ---- drawing ---------------------------------------------------------------------------

    pub fn render_canvas(&mut self, k: Ink, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.n.canvas.is_none() {
            return div().size_full().flex().flex_col().items_center().justify_center().gap_3().child(pix("canvas", 48.)).child(div().text_color(k.soft).child("No canvas yet.")).child(div().id("mk").px_3().py_1().border_2().border_color(k.ink).cursor_pointer().hover(|d| d.bg(k.ink).text_color(k.paper)).child(chicago("New canvas")).on_click(cx.listener(|t, _, w, cx| t.run("new-canvas", w, cx)))).into_any_element();
        }
        let naming = self.n.canvas.as_ref().is_some_and(|c| self.edit == Some(Edit::File(c.path.clone())));
        let c = self.n.canvas.as_mut().unwrap();
        let size = c.space.get().size;
        if c.fitted && size != c.fit.2 && (c.at, c.z) == (c.fit.0, c.fit.1) {
            c.fitted = false;
        }
        if !c.fitted && size.width > px(0.) {
            c.fitted = true;
            (c.at, c.z) = match c.doc.extent() {
                Some((l, t, r, b)) => {
                    let (w, h) = (f32::from(size.width), f32::from(size.height));
                    let z = ((w - 90.) / (r - l)).min((h - 120.) / (b - t)).clamp(0.08, 1.);
                    ((l - (w / z - (r - l)) / 2., t - (h / z - (b - t)) / 2.), z)
                }
                None => ((-f32::from(size.width) / 2., -f32::from(size.height) / 2.), 1.),
            };
            c.fit = (c.at, c.z, size);
        } else if !c.fitted {
            window.request_animation_frame();
        }
        let c = self.n.canvas.as_ref().unwrap();
        let (z, at) = (c.z, c.at);
        let (vw, vh) = (f32::from(size.width) / z, f32::from(size.height) / z);
        let one = c.sel.len() == 1;
        let nodes: Vec<AnyElement> = c.doc.nodes.iter().filter(|n| n.x < at.0 + vw && n.x + n.w > at.0 && n.y < at.1 + vh && n.y + n.h > at.1).map(|n| self.canvas_node(c, n, one, k)).collect();
        // Lines and the dotted paper are painted, not laid out.
        let curves: Vec<([(f32, f32); 4], Hsla, bool)> = c.doc.edges.iter().filter_map(|e| Some((c.curve(e)?, colour(&e.color).map_or(k.faint, |n| k.solid(n).0), c.sel.contains(&e.id)))).collect();
        let labels: Vec<_> = c.doc.edges.iter().filter(|e| !e.label.is_empty()).filter_map(|e| {
            let p = along(&c.curve(e)?, 0.5);
            Some(div().absolute().left(px((p.0 - at.0) * z - 60.)).top(px((p.1 - at.1) * z - 10.)).w(px(120.)).flex().justify_center().child(div().px_1().bg(k.paper).text_size(px(12. * z.max(0.6))).child(e.label.clone())))
        }).collect();
        let free = match &c.act {
            Some(Act::Join { from, to }) => c.doc.node(from).map(|n| {
                let end = Node::new("", "", to.0, to.1, 0., 0.);
                let s = n.side(facing(n, &end).0);
                (s, *to)
            }),
            _ => None,
        };
        let ink = match &c.act { Some(Act::Ink(v)) => v.clone(), _ => vec![] };
        let guides = c.guides;
        let (space, me) = (c.space.clone(), cx.entity());
        let paint = canvas(
            move |b, _, cx| {
                if space.replace(b).size != b.size {
                    me.update(cx, |_, cx| cx.notify());
                }
            },
            move |b, _, window, _| {
                let to = |p: (f32, f32)| b.origin + point(px((p.0 - at.0) * z), px((p.1 - at.1) * z));
                let step = 40. * if z < 0.3 { 4. } else if z < 0.6 { 2. } else { 1. };
                let (mut gx, dot) = ((at.0 / step).floor() * step, k.rule);
                while gx < at.0 + vw {
                    let mut gy = (at.1 / step).floor() * step;
                    while gy < at.1 + vh {
                        window.paint_quad(fill(Bounds::new(to((gx, gy)), gpui_kit::size(px(2.), px(2.))), dot));
                        gy += step;
                    }
                    gx += step;
                }
                let line = |window: &mut Window, c: &[(f32, f32); 4], col: Hsla, w: f32| {
                    let mut p = PathBuilder::stroke(px(w));
                    p.move_to(to(c[0]));
                    p.cubic_bezier_to(to(c[3]), to(c[1]), to(c[2]));
                    if let Ok(p) = p.build() {
                        window.paint_path(p, col);
                    }
                    // The head points the way the line arrives.
                    let (e, f) = (c[3], along(c, 0.94));
                    let len = (e.0 - f.0).hypot(e.1 - f.1).max(0.01);
                    let (ux, uy) = ((e.0 - f.0) / len, (e.1 - f.1) / len);
                    let s = 9. / z.max(0.5);
                    let mut h = PathBuilder::fill();
                    h.move_to(to(e));
                    h.line_to(to((e.0 - ux * s - uy * s * 0.6, e.1 - uy * s + ux * s * 0.6)));
                    h.line_to(to((e.0 - ux * s + uy * s * 0.6, e.1 - uy * s - ux * s * 0.6)));
                    h.close();
                    if let Ok(p) = h.build() {
                        window.paint_path(p, col);
                    }
                };
                for (c, col, on) in &curves {
                    line(window, c, if *on { k.go } else { *col }, if *on { 3. } else { 2. });
                }
                if let Some((a, b)) = free {
                    line(window, &[a, a, b, b], k.go, 2.);
                }
                if ink.len() > 1 {
                    let mut p = PathBuilder::stroke(px(3. * z));
                    p.move_to(to(ink[0]));
                    for q in &ink[1..] {
                        p.line_to(to(*q));
                    }
                    if let Ok(p) = p.build() {
                        window.paint_path(p, rgb(0x2f80ed));
                    }
                }
                if let Some(x) = guides.0 {
                    window.paint_quad(fill(Bounds::new(point(to((x, 0.)).x, b.origin.y), gpui_kit::size(px(1.), b.size.height)), k.red));
                }
                if let Some(y) = guides.1 {
                    window.paint_quad(fill(Bounds::new(point(b.origin.x, to((0., y)).y), gpui_kit::size(b.size.width, px(1.))), k.red));
                }
            },
        )
        .absolute()
        .size_full();
        let lasso = match &c.act {
            Some(Act::Box { from, to }) => Some(div().absolute().left(px((from.0.min(to.0) - at.0) * z)).top(px((from.1.min(to.1) - at.1) * z)).w(px((from.0 - to.0).abs() * z)).h(px((from.1 - to.1).abs() * z)).border_1().border_color(k.go).bg(k.go.opacity(0.1))),
            _ => None,
        };
        let tool = c.tool;
        let seat = self.n.grid.drawing;
        let hot = |cmd: &'static str, icon: &'static str, tip: &'static str, on: bool| {
            div().id(cmd).p(px(7.)).cursor_pointer().when(on, |d| d.bg(k.go)).when(!on, |d| d.hover(|d| d.bg(k.hover))).child(pix(icon, 16.)).tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip).build(w, cx)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(cx.listener(move |t, _, w, cx| t.run(cmd, w, cx)))
        };
        let path = c.path.clone();
        let bar = div().absolute().bottom(px(14.)).left_0().right_0().flex().justify_center().child(
            div().occlude().flex().bg(k.sheet).border_2().border_color(k.ink).child(hot("c-pick", "arrow", "Pick and move  V", tool == Tool::Pick)).child(hot("c-text", "text", "Text  T, or double-click", tool == Tool::Text)).child(hot("c-pen", "pencil", "Pen  P", tool == Tool::Pen)).child(hot("c-note", "doc", "New note", false)).child(hot("c-group", "box", "Group  G", false)).child(hot("zoom-fit", "eye", "Fit everything  ⌘0", false)).child(div().id("c-zoom").px_2().flex().items_center().cursor_pointer().hover(|d| d.bg(k.hover)).tooltip(self.tip("zoom-fit")).child(chicago(format!("{:.0}%", z * 100.))).on_click(cx.listener(|t, _, w, cx| t.run("zoom-fit", w, cx)))),
        );
        let title = div().absolute().top(px(10.)).left(px(12.)).flex().occlude().child(if naming {
            div().w(px(260.)).bg(k.sheet).border_2().border_color(k.go).child(gpui_kit::component::input::Input::new(&self.input).appearance(false).bordered(false).h(px(26.))).into_any_element()
        } else {
            div().id("cname").px_2().py(px(3.)).bg(k.sheet).border_1().border_color(k.rule).cursor_text().hover(|d| d.border_color(k.ink)).child(chicago(vault::stem(&path).to_string()).text_size(px(13.))).on_click(cx.listener(move |t, _, w, cx| t.begin(Edit::File(path.clone()), vault::stem(&path), w, cx))).into_any_element()
        });
        div()
            .id("canvas")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(k.paper)
            .when(tool != Tool::Pick, |d| d.cursor_crosshair())
            .on_mouse_down(MouseButton::Left, cx.listener(|t, e, w, cx| t.canvas_down(e, w, cx)))
            .on_mouse_down(MouseButton::Middle, cx.listener(|t, e, w, cx| t.canvas_down(e, w, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|t, e, w, cx| t.canvas_menu(e, w, cx)))
            .on_mouse_move(cx.listener(move |t, e, _, cx| if t.n.grid.act == seat { t.canvas_move(e, cx) }))
            .on_mouse_up(MouseButton::Left, cx.listener(|t, _, _, cx| t.canvas_up(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|t, _, _, cx| t.canvas_up(cx)))
            .on_mouse_up(MouseButton::Middle, cx.listener(|t, _, _, cx| t.canvas_up(cx)))
            .on_scroll(cx.listener(move |t, e: &ScrollEvent, _, cx| {
                let d = e.delta.pixel_delta(px(18.));
                t.over_pane(seat, |t| {
                    if e.modifiers.platform {
                        t.canvas_zoom((f32::from(d.y) * 0.006).exp(), Some(e.position));
                    } else if let Some(c) = &mut t.n.canvas {
                        c.at = (c.at.0 - f32::from(d.x) / c.z, c.at.1 - f32::from(d.y) / c.z);
                    }
                });
                cx.notify();
            }))
            .on_pinch(cx.listener(move |t, e: &PinchEvent, _, cx| {
                t.over_pane(seat, |t| t.canvas_zoom(1. + e.delta, Some(e.position)));
                cx.notify();
            }))
            .on_drop(cx.listener(move |t, c: &Card, w, cx| {
                if let Some(p) = t.n.grid.pane(seat) {
                    t.go_tab(seat, p.at, w, cx);
                }
                let at = t.n.canvas.as_ref().map_or((0., 0.), |c| c.spot(w.mouse_position()));
                t.put(Node::new("text", &format!("- [ ] {}", c.title), at.0 - 130., at.1 - 24., 260., 52.), cx);
                t.tap(Tap::Land);
            }))
            .on_drop(cx.listener(move |t, p: &ExternalPaths, w, cx| {
                if let Some(p) = t.n.grid.pane(seat) {
                    t.go_tab(seat, p.at, w, cx);
                }
                let at = t.n.canvas.as_ref().map_or((0., 0.), |c| c.spot(w.mouse_position()));
                t.canvas_files(p.paths().to_vec(), at, cx);
            }))
            .child(paint)
            .children(nodes)
            .children(labels)
            .children(lasso)
            .child(title)
            .child(bar)
            .into_any_element()
    }

    fn canvas_node(&self, c: &Canvas, n: &Node, one: bool, k: Ink) -> AnyElement {
        let (z, on) = (c.z, c.sel.contains(&n.id));
        let col = colour(&n.color);
        let edge = if on { k.go } else { col.map_or(if n.kind == "group" { k.faint } else { k.ink }, |x| k.solid(x).0) };
        let ink = n.kind == "file" && n.text.contains("/ink-") && n.text.ends_with(".svg");
        let inside: AnyElement = if let Some((_, ed)) = c.edit.as_ref().filter(|e| e.0 == n.id) {
            div().size_full().p(px(4.)).text_size(px(14. * z.max(0.7))).relative().child(Textarea::new(ed).appearance(false).bordered(false).h(relative(1.))).children(self.pen_caret(ed, k.go)).into_any_element()
        } else {
            match n.kind.as_str() {
                "group" => div().absolute().top(px(-24. * z.max(0.6))).left_0().child(div().px_2().bg(edge).text_color(col.map_or(k.paper, |x| k.solid(x).1)).child(chicago(n.text.clone()).text_size(px(13. * z.max(0.6))))).into_any_element(),
                "link" => div().size_full().p(px(10. * z)).flex().gap(px(8. * z)).items_center().child(pix("globe", 16.)).child(div().flex_1().min_w_0().text_size(px(13. * z)).text_color(k.go).truncate().child(n.text.trim_start_matches("https://").to_string())).into_any_element(),
                "file" if vault::is_image(&n.text) => match self.vault.as_ref().and_then(|v| v.at(&n.text).ok()).filter(|p| p.exists()) {
                    Some(p) => img(p).size_full().object_fit(ObjectFit::Contain).into_any_element(),
                    None => div().p_2().text_color(k.red).child("picture missing").into_any_element(),
                },
                "file" => {
                    let t = c.notes.get(&n.text).cloned().unwrap_or_default();
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .child(div().flex_none().px(px(10. * z)).py(px(5. * z)).flex().gap(px(6. * z)).items_center().border_b_1().border_color(k.rule).bg(k.hover).child(pix(if t == "\u{1}" { "lock" } else { "doc" }, 16.)).child(chicago(vault::stem(&n.text).to_string()).text_size(px(13. * z))))
                        .child(div().flex_1().min_h_0().overflow_hidden().p(px(10. * z)).when(z > 0.25, |d| d.child(if t == "\u{1}" { div().text_color(k.soft).child("Private. Open it to unlock.") } else { mini(&t, z, k) })))
                        .into_any_element()
                }
                "text" if let Some((name, _)) = named_link(&n.text) => div().size_full().overflow_hidden().p(px(10. * z)).text_size(px(14. * z)).line_height(px(20. * z)).text_color(k.go).child(name.to_string()).into_any_element(),
                _ => div().size_full().overflow_hidden().p(px(10. * z)).child(mini(&n.text, z, k)).into_any_element(),
            }
        };
        let dots = (on && one && c.edit.is_none()).then(|| {
            let dot = |x: f32, y: f32| div().absolute().left(px(x * n.w * z - 5.)).top(px(y * n.h * z - 5.)).size(px(10.)).bg(k.sheet).border_2().border_color(k.go);
            div().absolute().size_full().top_0().left_0().child(dot(0., 0.5)).child(dot(1., 0.5)).child(dot(0.5, 0.)).child(dot(0.5, 1.)).child(div().absolute().left(px(n.w * z - 7.)).top(px(n.h * z - 7.)).size(px(12.)).bg(k.go))
        });
        div()
            .absolute()
            .left(px((n.x - c.at.0) * z))
            .top(px((n.y - c.at.1) * z))
            .w(px(n.w * z))
            .h(px(n.h * z))
            .when(n.kind != "group" && !ink, |d| d.bg(col.and_then(|x| k.tint(x)).unwrap_or(k.sheet)))
            .when(n.kind == "group", |d| d.bg(col.and_then(|x| k.tint(x)).unwrap_or(k.hover).opacity(0.5)).border_dashed())
            .when(!ink || on, |d| d.border_color(edge).map(|d| if on || col.is_some() { d.border_2() } else { d.border_1() }))
            .child(inside)
            .children(dots)
            .into_any_element()
    }
}

/// A point on a curve.
fn along(c: &[(f32, f32); 4], t: f32) -> (f32, f32) {
    let u = 1. - t;
    let f = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3. * u * u * t * b + 3. * u * t * t * c + t * t * t * d;
    (f(c[0].0, c[1].0, c[2].0, c[3].0), f(c[0].1, c[1].1, c[2].1, c[3].1))
}

impl Canvas {
    /// The card being written on.
    pub fn editing(&self) -> Option<Entity<TextareaState>> {
        self.edit.as_ref().map(|e| e.1.clone())
    }

    fn spot(&self, p: Point<Pixels>) -> (f32, f32) {
        let d = p - self.space.get().origin;
        (self.at.0 + f32::from(d.x) / self.z, self.at.1 + f32::from(d.y) / self.z)
    }

    /// Whether the page has anything on it worth telling the agent about.
    pub fn words(&self) -> String {
        self.doc.nodes.iter().filter(|n| self.sel.is_empty() || self.sel.contains(&n.id)).filter(|n| n.kind != "file").map(|n| n.text.as_str()).collect::<Vec<_>>().join("\n---\n")
    }

    fn curve(&self, e: &Line) -> Option<[(f32, f32); 4]> {
        let (a, b) = (self.doc.node(&e.from)?, self.doc.node(&e.to)?);
        let f = facing(a, b);
        let (s, t) = (e.sides.0.as_deref().unwrap_or(f.0), e.sides.1.as_deref().unwrap_or(f.1));
        let (p, q) = (a.side(s), b.side(t));
        let far = ((p.0 - q.0).hypot(p.1 - q.1) * 0.4).clamp(20., 160.);
        let out = |p: (f32, f32), s: &str| match s {
            "left" => (p.0 - far, p.1),
            "right" => (p.0 + far, p.1),
            "top" => (p.0, p.1 - far),
            _ => (p.0, p.1 + far),
        };
        Some([p, out(p, s), out(q, t), q])
    }
}
