//! ⌘, and ⌘?: how things look, every shortcut, what is private, what is connected, and
//! what changed.

use crate::{app::*, docview, keys::{self, KEYS, Own, pretty}, layout::*, pix::pix, theme::*};
use gpui_kit::{component::input::{Textarea, TextareaState}, prelude::FluentBuilder, *};
use serde_json::json;
use tdx_core::{store::data_dir, vault};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    General,
    Tabs,
    Shortcuts,
    Private,
    Connections,
    Changelog,
}

const PAGES: [(Page, &str, &str); 6] = [
    (Page::General, "General", "settings"),
    (Page::Tabs, "Tabs", "board"),
    (Page::Shortcuts, "Shortcuts", "key"),
    (Page::Private, "Private", "lock"),
    (Page::Connections, "Connections", "link"),
    (Page::Changelog, "Changelog", "star"),
];

pub struct Settings {
    pub page: Page,
    /// The command whose new key is being pressed, and what is wrong with the last try.
    pub record: Option<&'static str>,
    pub clash: Option<(&'static str, String, String)>,
    private: Entity<TextareaState>,
    /// Name, whether it works, what it says. Checked when the page opens.
    links: Vec<(String, bool, String)>,
}

pub const CHANGELOG: &str = include_str!("../../CHANGELOG.md");

impl Tdx {
    pub fn open_settings(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.as_ref().is_some_and(|s| s.page == page) {
            self.close_settings(cx);
            return;
        }
        let list = std::fs::read_to_string(data_dir().join("private.txt")).unwrap_or(vault::PRIVATE.into());
        let private = cx.new(|cx| TextareaState::new(window, cx).default_value(list));
        self.pal = None;
        self.settings = Some(Settings { page, record: None, clash: None, private, links: vec![] });
        window.focus(&self.focus, cx);
        if page == Page::Connections {
            self.check_links(cx);
        }
        cx.notify();
    }

    pub fn close_settings(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(s) = self.settings.take() else { return false };
        let new = s.private.read(cx).value().to_string();
        let path = data_dir().join("private.txt");
        if new != std::fs::read_to_string(&path).unwrap_or(vault::PRIVATE.into()) {
            std::fs::write(path, new).ok();
            // Every note is judged again before an agent can search it.
            self.go.send(crate::brain::Job::Rejudge).ok();
            self.look(cx);
        }
        cx.notify();
        true
    }

