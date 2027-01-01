//! Things that sit on top: the palette, the open task, the shortcuts, and Pi.

use crate::{app::{*, View}, docview, keys::KEYS, pix::{self, tile}, theme::*};
use gpui_kit::{component::input::{Input, Textarea}, prelude::FluentBuilder, *};
use serde_json::json;
use tdx_core::{model::*, models::{Choice, short}, parse};

pub struct Row {
    pub label: String,
    pub right: String,
    pub act: Act,
    pub icon: Option<(String, Option<&'static str>)>,
}

#[derive(Clone)]
pub enum Act {
    Cmd(&'static str),
    Open(String),
    /// A note, by its path in the vault.
    File(String),
    Cat(String, Option<&'static str>),
    Icon(String, String),
    Add(String),
    Tag(String, String, bool),
    When(String, parse::Parsed),
    Unschedule(String),
    Set(String, &'static str, serde_json::Value),
    Mind(bool, Choice),
    /// Another folder, in the same list.
    Folder(String),
    /// The same words, looked for everywhere.
    All,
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

/// How well a name answers what was typed: every word must be in it, in any order. Whole
/// pieces beat letters picked out in order, which beat the same with one letter wrong.
fn fuzzy(hay: &str, q: &str) -> Option<i32> {
    let h: Vec<char> = hay.to_lowercase().chars().collect();
    let edge = |i: usize| i == 0 || !h[i - 1].is_alphanumeric();
    let one = |w: &[char]| -> Option<i32> {
        let whole = h.windows(w.len()).enumerate().filter(|x| x.1 == w).map(|(i, _)| if i == 0 { 100 } else if edge(i) { 90 } else { 60 }).max();
        // From each place it could begin: letters that start a word are free, gaps cost.
        whole.or_else(|| {
            (0..h.len())
                .filter(|s| w.len() > 1 && h[*s] == w[0])
                .filter_map(|s| {
                    let (mut at, mut cost) = (s, if edge(s) { 0 } else { 6 });
                    for c in &w[1..] {
                        let next = (at + 1..h.len()).find(|i| h[*i] == *c)?;
                        cost += if next == at + 1 { 0 } else if edge(next) { 2 } else { 3 + (next - at) as i32 };
                        at = next;
                    }
                    Some(45 - cost).filter(|s| *s > 0)
                })
                .max()
        })
    };
    let mut all = 0;
    let mut n = 0;
    for w in q.split_whitespace() {
        let w: Vec<char> = w.to_lowercase().chars().collect();
        let slip = || (w.len() > 3).then(|| (0..w.len()).filter_map(|i| one(&[&w[..i], &w[i + 1..]].concat())).max()).flatten().map(|s| (s / 3).max(1));
        all += one(&w).or_else(slip)?;
        n += 1;
    }
    Some(if n == 0 { 0 } else { all / n })
}

impl Tdx {
    fn file_row(&self, path: &str) -> Row {
        let page = self.pages.iter().find(|p| p.0 == path);
        let icon = page.map_or(if path.ends_with(".canvas") { "canvas" } else if self.shut_note(path) { "lock" } else { "doc" }, |p| &p.2);
        let dir = path.rsplit_once('/').map_or("", |d| d.0);
        Row { label: page.map_or(tdx_core::vault::stem(path), |p| &p.1).into(), right: if page.is_some() { "view".into() } else { dir.into() }, act: Act::File(path.into()), icon: Some((icon.into(), None)) }
    }

    pub fn pal_rows(&self, cx: &App) -> Vec<Row> {
        let Some(p) = &self.pal else { return vec![] };
        let raw = self.input.read(cx).value().trim().to_string();
        let q = raw.to_lowercase();
        let row = |label: String, right: String, act: Act| Row { label, right, act, icon: None };
        match &p.kind {
            Pal::Commands => {
                let mut v: Vec<(i32, Row)> = KEYS
                    .iter()
                    .filter(|k| !k.2.is_empty() && !matches!(k.0, "vault" | "palette" | "commands"))
                    .map(|k| (k.0, self.called(k.0)))
                    .filter(|k| !k.1.is_empty())
                    .filter_map(|(c, name)| Some((if q.is_empty() { 0 } else { score(name, &q)? + 10 }, row(name.to_string(), self.key(c), Act::Cmd(c)))))
                    .collect();
                if q.is_empty() {
                    const FIRST: [&str; 6] = ["new-inbox", "files", "today", "ask", "sweep", "help"];
                    v.sort_by_key(|(_, r)| if let Act::Cmd(c) = &r.act { FIRST.iter().position(|f| f == c).unwrap_or(9) } else { 9 });
                } else {
                    for i in self.b.items.values() {
                        let s = score(&i.title, &q).or_else(|| (q.len() > 3 && i.body.to_lowercase().contains(&q)).then_some(3));
                        if let Some(s) = s {
                            let right = if !i.open() { "done".into() } else if let Some(d) = &i.due_date { short_date(d, &self.today) } else { i.kind.clone() };
                            v.push((s - if i.open() { 0 } else { 40 }, Row { icon: Some(self.face(i)), ..row(i.title.clone(), right, Act::Open(i.id.clone())) }));
                        }
                    }
                    for f in self.files.iter().filter(|f| !tdx_core::vault::is_image(&f.path)) {
                        if let Some(s) = score(f.name(), &q) {
                            v.push((s - 5, self.file_row(&f.path)));
                        }
                    }
                    // What the words and the meaning found, once the background search answers.
                    if self.find.1 == raw {
                        for (n, h) in self.find.2.iter().enumerate() {
                            let known = |a: &Act| matches!(a, Act::Open(i) if h.key.strip_prefix("item:") == Some(i)) || matches!(a, Act::File(p) if *p == h.key);
                            // A locked note must not say what is in it, and three letters mean nothing.
                            if v.iter().any(|x| known(&x.1.act)) || self.shut_note(&h.key) || q.len() < 4 {
                                continue;
                            }
                            match h.key.strip_prefix("item:") {
                                Some(id) => {
                                    if let Some(i) = self.b.item(id) {
                                        v.push((45 - n as i32, Row { icon: Some(self.face(i)), ..row(i.title.clone(), "related".into(), Act::Open(id.into())) }));
                                    }
                                }
                                None => v.push((45 - n as i32, Row { right: "inside".into(), ..self.file_row(&h.key) })),
                            }
                        }
                    }
                    v.sort_by_key(|(s, r)| (-s, r.label.len(), r.label.clone()));
                    v.truncate(14);
                    let pa = parse::parse(&raw, now_local());
                    let when = pa.date.map(|d| short_date(&d.to_string(), &self.today)).unwrap_or("inbox".into());
                    let at = pa.time.as_deref().map(|t| format!(" {}", parse::format_time(t))).unwrap_or_default();
                    // A strong match comes first; otherwise what you typed is a new task.
                    let strong = v.first().is_some_and(|x| x.0 >= 80);
                    v.insert(if strong { v.len() } else { 0 }, (0, row(format!("Add “{}”", pa.title), format!("{when}{at}"), Act::Add(raw))));
                }
                v.into_iter().map(|x| x.1).collect()
            }
            Pal::Files => {
                // Nothing typed: the notes used last, the one before this first.
                let here = self.note_path().filter(|_| self.view == View::Notes);
                let used = |p: &str| self.recent.iter().position(|r| matches!(r, crate::lists::Place::Note(n) if n == p)).unwrap_or(99);
                let mut v: Vec<(i32, usize, i64, &str)> = self
                    .files
                    .iter()
                    .filter(|f| !tdx_core::vault::is_image(&f.path) && (!q.is_empty() || here != Some(f.path.as_str())))
                    .filter_map(|f| Some((fuzzy(f.name(), &q).into_iter().chain(fuzzy(&f.path, &q).filter(|s| *s >= 50).map(|s| s - 30)).max()?, used(&f.path), f.mtime, f.path.as_str())))
                    .collect();
                v.sort_by_key(|x| (-x.0, x.1, -x.2));
                // Words inside notes come after names. A locked note must not say what is in it.
                let mut inside: Vec<&str> = vec![];
                if self.find.1 == raw && q.len() > 3 {
                    inside = self.find.2.iter().map(|h| h.key.as_str()).filter(|p| !p.starts_with("item:") && !self.shut_note(p) && !v.iter().any(|x| x.3 == *p && x.0 >= 60)).take(5).collect();
                }
                // What is only half like the words gives way to notes that have them.
                v.retain(|x| x.0 >= 30 || !inside.contains(&x.3));
                v.truncate(if q.is_empty() { 11 } else { 10 - inside.len() });
                let mut v: Vec<Row> = v.into_iter().map(|x| self.file_row(x.3)).collect();
                v.extend(inside.into_iter().map(|p| Row { right: "inside".into(), ..self.file_row(p) }));
                if !q.is_empty() {
                    v.push(Row { icon: Some(("plus".into(), None)), ..row(format!("New note “{raw}”"), String::new(), Act::File(format!("+{raw}"))) });
                }
                if self.view == View::Notes {
                    v.push(Row { icon: Some(("search".into(), None)), ..row(if q.is_empty() { "Tasks and commands".into() } else { format!("“{raw}” in tasks and commands") }, self.key("palette"), Act::All) });
                }
                v
            }
            Pal::Folder(dir) => {
                let (dirs, notes) = tdx_core::vault::inside(&self.files, dir);
                let under = |d: &str| if dir.is_empty() { d.to_string() } else { format!("{dir}/{d}") };
                let hit = |n: &str| fuzzy(n, &q).is_some();
                let mut v = vec![];
                if q.is_empty() && !dir.is_empty() {
                    let up = dir.rsplit_once('/').map_or("", |d| d.0);
                    v.push(Row { icon: Some(("back".into(), None)), ..row(if up.is_empty() { "All notes".into() } else { up.rsplit('/').next().unwrap_or(up).to_string() }, "⌫".into(), Act::Folder(up.into())) });
                }
                v.extend(dirs.iter().filter(|d| hit(d)).map(|d| {
                    let p = under(d);
                    let n = self.files.iter().filter(|f| f.path.strip_prefix(&p).is_some_and(|r| r.starts_with('/'))).count();
                    Row { icon: Some(("folder".into(), None)), ..row(d.clone(), n.to_string(), Act::Folder(p)) }
                }));
                v.extend(notes.iter().filter(|p| !tdx_core::vault::is_image(p) && hit(tdx_core::vault::stem(p))).map(|p| Row { right: if self.note_path() == Some(p) { "here".into() } else { String::new() }, ..self.file_row(p) }));
                if !q.is_empty() {
                    v.push(row(format!("New note “{raw}” here"), String::new(), Act::File(format!("+{}", under(&raw)))));
                }
                v
            }
            Pal::Model(h) => {
                let m = self.mind(*h);
                let (picked, lately) = (&self.lay.minds[*h as usize], &self.lay.lately);
                let mut v: Vec<(i32, usize, Row)> = m.models.iter().filter_map(|x| {
                    let full = format!("{}/{}", x.provider, x.id);
                    let s = if q.is_empty() { 0 } else { score(&x.id, &q).max(score(&x.name, &q))?.max(1) };
                    let now = m.now.model == x.id && m.now.provider == x.provider;
                    let near = if now { 0 } else { lately.iter().position(|l| *l == full).map_or(if x.plan { 50 } else { 99 }, |i| i + 1) };
                    let size = if x.window > 0 { short(x.window) } else { String::new() };
                    let right = [size, x.price()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                    Some((s, near, Row { icon: Some((if now { "check" } else if near < 50 { "clock" } else { "agent" }.into(), None)), ..row(x.id.clone(), right, Act::Mind(*h, Choice { provider: x.provider.clone(), model: x.id.clone(), effort: picked.effort.clone() })) }))
                }).collect();
                v.sort_by_key(|x| (-x.0, x.1));
                let mut v: Vec<Row> = v.into_iter().map(|x| x.2).collect();
                if m.models.is_empty() {
                    v.push(row(if self.agent.asking[*h as usize] { "Asking which models there are…" } else { "It gave no list of models" }.into(), String::new(), Act::Nothing));
                }
                if q.is_empty() && !picked.model.is_empty() {
                    v.push(row(format!("Leave it to {}", if *h { "Hermes" } else { "Pi" }), String::new(), Act::Mind(*h, Choice { effort: picked.effort.clone(), ..Default::default() })));
                }
                v
            }
            Pal::Effort(h) => {
                let picked = self.lay.minds[*h as usize].clone();
                let now = &self.mind(*h).now.effort;
                self.efforts(*h).into_iter().filter(|e| q.is_empty() || e.contains(&q)).map(|e| row(e.clone(), if *now == e { "✓".into() } else { String::new() }, Act::Mind(*h, Choice { effort: e, ..picked.clone() }))).collect()
            }
            Pal::Category(id) => {
                let now = self.b.item(id).and_then(|i| self.b.cat(i)).map(|c| c.0);
                CATS.iter()
                    .filter(|c| q.is_empty() || c.1.to_lowercase().contains(&q))
                    .map(|c| Row { icon: Some((c.3.into(), Some(c.2))), ..row(c.1.into(), if now == Some(c.0) { "✓".into() } else { String::new() }, Act::Cat(id.clone(), Some(c.0))) })
                    .chain([row("None".into(), String::new(), Act::Cat(id.clone(), None))])
                    .collect()
            }
            Pal::Icon(id) => {
                let col = self.b.item(id).and_then(|i| self.b.cat(i)).map(|c| c.2);
                pix::names().into_iter().filter(|n| q.is_empty() || n.contains(&q)).map(|n| Row { icon: Some((n.into(), col)), ..row(n.into(), String::new(), Act::Icon(id.clone(), n.into())) }).collect()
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
        let keep = matches!(a, Act::Tag(..) | Act::Folder(_) | Act::All | Act::Nothing);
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
            Act::File(p) => match p.strip_prefix('+') {
                Some(name) => self.new_note(name, window, cx),
                None => self.open_file(&p, window, cx),
            },
            Act::Cat(id, c) => {
                self.act(cx, |s| s.set_category(&id, c));
            }
            Act::Icon(id, n) => {
                self.act(cx, |s| s.edit(&id, "icon", &[("icon", json!(n))]));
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
            Act::Folder(d) => {
                let at = self.pal.as_ref().and_then(|p| p.at);
                self.open_pal(Pal::Folder(d), at, window, cx)
            }
            Act::Mind(h, c) => self.set_mind(h, c, cx),
            Act::All => self.run("commands", window, cx),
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
        let w = if matches!(p.kind, Pal::Folder(_)) { 380. } else if p.at.is_some() { 240. } else { 560. };
        let (x, y) = match p.at {
            Some(a) => (f32::from(a.x).min(f32::from(view.width) - w - 8.), (f32::from(a.y) + 12.).min(f32::from(view.height) - 260.)),
            None => ((f32::from(view.width) - w) / 2., 90.),
        };
        // Tall lists scroll by keeping the selected row inside a 12-row window.
        let from = sel.saturating_sub(11);
        let title = match &p.kind {
            Pal::Commands | Pal::Files | Pal::Model(_) | Pal::Effort(_) => None,
            Pal::Folder(d) => Some(if d.is_empty() { "All notes".into() } else { d.replace('/', "  /  ") }),
            Pal::Tag(i) | Pal::When(i) | Pal::Deadline(i) | Pal::Estimate(i) | Pal::Category(i) | Pal::Icon(i) => self.b.item(i).map(|i| i.title.clone()),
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
                        .bg(k.sheet)
                        .border_2()
                        .border_color(k.ink)
                        .shadow_lg()
                        .occlude()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .capture_key_down(cx.listener(move |t, e: &KeyDownEvent, w, cx| {
                            let s = &e.keystroke;
                            let up = match t.pal.as_ref().map(|p| &p.kind) {
                                Some(Pal::Folder(d)) if s.key == "backspace" && !d.is_empty() && t.input.read(cx).value().is_empty() => Some(d.rsplit_once('/').map_or(String::new(), |d| d.0.into())),
                                _ => None,
                            };
                            if let Some(d) = up {
                                cx.stop_propagation();
                                return t.pal_pick(Act::Folder(d), w, cx);
                            }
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
                                .items_center()
                                .when(i == sel, |d| d.bg(k.go).text_color(k.on_go))
                                .when(i != sel, |d| d.hover(|d| d.bg(k.hover)))
                                .children(r.icon.map(|(n, c)| tile(&n, c, 20., k)))
                                .child(div().flex_1().min_w_0().truncate().child(r.label))
                                .child(div().flex_none().text_color(if i == sel { k.on_go } else { k.soft }).child(r.right))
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
                .child(div().flex_1().min_w_0().when(v.is_empty(), |d| d.text_color(k.faint)).child(if v.is_empty() { "Add".into() } else { v }))
                .child(div().text_color(k.faint).child(self.key(cmd)))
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
        let (since, raw) = (d.since, d.raw.clone());
        let mut time = if running { format!("{} focused, running", clock(ms)) } else if ms > 0 { format!("{} focused", clock(ms)) } else { String::new() };
        if let Some(s) = since {
            // Elapsed is not effort, so the two never share a number.
            time += &format!("{}started {}", if time.is_empty() { "" } else { " · " }, short_date(&chrono::DateTime::from_timestamp_millis(s).unwrap_or_default().with_timezone(&chrono::Local).date_naive().to_string(), &self.today));
        }
        let (icon, colour) = self.face(&i);
        let cat = self.b.cat(&i).map(|c| c.1.to_string() + if i.auto { "  (guessed)" } else { "" }).unwrap_or_default();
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
                .bg(k.sheet)
                .border_l_2()
                .border_color(k.ink)
                .flex()
                .flex_col()
                .child(
                    div().px_2().pt_2().flex().items_center().gap_1().child(div().id("face").cursor_pointer().child(tile(&icon, colour, 40., k)).on_click(cx.listener(|t, _, w, cx| t.run("icon", w, cx)))).when(i.is_task(), |d| d.child(div().pl_1().child(self.check(&i, k.soft, k, cx)))).child(div().flex_1().child(Input::new(&d.title).appearance(false).bordered(false).text_size(px(17.)))).child(
                        div().id("close").px_2().cursor_pointer().hover(|d| d.bg(k.ink).text_color(k.paper)).child("×").on_click(cx.listener(|t, _, w, cx| t.close_detail(w, cx))),
                    ),
                )
                .when(i.is_task(), |d| {
                    let running = self.b.running.as_ref().is_some_and(|r| r.0 == i.id);
                    let act = |name: &'static str, icon: &'static str, cmd: &'static str, on: bool| {
                        div().id(name).px_2().h(px(26.)).flex().gap_1().items_center().border_1().border_color(if on { k.go } else { k.rule }).cursor_pointer().when(on, |d| d.bg(k.go).text_color(k.on_go)).when(!on, |d| d.hover(|d| d.bg(k.hover))).child(crate::pix::pix(icon, 16.)).child(chicago(name)).tooltip(self.tip(cmd)).on_click(cx.listener(move |t, _, w, cx| t.run(cmd, w, cx)))
                    };
                    d.child(div().px_3().pt_2().flex().flex_wrap().gap_1().child(act(if running { "Stop" } else { "Start" }, "clock", "timer", running)).child(act("Urgent", "warning", "urgent", i.urgent)).child(act("Important", "star", "important", i.important)).child(act("Delete", "trash", "delete", false)))
                })
                .child(
                    div().py_1().border_b_1().border_color(k.rule)
                        .child(fact("When", when, "when", cx))
                        .child(fact("Deadline", i.deadline.as_ref().map(|d| short_date(d, &self.today)).unwrap_or_default(), "deadline", cx))
                        .child(fact("Estimate", i.estimate.map(|e| clock(e * 60_000)).unwrap_or_default(), "estimate", cx))
                        .child(fact("Time", time, "timer", cx))
                        .child(fact("Category", cat, "category", cx))
                        .child(fact("Lists", self.b.tags(&i.id).iter().map(|l| l.name.clone()).collect::<Vec<_>>().join(", "), "tag", cx))
                        .child(fact("Subtasks", kids.len().checked_sub(1).map(|n| (n + 1).to_string()).unwrap_or_default(), "sub", cx))
                        .children(kids.iter().filter_map(|c| self.b.item(c)).map(|c| div().px_3().pl(px(105.)).py(px(2.)).flex().gap_2().child(self.check(c, k.soft, k, cx)).child(div().text_color(if c.open() { k.ink } else { k.faint }).child(c.title.clone()))))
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
                    div().flex_1().min_h_0().px_1().relative().child(Textarea::new(&d.body).appearance(false).bordered(false).h(relative(1.))).children(self.pen_caret(&d.body, k.go)).into_any_element()
                })
                .children(raw.filter(|r| r.trim() != i.title).map(|r| div().id("raw").max_h(px(120.)).overflow_y_scroll().px_3().py_2().border_t_1().border_color(k.rule).text_color(k.soft).text_size(px(12.5)).child(chicago("As you said it")).child(r)))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn fuzzy_finds_what_was_meant() {
        let best = |q: &str| {
            let mut v: Vec<_> = ["Kite camera", "Wind notes", "Trapping Rain Water", "LRU cache", "Received mail", "Café plan", "Course Schedule"].into_iter().filter_map(|n| Some((fuzzy(n, q)?, n))).collect();
            v.sort_by_key(|x| -x.0);
            v.first().map(|x| x.1)
        };
        for (q, n) in [("kite", "Kite camera"), ("cam", "Kite camera"), ("ktcm", "Kite camera"), ("trw", "Trapping Rain Water"), ("water rain", "Trapping Rain Water"), ("recieved", "Received mail"), ("cahce", "LRU cache"), ("café", "Café plan"), ("CRS", "Course Schedule")] {
            assert_eq!(best(q), Some(n), "{q}");
        }
        assert_eq!(best("zzz"), None);
        assert_eq!(best("kite xylophone"), None);
        assert_eq!(fuzzy("anything", ""), Some(0));
        assert_eq!(fuzzy("", "a"), None);
        assert!(fuzzy("Kite", "kite") > fuzzy("My kite", "kite") && fuzzy("My kite", "kite") > fuzzy("Skiter", "kite"));
    }
}
