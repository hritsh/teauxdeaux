//! Tabs and splits in Notes. A tab holds a note or a canvas. Only one tab is in use at a time,
//! and its contents sit in `self.n`, where all the editing code looks; the others wait in the
//! grid. Drawing or saving one of those swaps it in for a moment and back.

use crate::{app::{*, View}, canvas::Canvas, keys::run, notes::Note, pix::pix, theme::*};
use gpui_kit::{component::native_menu::NativeMenu, prelude::FluentBuilder, *};
use std::{cell::Cell, rc::Rc};
use tdx_core::vault;

#[derive(Default)]
pub struct Leaf {
    /// What it shows, or will once it is looked at. Empty for a new tab.
    pub path: String,
    pub note: Option<Note>,
    pub canvas: Option<Canvas>,
    pub back: Vec<String>,
    pub fwd: Vec<String>,
    pub want: Option<String>,
}

impl Leaf {
    fn at(path: &str) -> Self {
        Self { path: path.into(), ..Default::default() }
    }
    fn blank(&self) -> bool {
        self.note.is_none() && self.canvas.is_none()
    }
}

pub struct Pane {
    pub id: u64,
    pub tabs: Vec<Leaf>,
    pub at: usize,
    share: f32,
}

pub struct Column {
    pub panes: Vec<Pane>,
    share: f32,
}

pub struct Grid {
    pub cols: Vec<Column>,
    /// The pane in use.
    pub act: u64,
    next: u64,
    /// The tab in use is in the grid too: the Vault has its place.
    parked: bool,
    /// Closed lately, for bringing back.
    shut: Vec<String>,
    pub drag: Rc<Cell<bool>>,
    space: Rc<Cell<Bounds<Pixels>>>,
    /// The pane being drawn.
    pub drawing: u64,
}

impl Default for Grid {
    fn default() -> Self {
        Self { cols: vec![Column { share: 1., panes: vec![Pane { id: 1, tabs: vec![Leaf::default()], at: 0, share: 1. }] }], act: 1, next: 2, parked: false, shut: vec![], drag: Rc::default(), space: Rc::default(), drawing: 1 }
    }
}

/// Where a dragged file lands in a pane.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Tab(usize),
    Here,
    Left,
    Right,
    Up,
    Down,
}

/// A tab, or a file from the sidebar, being dragged.
#[derive(Clone)]
pub struct FileDrag {
    pub path: String,
    pub from: Option<(u64, usize)>,
}

pub struct FileGhost(pub String);
impl Render for FileGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = Ink::of(cx);
        div().pl(px(12.)).pt(px(8.)).child(div().px_2().py_1().max_w(px(240.)).flex().gap_2().items_center().bg(k.sheet).border_2().border_color(k.ink).text_color(k.ink).child(pix(if self.0.ends_with(".canvas") { "canvas" } else { "doc" }, 16.)).child(div().truncate().child(vault::stem(&self.0).to_string())))
    }
}

impl Grid {
    /// As it was left. Files that are gone are left out; nothing is read until it is looked at.
    pub fn from(was: &[crate::layout::TabCol], at: usize, there: impl Fn(&str) -> bool) -> Self {
        let mut g = Self { cols: vec![], ..Default::default() };
        let mut ids = vec![];
        for (share, panes) in was {
            let mut c = Column { share: *share, panes: vec![] };
            for (share, at, tabs) in panes {
                let front = tabs.get(*at);
                let tabs: Vec<Leaf> = tabs.iter().filter(|p| there(p)).map(|p| Leaf::at(p)).collect();
                let at = front.and_then(|f| tabs.iter().position(|t| t.path == *f)).unwrap_or(0);
                ids.push(g.next);
                c.panes.push(Pane { id: g.next, tabs, at, share: *share });
                g.next += 1;
            }
            g.cols.push(c);
        }
        g.act = ids.get(at).copied().unwrap_or(0);
        g.tidy();
        g
    }

    fn panes(&self) -> impl Iterator<Item = &Pane> {
        self.cols.iter().flat_map(|c| &c.panes)
    }
    pub fn pane(&self, id: u64) -> Option<&Pane> {
        self.panes().find(|p| p.id == id)
    }
    fn pane_mut(&mut self, id: u64) -> Option<&mut Pane> {
        self.cols.iter_mut().flat_map(|c| &mut c.panes).find(|p| p.id == id)
    }
    fn leaf_mut(&mut self, id: u64, t: usize) -> Option<&mut Leaf> {
        self.pane_mut(id)?.tabs.get_mut(t)
    }

