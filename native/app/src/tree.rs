//! The vault's files in the sidebar: the tree, the buttons above it, and moving through it
//! with the keys.

use crate::{app::{*, View}, notes::SEALED, pix::pix, tabs::{FileDrag, FileGhost}, theme::*};
use gpui_kit::{prelude::FluentBuilder, *};
use crate::zoom::px;
use tdx_core::vault;

/// One line of the tree, as drawn.
pub struct Line {
    /// Its section and path: a view is also a file further down.
    key: String,
    path: String,
    name: String,
    icon: String,
    depth: usize,
    /// A folder, and whether it is open.
    dir: Option<bool>,
}

impl Tdx {
    /// Specialised views, then the vault's folders. Only open folders are listed.
    fn tree_lines(&self) -> Vec<Line> {
        let mut v: Vec<Line> = self.pages.iter().map(|p| Line { key: format!("v:{}", p.0), path: p.0.clone(), name: p.1.clone(), icon: p.2.clone(), depth: 0, dir: None }).collect();
        let mut last: Vec<&str> = vec![];
        for p in self.files.iter().map(|f| f.path.as_str()).filter(|p| ["md", "canvas"].contains(&vault::ext(p).as_str())) {
            let parts: Vec<&str> = p.split('/').collect();
            let dirs = &parts[..parts.len() - 1];
            let mut shut = false;
            for (n, d) in dirs.iter().enumerate() {
                let path = dirs[..=n].join("/");
                let open = self.open_dirs.contains(&path);
                if !shut && last.get(..=n) != Some(&dirs[..=n]) {
                    v.push(Line { key: format!("d:{path}"), path, name: d.to_string(), icon: "folder".into(), depth: n, dir: Some(open) });
                }
                shut |= !open;
            }
            if !shut {
                let icon = if p.ends_with(".canvas") { "canvas" } else if self.shut_note(p) { "lock" } else { "doc" };
                v.push(Line { key: format!("f:{p}"), path: p.into(), name: vault::stem(p).into(), icon: icon.into(), depth: dirs.len(), dir: None });
            }
            last = dirs.to_vec();
        }
        v
    }

    /// Called on every drawing: whatever put another note in front, the tree shows where it is.
    pub fn tree_follow(&mut self) {
        if self.view != View::Notes || self.front_path() == self.tree_seen {
            return;
        }
        self.tree_seen = self.front_path();
        if self.tree_seen.starts_with(SEALED) {
            return;
        }
        let mut d = self.tree_seen.as_str();
        while let Some((up, _)) = d.rsplit_once('/') {
            self.open_dirs.insert(up.into());
            d = up;
        }
        self.follow.set(3);
    }

    /// The keys are in the tree.
    pub fn tree_on(&self, window: &Window) -> bool {
        self.tree.is_some() && self.view == View::Notes && self.lay.side_notes && self.focus.is_focused(window)
    }

