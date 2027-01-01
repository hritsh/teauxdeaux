//! Drawing on the Space: pen, lines, arrows that hold on to cards, boxes, ovals and words.
//! A box is also a group: moving it takes along what lies inside.

use crate::{app::{*, View}, motion::{LENGTH, Tap, moook, ms}, pix::pix, theme::*};
use gpui_kit::{prelude::FluentBuilder, *};
use std::{collections::{HashMap, HashSet}, time::Instant};
use tdx_core::{draw::*, model::SPACE, store::new_id};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Tool {
    #[default]
    Pick,
    Draw(Kind),
    Rub,
}

/// What the hand is doing to what is drawn.
pub enum Hold {
    /// Making one: where it began.
    New(Pt),
    /// Moving one, and what lies inside it.
    Move { from: Pt, was: Shape, moved: bool },
    /// Pulling an end of a line, or a corner; the other corner stays.
    End(usize),
    Corner(Pt),
    Rub,
}

#[derive(Default)]
pub struct Art {
    pub all: Vec<Shape>,
    pub tool: Tool,
    pub sel: Option<String>,
    pub hold: Option<Hold>,
    /// The one being made or changed, as it is now. It stands in for the saved one.
    pub live: Option<Shape>,
    /// What a moving box carries: cards and shapes, and how far so far.
    pub carry: HashSet<String>,
    pub by: Pt,
    /// Under the eraser, gone when it is lifted.
    rubbed: HashSet<String>,
    /// Just made, and just rubbed out: these spring in and shrink away.
    born: HashMap<String, Instant>,
    going: Vec<(Shape, Instant)>,
}

pub const TOOLS: [(Tool, &str, &str, &str, &str); 8] = [
    (Tool::Pick, "draw-pick", "arrow", "Pick and move", "V"),
    (Tool::Draw(Kind::Pen), "draw-pen", "pencil", "Pen", "P"),
    (Tool::Draw(Kind::Line), "draw-line", "line", "Line", "L"),
    (Tool::Draw(Kind::Arrow), "draw-arrow", "toward", "Arrow. Ends hold on to cards", "A"),
    (Tool::Draw(Kind::Box), "draw-box", "square", "Box. Moving it takes what is inside", "B"),
    (Tool::Draw(Kind::Oval), "draw-oval", "oval", "Oval", "O"),
    (Tool::Draw(Kind::Text), "draw-text", "text", "Words", "T"),
    (Tool::Rub, "draw-rub", "eraser", "Eraser", "E"),
];
pub const HUES: [&str; 8] = ["ink", "red", "orange", "yellow", "green", "blue", "purple", "pink"];
const THICK: [f32; 3] = [2., 4., 8.];

/// Lines are thin, so on black paper they need more light than a filled block does.
fn hue(c: &str, k: Ink) -> Hsla {
    match (c, k.dark) {
        ("ink", _) => k.ink,
        ("red", true) => rgb(0xff6b5e).into(),
        ("blue", true) => rgb(0x4da3ff).into(),
        ("purple", true) => rgb(0xa98bff).into(),
        ("yellow", false) => rgb(0xd9a400).into(),
        _ => k.solid(c).0,
    }
}

/// A box with its top left first.
fn square(a: Pt, b: Pt) -> Vec<Pt> {
    vec![(a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1))]
}

/// Shift keeps boxes square and lines level, upright or at 45°.
fn straight(from: Pt, to: Pt, line: bool) -> Pt {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let m = dx.abs().max(dy.abs());
    if line && dx.abs() > dy.abs() * 2.4 {
        (to.0, from.1)
    } else if line && dy.abs() > dx.abs() * 2.4 {
        (from.0, to.1)
    } else {
        (from.0 + m * dx.signum(), from.1 + m * dy.signum())
    }
}

fn mid(b: Box4) -> Pt {
    ((b.0 + b.2) / 2., (b.1 + b.3) / 2.)
}

type Boxes = HashMap<String, Box4>;

/// Where a line starts and ends now, wherever the things it holds on to have gone.
fn ends(s: &Shape, at: &Boxes) -> Vec<Pt> {
    let hold = |id: &Option<String>| id.as_ref().and_then(|i| at.get(i)).copied();
    let (a, b) = (hold(&s.a), hold(&s.b));
    if s.p.len() != 2 || a.is_none() && b.is_none() {
        return s.p.clone();
    }
    let (p, q) = (a.map_or(s.p[0], mid), b.map_or(s.p[1], mid));
    vec![a.map_or(p, |a| leave(a, q, 5.)), b.map_or(q, |b| leave(b, p, 5.))]
}