    /// No empty panes, something in front everywhere, and shares that add up.
    fn tidy(&mut self) {
        for c in &mut self.cols {
            c.panes.retain(|p| !p.tabs.is_empty());
        }
        self.cols.retain(|c| !c.panes.is_empty());
        if self.cols.is_empty() {
            let id = self.next;
            self.next += 1;
            self.cols.push(Column { share: 1., panes: vec![Pane { id, tabs: vec![Leaf::default()], at: 0, share: 1. }] });
        }
        let even = |v: Vec<&mut f32>| {
            let sum: f32 = v.iter().map(|s| if s.is_finite() && **s > 0.02 { **s } else { 0.02 }).sum();
            v.into_iter().for_each(|s| *s = (if s.is_finite() && *s > 0.02 { *s } else { 0.02 }) / sum);
        };
        even(self.cols.iter_mut().map(|c| &mut c.share).collect());
        for c in &mut self.cols {
            even(c.panes.iter_mut().map(|p| &mut p.share).collect());
            for p in &mut c.panes {
                p.at = p.at.min(p.tabs.len() - 1);
            }
        }
        if self.pane(self.act).is_none() {
            self.act = self.cols[0].panes[0].id;
        }
    }

    fn take(&mut self, id: u64, t: usize) -> Option<Leaf> {
        let p = self.pane_mut(id)?;
        if t >= p.tabs.len() {
            return None;
        }
        let l = p.tabs.remove(t);
        if t < p.at || p.at == p.tabs.len() {
            p.at = p.at.saturating_sub(1);
        }
        Some(l)
    }

    /// Is there room for another pane there? Halves too small to read are no use.
    fn room(&self, id: u64, spot: Spot) -> bool {
        let s = self.space.get().size;
        let Some((c, p)) = self.cols.iter().find_map(|c| c.panes.iter().find(|p| p.id == id).map(|p| (c, p))) else { return false };
        let part = |all: Pixels, share: f32, of: f32| f32::from(all) * share / of.max(0.01);
        // Before the first drawing nothing is known, and there is one pane.
        s.width <= px(0.)
            || match spot {
                Spot::Left | Spot::Right => part(s.width, c.share, self.cols.iter().map(|c| c.share).sum()) >= 360.,
                Spot::Up | Spot::Down => part(s.height, p.share, c.panes.iter().map(|p| p.share).sum()) >= 260.,
                _ => true,
            }
    }

    /// Put a tab in a pane or beside it, in front and in use.
    fn put(&mut self, l: Leaf, near: u64, spot: Spot) {
        let Some((c, r)) = self.cols.iter().enumerate().find_map(|(c, x)| x.panes.iter().position(|p| p.id == near).map(|r| (c, r))) else { return };
        let i = match spot {
            Spot::Tab(i) => Some(i),
            Spot::Here => Some(usize::MAX),
            _ => None,
        };
        if let Some(i) = i {
            let p = &mut self.cols[c].panes[r];
            let i = i.min(p.tabs.len());
            p.tabs.insert(i, l);
            p.at = i;
            self.act = near;
            return;
        }
        let id = self.next;
        self.next += 1;
        self.act = id;
        let mut p = Pane { id, tabs: vec![l], at: 0, share: 1. };
        match spot {
            Spot::Left | Spot::Right => {
                self.cols[c].share /= 2.;
                let share = self.cols[c].share;
                self.cols.insert(c + (spot == Spot::Right) as usize, Column { share, panes: vec![p] });
            }
            _ => {
                let col = &mut self.cols[c];
                col.panes[r].share /= 2.;
                p.share = col.panes[r].share;
                col.panes.insert(r + (spot == Spot::Down) as usize, p);
            }
        }
    }

    fn land(&mut self, d: &FileDrag, to: u64, spot: Spot) {
        let mut spot = spot;
        let l = match d.from {
            Some((id, t)) => {
                if let Spot::Tab(i) = spot && id == to && t < i {
                    spot = Spot::Tab(i - 1);
                }
                self.take(id, t)
            }
            None => Some(Leaf::at(&d.path)),
        };
        if let Some(l) = l {
            self.put(l, to, spot);
        }
    }
}

impl Tdx {
    // ---- the tab in use ----------------------------------------------------------------------