    /// Back to the note from the tree.
    pub fn tree_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tree = None;
        self.focus_leaf(window, cx);
        cx.notify();
    }

    fn toggle_dir(&mut self, d: &str) {
        if !self.open_dirs.remove(d) {
            self.open_dirs.insert(d.into());
        }
    }

    /// Commands while the keys are in the tree. True if it was taken.
    pub fn run_tree(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let on = self.tree_on(window);
        if cmd == "side-notes" {
            if on {
                self.tree_leave(window, cx);
                return true;
            }
            self.set_view(View::Notes, cx);
            self.lay.side_notes = true;
            self.lay.save();
            self.tree_follow();
            let v = self.tree_lines();
            let here = format!("f:{}", self.front_path());
            self.tree = v.iter().find(|l| l.key == here).or(v.first()).map(|l| l.key.clone());
            window.focus(&self.focus, cx);
            cx.notify();
            return true;
        }
        if !on {
            return false;
        }
        let v = self.tree_lines();
        let i = v.iter().position(|l| Some(&l.key) == self.tree.as_ref()).unwrap_or(0);
        let Some(l) = v.get(i) else { return false };
        let to = match cmd {
            "down" => i + 1,
            "up" => i.saturating_sub(1),
            "first" => 0,
            "last" => v.len() - 1,
            "right" if l.dir == Some(true) => i + 1,
            "left" if l.dir != Some(true) => v[..i].iter().rposition(|u| u.dir.is_some() && u.depth < l.depth).unwrap_or(i),
            "left" => {
                self.toggle_dir(&l.path);
                i
            }
            "right" | "open" if l.dir.is_some() => {
                self.toggle_dir(&l.path);
                i
            }
            "right" | "open" => {
                self.open_file(&l.path, window, cx);
                return true;
            }
            "rename" if l.dir.is_none() => return self.run_file(&format!("f-rename:{}", l.path), window, cx),
            "delete" if l.dir.is_none() => {
                let next = v.get(i + 1).or(i.checked_sub(1).and_then(|i| v.get(i))).map(|l| l.key.clone());
                self.run_file(&format!("f-trash:{}", l.path), window, cx);
                self.tree = next;
                return true;
            }
            "new" => {
                let d = if l.dir.is_some() { &l.path } else { l.path.rsplit_once('/').map_or("", |d| d.0) };
                let c = format!("f-new:{d}");
                self.tree = None;
                return self.run_file(&c, window, cx);
            }
            "region" => {
                self.tree_leave(window, cx);
                return true;
            }
            // Nothing meant for a task may reach one from here.
            _ => return !cmd.starts_with("zoom") && crate::keys::KEYS.iter().any(|k| k.0 == cmd && matches!(k.3, "Task" | "Move")),
        };
        self.tree = v.get(to.min(v.len() - 1)).map(|l| l.key.clone());
        cx.notify();
        true
    }

    /// What stays above the tree while it scrolls.
    pub fn tree_top(&self, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let b = |cmd: &'static str, icon: &str, on: bool| {
            div().id(cmd).size(px(26.)).flex_none().flex().items_center().justify_center().when(!on, |d| d.opacity(0.3)).when(on, |d| d.cursor_pointer().hover(|d| d.bg(k.hover))).child(self.cap(cmd, icon, k)).tooltip(self.tip(cmd)).on_click(cx.listener(move |t, _, w, cx| t.run(cmd, w, cx)))
        };
        div()
            .flex_none()
            .border_b_1()
            .border_color(k.rule)
            .p(px(6.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().flex().items_center().child(div().flex_1().pl(px(4.)).child(chicago("Notes"))).child(b("note-back", "back", !self.n.back.is_empty())).child(b("note-on", "forward", !self.n.fwd.is_empty())).child(b("daily", "calendar", true)).child(b("new-note", "plus", true)))
            .child(
                div()
                    .id("find-note")
                    .h(px(28.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .bg(k.paper)
                    .border_1()
                    .border_color(k.rule)
                    .cursor_pointer()
                    .text_color(k.soft)
                    .hover(|d| d.border_color(k.go))
                    .child(pix("search", 16.))
                    .child(div().flex_1().min_w_0().truncate().child("Find a note"))
                    .child(div().flex_none().text_size(px(12.)).child(self.key("palette")))
                    .on_click(cx.listener(|t, _, w, cx| t.open_pal(Pal::Files, None, w, cx))),
            )
    }

    /// The lines, and which of them to keep in sight.
    pub fn render_tree(&self, k: Ink, window: &Window, cx: &mut Context<Self>) -> (Vec<AnyElement>, Option<usize>) {
        if self.vault.is_none() {
            return (vec![div().p_3().text_color(k.soft).child("No Obsidian vault found. Settings, General says where it looked.").into_any_element()], None);
        }
        let head = |s: &'static str| div().px_2().pt_3().pb_1().text_color(k.soft).child(chicago(s));
        let on = self.tree_on(window);
        let want = if on { self.tree.clone() } else { Some(format!("f:{}", self.front_path())) };
        let (mut v, mut at) = (vec![], None);
        let lines = self.tree_lines();
        let views = self.pages.len();
        if views > 0 {
            v.push(head("Views").into_any_element());
        }
        for i in 0..=lines.len() {
            if i == views {
                v.push(div().id("top-folder").child(head(if self.view == View::Notes { "Files" } else { "Notes" })).drag_over::<FileDrag>(move |d, _, _, _| d.bg(k.go.opacity(0.4))).on_drop(cx.listener(|t, d: &FileDrag, w, cx| t.move_file(&d.path, "", w, cx))).into_any_element());
            }
            if let Some(l) = lines.get(i) {
                if Some(&l.key) == want.as_ref() {
                    at = Some(v.len());
                }
                v.push(self.tree_row(l, on && Some(&l.key) == self.tree.as_ref(), k, cx));
            }
        }
        (v, at)
    }

    fn tree_row(&self, l: &Line, cursor: bool, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let on = l.dir.is_none() && self.note_path() == Some(l.path.as_str()) && self.view == View::Notes;
        let (p, p2, key, drag) = (l.path.clone(), l.path.clone(), l.key.clone(), self.n.grid.drag.clone());
        let row = div()
            .id(SharedString::from(l.key.clone()))
            .h(px(25.))
            .pl(px(6. + l.depth as f32 * 12.))
            .pr_2()
            .flex()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .border_2()
            .border_color(if cursor { k.ink } else { hsla(0., 0., 0., 0.) })
            .when(on, |d| d.bg(k.go).text_color(k.on_go))
            .when(!on, |d| d.when(cursor, |d| d.bg(k.hover)).hover(|d| d.bg(k.hover)))
            .child(pix(&l.icon, 16.))
            .child(div().min_w_0().truncate().child(l.name.clone()));
        if let Some(open) = l.dir {
            return row
                .child(div().text_color(k.faint).child(if open { "▾" } else { "▸" }))
                .on_click(cx.listener(move |t, _, _, cx| {
                    t.toggle_dir(&p);
                    if t.tree.is_some() {
                        t.tree = Some(key.clone());
                    }
                    cx.notify()
                }))
                .drag_over::<FileDrag>(move |d, _, _, _| d.bg(k.go).text_color(k.on_go))
                .on_drop(cx.listener(move |t, d: &FileDrag, w, cx| t.move_file(&d.path, &p2, w, cx)))
                .into_any_element();
        }
        // ⌘ opens it beside what is there, as in a browser.
        row.on_click(cx.listener(move |t, e: &ClickEvent, window, cx| if e.modifiers().platform { t.new_tab(&p, window, cx) } else { t.open_file(&p, window, cx) }))
            .on_drag(FileDrag { path: l.path.clone(), from: None }, move |d, _, _, cx| {
                drag.set(true);
                let p = d.path.clone();
                cx.new(|_| FileGhost(p))
            })
            .on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, w, cx| t.file_menu(&p2, e.position, w, cx)))
            .into_any_element()
    }
}
