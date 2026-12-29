//! Kanban, the Eisenhower matrix, and the shelf of things to read and look into.

use crate::{app::*, docview, pix::{pix, tile}, theme::*};
use gpui_kit::{component::input::Input, prelude::FluentBuilder, *};
use tdx_core::{model::*, reader};

impl Tdx {
    pub fn render_kanban(&mut self, k: Ink, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        const LOOK: [(&str, &str); 5] = [("moon", "slate"), ("flag", "yellow"), ("clock", "red"), ("coffee", "purple"), ("check", "green")];
        div()
            .id("kanban")
            .size_full()
            .flex()
            .overflow_x_scroll()
            .children(STAGES.iter().zip(LOOK).map(|((id, name), (icon, colour))| {
                let ids = self.list(STAGE, id);
                let ms: i64 = ids.iter().map(|i| self.b.focus_ms(i)).sum();
                let (bg, on) = k.solid(colour);
                div()
                    .flex_1()
                    .min_w(px(184.))
                    .h_full()
                    .border_r_1()
                    .border_color(k.rule)
                    .flex()
                    .flex_col()
                    .when(*id == "doing", |d| d.flex_grow(1.4).bg(k.sheet))
                    .child(
                        div().h(px(36.)).px_2().flex_none().flex().gap_2().items_center().bg(bg).text_color(on).child(pix(icon, 16.)).child(chicago(*name).text_size(px(13.))).child(div().flex_1()).child(chicago(match (ids.len(), ms / 60_000) {
                            (0, _) => String::new(),
                            (n, 0) => n.to_string(),
                            (n, _) => format!("{} · {n}", clock(ms)),
                        })),
                    )
                    .child(self.column(STAGE, id, 0., k, cx))
            }))
            .into_any_element()
    }

    pub fn render_matrix(&mut self, k: Ink, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let cell = |q: usize, name: &'static str, hint: &'static str, colour: &str, cx: &mut Context<Self>| {
            let (bg, on) = k.solid(colour);
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .h_full()
                .border_r_1()
                .border_b_1()
                .border_color(k.rule)
                .flex()
                .flex_col()
                .child(div().h(px(32.)).px_2().flex_none().flex().gap_2().items_center().bg(bg).text_color(on).child(chicago(name).text_size(px(13.))).child(div().text_size(px(12.)).child(hint)))
                .child(self.column(QUAD, &q.to_string(), 0., k, cx))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().flex().child(cell(0, "Now", "urgent and important", "red", cx)).child(cell(1, "Plan it", "important, not urgent", "blue", cx)))
            .child(div().flex_1().min_h_0().flex().child(cell(2, "Quick, or hand it off", "urgent, not important", "orange", cx)).child(cell(3, "Probably not", "neither", "slate", cx)))
            .into_any_element()
    }