    fn swap_leaf(&mut self, id: u64, t: usize) {
        let n = &mut self.n;
        let Some(l) = n.grid.leaf_mut(id, t) else { return };
        std::mem::swap(&mut l.note, &mut n.note);
        std::mem::swap(&mut l.canvas, &mut n.canvas);
        std::mem::swap(&mut l.back, &mut n.back);
        std::mem::swap(&mut l.fwd, &mut n.fwd);
        std::mem::swap(&mut l.want, &mut n.want);
    }

    fn seat(&self) -> (u64, usize) {
        let g = &self.n.grid;
        (g.act, g.pane(g.act).map_or(0, |p| p.at))
    }

    /// Put the tab in use back with the others. The Vault needs the place, and so does any
    /// change to the grid.
    pub fn park(&mut self) {
        if !self.n.grid.parked {
            let (id, t) = self.seat();
            let p = self.front_path();
            if let Some(l) = self.n.grid.leaf_mut(id, t) {
                l.path = p;
            }
            self.swap_leaf(id, t);
            self.n.grid.parked = true;
        }
    }

    pub fn unpark(&mut self) {
        if std::mem::take(&mut self.n.grid.parked) {
            let (id, t) = self.seat();
            self.swap_leaf(id, t);
        }
    }

    /// The file of the tab in use, open or not. "" for a new tab.
    /// Every file open in a tab, once.
    pub fn open_paths(&self) -> Vec<String> {
        let mut v = vec![];
        for p in self.n.grid.panes() {
            for t in 0..p.tabs.len() {
                let path = self.tab_path(p, t);
                if !path.is_empty() && !v.contains(&path) {
                    v.push(path);
                }
            }
        }
        v
    }

    /// A tab's icon and name.
    pub fn tab_face(&self, path: &str) -> (String, String) {
        match self.pages.iter().find(|x| x.0 == path) {
            Some(x) => (x.2.clone(), x.1.clone()),
            None if path.is_empty() => ("plus".into(), "New tab".into()),
            None => (if path.ends_with(".canvas") { "canvas" } else if self.shut_note(path) { "lock" } else { "doc" }.into(), vault::stem(path).to_string()),
        }
    }

    pub fn front_path(&self) -> String {
        let (id, t) = self.seat();
        self.n.canvas.as_ref().map(|c| c.path.clone()).or_else(|| self.n.note.as_ref().map(|n| n.path.clone())).or_else(|| self.n.want.clone()).unwrap_or_else(|| self.n.grid.pane(id).and_then(|p| p.tabs.get(t)).map_or(String::new(), |l| l.path.clone()))
    }

    fn tab_path(&self, p: &Pane, t: usize) -> String {
        if !self.n.grid.parked && (p.id, t) == self.seat() { self.front_path() } else { p.tabs[t].path.clone() }
    }

    pub fn find_tab(&self, path: &str) -> Option<(u64, usize)> {
        let g = &self.n.grid;
        // The pane in use first, when it is open twice.
        let mut v: Vec<&Pane> = g.panes().collect();
        v.sort_by_key(|p| p.id != g.act);
        v.into_iter().find_map(|p| (0..p.tabs.len()).find(|t| self.tab_path(p, *t) == path).map(|t| (p.id, t)))
    }

    /// Do something to every open tab but the one in use.
    pub fn each_leaf(&mut self, mut f: impl FnMut(&mut Self)) {
        let (g, seat) = (&self.n.grid, self.seat());
        let v: Vec<(u64, usize)> = g.panes().flat_map(|p| p.tabs.iter().enumerate().filter(|(_, l)| !l.blank()).map(|(t, _)| (p.id, t))).filter(|s| g.parked || *s != seat).collect();
        for (id, t) in v {
            self.swap_leaf(id, t);
            f(self);
            self.swap_leaf(id, t);
        }
    }

    /// The pointer is over a pane that may not be the one in use: act on what is in that one.
    pub fn over_pane(&mut self, id: u64, f: impl FnOnce(&mut Self)) {
        let (act, t) = (self.n.grid.act, self.n.grid.pane(id).map(|p| p.at));
        match t {
            Some(t) if id != act => {
                self.swap_leaf(id, t);
                f(self);
                self.swap_leaf(id, t);
            }
            _ => f(self),
        }
    }