impl Tdx {
    pub fn load_art(&mut self) {
        let v = self.store.drawings().unwrap_or_default();
        if v != self.sp.art.all {
            self.sp.art.all = v;
        }
        let a = &mut self.sp.art;
        if a.sel.as_ref().is_some_and(|s| !a.all.iter().any(|d| d.id == *s)) {
            a.sel = None;
        }
    }

    /// Every card's box on the page, as it was last drawn, and every box that can be held.
    pub fn boxes(&self) -> Boxes {
        let z = self.lay.space[2];
        let seen = self.motion.borrow();
        let art = &self.sp.art;
        let mut m: Boxes = self.b.places.iter().filter(|p| p.ctype == SPACE).map(|p| {
            let (mut x, mut y, w) = (p.x as f32, p.y as f32, p.w as f32);
            let h = seen.seen.get(format!("sp|{}", p.item_id).as_str()).map_or_else(|| self.tall_at(&p.item_id, w, p.h as f32), |b| f32::from(b.size.height) / z);
            if art.carry.contains(&p.item_id) {
                (x, y) = (x + art.by.0, y + art.by.1);
            }
            if let (Some(d), Some(h)) = (&self.drag, self.sp.hand) && d.card.item == p.item_id {
                (x, y) = h;
            }
            (p.item_id.clone(), (x, y, x + w, y + h))
        }).collect();
        m.extend(self.art_now().into_iter().filter(|s| matches!(s.k, Kind::Box | Kind::Oval | Kind::Text)).map(|s| (s.id.clone(), s.bounds())));
        m
    }

    /// What is drawn as it is this moment, with the one in the hand where the hand has it.
    fn art_now(&self) -> Vec<Shape> {
        let a = &self.sp.art;
        let mut v: Vec<Shape> = a.all.iter().filter(|s| !a.rubbed.contains(&s.id) && a.live.as_ref().is_none_or(|l| l.id != s.id)).cloned().collect();
        for s in v.iter_mut().filter(|s| a.carry.contains(&s.id)) {
            s.shift(a.by.0, a.by.1);
        }
        let at = a.live.as_ref().map_or(v.len(), |l| v.iter().position(|s| l.n > 0 && s.n > l.n).unwrap_or(v.len()));
        v.splice(at..at, a.live.clone());
        v
    }

    pub fn art_bounds(&self) -> Vec<Box4> {
        self.sp.art.all.iter().map(|s| s.bounds()).collect()
    }

    /// The card or box under a point, for a line to hold on to. The smallest wins.
    fn holdable(&self, at: Pt, not: &str) -> Option<String> {
        let b = self.boxes();
        b.into_iter().filter(|(id, b)| id != not && at.0 >= b.0 && at.0 <= b.2 && at.1 >= b.1 && at.1 <= b.3).min_by(|x, y| ((x.1.2 - x.1.0) * (x.1.3 - x.1.1)).total_cmp(&((y.1.2 - y.1.0) * (y.1.3 - y.1.1)))).map(|x| x.0)
    }

    fn pick_tool(&mut self, t: Tool, cx: &mut Context<Self>) {
        let a = &mut self.sp.art;
        (a.tool, a.hold, a.live) = (t, None, None);
        a.rubbed.clear();
        if t != Tool::Pick {
            a.sel = None;
            self.cur.item = None;
        }
        self.tap(Tap::Snap);
        cx.notify();
    }

    /// Change the one that is picked, and what the next one will look like.
    fn restyle(&mut self, f: impl Fn(&mut Shape), cx: &mut Context<Self>) {
        let now = self.sp.art.sel.as_ref().and_then(|i| self.sp.art.all.iter().find(|s| s.id == *i)).cloned();
        if let Some(mut s) = now {
            f(&mut s);
            self.sp.art.born.insert(s.id.clone(), Instant::now());
            self.act(cx, |st| st.draw(&s));
        }
        self.lay.save();
        cx.notify();
    }

