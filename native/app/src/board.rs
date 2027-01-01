//! The window frame, the card, and the day timeline.

use crate::{app::{*, View}, keys::run, layout::*, motion::{LENGTH, ms, Tap, slide}, pix::{pix, tile}, theme::*};
use gpui_kit::{component::{input::Input, native_menu::NativeMenu}, prelude::FluentBuilder, *};
use crate::zoom::{px, scaled, zoomed};
use std::hash::{DefaultHasher, Hash, Hasher};
use tdx_core::{helper::Event, model::*, parse::format_time, reader::blob_dir};

pub const HEAD: f32 = 36.;
/// The strip at a day's foot with what is finished, and the name over each part of a day.
const FOOT: f32 = 24.;
pub const PART_HEAD: f32 = 20.;
pub const PART_NAMES: [&str; 4] = ["", "Afternoon", "Evening", "Night"];
const LANE: f32 = 32.;
/// How close an edge must be to line up, and how far it must be pulled to let go.
const NEAR: f32 = 10.;
const LOOSE: f32 = 18.;

/// The card under the pointer, trailing it slightly. Over the board it draws nothing: the
/// board shows the card where it would land.
struct Ghost {
    card: Card,
    icon: String,
    colour: Option<&'static str>,
    over: std::rc::Rc<std::cell::Cell<bool>>,
    lag: Point<f32>,
    last: Point<Pixels>,
}

impl Render for Ghost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.over.get() {
            return div().into_any_element();
        }
        let k = Ink::of(cx);
        let now = window.mouse_position();
        if !cx.reduce_motion() {
            let pull = |l: f32, d: Pixels| ((l - f32::from(d)) * 0.72).clamp(-14., 14.);
            self.lag = point(pull(self.lag.x, now.x - self.last.x), pull(self.lag.y, now.y - self.last.y));
            if self.lag.x.abs() + self.lag.y.abs() > 0.4 {
                window.request_animation_frame();
            }
        }
        self.last = now;
        div()
            .pl(px(20. + self.lag.x))
            .pt(px(20. + self.lag.y))
            .child(
                div().w(px(220.)).p_2().flex().gap_2().items_center().bg(k.sheet).border_2().border_color(k.ink).text_color(k.ink).text_size(px(13.5)).child(tile(&self.icon, self.colour, 20., k)).child(div().truncate().child(self.card.title.clone())),
            )
            .into_any_element()
    }
}

/// Draws its child moved, without the layout (or `Slide`) knowing.
pub struct Nudge(pub Point<Pixels>, pub AnyElement);
impl Element for Nudge {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.1.request_layout(window, cx), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        window.with_element_offset(self.0, |w| self.1.prepaint(w, cx));
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.1.paint(window, cx);
    }
}

/// How big what is in a card is drawn: the words, the small print, the icon, and whether the
/// words go under the icon.
#[derive(Clone, Copy)]
pub struct Fit {
    pub s: f32,
    pub m: f32,
    pub icon: f32,
    pub stack: bool,
}

pub fn slot(ctype: &str, cid: &str, id: &str) -> String {
    if ctype == LIST { format!("{ctype}|{cid}|{id}") } else { format!("{ctype}|{id}") }
}

impl Render for Tdx {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.mark_place();
        self.bump = self.springing(window, cx);
        let k = self.ink(cx);
        let normal = self.focus.is_focused(window);
        // A new window size, panel or zoom moves everything; that is not a card moving.
        let mut h = DefaultHasher::new();
        let v = window.viewport_size();
        (f32::from(v.width) as i32, f32::from(v.height) as i32, self.view as u8, self.side(), self.lay.agent).hash(&mut h);
        format!("{:?}{:?}{:?}", self.lay.left, self.lay.right, self.lay.bottom).hash(&mut h);
        // On the Space only the page under the cards moves, with the cards on it.
        let still = std::mem::take(&mut self.sp.still);
        self.lay.space_split.hash(&mut h);
        for (n, z) in &self.lay.zooms {
            (n, (z * 100.) as i32).hash(&mut h);
        }
        (self.lay.parts, self.lay.parts_at.map(|x| (x * 2000.) as i32)).hash(&mut h);
        for x in [self.lay.left_w, self.lay.right_w, self.lay.bottom_h, self.lay.split, self.lay.side_w, self.lay.agent_w, self.lay.day_w] {
            (x as i32).hash(&mut h);
        }
        // The Vault has the window to itself: no panels, no agent.
        let alone = self.view == View::Vault;
        let l = &self.lay;
        let space = self.view == View::Space;
        let dock = |s| !self.docked(s).is_empty();
        let bottom = dock(Side::Bottom) && self.view != View::Notes;
        let full = [l.side_w, l.left_w, l.right_w, l.agent_w, l.bottom_h];
        // Beside the agent there may be no room for the inbox too; it comes back when the agent goes.
        let room = f32::from(v.width) - if self.side() { l.side_w } else { 0. } - l.agent_w - l.right_w;
        let open = [self.side() && !space, dock(Side::Left), dock(Side::Right) && !(l.agent && room < 520.), l.agent, bottom];
        let wide: [f32; 5] = std::array::from_fn(|i| self.door(i, if open[i] && !alone { full[i] } else { 0. }, window, cx));
        self.doors_at = Some(self.view);
        wide.map(|w| w as i32).hash(&mut h);
        let frame = h.finish();
        self.motion.borrow_mut().snap = frame != self.frame || still;
        self.frame = frame;
        if !cx.has_active_drag() {
            self.drag = None;
            self.over.set(false);
            self.panel_drag.set(false);
        }

