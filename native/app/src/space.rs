//! The Space: one endless page where tasks, notes and pictures lie anywhere. Every card is the
//! real item, so ticking, dating and undoing here is doing it everywhere. Its colour is how
//! close it is. Split in three, the same cards have a second spot each, in To do, Doing or Done.
//! Tasks snap together like blocks: what is snapped into a card is its subtask. Drawing is in
//! `draw.rs`, the map and the zoom in `hud.rs`.

use crate::{app::{*, View}, canvas::mini, keys::run, motion::{Tap, slide}, pix::{pix, tile}, theme::*};
use gpui_kit::{component::{input::{Input, InputEvent, Textarea, TextareaState}, native_menu::NativeMenu}, prelude::FluentBuilder, *};
use crate::zoom::{px, real, scaled, zoomed};
use serde_json::json;
use std::{cell::{Cell, RefCell}, collections::HashMap, rc::Rc};
use tdx_core::{model::*, parse::{self, Parsed}, reader::{self, blob_dir}, store::Store};

/// The list of what is due, among the categories at the side.
pub const SOON: &str = "soon";
/// A subtask inside a card on the Space; the container is the card it is in.
pub const SUB: &str = "sub";
pub const SECTIONS: [(&str, &str); 3] = [("To do", "blue"), ("Doing", "red"), ("Done", "green")];
const WIDE: f32 = 230.;
const SIDE: f32 = 272.;

#[derive(Default)]
pub struct Space {
    pub frame: Rc<Cell<Bounds<Pixels>>>,
    mouse: Cell<Point<Pixels>>,
    pan: Option<(Point<Pixels>, (f32, f32))>,
    /// Where the card being dragged is, on the page.
    pub hand: Option<(f32, f32)>,
    /// The card it would snap into, and after how many of its subtasks.
    snap: Option<(String, usize)>,
    pub art: crate::draw::Art,
    /// On the way from one view to another, since when.
    pub fly: Option<([f32; 3], [f32; 3], std::time::Instant)>,
    /// Where the map was drawn, and what it showed when the hand went down on it: it must not
    /// change its scale under the hand.
    pub map_at: Rc<Cell<Bounds<Pixels>>>,
    pub map_held: Option<crate::hud::Sheet>,
    /// It has been well inside, so an edge now means going further and not just coming in.
    within: bool,
    pub draft: Option<Draft>,
    /// The card at the edge under the pointer.
    peek: Option<String>,
    /// The view itself moved, so the cards go along without springing.
    pub still: bool,
    /// How far the three sections are scrolled.
    scroll: f32,
    shapes: RefCell<HashMap<String, f32>>,
}

/// Something being written straight onto the page.
pub struct Draft {
    at: (f32, f32),
    pub ed: Entity<TextareaState>,
    /// The words of something drawn, not a card.
    pub label: Option<tdx_core::draw::Shape>,
}

/// A card's place on the page as it is now: left, top, width, and how big it is drawn.
#[derive(Clone)]
struct Spot {
    id: String,
    x: f32,
    y: f32,
    w: f32,
    s: f32,
}

/// The colour of each step: its name, and whether it is the strong one.
fn paint(h: Heat) -> Option<(&'static str, bool)> {
    match h {
        Heat::Late => Some(("red", true)),
        Heat::Soon => Some(("orange", true)),
        Heat::Today => Some(("yellow", true)),
        Heat::Tomorrow => Some(("green", false)),
        Heat::Week => Some(("blue", false)),
        Heat::Far | Heat::None => None,
    }
}

/// The nearest clear place for something this big, looking along rows from `from`.
fn vacant(taken: &[(f32, f32, f32, f32)], from: (f32, f32), w: f32, h: f32) -> (f32, f32) {
    let free = |x: f32, y: f32| taken.iter().all(|t| x + w + 12. <= t.0 || t.0 + t.2 + 12. <= x || y + h + 12. <= t.1 || t.1 + t.3 + 12. <= y);
    (0..60).flat_map(|r| (0..4).map(move |c| (from.0 + c as f32 * (w + 16.), from.1 + r as f32 * 40.))).find(|p| free(p.0, p.1)).unwrap_or(from)
}