    /// Any change to the tabs: save, change, load what is now in front.
    fn regrid(&mut self, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut Grid)) {
        self.n.pop = None;
        self.save_note(window, cx);
        self.save_canvas(cx);
        self.park();
        f(&mut self.n.grid);
        self.n.grid.tidy();
        self.unpark();
        self.load_leaves(window, cx);
        self.focus_leaf(window, cx);
        self.keep_tabs();
        cx.notify();
    }

    /// Read what is in front in each pane and has not been read yet. A private note waits for
    /// a person to ask for it.
    pub fn load_leaves(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view != View::Notes || self.n.grid.parked {
            return;
        }
        let was = window.focused(cx);
        let act = self.n.grid.act;
        let v: Vec<(u64, usize)> = self.n.grid.panes().map(|p| (p.id, p.at)).collect();
        for (id, t) in v {
            if id != act {
                self.swap_leaf(id, t);
            }
            if self.n.note.is_none() && self.n.canvas.is_none() {
                let path = match &self.n.want {
                    Some(w) => if self.n.open { w.clone() } else { String::new() },
                    None => self.n.grid.pane(id).map_or(String::new(), |p| p.tabs[t].path.clone()),
                };
                if !path.is_empty() {
                    self.n.want = None;
                    self.show_file(&path, false, window, cx);
                    let ok = self.n.note.is_some() || self.n.canvas.is_some() || self.n.want.is_some();
                    if let Some(l) = self.n.grid.leaf_mut(id, t) {
                        l.path = if ok { path } else { String::new() };
                    }
                }
            }
            if id != act {
                self.swap_leaf(id, t);
            }
        }
        if let Some(f) = was {
            window.focus(&f, cx);
        }
        cx.notify();
    }

    pub fn focus_leaf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.n.note.as_ref().filter(|n| !n.reading) {
            Some(n) => n.ed.clone().update(cx, |e, cx| e.focus(window, cx)),
            None => window.focus(&self.focus, cx),
        }
    }

    pub fn keep_tabs(&mut self) {
        if self.view == View::Vault {
            return;
        }
        let g = &self.n.grid;
        let tabs = g.cols.iter().map(|c| (c.share, c.panes.iter().map(|p| (p.share, p.at, (0..p.tabs.len()).map(|t| self.tab_path(p, t)).collect())).collect())).collect();
        let at = g.panes().position(|p| p.id == g.act).unwrap_or(0);
        if (&self.lay.tabs, self.lay.tab_at) != (&tabs, at) {
            (self.lay.tabs, self.lay.tab_at) = (tabs, at);
            self.lay.save();
        }
    }

    /// Files that were renamed or moved, in every tab and its history.
    pub fn tabs_renamed(&mut self, from: &str, to: &str) {
        let fix = |s: &mut String| if s == from { *s = to.into() };
        let n = &mut self.n;
        n.back.iter_mut().chain(&mut n.fwd).chain(&mut n.want).for_each(fix);
        n.note.iter_mut().map(|x| &mut x.path).chain(n.canvas.iter_mut().map(|x| &mut x.path)).for_each(fix);
        for l in n.grid.cols.iter_mut().flat_map(|c| &mut c.panes).flat_map(|p| &mut p.tabs) {
            fix(&mut l.path);
            l.back.iter_mut().chain(&mut l.fwd).chain(&mut l.want).for_each(fix);
            l.note.iter_mut().map(|x| &mut x.path).chain(l.canvas.iter_mut().map(|x| &mut x.path)).for_each(fix);
        }
        self.keep_tabs();
    }

    /// A file is gone: whatever showed it shows nothing.
    pub fn tabs_forget(&mut self, path: &str) {
        let n = &mut self.n;
        if n.note.as_ref().is_some_and(|x| x.path == path) {
            n.note = None;
        }
        if n.canvas.as_ref().is_some_and(|x| x.path == path) {
            n.canvas = None;
        }
        for l in n.grid.cols.iter_mut().flat_map(|c| &mut c.panes).flat_map(|p| &mut p.tabs).filter(|l| l.path == path) {
            *l = Leaf::default();
        }
        for l in n.grid.cols.iter_mut().flat_map(|c| &mut c.panes).flat_map(|p| &mut p.tabs) {
            l.back.retain(|b| b != path);
            l.fwd.retain(|b| b != path);
        }
        n.back.retain(|b| b != path);
        n.fwd.retain(|b| b != path);
        n.grid.shut.retain(|b| b != path);
        self.keep_tabs();
    }

    // ---- commands ------------------------------------------------------------------------------

    pub fn go_tab(&mut self, id: u64, t: usize, window: &mut Window, cx: &mut Context<Self>) {
        if (id, t) == self.seat() {
            return self.focus_leaf(window, cx);
        }
        self.regrid(window, cx, |g| {
            g.act = id;
            if let Some(p) = g.pane_mut(id) {
                p.at = t;
            }
        });
    }

    pub fn new_tab(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.set_view(View::Notes, cx);
        if let Some((id, t)) = Some(path).filter(|p| !p.is_empty()).and_then(|p| self.find_tab(p)) {
            return self.go_tab(id, t, window, cx);
        }
        self.regrid(window, cx, |g| {
            let (id, i) = (g.act, g.pane(g.act).map_or(0, |p| p.at + 1));
            g.put(Leaf::at(path), id, Spot::Tab(i));
        });
    }

    pub fn close_tab(&mut self, id: u64, t: usize, window: &mut Window, cx: &mut Context<Self>) {
        let now = (id, t) == self.seat();
        if now {
            self.save_note(window, cx);
        }
        let n = if now { self.n.note.as_ref() } else { self.n.grid.pane(id).and_then(|p| p.tabs.get(t)).and_then(|l| l.note.as_ref()) };
        if n.is_some_and(|n| n.unsaved()) {
            return self.say("This note is not saved yet, so it stays open", cx);
        }
        self.edit = None;
        self.regrid(window, cx, |g| {
            if let Some(l) = g.take(id, t).filter(|l| !l.path.is_empty()) {
                g.shut.retain(|p| *p != l.path);
                g.shut.push(l.path);
            }
        });
    }

    /// ⌘W in Notes. False when there is only an empty tab, so the window can go.
    pub fn close_front(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let g = &self.n.grid;
        if self.view != View::Notes || self.settings.is_some() || g.panes().map(|p| p.tabs.len()).sum::<usize>() == 1 && self.front_path().is_empty() {
            return false;
        }
        let (id, t) = self.seat();
        self.close_tab(id, t, window, cx);
        true
    }

    pub fn split(&mut self, path: &str, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        self.set_view(View::Notes, cx);
        if !self.n.grid.room(self.n.grid.act, spot) {
            return self.say("No room to split this again", cx);
        }
        self.regrid(window, cx, |g| g.put(Leaf::at(path), g.act, spot));
    }

    fn drop_file(&mut self, d: &FileDrag, to: u64, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        self.n.grid.drag.set(false);
        self.tap(crate::motion::Tap::Land);
        if d.from.is_none() && spot == Spot::Here {
            if let Some(t) = self.n.grid.pane(to).map(|p| p.at) {
                self.go_tab(to, t, window, cx);
            }
            return self.open_file(&d.path, window, cx);
        }
        self.regrid(window, cx, |g| g.land(d, to, spot));
    }

    /// Commands about tabs. True if it was one.
    pub fn run_tabs(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let front = self.front_path();
        let here = |g: &Grid| g.pane(g.act).map_or((0, 1), |p| (p.at, p.tabs.len()));
        match cmd {
            "tabs-load" => self.load_leaves(window, cx),
            "tab-new" => self.new_tab("", window, cx),
            "tab-close" => {
                self.close_front(window, cx);
            }
            "tab-reopen" => match self.n.grid.shut.pop() {
                Some(p) => self.new_tab(&p, window, cx),
                None => self.say("No closed tab to bring back", cx),
            },
            "split-right" => self.split(&front, Spot::Right, window, cx),
            "split-down" => self.split(&front, Spot::Down, window, cx),
            "view-next" | "view-prev" if self.view == View::Notes && here(&self.n.grid).1 > 1 => {
                let (t, n) = here(&self.n.grid);
                self.go_tab(self.n.grid.act, if cmd == "view-next" { (t + 1) % n } else { (t + n - 1) % n }, window, cx);
            }
            "pane-next" if self.view == View::Notes => self.regrid(window, cx, |g| {
                let ids: Vec<u64> = g.panes().map(|p| p.id).collect();
                let i = ids.iter().position(|i| *i == g.act).unwrap_or(0);
                g.act = ids[(i + 1) % ids.len()];
            }),
            "outline" => {
                self.lay.outline = !self.lay.outline;
                self.lay.save();
                cx.notify();
            }
            _ => match cmd.split_once(':') {
                Some(("t-new", p)) => self.new_tab(p, window, cx),
                Some(("t-right", p)) => self.split(p, Spot::Right, window, cx),
                Some(("t-down", p)) => self.split(p, Spot::Down, window, cx),
                Some(("t-others", p)) => {
                    let (id, t) = p.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).unwrap_or((0, 0));
                    self.go_tab(id, t, window, cx);
                    self.regrid(window, cx, |g| {
                        if let Some(p) = g.pane_mut(id) {
                            let mut i = 0;
                            p.tabs.retain(|l| {
                                i += 1;
                                i - 1 == t || l.note.as_ref().is_some_and(|n| n.unsaved())
                            });
                        }
                    });
                }
                _ => return false,
            },
        }
        true
    }

    /// Pulling the line between two panes. Shares are kept, not points, so a resized window
    /// keeps the same proportions.
    pub fn pull_pane(&mut self, col: usize, row: Option<usize>, from: Point<Pixels>, was: (f32, f32), at: Point<Pixels>) {
        let s = self.n.grid.space.get().size;
        let d = match row {
            None => f32::from(at.x - from.x) / f32::from(s.width).max(1.),
            Some(_) => f32::from(at.y - from.y) / f32::from(s.height).max(1.),
        };
        let all = was.0 + was.1;
        let a = (was.0 + d).clamp(0.12_f32.min(all / 2.), all - 0.12_f32.min(all / 2.));
        let Some(c) = self.n.grid.cols.get_mut(col) else { return };
        match row {
            Some(r) if r + 1 < c.panes.len() => (c.panes[r].share, c.panes[r + 1].share) = (a, all - a),
            None if col + 1 < self.n.grid.cols.len() => (self.n.grid.cols[col].share, self.n.grid.cols[col + 1].share) = (a, all - a),
            _ => {}
        }
    }

    // ---- drawing -------------------------------------------------------------------------------

    pub fn render_notes(&mut self, k: Ink, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if !cx.has_active_drag() {
            self.n.grid.drag.set(false);
        }
        let act = self.n.grid.act;
        let shape: Vec<(f32, Vec<(f32, u64, usize)>)> = self.n.grid.cols.iter().map(|c| (c.share, c.panes.iter().map(|p| (p.share, p.id, p.at)).collect())).collect();
        let grip = |col: usize, row: Option<usize>, was: (f32, f32)| {
            div()
                .id(("line", col * 100 + row.map_or(0, |r| r + 1)))
                .flex_none()
                .hover(|d| d.bg(k.go))
                .map(|d| if row.is_some() { d.h(px(GAP)).w_full().cursor_ns_resize() } else { d.w(px(GAP)).h_full().cursor_ew_resize() })
                .on_mouse_down(MouseButton::Left, cx.listener(move |t, e: &MouseDownEvent, _, cx| {
                    t.pull = Some(Pull::Pane(col, row, e.position, was));
                    cx.notify()
                }))
                .into_any_element()
        };
        let mut lines: Vec<Vec<AnyElement>> = vec![];
        for (c, (share, panes)) in shape.iter().enumerate() {
            let mut v: Vec<AnyElement> = panes.windows(2).enumerate().map(|(r, w)| grip(c, Some(r), (w[0].0, w[1].0))).collect();
            if let Some(next) = shape.get(c + 1) {
                v.push(grip(c, None, (*share, next.0)));
            }
            lines.push(v);
        }
        let mut cols: Vec<AnyElement> = vec![];
        for ((share, panes), mut lines) in shape.iter().zip(lines) {
            let line = if lines.len() == panes.len() { lines.pop() } else { None };
            let mut lines = lines.into_iter();
            let mut kids: Vec<AnyElement> = vec![];
            for (share, id, t) in panes {
                let (id, t, on) = (*id, *t, *id == act);
                self.n.grid.drawing = id;
                let strip = self.tab_strip(id, on, k, cx).into_any_element();
                // Naming and link completion belong to the pane in use.
                let held = (!on).then(|| {
                    self.swap_leaf(id, t);
                    (self.edit.take(), self.n.pop.take())
                });
                // A canvas has a zoom of its own.
                let z = if self.n.canvas.is_some() { 1. } else { self.zoom_of("notes") };
                let body = {
                    let _s = crate::zoom::scaled(z);
                    crate::zoom::zoomed("notes", z, self.render_file(k, window, cx))
                };
                if let Some(h) = held {
                    (self.edit, self.n.pop) = h;
                    self.swap_leaf(id, t);
                }
                kids.push(
                    div()
                        .id(("pane", id))
                        .flex_basis(px(0.))
                        .flex_grow(*share)
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .bg(k.paper)
                        .border_1()
                        .border_color(if on && shape.iter().map(|c| c.1.len()).sum::<usize>() > 1 { k.go } else { k.edge })
                        // Before anything inside hears of the click, so it acts on this pane.
                        .capture_any_mouse_down(cx.listener(move |t, _, w, cx| {
                            t.tree = None;
                            if t.n.grid.act != id && let Some(p) = t.n.grid.pane(id) {
                                t.go_tab(id, p.at, w, cx)
                            }
                        }))
                        .child(strip)
                        .child(div().relative().flex_1().min_h_0().w_full().overflow_hidden().child(body).when(self.n.grid.drag.get(), |d| d.children(self.drop_spots(id, k, cx))))
                        .into_any_element(),
                );
                kids.extend(lines.next());
            }
            cols.push(div().flex_basis(px(0.)).flex_grow(*share).min_w_0().h_full().flex().flex_col().children(kids).into_any_element());
            cols.extend(line);
        }
        self.n.grid.drawing = act;
        let space = self.n.grid.space.clone();
        div().size_full().relative().flex().bg(k.desk).child(canvas(move |b, _, _| space.set(b), |_, _, _, _| {}).absolute().size_full()).children(cols).into_any_element()
    }

    fn drop_spots(&self, id: u64, k: Ink, cx: &mut Context<Self>) -> Vec<AnyElement> {
        [Spot::Here, Spot::Left, Spot::Right, Spot::Up, Spot::Down]
            .into_iter()
            .filter(|s| self.n.grid.room(id, *s))
            .map(|s| {
                let d = div().id(SharedString::from(format!("{s:?}"))).absolute();
                let (e, f) = (relative(0.24), relative(0.));
                match s {
                    Spot::Left => d.left_0().top_0().bottom_0().w(e),
                    Spot::Right => d.right_0().top_0().bottom_0().w(e),
                    Spot::Up => d.left(relative(0.24)).right(relative(0.24)).top_0().h(e),
                    Spot::Down => d.left(relative(0.24)).right(relative(0.24)).bottom_0().h(e),
                    _ => d.left(f).right(f).top(f).bottom(f),
                }
                .border_2()
                .border_color(hsla(0., 0., 0., 0.))
                .drag_over::<FileDrag>(move |d, _, _, _| d.bg(k.go.opacity(0.25)).border_color(k.go))
                .on_drop(cx.listener(move |t, d: &FileDrag, w, cx| {
                    cx.stop_propagation();
                    t.drop_file(d, id, s, w, cx)
                }))
                .into_any_element()
            })
            .collect()
    }

    fn tab_strip(&self, id: u64, on: bool, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = self.n.grid.pane(id).unwrap();
        let alone = p.tabs.len() == 1;
        let tabs: Vec<_> = (0..p.tabs.len())
            .map(|t| {
                let path = self.tab_path(p, t);
                let front = t == p.at;
                let (icon, name) = self.tab_face(&path);
                let (p2, drag) = (path.clone(), self.n.grid.drag.clone());
                div()
                    .id(("tab", t))
                    .group("tab")
                    .h_full()
                    .min_w(px(56.))
                    .max_w(px(190.))
                    .flex_shrink(1.)
                    .pl(px(9.))
                    .pr(px(5.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .border_t_2()
                    .border_r_1()
                    .border_color(k.rule)
                    .cursor_pointer()
                    .map(|d| if front { d.bg(k.paper).border_color(if on { k.go } else { k.faint }) } else { d.text_color(k.soft).hover(|d| d.bg(k.hover)) })
                    .child(pix(&icon, 16.))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(
                        div()
                            .id("x")
                            .size(px(18.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(k.faint)
                            .when(!front, |d| d.invisible().group_hover("tab", |d| d.visible()))
                            .when(alone && path.is_empty(), |d| d.invisible())
                            .hover(|d| d.bg(k.rule).text_color(k.ink))
                            .child("×")
                            .on_click(cx.listener(move |s, _, w, cx| {
                                cx.stop_propagation();
                                s.close_tab(id, t, w, cx)
                            })),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.go_tab(id, t, w, cx)))
                    .on_mouse_down(MouseButton::Middle, cx.listener(move |s, _, w, cx| s.close_tab(id, t, w, cx)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |s, e: &MouseDownEvent, w, cx| s.tab_menu(id, t, &p2, e.position, w, cx)))
                    .on_drag(FileDrag { path: path.clone(), from: Some((id, t)) }, move |d, _, _, cx| {
                        drag.set(true);
                        let p = d.path.clone();
                        cx.new(|_| FileGhost(p))
                    })
                    .drag_over::<FileDrag>(move |d, _, _, _| d.border_l_4().border_color(k.go))
                    .on_drop(cx.listener(move |s, d: &FileDrag, w, cx| {
                        cx.stop_propagation();
                        s.drop_file(d, id, Spot::Tab(t), w, cx)
                    }))
            })
            .collect();
        let b = |cmd: &'static str, icon: &'static str| div().id(cmd).h_full().px(px(7.)).flex_none().flex().items_center().cursor_pointer().hover(|d| d.bg(k.hover)).child(self.cap(cmd, icon, k)).tooltip(self.tip(cmd)).on_click(cx.listener(move |t, _, w, cx| t.run(cmd, w, cx)));
        div()
            .id("strip")
            .h(px(32.))
            .flex_none()
            .w_full()
            .flex()
            .bg(k.head)
            .children(tabs)
            .child(b("tab-new", "plus"))
            .child(div().flex_1())
            .when(on, |d| d.child(b("outline", "outline")).child(b("split-right", "split")))
            .drag_over::<FileDrag>(move |d, _, _, _| d.bg(k.go.opacity(0.25)))
            .on_drop(cx.listener(move |t, d: &FileDrag, w, cx| t.drop_file(d, id, Spot::Tab(usize::MAX), w, cx)))
    }

    fn tab_menu(&mut self, id: u64, t: usize, path: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.go_tab(id, t, window, cx);
        let mut m = NativeMenu::new().menu("Close", run("tab-close")).menu("Close the others", run(format!("t-others:{id},{t}"))).separator().menu("Split right", run("split-right")).menu("Split down", run("split-down"));
        if !path.is_empty() {
            m = m.separator().menu("Rename…", run(format!("f-rename:{path}"))).menu("Copy link", run(format!("f-link:{path}"))).menu("Show in Finder", run(format!("f-finder:{path}")));
        }
        m.show(at, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn look(g: &Grid) -> Vec<Vec<(Vec<&str>, usize)>> {
        g.cols.iter().map(|c| c.panes.iter().map(|p| (p.tabs.iter().map(|t| t.path.as_str()).collect(), p.at)).collect()).collect()
    }

    #[test]
    fn tabs_go_where_they_are_dropped() {
        let mut g = Grid::from(&[(1., vec![(1., 1, vec!["a".into(), "b".into(), "c".into()])])], 0, |_| true);
        let id = g.act;
        assert_eq!(look(&g), [[(vec!["a", "b", "c"], 1)]]);
        // Along its own strip.
        g.land(&FileDrag { path: "a".into(), from: Some((id, 0)) }, id, Spot::Tab(2));
        assert_eq!(look(&g), [[(vec!["b", "a", "c"], 1)]]);
        // Out to the right, then a file from the sidebar under it.
        g.land(&FileDrag { path: "c".into(), from: Some((id, 2)) }, id, Spot::Right);
        g.tidy();
        let right = g.act;
        g.land(&FileDrag { path: "d".into(), from: None }, right, Spot::Down);
        g.tidy();
        assert_eq!(look(&g), [vec![(vec!["b", "a"], 1)], vec![(vec!["c"], 0), (vec!["d"], 0)]]);
        assert!((g.cols.iter().map(|c| c.share).sum::<f32>() - 1.).abs() < 0.001);
        // Its last tab leaving takes the pane with it, even when dropped on itself.
        g.land(&FileDrag { path: "c".into(), from: Some((right, 0)) }, right, Spot::Left);
        g.tidy();
        assert_eq!(g.panes().count(), 3);
        let c = g.act;
        g.land(&FileDrag { path: "c".into(), from: Some((c, 0)) }, id, Spot::Here);
        g.tidy();
        assert_eq!((g.panes().count(), g.act), (2, id));
        // Closing everything leaves one new tab.
        loop {
            let (p, end) = g.panes().next().map(|p| (p.id, p.tabs[0].path.is_empty())).unwrap();
            if end {
                break;
            }
            g.take(p, 0);
            g.tidy();
        }
        assert_eq!(look(&g), [[(vec![""], 0)]]);
        assert!(g.pane(g.act).is_some());
    }

    #[test]
    fn a_bad_layout_file_still_opens() {
        for was in [vec![], vec![(f32::NAN, vec![])], vec![(0., vec![(-1., 9, vec!["gone".into()])]), (f32::INFINITY, vec![(0., 7, vec!["a".into()])])]] {
            let g = Grid::from(&was, 5, |p| p != "gone");
            assert!(g.pane(g.act).is_some_and(|p| p.at < p.tabs.len()));
            assert!((g.cols.iter().map(|c| c.share).sum::<f32>() - 1.).abs() < 0.001);
        }
    }
}