    fn check_links(&mut self, cx: &mut Context<Self>) {
        let hub = tdx_core::hub::Hub::configured();
        let note = self.sync_note.clone();
        let vault = self.vault.as_ref().map(|v| (v.root.display().to_string(), self.files.len()));
        let (cal, events) = (self.events_note.clone(), self.events.len());
        cx.spawn(async move |t, cx| {
            let v = cx
                .background_executor()
                .spawn(async move {
                    let mut v: Vec<(String, bool, String)> = vec![];
                    v.push(match vault {
                        Some((p, n)) => ("Obsidian vault".into(), true, format!("{n} files in {p}. Reaches the phone while Obsidian is open here.")),
                        None => ("Obsidian vault".into(), false, "Not found. Put its path in the file “vault” in the data folder.".into()),
                    });
                    v.push(match cal {
                        None => ("Calendar".into(), true, format!("{events} events nearby, from the Mac's Calendar app")),
                        Some(e) => ("Calendar".into(), false, e),
                    });
                    let ok = hub.as_ref().is_some_and(|h| h.ask("GET", "/health", None).is_ok());
                    v.push(("Hub on the Air".into(), ok, match (hub.is_some(), ok, note) {
                        (false, ..) => "Not set up on this Mac (`tdx hub`)".into(),
                        (_, true, _) => "Answering. Tasks, pictures and the scratchpad sync through it.".into(),
                        (_, _, n) => format!("Not answering. Changes wait here until it does. {}", n.unwrap_or_default()),
                    }));
                    let hermes = hub.as_ref().map(|h| h.ask("GET", "/hermes/health", None));
                    v.push(("Hermes".into(), hermes.as_ref().is_some_and(|r| r.is_ok()), match hermes {
                        Some(Ok(_)) => "Answering through the hub. Its key stays on the Air.".into(),
                        Some(Err(e)) => e.to_string().chars().take(160).collect(),
                        None => "Needs the hub".into(),
                    }));
                    let home = std::env::var("HOME").unwrap_or_default();
                    let pi = std::path::Path::new(&home).join(".local/bin/pi").exists();
                    v.push(("Pi".into(), pi, if pi { "Installed. Starts when you ask it something.".into() } else { "Not installed at ~/.local/bin/pi".into() }));
                    let h = tdx_core::helper::Helper::start().map(|mut h| h.classify("buy milk", ""));
                    v.push(("Apple's on-device model".into(), matches!(h, Some(Ok(_))), match h {
                        Some(Ok(_)) => "Labels tasks. Nothing leaves the Mac.".into(),
                        Some(Err(e)) => e.to_string(),
                        None => "The helper is missing from the app".into(),
                    }));
                    v
                })
                .await;
            t.update(cx, |t, cx| {
                if let Some(s) = &mut t.settings {
                    s.links = v;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Every key press goes past here first. True if it was used up.
    pub fn catch_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(cmd) = self.settings.as_ref().and_then(|s| s.record) else { return false };
        if k.key == "escape" {
            if let Some(s) = &mut self.settings {
                s.record = None;
            }
            cx.notify();
            return true;
        }
        let Some(key) = keys::from_press(k) else { return true };
        let bad = keys::clash(cmd, &key, &self.own);
        if let Some(s) = &mut self.settings {
            s.record = None;
            s.clash = bad.clone().map(|b| (cmd, key.clone(), b));
        }
        if bad.is_none() {
            self.set_key(cmd, Some(key), cx);
        }
        cx.notify();
        true
    }

    /// Change a command's first key, or go back to the built-in one.
    fn set_key(&mut self, cmd: &str, key: Option<String>, cx: &mut Context<Self>) {
        let before = self.own.clone();
        match key {
            None => {
                self.own.remove(cmd);
            }
            Some(k) => {
                let old = keys::of(cmd, &self.own);
                let rest: Vec<&str> = old.split_whitespace().skip(1).filter(|x| *x != k).collect();
                self.own.insert(cmd.into(), std::iter::once(k.as_str()).chain(rest).collect::<Vec<_>>().join(" "));
            }
        }
        self.save_keys(before, cx);
    }

    /// Take a key away from whoever has it here, and use it.
    fn take_key(&mut self, cmd: &'static str, key: String, cx: &mut Context<Self>) {
        let before = self.own.clone();
        for (c, ..) in KEYS {
            let has = keys::of(c, &self.own);
            if *c != cmd && has.split_whitespace().any(|k| k == key) {
                self.own.insert(c.to_string(), has.split_whitespace().filter(|k| *k != key).collect::<Vec<_>>().join(" "));
            }
        }
        self.save_keys(before, cx);
        self.set_key(cmd, Some(key), cx);
        if let Some(s) = &mut self.settings {
            s.clash = None;
        }
        cx.notify();
    }

    fn save_keys(&mut self, before: Own, cx: &mut Context<Self>) {
        cx.bind_keys(keys::bindings(&self.own, &before));
        let v = serde_json::to_string(&self.own).unwrap_or_default();
        self.act(cx, |s| s.batch("", |s| s.write("pref", "keys", &[("value", json!(v))])));
    }

    pub fn render_settings(&self, k: Ink, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.settings.as_ref()?;
        let nav = PAGES.iter().map(|(p, name, icon)| {
            let (p, on) = (*p, *p == s.page);
            div().id(*name).h(px(34.)).px_3().flex().items_center().gap_2().cursor_pointer().when(on, |d| d.bg(k.go).text_color(k.on_go)).when(!on, |d| d.hover(|d| d.bg(k.hover))).child(pix(icon, 16.)).child(chicago(*name)).on_click(cx.listener(move |t, _, w, cx| if t.settings.as_ref().is_some_and(|s| s.page != p) {
                t.open_settings(p, w, cx)
            }))
        });
        let nav: Vec<_> = nav.collect();
        let page = match s.page {
            Page::General => self.page_general(k, cx),
            Page::Shortcuts => self.page_keys(s, k, cx),
            Page::Private => div()
                .size_full()
                .flex()
                .flex_col()
                .p_5()
                .gap_3()
                .child(chicago("What agents never see").text_size(px(17.)))
                .child(div().text_color(k.soft).child("One note or folder a line. Search on this Mac still finds them, but they open with Touch ID and are left out of everything Pi and Hermes can read. A note with “private: true” at the top counts too, and so does any task you mark private."))
                .child(div().flex_1().min_h_0().border_1().border_color(k.rule).bg(k.sheet).child(Textarea::new(&s.private).appearance(false).bordered(false).h(relative(1.))))
                .into_any_element(),
            Page::Tabs => self.page_tabs(k, cx),
            Page::Connections => div()
                .p_5()
                .child(chicago("Connections").text_size(px(17.)).pb_3())
                .when(s.links.is_empty(), |d| d.child(div().text_color(k.soft).child("Checking…")))
                .children(s.links.iter().map(|(n, ok, what)| {
                    div().py_2().flex().gap_3().items_center().border_b_1().border_color(k.rule).child(pix(if *ok { "check" } else { "warning" }, 24.)).child(div().flex_1().min_w_0().child(div().font_weight(FontWeight::MEDIUM).child(n.clone())).child(div().text_color(if *ok { k.soft } else { k.red }).child(what.clone())))
                }))
                .into_any_element(),
            Page::Changelog => div().p_5().max_w(px(760.)).text_size(px(14.5)).line_height(px(22.)).child(docview::view("changelog", CHANGELOG, k)).into_any_element(),
        };
        Some(
            div()
                .id("settings")
                .absolute()
                .top(px(36.))
                .left_0()
                .right_0()
                .bottom_0()
                .occlude()
                .bg(k.paper)
                .flex()
                .child(
                    div().w(px(190.)).h_full().flex_none().bg(k.panel).border_r_1().border_color(k.rule).pt_2().children(nav).child(
                        div().id("close").mt_4().mx_3().px_2().py_1().border_1().border_color(k.rule).cursor_pointer().hover(|d| d.bg(k.hover)).child(chicago("Close  esc")).on_click(cx.listener(|t, _, _, cx| {
                            t.close_settings(cx);
                        })),
                    ),
                )
                .child(div().id("page").flex_1().min_w_0().h_full().overflow_y_scroll().child(page))
                .into_any_element(),
        )
    }

    fn page_general(&self, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let row = |name: &'static str, what: &'static str, right: AnyElement| div().py_3().flex().gap_4().items_center().border_b_1().border_color(k.rule).child(div().flex_1().child(div().font_weight(FontWeight::MEDIUM).child(name)).child(div().text_color(k.soft).child(what))).child(right);
        let button = |id: SharedString, name: String, on: bool| div().id(id).px_3().py(px(4.)).border_1().border_color(k.ink).cursor_pointer().when(on, |d| d.bg(k.ink).text_color(k.paper)).when(!on, |d| d.hover(|d| d.bg(k.hover))).child(chicago(name));
        let mut v: Vec<AnyElement> = vec![];
        for p in Panel::ALL {
            let at = if self.lay.left.contains(&p) { Some(Side::Left) } else if self.lay.right.contains(&p) { Some(Side::Right) } else if self.lay.bottom.contains(&p) { Some(Side::Bottom) } else { None };
            let b = [("Left", Some(Side::Left)), ("Right", Some(Side::Right)), ("Bottom", Some(Side::Bottom)), ("Hidden", None)].map(|(n, s)| {
                button(format!("{}{n}", p.name()).into(), n.into(), at == s).on_click(cx.listener(move |t, _, _, cx| {
                    match s {
                        Some(s) => t.lay.put(p, s, None),
                        None => t.lay.hide(p),
                    }
                    t.lay.save();
                    cx.notify()
                }))
            });
            v.push(row(p.name(), "You can also drag its title bar to another side", div().flex().gap_1().children(b).into_any_element()).into_any_element());
        }
        let flag = |id: &'static str, on: bool, cx: &mut Context<Self>, f: fn(&mut Layout)| {
            button(id.into(), if on { "On".into() } else { "Off".into() }, on).on_click(cx.listener(move |t, _, _, cx| {
                f(&mut t.lay);
                t.lay.save();
                t.look(cx);
                cx.notify()
            })).into_any_element()
        };
        v.push(row("Calendar events", "Google and the rest, through the Mac's Calendar app. Read only.", flag("events", !self.lay.hide_events, cx, |l| l.hide_events = !l.hide_events)).into_any_element());
        if !self.lay.hide_events && !self.cals.is_empty() {
            v.push(
                div()
                    .py_2()
                    .border_b_1()
                    .border_color(k.rule)
                    .children(self.cals.iter().map(|c| {
                        let (on, key) = (!self.lay.cals_off.contains(&c.key), c.key.clone());
                        div()
                            .id(SharedString::from(format!("cal-{}", c.key)))
                            .h(px(26.))
                            .px_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .hover(|d| d.bg(k.hover))
                            .when(!on, |d| d.text_color(k.faint))
                            .child(pix(if on { "eye" } else { "eyeoff" }, 16.))
                            .child(div().size(px(10.)).bg(k.solid(&c.color).0))
                            .child(div().min_w_0().truncate().child(c.name.clone()))
                            .child(div().text_size(px(12.)).text_color(k.faint).child(c.account.clone()))
                            .on_click(cx.listener(move |t, _, _, cx| t.flip_cal(&key, cx)))
                    }))
                    .into_any_element(),
            );
        }
        v.push(row("Parts of the day", "On the Board every day has an afternoon, an evening and a night. Drag the lines to give one more room.", flag("parts", self.lay.parts, cx, |l| l.parts = !l.parts)).into_any_element());
        v.push(row("Finished tasks", "At the bottom of each list, folded away until you click “Done”. Off hides them everywhere but Kanban's Done.", flag("done", self.lay.done, cx, |l| l.done = !l.done)).into_any_element());
        v.push(row("Trackpad taps", "A small tap when a card lines up or lands", flag("haptics", self.lay.haptics, cx, |l| l.haptics = !l.haptics)).into_any_element());
        v.push(row("Vim keys in notes", "Off is an ordinary editor. It starts the way Obsidian is set.", flag("vim", self.lay.vim, cx, |l| l.vim = !l.vim)).into_any_element());
        v.push(row("Day width", "Pinch the board, or ⌘+ and ⌘−", button("dayw".into(), format!("{:.0}", self.lay.day_w), false).on_click(cx.listener(|t, _, w, cx| {
            t.lay.day_w = 230.;
            t.lay.save();
            let _ = w;
            cx.notify()
        })).into_any_element()).into_any_element());
        v.push(row("Panels", "Put everything back where it started", button("reset".into(), "Reset".into(), false).on_click(cx.listener(|t, _, w, cx| t.run("reset-layout", w, cx))).into_any_element()).into_any_element());
        v.push(row("Movement", "Follows Reduce Motion in System Settings, Accessibility", div().into_any_element()).into_any_element());
        div()
            .p_5()
            .max_w(px(820.))
            .child(div().flex().items_center().gap_3().pb_3().child(pix("watch", 32.)).child(div().child(chicago(tdx_core::APP).text_size(px(20.)).line_height(px(24.))).child(div().text_color(k.soft).child(format!("version {}", option_env!("BEDROQ_VERSION").unwrap_or("dev"))))))
            .children(v)
            .into_any_element()
    }

    fn page_keys(&self, s: &Settings, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let mut groups: Vec<(&str, Vec<AnyElement>)> = vec![];
        for (cmd, _, _, group) in KEYS.iter().filter(|x| !x.2.is_empty() && !self.called(x.0).is_empty()) {
            let (cmd, name) = (*cmd, self.called(cmd));
            let now = keys::of(cmd, &self.own);
            let mine = self.own.contains_key(cmd);
            let rec = s.record == Some(cmd);
            let clash = s.clash.as_ref().filter(|c| c.0 == cmd);
            let keycap = |t: String| div().px(px(6.)).h(px(22.)).min_w(px(22.)).flex().items_center().justify_center().bg(k.sheet).border_1().border_b_2().border_color(k.faint).child(chicago(t));
            let el = div()
                .py(px(3.))
                .child(
                    div()
                        .id(cmd)
                        .h(px(28.))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .when(rec, |d| d.bg(k.today).text_color(black()))
                        .when(!rec, |d| d.hover(|d| d.bg(k.hover)))
                        .child(div().flex_1().min_w_0().truncate().child(name))
                        .when(mine && !rec, |d| {
                            d.child(div().id("back").text_size(px(12.)).text_color(k.soft).hover(|d| d.text_color(k.ink)).child("reset").on_click(cx.listener(move |t, _, _, cx| {
                                cx.stop_propagation();
                                t.set_key(cmd, None, cx);
                                cx.notify()
                            })))
                        })
                        .map(|d| if rec { d.child("press the new key, esc to stop") } else if now.is_empty() { d.child(div().text_color(k.faint).child("none")) } else { d.children(now.split_whitespace().map(|x| keycap(pretty(x)))) })
                        .on_click(cx.listener(move |t, _, w, cx| {
                            w.focus(&t.focus, cx);
                            if let Some(s) = &mut t.settings {
                                (s.record, s.clash) = (Some(cmd), None);
                            }
                            cx.notify()
                        })),
                )
                .children(clash.map(|(_, key, why)| {
                    let key2 = key.clone();
                    let ours = why.starts_with('“');
                    div().px_2().py_1().flex().gap_3().items_center().text_color(k.red).child(format!("{} is taken: {why}", pretty(key))).when(ours, |d| {
                        d.child(div().id("take").px_2().border_1().border_color(k.red).cursor_pointer().child(chicago("Use it here instead")).on_click(cx.listener(move |t, _, _, cx| t.take_key(cmd, key2.clone(), cx))))
                    })
                }))
                .into_any_element();
            match groups.iter_mut().find(|g| g.0 == *group) {
                Some(g) => g.1.push(el),
                None => groups.push((group, vec![el])),
            }
        }
        let (mut a, mut b) = (vec![], vec![]);
        let mut tall = 0;
        let total: usize = groups.iter().map(|g| g.1.len() + 2).sum();
        for (name, rows) in groups {
            let first = tall * 2 < total;
            tall += rows.len() + 2;
            let el = div().pb_4().child(div().px_2().pb_1().border_b_2().border_color(k.ink).child(chicago(name).text_size(px(14.)))).children(rows);
            if first { a.push(el) } else { b.push(el) }
        }
        div()
            .p_5()
            .child(chicago("Shortcuts").text_size(px(17.)))
            .child(div().py_2().text_color(k.soft).child("Click one, then press what you want instead. Single letters work whenever you are not typing. Clashes with macOS, Raymarch and each other are caught before they stick."))
            .child(div().flex().gap_6().child(div().flex_1().min_w_0().children(a)).child(div().flex_1().min_w_0().children(b)))
            .child(div().pt_2().text_color(k.soft).child("On the board: hold ⌘ while dragging to place something exactly, even over other tasks. Pinch to zoom the days."))
            .into_any_element()
    }
}