    pub fn run_draw(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(what) = cmd.strip_prefix("draw-") else { return false };
        if self.view != View::Space {
            self.set_view(View::Space, cx);
        }
        if self.lay.space_split {
            self.run_space("space-split", window, cx);
        }
        self.close_draft(true, window, cx);
        window.focus(&self.focus, cx);
        if let Some(t) = TOOLS.iter().find(|t| t.1 == cmd) {
            let t = if self.sp.art.tool == t.0 { Tool::Pick } else { t.0 };
            self.pick_tool(t, cx);
        } else if let Some(c) = what.strip_prefix("hue:") {
            self.lay.pen.0 = c.into();
            self.restyle(|s| s.c = c.into(), cx);
        } else if let Some(w) = what.strip_prefix("thick:").and_then(|w| w.parse::<f32>().ok()) {
            self.lay.pen.1 = w;
            self.restyle(|s| s.w = w, cx);
        } else if what == "fill" {
            let on = self.sp.art.sel.as_ref().and_then(|i| self.sp.art.all.iter().find(|s| s.id == *i)).map_or(!self.lay.pen.2, |s| !s.f);
            self.lay.pen.2 = on;
            self.restyle(|s| s.f = on, cx);
        } else if what == "copy" {
            let s = self.sp.art.sel.as_ref().and_then(|i| self.sp.art.all.iter().find(|s| s.id == *i)).cloned();
            if let Some(mut s) = s {
                (s.id, s.n, s.a, s.b) = (new_id(), 0, None, None);
                s.shift(24., 24.);
                self.keep_art(s, cx);
            }
        } else if what == "delete" {
            self.art_gone(cx);
        }
        true
    }

    /// True if something drawn was picked, and now it is gone.
    pub fn art_gone(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.sp.art.sel.take() else { return false };
        if let Some(s) = self.sp.art.all.iter().find(|s| s.id == id).cloned() {
            self.sp.art.going.push((s, Instant::now()));
        }
        self.act(cx, |s| s.rub_out(&id));
        self.tap(Tap::Land);
        cx.notify();
        true
    }

    fn keep_art(&mut self, s: Shape, cx: &mut Context<Self>) {
        self.sp.art.born.insert(s.id.clone(), Instant::now());
        self.act(cx, |st| st.draw(&s));
        self.sp.art.sel = Some(s.id);
        self.cur.item = None;
        self.tap(Tap::Land);
        cx.notify();
    }

