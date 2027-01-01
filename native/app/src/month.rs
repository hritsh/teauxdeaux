//! The month: calendar events, read from the Mac's own Calendar (so Google is in it), and
//! tasks on the same grid. Birthdays and holidays stay in the corner of their day.

use crate::{app::{*, View}, keys::run, pix::pix, theme::*};
use chrono::{Datelike, Duration, NaiveDate};
use gpui_kit::{component::native_menu::NativeMenu, prelude::FluentBuilder, *};
use crate::zoom::{px, real, scale};
use std::time::Instant;
use tdx_core::{helper::Event, model::*, parse::format_time};

fn first(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

pub fn add_months(d: NaiveDate, n: i32) -> NaiveDate {
    let m = d.year() * 12 + d.month0() as i32 + n;
    NaiveDate::from_ymd_opt(m.div_euclid(12), m.rem_euclid(12) as u32 + 1, 1).unwrap_or(d)
}

/// The Monday the grid starts on, and how many weeks it needs.
pub fn grid(m: NaiveDate) -> (NaiveDate, i64) {
    let from = first(m) - Duration::days(m.with_day(1).unwrap_or(m).weekday().num_days_from_monday() as i64);
    (from, ((add_months(m, 1) - from).num_days() + 6) / 7)
}

impl Tdx {
    /// Events are read for the month on show and for the weeks around today.
    pub fn event_window(&self) -> (String, String) {
        let t: NaiveDate = self.today.parse().unwrap_or_default();
        let a = (self.month - Duration::days(7)).min(t - Duration::days(31));
        let b = (add_months(self.month, 1) + Duration::days(8)).max(t + Duration::days(62));
        (a.to_string(), b.to_string())
    }

    pub fn month_to(&mut self, day: &str) {
        if let Ok(d) = day.parse::<NaiveDate>() && first(d) != self.month {
            self.month_set(first(d));
        }
    }

    fn month_set(&mut self, m: NaiveDate) {
        self.slide = Some((Instant::now(), if m > self.month { 60. } else { -60. }));
        self.month = m;
        self.month_open = None;
        self.motion.borrow_mut().clear();
        let (a, b) = self.event_window();
        if !self.lay.hide_events {
            self.go.send(crate::brain::Job::Events(a, b)).ok();
        }
    }

    pub fn month_step(&mut self, n: i32, cx: &mut Context<Self>) {
        self.month_set(add_months(self.month, n));
        let d = self.month.to_string();
        let t: NaiveDate = self.today.parse().unwrap_or_default();
        let d = if first(t) == self.month { self.today.clone() } else { d };
        self.cur = Cur { ctype: DAY.into(), cid: d, item: None };
        cx.notify();
    }

    pub fn event_menu(&mut self, e: &Event, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let when = if e.at.is_empty() { "All day".to_string() } else { format!("{} – {}", format_time(&e.at), format_time(&e.until)) };
        let nop = || run("nothing:");
        let mut m = NativeMenu::new().menu_with_disabled(e.title.clone(), true, nop()).menu_with_disabled(when, true, nop()).menu_with_disabled(e.calendar.clone(), true, nop());
        if !e.place.is_empty() {
            m = m.menu_with_disabled(e.place.chars().take(80).collect::<String>(), true, nop());
        }
        m = m.separator().menu("Make a task for it", run(format!("prep:{}", e.id)));
        if e.url.starts_with("https://") || e.place.starts_with("https://") {
            m = m.menu("Open its link", run(format!("evlink:{}", e.id)));
        }
        m = m.menu(format!("Hide “{}”", e.calendar), run(format!("evhide:{}", e.id)));
        m.menu("Open Calendar", run("evcal:")).show(at, window, cx);
    }

    /// Every calendar with a tick, and all of them at once.
    fn cal_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let mut m = NativeMenu::new().menu(if self.lay.hide_events { "Show calendar events" } else { "Hide all calendar events" }, run("evall:")).separator();
        for (i, c) in self.cals.iter().enumerate() {
            m = m.menu_with_check(c.name.clone(), !self.lay.cals_off.contains(&c.key), run(format!("evcals:{i}")));
        }
        m.show(at, window, cx);
    }

    pub fn event_run(&mut self, verb: &str, id: &str, cx: &mut Context<Self>) {
        let e = self.events.iter().find(|e| e.id == id).cloned();
        match (verb, e) {
            ("evall", _) => {
                self.lay.hide_events = !self.lay.hide_events;
                self.lay.save();
                self.look(cx);
                cx.notify()
            }
            ("evcals", _) => {
                if let Some(c) = id.parse::<usize>().ok().and_then(|i| self.cals.get(i)) {
                    self.flip_cal(&c.key.clone(), cx)
                }
            }
            ("evcal", _) => {
                std::process::Command::new("open").args(["-a", "Calendar"]).spawn().ok();
            }
            ("evhide", Some(e)) => {
                self.flip_cal(&e.cal, cx);
                self.say(format!("“{}” is hidden. The eye on the month brings it back", e.calendar), cx);
            }
            ("evlink", Some(e)) => cx.open_url(if e.url.starts_with("https://") { &e.url } else { &e.place }),
            ("prep", Some(e)) => {
                let p = tdx_core::parse::Parsed { title: format!("Prepare: {}", e.title), date: e.day.parse().ok(), ..Default::default() };
                if let Some(id) = self.act(cx, |s| s.add("task", &p, "calendar")) {
                    self.select(DAY, &e.day, Some(id), cx);
                    self.say("Added to that day", cx);
                }
            }
            _ => {}
        }
    }

    pub fn render_month(&mut self, k: Ink, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (from, weeks) = grid(self.month);
        let size = self.month_box.get().size;
        let cell = f32::from(size.height).max(200.) / weeks as f32;
        let narrow = f32::from(size.width) / 7. < 135. * scale();
        let room = ((cell / scale() - 28.) / 21.).floor().max(1.) as usize;
        let measure = self.month_box.clone();

        let rows = (0..weeks).map(|w| {
            div().flex().flex_1().min_h_0().children((0..7).map(|d| {
                let date = from + Duration::days(w * 7 + d);
                self.month_cell(date, room, narrow, k, cx)
            }))
        });
        let rows: Vec<_> = rows.collect();
        if self.spill.take() == Some(true) {
            self.month_open = Some(self.cur.cid.clone());
        }
        let button = |id: &'static str, s: &'static str, n: i32, cx: &mut Context<Self>| {
            div().id(id).px_2().py(px(3.)).cursor_pointer().border_1().border_color(k.rule).hover(|d| d.bg(k.go).text_color(k.on_go)).child(chicago(s)).on_click(cx.listener(move |t, _, _, cx| if n == 0 {
                let d = t.today.clone();
                t.select(DAY, &d, None, cx)
            } else {
                t.month_step(n, cx)
            }))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div().h(px(40.)).px_3().flex_none().flex().items_center().gap_2()
                    .child(button("back", "◂", -1, cx))
                    .child(button("on", "▸", 1, cx))
                    .child(button("now", "Today", 0, cx))
                    .child(chicago(self.month.format("%B %Y").to_string()).text_size(px(17.)).pl_2())
                    .child(div().flex_1())
                    .children(self.events_note.clone().map(|n| div().id("calnote").max_w(px(420.)).truncate().text_size(px(12.)).text_color(k.red).cursor_pointer().child(n).on_click(|_, _, cx| cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_Calendars"))))
                    .child(div().id("evs").flex().items_center().gap_1().px_2().py(px(3.)).cursor_pointer().hover(|d| d.bg(k.hover)).child(pix(if self.lay.hide_events { "eyeoff" } else { "eye" }, 16.)).child(chicago("Calendars")).on_click(cx.listener(|t, e: &ClickEvent, w, cx| t.cal_menu(e.position(), w, cx)))),
            )
            .child(div().flex().flex_none().h(px(22.)).border_b_1().border_color(k.rule).children(["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map(|d| div().flex_1().px_2().text_color(k.soft).child(chicago(d)))))
            .child(
                div()
                    .id("grid")
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .flex()
                    .flex_col()
                    .child(canvas(move |b, window, _| if measure.replace(b).size != b.size { window.refresh() }, |_, _, _, _| {}).absolute().size_full())
                    // A swipe turns one page however hard it is thrown.
                    .on_scroll(cx.listener(|t, e: &ScrollEvent, _, cx| {
                        let d = e.delta.pixel_delta(px(18.));
                        let d = if d.x.abs() > d.y.abs() { d.x } else { d.y };
                        let (sum, at) = t.swipe;
                        if at.is_some_and(|a| a.elapsed().as_millis() < 420) {
                            return;
                        }
                        let sum = sum + f32::from(d);
                        if sum.abs() > 70. {
                            t.swipe = (0., Some(Instant::now()));
                            t.month_step(if sum < 0. { 1 } else { -1 }, cx);
                        } else {
                            t.swipe = (sum, None);
                        }
                    }))
                    .children(rows)
                    .children(self.month_day(from, cell, k, cx)),
            )
            .into_any_element()
    }

    /// The open tasks a day's square shows, in its order.
    pub fn month_ids(&self, d: &str) -> Vec<String> {
        let mut ids: Vec<String> = self.b.places.iter().filter(|p| p.ctype == DAY && self.day_index(&p.cid) <= self.day_index(d) && self.day_index(d) < self.day_index(&p.cid) + p.span).map(|p| p.item_id.clone()).filter(|i| self.lit(i) && self.b.items[i].open() && self.b.items[i].kind != "image").collect();
        ids.dedup();
        ids.sort_by_key(|i| (self.b.items[i].overdue_since.is_none(), !self.b.items[i].urgent, self.b.items[i].minute()));
        ids
    }

    fn month_cell(&self, date: NaiveDate, room: usize, narrow: bool, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let d = date.to_string();
        let (is, out) = (d == self.today, date.month() != self.month.month());
        let here = self.cur.ctype == DAY && self.cur.cid == d;
        let ev: Vec<Event> = self.events_on(&d).into_iter().cloned().collect();
        let quiet: Vec<String> = ev.iter().filter(|e| e.quiet).map(|e| e.title.clone()).collect();
        let mut rows: Vec<AnyElement> = vec![];
        let mut real: Vec<&Event> = ev.iter().filter(|e| !e.quiet).collect();
        real.sort_by_key(|e| (e.day == e.last, e.at.is_empty(), e.at.clone()));
        for e in real {
            let e2 = e.clone();
            let long = e.day != e.last;
            rows.push(
                div()
                    .id(SharedString::from(format!("{}{d}", e.id)))
                    .h(px(19.))
                    .mb(px(2.))
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_size(px(12.))
                    .cursor_pointer()
                    .when(long || e.at.is_empty(), |x| x.bg(k.tint(&e.color).unwrap_or(k.hover)))
                    .hover(|x| x.bg(k.hover))
                    .child(div().w(px(3.)).h(px(13.)).flex_none().bg(k.solid(&e.color).0))
                    .when(!e.at.is_empty() && !narrow && e.day == d, |x| x.child(div().flex_none().text_color(k.soft).child(format_time(&e.at))))
                    .child(div().min_w_0().truncate().child(e.title.clone()))
                    .on_click(cx.listener(move |t, c: &ClickEvent, w, cx| {
                        cx.stop_propagation();
                        t.event_menu(&e2, c.position(), w, cx)
                    }))
                    .into_any_element(),
            );
        }
        let mut at = None;
        for id in self.month_ids(&d) {
            let i = &self.b.items[&id];
            let (icon, colour) = self.face(i);
            let on = here && self.cur.item.as_deref() == Some(&id);
            if on {
                at = Some(rows.len());
            }
            let (day, id1, id2, day2) = (d.clone(), id.clone(), id.clone(), d.clone());
            let row = div()
                .id(SharedString::from(format!("m-{id}{d}")))
                .h(px(19.))
                .mb(px(2.))
                .px(px(3.))
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(12.))
                .cursor_pointer()
                .when(on, |x| x.bg(k.go).text_color(k.on_go))
                .when(!on, |x| x.hover(|x| x.bg(k.hover)))
                .child(div().size(px(9.)).flex_none().border_2().border_color(if on { k.on_go } else { k.soft }))
                .child(div().size(px(16.)).flex_none().flex().items_center().justify_center().when_some(colour, |x, c| x.bg(k.solid(c).0)).child(pix(&icon, 16.)))
                .child(div().min_w_0().truncate().when(i.urgent && !on, |x| x.text_color(k.red)).child(i.title.clone()))
                .on_click(cx.listener(move |t, e: &ClickEvent, w, cx| {
                    cx.stop_propagation();
                    w.focus(&t.focus, cx);
                    t.select(DAY, &day, Some(id1.clone()), cx);
                    if e.click_count() > 1 {
                        t.open(&id1, w, cx)
                    }
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    t.select(DAY, &day2, Some(id2.clone()), cx);
                    t.item_menu(e.position, w, cx)
                }));
            let place = self.b.placed(&id, DAY).map(|p| p.cid.clone()).unwrap_or(d.clone());
            rows.push(self.draggable(row, i, Card { item: id.clone(), ctype: DAY.into(), cid: place, title: i.title.clone(), w: 0.94, h: 60. }).into_any_element());
        }
        let n = rows.len();
        let more = if n > room { n - room.saturating_sub(1) } else { 0 };
        rows.truncate(if more > 0 { room.saturating_sub(1) } else { room });
        // Selected but under "+more": open the day, so it can be seen.
        if self.spill.get().is_some() && at.is_some_and(|a| a >= rows.len()) && self.month_open.is_none() {
            self.spill.set(Some(true));
        }
        let (d1, d2, d3) = (d.clone(), d.clone(), d.clone());
        div()
            .id(SharedString::from(format!("cell-{d}")))
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .border_r_1()
            .border_b_1()
            .border_color(k.rule)
            .px(px(3.))
            .when(date.weekday().num_days_from_monday() > 4, |x| x.bg(k.hover.opacity(0.5)))
            .when(out, |x| x.opacity(0.5))
            .when(here, |x| x.bg(k.go.opacity(0.12)))
            .drag_over::<Card>(move |x, _, _, _| x.bg(k.go.opacity(0.3)))
            .on_drop(cx.listener(move |t, c: &Card, w, cx| t.dropped(c, DAY, &d1, None, w, cx)))
            .on_click(cx.listener(move |t, e: &ClickEvent, w, cx| {
                w.focus(&t.focus, cx);
                t.month_open = None;
                if e.click_count() > 1 {
                    t.cur = Cur { ctype: DAY.into(), cid: d2.clone(), item: None };
                    t.set_view(View::Board, cx);
                    let x = t.day_index(&d2) as f32 * t.lay.day_w - 8.;
                    t.scroll_to(x, cx)
                } else {
                    t.cur = Cur { ctype: DAY.into(), cid: d2.clone(), item: None };
                    cx.notify()
                }
            }))
            .child(
                div().h(px(25.)).flex().items_center().gap_1()
                    .child(div().px(px(5.)).py(px(1.)).when(is, |x| x.bg(k.today).text_color(black())).child(chicago(if date.day() == 1 { date.format("%-d %b").to_string() } else { date.day().to_string() })))
                    .child(div().flex_1())
                    .when(!quiet.is_empty(), |x| x.child(div().min_w_0().flex().items_center().gap_1().text_size(px(11.)).text_color(k.soft).child(pix("gift", 16.)).when(!narrow, |x| x.child(div().truncate().child(if quiet.len() > 1 { format!("{} +{}", quiet[0], quiet.len() - 1) } else { quiet[0].clone() }))))),
            )
            .children(rows)
            .when(more > 0, |x| {
                x.child(div().id("more").px(px(4.)).text_size(px(12.)).text_color(k.soft).cursor_pointer().hover(|x| x.text_color(k.go)).child(format!("+{more} more")).on_click(cx.listener(move |t, _, _, cx| {
                    cx.stop_propagation();
                    t.cur = Cur { ctype: DAY.into(), cid: d3.clone(), item: None };
                    t.month_open = Some(d3.clone());
                    cx.notify()
                })))
            })
    }

    /// One day opened up over the grid, when it holds more than its square can show.
    fn month_day(&self, from: NaiveDate, cell: f32, k: Ink, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.month_open.clone()?;
        let date: NaiveDate = d.parse().ok()?;
        let n = (date - from).num_days();
        let b = self.month_box.get().size;
        let (w, h) = (300. * scale(), (380. * scale()).min(f32::from(b.height)));
        let x = ((n % 7) as f32 * f32::from(b.width) / 7.).min(f32::from(b.width) - w - 6.);
        let y = ((n / 7) as f32 * cell).min(f32::from(b.height) - h);
        let ev: Vec<Event> = self.events_on(&d).into_iter().cloned().collect();
        Some(
            div()
                .id("day")
                .occlude()
                .absolute()
                .left(real(x))
                .top(real(y))
                .w(real(w))
                .h(real(h))
                .bg(k.paper)
                .border_2()
                .border_color(k.go)
                .flex()
                .flex_col()
                .child(div().h(px(32.)).px_2().flex_none().flex().items_center().bg(k.go).text_color(k.on_go).child(chicago(date.format("%A %-d %B").to_string())).child(div().flex_1()).child(div().id("x").px_2().cursor_pointer().child("×").on_click(cx.listener(|t, _, _, cx| {
                    t.month_open = None;
                    cx.notify()
                }))))
                .children(ev.into_iter().map(|e| {
                    let e2 = e.clone();
                    div().id(SharedString::from(format!("d{}", e.id))).px_2().h(px(24.)).flex_none().flex().items_center().gap_2().text_size(px(12.5)).cursor_pointer().hover(|x| x.bg(k.hover)).child(if e.quiet { pix("gift", 16.) } else { div().w(px(4.)).h(px(16.)).bg(k.solid(&e.color).0).into_any_element() }).when(!e.at.is_empty(), |x| x.child(div().text_color(k.soft).child(format_time(&e.at)))).child(div().truncate().child(e.title.clone())).on_click(cx.listener(move |t, c: &ClickEvent, w, cx| t.event_menu(&e2, c.position(), w, cx)))
                }))
                .child(self.column(DAY, &d, 0., k, cx))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn months_line_up() {
        let d = |s: &str| s.parse::<NaiveDate>().unwrap();
        assert_eq!(grid(d("2026-12-01")), (d("2026-11-30"), 5));
        assert_eq!(grid(d("2027-02-01")), (d("2027-02-01"), 4));
        assert_eq!(grid(d("2026-08-01")), (d("2026-07-27"), 6));
        assert_eq!((add_months(d("2026-12-05"), 1), add_months(d("2026-01-31"), -1)), (d("2027-01-01"), d("2025-12-01")));
    }
}
