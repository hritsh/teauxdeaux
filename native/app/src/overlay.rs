//! Things that sit on top: the palette, the open task, the shortcuts, and Pi.

use crate::{app::*, board::chicago, docview, keys::{KEYS, shown}, pi::Who, theme::*};
use gpui_kit::{component::input::{Input, Textarea}, prelude::FluentBuilder, *};
use serde_json::json;
use tdx_core::{model::*, parse};

pub struct Row {
    pub label: String,
    pub right: String,
    pub act: Act,
}

#[derive(Clone)]
pub enum Act {
    Cmd(&'static str),
    Open(String),
    Add(String),
    Tag(String, String, bool),
    When(String, parse::Parsed),
    Unschedule(String),
    Set(String, &'static str, serde_json::Value),
    Nothing,
}

/// Letters in order, with a bonus for whole words. Enough for a few hundred rows.
fn score(hay: &str, q: &str) -> Option<i32> {
    let hay = hay.to_lowercase();
    if let Some(i) = hay.find(q) {
        return Some(if i == 0 { 100 } else if hay.as_bytes()[i - 1] == b' ' { 80 } else { 50 });
    }
    let mut it = hay.chars();
    (q.len() > 1 && q.chars().all(|c| it.any(|h| h == c))).then_some(5)
}

impl Tdx {
    pub fn pal_rows(&self, cx: &App) -> Vec<Row> {
        let Some(p) = &self.pal else { return vec![] };
        let raw = self.input.read(cx).value().trim().to_string();
        let q = raw.to_lowercase();
        let row = |label: String, right: String, act: Act| Row { label, right, act };
        match &p.kind {
            Pal::Commands => {
                let mut v: Vec<(i32, Row)> = KEYS
                    .iter()
                    .filter(|k| !k.2.is_empty())
                    .filter_map(|(c, _, name)| Some((if q.is_empty() { 0 } else { score(name, &q)? + 10 }, row(name.to_string(), shown(c), Act::Cmd(c)))))
                    .collect();
                if !q.is_empty() {
                    for i in self.b.items.values() {
                        let s = score(&i.title, &q).or_else(|| (q.len() > 3 && i.body.to_lowercase().contains(&q)).then_some(3));
                        if let Some(s) = s {
                            let right = if !i.open() { "done".into() } else if let Some(d) = &i.due_date { short_date(d, &self.today) } else { i.kind.clone() };
                            v.push((s - if i.open() { 0 } else { 40 }, row(i.title.clone(), right, Act::Open(i.id.clone()))));
                        }
                    }
                    v.sort_by_key(|(s, r)| (-s, r.label.len(), r.label.clone()));
                    v.truncate(12);
                    let pa = parse::parse(&raw, now_local());
                    let when = pa.date.map(|d| short_date(&d.to_string(), &self.today)).unwrap_or("inbox".into());
                    let at = pa.time.as_deref().map(|t| format!(" {}", parse::format_time(t))).unwrap_or_default();
                    // A strong match comes first; otherwise what you typed is a new task.
                    let strong = v.first().is_some_and(|x| x.0 >= 80);
                    v.insert(if strong { v.len() } else { 0 }, (0, row(format!("Add “{}”", pa.title), format!("{when}{at}"), Act::Add(raw))));
                }
                v.into_iter().map(|x| x.1).collect()
            }
            Pal::Tag(id) => {
                let on: Vec<String> = self.b.tags(id).iter().map(|l| l.id.clone()).collect();
                let mut v: Vec<Row> = self
                    .b
                    .lists
                    .iter()
                    .filter(|l| q.is_empty() || l.name.to_lowercase().contains(&q))
                    .map(|l| {
                        let has = on.contains(&l.id);
                        row(format!("{}{}", l.emoji.clone().map(|e| e + " ").unwrap_or_default(), l.name), if has { "✓".into() } else { String::new() }, Act::Tag(id.clone(), l.id.clone(), has))
                    })
                    .collect();
                if !q.is_empty() && !self.b.lists.iter().any(|l| l.name.to_lowercase() == q) {
                    v.push(row(format!("New list “{raw}”"), String::new(), Act::Tag(id.clone(), format!("+{raw}"), false)));
                }
                v
            }
            Pal::When(id) => {
                if q == "none" {
                    return vec![row("Take off the calendar".into(), String::new(), Act::Unschedule(id.clone()))];
                }
                if q.is_empty() {
                    let mut v: Vec<Row> = ["today", "tomorrow", "saturday", "monday", "in 1 week"]
                        .iter()
                        .map(|w| {
                            let p = parse::parse(w, now_local());
                            let d = p.date.map(|d| d.format("%a %-d %b").to_string()).unwrap_or_default();
                            row(w.to_string(), d, Act::When(id.clone(), p))
                        })
                        .collect();
                    v.push(row("Take off the calendar".into(), String::new(), Act::Unschedule(id.clone())));
                    return v;
                }
                let p = parse::parse(&raw, now_local());
                match p.date {
                    Some(d) => {
                        let t = p.time.as_deref().map(parse::format_time).or(p.daypart.clone()).unwrap_or_default();
                        vec![row(d.format("%A %-d %B").to_string(), t, Act::When(id.clone(), p))]
                    }
                    None => vec![row("Not a day I know".into(), String::new(), Act::Nothing)],
                }
            }
            Pal::Deadline(id) => match (q.as_str(), parse::parse(&raw, now_local()).date) {
                ("" | "none", _) => vec![row("No deadline".into(), String::new(), Act::Set(id.clone(), "deadline", json!(null)))],
                (_, Some(d)) => vec![row(format!("Due {}", d.format("%A %-d %B")), String::new(), Act::Set(id.clone(), "deadline", json!(d.to_string())))],
                _ => vec![row("Not a day I know".into(), String::new(), Act::Nothing)],
            },
            Pal::Estimate(id) => {
                let n: f64 = q.trim_end_matches(|c: char| !c.is_ascii_digit()).parse().unwrap_or(0.);
                let m = if q.contains('h') { n * 60. } else { n } as i64;
                if m > 0 {
                    vec![row(clock(m * 60_000), String::new(), Act::Set(id.clone(), "estimate", json!(m)))]
                } else {
                    [15, 30, 60, 120].iter().map(|m| row(clock(m * 60_000), String::new(), Act::Set(id.clone(), "estimate", json!(m)))).chain([row("No estimate".into(), String::new(), Act::Set(id.clone(), "estimate", json!(null)))]).collect()
                }
            }
        }
    }

    pub fn pal_pick(&mut self, a: Act, window: &mut Window, cx: &mut Context<Self>) {
        let keep = matches!(a, Act::Tag(..) | Act::Nothing);
        if !keep {
            self.pal = None;
            window.focus(&self.focus, cx);
        }
        match a {
            Act::Cmd(c) => self.run(c, window, cx),
            Act::Open(id) => {
                self.cur.item = Some(id.clone());
                self.open(&id, window, cx)
            }
            Act::Add(t) => {
                let p = parse::parse(&t, now_local());
                if let Some(id) = self.act(cx, |s| s.quick_add(&t)) {
                    match p.date {
                        Some(d) => self.select(DAY, &d.to_string(), Some(id), cx),
                        None => self.select(TRAY, INBOX, Some(id), cx),
                    }
                    self.say(format!("Added “{}”", p.title), cx);
                }
            }
            Act::Tag(id, list, had) => {
                self.act(cx, |s| match (list.strip_prefix('+'), had) {
                    (Some(n), _) => s.tag(&id, n),
                    (_, true) => s.unplace(&id, LIST, &list),
                    _ => s.drop_on(&id, None, (LIST, &list), None),
                });
                self.input.update(cx, |i, cx| i.set_value("", window, cx));
            }
            Act::When(id, p) => {
                let d = p.date.map(|d| d.to_string());
                self.act(cx, |s| s.schedule(&id, d.as_deref(), p.time.as_deref(), p.daypart.as_deref()));
            }
            Act::Unschedule(id) => {
                self.act(cx, |s| s.schedule(&id, None, None, None));
            }
            Act::Set(id, col, v) => {
                self.act(cx, |s| s.edit(&id, col, &[(col, v)]));
            }
            Act::Nothing => {}
        }
        cx.notify();
    }

    pub fn render_palette(&self, k: Ink, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.pal.as_ref()?;
        let rows = self.pal_rows(cx);
        let n = rows.len();
        let sel = p.sel.min(n.saturating_sub(1));
        let view = window.viewport_size();
        let w = if p.at.is_some() { 240. } else { 560. };
        let (x, y) = match p.at {
            Some(a) => (f32::from(a.x).min(f32::from(view.width) - w - 8.), (f32::from(a.y) + 12.).min(f32::from(view.height) - 260.)),
            None => ((f32::from(view.width) - w) / 2., 90.),
        };
        // Tall lists scroll by keeping the selected row inside a 12-row window.
        let from = sel.saturating_sub(11);
        let title = match &p.kind {
            Pal::Commands => None,
            Pal::Tag(i) | Pal::When(i) | Pal::Deadline(i) | Pal::Estimate(i) => self.b.item(i).map(|i| i.title.clone()),
        };
        Some(
            div()
                .id("veil")
                .absolute()
                .size_full()
                .occlude()
                .on_click(cx.listener(|t, _, w, cx| t.escape(w, cx)))
                .child(
                    div()
                        .id("palette")
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(w))
                        .bg(k.paper)
                        .border_2()
                        .border_color(k.ink)
                        .occlude()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .capture_key_down(cx.listener(move |t, e: &KeyDownEvent, _, cx| {
                            let s = &e.keystroke;
                            let d = match (s.key.as_str(), s.modifiers.control) {
                                ("down", _) | ("n" | "j", true) => 1,
                                ("up", _) | ("p" | "k", true) => n.max(1) - 1,
                                _ => return,
                            };
                            if let Some(p) = &mut t.pal {
                                p.sel = (p.sel.min(n.saturating_sub(1)) + d) % n.max(1);
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }))
                        .when_some(title, |d, t| d.child(div().px_3().pt_2().text_color(k.soft).truncate().child(t)))
                        .child(div().px_2().py_1p5().border_b_1().border_color(k.ink).child(Input::new(&self.input).appearance(false).bordered(false)))
                        .children(rows.into_iter().enumerate().skip(from).take(12).map(|(i, r)| {
                            let act = r.act.clone();
                            div()
                                .id(i)
                                .px_3()
                                .py(px(5.))
                                .flex()
                                .gap_3()
                                .cursor_pointer()
                                .when(i == sel, |d| d.bg(k.ink).text_color(k.paper))
                                .when(i != sel, |d| d.hover(|d| d.bg(k.hover)))
                                .child(div().flex_1().min_w_0().truncate().child(r.label))
                                .child(div().flex_none().text_color(if i == sel { k.paper } else { k.soft }).child(r.right))
                                .on_click(cx.listener(move |t, _, w, cx| t.pal_pick(act.clone(), w, cx)))
                        })),
                )
                .into_any_element(),
        )
    }

    // ---- one item, in full ---------------------------------------------------------------

    pub fn edit_notes(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Documents open in the reader, so go around `open` for editing them.
        let kind = self.b.item(id).map(|i| i.kind.clone()).unwrap_or_default();
        if kind == "doc" && let Some(i) = self.b.items.get_mut(id) {
            i.kind = "note".into();
        }
        self.open(id, window, cx);
        if let Some(i) = self.b.items.get_mut(id) {
            i.kind = kind;
        }
        if let Some(d) = &mut self.detail {
            d.reading = false;
            d.body.clone().update(cx, |b, cx| b.focus(window, cx));
        }
    }

    pub fn render_detail(&self, k: Ink, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.detail.as_ref()?;
        let i = self.b.item(&d.id)?.clone();
        let fact = |name: &'static str, v: String, cmd: &'static str, cx: &mut Context<Self>| {
            div()
                .id(name)
                .flex()
                .gap_3()
                .px_3()
                .py(px(3.))
                .cursor_pointer()
                .hover(|d| d.bg(k.hover))
                .child(div().w(px(80.)).flex_none().text_color(k.soft).child(name))
                .child(div().flex_1().min_w_0().when(v.is_empty(), |d| d.text_color(k.faint)).child(if v.is_empty() { "–".into() } else { v }))
                .child(div().text_color(k.faint).child(shown(cmd)))
                .on_click(cx.listener(move |t, _, w, cx| t.run(cmd, w, cx)))
        };
        let when = match (&i.due_date, &i.due_time, &i.daypart) {
            (Some(d), Some(t), _) => format!("{} {}", short_date(d, &self.today), parse::format_time(t)),
            (Some(d), _, Some(p)) => format!("{} {p}", short_date(d, &self.today)),
            (Some(d), ..) => short_date(d, &self.today),
            _ => String::new(),
        };
        let running = self.b.running.as_ref().is_some_and(|r| r.0 == i.id);
        let ms = self.b.focus_ms(&i.id);
        let since: Option<i64> = self.store.conn.query_row("SELECT at FROM stage_log WHERE item_id=?1 AND stage='doing' AND deleted_at IS NULL ORDER BY at LIMIT 1", [&i.id], |r| r.get(0)).ok();
        let raw: Option<String> = self.store.conn.query_row("SELECT text FROM capture WHERE id=(SELECT capture_id FROM item WHERE id=?1)", [&i.id], |r| r.get(0)).ok();
        let mut time = if running { format!("{} focused, running", clock(ms)) } else if ms > 0 { format!("{} focused", clock(ms)) } else { String::new() };
        if let Some(s) = since {
            // Elapsed is not effort, so the two never share a number.
            time += &format!("{}started {}", if time.is_empty() { "" } else { " · " }, short_date(&chrono::DateTime::from_timestamp_millis(s).unwrap_or_default().with_timezone(&chrono::Local).date_naive().to_string(), &self.today));
        }
        let kids = self.b.children.get(&i.id).cloned().unwrap_or_default();
        let adding = self.edit == Some(Edit::Sub(i.id.clone()));
        let body = d.body.read(cx).value().to_string();
        Some(
            div()
                .id("detail")
                .absolute()
                .top(px(36.))
                .bottom_0()
                .right_0()
                .w(px(460.))
                .occlude()
                .bg(k.paper)
                .border_l_2()
                .border_color(k.ink)
                .flex()
                .flex_col()
                .child(
                    div().px_2().pt_2().flex().items_center().gap_1().when(i.is_task(), |d| d.child(div().pl_1().child(self.circle(&i, k, cx)))).child(div().flex_1().child(Input::new(&d.title).appearance(false).bordered(false).text_size(px(17.)))).child(
                        div().id("close").px_2().cursor_pointer().hover(|d| d.bg(k.ink).text_color(k.paper)).child("×").on_click(cx.listener(|t, _, w, cx| t.close_detail(w, cx))),
                    ),
                )
                .child(
                    div().py_1().border_b_1().border_color(k.rule)
                        .child(fact("When", when, "when", cx))
                        .child(fact("Deadline", i.deadline.as_ref().map(|d| short_date(d, &self.today)).unwrap_or_default(), "deadline", cx))
                        .child(fact("Estimate", i.estimate.map(|e| clock(e * 60_000)).unwrap_or_default(), "estimate", cx))
                        .child(fact("Time", time, "timer", cx))
                        .child(fact("Lists", self.b.tags(&i.id).iter().map(|l| l.name.clone()).collect::<Vec<_>>().join(", "), "tag", cx))
                        .child(fact("Subtasks", kids.len().checked_sub(1).map(|n| (n + 1).to_string()).unwrap_or_default(), "sub", cx))
                        .children(kids.iter().filter_map(|c| self.b.item(c)).map(|c| div().px_3().pl(px(105.)).py(px(2.)).flex().gap_2().child(self.circle(c, k, cx)).child(div().text_color(if c.open() { k.ink } else { k.faint }).child(c.title.clone()))))
                        .when(adding, |d| d.child(div().px_3().pl(px(105.)).child(Input::new(&self.input).appearance(false).bordered(false).h(px(22.))))),
                )
                .child(
                    div().px_3().py_1().flex().gap_3().flex_none().child(chicago("Notes")).child(div().flex_1()).child(
                        div().id("mode").cursor_pointer().text_color(k.soft).hover(|d| d.text_color(k.ink)).child(if d.reading { "Edit" } else { "Read" }).on_click(cx.listener(|t, _, window, cx| {
                            if let Some(d) = &mut t.detail {
                                d.reading = !d.reading;
                                if !d.reading {
                                    d.body.clone().update(cx, |b, cx| b.focus(window, cx));
                                }
                            }
                            cx.notify();
                        })),
                    ),
                )
                .child(if d.reading && !body.trim().is_empty() {
                    div().id("read").flex_1().min_h_0().overflow_y_scroll().px_3().pb_4().child(docview::view("detail-md", &body, k)).into_any_element()
                } else {
                    div().flex_1().min_h_0().px_1().child(Textarea::new(&d.body).appearance(false).bordered(false).h(relative(1.))).into_any_element()
                })
                .children(raw.filter(|r| r.trim() != i.title).map(|r| div().id("raw").max_h(px(120.)).overflow_y_scroll().px_3().py_2().border_t_1().border_color(k.rule).text_color(k.soft).text_size(px(12.5)).child(chicago("As you said it")).child(r)))
                .into_any_element(),
        )
    }

    pub fn render_help(&self, k: Ink, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<_> = KEYS.iter().filter(|r| !r.1.is_empty() && !r.2.is_empty()).collect();
        let half = rows.len().div_ceil(2);
        let col = |r: &[&(&'static str, &'static str, &'static str)]| {
            div().flex_1().children(r.iter().map(|r| div().flex().gap_3().py(px(2.)).child(div().w(px(110.)).flex_none().child(r.1.split_whitespace().map(|k| k.replace("cmd-", "⌘").replace("ctrl-", "⌃").replace("shift-", "⇧").replace("backspace", "⌫")).collect::<Vec<_>>().join("  "))).child(div().text_color(k.soft).child(r.2))))
        };
        div().id("help-veil").absolute().size_full().occlude().flex().items_center().justify_center().on_click(cx.listener(|t, _, w, cx| t.escape(w, cx))).child(
            div().w(px(820.)).p_5().bg(k.paper).border_2().border_color(k.ink).child(chicago("Shortcuts").text_size(px(15.)).pb_3()).child(div().flex().gap_6().child(col(&rows[..half])).child(col(&rows[half..]))).child(
                div().pt_3().text_color(k.soft).child("hjkl or arrows move. Hold ⌥ while dropping a card on a day to float it. Drag a card's right edge to stretch it over more days."),
            ),
        )
    }

    // ---- pi ---------------------------------------------------------------------------------

    pub fn render_pi(&self, k: Ink, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let small = |name: &'static str, f: fn(&mut Tdx, &mut Context<Tdx>), cx: &mut Context<Self>| {
            div().id(name).px_2().border_1().border_color(k.ink).cursor_pointer().hover(|d| d.bg(k.ink).text_color(k.paper)).child(chicago(name)).on_click(cx.listener(move |t, _, _, cx| {
                f(t, cx);
                cx.notify()
            }))
        };
        let log = self.pi.log.iter().enumerate().map(|(n, (who, t))| match who {
            Who::Me => div().my_2().px_2().py_1().bg(k.hover).child(t.clone()).into_any_element(),
            Who::Pi => div().my_2().child(docview::view(("pi", n), t, k)).into_any_element(),
            Who::Tool => div().text_size(px(12.)).text_color(k.soft).child(t.clone()).into_any_element(),
            Who::Error => div().my_1().text_color(k.red).child(t.clone()).into_any_element(),
        });
        let log: Vec<_> = log.collect();
        div()
            .w(px(340.))
            .flex_none()
            .h_full()
            .border_l_1()
            .border_color(k.ink)
            .flex()
            .flex_col()
            .child(
                div().px_2().py_1().flex_none().flex().gap_2().items_baseline().border_b_1().border_color(k.rule).child(chicago("Pi")).child(div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(k.soft).child(self.pi.model.clone()))
                    .when(self.pi.busy, |d| d.child(small("Stop", |t, _| t.pi.stop(), cx)))
                    .when(!self.pi.busy && !self.pi.log.is_empty(), |d| d.child(small("Clear", |t, _| t.pi.reset(), cx))),
            )
            .child(
                div().id("pi-log").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.pi_scroll).px_3().py_1().children(log)
                    .when(self.pi.log.is_empty(), |d| d.child(div().text_color(k.soft).py_2().child("Ask what to do next, or to tidy the list. Every change is shown to you before it happens, and ⌘Z undoes it.")))
                    .when(self.pi.busy && self.pi.ask.is_none(), |d| d.child(div().text_color(k.faint).child("…"))),
            )
            .children(self.pi.ask.as_ref().map(|(_, title, what)| {
                div().flex_none().p_3().border_t_2().border_color(k.ink).child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
                    .child(div().id("what").max_h(px(260.)).overflow_y_scroll().py_2().text_size(px(12.5)).children(what.lines().map(|l| div().child(l.to_string()))))
                    .child(div().flex().gap_2().child(small("Do it", |t, _| t.pi.answer(true), cx)).child(small("No", |t, _| t.pi.answer(false), cx)))
            }))
            .child(div().flex_none().border_t_1().border_color(k.ink).p_1().child(Textarea::new(&self.pi_input).appearance(false).bordered(false)))
            .when(self.pi.may_log(), |d| d.child(div().flex_none().px_3().pb_1().text_size(px(11.)).text_color(k.soft).child("Free model: its host may keep what you send. Private items are never included.")))
    }
}