    /// While a tool is out or something drawn is picked, single letters are the tools'.
    pub fn art_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let a = &self.sp.art;
        if self.view != View::Space || self.lay.space_split || a.tool == Tool::Pick && a.sel.is_none() || self.sp.draft.is_some() || self.pal.is_some() || self.settings.is_some() || self.sweep.is_some() || self.detail.is_some() || !self.focus.is_focused(window) {
            return false;
        }
        let m = &k.modifiers;
        if m.platform && k.key == "d" && a.sel.is_some() {
            return self.run_draw("draw-copy", window, cx);
        }
        if m.platform || m.control || m.alt {
            return false;
        }
        let cmd = match k.key.as_str() {
            "escape" => {
                (self.sp.art.hold, self.sp.art.live, self.sp.art.sel) = (None, None, None);
                self.sp.art.carry.clear();
                self.pick_tool(Tool::Pick, cx);
                return true;
            }
            "backspace" | "delete" if a.sel.is_some() => "draw-delete".into(),
            "d" => "draw-pen".into(),
            "r" => "draw-box".into(),
            "f" => "draw-fill".into(),
            d if d.len() == 1 && ("1"..="8").contains(&d) => format!("draw-hue:{}", HUES[d.parse::<usize>().unwrap_or(1) - 1]),
            l => match TOOLS.iter().find(|t| t.4.eq_ignore_ascii_case(l)) {
                Some(t) if t.0 == a.tool => return true,
                Some(t) => t.1.into(),
                None => return false,
            },
        };
        self.run_draw(&cmd, window, cx)
    }

    // ---- the pointer -----------------------------------------------------------------------

    fn handles(s: &Shape, at: &Boxes) -> Vec<Pt> {
        match s.k {
            Kind::Line | Kind::Arrow => ends(s, at),
            Kind::Box | Kind::Oval => { let b = s.bounds(); vec![(b.0, b.1), (b.2, b.1), (b.2, b.3), (b.0, b.3)] }
            _ => vec![],
        }
    }

    /// The pointer went down on the page. True if that was about something drawn.
    pub fn art_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.lay.space_split {
            return false;
        }
        let (p, z) = (self.page_pt(e.position), self.lay.space[2]);
        let (colour, wide, full) = self.lay.pen.clone();
        match self.sp.art.tool {
            Tool::Draw(Kind::Text) => {
                let s = Shape { id: new_id(), k: Kind::Text, c: colour, w: wide, ..Default::default() };
                let p = (p.0, p.1 - s.size() * 0.65);
                self.pick_tool(Tool::Pick, cx);
                self.write_label(Shape { p: vec![p], ..s }, window, cx);
                return true;
            }
            Tool::Draw(k) => {
                let holds = matches!(k, Kind::Line | Kind::Arrow).then(|| self.holdable(p, "")).flatten();
                self.sp.art.live = Some(Shape { id: new_id(), k, p: if k == Kind::Pen { vec![p] } else { vec![p, p] }, c: colour, w: wide, f: full, a: holds, ..Default::default() });
                self.sp.art.hold = Some(Hold::New(p));
                cx.notify();
                return true;
            }
            Tool::Rub => {
                self.sp.art.hold = Some(Hold::Rub);
                self.rub(p, z, cx);
                return true;
            }
            Tool::Pick => {}
        }
        // The dots of the one that is picked come first: they stick out of it.
        let boxes = self.boxes();
        if let Some(s) = self.sp.art.sel.as_ref().and_then(|i| self.sp.art.all.iter().find(|s| s.id == *i)).cloned() {
            let v = Self::handles(&s, &boxes);
            if let Some(n) = v.iter().position(|q| (q.0 - p.0).hypot(q.1 - p.1) * z < 11.) {
                self.sp.art.hold = Some(if v.len() == 2 { Hold::End(n) } else { Hold::Corner(v[(n + 2) % 4]) });
                // From here on the ends are where they look to be.
                self.sp.art.live = Some(if v.len() == 2 { Shape { p: v, ..s } } else { s });
                cx.notify();
                return true;
            }
        }
        let hit = self.sp.art.all.iter().rev().find(|s| Shape { p: ends(s, &boxes), ..(*s).clone() }.touched(p, 6. / z)).cloned();
        let Some(s) = hit else {
            if self.sp.art.sel.take().is_some() {
                cx.notify();
            }
            return false;
        };
        self.cur.item = None;
        self.sp.art.sel = Some(s.id.clone());
        if e.click_count == 2 && matches!(s.k, Kind::Box | Kind::Oval | Kind::Text) {
            self.write_label(s, window, cx);
            return true;
        }
        self.sp.art.carry.clear();
        if s.k == Kind::Box && !e.modifiers.platform {
            let b = s.bounds();
            let inside = |q: Pt| q.0 > b.0 && q.0 < b.2 && q.1 > b.1 && q.1 < b.3;
            let cards = boxes.iter().filter(|(id, q)| **id != s.id && inside(mid(**q)) && self.b.item(id).is_some()).map(|x| x.0.clone());
            let drawn = self.sp.art.all.iter().filter(|o| o.id != s.id && { let q = o.bounds(); inside((q.0, q.1)) && inside((q.2, q.3)) }).map(|o| o.id.clone());
            self.sp.art.carry = cards.chain(drawn).collect();
        }
        self.sp.art.by = (0., 0.);
        self.sp.art.hold = Some(Hold::Move { from: p, was: s, moved: false });
        cx.notify();
        true
    }

    fn rub(&mut self, p: Pt, z: f32, cx: &mut Context<Self>) {
        let boxes = self.boxes();
        let hit: Vec<Shape> = self.sp.art.all.iter().filter(|s| !self.sp.art.rubbed.contains(&s.id) && Shape { p: ends(s, &boxes), ..(*s).clone() }.touched(p, 9. / z)).cloned().collect();
        for s in hit {
            self.sp.art.rubbed.insert(s.id.clone());
            self.sp.art.going.push((s, Instant::now()));
            self.tap(Tap::Snap);
            cx.notify();
        }
    }

    pub fn art_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        let (p, z) = (self.page_pt(e.position), self.lay.space[2]);
        let Some(hold) = self.sp.art.hold.take() else { return false };
        if e.pressed_button.is_none() {
            self.sp.art.hold = Some(hold);
            self.art_up(cx);
            return true;
        }
        let a = &mut self.sp.art;
        let hold = match hold {
            Hold::New(from) => {
                if let Some(s) = &mut a.live {
                    match s.k {
                        Kind::Pen => if s.p.last().is_none_or(|l| (l.0 - p.0).hypot(l.1 - p.1) * z > 1.5) { s.p.push(p) },
                        Kind::Line | Kind::Arrow => s.p[1] = if e.modifiers.shift { straight(from, p, true) } else { p },
                        _ => s.p = square(from, if e.modifiers.shift { straight(from, p, false) } else { p }),
                    }
                }
                Hold::New(from)
            }
            Hold::End(n) => {
                if let Some(s) = &mut a.live {
                    s.p[n] = if e.modifiers.shift { straight(s.p[1 - n], p, true) } else { p };
                    if n == 0 { s.a = None } else { s.b = None }
                }
                Hold::End(n)
            }
            Hold::Corner(stays) => {
                if let Some(s) = &mut a.live {
                    s.p = square(stays, if e.modifiers.shift { straight(stays, p, false) } else { p });
                }
                Hold::Corner(stays)
            }
            Hold::Move { from, was, moved } => {
                let d = (p.0 - from.0, p.1 - from.1);
                let moved = moved || d.0.hypot(d.1) * z > 3.;
                if moved {
                    let mut s = was.clone();
                    s.shift(d.0, d.1);
                    // Dragged away by its middle, a line lets go.
                    (s.a, s.b) = (None, None);
                    (a.live, a.by) = (Some(s), d);
                }
                Hold::Move { from, was, moved }
            }
            Hold::Rub => {
                self.rub(p, z, cx);
                Hold::Rub
            }
        };
        self.sp.art.hold = Some(hold);
        // What a carried card does follows the hand, not a spring.
        self.sp.still |= !self.sp.art.carry.is_empty();
        cx.notify();
        true
    }

    pub fn art_up(&mut self, cx: &mut Context<Self>) {
        let Some(hold) = self.sp.art.hold.take() else { return };
        let z = self.lay.space[2];
        let live = self.sp.art.live.take();
        cx.notify();
        match hold {
            Hold::Rub => {
                let ids: Vec<String> = std::mem::take(&mut self.sp.art.rubbed).into_iter().collect();
                if !ids.is_empty() {
                    self.act(cx, |s| s.batch("rub out", |s| ids.iter().try_for_each(|i| s.rub_out(i))));
                }
            }
            Hold::New(from) => {
                let Some(mut s) = live else { return };
                let b = s.bounds();
                let tiny = (b.2 - b.0).hypot(b.3 - b.1) * z < 6.;
                if s.k == Kind::Pen {
                    s.p = thin(&s.p, 0.7 / z);
                    self.keep_art(s, cx);
                    // The pen stays in the hand, so nothing is picked.
                    self.sp.art.sel = None;
                    return;
                }
                if tiny {
                    if !matches!(s.k, Kind::Box | Kind::Oval) {
                        return;
                    }
                    // Only a click: one of an ordinary size, there.
                    s.p = square((from.0 - 90., from.1 - 55.), (from.0 + 90., from.1 + 55.));
                }
                if matches!(s.k, Kind::Line | Kind::Arrow) {
                    s.b = self.holdable(s.p[1], &s.id).filter(|b| s.a.as_ref() != Some(b));
                    if s.a.is_some() && s.b.is_none() && self.holdable(s.p[1], &s.id) == s.a {
                        s.a = None;
                    }
                }
                self.keep_art(s, cx);
                self.sp.art.tool = Tool::Pick;
            }
            Hold::End(n) => {
                let Some(mut s) = live else { return };
                let other = if n == 0 { s.b.clone() } else { s.a.clone() };
                let to = self.holdable(s.p[n], &s.id).filter(|t| other.as_ref() != Some(t));
                if n == 0 { s.a = to } else { s.b = to }
                self.keep_art(s, cx);
            }
            Hold::Corner(_) => if let Some(s) = live.filter(|s| { let b = s.bounds(); b.2 - b.0 > 4. && b.3 - b.1 > 4. }) { self.keep_art(s, cx) },
            Hold::Move { moved, .. } => {
                let (carry, by) = (std::mem::take(&mut self.sp.art.carry), std::mem::take(&mut self.sp.art.by));
                let Some(s) = live.filter(|_| moved) else { return };
                let cards: Vec<(String, (f64, f64, f64, f64))> = self.b.places.iter().filter(|p| p.ctype == SPACE && carry.contains(&p.item_id)).map(|p| (p.item_id.clone(), (p.x + by.0 as f64, p.y + by.1 as f64, p.w, p.h))).collect();
                let drawn: Vec<Shape> = self.sp.art.all.iter().filter(|o| carry.contains(&o.id)).cloned().map(|mut o| { o.shift(by.0, by.1); o }).collect();
                self.sp.still = true;
                self.act(cx, |st| st.batch("move", |st| {
                    cards.iter().try_for_each(|(id, at)| st.space_put(id, false, *at))?;
                    drawn.iter().try_for_each(|o| st.draw(o))?;
                    st.draw(&s)
                }));
                self.tap(Tap::Land);
            }
        }
    }

    /// Words of their own, or on a box.
    fn write_label(&mut self, s: Shape, window: &mut Window, cx: &mut Context<Self>) {
        let at = if s.k == Kind::Text { s.p[0] } else { let b = s.bounds(); (b.0 + 8., if s.k == Kind::Box && b.3 - b.1 > 160. { b.1 + 6. } else { mid(b).1 - 16. }) };
        let text = s.t.clone();
        self.space_draft(at, window, cx);
        if let Some(d) = &mut self.sp.draft {
            d.label = Some(s);
            d.ed.update(cx, |e, cx| e.set_value(text, window, cx));
        }
    }

    pub fn label_done(&mut self, mut s: Shape, text: &str, cx: &mut Context<Self>) {
        let t = text.trim();
        if t == s.t {
            return;
        }
        let old = !s.t.is_empty();
        s.t = t.chars().take(2000).collect();
        if s.t.is_empty() && s.k == Kind::Text {
            if old {
                self.act(cx, |st| st.rub_out(&s.id));
            }
            return;
        }
        self.keep_art(s, cx);
    }

    // ---- drawing it ------------------------------------------------------------------------

    /// What lies under the cards (boxes), what lies over them (lines), and the words.
    pub fn render_art(&mut self, at: Pt, z: f32, view: (f32, f32), k: Ink, window: &mut Window, cx: &mut Context<Self>) -> (Vec<AnyElement>, Vec<AnyElement>) {
        let still = cx.reduce_motion();
        let a = &mut self.sp.art;
        a.born.retain(|_, t| ms(*t) < LENGTH && !still);
        a.going.retain(|g| ms(g.1) < 130. && !still);
        if !a.born.is_empty() || !a.going.is_empty() {
            window.request_animation_frame();
        }
        if a.all.is_empty() && a.live.is_none() && a.going.is_empty() {
            return (vec![], vec![]);
        }
        let boxes = self.boxes();
        let a = &self.sp.art;
        let sel = a.sel.as_ref().or(a.live.as_ref().filter(|_| a.tool == Tool::Pick).map(|l| &l.id));
        let editing = self.sp.draft.as_ref().and_then(|d| d.label.as_ref()).map(|l| l.id.as_str());
        let (mut under, mut over, mut words, mut dots) = (vec![], vec![], vec![], vec![]);
        let all = self.art_now();
        let all = all.iter().map(|s| {
            // Pebble's curve: starts a third smaller, goes a touch past, settles.
            let f = a.born.get(&s.id).and_then(|t| moook(ms(*t), 60.)).map_or(1., |left| 1. - 0.35 * left / 60.);
            (s, f)
        }).chain(a.going.iter().map(|g| (&g.0, 1. - ms(g.1) / 130.)));
        for (s, f) in all {
            let pts = ends(s, &boxes);
            let s2 = Shape { p: pts, ..s.clone() };
            let b = s2.bounds();
            let pad = s.w * 3. + 20.;
            if b.2 + pad < at.0 || b.0 - pad > at.0 + view.0 || b.3 + pad < at.1 || b.1 - pad > at.1 + view.1 {
                continue;
            }
            let c = mid(b);
            let to = |p: Pt| ((c.0 + (p.0 - c.0) * f - at.0) * z, (c.1 + (p.1 - c.1) * f - at.1) * z);
            let p: Vec<Pt> = s2.p.iter().map(|p| to(*p)).collect();
            let col = hue(&s.c, k);
            if !s.t.is_empty() && editing != Some(s.id.as_str()) {
                let size = s.size() * z * f;
                let d = div().absolute().text_size(px(size)).line_height(px(size * 1.3)).font_weight(FontWeight::SEMIBOLD).text_color(if s.k == Kind::Text { col } else { k.ink });
                let (l, t) = to((b.0, b.1));
                let (r, e) = to((b.2, b.3));
                words.push(if s.k == Kind::Text {
                    d.left(px(l)).top(px(t)).whitespace_nowrap().children(s.t.lines().map(|l| div().child(if l.is_empty() { " ".to_string() } else { l.to_string() }))).into_any_element()
                } else {
                    d.left(px(l)).top(px(t)).w(px(r - l)).h(px(e - t)).overflow_hidden().p(px(8. * z)).flex().map(|d| if s.k == Kind::Box && b.3 - b.1 > 160. { d } else { d.items_center().justify_center().text_center() }).child(s.t.clone()).into_any_element()
                });
            }
            if sel == Some(&s.id) && a.tool == Tool::Pick {
                match s.k {
                    Kind::Pen | Kind::Text => dots.push((to((b.0, b.1)), Some(to((b.2, b.3))))),
                    _ => dots.extend(Self::handles(&s2, &boxes).into_iter().map(|q| (to(q), None))),
                }
            }
            if s.k != Kind::Text {
                if matches!(s.k, Kind::Box | Kind::Oval) { &mut under } else { &mut over }.push((s.k, p, col, (s.w * z * f).max(0.8), s.f));
            }
        }
        let layer = |v: Vec<(Kind, Vec<Pt>, Hsla, f32, bool)>, dots: Vec<(Pt, Option<Pt>)>| {
            (!v.is_empty() || !dots.is_empty()).then(|| canvas(|_, _, _| {}, move |b, _, window, _| {
                let o = b.origin;
                for (kind, p, col, w, full) in &v {
                    stroke(window, o, *kind, p, *col, *w, *full, k);
                }
                for (q, r) in &dots {
                    let at = o + point(px(q.0), px(q.1));
                    match r {
                        Some(r) => window.paint_quad(outline(Bounds::from_corners(at - point(px(6.), px(6.)), o + point(px(r.0 + 6.), px(r.1 + 6.))), k.go, BorderStyle::Dashed)),
                        None => {
                            window.paint_quad(fill(Bounds::centered_at(at, size(px(11.), px(11.))), k.go));
                            window.paint_quad(fill(Bounds::centered_at(at, size(px(7.), px(7.))), k.sheet));
                        }
                    }
                }
            }).absolute().size_full().into_any_element())
        };
        (layer(under, vec![]).into_iter().collect(), layer(over, dots).into_iter().chain(words).collect())
    }

    /// The tools, along the bottom. What they draw with comes up over them when it matters.
    pub fn render_tools(&self, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let a = &self.sp.art;
        let one = a.sel.as_ref().and_then(|i| a.all.iter().find(|s| s.id == *i));
        let (colour, wide, full) = one.map_or(self.lay.pen.clone(), |s| (s.c.clone(), s.w, s.f));
        let key = |cmd: String, on: bool, cx: &mut Context<Self>| {
            let c = cmd.clone();
            div().id(SharedString::from(cmd)).size(px(30.)).flex_none().flex().items_center().justify_center().cursor_pointer().when(on, |d| d.bg(k.go).text_color(k.on_go)).when(!on, |d| d.hover(|d| d.bg(k.hover))).on_click(cx.listener(move |t, _, w, cx| {
                t.run_draw(&c, w, cx);
            }))
        };
        let tip = |s: String| move |w: &mut Window, cx: &mut App| gpui_kit::component::tooltip::Tooltip::new(s.clone()).build(w, cx);
        let tools: Vec<_> = TOOLS.iter().map(|t| key(t.1.into(), a.tool == t.0, cx).child(pix(t.2, 16.)).tooltip(tip(format!("{}  {}", t.3, t.4)))).collect();
        let bar = || div().p(px(3.)).flex().gap(px(2.)).bg(k.panel).border_2().border_color(k.ink).shadow_lg().occlude();
        let draws = matches!(a.tool, Tool::Draw(_)) || one.is_some();
        let kind = one.map(|s| s.k).or(if let Tool::Draw(k) = a.tool { Some(k) } else { None });
        let more = draws.then(|| {
            let hues: Vec<_> = HUES.iter().enumerate().map(|(n, c)| key(format!("draw-hue:{c}"), colour == *c, cx).child(div().size(px(18.)).bg(hue(c, k)).border_1().border_color(k.edge)).tooltip(tip(format!("{}  {}", if *c == "ink" { "Black or white" } else { c }, n + 1)))).collect();
            let thick: Vec<_> = THICK.iter().enumerate().map(|(n, w)| key(format!("draw-thick:{w}"), wide == *w, cx).child(div().w(px(18.)).h(px([2., 4., 8.][n])).bg(if wide == *w { k.on_go } else { k.ink })).tooltip(tip(["Thin", "Middling", "Thick"][n].into()))).collect();
            bar().children(hues).child(div().w(px(1.)).mx(px(2.)).bg(k.rule)).children(thick)
                .when(matches!(kind, Some(Kind::Box | Kind::Oval)), |d| d.child(key("draw-fill".into(), full, cx).child(pix("fill", 16.)).tooltip(tip("Filled in  F".into()))))
                .when(one.is_some(), |d| d.child(key("draw-delete".into(), false, cx).child(pix("trash", 16.)).tooltip(tip("Rub it out  ⌫".into()))))
        });
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(12.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .children(more.map(|m| crate::motion::slide("draw-more", &self.motion, Point::default(), true, m)))
            .child(bar().children(tools))
            .into_any_element()
    }
}