        let shift = self.moving(self.slide, window, cx);
        let main = match self.view {
            View::Space => self.render_space(k, window, cx),
            View::Board => self.render_board(k, window, cx),
            View::Kanban => {
                let z = self.zoom_of("kanban");
                let _s = scaled(z);
                zoomed("kanban", z, self.render_kanban(k, window, cx)).into_any_element()
            },
            View::Month => {
                let z = self.zoom_of("month");
                let _s = scaled(z);
                zoomed("month", z, self.render_month(k, window, cx)).into_any_element()
            },
            View::Notes => self.render_notes(k, window, cx),
            View::Matrix => {
                let z = self.zoom_of("matrix");
                let _s = scaled(z);
                zoomed("matrix", z, self.render_matrix(k, window, cx)).into_any_element()
            },
            View::Shelf => {
                let z = self.zoom_of("shelf");
                let _s = scaled(z);
                zoomed("shelf", z, self.render_shelf(k, window, cx)).into_any_element()
            },
            View::Vault => self.render_vault(k, window, cx),
        };
        let rise = self.moving(self.toast.as_ref().map(|t| (t.1, 40.)), window, cx);
        let drop = self.panel_drag.get();
        // A panel keeps its width and slides out from under the edge it sits on.
        let slot = |i: usize, child: AnyElement| {
            let d = div().relative().flex_none().overflow_hidden().bg(k.desk);
            let c = div().absolute().child(child);
            match i {
                4 => d.w_full().h(px(wide[i])).child(c.top_0().left_0().right_0().h(px(full[i])).flex().flex_col()),
                0 | 1 => d.h_full().w(px(wide[i])).child(c.top_0().bottom_0().right_0().w(px(full[i])).flex()),
                _ => d.h_full().w(px(wide[i])).child(c.top_0().bottom_0().left_0().w(px(full[i])).flex()),
            }
        };
        div()
            .id("root")
            .key_context(if normal { "Tdx Normal" } else { "Tdx" })
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_run))
            .on_action(cx.listener(|t, _: &crate::CloseWindow, window, cx| {
                if t.close_front(window, cx) {
                    return;
                }
                t.flush(cx);
                cx.hide()
            }))
            .on_modifiers_changed(cx.listener(|t, e: &ModifiersChangedEvent, w, cx| t.held(&e.modifiers, w, cx)))
            // A shortcut was meant, not a look at them.
            .capture_key_down(cx.listener(|t, e: &KeyDownEvent, w, cx| {
                if t.switch.is_some() {
                    match e.keystroke.key.as_str() {
                        "escape" => t.switch = None,
                        "down" | "j" => t.switch_step(1, w, cx),
                        "up" | "k" => t.switch_step(-1, w, cx),
                        "enter" => t.switch_go(w, cx),
                        _ => return,
                    }
                    cx.notify();
                    return cx.stop_propagation();
                }
                t.hold += 1;
                if std::mem::take(&mut t.hints) {
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|t, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    t.escape(window, cx);
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(k.paper)
            .text_color(k.ink)
            .text_size(px(13.5))
            .line_height(px(18.))
            .child(self.render_top(k, window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .bg(k.desk)
                    .when(!alone, |d| d.p(px(GAP)))
                    .when(wide[0] > 0.5, |d| d.child(slot(0, self.render_sidebar(k, window, cx))))
                    .when(wide[1] > 0.5, |d| d.child(slot(1, self.render_dock(Side::Left, k, window, cx))))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .relative()
                            .flex()
                            .flex_col()
                            .child(div().flex_1().min_h_0().w_full().overflow_hidden().bg(k.paper).when(!alone && self.view != View::Notes, |d| d.border_1().border_color(k.edge)).when(self.view == View::Notes, |d| d.bg(k.desk)).child(Nudge(point(px(shift), px(0.)), div().size_full().child(main).into_any_element())))
                            .when(wide[4] > 0.5, |d| d.child(slot(4, self.render_dock(Side::Bottom, k, window, cx))))
                            .when(drop, |d| d.children([Side::Left, Side::Right, Side::Bottom].map(|s| self.dock_target(s, k, cx)))),
                    )
                    .when(wide[2] > 0.5, |d| d.child(slot(2, self.render_dock(Side::Right, k, window, cx))))
                    .when(wide[3] > 0.5, |d| d.child(slot(3, self.render_agent(k, window, cx)))),
            )
            .children(self.render_detail(k, window, cx))
            .children(self.render_sweep(k, window, cx))
            .children(self.render_settings(k, window, cx))
            .children(self.render_palette(k, window, cx))
            .children(self.render_switch(k, window, cx))
            .children(self.toast.clone().map(|(m, _)| {
                div().absolute().bottom(px(if self.on_canvas() || self.view == View::Space { 64. } else { 18. } - rise)).left_0().right_0().flex().justify_center().child(div().max_w(px(620.)).px_3().py_2().bg(k.bar).border_1().border_color(k.faint).text_color(white()).child(m))
            }))
            // While something is being resized the pointer belongs to it, wherever it goes.
            .when(self.pull.is_some(), |d| {
                d.child(
                    div()
                        .id("pull")
                        .absolute()
                        .size_full()
                        .occlude()
                        .map(|d| match &self.pull {
                            Some(Pull::Dock(Side::Bottom, ..) | Pull::Split(..) | Pull::Pane(_, Some(_), ..) | Pull::Free { edge: Edge::Bottom, .. } | Pull::Part(_)) => d.cursor_ns_resize(),
                            Some(Pull::Free { edge: Edge::Corner, .. } | Pull::Space { edge: false, .. }) => d.cursor_nwse_resize(),
                            _ => d.cursor_ew_resize(),
                        })
                        .on_mouse_move(cx.listener(|t, e: &MouseMoveEvent, window, cx| if e.pressed_button.is_some() { t.pull_move(e, window, cx) } else { t.pull_end(cx) }))
                        .on_mouse_up(MouseButton::Left, cx.listener(|t, _, _, cx| t.pull_end(cx)))
                        .on_mouse_up_out(MouseButton::Left, cx.listener(|t, _, _, cx| t.pull_end(cx))),
                )
            })
            // Every list has been drawn, and brought its selected row into sight if asked.
            .map(|d| {
                if self.follow.get() > 0 {
                    // A panel still sliding changes what fits, so that does not count.
                    if self.doors.iter().all(|d| d.1.is_none_or(|w| ms(w.0) > LENGTH + 40.)) {
                        self.follow.set(self.follow.get() - 1);
                    }
                    cx.on_next_frame(window, |_, _, cx| cx.notify());
                }
                d
            })
    }
}

impl Tdx {
    fn render_top(&self, k: Ink, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let wide = f32::from(window.viewport_size().width) > 1050.;
        let grey: Hsla = rgb(0xb9bdc9).into();
        let tab = |(i, v): (usize, usize)| {
            let t = &VIEWS[v];
            let on = t.view == self.view;
            let d = div()
                .id(t.name)
                .h_full()
                .px(px(11.))
                .flex()
                .items_center()
                .gap(px(7.))
                .cursor_pointer()
                .when(on, |d| d.bg(k.go).text_color(k.on_go))
                .when(!on, |d| d.text_color(grey).hover(|d| d.bg(rgb(0x2b2d34)).text_color(white())))
                .child(self.cap(&format!("view-{i}"), t.icon, k))
                .when(on || wide, |d| d.child(chicago(t.name)))
                .on_click(cx.listener(move |t, _, window, cx| t.run(&format!("view-{i}"), window, cx)));
            self.bar_drag(d, i, v, cx).on_mouse_down(MouseButton::Right, cx.listener(move |_, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                NativeMenu::new().menu(format!("Hide {}", VIEWS[v].name), run(format!("tab-hide:{}", VIEWS[v].name))).separator().menu("Tabs…", run("tabs")).show(e.position, window, cx)
            }))
        };
        // One without a tab has one for as long as it is open. The Vault does not show itself.
        let mut shown = self.shown_tabs();
        if let Some(i) = self.order().into_iter().find(|i| VIEWS[*i].view == self.view && self.view != View::Vault && !shown.contains(i)) {
            shown.push(i);
        }
        let order = self.order();
        let tabs: Vec<_> = shown.into_iter().filter_map(|v| Some((order.iter().position(|x| *x == v)?, v))).map(tab).collect();
        // The bar holds things that are dragged themselves, so only its empty parts move the window.
        let grip = |d: Div| {
            d.h_full().on_mouse_down(MouseButton::Left, |e, w, _| if e.click_count == 2 { w.titlebar_double_click() } else { w.start_window_move() })
        };
        let icon = |name: &'static str, cmd: &'static str, on: bool| {
            div().id(cmd).h_full().px(px(9.)).flex().items_center().cursor_pointer().when(on, |d| d.bg(rgb(0x3a3d46))).hover(|d| d.bg(rgb(0x2b2d34))).child(self.cap(cmd, name, k)).tooltip(self.tip(cmd)).on_click(cx.listener(move |t, _, w, cx| t.run(cmd, w, cx)))
        };
        let timer = self.b.running.as_ref().and_then(|(id, _)| self.b.item(id).map(|i| (i.title.clone(), self.b.focus_ms(id))));
        let off = self.sync_note.as_ref().filter(|n| *n != "synced").cloned();
        let quiet = self.b.quiet(&self.today).len();
        div()
            .id("top")
            .h(px(36.))
            .flex_none()
            .flex()
            .items_center()
            .bg(k.bar)
            .text_color(white())
            .child(grip(div().w(px(80.)).flex_none()))
            .child(icon("sidebar", "sidebar", self.side()))
            .children(tabs)
            .child(grip(div().flex_1()))
            .children(off.map(|n| div().id("offline").px_2().max_w(px(220.)).flex().items_center().gap_1().text_size(px(12.)).text_color(rgb(0xffdd33)).child(pix("warning", 16.)).child(div().truncate().child(format!("offline: {n}")))))
            // The sidebar says so when it is open. Closed, tasks would just look gone.
            .when(!self.lay.picked.is_empty() && !self.lay.sidebar && !matches!(self.view, View::Notes | View::Vault), |d| {
                let n = self.lay.picked.len();
                d.child(div().id("only").px_2().h(px(24.)).mr_2().flex().items_center().gap_1().cursor_pointer().bg(k.today).text_color(black()).child(pix("eye", 16.)).child(chicago(if n == 1 { "1 category. Show all".into() } else { format!("{n} categories. Show all") })).on_click(cx.listener(|t, _, _, cx| {
                    t.lay.picked.clear();
                    t.lay.save();
                    cx.notify()
                })))
            })
            .children(timer.map(|(t, ms)| {
                div()
                    .id("running")
                    .h_full()
                    .px_3()
                    .max_w(px(300.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .bg(rgb(0xc92a1d))
                    .child(pix("clock", 16.))
                    .child(div().truncate().child(t))
                    .child(chicago(clock(ms)))
                    .on_click(cx.listener(|t, _, w, cx| {
                        if let Some(id) = t.b.running.as_ref().map(|r| r.0.clone()) {
                            t.open(&id, w, cx)
                        }
                    }))
            }))
            .when(quiet > 0, |d| {
                d.child(div().id("quiet").px_2().h_full().flex().items_center().gap_1().cursor_pointer().hover(|d| d.bg(rgb(0x2b2d34))).text_color(grey).child(pix("sweep", 16.)).child(chicago(quiet.to_string())).tooltip(self.tip("sweep")).on_click(cx.listener(|t, _, w, cx| t.run("sweep", w, cx))))
            })
            .child(icon("search", "palette", false))
            .child(icon("agent", "agent", self.lay.agent))
            .child(icon("key", "help", false))
            .child(icon("settings", "settings", false))
    }

    /// A tooltip that says what a button does and its shortcut.
    pub fn tip(&self, cmd: &str) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
        let name = self.called(cmd).to_string();
        let key = self.key(cmd);
        move |w, cx| gpui_kit::component::tooltip::Tooltip::new(if key.is_empty() { name.clone() } else { format!("{name}  {key}") }).build(w, cx)
    }

    // ---- the card -----------------------------------------------------------------------

    pub fn check(&self, i: &Item, line: Hsla, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.check_at(i, 16., line, k, cx)
    }

    pub fn check_at(&self, i: &Item, z: f32, line: Hsla, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = i.id.clone();
        let doing = i.open() && self.b.running.as_ref().is_some_and(|r| r.0 == i.id);
        div()
            .id(SharedString::from(format!("c-{}", i.id)))
            .mt(px(z / 8.))
            .size(px(z))
            .flex_none()
            .border(px((z / 8.).round().max(2.)))
            .border_color(line)
            .bg(if i.open() { k.sheet } else { k.hover })
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .when(doing, |d| d.child(div().size(px(z * 0.375)).bg(rgb(0xc92a1d))))
            .when(i.open() && !doing, |d| d.hover(|d| d.bg(rgb(0x49c74b))))
            .when(i.status == "done", |d| d.border_color(k.green).child(div().size(px(z / 2.)).bg(k.green)))
            .when(i.status == "wont_do", |d| d.child(div().w(px(z / 2.)).h(px(z / 8.)).bg(k.faint)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |t, _, _, cx| {
                cx.stop_propagation();
                t.toggle_done(&id, cx)
            }))
    }

    /// (icon, colour) for an item: what it is about, else what kind of thing it is.
    pub fn face(&self, i: &Item) -> (String, Option<&'static str>) {
        let cat = self.b.cat(i);
        let kind = match i.kind.as_str() {
            "doc" => "book",
            "research" => "search",
            "idea" => "bulb",
            "note" => "note",
            "link" => "link",
            "image" => "image",
            _ => "box",
        };
        (i.icon.clone().or(cat.map(|c| c.3.into())).unwrap_or(kind.into()), cat.map(|c| c.2))
    }

    fn meta(&self, i: &Item, ctype: &str, cid: &str, on: Option<Hsla>, k: Ink) -> Vec<AnyElement> {
        self.chips(i, ctype, cid, k).into_iter().map(|(s, c)| div().text_color(on.unwrap_or(c)).child(s).into_any_element()).collect()
    }

    pub fn meta_text(&self, i: &Item, ctype: &str, cid: &str, cx: &App) -> Vec<String> {
        self.chips(i, ctype, cid, Ink::of(cx)).into_iter().map(|c| c.0).collect()
    }

    /// The small print: each piece and its colour.
    fn chips(&self, i: &Item, ctype: &str, cid: &str, k: Ink) -> Vec<(String, Hsla)> {
        let mut v = vec![];
        let chip = |s: String, c: Hsla| (s, c);
        if let Some(s) = i.overdue_since.as_ref().filter(|_| i.open()) {
            v.push(chip(format!("{}d late", late_days(s, &self.today)), k.red));
        }
        if let Some(t) = &i.due_time {
            v.push(chip(format_time(t), k.ink));
        } else if let Some(p) = &i.daypart {
            v.push(chip(p.clone(), k.soft));
        }
        if ctype != DAY && let Some(d) = &i.due_date {
            v.push(chip(short_date(d, &self.today), k.soft));
        }
        if let Some(d) = i.deadline.as_ref().filter(|_| i.open()) {
            v.push(chip(format!("due {}", short_date(d, &self.today)), if late_days(&self.today, d) <= 1 { k.red } else { k.soft }));
        }
        let ms = self.b.focus_ms(&i.id);
        if ms >= 60_000 || i.estimate.is_some() {
            v.push(chip(match i.estimate { Some(e) => format!("{} / {}", clock(ms), clock(e * 60_000)), None => clock(ms) }, k.soft));
        }
        for l in self.b.tags(&i.id) {
            if ctype != LIST || cid != l.id {
                v.push(chip(match &l.emoji { Some(e) if !e.is_empty() => format!("{e} {}", l.name), _ => format!("#{}", l.name) }, k.soft));
            }
        }
        if !i.body.is_empty() {
            v.push(chip("≡".into(), k.soft));
        }
        if i.private {
            v.push(chip("private".into(), k.soft));
        }
        v
    }

    /// One card. The same in every view, so nothing has to be relearned.
    pub fn card(&self, i: &Item, ctype: &str, cid: &str, k: Ink, cx: &mut Context<Self>) -> Stateful<Div> {
        let here = self.cur.item.as_deref() == Some(&i.id) && self.cur.ctype == ctype && self.cur.cid == cid;
        let lifted = self.drag.as_ref().is_some_and(|d| d.card.item == i.id);
        let ink = if here { k.on_go } else if i.open() { k.ink } else { k.faint };
        // Finished: one quiet line.
        let shut = !i.open();
        let bg = if here { k.go } else { self.b.color(i).filter(|_| i.open()).and_then(|c| k.tint(&c)).unwrap_or(k.sheet) };
        let (icon, colour) = self.face(i);
        let (id, id2) = (i.id.clone(), i.id.clone());
        let (t1, c1) = (ctype.to_string(), cid.to_string());
        let (t2, c2) = (ctype.to_string(), cid.to_string());
        let meta = self.meta(i, ctype, cid, here.then_some(k.on_go), k);
        let renaming = self.edit == Some(Edit::Rename(i.id.clone())) && here;
        let kids = self.b.children.get(&i.id).cloned().unwrap_or_default();
        let adding = self.edit == Some(Edit::Sub(i.id.clone())) && here;
        let field = || Input::new(&self.input).appearance(false).bordered(false).h(px(20.));

        // Pulled to a size of its own, everything in it grows to fill it.
        let high = self.size_of(i, ctype, cid);
        let fit = high.map(|h| self.fit_of(i, &self.meta_text(i, ctype, cid, cx), self.width_of(i, ctype, cid).unwrap_or(230.), h, cx)).filter(|f| f.s > 1.);
        let big = fit.is_some();
        let meta_now = if big { vec![] } else { meta };
        let corner = (!shut).then(|| self.corner(i, ctype, cid, here, k, cx));
        let inside = fit.map(|f| self.blown(i, f, self.meta(i, ctype, cid, here.then_some(k.on_go), k), here, renaming, high.unwrap_or(0.), k, cx));
        let meta = meta_now;

        self.draggable(
            div()
                .id(SharedString::from(format!("{}|{ctype}|{cid}", i.id)))
                .group("card")
                .relative()
                .w_full()
                .when(!big, |d| d.px(px(7.)).py(px(if shut { 3. } else { 6. })))
                .when_some(high, |d, h| if big { d.h(px(h)).overflow_hidden() } else { d.min_h(px(h)) })
                .when(!shut || here, |d| d.bg(bg))
                .border_1()
                .border_color(if here { k.go } else if shut { hsla(0., 0., 0., 0.) } else { k.rule })
                .when(shut && !here, |d| d.opacity(0.6).text_size(px(12.5)))
                .when(!here, |d| d.hover(|d| d.border_color(k.faint)))
                .when(lifted, |d| d.opacity(0.35))
                .text_color(ink)
                .children(inside)
                .when(!big, |d| d.child(
                    div()
                        .flex()
                        .gap(px(7.))
                        .when(i.is_task(), |d| d.child(self.check(i, if here { k.on_go } else { k.soft }, k, cx)))
                        .when(!shut, |d| d.child(tile(&icon, colour, 20., k)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(if renaming {
                                    div().bg(k.sheet).text_color(k.ink).child(field()).into_any_element()
                                } else {
                                    div()
                                        .pt(px(1.))
                                        .line_clamp(if shut { 1 } else { 4 })
                                        .font_weight(FontWeight::MEDIUM)
                                        .when(i.status == "done" || i.status == "wont_do", |d| d.line_through().font_weight(FontWeight::NORMAL))
                                        .child(if i.title.is_empty() { "Untitled".into() } else { i.title.clone() })
                                        .into_any_element()
                                })
                                .when(!meta.is_empty() && !shut, |d| d.child(div().flex().flex_wrap().gap_x(px(8.)).text_size(px(11.5)).line_height(px(16.)).children(meta))),
                        )
                        .when(i.open() && !i.badge().is_empty(), |d| d.child(div().flex_none().font_weight(FontWeight::BOLD).text_color(if here { k.on_go } else if i.urgent { k.red } else { k.ink }).child(i.badge()))),
                ))
                .children(kids.iter().filter(|_| !shut && !big).filter_map(|c| self.b.item(c)).map(|c| {
                    let cid = c.id.clone();
                    div().pl(px(23.)).pt(px(4.)).flex().gap(px(7.)).text_size(px(12.5)).text_color(if here { k.on_go } else if c.open() { k.ink } else { k.faint }).child(self.check(c, if here { k.on_go } else { k.soft }, k, cx)).child(
                        div().id(SharedString::from(format!("k-{cid}"))).flex_1().min_w_0().pt(px(1.)).child(c.title.clone()).on_click(cx.listener(move |t, e: &ClickEvent, w, cx| {
                            if e.click_count() > 1 {
                                cx.stop_propagation();
                                t.open(&cid, w, cx)
                            }
                        })),
                    )
                }))
                .when(adding, |d| d.child(div().ml(px(23.)).mt(px(4.)).bg(k.sheet).text_color(k.ink).when(big, |d| d.absolute().left_0().right(px(20.)).bottom(px(4.))).child(field())))
                .children(corner)
                .on_click(cx.listener(move |t, e: &ClickEvent, window, cx| {
                    let was = t.cur.item.as_deref() == Some(id.as_str()) && t.cur.ctype == t1 && t.cur.cid == c1;
                    window.focus(&t.focus, cx);
                    t.select(&t1, &c1, Some(id.clone()), cx);
                    if e.click_count() > 1 {
                        t.edit = None;
                        t.open(&id, window, cx)
                    } else if was && t.edit.is_none() {
                        t.run("rename", window, cx)
                    }
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    t.select(&t2, &c2, Some(id2.clone()), cx);
                    t.item_menu(e.position, window, cx)
                })),
            i,
            Card { item: i.id.clone(), ctype: ctype.into(), cid: cid.into(), title: i.title.clone(), w: 0.94, h: i.size.map_or_else(|| self.motion.borrow().seen.get(slot(ctype, cid2(ctype, cid), &i.id).as_str()).map_or(60., |b| f32::from(b.size.height) + 2.), |s| s as f32) },
        )
    }

    pub fn draggable(&self, d: Stateful<Div>, i: &Item, card: Card) -> Stateful<Div> {
        let (icon, colour) = self.face(i);
        let (grab, over) = (self.grab.clone(), self.over.clone());
        d.on_drag(card, move |c, at, window, cx| {
            grab.set(at);
            over.set(false);
            let (card, icon, over, last) = (c.clone(), icon.clone(), over.clone(), window.mouse_position());
            cx.new(|_| Ghost { card, icon, colour, over, lag: Point::default(), last })
        })
    }

    /// Everything a card can do, in a real macOS menu.
    pub fn item_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.cur.item.as_ref().and_then(|i| self.b.item(i)).cloned() else { return };
        let cat = self.b.cat(&i).map(|c| c.0);
        let mut cats = NativeMenu::new();
        for c in &CATS {
            cats = cats.menu_with_check(c.1, cat == Some(c.0), run(format!("cat:{}", c.0)));
        }
        let cats = cats.separator().menu("None", run("cat:none")).menu("Icon…", run("icon"));
        let on: Vec<String> = self.b.tags(&i.id).iter().map(|l| l.id.clone()).collect();
        let mut lists = NativeMenu::new();
        for l in &self.b.lists {
            lists = lists.menu_with_check(l.name.clone(), on.contains(&l.id), run(format!("list:{}", l.id)));
        }
        let lists = lists.separator().menu("New list…", run("tag"));
        let mut when = NativeMenu::new();
        for w in ["today", "tomorrow", "saturday", "monday", "in 1 week"] {
            when = when.menu(format!("{}{}", w[..1].to_uppercase(), &w[1..]), run(format!("when:{w}")));
        }
        let when = when.separator().menu("Pick…", run("when")).menu("Deadline…", run("deadline")).menu("Off the calendar", run("unschedule"));
        let mut stage = NativeMenu::new();
        let now = self.b.stage(&i, &self.today);
        for s in &STAGES[..4] {
            stage = stage.menu_with_check(s.1, now == s.0, run(format!("stage:{}", s.0)));
        }
        let running = self.b.running.as_ref().is_some_and(|r| r.0 == i.id);
        let mut m = NativeMenu::new().menu("Open", run("open")).menu("Rename", run("rename"));
        if i.is_task() {
            m = m.menu(if i.open() { "Done" } else { "Not done" }, run("done")).menu(if running { "Stop timer" } else { "Start timer" }, run("timer"));
        }
        m = m.separator().submenu("When", when).submenu("Category", cats).submenu("Lists", lists).submenu("Stage", stage).submenu("Size", ["Ordinary", "Big", "Huge", "Ridiculous", "Absurd"].iter().enumerate().fold(NativeMenu::new(), |m, (n, s)| m.menu(*s, run(format!("size:{n}")))).separator().menu("Bigger", run("bigger")).menu("Smaller", run("smaller")));
        m = m.menu_with_check("Urgent", i.urgent, run("urgent")).menu_with_check("Important", i.important, run("important"));
        if self.b.placed(&i.id, DAY).is_some() {
            let free = self.b.placed(&i.id, DAY).is_some_and(|p| p.free);
            m = m.separator().menu(if free { "Back into the day" } else { "Float freely" }, run("float")).menu("One day longer", run("stretch")).menu("One day shorter", run("shrink"));
        }
        m = m.separator().menu(if self.b.placed(&i.id, SPACE).is_some() { "Take off the Space" } else { "Put on the Space" }, run("space-in"));
        m = m.separator().menu("Add subtask", run("sub")).menu("Ask the agent about this", run("ask")).menu("Turn into a note", run("make-note")).menu_with_check("Private", i.private, run("private"));
        m = m.menu("Copy", run("copy")).menu("Won't do", run("wont")).menu("Delete", run("delete"));
        m.show(at, window, cx);
    }

    /// Commands that carry a value, such as `cat:buy`. True if this was one.
    pub fn run_menu(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((verb, arg)) = cmd.split_once(':') else { return false };
        let id = self.aimed();
        match verb {
            "panel" => {
                let Some((p, to)) = arg.split_once('>') else { return true };
                let Some(p) = Panel::ALL.into_iter().find(|x| x.name() == p) else { return true };
                match to {
                    "left" => self.lay.put(p, Side::Left, None),
                    "right" => self.lay.put(p, Side::Right, None),
                    "bottom" => self.lay.put(p, Side::Bottom, None),
                    _ => self.lay.hide(p),
                }
                self.lay.save();
            }
            "nothing" => {}
            "tab-hide" => self.tab_flip(arg, false, cx),
            "insort" | "ingroup" => {
                let at = if verb == "insort" { &mut self.lay.inbox_sort } else { &mut self.lay.inbox_group };
                *at = arg.into();
                self.lay.save();
            }
            "prep" | "evlink" | "evcal" | "evcals" | "evall" | "evhide" => self.event_run(verb, arg, cx),
            "show" => {
                self.toggle_cat(arg);
            }
            "only" => {
                self.only_cat(arg);
            }
            "add" => {
                let (ctype, cid) = arg.split_once('|').unwrap_or((arg, ""));
                self.select(ctype, cid, None, cx);
                self.begin(Edit::Add { ctype: ctype.into(), cid: cid.into() }, "", window, cx);
            }
            _ => {
                let Some(id) = id else {
                    self.say("Nothing selected", cx);
                    return true;
                };
                match verb {
                    "cat" => {
                        self.act(cx, |s| s.set_category(&id, Some(arg).filter(|a| *a != "none")));
                    }
                    "list" => {
                        let had = self.b.places.iter().any(|p| p.ctype == LIST && p.cid == arg && p.item_id == id);
                        self.act(cx, |s| if had { s.unplace(&id, LIST, arg) } else { s.drop_on(&id, None, (LIST, arg), None) });
                    }
                    "when" => {
                        let p = tdx_core::parse::parse(arg, now_local());
                        let d = p.date.map(|d| d.to_string());
                        self.act(cx, |s| s.schedule(&id, d.as_deref(), None, None));
                    }
                    "size" => {
                        let n: usize = arg.parse().unwrap_or(0);
                        self.resize(&id, n.checked_sub(1).and_then(|n| crate::size::STEPS.get(n)).copied(), cx);
                    }
                    "stage" => {
                        self.act(cx, |s| s.set_stage(&id, arg, None));
                    }
                    _ => return false,
                }
            }
        }
        cx.notify();
        true
    }

    /// A column of cards. Outside the board it takes drops itself: on a card means before
    /// it, below means last.
    pub fn column(&self, ctype: &'static str, cid: &str, sx: f32, k: Ink, cx: &mut Context<Self>) -> Stateful<Div> {
        self.column_in(ctype, cid, None, sx, k, cx)
    }

    /// The same, or only what is left to do in one part of a day.
    fn column_in(&self, ctype: &'static str, cid: &str, part: Option<usize>, sx: f32, k: Ink, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut ids = self.list(ctype, cid);
        if let Some(p) = part {
            ids.retain(|i| self.b.item(i).is_some_and(|i| i.open() && self.day_part(i) == p));
        }
        let mine = part.is_none_or(|p| p == self.add_part);
        let adding = mine && matches!(&self.edit, Some(Edit::Add { ctype: t, cid: c }) if t == ctype && c == cid);
        let here = mine && self.cur.ctype == ctype && self.cur.cid == cid && self.cur.item.is_none();
        let (c0, c1, c2) = (cid.to_string(), cid.to_string(), cid.to_string());
        let line = match self.drag.as_ref().and_then(|d| d.land.as_ref()) {
            Some(Land::Dock { day, before, part: p, .. }) if ctype == DAY && day == cid && part.is_none_or(|x| x == *p) => Some(before.clone()),
            _ => None,
        };
        let bar = |d: Div| d.child(div().absolute().left_0().right_0().top(px(-4.)).h(px(4.)).bg(k.go));
        let (mut rows, mut done): (Vec<AnyElement>, Vec<AnyElement>) = (vec![], vec![]);
        let (mut live, mut gone): (Vec<String>, Vec<String>) = (vec![], vec![]);
        let mut group: Option<String> = None;
        let finished = if part.is_some() { 0 } else { self.done_in(ctype, cid) };
        let fold = format!("{ctype}:{cid}");
        let fold_key = part.map_or(fold.clone(), |p| format!("{fold}#{p}"));
        let open = self.lay.done_open.contains(&fold);
        // What was placed by hand over this day. The list flows past it, so it covers nothing.
        let (mut y, mut unsure) = (self.band_top(cid, part.unwrap_or(0)) + 5. + f32::from(self.track(&fold_key, None).offset().y), false);
        let blocks = if ctype == DAY && self.view == View::Board { self.blocks(cid) } else { vec![] };
        for i in ids.into_iter().filter_map(|id| self.b.item(&id).cloned()) {
            if ctype == DAY && self.b.placed(&i.id, DAY).is_some_and(|p| p.span > 1) {
                continue;
            }
            let (cid, id) = (cid.to_string(), i.id.clone());
            let mut c = self.card(&i, ctype, &cid, k, cx).flex_none();
            if ctype == DAY {
                if self.view == View::Board {
                    c = c.child(self.stretch_handle(&i.id, k, cx));
                }
            } else {
                c = c.drag_over::<Card>(move |d, _, _, _| d.border_t_4().border_color(k.go)).on_drop(cx.listener(move |t, c: &Card, window, cx| {
                    cx.stop_propagation();
                    t.dropped(c, ctype, &cid, Some(&id), window, cx)
                }));
            }
            unsure |= i.size.is_some() && self.width_of(&i, ctype, cid2(ctype, &c2)).is_none();
            let last = finished > 0 && !i.open();
            if ctype == TRAY && !last {
                let g = self.inbox_group(&i);
                if !g.1.is_empty() && group.as_deref() != Some(g.1) {
                    // A name over each group. It counts as a row, so scrolling to a card stays right.
                    rows.push(div().flex_none().w_full().pt(px(if group.is_some() { 8. } else { 1. })).px(px(3.)).text_color(k.soft).child(chicago(g.1).text_size(px(11.))).into_any_element());
                    live.push(String::new());
                    group = Some(g.1.into());
                }
            }
            if last { &mut gone } else { &mut live }.push(i.id.clone());
            let mut skip = 0.;
            if !blocks.is_empty() && !last {
                let h = self.motion.borrow().seen.get(slot(DAY, "", &i.id).as_str()).map(|b| f32::from(b.size.height));
                unsure |= h.is_none();
                let h = h.unwrap_or(34.);
                // One being pulled stays under the hand; it moves out of the way after.
                let held = matches!(&self.pull, Some(Pull::Size { item, .. }) if *item == i.id);
                skip = if held { 0. } else { past(y, h, &blocks) };
                y += skip + h + 4.;
            }
            let c = div().w_full().flex_none().relative().mt(px(skip)).child(c).when(line == Some(Some(i.id.clone())), bar);
            let c = slide(slot(ctype, cid2(ctype, &c2), &i.id), &self.motion, point(px(sx), px(0.)), self.born.contains(&i.id), c).into_any_element();
            if last { &mut done } else { &mut rows }.push(c);
        }
        let sel = self.cur.item.as_deref().filter(|_| self.cur.ctype == ctype && self.cur.cid == cid);
        // After the open ones come the drop line, the new task's field, the empty paper and the fold.
        let field = rows.len() + (line == Some(None)) as usize;
        // What is written now will be the newest, so it is written where that goes.
        let above = adding && ctype == TRAY && self.lay.inbox_sort == "new" && self.lay.inbox_group.is_empty();
        let pen = |d: Stateful<Div>| d.child(div().flex_none().px_2().py(px(6.)).bg(k.sheet).border_2().border_color(k.go).child(Input::new(&self.input).appearance(false).bordered(false).h(px(20.))));
        let at = if above { Some(0) } else if adding { Some(field) } else { sel.and_then(|s| live.iter().position(|i| i == s).or_else(|| gone.iter().position(|i| i == s).map(|i| field + 2 + i))) };
        if unsure {
            // Heights are known once drawn, so draw once more.
            cx.spawn(async move |t, cx| t.update(cx, |_, cx| cx.notify()).ok()).detach();
        }
        div()
            .id(SharedString::from(fold_key.clone()))
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.track(&fold_key, at))
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(5.))
            .when(here, |d| d.border_1().border_color(k.go))
            .when(above, pen)
            .children(rows)
            .when(line == Some(None), |d| d.child(div().flex_none().h(px(4.)).w_full().bg(k.go)))
            .when(adding && !above, pen)
            .child(
                // Empty paper: click to write on it, right-click for more.
                div()
                    .id("rest")
                    .w_full()
                    .min_h(px(if finished > 0 || part.is_some() { 14. } else { 44. }))
                    .flex_grow(1.)
                    .flex_shrink_0()
                    .cursor_text()
                    .on_click(cx.listener(move |t, _, window, cx| {
                        t.add_part = part.unwrap_or(0);
                        t.select(ctype, &c0, None, cx);
                        if t.edit.is_none() && c0 != "done" {
                            t.begin(Edit::Add { ctype: ctype.into(), cid: c0.clone() }, "", window, cx)
                        }
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        t.add_part = part.unwrap_or(0);
                        let mut m = NativeMenu::new().menu("New task here", run(format!("add:{ctype}|{c1}"))).menu("Paste", run("paste")).separator();
                        if t.view == View::Board {
                            m = m.menu("Wider days", run("zoom-in")).menu("Narrower days", run("zoom-out")).menu("Go to today", run("today")).menu(if t.lay.parts { "Whole days" } else { "Afternoon, evening and night" }, run("toggle-parts")).separator();
                        }
                        m.menu(if t.lay.done { "Hide finished tasks" } else { "Show finished tasks" }, run("toggle-done")).menu("Settings…", run("settings")).show(e.position, window, cx);
                    })),
            )
            // What is finished waits at the very bottom, folded until asked for.
            .when(finished > 0, |d| {
                d.child(
                    div()
                        .id("fold")
                        .w_full()
                        .flex_none()
                        .h(px(24.))
                        .px(px(7.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .border_t_1()
                        .border_color(k.rule)
                        .text_color(k.faint)
                        .cursor_pointer()
                        .hover(|d| d.text_color(k.ink).bg(k.hover))
                        .child(div().w(px(10.)).text_size(px(15.)).child(if open { "▾" } else { "▸" }))
                        .child(chicago(format!("Done {finished}")).text_size(px(11.)))
                        .on_click(cx.listener(move |t, _, _, cx| {
                            t.lay.flip_done(&fold);
                            cx.notify()
                        })),
                )
                .children(done)
            })
            .when(ctype != DAY, |d| {
                d.drag_over::<Card>(move |d, _, _, _| d.bg(k.hover)).on_drop(cx.listener(move |t, c: &Card, window, cx| t.dropped(c, ctype, &c2, None, window, cx)))
            })
    }

    /// For cards with a place of their own: switched on, and not finished when those are hidden.
    fn drawn(&self, id: &str) -> bool {
        self.lit(id) && (self.lay.done || self.b.item(id).is_none_or(|i| i.open()))
    }

    // ---- the parts of a day ------------------------------------------------------------------

    /// Which part of the day an item is in: 0 is the morning, or any time.
    pub fn day_part(&self, i: &Item) -> usize {
        if self.lay.parts { part_of(i.due_time.as_deref(), i.daypart.as_deref()) } else { 0 }
    }

    /// Where the afternoon, evening and night begin, and where the night ends, down the board.
    fn cuts(&self) -> [f32; 4] {
        let h = f32::from(self.body.get().size.height).max(300.);
        let mut low = HEAD + self.lane_h + 70.;
        let mut c = [0.; 4];
        for (n, at) in self.lay.parts_at.iter().enumerate() {
            c[n] = (h * at).max(low);
            low = c[n] + PART_HEAD + 30.;
        }
        c[3] = h - FOOT;
        c
    }

    /// The part of the day at this height on the board.
    pub fn part_at(&self, y: f32) -> usize {
        if self.lay.parts { self.cuts()[..3].iter().filter(|c| y >= **c).count() } else { 0 }
    }

    /// Where a day's tasks start in one of its parts.
    fn band_top(&self, day: &str, part: usize) -> f32 {
        if part == 0 { HEAD + self.above(day) } else { self.cuts()[part - 1] + PART_HEAD }
    }

    /// What a card let go at this height remembers: how far into its part of the day, so it
    /// keeps its place there when the lines move.
    pub fn rest_at(&self, part: usize, y: f32) -> f32 {
        if part == 0 { y } else { (y - self.cuts()[part - 1]).max(PART_HEAD) }
    }

    /// Where a card placed by hand is drawn. It never leaves the part it belongs to.
    fn top_at(&self, p: &Placement) -> f32 {
        match self.b.item(&p.item_id).map_or(0, |i| self.day_part(i)) {
            0 => (p.y as f32).max(HEAD + 2.),
            n => { let c = self.cuts(); (c[n - 1] + p.y as f32).clamp(c[n - 1] + PART_HEAD, (c[n] - 26.).max(c[n - 1] + PART_HEAD)) }
        }
    }

    /// A day in its four parts, and what is finished at its foot.
    fn day_parts(&self, day: &str, today: bool, sx: f32, k: Ink, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = self.cuts();
        let now = part_of(Some(&now_local().format("%H:%M").to_string()), None);
        let near = match self.drag.as_ref().and_then(|d| d.land.as_ref()) {
            Some(Land::Dock { day: d, part, .. }) if d == day => Some(*part),
            Some(Land::Free { x, y, w, .. }) if self.day_at(cover(*x as f64, *w as f64).0) == day => Some(self.part_at(*y + 14.)),
            _ => None,
        };
        let mut v: Vec<AnyElement> = (0..4)
            .map(|n| {
                let (top, end) = (if n == 0 { HEAD + self.above(day) } else { c[n - 1] }, if n == 3 { c[3] } else { c[n] });
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(top))
                    .h(px((end - top).max(20.)))
                    .flex()
                    .flex_col()
                    .when(near == Some(n), |d| d.bg(k.go.opacity(0.16)))
                    .when(n > 0, |d| {
                        let is = today && now == n;
                        d.child(
                            div()
                                .id(SharedString::from(format!("part-{day}-{n}")))
                                .h(px(PART_HEAD))
                                .flex_none()
                                .w_full()
                                .px(px(7.))
                                .flex()
                                .items_center()
                                .border_t_1()
                                .border_color(if near == Some(n) { k.go } else { k.faint })
                                .text_color(k.soft)
                                .when(is, |d| d.bg(k.today).text_color(black()))
                                .cursor_ns_resize()
                                .child(chicago(PART_NAMES[n]).text_size(px(11.)))
                                .on_mouse_down(MouseButton::Left, cx.listener(move |t, _, _, cx| {
                                    cx.stop_propagation();
                                    t.pull = Some(Pull::Part(n));
                                    cx.notify()
                                })),
                        )
                    })
                    .child(self.column_in(DAY, day, Some(n), sx, k, cx))
                    .into_any_element()
            })
            .collect();
        let finished = self.done_in(DAY, day);
        if finished > 0 {
            let fold = format!("{DAY}:{day}");
            let open = self.lay.done_open.contains(&fold);
            let gone: Vec<AnyElement> = if open { self.list(DAY, day).iter().filter_map(|i| self.b.item(i)).filter(|i| !i.open()).cloned().collect::<Vec<_>>().iter().map(|i| self.card(i, DAY, day, k, cx).flex_none().into_any_element()).collect() } else { vec![] };
            v.push(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .occlude()
                    .bg(k.paper)
                    .border_t_1()
                    .border_color(if open { k.edge } else { k.rule })
                    .child(
                        div().id("fold").h(px(FOOT - 1.)).px(px(7.)).flex().items_center().gap(px(6.)).text_color(k.faint).cursor_pointer().hover(|d| d.text_color(k.ink).bg(k.hover)).child(div().w(px(10.)).text_size(px(15.)).child(if open { "▾" } else { "▸" })).child(chicago(format!("Done {finished}")).text_size(px(11.))).on_click(cx.listener(move |t, _, _, cx| {
                            t.lay.flip_done(&fold);
                            cx.notify()
                        })),
                    )
                    .when(open, |d| d.child(div().id("gone").max_h(px(260.)).overflow_y_scroll().flex().flex_col().gap(px(2.)).p(px(5.)).children(gone)))
                    .into_any_element(),
            );
        }
        v
    }

    /// Top and bottom of the cards placed by hand that reach into a day, highest first.
    fn blocks(&self, day: &str) -> Vec<(f32, f32)> {
        let (w, at) = (self.lay.day_w, self.day_index(day) as f32);
        let held = self.drag.as_ref().map(|d| d.card.item.as_str());
        let mut v: Vec<(f32, f32)> = self
            .b
            .places
            .iter()
            .filter(|p| p.ctype == DAY && p.free && held != Some(&p.item_id) && self.drawn(&p.item_id))
            .filter_map(|p| {
                let l = (self.day_index(&p.cid) as f32 + p.x as f32 - at) * w;
                // A sliver over the edge of the day is not in the way.
                (l.max(5.) + 14. < (l + p.w as f32 * w).min(w - 5.)).then(|| { let y = self.top_at(p); (y, y + self.height(p) as f32) })
            })
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    }

    /// Dropped on a list or column: it springs from the hand into its place.
    pub fn dropped(&mut self, c: &Card, ctype: &str, cid: &str, before: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.motion.borrow_mut().put(&slot(ctype, cid, &c.item), window.mouse_position() - self.grab.get());
        self.drop_card(c, ctype, cid, before, cx);
        self.tap(Tap::Land);
        if ctype != CAT {
            self.select(ctype, cid, Some(c.item.clone()), cx);
        }
    }

    // ---- moving things on the board --------------------------------------------------------

    /// Where the dragged card would land with the pointer here, and what it lines up with.
    fn aim(&mut self, at: Point<Pixels>, exact: bool, cx: &mut Context<Self>) {
        let b = self.body.get();
        let over = b.contains(&at);
        self.over.set(over);
        let Some(d) = &self.drag else { return };
        let was = d.land.clone();
        let c = d.card.clone();
        let land = over.then(|| {
            let (w, sx) = (self.lay.day_w, self.scroll_x);
            let day = self.day_at(((f32::from(at.x - b.origin.x) + sx) / w).floor() as i64);
            let py = f32::from(at.y);
            // The day's own rows, as they are on screen.
            let m = self.motion.borrow();
            let part = self.part_at(py - f32::from(b.origin.y));
            let rows: Vec<(String, Bounds<Pixels>)> = self
                .list(DAY, &day)
                .into_iter()
                .filter(|i| !self.lay.parts || self.b.item(i).is_some_and(|i| i.open() && self.day_part(i) == part))
                .filter(|i| *i != c.item && self.b.placed(i, DAY).is_none_or(|p| p.span < 2 && !p.free))
                .filter_map(|i| m.seen.get(slot(DAY, "", &i).as_str()).map(|r| (i, *r)))
                .collect();
            let top = f32::from(b.origin.y) + self.band_top(&day, part);
            let end = rows.iter().map(|r| f32::from(r.1.bottom())).fold(top, f32::max);
            // Among a day's tasks it joins them; below them it stays wherever it is let go.
            if !exact && py < end + 26. {
                let before = rows.iter().find(|r| py < f32::from(r.1.center().y)).map(|r| r.0.clone());
                return Land::Dock { day, part, before, y: end };
            }
            let g = self.grab.get();
            let (cw, ch) = (c.w * w, c.h);
            let mut x = f32::from(at.x - b.origin.x) + sx - f32::from(g.x).min(cw - 12.);
            let mut y = f32::from(at.y - b.origin.y) - f32::from(g.y).min(ch - 8.);
            let mut lines = (None, None);
            if !exact {
                let (ox, oy) = match &was {
                    Some(Land::Free { lines, .. }) => *lines,
                    _ => (None, None),
                };
                let first = (x / w).floor();
                let mut xs: Vec<(f32, f32)> = (-1..=((cw / w).ceil() as i32 + 1)).flat_map(|n| [(w * (first + n as f32), 5.), (w * (first + n as f32), -cw - 5.)]).collect();
                let mut ys = vec![(end - f32::from(b.origin.y) + 4., 0.)];
                for p in self.b.places.iter().filter(|p| p.ctype == DAY && p.free && p.item_id != c.item) {
                    let l = (self.day_index(&p.cid) as f32 + p.x as f32) * w;
                    let r = l + p.w as f32 * w;
                    if r > x - w && l < x + cw + w {
                        xs.extend([(l, 0.), (r, -cw), (r, 6.), (l, -cw - 6.)]);
                        let (t, e) = (self.top_at(p), self.top_at(p) + p.h as f32);
                        ys.extend([(t, 0.), (e, 6.), (e, -ch)]);
                    }
                }
                // The nearest line wins; one already held keeps hold a little longer.
                let pick = |v: &[(f32, f32)], at: f32, held: Option<f32>| {
                    v.iter().map(|(l, o)| (*l, l + o, (l + o - at).abs())).filter(|(l, _, d)| *d < if held == Some(*l) { LOOSE } else { NEAR }).min_by(|a, b| a.2.total_cmp(&b.2))
                };
                if let Some((l, to, _)) = pick(&xs, x, ox) {
                    (x, lines.0) = (to, Some(l));
                }
                if let Some((l, to, _)) = pick(&ys, y, oy) {
                    (y, lines.1) = (to, Some(l));
                }
            }
            let y = y.clamp(HEAD + 2., (f32::from(b.size.height) - 30.).max(HEAD + 2.));
            // It belongs to the part of the day its top is in, and starts under that name.
            let y = match self.part_at(y + 14.) { 0 => y, n => y.max(self.cuts()[n - 1] + PART_HEAD) };
            Land::Free { x: x / w, y, w: c.w, h: ch, lines }
        });
        let new = match (&was, &land) {
            (Some(Land::Free { lines: a, .. }), Some(Land::Free { lines: b, .. })) => (b.0.is_some() && a.0 != b.0) || (b.1.is_some() && a.1 != b.1),
            (Some(Land::Dock { day: a, before: x, part: p, .. }), Some(Land::Dock { day: b, before: y, part: q, .. })) => a != b || x != y || p != q,
            (_, None) => false,
            _ => true,
        };
        if new {
            self.tap(Tap::Snap);
        }
        if was != land {
            if let Some(d) = &mut self.drag {
                d.land = land;
            }
            cx.notify();
        }
    }

    fn land(&mut self, c: &Card, window: &mut Window, cx: &mut Context<Self>) {
        self.drag.get_or_insert(Drag { card: c.clone(), land: None });
        self.aim(window.mouse_position(), window.modifiers().platform, cx);
        let Some(l) = self.drag.take().and_then(|d| d.land) else { return };
        self.over.set(false);
        self.tap(Tap::Land);
        let from = [DAY, LIST, IMPORTANT, TRAY].contains(&c.ctype.as_str()).then_some((c.ctype.clone(), c.cid.clone()));
        match l {
            Land::Dock { day, before, part, .. } => {
                self.motion.borrow_mut().put(&slot(DAY, "", &c.item), window.mouse_position() - self.grab.get() + point(px(self.scroll_x), px(0.)));
                let from = (c.ctype == DAY).then_some((DAY, c.cid.as_str()));
                if self.lay.parts && (c.ctype == DAY || c.ctype == CAT) {
                    self.act(cx, |s| {
                        s.batch("move", |s| {
                            s.drop_on(&c.item, from, (DAY, &day), before.as_deref())?;
                            s.set_part(&c.item, part)
                        })
                    });
                } else {
                    self.drop_card(c, DAY, &day, before.as_deref(), cx);
                    if self.lay.parts {
                        self.act(cx, |s| s.set_part(&c.item, part));
                    }
                }
                self.select(DAY, &day, Some(c.item.clone()), cx);
            }
            Land::Free { x, y, w, h, .. } => {
                // It is already where it belongs, so it only settles.
                let at = self.body.get().origin + point(px(x * self.lay.day_w), px(y - 7.));
                self.motion.borrow_mut().put(&format!("free|{}", c.item), at);
                let today = self.today.clone();
                let part = self.lay.parts.then(|| self.part_at(y + 14.));
                let y = self.rest_at(part.unwrap_or(0), y);
                let day = self.act(cx, |s| {
                    s.batch("move", |s| {
                        let day = s.float(&c.item, from.as_ref().map(|f| (f.0.as_str(), f.1.as_str())), &today, (x as f64, y as f64, w as f64, h as f64))?;
                        part.map_or(Ok(()), |p| s.set_part(&c.item, p))?;
                        Ok(day)
                    })
                });
                if let Some(d) = day {
                    self.select(DAY, &d, Some(c.item.clone()), cx);
                }
            }
        }
        cx.notify();
    }

    fn stretch_handle(&self, id: &str, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = id.to_string();
        div().id("stretch").absolute().right_0().top_0().bottom(px(16.)).w(px(6.)).cursor_ew_resize().hover(|d| d.bg(k.ink)).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |t, _, _, cx| {
                cx.stop_propagation();
                if let Some(p) = t.b.placed(&id, DAY) {
                    t.pull = Some(Pull::Span { item: id.clone(), day: p.cid.clone(), w: p.span as f32 * t.lay.day_w, span: p.span });
                    cx.notify();
                }
            }),
        )
    }

    fn pull_move(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.pull_corner(e, cx) || self.pull_space(e, cx) {
            return;
        }
        if let Some(Pull::Part(n)) = self.pull {
            let b = self.body.get();
            let at = (f32::from(e.position.y - b.origin.y) - 8.) / f32::from(b.size.height).max(1.);
            let low = if n == 1 { 0.15 } else { self.lay.parts_at[n - 2] + 0.08 };
            let high = if n == 3 { 0.92 } else { self.lay.parts_at[n] - 0.08 };
            self.lay.parts_at[n - 1] = at.clamp(low, high.max(low));
            return cx.notify();
        }
        let (left, sx, dw) = (self.body.get().origin.x, self.scroll_x, self.lay.day_w);
        let at = f32::from(e.position.x - left) + sx;
        let exact = e.modifiers.platform;
        let mut hit = false;
        let today = self.today.clone();
        match &mut self.pull {
            Some(Pull::Span { day, w, span, .. }) => {
                let start = late_days(&today, day) as f32 * dw;
                *w = (at - start).clamp(40., 60. * dw);
                // Past a third of a day it means that day too.
                let n = ((*w / dw - 0.33).ceil() as i64).clamp(1, 60);
                hit = n != *span;
                *span = n;
            }
            Some(Pull::Free { edge, from, was, now, .. }) => {
                let d = e.position - *from;
                let (dx, dy) = (f32::from(d.x), f32::from(d.y));
                let old = *now;
                // An edge near a day's line takes it.
                let line = |x: f32, gap: f32| {
                    let l = (x / dw).round() * dw + gap;
                    if !exact && (l - x).abs() < NEAR { l } else { x }
                };
                match edge {
                    Edge::Left => {
                        let r = was[0] + was[2];
                        now[0] = line(was[0] + dx, 5.).min(r - 60.);
                        now[2] = r - now[0];
                    }
                    Edge::Right => now[2] = (line(was[0] + was[2] + dx, -5.) - was[0]).max(60.),
                    Edge::Bottom => now[3] = (was[3] + dy).max(34.),
                    Edge::Corner => {
                        now[2] = (line(was[0] + was[2] + dx, -5.) - was[0]).max(60.);
                        now[3] = (was[3] + dy).max(34.);
                    }
                }
                let on = |r: &[f32; 4]| [r[0] - 5., r[0] + r[2] + 5.].map(|x| (x / dw - (x / dw).round()).abs() < 0.001);
                hit = on(now).iter().zip(on(&old)).any(|(a, b)| *a && !b);
            }
            Some(Pull::Dock(s, from, was)) => {
                let d = e.position - *from;
                let max = f32::from(window.viewport_size().width) * 0.45;
                match s {
                    Side::Left => self.lay.left_w = (*was + f32::from(d.x)).clamp(200., max),
                    Side::Right => self.lay.right_w = (*was - f32::from(d.x)).clamp(200., max),
                    Side::Bottom => self.lay.bottom_h = (*was - f32::from(d.y)).clamp(90., f32::from(window.viewport_size().height) - 260.),
                }
            }
            Some(Pull::Split(top, height)) => self.lay.split = ((f32::from(e.position.y) - *top) / height.max(1.)).clamp(0.15, 0.85),
            Some(Pull::SideW(from, was)) => self.lay.side_w = (*was + f32::from(e.position.x) - *from).clamp(180., 420.),
            Some(Pull::AgentW(from, was)) => self.lay.agent_w = (*was - f32::from(e.position.x) + *from).clamp(280., 720.),
            Some(Pull::Pane(c, r, from, was)) => {
                let (c, r, from, was) = (*c, *r, *from, *was);
                self.pull_pane(c, r, from, was, e.position);
            }
            Some(Pull::Size { .. } | Pull::Space { .. } | Pull::Part(_)) | None => return,
        }
        if hit {
            self.tap(Tap::Snap);
        }
        cx.notify();
    }

    fn pull_end(&mut self, cx: &mut Context<Self>) {
        let dw = self.lay.day_w;
        match self.pull.take() {
            Some(Pull::Span { item, day, span, w }) => {
                self.settle = Some((item.clone(), std::time::Instant::now(), w - span as f32 * dw, 0.));
                self.act(cx, |s| s.set_span(&item, &day, span));
                self.tap(Tap::Land);
            }
            Some(Pull::Free { item, was, now, .. }) if was != now => {
                let y = self.rest_at(self.b.item(&item).map_or(0, |i| self.day_part(i)), now[1]);
                let r = ((now[0] / dw) as f64, y as f64, (now[2] / dw) as f64, now[3] as f64);
                // The edge lets go of the last few points on its own.
                let bump = |a: f32, b: f32| ((b - a) * 0.2).clamp(-36., 36.);
                self.settle = Some((item.clone(), std::time::Instant::now(), bump(was[2], now[2]), bump(was[3], now[3])));
                self.motion.borrow_mut().forget(&format!("free|{item}"));
                let today = self.today.clone();
                self.act(cx, |s| {
                    s.batch("resize", |s| {
                        s.float(&item, None, &today, r)?;
                        s.edit(&item, "", &[("size", serde_json::json!(r.3))])
                    })
                });
                self.tap(Tap::Land);
            }
            Some(Pull::Size { item, at, was, now, plain, .. }) => self.corner_end(&item, f32::from(was.size.height) / self.zoom_at(&at.0), now, plain, cx),
            Some(Pull::Pane(..)) => self.keep_tabs(),
            Some(Pull::Space { item, was, now, .. }) if was != now => self.pull_space_end(&item, now, cx),
            Some(Pull::Part(_) | Pull::Dock(..) | Pull::Split(..) | Pull::SideW(..) | Pull::AgentW(..)) => self.lay.save(),
            _ => {}
        }
        cx.notify();
    }

    /// Points a stretched card still has to spring back, sideways and down.
    fn settling(&self, id: &str) -> (f32, f32) {
        if self.bump.0 == id { (self.bump.1, self.bump.2) } else { (0., 0.) }
    }

    /// Worked out once a frame, since the same card can be in several lists.
    fn springing(&self, window: &mut Window, cx: &App) -> (String, f32, f32) {
        self.settle.as_ref().map_or_else(Default::default, |(i, t, dx, dy)| (i.clone(), self.moving(Some((*t, *dx)), window, cx), self.moving(Some((*t, *dy)), window, cx)))
    }

    pub fn zoom(&mut self, w: f32, about: f32, cx: &mut Context<Self>) {
        let w = w.clamp(130., 560.);
        let day = (self.scroll_x + about) / self.lay.day_w;
        self.scroll_x = day * w - about;
        self.lay.day_w = w;
        self.glide = None;
        self.lay.save();
        cx.notify();
    }

    // ---- timeline ------------------------------------------------------------------------

    /// Rows for stretched cards and events that last days, packed so none overlap.
    /// (row, first day, days, item id or event index)
    fn lanes(&self, from: i64, to: i64) -> Vec<(usize, i64, i64, Result<String, usize>)> {
        let mut bars: Vec<(i64, i64, Result<String, usize>)> = vec![];
        for p in self.b.places.iter().filter(|p| p.ctype == DAY && !p.free && self.drawn(&p.item_id)) {
            let mut n = p.span;
            if let Some(Pull::Span { item, span, .. }) = &self.pull && *item == p.item_id {
                // Keep it a bar while the hand is on it.
                n = (*span).max(2);
            }
            if n > 1 {
                bars.push((self.day_index(&p.cid), n, Ok(p.item_id.clone())));
            }
        }
        for (i, e) in self.events.iter().enumerate().filter(|(_, e)| !e.quiet && e.day != e.last && !self.lay.hide_events) {
            let s = self.day_index(&e.day);
            bars.push((s, self.day_index(&e.last) - s + 1, Err(i)));
        }
        bars.retain(|(s, n, _)| *s <= to && s + n > from);
        bars.sort_by(|a, b| (a.0, -a.1).cmp(&(b.0, -b.1)));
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

    pub fn events_on(&self, day: &str) -> Vec<&Event> {
        if self.lay.hide_events {
            return vec![];
        }
        self.events.iter().filter(|e| e.day.as_str() <= day && day <= e.last.as_str()).collect()
    }

    /// Height taken above a day's tasks by bars and events.
    fn above(&self, day: &str) -> f32 {
        let n = self.events_on(day).iter().filter(|e| !e.quiet && e.day == e.last).count().min(4);
        self.lane_h + n as f32 * 24.
    }

    pub fn render_board(&mut self, k: Ink, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let w = self.lay.day_w;
        let body = self.body.get();
        // Holding a card at the edge scrolls the days past.
        if self.drag.is_some() && self.over.get() {
            let at = window.mouse_position();
            let (l, r) = (f32::from(at.x - body.left()), f32::from(body.right() - at.x));
            let push = if l < 36. { l - 36. } else if r < 36. { 36. - r } else { 0. };
            if push != 0. {
                self.scroll_x += push * 0.35;
                window.request_animation_frame();
                self.aim(at, window.modifiers().platform, cx);
            }
        }
        let sx = self.scroll_x - self.moving(self.glide, window, cx);
        let width = f32::from(body.size.width).max(300.);
        let (first, last) = ((sx / w).floor() as i64, ((sx + width) / w).ceil() as i64);
        let bars = self.lanes(first, last);
        let rows = bars.iter().map(|b| b.0 + 1).max().unwrap_or(0);
        self.lane_h = if rows > 0 { rows as f32 * LANE + 4. } else { 0. };
        let (body, me) = (self.body.clone(), cx.entity());
        let now = now_local().format("%H:%M").to_string();

        let days: Vec<_> = (first..=last)
            .map(|i| {
                let d = self.day_at(i);
                let date: chrono::NaiveDate = d.parse().unwrap_or_default();
                let is = i == 0;
                let ev: Vec<Event> = self.events_on(&d).into_iter().cloned().collect();
                let quiet: Vec<&str> = ev.iter().filter(|e| e.quiet).map(|e| e.title.as_str()).collect();
                let near = self.drag.as_ref().and_then(|x| x.land.as_ref()).is_some_and(|l| match l {
                    Land::Dock { day, .. } => *day == d,
                    Land::Free { x, w, .. } => {
                        let (a, n) = cover(*x as f64, *w as f64);
                        (a..a + n).contains(&i)
                    }
                });
                let real: Vec<Event> = ev.iter().filter(|e| !e.quiet && e.day == e.last).cloned().collect();
                let more = real.len().saturating_sub(4);
                div()
                    .absolute()
                    .left(px(i as f32 * w - sx))
                    .top_0()
                    .bottom_0()
                    .w(px(w))
                    .border_r_1()
                    .border_color(k.rule)
                    .when(date.format("%u").to_string().as_str() > "5", |d| d.bg(k.hover.opacity(0.5)))
                    .when(near, |d| d.bg(k.go.opacity(0.10)))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(HEAD))
                            .px_2()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_2()
                            .border_b_1()
                            .border_color(k.rule)
                            .when(is, |d| d.bg(k.today).text_color(black()))
                            .when(near && !is, |d| d.bg(k.go).text_color(k.on_go))
                            .child(chicago(date.format(if w < 190. { "%a" } else { "%A" }).to_string()).text_size(px(13.)))
                            .child(chicago(date.format(if date.format("%-d").to_string() == "1" || i == first { "%-d %b" } else { "%-d" }).to_string()).text_size(px(13.)).when(!is && !near, |d| d.text_color(k.soft)))
                            .when(!quiet.is_empty(), |x| {
                                let t = quiet.join(", ");
                                x.child(div().flex_1()).child(div().id(SharedString::from(format!("q{i}"))).min_w_0().flex().items_center().gap_1().text_size(px(11.)).when(!is, |d| d.text_color(k.soft)).child(pix("gift", 16.)).child(div().truncate().child(t)))
                            }),
                    )
                    .child(div().h(px(self.lane_h)).flex_none())
                    .children(real.iter().take(4 - (more > 0) as usize).map(|e| self.event_row(e, is && !e.until.is_empty() && e.until < now, k, cx)))
                    .when(more > 0, |x| x.child(div().h(px(24.)).px_2().flex_none().text_size(px(11.5)).text_color(k.soft).child(format!("+{} more", more + 1))))
                    .map(|x| if self.lay.parts { x.children(self.day_parts(&d, is, sx, k, cx)) } else { x.child(self.column(DAY, &d, sx, k, cx)) })
            })
            .collect();

        let bars: Vec<_> = bars.into_iter().filter_map(|(lane, start, n, what)| self.bar(lane, start, n, what, sx, k, cx)).collect();
        let frees: Vec<Placement> = self
            .b
            .places
            .iter()
            .filter(|p| p.ctype == DAY && p.free && self.drawn(&p.item_id))
            .filter(|p| {
                let l = self.day_index(&p.cid) as f32 + p.x as f32;
                l <= last as f32 && l + p.w as f32 >= first as f32
            })
            .cloned()
            .collect();
        let mut frees: Vec<_> = frees;
        // The smaller lie on top, so a huge one buries nothing.
        frees.sort_by(|a, b| (b.w * b.h).total_cmp(&(a.w * a.h)));
        let frees: Vec<_> = frees.into_iter().filter_map(|p| self.free_card(&p, sx, k, cx)).collect();

        div()
            .id("timeline")
            .relative()
            .size_full()
            .overflow_hidden()
            .child(canvas(move |b, _, cx| if body.replace(b).size != b.size { me.update(cx, |_, cx| cx.notify()) }, |_, _, _, _| {}).absolute().size_full())
            .on_scroll(cx.listener(|t, e: &ScrollEvent, _, cx| {
                let d = e.delta.pixel_delta(px(18.));
                // Shift+wheel arrives as horizontal already; plain vertical belongs to the column.
                if d.x.abs() > d.y.abs() {
                    t.scroll_x -= f32::from(d.x);
                    t.glide = None;
                    cx.notify();
                }
            }))
            .on_pinch(cx.listener(|t, e: &PinchEvent, _, cx| {
                let at = f32::from(e.position.x - t.body.get().origin.x);
                t.zoom(t.lay.day_w * (1. + e.delta), at, cx)
            }))
            .on_drag_move(cx.listener(|t, e: &DragMoveEvent<Card>, _, cx| {
                if t.drag.is_none() {
                    t.drag = Some(Drag { card: e.drag(cx).clone(), land: None });
                }
                t.aim(e.event.position, e.event.modifiers.platform, cx)
            }))
            .on_drop(cx.listener(|t, c: &Card, window, cx| t.land(c, window, cx)))
            .on_drop(cx.listener(|t, f: &ExternalPaths, window, cx| {
                let (at, b) = (window.mouse_position(), t.body.get());
                let x = (f32::from(at.x - b.origin.x) + t.scroll_x) / t.lay.day_w;
                let day = t.day_at(x.floor() as i64);
                t.add_files(f.paths().to_vec(), &day, x - x.floor(), f32::from(at.y - b.origin.y), true, cx)
            }))
            .children(days)
            .children(bars)
            .children(frees)
            .children(self.landing(sx, k, cx))
            // A way home once today has gone off the side.
            .when(sx > w * 0.9 || sx < -width + w * 0.3, |d| {
                let past = sx < 0.;
                let b = div().id("home").absolute().bottom(px(14.)).px_3().h(px(30.)).flex().items_center().occlude().bg(k.today).text_color(black()).cursor_pointer().child(chicago(if past { "Today →" } else { "← Today" })).tooltip(self.tip("today")).on_click(cx.listener(|t, _, w, cx| t.run("today", w, cx)));
                d.child(if past { b.right(px(14.)) } else { b.left(px(14.)) })
            })
            .into_any_element()
    }

    /// The card where it would come to rest, and the lines it has found.
    fn landing(&self, sx: f32, k: Ink, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(Drag { card, land: Some(Land::Free { x, y, w, h, lines }) }) = &self.drag else { return vec![] };
        let dw = self.lay.day_w;
        let Some(i) = self.b.item(&card.item) else { return vec![] };
        let (icon, colour) = self.face(i);
        let (a, n) = cover(*x as f64, *w as f64);
        let day = |i: i64| self.day_at(i).parse::<chrono::NaiveDate>().unwrap_or_default().format("%a %-d").to_string();
        let mut v = vec![];
        if let Some(l) = lines.0 {
            v.push(div().absolute().left(px(l - sx - 1.)).top_0().bottom_0().w(px(2.)).bg(rgb(0xffdd33)).into_any_element());
        }
        if let Some(l) = lines.1 {
            v.push(div().absolute().top(px(l - 3.)).left_0().right_0().h(px(2.)).bg(rgb(0xffdd33)).into_any_element());
        }
        v.push(
            div()
                .absolute()
                .left(px(x * dw - sx))
                .top(px(*y))
                .w(px(w * dw))
                .h(px(*h))
                .overflow_hidden()
                .bg(self.tint_of(i, k))
                .border_2()
                .border_color(k.go)
                .shadow_lg()
                .child(match &i.image {
                    Some(n) => img(blob_dir().join(n)).size_full().object_fit(ObjectFit::Cover).into_any_element(),
                    None => {
                        let f = self.fit_of(i, &self.meta_text(i, DAY, "", cx), w * dw - 2., *h - 2., cx);
                        if f.s > 1. { self.blown(i, f, self.meta(i, DAY, "", None, k), false, false, *h, k, cx) } else { div().p_2().flex().gap_2().child(tile(&icon, colour, 20., k)).child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).child(card.title.clone())).into_any_element() }
                    }
                })
                .into_any_element(),
        );
        // Say which days it now means, right where the eye is.
        v.push(div().absolute().left(px(x * dw - sx)).top(px((y - 22.).max(0.))).px_2().py(px(2.)).bg(k.go).text_color(k.on_go).child(chicago(if n > 1 { format!("{} – {}", day(a), day(a + n - 1)) } else if self.part_at(y + 14.) > 0 { format!("{} · {}", day(a), PART_NAMES[self.part_at(y + 14.)]) } else { day(a) })).into_any_element());
        v
    }

    fn tint_of(&self, i: &Item, k: Ink) -> Hsla {
        self.b.color(i).and_then(|c| k.tint(&c)).or_else(|| self.b.cat(i).and_then(|c| k.tint(c.2))).unwrap_or(k.sheet)
    }

    fn event_row(&self, e: &Event, past: bool, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let e2 = e.clone();
        div()
            .id(SharedString::from(format!("ev-{}", e.id)))
            .h(px(24.))
            .flex_none()
            .mx(px(5.))
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(12.5))
            .text_color(if past { k.faint } else { k.ink })
            .cursor_pointer()
            .hover(|d| d.bg(k.hover))
            .child(div().w(px(4.)).h(px(16.)).flex_none().bg(k.solid(&e.color).0))
            .when(!e.at.is_empty(), |d| d.child(div().flex_none().text_color(if past { k.faint } else { k.soft }).child(format_time(&e.at))))
            .child(div().min_w_0().truncate().child(e.title.clone()))
            .on_click(cx.listener(move |t, c: &ClickEvent, window, cx| t.event_menu(&e2, c.position(), window, cx)))
    }

    fn bar(&self, lane: usize, start: i64, n: i64, what: Result<String, usize>, sx: f32, k: Ink, cx: &mut Context<Self>) -> Option<AnyElement> {
        let w = self.lay.day_w;
        let left = start as f32 * w - sx + 5.;
        // Keep the title on screen while its card starts off to the left.
        let inset = (-left).clamp(0., (n as f32 * w - 90.).max(0.));
        let at = |d: Stateful<Div>, wide: f32| d.absolute().top(px(HEAD + 4. + lane as f32 * LANE)).left(px(left)).w(px(wide)).h(px(LANE - 4.)).pl(px(7. + inset)).pr_2().flex().items_center().gap(px(7.));
        let id = match what {
            Err(i) => {
                let e = self.events.get(i)?.clone();
                let e2 = e.clone();
                return Some(
                    at(div().id(SharedString::from(format!("evb-{}", e.id))), n as f32 * w - 10.)
                        .bg(k.tint(&e.color).unwrap_or(k.hover))
                        .border_l_4()
                        .border_color(k.solid(&e.color).0)
                        .cursor_pointer()
                        .child(div().truncate().child(e.title))
                        .on_click(cx.listener(move |t, c: &ClickEvent, window, cx| t.event_menu(&e2, c.position(), window, cx)))
                        .into_any_element(),
                );
            }
            Ok(id) => id,
        };
        let i = self.b.item(&id)?.clone();
        let day = self.day_at(start);
        let here = self.cur.item.as_deref() == Some(&id) && self.cur.ctype == DAY;
        let lifted = self.drag.as_ref().is_some_and(|d| d.card.item == id);
        let mut wide = n as f32 * w - 10. + self.settling(&id).0;
        if let Some(Pull::Span { item, w: pw, .. }) = &self.pull && *item == id {
            wide = pw - 5.;
        }
        let (icon, colour) = self.face(&i);
        let (id1, day1) = (id.clone(), day.clone());
        let (id2, day2) = (id.clone(), day.clone());
        let ink = if here { k.on_go } else if i.open() { k.ink } else { k.faint };
        let d = at(div().id(SharedString::from(format!("bar-{id}"))), wide.max(40.))
            .bg(if here { k.go } else { self.tint_of(&i, k) })
            .border_1()
            .border_color(if here { k.go } else { k.faint })
            .text_color(ink)
            .when(lifted, |d| d.opacity(0.35))
            .child(self.check(&i, if here { k.on_go } else { k.soft }, k, cx))
            .child(tile(&icon, colour, 20., k))
            .child(div().truncate().font_weight(FontWeight::MEDIUM).child(i.title.clone()))
            .child(div().text_size(px(11.5)).flex_none().when(!here, |d| d.text_color(k.soft)).child(format!("{n} days")))
            .group("card")
            .child(self.stretch_handle(&id, k, cx))
            .child(self.corner(&i, DAY, &day, here, k, cx))
            .on_click(cx.listener(move |t, e: &ClickEvent, window, cx| {
                window.focus(&t.focus, cx);
                t.select(DAY, &day1, Some(id1.clone()), cx);
                if e.click_count() > 1 {
                    t.open(&id1, window, cx)
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                t.select(DAY, &day2, Some(id2.clone()), cx);
                t.item_menu(e.position, window, cx)
            }));
        let card = Card { item: id.clone(), ctype: DAY.into(), cid: day, title: i.title.clone(), w: n as f32 - 0.06, h: 60. };
        Some(slide(format!("day|{id}"), &self.motion, point(px(sx), px(0.)), false, self.draggable(d, &i, card)).into_any_element())
    }

    fn free_card(&self, p: &Placement, sx: f32, k: Ink, cx: &mut Context<Self>) -> Option<AnyElement> {
        let i = self.b.item(&p.item_id)?.clone();
        let dw = self.lay.day_w;
        let (sw, sh) = self.settling(&i.id);
        let mut r = [(self.day_index(&p.cid) as f32 + p.x as f32) * dw, self.top_at(p), p.w as f32 * dw + sw, self.height(p) as f32 + sh];
        let mut held = false;
        if let Some(Pull::Free { item, now, .. }) = &self.pull && *item == p.item_id {
            (r, held) = (*now, true);
        }
        let here = self.cur.item.as_deref() == Some(&i.id) && self.cur.ctype == DAY;
        let lifted = self.drag.as_ref().is_some_and(|d| d.card.item == i.id);
        let (id, day) = (i.id.clone(), p.cid.clone());
        let (id2, day2) = (i.id.clone(), p.cid.clone());
        let (icon, colour) = self.face(&i);
        let meta = self.meta(&i, DAY, &p.cid, None, k);
        let fit = self.fit_of(&i, &self.meta_text(&i, DAY, &p.cid, cx), r[2] - 2., r[3] - 2., cx);
        let renaming = here && self.edit == Some(Edit::Rename(i.id.clone()));
        let edge = |e: Edge, d: Stateful<Div>, cx: &mut Context<Self>| {
            let id = i.id.clone();
            d.absolute().hover(|d| d.bg(k.go)).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |t, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    t.pull = Some(Pull::Free { item: id.clone(), edge: e, from: ev.position, was: r, now: r });
                    cx.notify()
                }),
            )
        };
        let edges = [
            edge(Edge::Left, div().id("l").left_0().top_0().bottom_0().w(px(5.)).cursor_ew_resize(), cx),
            edge(Edge::Right, div().id("r").right_0().top_0().bottom_0().w(px(5.)).cursor_ew_resize(), cx),
            edge(Edge::Bottom, div().id("b").left_0().right_0().bottom_0().h(px(5.)).cursor_ns_resize(), cx),
            edge(Edge::Corner, div().id("c").right_0().bottom_0().size(px(18.)).cursor_nwse_resize().child(div().absolute().right(px(3.)).bottom(px(3.)).size(px(9.)).border_r_2().border_b_2().border_color(k.ink).when(!here, |d| d.invisible().group_hover("card", |d| d.visible()))), cx),
        ];
        let card = Card { item: i.id.clone(), ctype: DAY.into(), cid: p.cid.clone(), title: i.title.clone(), w: p.w as f32, h: p.h as f32 };
        let d = div()
            .id(SharedString::from(format!("free-{}", i.id)))
            .group("card")
            .occlude()
            .absolute()
            .left(px(r[0] - sx))
            .top(px(r[1]))
            .w(px(r[2].max(30.)))
            .h(px(r[3].max(24.)))
            .overflow_hidden()
            .bg(if i.open() { self.tint_of(&i, k) } else { k.hover })
            .border_2()
            .border_color(if here { k.go } else { k.faint })
            .text_color(if i.open() { k.ink } else { k.faint })
            .when(lifted, |d| d.opacity(0.25))
            .child(match &i.image {
                Some(n) => img(blob_dir().join(n)).size_full().object_fit(ObjectFit::Cover).into_any_element(),
                None if fit.s > 1. && i.open() => self.blown(&i, fit, meta, false, renaming, r[3], k, cx),
                None => div()
                    .p_2()
                    .flex()
                    .gap_2()
                    .when(i.is_task(), |d| d.child(self.check(&i, k.soft, k, cx)))
                    .child(tile(&icon, colour, 20., k))
                    .child(div().flex_1().min_w_0().child(div().pt(px(1.)).font_weight(FontWeight::MEDIUM).child(i.title.clone())).child(div().flex().flex_wrap().gap_x_2().text_size(px(11.5)).children(meta)).when(!i.body.is_empty(), |d| d.child(div().pt_1().text_size(px(12.5)).text_color(k.soft).child(i.body.chars().take(400).collect::<String>()))))
                    .into_any_element(),
            })
            .on_click(cx.listener(move |t, e: &ClickEvent, window, cx| {
                window.focus(&t.focus, cx);
                t.select(DAY, &day, Some(id.clone()), cx);
                if e.click_count() > 1 {
                    t.open(&id, window, cx)
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                t.select(DAY, &day2, Some(id2.clone()), cx);
                t.item_menu(e.position, window, cx)
            }));
        let d = self.draggable(d, &i, card).children(edges);
        Some(if held { d.into_any_element() } else { slide(format!("free|{}", i.id), &self.motion, point(px(sx), px(0.)), self.born.contains(&i.id), d).into_any_element() })
    }
}

/// How far down something `h` tall at `y` has to go to miss every block.
fn past(y: f32, h: f32, blocks: &[(f32, f32)]) -> f32 {
    let at = blocks.iter().fold(y, |at, (top, end)| if at < end + 4. && at + h > top - 4. { end + 4. } else { at });
    at - y
}

/// Lists can show the same card twice, so their name is part of its place.
pub fn cid2<'a>(ctype: &str, cid: &'a str) -> &'a str {
    if ctype == LIST { cid } else { "" }
}

#[cfg(test)]
mod tests {
    use super::past;
    use core::prelude::v1::test;

    #[test]
    fn a_list_flows_past_what_is_in_its_way() {
        let b = [(100., 150.), (160., 200.)];
        assert_eq!(past(40., 30., &b), 0., "fits above");
        assert_eq!(past(80., 30., &b), 124., "past both: the gap is too small");
        assert_eq!(past(210., 30., &b), 0., "already below");
        assert_eq!(past(40., 30., &[]), 0.);
    }
}
