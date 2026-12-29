//! Drawing the notes that are views (see `core/src/views.rs`): tables, boards, lists and a
//! review deck over other notes. Every edit is one line in the record's own file.

use crate::{app::{*, View}, docview, keys::run, motion::Tap, pix::pix, theme::*};
use gpui_kit::{component::{input::Input, native_menu::NativeMenu}, prelude::FluentBuilder, *};
use serde_json::{Value, json};
use tdx_core::{model::short_date, vault::{self, File, Saved, Vault, hash}, views::{Rec, Spec, fill, is_view, set_front}};

pub struct Page {
    path: String,
    pub spec: Spec,
    look: usize,
    recs: Vec<Rec>,
    deck: Option<Deck>,
}

struct Deck {
    left: Vec<Rec>,
    shown: bool,
    total: usize,
}

/// A record being dragged between columns.
#[derive(Clone)]
struct RecDrag(String, String);
struct RecGhost(String);
impl Render for RecGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = Ink::of(cx);
        div().pl(px(12.)).pt(px(8.)).child(div().p_2().max_w(px(220.)).bg(k.sheet).border_2().border_color(k.ink).text_color(k.ink).truncate().child(self.0.clone()))
    }
}

const GRADES: [(&str, &str, &str); 4] = [("Again", "red", "1"), ("Hard", "orange", "2"), ("Good", "green", "3"), ("Easy", "blue", "4")];
pub const SHIPPED: [(&str, &str, &str); 2] = [("LeetCode", "terminal", include_str!("../../docs/views/LeetCode.md")), ("Job Applications", "briefcase", include_str!("../../docs/views/Job Applications.md"))];

impl Page {
    pub fn open(path: &str, text: &str) -> Option<Self> {
        Some(Self { path: path.into(), spec: Spec::parse(path, text)?, look: 0, recs: vec![], deck: None })
    }
}

/// Views live in the vault's `Views` folder, so finding them reads only that.
pub fn pages(v: &Vault, files: &[File]) -> Vec<(String, String, String)> {
    files
        .iter()
        .filter(|f| f.path.starts_with("Views/") && f.path.ends_with(".md"))
        .filter_map(|f| {
            let t = v.read(&f.path).ok().filter(|t| is_view(t))?;
            let s = Spec::parse(&f.path, &t)?;
            Some((f.path.clone(), s.title, if crate::pix::has(&s.icon) { s.icon } else { "board".into() }))
        })
        .collect()
}

/// The same value always gets the same colour; words that mean good or bad get theirs.
fn shade(v: &str, options: &[String]) -> &'static str {
    match v.to_lowercase().as_str() {
        "easy" | "solved" | "offer" | "done" | "yes" => "green",
        "medium" | "helped" | "oa" => "orange",
        "hard" | "rejected" | "no" => "red",
        "todo" | "saved" => "slate",
        "applied" => "blue",
        "interview" => "purple",
        _ => ["cyan", "blue", "purple", "pink", "teal", "orange", "green", "yellow"][options.iter().position(|o| o == v).unwrap_or(v.len()) % 8],
    }
}

impl Tdx {
    fn page(&self) -> Option<&Page> {
        self.n.note.as_ref().filter(|n| n.reading)?.page.as_ref()
    }
    fn page_mut(&mut self) -> Option<&mut Page> {
        self.n.note.as_mut()?.page.as_mut()
    }

    pub fn load_page(&mut self, cx: &mut Context<Self>) {
        let (Some(v), Some(p)) = (self.vault.clone(), self.page()) else { return };
        let recs = p.spec.records(&v, &self.files, &p.path, &self.today);
        if let Some(p) = self.page_mut() {
            p.recs = recs;
        }
        cx.notify();
    }