    pub fn render_shelf(&mut self, k: Ink, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let seg = self.seg.clone();
        let items: Vec<Item> = self.shelf(&seg).into_iter().cloned().collect();
        let files: Vec<(String, String)> = self.shelf_files(&seg).into_iter().map(|f| (f.path.clone(), f.name().to_string())).collect();
        if self.doc.as_ref().is_none_or(|d| !d.starts_with("file:") && self.b.item(d).is_none()) {
            // Whatever was open is gone, or nothing was: take the first.
            self.doc = items.first().map(|i| i.id.clone()).or_else(|| files.first().map(|f| format!("file:{}", f.0)));
            self.read_leaf();
        }
        let sel = self.doc.clone().and_then(|d| self.b.item(&d).cloned());
        let adding = matches!(&self.edit, Some(Edit::Add { ctype, .. }) if ctype == SHELF);
        let mut rows: Vec<AnyElement> = vec![];
        let mut last = "";
        for i in &items {
            if i.kind != last && seg.is_empty() {
                last = &i.kind;
                let name = match last { "doc" => "To read", "research" => "Research", "idea" => "Ideas", _ => "Notes" };
                let (icon, colour) = match last { "doc" => ("book", "blue"), "research" => ("search", "cyan"), "idea" => ("bulb", "purple"), _ => ("note", "slate") };
                rows.push(div().px_2().pt_3().pb_1().flex().gap_2().items_center().border_b_1().border_color(k.rule).child(tile(icon, Some(colour), 20., k)).child(chicago(name)).into_any_element());
            }
            let on = sel.as_ref().is_some_and(|s| s.id == i.id);
            let id = i.id.clone();
            let read = i.read_at.is_some() && i.kind == "doc";
            rows.push(
                div()
                    .id(SharedString::from(format!("shelf-{}", i.id)))
                    .px_2()
                    .py(px(5.))
                    .border_b_1()
                    .border_color(k.rule)
                    .cursor_pointer()
                    .when(on, |d| d.bg(k.go).text_color(k.on_go))
                    .when(!on, |d| d.hover(|d| d.bg(k.hover)).when(read, |d| d.text_color(k.soft)))
                    .child(div().child(if i.title.is_empty() { "Untitled".into() } else { i.title.clone() }))
                    .when(i.kind == "doc", |d| d.child(div().text_size(px(11.5)).text_color(if on { k.on_go } else { k.soft }).child(format!("{} min", (reader::words(&i.body) / 230).max(1)))))
                    .on_click(cx.listener(move |t, _, window, cx| {
                        t.save_detail(cx);
                        window.focus(&t.focus, cx);
                        let seg = t.seg.clone();
                        t.select(SHELF, &seg, Some(id.clone()), cx)
                    }))
                    .into_any_element(),
            );
        }
        let mut month = String::new();
        for (path, name) in files {
            // "2026-12-29 A day" is a date and a title.
            let (day, title) = match name.split_at_checked(10) {
                Some((d, t)) if d.parse::<chrono::NaiveDate>().is_ok() => (d.to_string(), if t.trim().is_empty() { d.to_string() } else { t.trim().to_string() }),
                _ => (String::new(), name.clone()),
            };
            if seg == "journal" && day.get(..7).is_some_and(|m| m != month) {
                month = day[..7].into();
                let name = day.parse::<chrono::NaiveDate>().map(|d| d.format("%B %Y").to_string()).unwrap_or_default();
                rows.push(div().px_2().pt_3().pb_1().flex().gap_2().items_center().border_b_1().border_color(k.rule).child(tile("book", Some("purple"), 20., k)).child(chicago(name)).into_any_element());
            }
            let on = self.doc.as_deref().and_then(|d| d.strip_prefix("file:")) == Some(&path);
            let shut = self.shut_note(&path) && !self.n.open;
            rows.push(
                div()
                    .id(SharedString::from(format!("leaf-{path}")))
                    .px_2()
                    .py(px(5.))
                    .flex()
                    .gap_2()
                    .border_b_1()
                    .border_color(k.rule)
                    .cursor_pointer()
                    .when(on, |d| d.bg(k.go).text_color(k.on_go))
                    .when(!on, |d| d.hover(|d| d.bg(k.hover)))
                    .when(!day.is_empty(), |d| d.child(div().w(px(18.)).flex_none().text_color(if on { k.on_go } else { k.soft }).child(day[8..].trim_start_matches('0').to_string())))
                    .child(div().flex_1().min_w_0().truncate().child(if shut { "Locked".into() } else { title }))
                    .when(shut, |d| d.child(pix("lock", 16.)))
                    .on_click(cx.listener(move |t, e: &ClickEvent, window, cx| {
                        t.save_detail(cx);
                        window.focus(&t.focus, cx);
                        let seg = t.seg.clone();
                        t.select(SHELF, &seg, Some(format!("file:{path}")), cx);
                        if e.click_count() > 1 {
                            t.run("open", window, cx);
                        }
                    }))
                    .into_any_element(),
            );
        }
        let empty = match seg.as_str() {
            "journal" => "Your Tumblr posts show here once the blog is set up. So does anything in the vault's journal folder.",
            "ai" => "Nothing saved yet. Copy a ChatGPT answer and press ⌘V: its diagrams and maths come along.",
            _ => "Nothing here yet. Copy a ChatGPT answer and press ⌘V, or drop a Markdown file on the board.",
        };
        let tab = |id: &'static str, name: &'static str, cx: &mut Context<Self>| {
            let on = seg == id;
            div()
                .id(name)
                .flex_1()
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(on, |d| d.bg(k.ink).text_color(k.paper))
                .when(!on, |d| d.hover(|d| d.bg(k.hover)))
                .child(chicago(name))
                .on_click(cx.listener(move |t, _, window, cx| {
                    window.focus(&t.focus, cx);
                    let first = t.list(SHELF, id).first().cloned();
                    t.select(SHELF, id, first, cx)
                }))
        };
        let tabs = div().flex().flex_none().border_b_1().border_color(k.ink).child(tab("", "Queue", cx)).child(tab("journal", "Journal", cx)).child(tab("ai", "Saved AI", cx));
        let leaf = self.leaf.clone().filter(|_| sel.is_none());
        div()
            .size_full()
            .flex()
            .child(
                div().w(px(270.)).flex_none().h_full().flex().flex_col().border_r_1().border_color(k.rule).child(tabs).child(div()
                    .id(SharedString::from(format!("shelf-list-{seg}")))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(adding, |d| d.child(div().px_2().py_1().border_b_1().border_color(k.ink).child(Input::new(&self.input).appearance(false).bordered(false).h(px(18.)))))
                    .when(rows.is_empty() && !adding, |d| d.child(div().p_3().text_color(k.soft).child(empty)))
                    .children(rows)),
            )
            .child(match (sel, leaf) {
                (Some(i), _) => self.render_doc(&i, k, window, cx).into_any_element(),
                (_, Some((path, md))) => self.render_leaf(path, md, k, cx).into_any_element(),
                _ => div().flex_1().into_any_element(),
            })
            .into_any_element()
    }