/// The closest card in a direction. Straight ahead beats nearer but off to the side.
fn toward(from: (f32, f32), all: &[(String, (f32, f32))], dx: f32, dy: f32) -> Option<String> {
    all.iter()
        .filter_map(|(id, p)| {
            let (x, y) = (p.0 - from.0, p.1 - from.1);
            let (ahead, off) = (x * dx + y * dy, (x * dy).abs() + (y * dx).abs());
            (ahead > 1.).then_some((ahead + off * 2.5, id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|x| x.1.clone())
}

impl Tdx {
    // ---- where things are ------------------------------------------------------------------

    /// The page point in the top left corner, and the zoom.
    fn lens(&self) -> ((f32, f32), f32) {
        let [x, y, z] = self.lay.space;
        if self.lay.space_split { ((0., self.sp.scroll), 1.) } else { ((x, y), z) }
    }

    pub fn page_pt(&self, p: Point<Pixels>) -> (f32, f32) {
        let d = p - self.sp.frame.get().origin;
        let (at, z) = self.lens();
        (at.0 + f32::from(d.x) / z, at.1 + f32::from(d.y) / z)
    }

    fn page_middle(&self) -> (f32, f32) {
        self.page_pt(self.sp.frame.get().center())
    }

    fn section_w(&self) -> f32 {
        (f32::from(self.sp.frame.get().size.width) / 3.).max(120.)
    }

    /// Which of the three sections an item is in. What has no stages stays where it was put.
    fn section(&self, i: &Item) -> usize {
        if !i.open() {
            2
        } else if i.is_task() {
            (self.b.stage(i, &self.today) == "doing") as usize
        } else {
            self.b.placed(&i.id, SPLIT).map_or(0, |p| p.x.floor().clamp(0., 2.) as usize)
        }
    }

    /// Bottom card first: the one put down last lies on top.
    fn spots(&self) -> Vec<Spot> {
        if !self.lay.space_split {
            let a = &self.sp.art;
            return self.b.places.iter().filter(|p| p.ctype == SPACE).map(|p| {
                let (dx, dy) = if a.carry.contains(&p.item_id) { a.by } else { (0., 0.) };
                Spot { id: p.item_id.clone(), x: p.x as f32 + dx, y: p.y as f32 + dy, w: p.w as f32, s: p.h as f32 }
            }).collect();
        }
        let sec = self.section_w();
        self.b
            .places
            .iter()
            .filter(|q| q.ctype == SPLIT && self.b.placed(&q.item_id, SPACE).is_some())
            .filter_map(|q| {
                let i = self.b.item(&q.item_id)?;
                let n = self.section(i) as f32;
                let w = (q.w as f32).min(sec - 16.);
                Some(Spot { id: q.item_id.clone(), x: n * sec + (q.x.fract() as f32 * sec).clamp(8., (sec - w - 8.).max(8.)), y: q.y as f32, w, s: q.h as f32 })
            })
            .collect()
    }

    /// Roughly how tall a card is, from when it was last drawn or else from its words.
    pub fn tall_at(&self, id: &str, w: f32, s: f32) -> f32 {
        let Some(i) = self.b.item(id) else { return 60. };
        let pic = i.image.as_ref().map_or(0., |n| w * self.shape(n));
        if i.kind == "image" {
            return pic;
        }
        let lines = |t: &str, px: f32| (t.chars().count() as f32 * px * s / (w - 52. * s).max(40.)).ceil().max(1.);
        let body = if i.is_task() { 0. } else { i.body.lines().take(14).map(|l| lines(l, 6.6)).sum::<f32>() * 18. };
        let kids = self.b.children.get(id).map_or(0., |k| k.iter().filter_map(|k| self.b.item(k)).map(|k| lines(&k.title, 7.4) * 17. + if k.due_date.is_some() { 30. } else { 14. }).sum::<f32>() + 8.);
        pic + (lines(&i.title, 7.6) * 19. + 34. + body + kids) * s
    }

    /// Height over width of a picture. Read once.
    fn shape(&self, name: &str) -> f32 {
        *self.sp.shapes.borrow_mut().entry(name.into()).or_insert_with(|| imagesize::size(blob_dir().join(name)).map_or(0.75, |s| s.height as f32 / s.width.max(1) as f32))
    }

    pub fn taken(&self) -> Vec<(f32, f32, f32, f32)> {
        self.b.places.iter().filter(|p| p.ctype == SPACE).map(|p| (p.x as f32, p.y as f32, p.w as f32, self.tall_at(&p.item_id, p.w as f32, p.h as f32))).collect()
    }

    /// What is on the Space, from the top down.
    pub fn space_ids(&self) -> Vec<String> {
        let mut v = self.spots();
        v.sort_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap_or(std::cmp::Ordering::Equal));
        v.into_iter().map(|s| s.id).collect()
    }

    /// Tasks at the side: due soon, or of one category. What is on the Space already is left out.
    pub fn space_side(&self, cat: &str) -> Vec<String> {
        let now = now_local();
        let out: std::collections::HashSet<&str> = self.b.places.iter().filter(|p| p.ctype == SPACE).map(|p| p.item_id.as_str()).collect();
        let mut v: Vec<(Heat, String, u32, i64, &str)> = self
            .b
            .items
            .values()
            .filter(|i| i.is_task() && i.open() && !out.contains(i.id.as_str()))
            // A dated task inside another must not go quiet, unless that one is on the page already.
            .filter(|i| i.parent_id.as_ref().is_none_or(|p| cat == SOON && i.due_date.is_some() && !out.contains(p.as_str())))
            .map(|i| (heat(i, now).0, i))
            .filter(|(h, i)| if cat == SOON { *h <= Heat::Tomorrow } else { self.b.cat(i).map_or("none", |c| c.0) == cat })
            .map(|(h, i)| (h, i.due_date.clone().unwrap_or("9".into()), i.minute(), -i.created_at, i.id.as_str()))
            .collect();
        v.sort();
        v.into_iter().map(|x| x.4.to_string()).collect()
    }

    /// Give everything a spot in its section that has none yet. Not something to undo.
    fn space_seat(&mut self, cx: &mut Context<Self>) {
        let sec = self.section_w();
        let now = now_local();
        let mut new: Vec<(Heat, String, f32, f32)> = self.b.places.iter().filter(|p| p.ctype == SPACE && self.b.placed(&p.item_id, SPLIT).is_none()).map(|p| (heat(&self.b.items[&p.item_id], now).0, p.item_id.clone(), (p.w as f32).min(sec * 0.86), (p.h as f32).min(1.6))).collect();
        if new.is_empty() {
            return;
        }
        new.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        let mut end = [14f32; 3];
        for s in self.spots() {
            let n = self.b.item(&s.id).map_or(0, |i| self.section(i));
            end[n] = end[n].max(s.y + self.tall_at(&s.id, s.w, s.s) + 12.);
        }
        let seats: Vec<(String, f64, f64, f64, f64)> = new
            .into_iter()
            .map(|(_, id, w, s)| {
                let n = self.section(&self.b.items[&id]);
                let y = end[n];
                end[n] += self.tall_at(&id, w, s) + 12.;
                (id, n as f64 + 0.06, y as f64, w as f64, s as f64)
            })
            .collect();
        self.act(cx, |s| s.batch("", |s| seats.iter().try_for_each(|(id, x, y, w, z)| s.space_put(id, true, (*x, *y, *w, *z)))));
    }

    /// Lay a card down with its corner at a point of the page. In the sections that also says
    /// what is happening with it.
    fn lay_down(&mut self, id: &str, at: (f32, f32), w: f32, s: f32, cx: &mut Context<Self>) {
        let Some(i) = self.b.item(id).cloned() else { return };
        if !self.lay.space_split {
            self.act(cx, |t| t.space_put(id, false, (at.0 as f64, at.1 as f64, w as f64, s as f64)));
            return;
        }
        let sec = self.section_w();
        let w = w.min(sec - 16.);
        let n = (((at.0 + w / 2.) / sec).floor() as i64).clamp(0, 2) as usize;
        let x = n as f64 + ((at.0 / sec - n as f32) as f64).clamp(0., 0.99);
        let first = self.b.placed(id, SPACE).is_none();
        let spot = first.then(|| vacant(&self.taken(), (self.lay.space[0] + 40., self.lay.space[1] + 40.), w, self.tall_at(id, w, s)));
        let to = (i.is_task() && self.section(&i) != n).then_some(["next", "doing", "done"][n]);
        let back = !i.is_task() && !i.open() && n < 2;
        self.act(cx, |t| {
            t.batch("move", |t| {
                if let Some((a, b)) = spot {
                    t.space_put(id, false, (a as f64, b as f64, w as f64, s as f64))?;
                }
                t.space_put(id, true, (x, at.1.max(4.) as f64, w as f64, s as f64))?;
                if back {
                    t.set_status(id, "open")?;
                }
                match to { Some(to) => t.set_stage(id, to, None), None => Ok(()) }
            })
        });
    }

    /// Put something on the Space without saying where: the first clear place in sight.
    fn bring(&mut self, id: &str, cx: &mut Context<Self>) {
        let (w, s) = (WIDE, 1.);
        let h = self.tall_at(id, w, s);
        if self.lay.space_split && self.view == View::Space {
            let n = self.b.item(id).map_or(0, |i| self.section(i));
            let taken: Vec<_> = self.spots().into_iter().map(|p| (p.x, p.y, p.w, self.tall_at(&p.id, p.w, p.s))).collect();
            let x = n as f32 * self.section_w() + 14.;
            let y = (0..200).map(|r| self.sp.scroll + 14. + r as f32 * 24.).find(|y| taken.iter().all(|t| x + w <= t.0 || t.0 + t.2 <= x || y + h + 10. <= t.1 || t.1 + t.3 + 10. <= *y)).unwrap_or(14.);
            return self.lay_down(id, (x, y), w, s, cx);
        }
        let [x, y, z] = self.lay.space;
        let at = vacant(&self.taken(), (x + 40. / z, y + 40. / z), w, h);
        self.act(cx, |t| t.space_put(id, false, (at.0 as f64, at.1 as f64, w as f64, s as f64)));
    }

    /// Off the page and back where it came from: the side if it is due, else the inbox or its day.
    fn pop_off(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(i) = self.b.item(id).cloned() else { return };
        self.act(cx, |s| if i.parent_id.is_some() { s.pull_out(id) } else { s.space_out(id) });
        let side = self.lay.space_peek && i.is_task() && i.open() && heat(&i, now_local()).0 <= Heat::Tomorrow;
        let said = match &i.due_date {
            _ if side => "Back at the side".to_string(),
            _ if self.b.placed(id, TRAY).is_some() => "Back in the inbox".into(),
            Some(d) if i.open() => format!("Off the Space. Still on for {}", short_date(d, &self.today)),
            _ => "Off the Space".into(),
        };
        self.say(said, cx);
        if [SPACE, SUB].contains(&self.cur.ctype.as_str()) && self.cur.item.as_deref() == Some(id) {
            self.cur.item = None;
        }
        self.tap(Tap::Land);
    }

    /// The place at the right edge that takes a card back, while one is in the hand.
    fn back_box(&self) -> Bounds<Pixels> {
        let f = self.sp.frame.get();
        Bounds::new(point(f.right() - px(138.), f.top() + px(14.)), size(px(138.), (f.size.height * 0.6).min(px(390.))))
    }

    pub fn space_zoom(&mut self, by: f32, about: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        if self.lay.space_split {
            return;
        }
        let p = about.unwrap_or(self.sp.frame.get().center()) - self.sp.frame.get().origin;
        let (x, y) = (f32::from(p.x), f32::from(p.y));
        let [ax, ay, z] = self.lay.space;
        let to = (z * by).clamp(0.15, 3.);
        self.sp.fly = None;
        self.lay.space = [ax + x / z - x / to, ay + y / z - y / to, to];
        self.sp.still = true;
        cx.notify();
    }

    /// What the list at the side shows; nothing shuts it. The cards stay where they are on screen.
    fn show_side(&mut self, s: &str, cx: &mut Context<Self>) {
        let by = (!s.is_empty()) as i32 - (!self.lay.space_side.is_empty()) as i32;
        self.lay.space[0] += by as f32 * SIDE / self.lay.space[2];
        self.lay.space_side = s.into();
        self.lay.save();
        self.sp.still = true;
        cx.notify();
    }

    fn space_fit(&mut self, cx: &mut Context<Self>) {
        self.sp.scroll = 0.;
        let f = self.sp.frame.get().size;
        let (w, h) = (f32::from(f.width), f32::from(f.height));
        let to = match self.extent() {
            Some((l, t, r, b)) => {
                // Room on the right for what peeks in.
                let z = ((w - 230.) / (r - l)).min((h - 130.) / (b - t)).clamp(0.15, 1.);
                [l - ((w - 150.) / z - (r - l)) / 2., t - ((h - 50.) / z - (b - t)) / 2., z]
            }
            None => [-40., -40., 1.],
        };
        self.fly(to, cx);
    }

    /// Bring the selected card into sight.
    fn space_show(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(s) = self.spots().into_iter().find(|s| s.id == id) else { return };
        let f = self.sp.frame.get().size;
        let (at, z) = self.lens();
        let (w, h) = (f32::from(f.width) / z, f32::from(f.height) / z);
        let tall = self.tall_at(id, s.w, s.s);
        let go = |at: f32, room: f32, a: f32, b: f32| if a < at + 20. { a - 20. } else if b > at + room - 20. { (b - room + 20.).min(a - 20.) } else { at };
        let (x, y) = (go(at.0, w, s.x, s.x + s.w), go(at.1, h, s.y, s.y + tall));
        if self.lay.space_split {
            self.sp.scroll = y.max(0.);
            self.sp.still = true;
            cx.notify();
        } else {
            self.fly([x, y, z], cx);
        }
    }

    // ---- commands --------------------------------------------------------------------------

    /// True if it was dealt with here. Everything else a card can do is the same everywhere.
    pub fn run_space(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.run_draw(cmd, window, cx) {
            return true;
        }
        if self.view == View::Space && self.sp.art.sel.is_some() && matches!(cmd, "delete" | "space-out") {
            return self.art_gone(cx);
        }
        if cmd == "space-in" || cmd == "space-out" {
            let Some(id) = self.aimed() else { return true };
            if self.b.placed(&id, SPACE).is_some() {
                self.pop_off(&id, cx);
            } else if cmd == "space-in" || self.cur.ctype == SUB {
                self.bring(&id, cx);
                if self.view != View::Space {
                    self.say("It is on the Space", cx);
                }
            }
            self.tap(Tap::Land);
            return true;
        }
        if self.view != View::Space {
            return match cmd {
                "space-split" | "space-peek" | "space-clear" => {
                    self.set_view(View::Space, cx);
                    self.run_space(cmd, window, cx)
                }
                _ => false,
            };
        }
        if let Some(s) = cmd.strip_prefix("space-side:") {
            self.show_side(if self.lay.space_side == s { "" } else { s }, cx);
            return true;
        }
        let on = self.cur.ctype == SPACE;
        let item = self.cur.item.clone().filter(|_| on && self.detail.is_none());
        match cmd {
            "space-split" => {
                self.close_draft(true, window, cx);
                self.lay.space_split = !self.lay.space_split;
                self.sp.scroll = 0.;
                self.lay.save();
                if self.lay.space_split {
                    self.space_seat(cx);
                }
                self.tap(Tap::Snap);
            }
            "space-peek" => {
                self.lay.space_peek = !self.lay.space_peek;
                self.lay.save();
            }
            "space-clear" => {
                if let Some(n) = self.act(cx, |s| s.space_clear()) {
                    self.say(match n { 0 => "Nothing finished here".into(), 1 => "Cleared 1. ⌘Z brings it back".into(), n => format!("Cleared {n}. ⌘Z brings them back") }, cx);
                }
            }
            "sidebar" => {
                let s = if self.lay.space_side.is_empty() { SOON } else { self.lay.space_side.as_str() }.to_string();
                return self.run_space(&format!("space-side:{s}"), window, cx);
            }
            "toggle-lists" => return self.run_space("sidebar", window, cx),
            "week-back" | "week-on" | "float" | "stretch" | "shrink" => {}
            "new-inbox" => self.space_draft(self.page_middle(), window, cx),
            "new" if on => self.space_draft(self.page_middle(), window, cx),
            _ if self.lay.space_split && (cmd.starts_with("zoom-") || cmd == "space-home" || cmd == "space-all") => {
                self.sp.scroll = 0.;
                self.sp.still = true;
            }
            "zoom-in" | "zoom-out" => self.zoom_step(if cmd == "zoom-in" { 1.25 } else { 0.8 }, cx),
            "zoom-fit" => self.zoom_to(1., cx),
            "space-home" => self.go_home(cx),
            "space-all" => self.space_fit(cx),
            "space-map" => {
                self.lay.space_map = !self.lay.space_map;
                self.lay.save();
            }
            // In among the subtasks of a card, and out of it at either end.
            "up" | "down" if self.cur.ctype == SUB || on && cmd == "down" && item.as_ref().is_some_and(|i| self.blocks_in(i).first().is_some()) => {
                let (card, now) = if on { (item.clone().unwrap_or_default(), None) } else { (self.cur.cid.clone(), self.cur.item.clone()) };
                let v = self.blocks_in(&card);
                let n = now.and_then(|i| v.iter().position(|x| *x == i));
                match (cmd, n) {
                    ("up", Some(0) | None) => self.select(SPACE, "", Some(card), cx),
                    ("up", Some(n)) => self.select(SUB, &card, Some(v[n - 1].clone()), cx),
                    (_, n) => match v.get(n.map_or(0, |n| n + 1)) {
                        Some(i) => self.select(SUB, &card, Some(i.clone()), cx),
                        None => {
                            // Past the last one: whatever lies below the card.
                            self.cur = Cur { ctype: SPACE.into(), cid: String::new(), item: Some(card.clone()) };
                            let all: Vec<(String, (f32, f32))> = self.spots().into_iter().map(|s| (s.id.clone(), (s.x + s.w / 2., s.y + self.tall_at(&s.id, s.w, s.s) / 2.))).collect();
                            let here = all.iter().find(|a| a.0 == card).map_or((0., 0.), |a| a.1);
                            if let Some(to) = toward(here, &all, 0., 1.) {
                                self.select(SPACE, "", Some(to.clone()), cx);
                                self.space_show(&to, cx);
                            }
                        }
                    },
                }
            }
            "left" | "right" if self.cur.ctype == SUB => {
                let card = self.cur.cid.clone();
                self.select(SPACE, "", Some(card), cx);
                return self.run_space(cmd, window, cx);
            }
            // Up and down change its place in the card.
            "move-up" | "move-down" if self.cur.ctype == SUB => {
                let (card, Some(i)) = (self.cur.cid.clone(), self.cur.item.clone()) else { return true };
                let n = self.b.children.get(&card).and_then(|v| v.iter().position(|x| *x == i)).unwrap_or(0);
                let to = if cmd == "move-up" { n.saturating_sub(1) } else { n + 2 };
                self.act(cx, |s| s.nest(&i, &card, to));
                self.tap(Tap::Land);
            }
            "left" | "right" | "up" | "down" if on => {
                let all: Vec<(String, (f32, f32))> = self.spots().into_iter().map(|s| (s.id.clone(), (s.x + s.w / 2., s.y + self.tall_at(&s.id, s.w, s.s) / 2.))).collect();
                let (dx, dy) = match cmd { "left" => (-1., 0.), "right" => (1., 0.), "up" => (0., -1.), _ => (0., 1.) };
                let here = item.and_then(|i| all.iter().find(|a| a.0 == i).cloned());
                let to = match &here { Some(h) => toward(h.1, &all, dx, dy), None => self.space_ids().first().cloned() };
                if let Some(to) = to {
                    self.select(SPACE, "", Some(to.clone()), cx);
                    self.space_show(&to, cx);
                }
            }
            "move-left" | "move-right" | "move-up" | "move-down" | "bigger" | "smaller" if on => {
                let Some(s) = item.and_then(|i| self.spots().into_iter().find(|s| s.id == i)) else { return true };
                let (far, sec) = (24., if self.lay.space_split { self.section_w() } else { 24. });
                let (x, y, w, z) = match cmd {
                    "move-left" => (s.x - sec, s.y, s.w, s.s),
                    "move-right" => (s.x + sec, s.y, s.w, s.s),
                    "move-up" => (s.x, s.y - far, s.w, s.s),
                    "move-down" => (s.x, s.y + far, s.w, s.s),
                    c => { let f = if c == "bigger" { 1.2 } else { 1. / 1.2 }; (s.x, s.y, s.w * f, (s.s * f).clamp(0.5, 8.)) }
                };
                self.lay_down(&s.id, (x, y), w, z, cx);
            }
            c if on && c.starts_with("size:") => {
                let Some(s) = item.and_then(|i| self.spots().into_iter().find(|s| s.id == i)) else { return true };
                let z = [1., 1.5, 2.2, 3.5, 6.][c[5..].parse::<usize>().unwrap_or(0).min(4)];
                self.lay_down(&s.id, (s.x, s.y), WIDE * z, z, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    // ---- writing on it ---------------------------------------------------------------------

    pub fn space_draft(&mut self, at: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        self.close_draft(true, window, cx);
        let ed = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 14).placeholder("Write…"));
        cx.subscribe_in(&ed, window, |t, ed, e: &InputEvent, window, cx| {
            if matches!(e, InputEvent::Blur) && t.sp.draft.as_ref().is_some_and(|d| d.ed == *ed) {
                t.close_draft(true, window, cx);
            }
        })
        .detach();
        ed.update(cx, |e, cx| e.focus(window, cx));
        self.edit = None;
        self.sp.draft = Some(Draft { at, ed, label: None });
        cx.notify();
    }

    pub fn close_draft(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.sp.draft.take() else { return };
        let text = d.ed.read(cx).value().to_string();
        if d.ed.read(cx).focus_handle(cx).is_focused(window) {
            window.focus(&self.focus, cx);
        }
        if let Some(s) = d.label {
            if keep {
                self.label_done(s, &text, cx);
            }
        } else if keep && !text.trim().is_empty() {
            self.write_down(&text, self.lay.space_note, d.at, cx);
        }
        cx.notify();
    }

    /// Words become a card: the first line is its name, the rest its notes.
    fn write_down(&mut self, text: &str, note: bool, at: (f32, f32), cx: &mut Context<Self>) {
        let (first, rest) = text.trim().split_once('\n').unwrap_or((text.trim(), ""));
        let url = (first.starts_with("https://") || first.starts_with("http://")) && !first.contains(char::is_whitespace);
        let p = if note || url { Parsed { title: first.trim_start_matches('#').trim().into(), ..Default::default() } } else { parse::parse(first, now_local()) };
        // Only a date was typed: that is its name.
        let p = if p.title.is_empty() { Parsed { title: first.into(), ..p } } else { p };
        let kind = if url { "link" } else if note { "note" } else { "task" };
        let put = self.placing(at, if rest.len() > 200 { 320. } else { WIDE }, kind == "task");
        let id = self.act(cx, |s| {
            s.batch("add", |s| {
                let id = s.add(kind, &p, "app")?;
                let mut more = vec![("body", json!(rest.trim()))];
                if url {
                    more.push(("source_url", json!(first)));
                }
                s.edit(&id, "", &more)?;
                put(s, &id)?;
                Ok(id)
            })
        });
        self.land_new(id, cx);
    }

    /// What puts a new card at a point of the page, to run in the same step that makes it, so
    /// one undo takes it all back.
    fn placing(&self, at: (f32, f32), w: f32, task: bool) -> impl Fn(&mut Store, &str) -> anyhow::Result<()> + use<> {
        let split = self.lay.space_split;
        let sec = self.section_w();
        let n = ((at.0 / sec).floor() as i64).clamp(0, 2) as usize;
        let free = if split { vacant(&self.taken(), (self.lay.space[0] + 40., self.lay.space[1] + 40.), w, 90.) } else { at };
        move |s, id| {
            s.space_put(id, false, (free.0 as f64, free.1 as f64, w as f64, 1.))?;
            if split {
                s.space_put(id, true, (((at.0 / sec) as f64).clamp(0., 2.99), at.1.max(4.) as f64, w.min(sec - 16.) as f64, 1.))?;
                if task && n > 0 {
                    s.set_stage(id, ["next", "doing", "done"][n], None)?;
                }
            }
            Ok(())
        }
    }

    fn land_new(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let Some(id) = id else { return };
        self.born.insert(id.clone());
        self.tap(Tap::Land);
        self.select(SPACE, "", Some(id), cx);
    }

    /// Enter saves, Tab turns a task into a note and back. Before vim, which has no say here.
    pub fn draft_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.sp.draft.as_ref().filter(|_| self.view == View::Space) else { return false };
        if !d.ed.read(cx).focus_handle(cx).is_focused(window) {
            return false;
        }
        match k.key.as_str() {
            "enter" if !k.modifiers.shift && !k.modifiers.alt => self.close_draft(true, window, cx),
            "escape" => self.close_draft(true, window, cx),
            "tab" if d.label.is_some() => {}
            "tab" => {
                self.lay.space_note = !self.lay.space_note;
                self.lay.save();
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    /// Where something pasted goes: under the pointer, or the middle.
    fn paste_at(&self) -> (f32, f32) {
        let m = self.sp.mouse.get();
        if self.sp.frame.get().contains(&m) { self.page_pt(m) } else { self.page_middle() }
    }

    pub fn paste_space(&mut self, c: &ClipboardItem, cx: &mut Context<Self>) {
        let at = self.paste_at();
        for e in c.entries() {
            match e {
                ClipboardEntry::Image(i) => {
                    let b = i.bytes().to_vec();
                    return self.picture(&b, "Picture", at, cx);
                }
                ClipboardEntry::ExternalPaths(p) => return self.files_here(p.paths().to_vec(), at, cx),
                _ => {}
            }
        }
        let t = c.text().unwrap_or_default();
        if !t.trim().is_empty() {
            // One line is a thing to do. More is something to keep.
            let note = t.trim().contains('\n') || t.len() > 160;
            self.write_down(&t, note, at, cx);
        }
    }

    fn picture(&mut self, bytes: &[u8], title: &str, at: (f32, f32), cx: &mut Context<Self>) {
        let w = imagesize::blob_size(bytes).map_or(320., |s| s.width as f32 / 2.).clamp(140., 420.);
        let title = title.to_string();
        let put = self.placing(at, w, false);
        let id = self.act(cx, |s| {
            let name = reader::save_blob(bytes)?;
            s.batch("add picture", |s| {
                let id = s.add("image", &Parsed { title, ..Default::default() }, "app")?;
                s.edit(&id, "", &[("image", json!(name))])?;
                put(s, &id)?;
                Ok(id)
            })
        });
        self.land_new(id, cx);
    }

    fn files_here(&mut self, paths: Vec<std::path::PathBuf>, at: (f32, f32), cx: &mut Context<Self>) {
        let mut n = 0.;
        for p in paths {
            let bytes = std::fs::read(&p).unwrap_or_default();
            let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let at = (at.0 + n * 36., at.1 + n * 36.);
            if imagesize::blob_size(&bytes).is_ok() {
                self.picture(&bytes, &name, at, cx);
            } else if let Ok(t) = String::from_utf8(bytes)
                && !t.is_empty()
                && t.len() < 400_000
            {
                self.write_down(&format!("{name}\n{t}"), true, at, cx);
            } else {
                self.say(format!("{name} is not a picture or text"), cx);
                continue;
            }
            n += 1.;
        }
    }

    // ---- dragging --------------------------------------------------------------------------

    /// How a card being dragged would lie here: its width and size.
    fn carried(&self, c: &Card) -> (f32, f32) {
        self.spots().into_iter().find(|s| s.id == c.item).map_or((WIDE, 1.), |s| (s.w, s.s))
    }

    /// The subtasks a card shows, top to bottom.
    fn blocks_in(&self, card: &str) -> Vec<String> {
        self.b.children.get(card).into_iter().flatten().filter(|c| self.b.item(c).is_some()).cloned().collect()
    }

    /// Where a card held at `hand` would click into another: near the line under its name, or
    /// under one of its subtasks. Once it has hold it lets go less easily.
    fn snap_at(&self, c: &Card, hand: (f32, f32)) -> Option<(String, usize)> {
        if !self.b.item(&c.item).is_some_and(|i| i.is_task() && i.open()) {
            return None;
        }
        let (at, z) = self.lens();
        let o = self.sp.frame.get().origin;
        let on = |x: f32, y: f32| (f32::from(o.x) + (x - at.0) * z, f32::from(o.y) + (y - at.1) * z);
        let (hx, hy) = on(hand.0, hand.1);
        let m = self.motion.borrow();
        let mut best: Option<(f32, String, usize)> = None;
        for s in self.spots().into_iter().filter(|s| s.id != c.item) {
            if !self.b.item(&s.id).is_some_and(|i| i.is_task() && i.open()) {
                continue;
            }
            let (Some(b), Some(head)) = (m.seen.get(format!("sp|{}", s.id).as_str()), m.seen.get(format!("head|{}", s.id).as_str())) else { continue };
            // Drawn there just now, not before the page moved.
            let (x, y) = on(s.x, s.y);
            if (f32::from(b.origin.x) - x).abs() > 3. || (f32::from(b.origin.y) - y).abs() > 3. || hx < x - 40. || hx > x + s.w * z * 0.7 {
                continue;
            }
            let kids = self.blocks_in(&s.id).into_iter().filter(|k| *k != c.item);
            let lines = std::iter::once(Some(head.bottom())).chain(kids.map(|k| m.seen.get(format!("kid|{k}").as_str()).map(|b| b.bottom())));
            for (n, l) in lines.enumerate().filter_map(|(n, l)| Some((n, f32::from(l?)))) {
                let held = self.sp.snap.as_ref().is_some_and(|h| h.0 == s.id && h.1 == n);
                let d = (hy - l).abs();
                if d < if held { 26. } else { 15. } && best.as_ref().is_none_or(|b| d < b.0) {
                    best = Some((d, s.id.clone(), n));
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }

    fn hover_space(&mut self, c: &Card, at: Point<Pixels>, free: bool, cx: &mut Context<Self>) {
        let over = self.sp.frame.get().contains(&at) && !([SPACE, SUB].contains(&c.ctype.as_str()) && self.back_box().contains(&at));
        self.over.set(over);
        if self.drag.is_none() {
            self.drag = Some(Drag { card: c.clone(), land: None });
        }
        let (w, _) = self.carried(c);
        let (_, z) = self.lens();
        let (p, mut g) = (self.page_pt(at), self.grab.get());
        if c.ctype != SPACE {
            // Held by a smaller card than the one it becomes.
            g = point(g.x.min(px(w * z - 20.)), g.y.min(px(24.)));
        }
        let new = over.then(|| (p.0 - f32::from(g.x) / z, p.1 - f32::from(g.y) / z));
        if new != self.sp.hand {
            self.sp.hand = new;
            let snap = new.filter(|_| !free).and_then(|h| self.snap_at(c, h));
            if snap.is_some() && snap != self.sp.snap {
                self.tap(Tap::Snap);
            }
            self.sp.snap = snap;
            cx.notify();
        }
    }

    fn drop_space(&mut self, c: &Card, window: &mut Window, cx: &mut Context<Self>) {
        self.hover_space(c, window.mouse_position(), window.modifiers().platform, cx);
        let snap = self.sp.snap.take();
        if [SPACE, SUB].contains(&c.ctype.as_str()) && self.back_box().contains(&window.mouse_position()) {
            self.drag = None;
            return self.pop_off(&c.item, cx);
        }
        let Some(at) = self.sp.hand.take() else { return };
        let (w, s) = self.carried(c);
        let (_, z) = self.lens();
        let o = self.sp.frame.get().origin;
        self.drag = None;
        self.over.set(false);
        if let Some((card, n)) = snap {
            // It springs from the hand into its place among the others.
            if let Some(s) = self.spots().into_iter().find(|s| s.id == card) {
                self.motion.borrow_mut().put(&format!("kid|{}", c.item), o + point(px((at.0 - s.x) * z), px((at.1 - s.y) * z)));
            }
            let was = self.b.children.get(&card).and_then(|v| v.iter().position(|x| *x == c.item));
            // Snapped onto a card in To do, it is not what is being done any more.
            let rest = self.lay.space_split && [&c.item, &card].map(|i| self.b.item(i).map(|i| self.section(i))) == [Some(1), Some(0)];
            self.act(cx, |s| {
                s.batch("snap together", |s| {
                    if rest {
                        s.set_stage(&c.item, "next", None)?;
                    }
                    s.nest(&c.item, &card, n + was.is_some_and(|w| w < n) as usize)
                })
            });
            self.tap(Tap::Land);
            return self.select(SUB, &card, Some(c.item.clone()), cx);
        }
        // It is where it belongs already, so it only settles.
        self.motion.borrow_mut().put(&format!("sp|{}", c.item), o + point(px(at.0 * z), px(at.1 * z - 7.)));
        self.lay_down(&c.item, at, w, s, cx);
        self.tap(Tap::Land);
        self.select(SPACE, "", Some(c.item.clone()), cx);
    }

    /// The corner scales the whole card, words and all; the right edge only makes it wider.
    pub fn pull_space(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        let (_, z) = self.lens();
        let Some(Pull::Space { from, was, now, edge, .. }) = &mut self.pull else { return false };
        let dx = f32::from(e.position.x - from.x) / z;
        *now = if *edge {
            ((was.0 + dx).clamp(90. * was.1, 2400.), was.1)
        } else {
            let f = ((was.0 + dx) / was.0).clamp(0.5 / was.1, 8. / was.1);
            (was.0 * f, was.1 * f)
        };
        cx.notify();
        true
    }

    pub fn pull_space_end(&mut self, id: &str, now: (f32, f32), cx: &mut Context<Self>) {
        let split = self.lay.space_split;
        if let Some(p) = self.b.placed(id, if split { SPLIT } else { SPACE }).cloned() {
            self.act(cx, |s| s.space_put(id, split, (p.x, p.y, now.0 as f64, now.1 as f64)));
        }
        self.tap(Tap::Land);
    }

    // ---- drawing ---------------------------------------------------------------------------

    pub fn render_space(&mut self, k: Ink, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.flying(window, cx);
        if !cx.has_active_drag() {
            self.sp.hand = None;
            self.sp.snap = None;
            self.sp.within = false;
        }
        let split = self.lay.space_split;
        let f = self.sp.frame.get();
        let (fw, fh) = (f32::from(f.size.width), f32::from(f.size.height));
        // Holding a card at an edge moves the page along.
        if self.sp.hand.is_some() {
            let m = window.mouse_position();
            let push = |a: Pixels, b: Pixels| { let (a, b) = (f32::from(a), f32::from(b)); if a < 24. { a - 24. } else if b < 24. { 24. - b } else { 0. } };
            let (x, y) = (push(m.x - f.left(), f.right() - m.x), push(m.y - f.top(), f.bottom() - m.y));
            self.sp.within |= x == 0. && y == 0.;
            if self.sp.within && (x != 0. || y != 0.) {
                if split {
                    self.sp.scroll = (self.sp.scroll + y * 0.4).max(0.);
                } else {
                    let z = self.lay.space[2];
                    self.sp.fly = None;
                    self.lay.space[0] += x * 0.4 / z;
                    self.lay.space[1] += y * 0.4 / z;
                }
                self.sp.still = true;
                window.request_animation_frame();
                if let Some(c) = self.drag.as_ref().map(|d| d.card.clone()) {
                    self.hover_space(&c, m, window.modifiers().platform, cx);
                }
            }
        }
        if split && fw > 0. && self.b.places.iter().any(|p| p.ctype == SPACE && self.b.placed(&p.item_id, SPLIT).is_none()) {
            cx.spawn(async move |t, cx| t.update(cx, |t, cx| t.space_seat(cx)).ok()).detach();
        }
        let (at, z) = self.lens();
        let now = now_local();
        let held = self.drag.as_ref().map(|d| d.card.clone());
        let mut spots = self.spots();
        // The last one put down lies on top, but pictures stay under words; the selected one above all.
        let cur = self.cur.item.clone().filter(|_| self.cur.ctype == SPACE);
        let pic = |s: &Spot| self.b.item(&s.id).is_some_and(|i| i.kind == "image");
        spots.sort_by(|a, b| (Some(&a.id) == cur.as_ref()).cmp(&(Some(&b.id) == cur.as_ref())).then(pic(b).cmp(&pic(a))));
        let count = |n: usize| spots.iter().filter(|s| self.b.item(&s.id).is_some_and(|i| self.section(i) == n)).count();
        let counts = [count(0), count(1), count(2)];
        let finished = spots.iter().filter(|s| self.b.item(&s.id).is_some_and(|i| !i.open())).count();
        let empty = spots.is_empty() && (split || self.sp.art.all.is_empty() && self.sp.art.live.is_none()) && self.sp.draft.is_none() && self.sp.hand.is_none();
        let (vw, vh) = (fw / z, fh / z);
        let (under, over) = if split { (vec![], vec![]) } else { self.render_art(at, z, (vw, vh), k, window, cx) };
        let hud = (!split).then(|| {
            // Boxes first, so the cards in them show.
            let art = &self.sp.art;
            use tdx_core::draw::Kind as K;
            let drawn = art.all.iter().filter(|s| !matches!(s.k, K::Line | K::Arrow)).map(|s| (s.bounds(), if matches!(s.k, K::Box | K::Oval) { k.rule } else { k.faint.opacity(0.3) }));
            let cards = spots.iter().map(|s| {
                let i = self.b.item(&s.id);
                let c = i.filter(|i| i.open()).and_then(|i| paint(heat(i, now).0)).map_or(k.faint, |c| k.solid(c.0).0);
                ((s.x, s.y, s.x + s.w, s.y + self.tall_at(&s.id, s.w, s.s)), c)
            });
            self.render_hud(drawn.chain(cards).collect(), k, cx)
        });
        let tools = (!split).then(|| self.render_tools(k, cx));
        let cards: Vec<AnyElement> = spots
            .iter()
            .filter(|s| s.x < at.0 + vw && s.x + s.w > at.0 && s.y < at.1 + vh && s.y + self.tall_at(&s.id, s.w, s.s) * 1.6 + 200. > at.1)
            .filter_map(|s| {
                let gone = held.as_ref().is_some_and(|h| h.item == s.id);
                if gone { None } else { Some(self.space_card(s, at, z, false, now, k, cx)) }
            })
            .collect();
        let hand = self.sp.hand.zip(held.clone()).map(|((x, y), c)| {
            let (w, s) = self.carried(&c);
            self.space_card(&Spot { id: c.item, x, y, w, s }, at, z, true, now, k, cx)
        });
        let lit = self.sp.hand.zip(held.as_ref()).filter(|_| split).map(|(h, c)| (((h.0 + self.carried(c).0 / 2.) / self.section_w()).floor()).clamp(0., 2.) as usize);

        let (frame, me) = (self.sp.frame.clone(), cx.entity());
        let dots = canvas(
            move |b, _, cx| {
                if frame.replace(b) != b {
                    me.update(cx, |t, cx| {
                        t.sp.still = true;
                        cx.notify()
                    });
                }
            },
            move |b, _, window, _| {
                if split {
                    return;
                }
                let step = 40. * if z < 0.3 { 4. } else if z < 0.6 { 2. } else { 1. };
                let mut gx = (at.0 / step).floor() * step;
                while gx < at.0 + vw {
                    let mut gy = (at.1 / step).floor() * step;
                    while gy < at.1 + vh {
                        window.paint_quad(fill(Bounds::new(b.origin + point(px((gx - at.0) * z), px((gy - at.1) * z)), size(px(2.), px(2.))), k.rule));
                        gy += step;
                    }
                    gx += step;
                }
            },
        )
        .absolute()
        .size_full();
        let sec = self.section_w();
        let thirds = (0..3).filter(|_| split).map(|n| div().absolute().top_0().bottom_0().left(px(n as f32 * sec)).w(px(sec)).when(n > 0, |d| d.border_l_2().border_color(k.edge)).when(lit == Some(n), |d| d.bg(k.solid(SECTIONS[n].1).0.opacity(0.14))));

        let paper = div()
            .id("space")
            .flex_1()
            .min_h_0()
            .w_full()
            .relative()
            .overflow_hidden()
            .bg(k.paper)
            .on_mouse_down(MouseButton::Left, cx.listener(|t, e: &MouseDownEvent, window, cx| {
                window.prevent_default();
                window.focus(&t.focus, cx);
                t.close_draft(true, window, cx);
                t.edit = None;
                t.sp.fly = None;
                let drawn = t.sp.art.sel.clone();
                t.select(SPACE, "", None, cx);
                t.sp.art.sel = drawn;
                if t.art_down(e, window, cx) {
                    return;
                }
                if e.click_count == 2 {
                    let p = t.page_pt(e.position);
                    t.space_draft((p.0 - 12., p.1 - 16.), window, cx);
                } else {
                    t.sp.pan = Some((e.position, t.lens().0));
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|t, e: &MouseDownEvent, window, cx| {
                t.sp.mouse.set(e.position);
                t.select(SPACE, "", None, cx);
                NativeMenu::new().menu("Write here", run("space-write")).menu("Paste", run("paste")).separator().menu(if t.lay.space_split { "One free page" } else { "Split in three" }, run("space-split")).menu("See everything", run("space-all")).menu("To the middle", run("space-home")).menu("Clear finished", run("space-clear")).show(e.position, window, cx)
            }))
            .on_mouse_move(cx.listener(|t, e: &MouseMoveEvent, _, cx| {
                t.sp.mouse.set(e.position);
                if t.art_move(e, cx) {
                    return;
                }
                let Some((from, was)) = t.sp.pan else { return };
                if e.pressed_button != Some(MouseButton::Left) || cx.has_active_drag() {
                    t.sp.pan = None;
                    return;
                }
                let d = e.position - from;
                let z = t.lens().1;
                if t.lay.space_split {
                    t.sp.scroll = (was.1 - f32::from(d.y)).max(0.);
                } else {
                    t.lay.space = [was.0 - f32::from(d.x) / z, was.1 - f32::from(d.y) / z, z];
                }
                t.sp.still = true;
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|t, _, _, cx| { t.sp.pan = None; t.art_up(cx) }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|t, _, _, cx| { t.sp.pan = None; t.art_up(cx) }))
            .on_scroll(cx.listener(|t, e: &ScrollEvent, _, cx| {
                let d = e.delta.pixel_delta(px(18.));
                t.sp.fly = None;
                if e.modifiers.platform {
                    return t.space_zoom((f32::from(d.y) * 0.006).exp(), Some(e.position), cx);
                }
                if t.lay.space_split {
                    t.sp.scroll = (t.sp.scroll - f32::from(d.y)).max(0.);
                } else {
                    let z = t.lay.space[2];
                    t.lay.space[0] -= f32::from(d.x) / z;
                    t.lay.space[1] -= f32::from(d.y) / z;
                }
                t.sp.still = true;
                cx.notify();
            }))
            .on_pinch(cx.listener(|t, e: &PinchEvent, _, cx| t.space_zoom(1. + e.delta, Some(e.position), cx)))
            .on_drag_move(cx.listener(|t, e: &DragMoveEvent<Card>, _, cx| {
                let c = e.drag(cx).clone();
                t.hover_space(&c, e.event.position, e.event.modifiers.platform, cx)
            }))
            .on_drop(cx.listener(|t, c: &Card, window, cx| t.drop_space(c, window, cx)))
            .on_drop(cx.listener(|t, f: &ExternalPaths, window, cx| {
                let p = t.page_pt(window.mouse_position());
                t.files_here(f.paths().to_vec(), p, cx)
            }))
            .child(dots)
            .children(thirds)
            .children(under)
            .children(cards)
            .children(over)
            .children(self.render_draft(at, z, k, cx))
            .when(empty, |d| {
                d.child(div().absolute().size_full().flex().flex_col().items_center().justify_center().gap_2().text_color(k.soft).child(pix("space", 48.)).child(chicago("Nothing here yet").text_size(px(15.)).text_color(k.ink)).child("Double-click to write a task or a note.").child("Drag tasks in from the sides. Paste pictures. Draw with the tools below."))
            })
            .children(self.render_peeks(fw, fh, k, cx))
            // With a tool out the page is paper: cards and what peeks in do not get in the way.
            .when(!split && self.sp.art.tool != crate::draw::Tool::Pick, |d| d.child(div().id("sheet").absolute().size_full().block_mouse_except_scroll().cursor_crosshair()
                .on_mouse_down(MouseButton::Left, cx.listener(|t, e: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    window.focus(&t.focus, cx);
                    t.sp.fly = None;
                    t.close_draft(true, window, cx);
                    t.art_down(e, window, cx);
                }))
                .on_mouse_move(cx.listener(|t, e: &MouseMoveEvent, _, cx| { t.art_move(e, cx); }))
                .on_mouse_up(MouseButton::Left, cx.listener(|t, _, _, cx| t.art_up(cx)))
                .on_mouse_up_out(MouseButton::Left, cx.listener(|t, _, _, cx| t.art_up(cx)))))
            .children(hud)
            .children(tools)
            .when(held.as_ref().is_some_and(|c| [SPACE, SUB].contains(&c.ctype.as_str())), |d| {
                let b = self.back_box();
                let on = b.contains(&window.mouse_position());
                // What peeks in under it takes the pointer, so it catches the drop itself.
                d.child(div().occlude().on_drop(cx.listener(|t, c: &Card, window, cx| t.drop_space(c, window, cx))).absolute().right_0().top(px(14.)).w(b.size.width).h(b.size.height).border_2().border_dashed().border_color(k.go).bg(if on { k.go } else { k.panel.opacity(0.92) }).text_color(if on { k.on_go } else { k.ink }).flex().flex_col().gap_2().items_center().justify_center().child(pix("inbox", 32.)).child(chicago("Put it back")))
            })
            .children(hand);

        let heads = split.then(|| {
            div().h(px(32.)).flex_none().w_full().flex().children(SECTIONS.iter().enumerate().map(|(n, (name, c))| {
                let (bg, ink) = k.solid(c);
                div().flex_1().h_full().px_3().flex().items_center().gap_2().bg(bg).text_color(ink).when(n > 0, |d| d.border_l_2().border_color(k.edge)).child(chicago(*name).text_size(px(13.))).child(chicago(counts[n].to_string()).text_size(px(12.)).opacity(0.85))
            }))
        });
        div().size_full().flex().flex_col().child(self.space_bar(finished, k, cx)).child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .when(!self.lay.space_side.is_empty(), |d| d.child(self.render_side(k, cx)))
                .child(div().flex_1().min_w_0().h_full().flex().flex_col().children(heads).child(paper)),
        )
        .into_any_element()
    }

    fn space_bar(&self, finished: usize, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let b = |id: &'static str, icon: Option<&'static str>, name: String, on: bool, tip: &'static str, cx: &mut Context<Self>| {
            let key = self.key(id);
            let tip = if key.is_empty() { tip.to_string() } else { format!("{tip}  {key}") };
            div()
                .id(id)
                .h(px(24.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(6.))
                .border_1()
                .border_color(if on { k.go } else { k.faint })
                .when(on, |d| d.bg(k.go).text_color(k.on_go))
                .when(!on, |d| d.bg(k.sheet).hover(|d| d.bg(k.hover)))
                .cursor_pointer()
                .children(icon.map(|i| pix(i, 16.)))
                .child(chicago(name))
                .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
                .on_click(cx.listener(move |t, _, w, cx| t.run(id, w, cx)))
        };
        let split = self.lay.space_split;
        div()
            .h(px(36.))
            .flex_none()
            .w_full()
            .px(px(6.))
            .flex()
            .items_center()
            .gap(px(6.))
            .bg(k.head)
            .border_b_1()
            .border_color(k.edge)
            .child(b("sidebar", Some("sidebar"), "Categories".into(), !self.lay.space_side.is_empty(), "Show or hide the list at the side", cx))
            .child(b("new-inbox", Some("plus"), "New".into(), false, "Write a task or a note. Or double-click anywhere", cx))
            .child(b("space-split", Some("kanban"), "To do, Doing, Done".into(), split, "Split the page in three. Cards keep both places", cx))
            .child(b("space-peek", Some("clock"), "Due soon".into(), self.lay.space_peek, "Let what is due peek in from the right", cx))
            .child(div().flex_1())
            .when(finished > 0, |d| d.child(b("space-clear", Some("sweep"), format!("Clear {finished} finished"), false, "Take finished cards off the page", cx)))
    }

    /// What is due, or one category, to drag from. The inbox is a panel, as everywhere.
    fn render_side(&self, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let z = self.zoom_of("space-side");
        let _s = scaled(z);
        let now = self.lay.space_side.clone();
        let mut all: Vec<(&'static str, &'static str, Option<&'static str>, &'static str, usize)> = vec![(SOON, "Due soon", None, "clock", self.space_side(SOON).len())];
        for c in &CATS {
            all.push((c.0, c.1, Some(c.2), c.3, self.space_side(c.0).len()));
        }
        all.push(("none", "Unsorted", None, "box", self.space_side("none").len()));
        let chips: Vec<_> = all
            .into_iter()
            .filter(|c| c.4 > 0 || c.0 == SOON || c.0 == now)
            .map(|(id, name, colour, icon, n)| {
                let on = now == id;
                div()
                    .id(SharedString::from(format!("side-{id}")))
                    .h(px(24.))
                    .pl(px(3.))
                    .pr(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .border_1()
                    .border_color(if on { k.go } else { k.rule })
                    .bg(if on { k.go } else { k.sheet })
                    .text_color(if on { k.on_go } else { k.ink })
                    .when(!on, |d| d.hover(|d| d.bg(k.hover)))
                    .cursor_pointer()
                    .child(tile(icon, colour, 16., k))
                    .child(div().text_size(px(12.5)).child(name))
                    .child(div().text_size(px(11.5)).when(!on, |d| d.text_color(k.soft)).child(n.to_string()))
                    .on_click(cx.listener(move |t, _, _, cx| {
                        t.lay.space_side = id.into();
                        t.lay.save();
                        t.select(CAT, id, None, cx)
                    }))
                    .drag_over::<Card>(move |d, _, _, _| d.bg(k.go).text_color(k.on_go))
                    .on_drop(cx.listener(move |t, c: &Card, window, cx| t.dropped(c, CAT, id, None, window, cx)))
            })
            .collect();
        let bare = self.list(CAT, &now).is_empty() && self.edit.is_none();
        zoomed("space-side", z, div()
            .w(real(SIDE))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(k.panel)
            .border_r_1()
            .border_color(k.edge)
            .child(div().flex_none().p(px(6.)).flex().flex_wrap().gap(px(4.)).border_b_1().border_color(k.rule).children(chips))
            .when(bare, |d| d.child(div().px_3().pt_3().text_color(k.soft).child("Nothing here. Drag cards back to put them here.")))
            .child(self.column(CAT, &now, 0., k, cx)))
    }

    /// What is due but not on the page leans in from the right edge.
    fn render_peeks(&self, fw: f32, fh: f32, k: Ink, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !self.lay.space_peek || fw < 420. {
            return vec![];
        }
        let now = now_local();
        let held = self.drag.as_ref().map(|d| d.card.item.as_str());
        let mut ids: Vec<String> = self.space_side(SOON).into_iter().filter(|i| held != Some(i)).collect();
        // What is about to matter comes first, then what was just missed. Very old ones wait.
        ids.sort_by_key(|i| {
            let i = &self.b.items[i];
            let since = i.overdue_since.clone().or(i.due_date.clone()).map_or(0, |d| late_days(&d, &self.today));
            match heat(i, now).0 { Heat::Soon => (0, 0), Heat::Today => (1, 0), Heat::Late if since < 7 => (2, since), Heat::Tomorrow => (3, 0), _ => (4, since) }
        });
        let (high, wide, seen) = (46., 250., 138.);
        let room = (((fh - 60.) / (high + 6.)).floor() as usize).clamp(1, 7);
        let n = if ids.len() > room { room - 1 } else { ids.len() };
        let mut v: Vec<AnyElement> = ids
            .iter()
            .take(n)
            .enumerate()
            .filter_map(|(r, id)| {
                let i = self.b.item(id)?;
                let (h, said) = heat(i, now);
                let (bg, ink) = paint(h).map_or((k.sheet, k.ink), |(c, strong)| if strong { k.solid(c) } else { (k.tint(c).unwrap_or(k.sheet), k.ink) });
                let out = self.sp.peek.as_deref() == Some(id);
                let (a, b) = (id.clone(), id.clone());
                let d = div()
                    .id(SharedString::from(format!("peek-{id}")))
                    .absolute()
                    .left(px(fw - if out { wide } else { seen }))
                    .top(px(14. + r as f32 * (high + 6.)))
                    .w(px(wide))
                    .h(px(high))
                    .when(!cx.has_active_drag(), |d| d.occlude())
                    .px(px(8.))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .bg(bg)
                    .text_color(ink)
                    .border_2()
                    .border_color(k.ink)
                    .cursor_grab()
                    .child(div().w(px(if out { wide - 20. } else { seen - 14. })).truncate().font_weight(FontWeight::MEDIUM).child(i.title.clone()))
                    .child(div().text_size(px(11.5)).line_height(px(15.)).child(said))
                    .on_hover(cx.listener(move |t, on: &bool, _, cx| {
                        if *on { t.sp.peek = Some(a.clone()) } else if t.sp.peek.as_ref() == Some(&a) { t.sp.peek = None }
                        cx.notify()
                    }))
                    .on_click(cx.listener(move |t, _, w, cx| t.open(&b, w, cx)));
                let card = Card { item: id.clone(), ctype: CAT.into(), cid: SOON.into(), title: i.title.clone(), w: 0.9, h: high };
                Some(slide(format!("peek|{id}"), &self.motion, Point::default(), false, self.draggable(d, i, card)).into_any_element())
            })
            .collect();
        if ids.len() > n {
            v.push(div().id("peek-more").absolute().right_0().top(px(14. + n as f32 * (high + 6.))).w(px(seen)).h(px(28.)).occlude().px(px(8.)).flex().items_center().bg(k.bar).text_color(white()).cursor_pointer().child(chicago(format!("{} more due", ids.len() - n))).on_click(cx.listener(|t, _, _, cx| {
                t.show_side(SOON, cx)
            })).into_any_element());
        }
        v
    }

    fn render_draft(&self, at: (f32, f32), z: f32, k: Ink, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.sp.draft.as_ref()?;
        let note = self.lay.space_note;
        let pick = |id: &'static str, name: &'static str, on: bool, to: bool, cx: &mut Context<Self>| {
            div().id(id).px_2().py(px(2.)).cursor_pointer().when(on, |d| d.bg(k.go).text_color(k.on_go)).when(!on, |d| d.hover(|d| d.bg(k.hover))).child(chicago(name)).on_mouse_down(MouseButton::Left, cx.listener(move |t, _, window, cx| {
                // The writing keeps the keys.
                window.prevent_default();
                cx.stop_propagation();
                t.lay.space_note = to;
                t.lay.save();
                cx.notify()
            }))
        };
        Some(
            div()
                .id("draft")
                .absolute()
                .left(px((d.at.0 - at.0) * z))
                .top(px((d.at.1 - at.1) * z))
                .w(px(290.))
                .occlude()
                .bg(k.sheet)
                .border_2()
                .border_color(k.go)
                .shadow_lg()
                .child(div().px_1().py_1().text_size(px(14.)).child(Textarea::new(&d.ed).appearance(false).bordered(false)))
                .when(d.label.is_none(), |e| e.child(div().h(px(26.)).px_1().flex().items_center().gap_1().border_t_1().border_color(k.rule).child(pick("d-task", "Task", !note, false, cx)).child(pick("d-note", "Note", note, true, cx)).child(div().flex_1()).child(div().text_size(px(11.)).text_color(k.soft).child("⇥ switch   ↵ save"))))
                .into_any_element(),
        )
    }

    fn space_card(&self, s: &Spot, at: (f32, f32), z: f32, lifted: bool, now: chrono::NaiveDateTime, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let Some(i) = self.b.item(&s.id).cloned() else { return div().into_any_element() };
        let (mut w, mut big) = (s.w, s.s);
        let mut held = false;
        if let Some(Pull::Space { item, now, .. }) = &self.pull && *item == i.id {
            ((w, big), held) = (*now, true);
        }
        let u = z * big;
        let here = self.cur.ctype == SPACE && self.cur.item.as_deref() == Some(&i.id);
        let shut = !i.open();
        let (h, said) = heat(&i, now);
        let (bg, ink) = match paint(h).filter(|_| !shut) {
            Some((c, true)) => k.solid(c),
            Some((c, false)) => (k.tint(c).unwrap_or(k.sheet), k.ink),
            None if shut => (k.hover, k.faint),
            None => (self.b.color(&i).and_then(|c| k.tint(&c)).unwrap_or_else(|| if i.is_task() { k.sheet } else { k.tint(self.b.cat(&i).map_or("purple", |c| c.2)).unwrap_or(k.sheet) }), k.ink),
        };
        let pic = i.image.as_ref().map(|n| (blob_dir().join(n), self.shape(n)));
        let alone = i.kind == "image";
        let renaming = here && self.edit == Some(Edit::Rename(i.id.clone()));
        let (icon, colour) = self.face(&i);
        let held_id = self.drag.as_ref().map(|d| d.card.item.clone());
        let kids: Vec<Item> = self.blocks_in(&i.id).iter().filter(|c| held_id.as_ref() != Some(c) && !shut).filter_map(|c| self.b.item(c)).cloned().collect();
        // What the colour says, in words, then what else there is to know.
        let mut small: Vec<String> = vec![];
        if !said.is_empty() {
            small.push(said);
        }
        if let Some(e) = i.estimate.filter(|_| !shut) {
            small.push(clock(e * 60_000));
        }
        if i.is_task() && !i.body.is_empty() && !shut {
            small.push("has notes".into());
        }
        let words = (!alone || renaming).then(|| {
            div()
                .px(px(9. * u))
                .py(px(8. * u))
                .flex()
                .gap(px(8. * u))
                .when(i.is_task(), |d| d.child(self.check_at(&i, 17. * u, ink, k, cx)))
                .when(!i.is_task(), |d| d.child(tile(&icon, colour, 18. * u, k)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(if renaming {
                            div().bg(k.sheet).text_color(k.ink).text_size(px(14.)).child(Input::new(&self.input).appearance(false).bordered(false).h(px(22.))).into_any_element()
                        } else {
                            div().font_weight(FontWeight::SEMIBOLD).when(shut, |d| d.line_through().font_weight(FontWeight::NORMAL)).child(if i.title.is_empty() { "Untitled".to_string() } else { i.title.clone() }).into_any_element()
                        })
                        .when(!small.is_empty(), |d| d.child(div().text_size(px(12. * u)).line_height(px(17. * u)).child(small.join("  ·  "))))
                        .when(!i.is_task() && !i.body.is_empty(), |d| d.child(div().pt(px(3. * u)).child(mini(&i.body.lines().take(14).collect::<Vec<_>>().join("\n"), u * 0.9, k)))),
                )
                .when(!shut && !i.badge().is_empty(), |d| d.child(div().flex_none().font_weight(FontWeight::BOLD).child(i.badge())))
        });
        // Blocks in a block, like Scratch: the card is a clamp around its subtasks.
        let back = point(px((at.0 - s.x) * z), px((at.1 - s.y) * z));
        let slot = self.sp.snap.as_ref().filter(|n| n.0 == i.id && !lifted).map(|n| n.1);
        let adding = !lifted && self.edit == Some(Edit::Sub(i.id.clone()));
        let mut blocks: Vec<AnyElement> = vec![];
        let mut above = bg;
        for n in 0..=kids.len() {
            if slot == Some(n) {
                blocks.push(div().h(px(32. * u)).border_2().border_dashed().border_color(ink).bg(k.go.opacity(0.35)).into_any_element());
            }
            if let Some(c) = kids.get(n) {
                let (d, own) = self.kid_block(c, &i.id, above, u, k, cx);
                above = own;
                blocks.push(slide(format!("kid|{}", c.id), &self.motion, back, self.born.contains(&c.id), d).into_any_element());
            }
        }
        if adding {
            blocks.push(div().bg(k.sheet).text_color(k.ink).text_size(px(13.)).child(Input::new(&self.input).appearance(false).bordered(false).h(px(24.))).into_any_element());
        }
        let clamp = (!blocks.is_empty()).then(|| div().pl(px(12. * u)).pb(px(8. * u)).flex().flex_col().gap(px(2.)).children(blocks));
        let words = words.map(|w| slide(format!("head|{}", i.id), &self.motion, back, false, w));
        let (id1, id2) = (i.id.clone(), i.id.clone());
        let pull = |edge: bool, d: Stateful<Div>, cx: &mut Context<Self>| {
            let id = i.id.clone();
            d.absolute().on_mouse_down(MouseButton::Left, cx.listener(move |t, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                t.select(SPACE, "", Some(id.clone()), cx);
                t.pull = Some(Pull::Space { item: id.clone(), edge, from: e.position, was: (w, big), now: (w, big) });
                cx.notify()
            }))
        };
        let id3 = i.id.clone();
        // Shown under the pointer: takes it off without dragging it anywhere.
        let pop = div().id("pop").absolute().top(px(-2.)).right(px(6.)).size(px(20.)).flex().items_center().justify_center().border_2().border_color(k.ink).bg(k.sheet).text_color(k.ink).cursor_pointer().invisible().group_hover("card", |d| d.visible()).hover(|d| d.bg(k.go).text_color(k.on_go)).child(div().text_size(px(13.)).line_height(px(14.)).child("→")).tooltip(self.tip("space-out")).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(cx.listener(move |t, _, _, cx| {
            cx.stop_propagation();
            t.pop_off(&id3, cx)
        }));
        let grips = [
            pull(true, div().id("w").right_0().top_0().bottom(px(18.)).w(px(6.)).cursor_ew_resize().hover(|d| d.bg(k.ink.opacity(0.5))), cx),
            pull(false, div().id("z").right_0().bottom_0().size(px(18.)).cursor_nwse_resize().child(div().absolute().right(px(3.)).bottom(px(3.)).size(px(9.)).border_r_2().border_b_2().border_color(ink).when(!here, |d| d.invisible().group_hover("card", |d| d.visible()))), cx),
        ];
        let d = div()
            .id(SharedString::from(format!("sp-{}", i.id)))
            .group("card")
            // The one in the hand lets the page under it take the drop.
            // With something in the hand the paper has to feel the drop, even on top of a card.
            .when(!lifted && !cx.has_active_drag(), |d| d.occlude())
            .absolute()
            .left(px((s.x - at.0) * z))
            .top(px((s.y - at.1) * z))
            .w(px(w * z))
            .bg(bg)
            .text_color(ink)
            .text_size(px(14. * u))
            .line_height(px(19. * u))
            .border_color(if here || lifted { k.ink } else if alone { hsla(0., 0., 0., 0.) } else { k.faint })
            .map(|d| if here || lifted { d.border_2() } else { d.border_1() })
            .when(lifted, |d| d.shadow_lg())
            .when(shut, |d| d.opacity(0.7))
            .children(pic.map(|(p, r)| img(p).w(px(w * z - 2.)).h(px(w * z * r)).object_fit(ObjectFit::Cover)))
            .children(words)
            .children(clamp)
            .on_click(cx.listener(move |t, e: &ClickEvent, window, cx| {
                window.focus(&t.focus, cx);
                t.close_draft(true, window, cx);
                t.select(SPACE, "", Some(id1.clone()), cx);
                if e.click_count() > 1 {
                    let url = t.b.item(&id1).filter(|i| i.kind == "link").and_then(|i| i.source_url.clone());
                    match url { Some(u) => crate::docview::open_web(&u, cx), None => t.open(&id1, window, cx) }
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                t.select(SPACE, "", Some(id2.clone()), cx);
                t.item_menu(e.position, window, cx)
            }));
        if lifted {
            return d.into_any_element();
        }
        let card = Card { item: i.id.clone(), ctype: SPACE.into(), cid: String::new(), title: i.title.clone(), w: 0.94, h: 60. };
        let d = self.draggable(d, &i, card).children(grips).child(pop);
        if held { d.into_any_element() } else { slide(format!("sp|{}", i.id), &self.motion, point(px(at.0 * z), px(at.1 * z)), self.born.contains(&i.id), d).into_any_element() }
    }

    /// One subtask as a block: its own colour, a notch that fits what is above it, and a life of
    /// its own. Drag it out and it is a card again.
    fn kid_block(&self, c: &Item, card: &str, above: Hsla, u: f32, k: Ink, cx: &mut Context<Self>) -> (Stateful<Div>, Hsla) {
        let here = self.cur.ctype == SUB && self.cur.item.as_deref() == Some(&c.id);
        let shut = !c.open();
        let (h, said) = heat(c, now_local());
        let (bg, ink) = match paint(h).filter(|_| !shut) {
            Some((n, true)) => k.solid(n),
            Some((n, false)) => (k.tint(n).unwrap_or(k.sheet), k.ink),
            None if shut => (k.hover, k.faint),
            None => (k.sheet, k.ink),
        };
        let renaming = here && self.edit == Some(Edit::Rename(c.id.clone()));
        let (a, b, p1, p2) = (c.id.clone(), c.id.clone(), card.to_string(), card.to_string());
        let d = div()
            .id(SharedString::from(format!("kid-{}", c.id)))
            .relative()
            .bg(bg)
            .text_color(ink)
            .border_1()
            .border_color(if here { k.go } else { ink.opacity(0.5) })
            .when(here, |d| d.border_2())
            .px(px(7. * u))
            .pt(px(7. * u))
            .pb(px(5. * u))
            .text_size(px(12.5 * u))
            .line_height(px(17. * u))
            .cursor_grab()
            .child(div().absolute().left(px(12. * u)).top(px(-2.)).w(px(18. * u)).h(px(5. * u)).bg(above).border_b_1().border_l_1().border_r_1().border_color(ink.opacity(0.5)))
            .child(div().flex().gap(px(7. * u)).child(self.check_at(c, 14. * u, ink, k, cx)).child(div().flex_1().min_w_0().child(if renaming {
                div().bg(k.sheet).text_color(k.ink).text_size(px(13.)).child(Input::new(&self.input).appearance(false).bordered(false).h(px(20.))).into_any_element()
            } else {
                div().when(shut, |d| d.line_through()).child(if c.title.is_empty() { "Untitled".to_string() } else { c.title.clone() }).into_any_element()
            }).when(!said.is_empty() && !shut, |d| d.child(div().text_size(px(11. * u)).line_height(px(15. * u)).child(said)))))
            .on_click(cx.listener(move |t, e: &ClickEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&t.focus, cx);
                t.close_draft(true, window, cx);
                t.select(SUB, &p1, Some(a.clone()), cx);
                if e.click_count() > 1 {
                    t.open(&a, window, cx)
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                t.select(SUB, &p2, Some(b.clone()), cx);
                t.item_menu(e.position, window, cx)
            }));
        let held = Card { item: c.id.clone(), ctype: SUB.into(), cid: card.into(), title: c.title.clone(), w: 0.94, h: 32. };
        (self.draggable(d, c, held), bg)
    }

    /// "Write here" from the menu: where it was opened.
    pub fn space_write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.paste_at();
        self.space_draft(p, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_new_card_covers_nothing() {
        let mut t = vec![];
        for _ in 0..30 {
            let p = vacant(&t, (-40., 10.), 230., 60.);
            assert!(t.iter().all(|o: &(f32, f32, f32, f32)| p.0 + 230. <= o.0 || o.0 + o.2 <= p.0 || p.1 + 60. <= o.1 || o.1 + o.3 <= p.1));
            t.push((p.0, p.1, 230., 60.));
        }
    }

    #[test]
    fn arrows_go_to_the_card_that_is_there() {
        let all: Vec<(String, (f32, f32))> = [("a", (0., 0.)), ("right", (300., 20.)), ("near", (60., 200.)), ("far", (900., 0.))].map(|(n, p)| (n.to_string(), p)).to_vec();
        assert_eq!(toward((0., 0.), &all, 1., 0.).as_deref(), Some("right"));
        assert_eq!(toward((0., 0.), &all, 0., 1.).as_deref(), Some("near"));
        assert_eq!(toward((0., 0.), &all, 0., -1.), None);
    }
}