    pub fn ship_view(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(v), Some((name, _, text))) = (self.vault.clone(), SHIPPED.get(n)) else { return };
        let p = format!("Views/{name}.md");
        if !v.root.join(&p).exists() {
            if let Err(e) = v.write(&p, text, None) {
                return self.say(e.to_string(), cx);
            }
            self.added(&p);
            self.pages = pages(&v, &self.files);
        }
        self.open_file(&p, window, cx);
    }

    fn set_fields(&mut self, path: &str, set: Vec<(String, Value)>, cx: &mut Context<Self>) {
        let Some(v) = self.vault.clone() else { return };
        let r = v.read(path).and_then(|t| {
            let mut new = t.clone();
            for (k, x) in &set {
                new = set_front(&new, k, x);
            }
            v.write(path, &new, Some(&hash(&t)))
        });
        match r {
            Ok(Saved::Ok(_)) => {
                if let Some(r) = self.page_mut().and_then(|p| p.recs.iter_mut().find(|r| r.path == path)) {
                    r.f.extend(set);
                }
            }
            Ok(_) => self.say("That note changed while you were editing it. Try again", cx),
            Err(e) => self.say(e.to_string(), cx),
        }
        cx.notify();
    }

    pub fn commit_record(&mut self, line: &str, cx: &mut Context<Self>) {
        let today = self.today.clone();
        let (Some(v), Some(p)) = (self.vault.clone(), self.page()) else { return };
        let (name, text) = p.spec.record(line, &today);
        let path = v.fresh(&p.spec.folder, &name, "md");
        match v.write(&path, &text, None) {
            Ok(_) => {
                self.added(&path);
                self.load_page(cx);
                self.tap(Tap::Land);
            }
            Err(e) => self.say(e.to_string(), cx),
        }
    }

    pub fn commit_cell(&mut self, path: &str, field: &str, v: &str, cx: &mut Context<Self>) {
        let kind = self.page().and_then(|p| p.spec.field(field)).map_or("text".to_string(), |f| f.kind.clone());
        let val = match kind.as_str() {
            "number" => v.parse::<f64>().map_or(json!(v), |n| if n.fract() == 0. { json!(n as i64) } else { json!(n) }),
            "date" => match tdx_core::parse::parse(v, tdx_core::model::now_local()).date {
                Some(d) => json!(d.to_string()),
                None => return self.say(format!("“{v}” is not a day I know"), cx),
            },
            "tags" => json!(v.split(',').map(|x| x.trim()).filter(|x| !x.is_empty()).collect::<Vec<_>>()),
            _ => json!(v),
        };
        self.set_fields(path, vec![(field.into(), val)], cx);
    }

    /// Commands from this page's menus: `cell:<field>=<value>:<path>`.
    pub fn run_page(&mut self, arg: &str, cx: &mut Context<Self>) {
        let Some((set, path)) = arg.split_once('\u{1}') else { return };
        let Some((k, v)) = set.split_once('=') else { return };
        let v = fill(v, &self.today);
        self.set_fields(path, vec![(k.into(), if v.is_empty() { Value::Null } else { json!(v) })], cx);
        self.tap(Tap::Land);
    }

    fn start_deck(&mut self, cx: &mut Context<Self>) {
        let today = self.today.clone();
        let Some(p) = self.page_mut() else { return };
        let left = p.spec.due(&p.recs, &today);
        if left.is_empty() {
            return self.say("Nothing to go over today", cx);
        }
        p.deck = Some(Deck { total: left.len(), left, shown: false });
        cx.notify();
    }

    fn grade(&mut self, how: usize, cx: &mut Context<Self>) {
        let today = self.today.clone();
        let Some(p) = self.page_mut() else { return };
        let Some(r) = p.deck.as_mut().filter(|d| d.shown && !d.left.is_empty()).map(|d| {
            d.shown = false;
            d.left.remove(0)
        }) else { return };
        let set = p.spec.grade(&r, how, &today);
        let next = set.iter().find(|s| s.0 == "next_review").and_then(|s| s.1.as_str()).map(|d| short_date(d, &today)).unwrap_or_default();
        let done = p.deck.as_ref().is_some_and(|d| d.left.is_empty());
        if done {
            p.deck = None;
        }
        self.set_fields(&r.path, set, cx);
        self.tap(Tap::Land);
        self.say(if done { "That is today's review done".to_string() } else { format!("{}: again {next}", r.name) }, cx);
    }

    /// Keys while a view page is in front. True if used.
    pub fn page_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.view != View::Notes || k.modifiers.platform || k.modifiers.control || k.modifiers.alt || !self.focus.is_focused(window) || self.settings.is_some() || self.detail.is_some() {
            return false;
        }
        let Some(p) = self.page_mut() else { return false };
        if let Some(d) = &mut p.deck {
            match k.key.as_str() {
                "space" | "enter" => d.shown = true,
                "escape" => p.deck = None,
                "1" | "2" | "3" | "4" => self.grade(k.key.parse::<usize>().unwrap() - 1, cx),
                _ => {}
            }
            cx.notify();
            return true;
        }
        match k.key.as_str() {
            "n" if !k.modifiers.shift => self.begin(Edit::Record, "", window, cx),
            "r" if !k.modifiers.shift && p.spec.review.is_some() => self.start_deck(cx),
            "tab" => p.look = (p.look + 1) % p.spec.looks.len(),
            _ => return false,
        }
        cx.notify();
        true
    }

    // ---- drawing -------------------------------------------------------------------------

    pub fn render_page(&self, k: Ink, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(p) = self.page() else { return div().into_any_element() };
        if let Some(d) = &p.deck {
            return self.render_deck(p, d, k, cx);
        }
        let s = &p.spec;
        let due = s.due(&p.recs, &self.today).len();
        let button = |id: &'static str, t: String, hot: bool| div().id(id).px_3().h(px(28.)).flex().items_center().border_2().border_color(k.ink).cursor_pointer().when(hot, |d| d.bg(k.ink).text_color(k.paper)).hover(|d| d.bg(k.go).text_color(k.on_go)).child(chicago(t));
        let stats = s.stats(&p.recs, &self.today).into_iter().map(|(l, n)| div().px_3().py_1().bg(k.sheet).border_1().border_color(k.rule).flex().gap_2().items_baseline().child(chicago(n.to_string()).text_size(px(20.)).line_height(px(24.))).child(div().text_color(k.soft).child(l)));
        let looks = s.looks.iter().enumerate().map(|(i, l)| {
            let on = i == p.look;
            div().id(("look", i)).px_3().h(px(26.)).flex().items_center().cursor_pointer().when(on, |d| d.bg(k.go).text_color(k.on_go)).when(!on, |d| d.hover(|d| d.bg(k.hover))).child(chicago(l.name.clone())).on_click(cx.listener(move |t, _, _, cx| {
                if let Some(p) = t.page_mut() {
                    p.look = i;
                }
                cx.notify()
            }))
        });
        let looks: Vec<_> = looks.collect();
        let l = &s.looks[p.look.min(s.looks.len() - 1)];
        let groups = s.show(p.look, &p.recs, &self.today);
        let none = p.recs.is_empty();
        let adding = self.edit == Some(Edit::Record);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_5()
                    .pt_4()
                    .pb_2()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .child(pix(if crate::pix::has(&s.icon) { &s.icon } else { "board" }, 32.))
                    .child(chicago(s.title.clone()).text_size(px(20.)).line_height(px(26.)))
                    .child(div().flex_1())
                    .children(stats)
                    .when(s.review.is_some(), |d| d.child(button("review", if due > 0 { format!("Review {due}  R") } else { "Reviewed".into() }, due > 0).on_click(cx.listener(|t, _, _, cx| t.start_deck(cx)))))
                    .when(!s.folder.is_empty(), |d| d.child(button("add", "Add  N".into(), false).on_click(cx.listener(|t, _, w, cx| t.begin(Edit::Record, "", w, cx))))),
            )
            .children(s.errors.iter().map(|e| div().mx_5().mb_1().px_3().py_1().bg(k.solid("red").0).text_color(white()).child(e.clone())))
            .when(adding, |d| d.child(div().mx_5().mb_2().px_2().border_2().border_color(k.go).bg(k.sheet).flex().items_center().child(pix("plus", 16.)).child(div().flex_1().child(Input::new(&self.input).appearance(false).bordered(false))).child(div().text_color(k.soft).text_size(px(12.)).child("name, then any of its options"))))
            .child(div().px_5().flex().border_b_2().border_color(k.ink).children(looks))
            .child(if none {
                div().p_5().text_color(k.soft).child(format!("Nothing in {} yet. Press N to add the first.", if s.folder.is_empty() { "here" } else { &s.folder })).into_any_element()
            } else if l.kind == "kanban" {
                self.page_board(s, l, groups, k, cx)
            } else if l.kind == "cards" {
                div().id("cards").flex_1().min_h_0().overflow_y_scroll().p_5().flex().flex_wrap().gap_2().items_start().children(groups.into_iter().flat_map(|g| g.1).map(|r| self.rec_card(s, l, &r, k, cx).w(px(230.)))).into_any_element()
            } else {
                self.page_table(s, l, groups, k, cx)
            })
            .into_any_element()
    }

    fn cell(&self, s: &Spec, r: &Rec, p: &str, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let t = r.text(p);
        let f = s.field(p);
        let kind = f.map_or("", |f| f.kind.as_str());
        if self.edit == Some(Edit::Cell(r.path.clone(), p.into())) {
            return div().w_full().child(Input::new(&self.input).appearance(false).bordered(false).h(px(22.))).into_any_element();
        }
        let (path, name) = (r.path.clone(), p.to_string());
        if p == "file.name" {
            return div().id(SharedString::from(format!("n{path}"))).cursor_pointer().font_weight(FontWeight::MEDIUM).hover(|d| d.text_color(k.go)).truncate().child(t).on_click(cx.listener(move |t, _, w, cx| t.open_file(&path, w, cx))).into_any_element();
        }
        let el = div().id(SharedString::from(format!("{p}{path}"))).min_h(px(20.)).min_w(px(24.)).max_w_full();
        if kind == "url" && !t.is_empty() {
            let host = t.split("//").nth(1).unwrap_or(&t).split('/').next().unwrap_or("").trim_start_matches("www.").to_string();
            return el.cursor_pointer().text_color(k.go).truncate().child(host).on_click(move |_, _, cx| if t.starts_with("http") { cx.open_url(&t) }).into_any_element();
        }
        if kind == "bool" {
            let on = r.get(p) == true;
            return el.cursor_pointer().child(pix(if on { "check" } else { "box" }, 16.)).on_click(cx.listener(move |t, _, _, cx| t.set_fields(&path, vec![(name.clone(), json!(!on))], cx))).into_any_element();
        }
        if let Some(f) = f.filter(|f| !f.options.is_empty()) {
            let o = f.options.clone();
            let (bg, on) = k.solid(shade(&t, &o));
            return el
                .cursor_pointer()
                .child(if t.is_empty() { div().text_color(k.faint).child("–") } else { div().flex().child(div().px(px(6.)).bg(bg).text_color(on).child(t.clone())) })
                .on_click(cx.listener(move |_, e: &ClickEvent, w, cx| {
                    let mut m = NativeMenu::new();
                    for x in &o {
                        m = m.menu_with_check(x.clone(), *x == t, run(format!("cell:{name}={x}\u{1}{path}")));
                    }
                    m.separator().menu("None", run(format!("cell:{name}=\u{1}{path}"))).show(e.position(), w, cx);
                }))
                .into_any_element();
        }
        let date = kind == "date" || t.len() == 10 && t.parse::<chrono::NaiveDate>().is_ok();
        let shown = if t.is_empty() { "–".into() } else if date { short_date(&t, &self.today) } else { t.clone() };
        let late = date && !t.is_empty() && t.as_str() < self.today.as_str() && p.starts_with("next");
        el.cursor_text().truncate().when(t.is_empty(), |d| d.text_color(k.faint)).when(late, |d| d.text_color(k.red)).child(shown).when(f.is_some(), |d| d.on_click(cx.listener(move |x, _, w, cx| x.begin(Edit::Cell(path.clone(), name.clone()), &t, w, cx)))).into_any_element()
    }

    fn rec_menu(&self, s: &Spec, r: &Rec) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static + use<> {
        let (path, acts) = (r.path.clone(), s.actions.clone());
        move |e: &MouseDownEvent, w, cx| {
            cx.stop_propagation();
            let mut m = NativeMenu::new().menu("Open", run(format!("goto:{path}")));
            for (l, f, v) in &acts {
                m = m.menu(l.clone(), run(format!("cell:{f}={v}\u{1}{path}")));
            }
            m.separator().menu("Rename…", run(format!("f-rename:{path}"))).menu("Move to trash", run(format!("f-trash:{path}"))).show(e.position, w, cx);
        }
    }

    fn page_table(&self, s: &Spec, l: &tdx_core::views::Look, groups: Vec<(String, Vec<Rec>)>, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let cols = if l.order.is_empty() { vec!["file.name".to_string()] } else { l.order.clone() };
        let list = l.kind == "list";
        let wide = |c: &str| if c == "file.name" { 2.4 } else { 1. };
        let head = |c: &str| if c == "file.name" { "name".to_string() } else { c.replace('_', " ") };
        let mut rows: Vec<AnyElement> = vec![];
        for (g, recs) in groups {
            if l.group.is_some() {
                if recs.is_empty() {
                    continue;
                }
                rows.push(div().pt_3().pb_1().flex().gap_2().child(chicago(if g.is_empty() { "None".into() } else { g })).child(div().text_color(k.soft).child(recs.len().to_string())).into_any_element());
            }
            for r in recs {
                rows.push(
                    div()
                        .id(SharedString::from(format!("row-{}", r.path)))
                        .w_full()
                        .flex()
                        .gap_3()
                        .items_center()
                        .px_2()
                        .py(px(5.))
                        .border_b_1()
                        .border_color(k.rule)
                        .hover(|d| d.bg(k.hover))
                        .on_mouse_down(MouseButton::Right, self.rec_menu(s, &r))
                        .children(cols.iter().map(|c| div().flex_basis(px(0.)).flex_grow(wide(c)).min_w_0().child(self.cell(s, &r, c, k, cx))))
                        .into_any_element(),
                );
            }
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px_5()
            .when(!list, |d| d.child(div().flex().gap_3().px_2().py_1().border_b_1().border_color(k.ink).text_color(k.soft).children(cols.iter().map(|c| div().flex_basis(px(0.)).flex_grow(wide(c)).min_w_0().child(chicago(head(c)))))))
            .child(div().id("rows").flex_1().min_h_0().overflow_y_scroll().pb_8().children(rows))
            .into_any_element()
    }

    fn rec_card(&self, s: &Spec, l: &tdx_core::views::Look, r: &Rec, k: Ink, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(SharedString::from(format!("card-{}", r.path)))
            .p_2()
            .bg(k.sheet)
            .border_1()
            .border_color(k.rule)
            .hover(|d| d.border_color(k.go))
            .on_mouse_down(MouseButton::Right, self.rec_menu(s, r))
            .child(self.cell(s, r, "file.name", k, cx))
            .children(l.order.iter().filter(|c| *c != "file.name" && !r.text(c).is_empty()).map(|c| div().pt_1().flex().gap_2().child(div().text_color(k.soft).text_size(px(12.)).child(c.replace('_', " "))).child(self.cell(s, r, c, k, cx))))
    }

    fn page_board(&self, s: &Spec, l: &tdx_core::views::Look, groups: Vec<(String, Vec<Rec>)>, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let field = l.group.clone().unwrap_or_default();
        let options = s.field(&field).map(|f| f.options.clone()).unwrap_or_default();
        // Twenty empty topics are noise; the columns of a short pipeline are not.
        let hide = options.len() > 8;
        let cols: Vec<_> = groups
            .into_iter()
            .filter(|g| !hide || !g.1.is_empty())
            .map(|(g, recs)| {
                let (to, f) = (g.clone(), field.clone());
                let (bg, on) = k.solid(shade(&g, &options));
                div()
                    .id(SharedString::from(format!("col-{g}")))
                    .w(px(230.))
                    .h_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .border_r_1()
                    .border_color(k.rule)
                    .drag_over::<RecDrag>(move |d, _, _, _| d.bg(k.go.opacity(0.12)))
                    .on_drop(cx.listener(move |t, d: &RecDrag, _, cx| {
                        t.set_fields(&d.0, vec![(f.clone(), if to.is_empty() { Value::Null } else { json!(to) })], cx);
                        t.tap(Tap::Land);
                    }))
                    .child(div().h(px(28.)).px_2().flex().items_center().gap_2().bg(bg).text_color(on).child(chicago(if g.is_empty() { "None".into() } else { g })).child(div().flex_1()).child(chicago(recs.len().to_string())))
                    .child(div().id("in").flex_1().min_h_0().overflow_y_scroll().p_2().flex().flex_col().gap_2().children(recs.iter().map(|r| {
                        let name = r.name.clone();
                        self.rec_card(s, l, r, k, cx).cursor_grab().on_drag(RecDrag(r.path.clone(), name), |d, _, _, cx| {
                            let n = d.1.clone();
                            cx.new(|_| RecGhost(n))
                        })
                    })))
            })
            .collect();
        div().id("page-board").flex_1().min_h_0().overflow_x_scroll().flex().children(cols).into_any_element()
    }

    fn render_deck(&self, p: &Page, d: &Deck, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let Some(r) = d.left.first() else { return div().into_any_element() };
        let v = p.spec.review.as_ref();
        let facts = |names: &[String], cx: &mut Context<Self>| names.iter().filter(|n| !r.text(n).is_empty()).map(|n| self.cell(&p.spec, r, n, k, cx)).collect::<Vec<_>>();
        let ask = facts(v.map_or(&[], |v| &v.ask), cx);
        let show = facts(v.map_or(&[], |v| &v.show), cx);
        let done = (d.total - d.left.len()) as f32 / d.total as f32;
        let body = d.shown.then(|| self.vault.as_ref().and_then(|v| v.read(&r.path).ok())).flatten().map(|t| vault::to_markdown(&self.files, &t));
        let url = r.text("url");
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .child(div().h(px(6.)).w_full().flex_none().bg(k.hover).child(div().h_full().w(relative(done)).bg(rgb(0x49c74b))))
            .child(div().pt(px(48.)).pb_2().text_color(k.soft).child(chicago(format!("{} of {}", d.total - d.left.len() + 1, d.total))))
            .child(div().px_6().text_size(px(26.)).line_height(px(34.)).font_weight(FontWeight::MEDIUM).text_center().child(r.name.clone()))
            .child(div().py_3().flex().gap_2().children(ask).when(url.starts_with("http"), |d| d.child(div().id("go").text_color(k.go).cursor_pointer().child("open it").on_click(move |_, _, cx| cx.open_url(&url)))))
            .child(match body {
                Some(b) => div().id("deck").flex_1().min_h_0().w_full().max_w(px(760.)).overflow_y_scroll().p_5().bg(k.sheet).border_1().border_color(k.rule).child(div().flex().gap_2().children(show)).child(docview::view("deck-md", &b, k)).into_any_element(),
                None => div().flex_1().child(div().id("reveal").mt_6().px_4().py_2().border_2().border_color(k.ink).cursor_pointer().hover(|d| d.bg(k.ink).text_color(k.paper)).child(chicago("Say it out loud, then press Space")).on_click(cx.listener(|t, _, _, cx| {
                    if let Some(d) = t.page_mut().and_then(|p| p.deck.as_mut()) {
                        d.shown = true;
                    }
                    cx.notify()
                }))).into_any_element(),
            })
            .when(d.shown, |x| {
                x.child(div().w_full().max_w(px(760.)).flex().flex_none().children(GRADES.iter().enumerate().map(|(i, (n, c, key))| {
                    let (bg, on) = k.solid(c);
                    div().id(*n).flex_1().py_3().flex().gap_2().justify_center().bg(bg).text_color(on).cursor_pointer().hover(|d| d.opacity(0.85)).child(chicago(*key)).child(chicago(*n).text_size(px(15.))).on_click(cx.listener(move |t, _, _, cx| t.grade(i, cx)))
                })))
            })
            .child(div().h(px(24.)))
            .into_any_element()
    }
}