#[allow(clippy::too_many_arguments)]
fn stroke(window: &mut Window, o: Point<Pixels>, kind: Kind, p: &[Pt], col: Hsla, w: f32, full: bool, k: Ink) {
    let at = |q: Pt| o + point(px(q.0), px(q.1));
    let Some(first) = p.first().copied() else { return };
    let inside = if k.dark { col.opacity(0.2) } else { col.opacity(0.16) };
    match kind {
        Kind::Box if p.len() == 2 => {
            let b = Bounds::from_corners(at(p[0]), at(p[1]));
            window.paint_quad(quad(b, px(0.), if full { inside } else { hsla(0., 0., 0., 0.) }, px(w), col, BorderStyle::Solid));
        }
        Kind::Oval if p.len() == 2 => {
            let (c, rx, ry) = (((p[0].0 + p[1].0) / 2., (p[0].1 + p[1].1) / 2.), (p[1].0 - p[0].0) / 2., (p[1].1 - p[0].1) / 2.);
            let round = |mut b: PathBuilder| {
                const C: f32 = 0.5523;
                let q = |x: f32, y: f32| at((c.0 + x * rx, c.1 + y * ry));
                b.move_to(q(1., 0.));
                b.cubic_bezier_to(q(0., 1.), q(1., C), q(C, 1.));
                b.cubic_bezier_to(q(-1., 0.), q(-C, 1.), q(-1., C));
                b.cubic_bezier_to(q(0., -1.), q(-1., -C), q(-C, -1.));
                b.cubic_bezier_to(q(1., 0.), q(C, -1.), q(1., -C));
                b.close();
                b.build()
            };
            if full && let Ok(b) = round(PathBuilder::fill()) {
                window.paint_path(b, inside);
            }
            if let Ok(b) = round(PathBuilder::stroke(px(w))) {
                window.paint_path(b, col);
            }
        }
        _ if p.len() == 1 => window.paint_quad(fill(Bounds::centered_at(at(first), size(px(w * 1.4), px(w * 1.4))), col)),
        Kind::Pen => {
            let mut b = PathBuilder::stroke(px(w));
            b.move_to(at(first));
            for q in p.windows(2).skip(1) {
                b.curve_to(at(((q[0].0 + q[1].0) / 2., (q[0].1 + q[1].1) / 2.)), at(q[0]));
            }
            b.line_to(at(p[p.len() - 1]));
            if let Ok(b) = b.build() {
                window.paint_path(b, col);
            }
        }
        _ => {
            let e = p[1];
            let len = (e.0 - first.0).hypot(e.1 - first.1).max(0.01);
            let (ux, uy) = ((e.0 - first.0) / len, (e.1 - first.1) / len);
            let head = if kind == Kind::Arrow { (w * 2. + 7.).min(len) } else { 0. };
            let mut b = PathBuilder::stroke(px(w));
            b.move_to(at(first));
            b.line_to(at((e.0 - ux * head * 0.7, e.1 - uy * head * 0.7)));
            if let Ok(b) = b.build() {
                window.paint_path(b, col);
            }
            if head > 0. {
                let mut h = PathBuilder::fill();
                h.move_to(at(e));
                h.line_to(at((e.0 - ux * head - uy * head * 0.55, e.1 - uy * head + ux * head * 0.55)));
                h.line_to(at((e.0 - ux * head + uy * head * 0.55, e.1 - uy * head - ux * head * 0.55)));
                h.close();
                if let Ok(h) = h.build() {
                    window.paint_path(h, col);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn lines_follow_what_they_hold() {
        let s = Shape { k: Kind::Arrow, p: vec![(0., 0.), (9., 9.)], a: Some("a".into()), b: Some("b".into()), ..Default::default() };
        let mut at: Boxes = HashMap::from([("a".to_string(), (0., 0., 100., 50.)), ("b".to_string(), (300., 0., 400., 50.))]);
        assert_eq!(ends(&s, &at), [(105., 25.), (295., 25.)]);
        at.insert("b".into(), (0., 300., 100., 350.));
        assert_eq!(ends(&s, &at), [(50., 55.), (50., 295.)]);
        at.clear();
        assert_eq!(ends(&s, &at), s.p, "both gone: where they were last");
    }

    #[test]
    fn shift_keeps_things_straight() {
        assert_eq!(straight((0., 0.), (100., 9.), true), (100., 0.));
        assert_eq!(straight((0., 0.), (-4., 90.), true), (0., 90.));
        assert_eq!(straight((0., 0.), (60., -50.), false), (60., -60.));
    }
}
