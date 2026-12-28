//! The window frame, the card, the day timeline, the lists under it and the scratchpad.

use crate::{app::{*, View}, theme::*};
use gpui_kit::{component::input::{Input, Textarea}, prelude::FluentBuilder, *};
use tdx_core::{model::*, parse::format_time, reader::blob_dir};

/// The little sheet that follows the pointer during a drag.
struct Ghost {
    title: String,
}
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = Ink::of(cx);
        div().max_w(px(240.)).px_2().py_1().bg(k.paper).border_1().border_color(k.ink).text_color(k.ink).text_size(px(13.)).truncate().child(self.title.clone())
    }
}

pub fn chicago(s: impl Into<SharedString>) -> Div {
    div().font_family(CHICAGO).text_size(px(12.)).child(s.into())
}

impl Render for Tdx {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = self.ink(cx);
        let normal = self.focus.is_focused(window);
        let slide = self.slide.and_then(|(t, d)| moook(t, d)).unwrap_or(0.);
        let main = match self.view {
            View::Board => self.render_board(k, window, cx),
            View::Kanban => self.render_kanban(k, window, cx),
            View::Matrix => self.render_matrix(k, window, cx),
            View::Shelf => self.render_shelf(k, window, cx),
        };
        div()
            .id("root")
            .key_context(if normal { "Tdx Normal" } else { "Tdx" })
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_run))
            .on_action(|_: &crate::CloseWindow, window, _| window.remove_window())
            .on_key_down(cx.listener(|t, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    t.escape(window, cx);
                }
            }))
            .on_mouse_move(cx.listener(|t, e: &MouseMoveEvent, _, cx| t.pull_move(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|t, _, _, cx| t.pull_end(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|t, _, _, cx| t.pull_end(cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(k.paper)
            .text_color(k.ink)
            .text_size(px(13.5))
            .line_height(px(18.))
            .child(self.render_top(k, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(self.show_pad, |d| d.child(self.render_pad(k, window, cx)))
                    .child(div().flex_1().min_w_0().h_full().relative().overflow_hidden().child(div().absolute().top_0().bottom_0().w_full().left(px(slide)).child(main)))
                    .when(self.show_pi, |d| d.child(self.render_pi(k, window, cx))),
            )
            .children(self.render_detail(k, window, cx))
            .children(self.render_palette(k, window, cx))
            .when(self.help, |d| d.child(self.render_help(k, cx)))
            .children(self.toast.clone().map(|(m, t)| {
                let y = moook(t, -30.).unwrap_or(0.);
                div().absolute().bottom(px(18. + y)).left_0().right_0().flex().justify_center().child(div().max_w(px(620.)).px_3().py_1p5().bg(k.ink).text_color(k.paper).child(m))
            }))
    }
}

impl Tdx {
    fn render_top(&self, k: Ink, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = |i: usize| {
            let (v, name) = VIEWS[i];
            let on = v == self.view;
            div()
                .id(name)
                .h_full()
                .px_3()
                .flex()
                .items_center()
                .cursor_pointer()
                .when(on, |d| d.bg(k.ink).text_color(k.paper))
                .when(!on, |d| d.hover(|d| d.bg(k.hover)))
                .child(chicago(name))
                .on_click(cx.listener(move |t, _, window, cx| {
                    window.focus(&t.focus, cx);
                    t.set_view(v, cx)
                }))
        };
        let run = self.b.running.as_ref().and_then(|(id, _)| self.b.item(id).map(|i| (i.title.clone(), self.b.focus_ms(id))));
        let sync = match (&self.sync_note, self.has_hub()) {
            (_, false) => String::new(),
            (Some(n), _) if n == "synced" => String::new(),
            (Some(n), _) => format!("offline: {n}"),
            _ => String::new(),
        };
        div()
            .id("top")
            .h(px(36.))
            .flex_none()
            .flex()
            .items_center()
            .border_b_1()
            .border_color(k.ink)
            .window_control_area(WindowControlArea::Drag)
            .child(div().w(px(84.)))
            .children((0..4).map(tab))
            .child(div().flex_1())
            .child(div().px_2().text_size(px(12.)).text_color(k.soft).truncate().child(sync))
            .children(run.map(|(t, ms)| {
                div()
                    .id("running")
                    .h_full()
                    .px_3()
                    .max_w(px(360.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .hover(|d| d.bg(k.hover))
                    .child(div().size(px(8.)).flex_none().bg(k.red))
                    .child(div().truncate().child(t))
                    .child(chicago(clock(ms)))
                    .on_click(cx.listener(|t, _, w, cx| {
                        if let Some(id) = t.b.running.as_ref().map(|r| r.0.clone()) {
                            t.open(&id, w, cx)
                        }
                    }))
            }))
            .child(
                div().id("cmdk").h_full().px_3().flex().items_center().cursor_pointer().hover(|d| d.bg(k.hover)).child(chicago("⌘K")).on_click(cx.listener(|t, _, w, cx| t.run("palette", w, cx))),
            )
    }

    // ---- the card -----------------------------------------------------------------------

    pub fn circle(&self, i: &Item, k: Ink, cx: &mut Context<Self>) -> impl IntoElement {
        let id = i.id.clone();
        div()
            .id(SharedString::from(format!("c-{}", i.id)))
            .mt(px(2.))
            .size(px(14.))
            .flex_none()
            .rounded_full()
            .border_1()
            .border_color(if i.open() { k.ink } else { k.faint })
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .hover(|d| d.border_2())
            .when(i.status == "done", |d| d.child(div().size(px(8.)).rounded_full().bg(k.faint)))
            .when(i.status == "wont_do", |d| d.child(div().w(px(8.)).h(px(1.)).bg(k.faint)))
            .on_click(cx.listener(move |t, _, _, cx| {
                cx.stop_propagation();
                t.toggle_done(&id, cx)
            }))
    }

    /// One row of paper. The same card in every view, so nothing has to be relearned.
    pub fn card(&self, i: &Item, ctype: &str, cid: &str, k: Ink, cx: &mut Context<Self>) -> Stateful<Div> {
        let here = self.cur.item.as_deref() == Some(&i.id) && self.cur.ctype == ctype && self.cur.cid == cid;
        let key = format!("{}|{ctype}|{cid}", i.id);
        let drop = self.born.get(&key).and_then(|t| moook(*t, -20.)).unwrap_or(0.);
        let group = SharedString::from(key.clone());
        let ink = if i.open() { k.ink } else { k.faint };
        let bg = if i.open() { self.b.color(i).and_then(|c| k.tint(&c)) } else { None };
        let drag = Card { item: i.id.clone(), ctype: ctype.into(), cid: cid.into(), title: i.title.clone(), free: false };
        let (id, id2, id3) = (i.id.clone(), i.id.clone(), i.id.clone());
        let (t1, c1) = (ctype.to_string(), cid.to_string());
        let (t2, c2) = (ctype.to_string(), cid.to_string());

        let mut meta: Vec<AnyElement> = vec![];
        let chip = |s: String, c: Hsla| div().text_size(px(11.5)).line_height(px(16.)).text_color(c).child(s).into_any_element();
        if let Some(s) = i.overdue_since.as_ref().filter(|_| i.open()) {
            meta.push(chip(format!("late · {}d", late_days(s, &self.today)), k.red));
        }
        if let Some(t) = &i.due_time {
            meta.push(chip(format_time(t), ink));
        } else if let Some(p) = &i.daypart {
            meta.push(chip(p.clone(), k.soft));
        }
        if ctype != DAY && let Some(d) = &i.due_date {
            meta.push(chip(short_date(d, &self.today), k.soft));
        }
        if let Some(d) = i.deadline.as_ref().filter(|_| i.open()) {
            let left = late_days(&self.today, d);
            meta.push(chip(format!("due {}", short_date(d, &self.today)), if left <= 1 { k.red } else { k.soft }));
        }
        let ms = self.b.focus_ms(&i.id);
        if ms >= 60_000 || i.estimate.is_some() {
            meta.push(chip(match i.estimate { Some(e) => format!("{} / {}", clock(ms), clock(e * 60_000)), None => clock(ms) }, k.soft));
        }
        for l in self.b.tags(&i.id) {
            if ctype == LIST && cid == l.id {
                continue;
            }
            let tint = l.color.as_deref().and_then(|c| k.tint(c));
            let name = match &l.emoji { Some(e) if !e.is_empty() => e.clone(), _ => format!("#{}", l.name) };
            meta.push(div().text_size(px(11.5)).line_height(px(16.)).text_color(if i.open() { k.soft } else { k.faint }).when_some(tint, |d, c| d.bg(c).px_1()).child(name).into_any_element());
        }
        if i.private {
            meta.push(chip("private".into(), k.soft));
        }
        let renaming = self.edit == Some(Edit::Rename(i.id.clone())) && here;
        let kids = self.b.children.get(&i.id).cloned().unwrap_or_default();
        let adding = self.edit == Some(Edit::Sub(i.id.clone())) && here;

        div()
            .id(SharedString::from(key))
            .group(group.clone())
            .relative()
            .top(px(drop))
            .w_full()
            .px_2()
            .py(px(4.))
            .border_b_1()
            .border_color(k.rule)
            .when_some(bg, |d, c| d.bg(c))
            .when(bg.is_none(), |d| d.hover(|d| d.bg(k.hover)))
            .when(here, |d| d.child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(k.ink)))
            .text_color(ink)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .when(i.is_task(), |d| d.child(self.circle(i, k, cx)))
                    .when(!i.is_task(), |d| d.child(div().w(px(14.)).flex_none().text_color(k.soft).child(match i.kind.as_str() { "idea" => "✦", "research" => "?", "link" => "↗", "doc" => "¶", _ => "–" })))
                    .child(if renaming {
                        div().flex_1().min_w_0().child(Input::new(&self.input).appearance(false).bordered(false).h(px(18.))).into_any_element()
                    } else {
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .items_baseline()
                            .gap_x_2()
                            .child(
                                div()
                                    .id("title")
                                    .max_w_full()
                                    .cursor_text()
                                    .child(if i.title.is_empty() { "Untitled".into() } else { i.title.clone() })
                                    .on_click(cx.listener(move |t, _, window, cx| {
                                        cx.stop_propagation();
                                        t.select(&t2, &c2, Some(id2.clone()), cx);
                                        if let Some(title) = t.b.item(&id2).map(|i| i.title.clone()) {
                                            t.begin(Edit::Rename(id2.clone()), &title, window, cx);
                                        }
                                    })),
                            )
                            .when(!i.body.is_empty(), |d| d.child(div().text_size(px(11.)).text_color(k.faint).child("≡")))
                            .children(meta)
                            .into_any_element()
                    })
                    .child(
                        // Tag without opening the task.
                        div()
                            .id("plus")
                            .flex_none()
                            .w(px(18.))
                            .text_center()
                            .cursor_pointer()
                            .text_color(k.ink)
                            .when(!here, |d| d.invisible().group_hover(group, |d| d.visible()))
                            .hover(|d| d.bg(k.ink).text_color(k.paper))
                            .child("+")
                            .on_click(cx.listener(move |t, e: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                t.open_pal(Pal::Tag(id3.clone()), Some(e.position()), window, cx);
                            })),
                    )
                    .when(i.open() && !i.badge().is_empty(), |d| d.child(div().flex_none().text_color(if i.urgent { k.red } else { k.ink }).child(i.badge()))),
            )
            .children(kids.iter().filter_map(|c| self.b.item(c)).map(|c| {
                let cid = c.id.clone();
                div().pl(px(22.)).pt(px(3.)).flex().gap_2().text_size(px(12.5)).text_color(if c.open() { ink } else { k.faint }).child(self.circle(c, k, cx)).child(
                    div().id(SharedString::from(format!("k-{cid}"))).flex_1().min_w_0().child(c.title.clone()).on_click(cx.listener(move |t, _, w, cx| {
                        cx.stop_propagation();
                        t.open(&cid, w, cx)
                    })),
                )
            }))
            .when(adding, |d| d.child(div().pl(px(44.)).pt(px(3.)).child(Input::new(&self.input).appearance(false).bordered(false).h(px(18.)))))
            .on_click(cx.listener(move |t, _, window, cx| {
                t.select(&t1, &c1, Some(id.clone()), cx);
                t.open(&id, window, cx);
            }))
            .on_drag(drag, |c, _, _, cx| cx.new(|_| Ghost { title: c.title.clone() }))
    }

    /// A column of cards that takes drops: on a card means before it, below means last.
    pub fn column(&self, ctype: &'static str, cid: &str, k: Ink, cx: &mut Context<Self>) -> Stateful<Div> {
        let ids = self.list(ctype, cid);
        let adding = matches!(&self.edit, Some(Edit::Add { ctype: t, cid: c }) if t == ctype && c == cid);
        let here = self.cur.ctype == ctype && self.cur.cid == cid && self.cur.item.is_none();
        let (c0, c1) = (cid.to_string(), cid.to_string());
        div()
            .id(SharedString::from(format!("{ctype}:{cid}")))
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .when(here, |d| d.border_l_2().border_color(k.ink))
            .children(ids.into_iter().filter_map(|id| self.b.item(&id).cloned()).filter(|i| ctype != DAY || self.b.placed(&i.id, DAY).is_none_or(|p| p.span < 2)).map(|i| {
                let (cid, id) = (cid.to_string(), i.id.clone());
                let c = self.card(&i, ctype, &cid, k, cx);
                c.flex_none().drag_over::<Card>(move |d, _, _, _| d.border_t_2().border_color(k.ink))
                    .on_drop(cx.listener(move |t, c: &Card, window, cx| {
                        cx.stop_propagation();
                        t.dropped(c, ctype, &cid, Some(&id), window, cx)
                    }))
                    .when(ctype == DAY, |d| d.child(self.stretch_handle(&i.id, k, cx)))
            }))
            .when(adding, |d| d.child(div().flex_none().px_2().py(px(4.)).border_b_1().border_color(k.ink).child(Input::new(&self.input).appearance(false).bordered(false).h(px(18.)))))
            .child(
                // Empty paper: click to write on it.
                div().id("rest").w_full().min_h(px(44.)).flex_grow(1.).flex_shrink_0().cursor_text().on_click(cx.listener(move |t, _, window, cx| {
                    t.select(ctype, &c0, None, cx);
                    if t.edit.is_none() && c0 != "done" {
                        t.begin(Edit::Add { ctype: ctype.into(), cid: c0.clone() }, "", window, cx)
                    }
                })),
            )
            .drag_over::<Card>(move |d, _, _, _| d.bg(k.hover))
            .on_drop(cx.listener(move |t, c: &Card, window, cx| t.dropped(c, ctype, &c1, None, window, cx)))
    }

    fn dropped(&mut self, c: &Card, ctype: &str, cid: &str, before: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let float = c.free || window.modifiers().alt;
        if ctype == DAY && float {
            return self.drop_free(c, window.mouse_position(), cx);
        }
        self.drop_card(c, ctype, cid, before, cx);
        self.select(ctype, cid, Some(c.item.clone()), cx);
    }

    // ---- timeline ------------------------------------------------------------------------

    fn stretch_handle(&self, id: &str, k: Ink, cx: &mut Context<Self>) -> impl IntoElement {
        let id = id.to_string();
        div()
            .id("stretch")
            .absolute()
            .right_0()
            .top_0()
            .bottom_0()
            .w(px(5.))
            .cursor_ew_resize()
            .hover(|d| d.bg(k.ink))
            .on_mouse_down(MouseButton::Left, cx.listener(move |t, _, _, cx| {
                cx.stop_propagation();
                if let Some(p) = t.b.placed(&id, DAY) {
                    t.pull = Some(Pull::Span { item: id.clone(), day: p.cid.clone(), span: p.span });
                    cx.notify();
                }
            }))
    }

    fn pull_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let (left, sx, w) = (self.body.get().origin.x, self.scroll_x, self.day_w);
        let idx = ((f32::from(e.position.x - left) + sx) / w).floor() as i64;
        match &self.pull {
            Some(Pull::Span { day, .. }) => {
                let n = (idx - self.day_index(day) + 1).clamp(1, 60);
                if let Some(Pull::Span { span, .. }) = &mut self.pull {
                    *span = n;
                }
            }
            Some(Pull::Free { .. }) => {
                if let Some(Pull::Free { w0, h0, from, w, h, .. }) = &mut self.pull {
                    *w = (*w0 + f32::from(e.position.x - from.x)).max(60.);
                    *h = (*h0 + f32::from(e.position.y - from.y)).max(28.);
                }
            }
            Some(Pull::Lower { from, h0 }) => self.lower_h = (h0 + from - f32::from(e.position.y)).clamp(80., 700.),
            None => return,
        }
        cx.notify();
    }

    fn pull_end(&mut self, cx: &mut Context<Self>) {
        match self.pull.take() {
            Some(Pull::Span { item, day, span }) => {
                self.act(cx, |s| s.set_span(&item, &day, span));
            }
            Some(Pull::Free { item, day, w, h, .. }) => {
                if let Some(p) = self.b.placed(&item, DAY).cloned() {
                    self.act(cx, |s| s.set_free(&item, &day, Some((p.x, p.y, w as f64, h as f64))));
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn drop_free(&mut self, c: &Card, at: Point<Pixels>, cx: &mut Context<Self>) {
        let b = self.body.get();
        let x = f32::from(at.x - b.origin.x) + self.scroll_x - if c.free { f32::from(self.grab_at.x) } else { 20. };
        let y = (f32::from(at.y - b.origin.y) - if c.free { f32::from(self.grab_at.y) } else { 10. }).max(0.);
        let i = (x / self.day_w).floor() as i64;
        let day = self.day_at(i);
        let old = self.b.placed(&c.item, DAY).cloned().unwrap_or_default();
        let r = ((x - i as f32 * self.day_w) as f64, y as f64, if old.w > 0. { old.w } else { 190. }, if old.h > 0. { old.h } else { 80. });
        let from = (c.ctype.clone(), c.cid.clone());
        self.act(cx, |s| {
            s.batch("move", |s| {
                s.drop_on(&c.item, Some((from.0.as_str(), from.1.as_str())).filter(|f| [DAY, LIST, TRAY, IMPORTANT].contains(&f.0)), (DAY, &day), None)?;
                s.set_span(&c.item, &day, 1)?;
                s.set_free(&c.item, &day, Some(r))
            })
        });
        self.select(DAY, &day, Some(c.item.clone()), cx);
    }

    /// Rows for stretched cards, packed so none overlap.
    fn lanes(&self, from: i64, to: i64) -> Vec<(usize, i64, i64, String)> {
        let mut bars: Vec<(i64, i64, String)> = self
            .b
            .places
            .iter()
            .filter(|p| p.ctype == DAY && !p.free)
            .filter_map(|p| {
                let mut n = p.span;
                if let Some(Pull::Span { item, span, .. }) = &self.pull && *item == p.item_id {
                    n = *span;
                }
                (n > 1).then(|| (self.day_index(&p.cid), n, p.item_id.clone()))
            })
            .filter(|(s, n, _)| *s <= to && s + n > from)
            .collect();
        bars.sort();
        let mut ends: Vec<i64> = vec![];
        bars.into_iter()
            .map(|(s, n, id)| {
                let lane = ends.iter().position(|e| *e <= s).unwrap_or_else(|| {
                    ends.push(0);
                    ends.len() - 1
                });
                ends[lane] = s + n;
                (lane, s, n, id)
            })
            .collect()
    }

    pub fn render_board(&mut self, k: Ink, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let w = self.day_w;
        let sx = self.scroll_x - self.glide.and_then(|(t, d)| moook(t, d)).unwrap_or(0.);
        let width = f32::from(window.viewport_size().width);
        let (first, last) = ((sx / w).floor() as i64, ((sx + width) / w).ceil() as i64);
        let bars = self.lanes(first, last);
        let rows = bars.iter().map(|b| b.0 + 1).max().unwrap_or(0);
        const LANE: f32 = 26.;
        const HEAD: f32 = 32.;
        let body = self.body.clone();
        let frees: Vec<Placement> = self.b.places.iter().filter(|p| p.ctype == DAY && p.free).filter(|p| (first - 3..=last).contains(&self.day_index(&p.cid))).cloned().collect();

        let days = (first..=last).map(|i| {
            let d = self.day_at(i);
            let date: chrono::NaiveDate = d.parse().unwrap_or_default();
            let is = i == 0;
            div()
                .absolute()
                .left(px(i as f32 * w - sx))
                .top_0()
                .bottom_0()
                .w(px(w))
                .border_r_1()
                .border_color(k.rule)
                .flex()
                .flex_col()
                .child(
                    div().h(px(HEAD)).px_2().pt_2().flex_none().flex().items_baseline().gap_2().border_b_1().border_color(if is { k.ink } else { k.rule }).when(is, |d| d.border_b_2())
                        .child(chicago(date.format("%A").to_string()).text_size(px(13.)).text_color(if i < 0 { k.faint } else { k.ink }))
                        .child(div().text_size(px(12.)).text_color(k.soft).child(date.format("%-d %b").to_string())),
                )
                .child(div().h(px(if rows > 0 { rows as f32 * LANE + 3. } else { 0. })).flex_none())
                .child(self.column(DAY, &d, k, cx).when(date.format("%u").to_string().parse::<u8>().unwrap_or(1) > 5, |x| x.bg(k.hover.opacity(0.45))))
        });
        let days: Vec<_> = days.collect();

        let bars: Vec<_> = bars
            .into_iter()
            .filter_map(|(lane, start, n, id)| {
                let i = self.b.item(&id)?.clone();
                let day = self.day_at(start);
                let here = self.cur.item.as_deref() == Some(&id) && self.cur.ctype == DAY;
                let bg = self.b.color(&i).and_then(|c| k.tint(&c)).unwrap_or(k.hover);
                let left = start as f32 * w - sx + 3.;
                // Keep the title on screen while its card starts off to the left.
                let inset = (-left).clamp(0., n as f32 * w - 80.);
                let (id1, day1) = (id.clone(), day.clone());
                let drag = Card { item: id.clone(), ctype: DAY.into(), cid: day.clone(), title: i.title.clone(), free: false };
                Some(
                    div()
                        .id(SharedString::from(format!("bar-{id}")))
                        .absolute()
                        .top(px(HEAD + 2. + lane as f32 * LANE))
                        .left(px(left))
                        .w(px(n as f32 * w - 6.))
                        .h(px(LANE - 3.))
                        .px_2()
                        .pl(px(8. + inset))
                        .flex()
                        .items_center()
                        .gap_2()
                        .bg(bg)
                        .border_1()
                        .border_color(if here { k.ink } else { k.faint })
                        .text_color(if i.open() { k.ink } else { k.faint })
                        .child(self.circle(&i, k, cx))
                        .child(div().truncate().child(i.title.clone()))
                        .child(div().text_size(px(11.5)).text_color(k.soft).flex_none().child(format!("{n}d")))
                        .child(self.stretch_handle(&id, k, cx))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |t, e: &MouseDownEvent, _, _| {
                            let x = f32::from(e.position.x - t.body.get().origin.x) + t.scroll_x;
                            t.grab_day = (x / t.day_w).floor() as i64 - start;
                        }))
                        .on_click(cx.listener(move |t, _, window, cx| {
                            t.select(DAY, &day1, Some(id1.clone()), cx);
                            t.open(&id1, window, cx)
                        }))
                        .on_drag(drag, |c, _, _, cx| cx.new(|_| Ghost { title: c.title.clone() })),
                )
            })
            .collect();

        let frees: Vec<_> = frees.into_iter().filter_map(|p| self.free_card(&p, sx, k, cx)).collect();
        let timeline = div()
            .id("timeline")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(canvas(move |b, _, _| body.set(b), |_, _, _, _| {}).absolute().size_full())
            .on_scroll(cx.listener(|t, e: &ScrollEvent, _, cx| {
                let d = e.delta.pixel_delta(px(18.));
                // Shift+wheel arrives as horizontal already; plain vertical belongs to the column.
                if d.x.abs() > d.y.abs() {
                    t.scroll_x -= f32::from(d.x);
                    t.glide = None;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|t, f: &ExternalPaths, window, cx| {
                let (at, b) = (window.mouse_position(), t.body.get());
                let x = f32::from(at.x - b.origin.x) + t.scroll_x;
                let i = (x / t.day_w).floor();
                let day = t.day_at(i as i64);
                t.add_files(f.paths().to_vec(), &day, x - i * t.day_w, f32::from(at.y - b.origin.y), cx)
            }))
            .children(days)
            .children(bars)
            .children(frees);

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(timeline)
            .when(self.show_lower, |d| {
                d.child(
                    div().id("split").h(px(5.)).flex_none().w_full().border_t_1().border_color(k.ink).cursor_ns_resize().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|t, e: &MouseDownEvent, _, _| t.pull = Some(Pull::Lower { from: f32::from(e.position.y), h0: t.lower_h })),
                    ),
                )
                .child(self.render_lower(k, cx))
            })
            .into_any_element()
    }

    fn free_card(&self, p: &Placement, sx: f32, k: Ink, cx: &mut Context<Self>) -> Option<AnyElement> {
        let i = self.b.item(&p.item_id)?.clone();
        let (mut w, mut h) = (p.w as f32, p.h as f32);
        if let Some(Pull::Free { item, w: pw, h: ph, .. }) = &self.pull && *item == p.item_id {
            (w, h) = (*pw, *ph);
        }
        let here = self.cur.item.as_deref() == Some(&i.id) && self.cur.ctype == DAY;
        let left = self.day_index(&p.cid) as f32 * self.day_w - sx + p.x as f32;
        let (id, day, id2, day2) = (i.id.clone(), p.cid.clone(), i.id.clone(), p.cid.clone());
        let drag = Card { item: i.id.clone(), ctype: DAY.into(), cid: p.cid.clone(), title: i.title.clone(), free: true };
        let bg = self.b.color(&i).and_then(|c| k.tint(&c)).unwrap_or(k.paper);
        Some(
            div()
                .id(SharedString::from(format!("free-{}", i.id)))
                .occlude()
                .absolute()
                .left(px(left))
                .top(px(p.y as f32))
                .w(px(w))
                .h(px(h))
                .overflow_hidden()
                .bg(bg)
                .border_1()
                .border_color(if here { k.ink } else { k.faint })
                .when(here, |d| d.border_2())
                .text_color(if i.open() { k.ink } else { k.faint })
                .child(match &i.image {
                    Some(n) => img(blob_dir().join(n)).size_full().object_fit(ObjectFit::Cover).into_any_element(),
                    None => div().p_2().flex().gap_2().when(i.is_task(), |d| d.child(self.circle(&i, k, cx))).child(div().flex_1().min_w_0().child(i.title.clone())).into_any_element(),
                })
                .on_mouse_down(MouseButton::Left, cx.listener(move |t, e: &MouseDownEvent, _, _| {
                    let b = t.body.get();
                    if let Some(p) = t.b.placed(&id, DAY) {
                        let left = t.day_index(&p.cid) as f32 * t.day_w - t.scroll_x + p.x as f32;
                        t.grab_at = point(e.position.x - b.origin.x - px(left), e.position.y - b.origin.y - px(p.y as f32));
                    }
                }))
                .on_click(cx.listener(move |t, e: &ClickEvent, window, cx| {
                    t.select(DAY, &day, Some(id2.clone()), cx);
                    window.focus(&t.focus, cx);
                    if e.click_count() > 1 {
                        t.open(&id2, window, cx)
                    }
                }))
                // This card hides the board from the mouse, so it has to pass resizing on itself.
                .on_mouse_move(cx.listener(|t, e: &MouseMoveEvent, _, cx| t.pull_move(e, cx)))
                .on_mouse_up(MouseButton::Left, cx.listener(|t, _, _, cx| t.pull_end(cx)))
                .on_drag(drag, |c, _, _, cx| cx.new(|_| Ghost { title: c.title.clone() }))
                .child({
                    let id = i.id.clone();
                    div().id("size").absolute().right_0().bottom_0().size(px(12.)).cursor_nwse_resize().hover(|d| d.bg(k.ink)).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |t, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            t.pull = Some(Pull::Free { item: id.clone(), day: day2.clone(), w0: w, h0: h, from: e.position, w, h });
                        }),
                    )
                })
                .into_any_element(),
        )
    }

    // ---- lists ---------------------------------------------------------------------------

    fn render_lower(&self, k: Ink, cx: &mut Context<Self>) -> impl IntoElement {
        let col = |title: String, tint: Option<Hsla>, ctype: &'static str, cid: &str, cx: &mut Context<Self>| {
            let n = self.list(ctype, cid).iter().filter(|i| self.b.items[*i].open()).count();
            div()
                .w(px(220.))
                .flex_none()
                .h_full()
                .border_r_1()
                .border_color(k.rule)
                .flex()
                .flex_col()
                .child(div().px_2().py_1().flex_none().flex().gap_2().items_baseline().border_b_1().border_color(k.rule).child(chicago(title).when_some(tint, |d, c| d.bg(c).px_1())).child(div().text_size(px(12.)).text_color(k.soft).child(if n > 0 { n.to_string() } else { String::new() })))
                .child(self.column(ctype, cid, k, cx))
        };
        let mut v = vec![col("★ Important".into(), None, IMPORTANT, "", cx)];
        for l in &self.b.lists {
            let name = match &l.emoji { Some(e) if !e.is_empty() => format!("{e} {}", l.name), _ => l.name.clone() };
            v.push(col(name, l.color.as_deref().and_then(|c| k.tint(c)), LIST, &l.id, cx));
        }
        div().id("lower").h(px(self.lower_h)).flex_none().w_full().flex().overflow_x_scroll().children(v)
    }

    // ---- scratchpad ------------------------------------------------------------------------

    fn render_pad(&self, k: Ink, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let trays: Vec<Named> = self.b.trays.iter().filter(|t| t.id == INBOX || self.b.cards(TRAY, &t.id).iter().any(|p| self.b.items[&p.item_id].open())).cloned().collect();
        let head = |s: String| div().px_2().py_1().flex_none().border_b_1().border_color(k.rule).child(chicago(s));
        let cur = if self.cur.ctype == TRAY { self.cur.cid.clone() } else { INBOX.into() };
        div()
            .w(px(272.))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(k.ink)
            .flex()
            .flex_col()
            .child(head("Scratchpad".into()))
            .child(div().h(relative(0.4)).flex_none().px_1().child(Textarea::new(&self.pad).appearance(false).bordered(false).h(relative(1.))))
            .child(
                div().flex().flex_wrap().flex_none().border_t_1().border_b_1().border_color(k.ink).children(trays.into_iter().map(|t| {
                    let on = t.id == cur;
                    let (id, id2) = (t.id.clone(), t.id.clone());
                    div()
                        .id(SharedString::from(format!("tray-{}", t.id)))
                        .px_2()
                        .py_1()
                        .cursor_pointer()
                        .when(on, |d| d.bg(k.ink).text_color(k.paper))
                        .child(chicago(t.name))
                        .on_click(cx.listener(move |t, _, _, cx| {
                            let i = t.list(TRAY, &id).first().cloned();
                            t.select(TRAY, &id, i, cx)
                        }))
                        .drag_over::<Card>(move |d, _, _, _| d.bg(k.faint))
                        .on_drop(cx.listener(move |t, c: &Card, window, cx| t.dropped(c, TRAY, &id2, None, window, cx)))
                })),
            )
            .child(self.column(TRAY, &cur, k, cx))
    }
}
