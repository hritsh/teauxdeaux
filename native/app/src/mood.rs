//! The Vault's Mood page, and filling in the blog from what was told to ChatGPT. The judging
//! runs on its own thread with its own key and finishes even if the Vault shuts meanwhile;
//! what it finds goes straight into the encrypted store.

use crate::{app::*, locker::{Part, button}, pix::pix, theme::*};
use chrono::{Datelike, NaiveDate};
use gpui_kit::{component, prelude::FluentBuilder, *};
use std::{collections::{BTreeMap, HashSet}, sync::{Arc, atomic::{AtomicBool, Ordering}}};
use tdx_core::{helper::Helper, mood::{self, Bit, From, Marks, TOLD, Tally}, reader, safe::{Entry, Safe}, store::{Store, now_ms}};

/// Something the model is reading through.
#[derive(Clone)]
pub struct Work {
    pub done: usize,
    pub total: usize,
    pub stop: Arc<AtomicBool>,
}

impl Work {
    fn new(total: usize) -> Self {
        Self { done: 0, total, stop: Default::default() }
    }
    /// About a third of a second for each question, a little over one question each.
    pub fn left(&self) -> String {
        let s = (self.total - self.done) as f32 * 0.5;
        if s < 60. { "under a minute".into() } else { format!("about {} min", (s / 60.).ceil()) }
    }
}

/// Everything the Mood page draws, worked out once when something changes.
#[derive(Default)]
pub struct Mood {
    pub marks: Marks,
    pub bits: Vec<Bit>,
    pub tally: Tally,
    pub from: From,
    /// What could be a post and is not, and the ones ticked. None while the list is shut.
    pub fill: Option<HashSet<String>>,
    pub stories: Vec<Bit>,
    pub work: Option<Work>,
    pub sort: Option<Work>,
    pub sorted: bool,
}

fn first(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

fn next(d: NaiveDate) -> NaiveDate {
    first(d + chrono::Days::new(32))
}

fn name(m: f32) -> &'static str {
    match m {
        x if x <= -1.4 => "very low",
        x if x <= -0.5 => "low",
        x if x < 0.5 => "in the middle",
        x if x < 1.4 => "good",
        _ => "very good",
    }
}

fn hue(m: f32, k: Ink) -> Hsla {
    if m > 0. { k.go } else if m < 0. { k.solid("orange").0 } else { k.soft }
}

fn line(s: &str, n: usize) -> String {
    let t: String = s.split_whitespace().filter(|w| w.trim_matches('#') != "").collect::<Vec<_>>().join(" ");
    if t.chars().count() > n { format!("{}…", t.chars().take(n).collect::<String>().trim_end()) } else { t }
}

fn tip(s: String) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |w, cx| component::tooltip::Tooltip::new(s.clone()).build(w, cx)
}


impl Tdx {
    // ---- reading -------------------------------------------------------------------------------