    /// A page of the journal or a saved answer that lives in the vault.
    fn render_leaf(&self, path: String, md: Option<String>, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = tdx_core::vault::stem(&path).to_string();
        let post = path.starts_with(tdx_core::tumblr::FOLDER);
        let title = if md.is_some() { name.clone() } else { "Locked".into() };
        let when = name.get(..10).and_then(|d| d.parse::<chrono::NaiveDate>().ok());
        let title = match when {
            Some(_) if title.len() > 11 => title[11..].to_string(),
            _ => title,
        };
        div().id(SharedString::from(format!("page-{path}"))).flex_1().min_w_0().h_full().overflow_y_scroll().child(
            div()
                .max_w(px(740.))
                .mx_auto()
                .px_6()
                .py_5()
                .child(div().font_family(CHICAGO).text_size(px(20.)).line_height(px(26.)).child(title.clone()))
                .children(when.map(|d| div().pt_1().text_color(k.soft).child(format!("{}{}", d.format("%A %-d %B %Y"), if post { ", from Tumblr. Agents cannot see it." } else { "" }))))
                .child(div().mt_2().mb_4().flex().child(
                    div().id("leaf-open").px_2().border_1().border_color(k.ink).cursor_pointer().hover(|d| d.bg(k.ink).text_color(k.paper)).child(chicago(if md.is_some() { "Open in Notes" } else { "Unlock" })).on_click(cx.listener(|t, _, w, cx| t.run("open", w, cx))),
                ))
                .children(md.map(|md| div().text_size(px(15.)).line_height(px(23.)).child(docview::view(SharedString::from(format!("leaf-md-{path}")), without_title(&md, &title), k)))),
        )
    }

    fn render_doc(&self, i: &Item, k: Ink, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = i.id.clone();
        let raw = self.doc_raw.clone().filter(|_| self.doc.as_deref() == Some(&i.id));
        let button = |name: &'static str, cmd: &'static str, cx: &mut Context<Self>| {
            let id = i.id.clone();
            div().id(name).px_2().border_1().border_color(k.ink).cursor_pointer().hover(|d| d.bg(k.ink).text_color(k.paper)).child(chicago(name)).on_click(cx.listener(move |t, _, window, cx| {
                t.cur = Cur { ctype: SHELF.into(), cid: String::new(), item: Some(id.clone()) };
                match cmd {
                    "task" => {
                        t.act(cx, |s| s.batch("make it a task", |s| {
                            s.edit(&id, "", &[("kind", serde_json::json!("task"))])?;
                            s.place(&id, TRAY, INBOX, None)
                        }));
                        t.say("Now a task, in the inbox", cx);
                    }
                    "notes" => t.edit_notes(&id, window, cx),
                    c => t.run(c, window, cx),
                }
            }))
        };
        div()
            .id(SharedString::from(format!("doc-{id}")))
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .child(
                div()
                    .max_w(px(740.))
                    .mx_auto()
                    .px_6()
                    .py_5()
                    .child(div().font_family(CHICAGO).text_size(px(20.)).line_height(px(26.)).child(i.title.clone()))
                    .child(
                        div().mt_2().mb_4().flex().flex_wrap().gap_2()
                            .child(button("Notes", "notes", cx))
                            .when(i.kind != "doc", |d| d.child(button("Make it a task", "task", cx)))
                            .when(i.kind == "research", |d| d.child(button(if self.b.running.as_ref().is_some_and(|r| r.0 == i.id) { "Stop timer" } else { "Start timer" }, "timer", cx)))
                            .child(button("Done with it", "done", cx))
                            .child(button("Copy Markdown", "export", cx)),
                    )
                    .child(div().text_size(px(15.)).line_height(px(23.)).child(docview::view(SharedString::from(format!("md-{id}")), without_title(&i.body, &i.title), k)))
                    .children(raw.filter(|r| r.trim() != i.title).map(|r| div().mt_6().pt_2().border_t_1().border_color(k.rule).text_color(k.soft).child(chicago("As you said it")).child(r))),
            )
    }
}

/// Most documents open with their own title, which is already above them.
fn without_title<'a>(md: &'a str, title: &str) -> &'a str {
    match md.split_once('\n') {
        Some((first, rest)) if first.starts_with('#') && first.trim_start_matches(['#', ' ']).trim() == title => rest,
        _ => md,
    }
}
