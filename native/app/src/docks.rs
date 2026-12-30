//! Panels around the main view (inbox, scratchpad, lists), which can sit on any side, and
//! the sidebar with categories, lists and files.

use crate::{app::{*, View}, keys::run, layout::*, lists::ListDrag, pix::{pix, tile}, tabs::{FileDrag, FileGhost}, theme::*};
use gpui_kit::{component::{input::Textarea, native_menu::NativeMenu}, prelude::FluentBuilder, *};
use std::collections::BTreeMap;
use tdx_core::{model::*, vault};

struct PanelGhost(Panel);
impl Render for PanelGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().pl(px(12.)).pt(px(8.)).child(div().px_2().py_1().flex().gap_2().items_center().bg(rgb(0x111113)).text_color(white()).child(pix(self.0.icon(), 16.)).child(chicago(self.0.name())))
    }
}

impl Tdx {
    pub fn render_dock(&self, side: Side, k: Ink, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let panels = match side {
            Side::Left => &self.lay.left,
            Side::Right => &self.lay.right,
            Side::Bottom => &self.lay.bottom,
        };
        let n = panels.len();
        let across = side == Side::Bottom;
        let mut kids: Vec<AnyElement> = vec![];
        for (i, p) in panels.iter().enumerate() {
            if i > 0 && !across {
                kids.push(
                    div().id(("split", i)).h(px(GAP)).flex_none().w_full().bg(k.desk).cursor_ns_resize().hover(|d| d.bg(k.go)).on_mouse_down(MouseButton::Left, cx.listener(move |t, _, window, cx| {
                        let h = f32::from(window.viewport_size().height) - 36.;
                        t.pull = Some(Pull::Split(36., h));
                        cx.notify()
                    })).into_any_element(),
                );
            }
            let share = if n == 2 && !across { if i == 0 { self.lay.split } else { 1. - self.lay.split } } else { 1. };
            let body = match p {
                Panel::Inbox => self.inbox(k, cx).into_any_element(),
                Panel::Pad => div().flex_1().min_h_0().px_2().py_1().child(Textarea::new(&self.pad).appearance(false).bordered(false).h(relative(1.))).into_any_element(),
                Panel::Lists => self.lists(across, k, cx).into_any_element(),
            };
            let (p, p2) = (*p, *p);
            kids.push(
                div()
                    .id(p.name())
                    .flex_basis(px(0.))
                    .flex_grow(share)
                    .min_h_0()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .bg(k.panel)
                    .border_1()
                    .border_color(k.edge)
                    .child(self.panel_head(p, k, cx))
                    .child(body)
                    .drag_over::<PanelDrag>(move |d, _, _, _| d.border_t_4().border_color(k.go))
                    .on_drop(cx.listener(move |t, d: &PanelDrag, _, cx| {
                        cx.stop_propagation();
                        t.lay.put(d.0, side, Some(p2));
                        t.lay.save();
                        cx.notify()
                    }))
                    .into_any_element(),
            );
        }
        let grip = div().id("grip").flex_none().hover(|d| d.bg(k.go)).map(|d| if across { d.h(px(GAP)).w_full().cursor_ns_resize() } else { d.w(px(GAP)).h_full().cursor_ew_resize() }).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |t, e: &MouseDownEvent, _, cx| {
                let was = match side {
                    Side::Left => t.lay.left_w,
                    Side::Right => t.lay.right_w,
                    Side::Bottom => t.lay.bottom_h,
                };
                t.pull = Some(Pull::Dock(side, e.position, was));
                cx.notify()
            }),
        );
        let inner = div().flex_1().min_w_0().min_h_0().flex().when(!across, |d| d.flex_col()).when(across, |d| d.gap(px(GAP))).children(kids);
        let d = div().flex_none().flex().bg(k.desk);
        match side {
            Side::Left => d.w(px(self.lay.left_w)).h_full().child(inner).child(grip),
            Side::Right => d.w(px(self.lay.right_w)).h_full().child(grip).child(inner),
            Side::Bottom => d.h(px(self.lay.bottom_h)).w_full().flex_col().child(grip).child(inner),
        }
        .into_any_element()
    }

    fn panel_head(&self, p: Panel, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let n = match p {
            Panel::Inbox => self.list(TRAY, INBOX).iter().filter(|i| self.b.items[*i].open()).count(),
            _ => 0,
        };
        let moving = self.panel_drag.clone();
        div()
            .id("head")
            .h(px(32.))
            .pr_2()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .bg(k.head)
            .cursor_grab()
            .child(div().size(px(32.)).flex_none().flex().items_center().justify_center().bg(k.solid(p.colour()).0).child(self.cap(match p { Panel::Inbox => "new-inbox", Panel::Pad => "pad", Panel::Lists => "" }, p.icon(), k)))
            .child(chicago(p.name()).text_size(px(13.)))
            .when(n > 0, |d| d.child(div().px(px(5.)).bg(k.ink).text_color(k.paper).child(chicago(n.to_string()).text_size(px(11.)))))
            .child(div().flex_1())
            .when(p == Panel::Inbox, |d| {
                d.child(div().id("add").size(px(20.)).flex().items_center().justify_center().border_1().border_color(k.faint).cursor_pointer().hover(|d| d.bg(k.go).text_color(k.on_go)).child(div().text_size(px(16.)).child("+")).tooltip(self.tip("new-inbox")).on_click(cx.listener(|t, _, w, cx| {
                    if t.view == View::Notes { t.run(&format!("add:{TRAY}|{INBOX}"), w, cx) } else { t.run("new-inbox", w, cx) }
                })))
            })
            .when(p == Panel::Pad, |d| d.child(div().text_size(px(11.)).text_color(k.soft).child(format!("{} here, ⌘↵ sends", self.key("pad")))))
            .on_drag(PanelDrag(p), move |d, _, _, cx| {
                moving.set(true);
                let p = d.0;
                cx.new(|_| PanelGhost(p))
            })
            .on_mouse_down(MouseButton::Right, cx.listener(move |_, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let to = |s: &str| run(format!("panel:{}>{s}", p.name()));
                NativeMenu::new().menu("Move to the left", to("left")).menu("Move to the right", to("right")).menu("Move to the bottom", to("bottom")).separator().menu("Hide", to("hide")).menu("Put the panels back", run("reset-layout")).show(e.position, window, cx);
            }))
    }

    /// A strip that appears along each edge while a panel is being moved.
    pub fn dock_target(&self, side: Side, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id(("target", side as usize))
            .absolute()
            .map(|d| match side {
                Side::Left => d.left_0().top_0().bottom(px(110.)).w(px(110.)),
                Side::Right => d.right_0().top_0().bottom(px(110.)).w(px(110.)),
                Side::Bottom => d.left_0().right_0().bottom_0().h(px(100.)),
            })
            .bg(k.go.opacity(0.14))
            .border_2()
            .border_dashed()
            .border_color(k.go)
            .flex()
            .items_center()
            .justify_center()
            .text_color(k.go)
            .child(chicago(match side { Side::Left => "Left", Side::Right => "Right", Side::Bottom => "Bottom" }))
            .drag_over::<PanelDrag>(move |d, _, _, _| d.bg(k.go.opacity(0.4)))
            .on_drop(cx.listener(move |t, d: &PanelDrag, _, cx| {
                t.lay.put(d.0, side, None);
                t.lay.save();
                cx.notify()
            }))
    }

    fn inbox(&self, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let trays: Vec<Named> = self.b.trays.iter().filter(|t| t.id == INBOX || self.b.cards(TRAY, &t.id).iter().any(|p| self.b.items[&p.item_id].open())).cloned().collect();
        let cur = if trays.iter().any(|t| t.id == self.tray) { self.tray.clone() } else { INBOX.to_string() };
        let empty = self.list(TRAY, &cur).is_empty() && self.edit.is_none();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .when(trays.len() > 1, |d| {
                d.child(div().px(px(5.)).pt(px(5.)).gap(px(4.)).flex().flex_wrap().flex_none().text_color(k.soft).children(trays.into_iter().map(|t| {
                    let on = t.id == cur;
                    let (id, id2) = (t.id.clone(), t.id.clone());
                    let name = t.name.clone();
                    let field = self.list_field(TRAY, &t.id, false, k);
                    let tid = t.id.clone();
                    let d = div()
                        .id(SharedString::from(format!("tray-{}", t.id)))
                        .px(px(7.))
                        .py(px(2.))
                        .border_1()
                        .border_color(if on { k.ink } else { k.rule })
                        .cursor_pointer()
                        .when(on, |d| d.text_color(k.ink).bg(k.head))
                        .when(!on, |d| d.hover(|d| d.bg(k.hover)))
                        .child(field.unwrap_or_else(|| div().child(chicago(t.name))))
                        .on_click(cx.listener(move |t, _, _, cx| {
                            let i = t.list(TRAY, &id).first().cloned();
                            t.select(TRAY, &id, i, cx)
                        }))
                        .drag_over::<Card>(move |d, _, _, _| d.bg(k.go).text_color(k.on_go))
                        .on_drop(cx.listener(move |t, c: &Card, window, cx| t.dropped(c, TRAY, &id2, None, window, cx)));
                    self.list_moves(d, TRAY, &tid, &name, false, k, cx)
                })))
            })
            .when(empty, |d| d.child(div().px_3().pt_3().text_color(k.soft).child(format!("Empty. {} adds a task from anywhere, and what you tell the watch lands here.", self.key("new-inbox")))))
            .child(self.column(TRAY, &cur, 0., k, cx))
    }

    fn lists(&self, across: bool, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let col = |title: String, colour: Option<&str>, ctype: &'static str, cid: &str, cx: &mut Context<Self>| {
            let n = self.list(ctype, cid).iter().filter(|i| self.b.items[*i].open()).count();
            div()
                .map(|d| if across { d.w(px(224.)).h_full() } else { d.w_full().h(px((n as f32 * 44. + 80.).min(320.))) })
                .flex_none()
                .bg(k.paper)
                .border_1()
                .border_color(k.rule)
                .flex()
                .flex_col()
                .child(div().h(px(3.)).w_full().flex_none().bg(colour.map_or(k.faint, |c| k.solid(c).0)))
                .child({
                    let field = if ctype == LIST { self.list_field(LIST, cid, false, k) } else { None };
                    let naming = field.is_some();
                    let d = div().id(SharedString::from(format!("lh-{ctype}{cid}"))).h(px(26.)).px_2().flex_none().flex().gap_2().items_center().bg(colour.and_then(|c| k.tint(c)).unwrap_or(k.hover)).child(field.unwrap_or_else(|| div().min_w_0().truncate().child(chicago(title.clone())))).child(div().text_size(px(12.)).text_color(k.soft).child(if n > 0 && !naming { n.to_string() } else { String::new() }));
                    if ctype != LIST {
                        // Important stays put, so a list dropped on it becomes the first after it.
                        d.drag_over::<ListDrag>(move |d, l, _, _| if l.0 == LIST { d.bg(k.go).text_color(k.on_go) } else { d }).on_drop(cx.listener(|t, d: &ListDrag, _, cx| {
                            if d.0 == LIST && let Some(f) = t.b.lists.first().map(|l| l.id.clone()) {
                                t.act(cx, |s| s.list_move(LIST, &d.1, &f));
                            }
                        })).on_mouse_down(MouseButton::Right, cx.listener(|t, e: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            t.list_menu(LIST, "", false, e.position, w, cx)
                        }))
                    } else if naming {
                        d
                    } else {
                        let id = cid.to_string();
                        self.list_moves(d.cursor_grab(), LIST, cid, &title, false, k, cx).on_click(cx.listener(move |t, e: &ClickEvent, w, cx| if e.click_count() > 1 {
                            t.run(&format!("l-name:{LIST}|{id}|false"), w, cx)
                        }))
                    }
                })
                .child(self.column(ctype, cid, 0., k, cx))
        };
        let mut v = vec![col("Important".into(), Some("yellow"), IMPORTANT, "", cx)];
        for l in &self.b.lists {
            let name = match &l.emoji { Some(e) if !e.is_empty() => format!("{e} {}", l.name), _ => l.name.clone() };
            v.push(col(name, l.color.as_deref(), LIST, &l.id, cx));
        }
        let field = self.list_field(LIST, "", false, k);
        let naming = field.is_some();
        let more = div()
            .id("new-list")
            .map(|d| if across { d.w(px(if naming { 224. } else { 110. })) } else { d.w_full() })
            .h(px(29.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .px_1()
            .border_1()
            .border_dashed()
            .border_color(k.faint)
            .text_color(k.soft)
            .cursor_pointer()
            .hover(|d| d.bg(k.hover).text_color(k.ink))
            .child(field.unwrap_or_else(|| div().child(chicago("+ New list"))))
            .when(!naming, |d| d.on_click(cx.listener(|t, _, w, cx| t.run("l-new:false", w, cx))));
        let at = match self.cur.ctype.as_str() {
            IMPORTANT => Some(0),
            LIST => self.b.lists.iter().position(|l| l.id == self.cur.cid).map(|i| i + 1),
            _ => None,
        };
        div().id("lists").track_scroll(&self.track("lists", at)).flex_1().min_h_0().w_full().flex().gap(px(GAP)).p(px(GAP)).map(|d| if across { d.overflow_x_scroll() } else { d.flex_col().overflow_y_scroll() }).children(v).child(more)
    }

    // ---- sidebar -----------------------------------------------------------------------------

    pub fn toggle_cat(&mut self, id: &str) {
        match self.lay.hidden.iter().position(|h| h == id) {
            Some(i) => {
                self.lay.hidden.remove(i);
            }
            None => self.lay.hidden.push(id.into()),
        }
        self.lay.save();
    }

    /// Add a category to what is being looked at, or take it out. With none picked all show.
    pub fn pick_cat(&mut self, id: &str) {
        match self.lay.picked.iter().position(|p| p == id) {
            Some(i) => {
                self.lay.picked.remove(i);
            }
            None => {
                self.lay.hidden.retain(|h| h != id);
                self.lay.picked.push(id.into());
            }
        }
        self.lay.save();
    }

    /// Show one category alone, or everything again if it already is.
    pub fn only_cat(&mut self, id: &str) {
        self.lay.picked = if self.lay.picked == [id] { vec![] } else { vec![id.into()] };
        self.lay.hidden.retain(|h| h != id);
        self.lay.save();
    }

    pub fn render_sidebar(&self, k: Ink, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for i in self.b.items.values().filter(|i| i.open() && i.is_task() && i.parent_id.is_none()) {
            *counts.entry(self.b.cat(i).map_or("none", |c| c.0)).or_default() += 1;
        }
        let head = |s: &'static str| div().px_2().pt_3().pb_1().text_color(k.soft).child(chicago(s));
        let cats = CATS.iter().map(|c| (c.0, c.1, Some(c.2), c.3)).chain([("none", "Unsorted", None, "box")]).map(|(id, name, colour, icon)| {
            let (on, picked) = (self.lay.shows(id), self.lay.picked.iter().any(|p| p == id));
            div()
                .id(id)
                .group("cat")
                .h(px(28.))
                .px_2()
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .hover(|d| d.bg(k.hover))
                .when(picked, |d| d.bg(k.hover).border_l_4().border_color(k.go))
                .when(!on, |d| d.text_color(k.faint))
                .child(tile(icon, colour, 20., k).when(!on, |d| d.opacity(0.3)))
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(div().text_size(px(12.)).text_color(k.soft).child(counts.get(id).map(|n| n.to_string()).unwrap_or_default()))
                .child(div().id("eye").p(px(2.)).when(!self.lay.hidden.iter().any(|h| h == id), |d| d.invisible().group_hover("cat", |d| d.visible())).hover(|d| d.bg(k.rule)).child(pix(if self.lay.hidden.iter().any(|h| h == id) { "eyeoff" } else { "eye" }, 16.)).on_click(cx.listener(move |t, _, _, cx| {
                    cx.stop_propagation();
                    t.toggle_cat(id);
                    cx.notify()
                })))
                .on_click(cx.listener(move |t, _, _, cx| {
                    t.pick_cat(id);
                    cx.notify()
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |_, e: &MouseDownEvent, w, cx| NativeMenu::new().menu("Show only this", run(format!("only:{id}"))).menu("Show / hide", run(format!("show:{id}"))).show(e.position, w, cx)))
                .drag_over::<Card>(move |d, _, _, _| d.bg(k.go).text_color(k.on_go))
                .on_drop(cx.listener(move |t, c: &Card, window, cx| t.dropped(c, CAT, id, None, window, cx)))
        });
        let cats: Vec<_> = cats.collect();
        let lists: Vec<_> = self
            .b
            .lists
            .iter()
            .map(|l| {
                let (id, id2) = (l.id.clone(), l.id.clone());
                let field = self.list_field(LIST, &l.id, true, k);
                let d = div()
                    .id(SharedString::from(format!("sl-{}", l.id)))
                    .h(px(26.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .hover(|d| d.bg(k.hover))
                    .child(div().w(px(20.)).flex().justify_center().child(div().size(px(10.)).bg(l.color.as_deref().map_or(k.faint, |c| k.solid(c).0))))
                    .child(field.unwrap_or_else(|| div().flex_1().min_w_0().truncate().child(l.name.clone())))
                    .child(div().text_size(px(12.)).text_color(k.soft).child(self.b.cards(LIST, &l.id).iter().filter(|p| self.b.items[&p.item_id].open()).count().to_string()))
                    .drag_over::<Card>(move |d, _, _, _| d.bg(k.go).text_color(k.on_go))
                    .on_drop(cx.listener(move |t, c: &Card, window, cx| t.dropped(c, LIST, &id2, None, window, cx)))
                    .on_click(cx.listener(move |t, _, _, cx| {
                        t.lay.show(Panel::Lists);
                        t.lay.save();
                        let first = t.list(LIST, &id).first().cloned();
                        t.select(LIST, &id, first, cx)
                    }));
                self.list_moves(d, LIST, &l.id, &l.name, true, k, cx)
            })
            .collect();
        div()
            .w(px(self.lay.side_w))
            .h_full()
            .flex_none()
            .flex()
            .child(
                div()
                    .id("sidebar")
                    .flex_1()
                    .bg(k.panel)
                    .border_1()
                    .border_color(k.edge)
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .pb_4()
                    .when(self.lay.sifted(), |d| {
                        d.child(div().id("all").m_2().px_2().py_1().bg(k.today).text_color(black()).cursor_pointer().child(chicago(match self.lay.picked.len() { 0 => "Some are hidden. Show all".to_string(), n => format!("Showing {n}. Show all") })).on_click(cx.listener(|t, _, _, cx| {
                            t.lay.hidden.clear();
                            t.lay.picked.clear();
                            t.lay.save();
                            cx.notify()
                        })))
                    })
                    .child(head("Categories"))
                    .children(cats)
                    .child(head("Lists").flex().justify_between().child(div().id("sl-add").w(px(24.)).flex().justify_center().cursor_pointer().hover(|d| d.bg(k.go).text_color(k.on_go)).child("+").on_click(cx.listener(|t, _, w, cx| t.run("l-new:true", w, cx)))))
                    .children(lists)
                    .children(self.list_field(LIST, "", true, k).map(|f| div().px_2().h(px(26.)).flex().items_center().child(f)))
                    .children(self.render_tree(k, cx)),
            )
            .child(div().id("grip").w(px(GAP)).h_full().cursor_ew_resize().hover(|d| d.bg(k.go)).on_mouse_down(MouseButton::Left, cx.listener(|t, e: &MouseDownEvent, _, cx| {
                t.pull = Some(Pull::SideW(f32::from(e.position.x), t.lay.side_w));
                cx.notify()
            })))
            .into_any_element()
    }

    /// Specialised views, then the vault's folders. Only open folders are drawn.
    fn render_tree(&self, k: Ink, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.vault.is_none() {
            return vec![div().p_3().text_color(k.soft).child("No Obsidian vault found. Settings, General says where it looked.").into_any_element()];
        }
        let head = |s: &'static str| div().px_2().pt_3().pb_1().text_color(k.soft).child(chicago(s)).into_any_element();
        let mut v = vec![];
        if !self.pages.is_empty() {
            v.push(head("Views"));
            for p in &self.pages {
                v.push(self.tree_row(&p.0, &p.1, Some(p.2.clone()), 0, k, cx));
            }
        }
        v.push(div().id("top-folder").child(head("Notes")).drag_over::<FileDrag>(move |d, _, _, _| d.bg(k.go.opacity(0.4))).on_drop(cx.listener(|t, d: &FileDrag, w, cx| t.move_file(&d.path, "", w, cx))).into_any_element());
        let paths: Vec<&str> = self.files.iter().map(|f| f.path.as_str()).filter(|p| ["md", "canvas"].contains(&vault::ext(p).as_str())).collect();
        let mut last: Vec<&str> = vec![];
        for p in paths {
            let parts: Vec<&str> = p.split('/').collect();
            let dirs = &parts[..parts.len() - 1];
            let mut shut = false;
            for (n, d) in dirs.iter().enumerate() {
                let path = dirs[..=n].join("/");
                if !shut && last.get(..=n) != Some(&dirs[..=n]) {
                    let open = self.open_dirs.contains(&path);
                    let (p2, p3) = (path.clone(), path.clone());
                    v.push(
                        div()
                            .id(SharedString::from(format!("dir-{path}")))
                            .h(px(25.))
                            .pl(px(8. + n as f32 * 12.))
                            .pr_2()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .cursor_pointer()
                            .hover(|d| d.bg(k.hover))
                            .child(pix("folder", 16.))
                            .child(div().min_w_0().truncate().child(d.to_string()))
                            .child(div().text_color(k.faint).child(if open { "▾" } else { "▸" }))
                            .on_click(cx.listener(move |t, _, _, cx| {
                                if !t.open_dirs.remove(&p2) {
                                    t.open_dirs.insert(p2.clone());
                                }
                                cx.notify()
                            }))
                            .drag_over::<FileDrag>(move |d, _, _, _| d.bg(k.go).text_color(k.on_go))
                            .on_drop(cx.listener(move |t, d: &FileDrag, w, cx| t.move_file(&d.path, &p3, w, cx)))
                            .into_any_element(),
                    );
                }
                shut |= !self.open_dirs.contains(&path);
            }
            if !shut {
                v.push(self.tree_row(p, vault::stem(p), None, dirs.len(), k, cx));
            }
            last = dirs.to_vec();
        }
        v
    }

    fn tree_row(&self, path: &str, name: &str, icon: Option<String>, depth: usize, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let on = self.note_path() == Some(path) && self.view == View::Notes;
        let (p, p2, drag) = (path.to_string(), path.to_string(), self.n.grid.drag.clone());
        let icon = icon.unwrap_or_else(|| if path.ends_with(".canvas") { "canvas".into() } else if self.shut_note(path) { "lock".into() } else { "doc".into() });
        div()
            .id(SharedString::from(format!("f-{path}")))
            .h(px(25.))
            .pl(px(8. + depth as f32 * 12.))
            .pr_2()
            .flex()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .when(on, |d| d.bg(k.go).text_color(k.on_go))
            .when(!on, |d| d.hover(|d| d.bg(k.hover)))
            .child(pix(&icon, 16.))
            .child(div().min_w_0().truncate().child(name.to_string()))
            // ⌘ opens it beside what is there, as in a browser.
            .on_click(cx.listener(move |t, e: &ClickEvent, window, cx| if e.modifiers().platform { t.new_tab(&p, window, cx) } else { t.open_file(&p, window, cx) }))
            .on_drag(FileDrag { path: path.into(), from: None }, move |d, _, _, cx| {
                drag.set(true);
                let p = d.path.clone();
                cx.new(|_| FileGhost(p))
            })
            .on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, w, cx| t.file_menu(&p2, e.position, w, cx)))
            .into_any_element()
    }
}