    /// Judge whatever has not been judged. Runs after the Vault opens, a sync and an import.
    pub fn read_moods(&mut self, cx: &mut Context<Self>) {
        let v = &mut self.v;
        let Some(s) = v.safe.as_ref().filter(|_| v.mood.work.is_none()) else { return };
        let n = mood::left(&v.all, &v.mood.marks).len();
        if n == 0 {
            return;
        }
        let (key, path, all, mut marks) = (s.hex(), self.store.path.clone(), v.all.clone(), v.mood.marks.clone());
        let work = Work::new(n);
        let stop = work.stop.clone();
        v.mood.work = Some(work);
        let (tx, rx) = async_channel::unbounded::<Result<(usize, Option<Marks>), String>>();
        std::thread::spawn(move || {
            let r = (|| -> anyhow::Result<()> {
                let mut s = Store::open(&path)?;
                let safe = Safe::with_key(&s, &key)?;
                let mut h = Helper::start().ok_or(anyhow::anyhow!("the helper is missing from the app"))?;
                let mut bad = None;
                let r = mood::judge(&mut h, &all, &mut marks, &mut |m, done, total| {
                    // Often enough to watch it draw, seldom enough not to fill the log.
                    let save = done == total || (done > 0 && done % 100 == 0);
                    if save {
                        bad = mood::keep(&safe, &mut s, m).err();
                    }
                    tx.send_blocking(Ok((done, (save || done % 25 == 0).then(|| m.clone())))).ok();
                    bad.is_none() && !stop.load(Ordering::Relaxed)
                });
                if r.is_err() || stop.load(Ordering::Relaxed) {
                    mood::keep(&safe, &mut s, &marks)?;
                }
                bad.map_or(r, Err)
            })();
            if let Err(e) = r {
                tx.send_blocking(Err(e.to_string())).ok();
            }
        });
        cx.spawn(async move |t, cx| {
            let mut fine = true;
            while let Ok(m) = rx.recv().await {
                let go = t.update(cx, |t, cx| {
                    match m {
                        Ok((done, marks)) => {
                            if let Some(w) = &mut t.v.mood.work {
                                w.done = done;
                            }
                            if let Some(m) = marks.filter(|_| t.v.open()) {
                                t.v.mood.marks = m;
                                t.remood(cx);
                            }
                        }
                        Err(e) => {
                            fine = false;
                            if t.v.open() {
                                t.say(format!("Mood: {e}"), cx);
                            }
                        }
                    }
                    cx.notify();
                });
                if go.is_err() {
                    return;
                }
            }
            t.update(cx, |t, cx| {
                let stopped = t.v.mood.work.take().is_some_and(|w| w.stop.load(Ordering::Relaxed));
                t.sync();
                // Something may have come in while it was reading.
                if fine && !stopped {
                    t.read_moods(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Go through a whole export and tick the conversations about their own life.
    pub fn sort_export(&mut self, cx: &mut Context<Self>) {
        let Some((v, _)) = self.v.picks.as_ref().filter(|_| self.v.mood.sort.is_none()) else { return };
        let todo: Vec<(String, Vec<String>)> = v.iter().map(|c| (c.id.clone(), mood::gist(c))).filter(|c| !c.1.is_empty()).collect();
        let work = Work::new(todo.len());
        let stop = work.stop.clone();
        self.v.mood.sort = Some(work);
        let (tx, rx) = async_channel::unbounded::<Result<(usize, Option<String>), String>>();
        std::thread::spawn(move || {
            let Some(mut h) = Helper::start() else {
                tx.send_blocking(Err("the helper is missing from the app".into())).ok();
                return;
            };
            for (n, (id, gist)) in todo.into_iter().enumerate() {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let r = mood::personal(&mut h, &gist).map(|yes| (n + 1, yes.then_some(id))).map_err(|e| e.to_string());
                let bad = r.is_err();
                if tx.send_blocking(r).is_err() || bad {
                    return;
                }
            }
        });
        cx.spawn(async move |t, cx| {
            while let Ok(m) = rx.recv().await {
                let go = t.update(cx, |t, cx| {
                    match m {
                        Ok((done, id)) => {
                            if let Some(w) = &mut t.v.mood.sort {
                                w.done = done;
                                t.v.mood.sorted |= done == w.total;
                            }
                            if let (Some(id), Some((_, on))) = (id, &mut t.v.picks) {
                                on.insert(id);
                            }
                        }
                        Err(e) => t.say(e, cx),
                    }
                    cx.notify();
                });
                if go.is_err() {
                    return;
                }
            }
            t.update(cx, |t, cx| {
                t.v.mood.sort = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub fn stop_sort(&mut self) {
        if let Some(w) = self.v.mood.sort.as_ref() {
            w.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Work the page out again.
    pub fn remood(&mut self, cx: &mut Context<Self>) {
        let v = &mut self.v;
        v.mood.bits = mood::bits(&v.all);
        v.mood.tally = mood::tally(&v.mood.bits, &v.mood.marks, v.mood.from);
        if v.mood.fill.is_some() {
            self.restory(cx);
        }
        if self.v.part == Part::Mood {
            self.refill(cx);
        }
    }

    pub fn mood_months(&self) -> Vec<String> {
        self.v.mood.tally.months.keys().map(|d| d.to_string()).collect()
    }

    /// What was written in the chosen month, newest first.
    fn month_bits(&self, cx: &App) -> Vec<&Bit> {
        let Ok(m) = self.v.at[Part::Mood as usize].parse::<NaiveDate>() else { return vec![] };
        let q = self.v.find.read(cx).value().trim().to_lowercase();
        let from = self.v.mood.from;
        self.v
            .mood
            .bits
            .iter()
            .filter(|b| first(mood::date(b.at)) == m && self.v.mood.marks.get(&b.id).is_some_and(|x| x.p))
            .filter(|b| match from { From::All => true, From::Blog => b.n.is_none(), From::Chats => b.n.is_some() })
            .filter(|b| q.is_empty() || b.text.to_lowercase().contains(&q))
            .collect()
    }

    fn go_bit(&mut self, entry: &str, n: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.part(if n.is_some() { Part::Chats } else { Part::Blog }, window, cx);
        self.pick(entry, window, cx);
        if let Some(n) = n {
            self.v.talk.scroll_to(ListOffset { item_ix: n, offset_in_item: px(0.) });
        }
    }

    // ---- filling in the blog ---------------------------------------------------------------------

    pub fn open_fill(&mut self, cx: &mut Context<Self>) {
        self.v.mood.fill = Some(HashSet::new());
        self.v.mood.stories.clear();
        self.v.feed.reset(0);
        self.restory(cx);
    }

    pub fn shut_fill(&mut self, cx: &mut Context<Self>) {
        if self.v.mood.fill.take().is_some() {
            self.v.mood.stories.clear();
            self.v.feed.reset(0);
            self.refill(cx);
        }
    }

    /// The list again, keeping its place, with only what Find leaves.
    pub fn restory(&mut self, cx: &mut Context<Self>) {
        let q = self.v.find.read(cx).value().trim().to_lowercase();
        let v = &mut self.v;
        let mut s = mood::stories(&v.all, &v.mood.marks);
        s.retain(|b| q.is_empty() || b.text.to_lowercase().contains(&q));
        if s.len() != v.mood.stories.len() {
            let top = v.feed.logical_scroll_top();
            v.feed.reset(s.len());
            if top.item_ix < s.len() {
                v.feed.scroll_to(top);
            }
        }
        v.mood.stories = s;
        cx.notify();
    }

    fn take_fill(&mut self, cx: &mut Context<Self>) {
        let (Some(on), Some(s)) = (self.v.mood.fill.take(), &self.v.safe) else { return };
        let mut n = 0;
        self.v.mood.stories.clear();
        // All that is ticked, also what Find is hiding.
        for b in mood::stories(&self.v.all, &self.v.mood.marks).into_iter().filter(|b| on.contains(&b.id)) {
            let e = Entry { id: format!("{TOLD}{}", b.id), kind: "post".into(), title: reader::title_of(&b.text), day: mood::date(b.at).to_string(), body: b.text, about: b.entry, from: "ChatGPT".into(), at: b.at, changed: now_ms(), ..Default::default() };
            match s.put(&mut self.store, &e) {
                Ok(()) => n += 1,
                Err(e) => return self.say(format!("Could not save: {e}"), cx),
            }
        }
        self.v.feed.reset(0);
        self.reopen(cx).ok();
        self.sync();
        self.read_moods(cx);
        self.say(format!("{n} added, each on the day you wrote it. Only here; nothing went to Tumblr."), cx);
    }

    pub fn render_fill(&mut self, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let on = self.v.mood.fill.as_ref().map_or(0, HashSet::len);
        let n = self.v.mood.stories.len();
        let work = self.v.mood.work.clone();
        let head = div()
            .flex_none()
            .p_3()
            .flex()
            .gap_3()
            .items_center()
            .border_b_2()
            .border_color(k.ink)
            .bg(k.sheet)
            .child(div().flex_1().min_w_0().child(format!("{n} things you told ChatGPT and never posted. Tick the ones that belong on the blog; you can edit them after.")))
            .when(on > 0, |d| d.child(button("fill-go", format!("Add {on}"), k).on_click(cx.listener(|t, _, _, cx| t.take_fill(cx)))))
            .child(button("fill-no", "Cancel", k).on_click(cx.listener(|t, _, _, cx| t.shut_fill(cx))));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(head)
            .children(work.map(|w| div().flex_none().px_3().py_1().bg(k.today).text_color(black()).child(format!("Still reading, {} left. More will turn up here.", w.left()))))
            .child(list(self.v.feed.clone(), cx.processor(move |t, i: usize, _, cx| t.render_story(i, k, cx))).flex_1().w_full())
            .into_any_element()
    }

    fn render_story(&mut self, i: usize, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let Some(b) = self.v.mood.stories.get(i) else { return div().into_any_element() };
        let yes = self.v.mood.fill.as_ref().is_some_and(|f| f.contains(&b.id));
        let d = mood::date(b.at);
        let day = d.to_string();
        let posted = self.v.all.iter().any(|e| e.kind == "post" && e.day == day);
        let title = self.v.all.iter().find(|e| e.id == b.entry).map(|e| e.title.clone()).unwrap_or_default();
        let id = b.id.clone();
        div()
            .id(SharedString::from(format!("story-{id}")))
            .w_full()
            .px_4()
            .py_3()
            .flex()
            .gap_3()
            .border_b_1()
            .border_color(k.rule)
            .cursor_pointer()
            .when(yes, |d| d.bg(k.hover))
            .hover(|d| d.bg(k.hover))
            .child(div().mt(px(3.)).size(px(14.)).flex_none().border_2().border_color(k.ink).when(yes, |d| d.bg(k.go)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().flex().gap_2().items_center().child(chicago(d.format("%A %-d %B %Y").to_string())).child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(k.soft).child(format!("{}in “{title}”", if posted { "you also posted that day, " } else { "" }))))
                    .child(div().pt_1().text_size(px(14.)).line_height(px(21.)).child(line(&b.text, 420))),
            )
            .on_click(cx.listener(move |t, _, _, cx| {
                if let Some(f) = &mut t.v.mood.fill
                    && !f.remove(&id)
                {
                    f.insert(id.clone());
                }
                cx.notify()
            }))
            .into_any_element()
    }

    // ---- the page --------------------------------------------------------------------------------

    pub fn render_mood_rows(&self, k: Ink, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        self.month_bits(cx)
            .into_iter()
            .map(|b| {
                let m = self.v.mood.marks.get(&b.id).and_then(|x| x.m);
                let (entry, n) = (b.entry.clone(), b.n);
                div()
                    .id(SharedString::from(format!("mood-{}", b.id)))
                    .px_2()
                    .py(px(5.))
                    .flex()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(k.rule)
                    .cursor_pointer()
                    .hover(|d| d.bg(k.hover))
                    .tooltip(tip(format!("{}, {}. Click to read it.", if n.is_some() { "Told ChatGPT" } else { "On the blog" }, m.map_or("hard to say", |m| name(m as f32)))))
                    .child(div().size(px(10.)).flex_none().border_1().border_color(m.map_or(k.soft, |m| hue(m as f32, k))).when_some(m, |d, m| d.bg(hue(m as f32, k).opacity(if m.abs() == 1 { 0.45 } else { 1. }))))
                    .child(div().flex_1().min_w_0().truncate().child(line(&b.text, 80)))
                    .child(div().flex_none().text_size(px(11.5)).text_color(k.soft).child(mood::date(b.at).format("%-d %b").to_string()))
                    .on_click(cx.listener(move |t, _, w, cx| t.go_bit(&entry, n, w, cx)))
            })
            .collect()
    }

    pub fn render_mood(&mut self, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.v.mood.tally;
        let from = self.v.mood.from;
        let pickers = [(From::All, "Everything"), (From::Blog, "Blog"), (From::Chats, "ChatGPT")].map(|(f, s)| {
            button(SharedString::from(format!("from-{s}")), s, k).when(f == from, |d| d.bg(k.go).text_color(k.on_go)).on_click(cx.listener(move |t, _, _, cx| {
                t.v.mood.from = f;
                t.remood(cx);
                cx.notify()
            }))
        });
        let head = div().flex_none().h(px(44.)).px_4().flex().gap_2().items_center().border_b_1().border_color(k.rule).bg(k.sheet).child(pix("heart", 16.)).child(chicago("How it felt, month by month").text_size(px(14.))).child(div().flex_1()).children(pickers);
        let work = self.v.mood.work.clone().map(|w| {
            let stop = w.stop.clone();
            div().flex_none().px_4().py_1().flex().gap_3().items_center().bg(k.today).text_color(black()).child(div().flex_1().child(format!("Reading {} of {} on this Mac, {} left. It carries on if you leave.", (w.done + 1).min(w.total), w.total, w.left()))).child(div().id("mood-stop").cursor_pointer().child(chicago("Stop")).on_click(move |_, _, _| stop.store(true, Ordering::Relaxed)))
        });
        let (Some(a), Some(z)) = (t.months.keys().next().copied(), t.months.keys().last().copied()) else {
            let more = if self.v.mood.work.is_some() { "The first months show up in a moment." } else { "It is drawn from your posts and the ChatGPT conversations you bring in." };
            return div().size_full().flex().flex_col().child(head).children(work).child(self.nothing("heart", "Nothing to draw yet", more, k).flex_1()).into_any_element();
        };
        let most = t.months.values().map(|s| s.mean.abs()).fold(1f32, f32::max);
        const HALF: f32 = 120.;
        let at = self.v.at[Part::Mood as usize].clone();
        let mut years: BTreeMap<i32, Vec<NaiveDate>> = BTreeMap::new();
        let mut m = a;
        while m <= z {
            years.entry(m.year()).or_default().push(m);
            m = next(m);
        }
        let side = |s: &'static str| div().absolute().right(px(8.)).text_size(px(11.)).text_color(k.soft).child(s);
        let plot = div()
            .flex_none()
            .h(px(HALF * 2.))
            .flex()
            .child(div().relative().w(px(56.)).h_full().flex_none().child(side("good").top_0()).child(side("flat").top(px(HALF - 8.))).child(side("low").bottom_0()))
            .child(
                div().relative().flex_1().min_w_0().h_full().flex().child(div().absolute().left_0().right_0().top(px(HALF)).h(px(1.)).bg(k.soft)).children(years.values().flatten().map(|m| {
                    let s = t.months.get(m).copied();
                    let id = m.to_string();
                    let on = id == at;
                    let label = match s {
                        Some(s) => format!("{}: {} ({:+.1}), {} day{} written", m.format("%B %Y"), name(s.mean), s.mean, s.n, if s.n == 1 { "" } else { "s" }),
                        None => format!("{}: nothing written", m.format("%B %Y")),
                    };
                    div()
                        .id(SharedString::from(format!("mm-{id}")))
                        .relative()
                        .flex_1()
                        .min_w(px(2.))
                        .h_full()
                        .when(on, |d| d.bg(k.hover))
                        .hover(|d| d.bg(k.hover))
                        .tooltip(tip(label))
                        .when_some(s, |d, s| {
                            // A month exactly in the middle still shows that something was written.
                            let h = (s.mean.abs() / most * (HALF - 6.)).max(2.);
                            let bar = div().absolute().left(px(1.)).right(px(1.)).h(px(h)).bg(hue(s.mean, k).opacity(if s.n < 3 { 0.4 } else { 1. }));
                            d.cursor_pointer().child(if s.mean > 0. { bar.bottom(px(HALF)) } else { bar.top(px(HALF + 1.)) }).on_click(cx.listener(move |t, _, _, cx| {
                                t.v.at[Part::Mood as usize] = id.clone();
                                cx.notify()
                            }))
                        })
                })),
            );
        let under = div().flex_none().flex().pl(px(56.)).children(years.iter().map(|(y, m)| {
            let mut d = div().min_w_0().overflow_hidden().whitespace_nowrap().border_l_1().border_color(k.rule).pl_1().text_size(px(11.)).text_color(k.soft).child(if m.len() > 3 || (m.len() > 1 && years.len() < 8) { y.to_string() } else { String::new() });
            d.style().flex_grow = Some(m.len() as f32);
            d.style().flex_basis = Some(relative(0.).into());
            d
        }));

        // The chosen month, a square for each day.
        let one = at.parse::<NaiveDate>().ok().map(|m| {
            let s = t.months.get(&m).copied().unwrap_or_default();
            let days: Vec<_> = m.iter_days().take_while(|d| d.month() == m.month()).map(|d| {
                let s = t.days.get(&d).copied();
                let there = self.v.mood.bits.iter().find(|b| mood::date(b.at) == d && self.v.mood.marks.get(&b.id).is_some_and(|x| x.p) && match from { From::All => true, From::Blog => b.n.is_none(), From::Chats => b.n.is_some() }).map(|b| (b.entry.clone(), b.n));
                div()
                    .id(SharedString::from(format!("md-{d}")))
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(10.))
                    .bg(k.hover)
                    .text_color(k.soft)
                    .when_some(s, |x, s| x.bg(hue(s.mean, k).opacity(0.35 + 0.3 * s.mean.abs())).text_color(k.ink).tooltip(tip(format!("{}: {}, {} thing{} written", d.format("%A %-d %B"), name(s.mean), s.n, if s.n == 1 { "" } else { "s" }))))
                    .child(d.day().to_string())
                    .when_some(there, |x, (e, n)| x.cursor_pointer().on_click(cx.listener(move |t, _, w, cx| t.go_bit(&e, n, w, cx))))
            }).collect();
            div().pt_4().flex().flex_col().gap_2().child(chicago(format!("{}: {}", m.format("%B %Y"), name(s.mean))).text_size(px(15.))).child(div().flex().flex_wrap().gap(px(2.)).children(days)).child(div().text_size(px(12.)).text_color(k.soft).child("What you wrote that month is on the left."))
        });

        // Only months with enough in them are worth naming.
        let solid: Vec<_> = t.months.iter().filter(|m| m.1.n >= 3).collect();
        let mut facts: Vec<String> = vec![];
        let far = |best: bool| solid.iter().max_by(|a, b| if best { a.1.mean.total_cmp(&b.1.mean) } else { b.1.mean.total_cmp(&a.1.mean) }).map(|m| (*m.0, m.1.mean));
        if solid.len() >= 4
            && let (Some(b), Some(w)) = (far(true), far(false))
        {
            facts.push(format!("Brightest month: {}. Hardest: {}.", b.0.format("%B %Y"), w.0.format("%B %Y")));
        }
        if t.night.n >= 10 && t.day.n >= 10 && (t.night.mean - t.day.mean).abs() >= 0.2 {
            facts.push(format!("What you write between midnight and five is {} than the rest.", if t.night.mean < t.day.mean { "lower" } else { "brighter" }));
        }
        let mean = |from: NaiveDate, to: NaiveDate| {
            let v: Vec<f32> = t.days.range(from..to).map(|d| d.1.mean).collect();
            (v.len() >= 15).then(|| v.iter().sum::<f32>() / v.len() as f32)
        };
        if let Ok(now) = self.today.parse::<NaiveDate>() {
            let y = |n: u64| now - chrono::Days::new(365 * n);
            if let (Some(a), Some(b)) = (mean(y(1), now + chrono::Days::new(1)), mean(y(2), y(1))) {
                let by = a - b;
                facts.push(if by.abs() < 0.15 { "The last year reads about the same as the one before.".into() } else { format!("The last year reads {} than the one before.", if by > 0. { "brighter" } else { "lower" }) });
            }
        }
        let key = |c: Hsla, s: &'static str| div().flex().gap_1().items_center().child(div().size(px(10.)).bg(c)).child(s);
        let legend = div().pt_2().pl(px(56.)).flex().flex_wrap().gap_4().text_size(px(12.)).text_color(k.soft).child(key(hue(1., k), "more good than bad")).child(key(hue(-1., k), "more bad than good")).child(key(k.soft.opacity(0.4), "pale: one or two days written"));
        let unsure = if t.unsure > 0 { format!(" It could not say for {}, so they are left out.", t.unsure) } else { String::new() };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(head)
            .children(work)
            .child(
                div().id("mood-page").flex_1().min_h_0().overflow_y_scroll().p_4().child(plot).child(under).child(legend).children(one).when(!facts.is_empty(), |d| d.child(div().pt_4().flex().flex_col().gap_1().child(chicago("Over all of it").text_size(px(15.))).children(facts))).child(
                    div().pt_4().max_w(px(640.)).text_size(px(12.)).text_color(k.soft).child(format!("This is the mood of what you wrote, not of your life: people write more on bad days, and a blog and a chat are different places, so compare like with like using the buttons above. A small model on this Mac made each call and gets some wrong.{unsure}")),
                ),
            )
            .into_any_element()
    }

    /// What a post made from a chat has under it.
    pub fn told_buttons(&self, e: &Entry, k: Ink, cx: &mut Context<Self>) -> Div {
        let (id, body, chat, msg) = (e.id.clone(), e.body.clone(), e.about.clone(), e.id.strip_prefix(TOLD).unwrap_or("").to_string());
        div()
            .flex()
            .gap_2()
            .child(button(SharedString::from(format!("ed-{id}")), "Edit", k).on_click(cx.listener({
                let (id, body) = (id.clone(), body.clone());
                move |t, _, w, cx| t.edit_post(&id, &body, w, cx)
            })))
            .child(button(SharedString::from(format!("gc-{id}")), "The chat", k).on_click(cx.listener(move |t, _, w, cx| {
                let n = t.v.all.iter().find(|e| e.id == chat).and_then(|e| e.talk.iter().position(|m| m.id == msg));
                t.go_bit(&chat, n.or(Some(0)), w, cx)
            })))
            .child(button(SharedString::from(format!("cp-{id}")), "Copy", k).on_click(cx.listener(move |t, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(body.clone()));
                t.say("Copied. On Tumblr you can set the post's date to the day it was written.", cx)
            })))
    }
}
