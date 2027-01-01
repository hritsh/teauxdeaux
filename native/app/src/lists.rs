//! Looking after lists (name, colour, order, deleting), the order of the tabs at the top,
//! and the switcher that goes back to what was used last.

use crate::{app::{*, View}, keys::run, layout::*, pix::{pix, tile}, theme::*};
use gpui_kit::{component::{input::Input, native_menu::NativeMenu}, prelude::FluentBuilder, *};
use std::time::{Duration, Instant};
use tdx_core::model::*;

/// The colours a list can have, as the menu names them.
const PAINT: [&str; 10] = ["red", "orange", "yellow", "green", "teal", "cyan", "blue", "purple", "pink", "slate"];

/// A list or tray being moved: which kind, its id and its name.
#[derive(Clone)]
pub struct ListDrag(pub &'static str, pub String, pub String);

/// A tab at the top being moved, by its place there.
#[derive(Clone)]
pub struct BarDrag(pub usize, pub usize);

struct Word(String, &'static str);
impl Render for Word {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = Ink::of(cx);
        div().pl(px(12.)).pt(px(8.)).child(div().px_2().py_1().flex().gap_2().items_center().bg(k.sheet).border_2().border_color(k.ink).text_color(k.ink).child(pix(self.1, 16.)).child(chicago(self.0.clone())))
    }
}

/// Somewhere to go back to.
#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    View(View),
    Note(String),
}

impl Tdx {
    // ---- lists ---------------------------------------------------------------------------------

    fn list_name(&self, t: &str, id: &str) -> String {
        if t == TRAY { self.b.trays.iter().find(|l| l.id == id).map(|l| l.name.clone()) } else { self.b.lists.iter().find(|l| l.id == id).map(|l| l.name.clone()) }.unwrap_or_default()
    }

    pub fn list_menu(&self, t: &'static str, id: &str, side: bool, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let mut m = NativeMenu::new();
        if id.is_empty() || (t == TRAY && id == INBOX) {
            return if t == LIST { m.menu("New list…", run(format!("l-new:{side}"))).show(at, window, cx) } else { m.menu("Rename…", run(format!("l-name:{t}|{id}|{side}"))).show(at, window, cx) };
        }
        m = m.menu("Rename…", run(format!("l-name:{t}|{id}|{side}")));
        if t == LIST {
            let now = self.b.lists.iter().find(|l| l.id == id).and_then(|l| l.color.clone());
            let mut c = NativeMenu::new();
            for p in PAINT {
                c = c.menu_with_check(format!("{}{}", p[..1].to_uppercase(), &p[1..]), now.as_deref().is_some_and(|n| same_colour(n, p)), run(format!("l-paint:{id}|{p}")));
            }
            m = m.submenu("Colour", c.separator().menu("None", run(format!("l-paint:{id}|"))));
        }
        let ids: Vec<&String> = if t == TRAY { self.b.trays.iter().map(|l| &l.id).collect() } else { self.b.lists.iter().map(|l| &l.id).collect() };
        let i = ids.iter().position(|x| *x == id).unwrap_or(0);
        m = m.separator();
        if i > 0 {
            m = m.menu(if side { "Move up" } else { "Move left" }, run(format!("l-move:{t}|{id}|{}", ids[i - 1])));
        }
        if i + 1 < ids.len() {
            m = m.menu(if side { "Move down" } else { "Move right" }, run(format!("l-move:{t}|{id}|{}", ids[i + 1])));
        }
        if t == LIST {
            m = m.menu("New list…", run(format!("l-new:{side}")));
        }
        m.separator().menu("Delete list", run(format!("l-gone:{t}|{id}"))).show(at, window, cx);
    }

    /// Commands about lists. True if it was one.
    pub fn run_list(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if cmd == "list-new" {
            // In Notes the strip at the bottom is away, so the sidebar has the field.
            let side = self.view == View::Notes;
            if side { self.lay.side_notes = true } else { self.lay.show(Panel::Lists) }
            self.lay.save();
            return self.run_list(&format!("l-new:{side}"), window, cx);
        }
        if matches!(cmd, "list-rename" | "list-colour" | "list-delete") {
            let (t, id) = (self.cur.ctype.clone(), self.cur.cid.clone());
            if t != LIST || !self.lay.shown(Panel::Lists) || self.view == View::Notes {
                self.say("Click a task or an empty spot in a list first", cx);
                return true;
            }
            let now = self.b.lists.iter().find(|l| l.id == id).and_then(|l| l.color.clone());
            let next = now.and_then(|c| PAINT.iter().position(|p| same_colour(&c, p))).map_or(Some(PAINT[0]), |i| PAINT.get(i + 1).copied()).unwrap_or("");
            return self.run_list(&match cmd {
                "list-rename" => format!("l-name:{t}|{id}|false"),
                "list-colour" => format!("l-paint:{id}|{next}"),
                _ => format!("l-gone:{t}|{id}"),
            }, window, cx);
        }
        let Some((verb, arg)) = cmd.split_once(':').filter(|v| v.0.starts_with("l-")) else { return false };
        let p: Vec<&str> = arg.split('|').collect();
        match (verb, p.as_slice()) {
            ("l-new", [side]) => self.begin(Edit::List { t: LIST, id: String::new(), side: *side == "true" }, "", window, cx),
            ("l-name", [t, id, side]) => {
                let name = self.list_name(t, id);
                self.begin(Edit::List { t: if *t == TRAY { TRAY } else { LIST }, id: id.to_string(), side: *side == "true" }, &name, window, cx);
            }
            ("l-paint", [id, c]) => {
                self.act(cx, |s| s.list_colour(id, Some(*c).filter(|c| !c.is_empty())));
            }
            ("l-move", [t, id, to]) => {
                self.act(cx, |s| s.list_move(t, id, to));
            }
            ("l-gone", [t, id]) => {
                let name = self.list_name(t, id);
                if let Some(n) = self.act(cx, |s| s.list_delete(t, id)) {
                    if self.cur.ctype == *t && self.cur.cid == *id {
                        self.cur = if *t == TRAY { Cur { ctype: TRAY.into(), cid: INBOX.into(), item: None } } else { Cur { ctype: IMPORTANT.into(), cid: String::new(), item: None } };
                    }
                    let went = match n { 0 => String::new(), 1 => " 1 task went to the inbox.".into(), n => format!(" {n} tasks went to the inbox.") };
                    self.say(format!("Deleted {name}.{went} {} brings it back", self.key("undo").split(' ').next().unwrap_or("Undo")), cx);
                }
            }
            _ => {}
        }
        cx.notify();
        true
    }

    pub fn list_named(&mut self, t: &'static str, id: &str, name: &str, cx: &mut Context<Self>) {
        if id.is_empty() {
            if let Some(id) = self.act(cx, |s| s.list_new(name)) {
                self.cur = Cur { ctype: LIST.into(), cid: id, item: None };
            }
        } else {
            self.act(cx, |s| s.list_rename(t, id, name));
        }
    }

    /// The field for a list's name, if it is this one that is being named here.
    pub fn list_field(&self, t: &str, id: &str, side: bool, k: Ink) -> Option<Div> {
        matches!(&self.edit, Some(Edit::List { t: a, id: b, side: c }) if *a == t && b == id && *c == side).then(|| div().flex_1().min_w(px(90.)).bg(k.sheet).text_color(k.ink).border_1().border_color(k.go).px_1().child(Input::new(&self.input).appearance(false).bordered(false).h(px(20.))))
    }

    /// What moves a list: drag it by its name, drop it on another.
    pub fn list_moves<E: InteractiveElement + StatefulInteractiveElement + Styled>(&self, d: E, t: &'static str, id: &str, name: &str, side: bool, k: Ink, cx: &mut Context<Self>) -> E {
        let (a, b, c) = (id.to_string(), id.to_string(), id.to_string());
        d.on_drag(ListDrag(t, a, name.into()), |d, _, _, cx| {
            let n = d.2.clone();
            cx.new(|_| Word(n, "tag"))
        })
        .drag_over::<ListDrag>(move |d, l, _, _| if l.0 == t { d.bg(k.go).text_color(k.on_go) } else { d })
        .on_drop(cx.listener(move |s, d: &ListDrag, _, cx| {
            if d.0 == t {
                s.act(cx, |s| s.list_move(t, &d.1, &b));
            }
        }))
        .on_mouse_down(MouseButton::Right, cx.listener(move |s, e: &MouseDownEvent, w, cx| {
            cx.stop_propagation();
            s.list_menu(t, &c, side, e.position, w, cx)
        }))
    }

    // ---- the tabs at the top -------------------------------------------------------------------

    /// The views in the order they are shown, as places in VIEWS.
    pub fn order(&self) -> Vec<usize> {
        bar(&self.lay.bar)
    }

    pub fn bar_move(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let mut v = self.order();
        if from >= v.len() || to >= v.len() {
            return;
        }
        let one = v.remove(from);
        v.insert(to, one);
        self.lay.bar = v.iter().map(|i| VIEWS[*i].name.to_string()).collect();
        self.lay.save();
        crate::menus(&v, cx);
        cx.notify();
    }

    /// What a command is called. The tabs' keys go by place, so their names move with them.
    pub fn called(&self, cmd: &str) -> &'static str {
        let own = cmd.strip_prefix("view-").and_then(|n| n.parse::<usize>().ok()).and_then(|i| self.order().get(i).copied()).map(|i| format!("view-{i}"));
        let cmd = own.as_deref().unwrap_or(cmd);
        crate::keys::KEYS.iter().find(|k| k.0 == cmd).map_or("", |k| k.2)
    }

    pub fn bar_drag(&self, d: Stateful<Div>, i: usize, view: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        d.on_drag(BarDrag(i, view), |d, _, _, cx| {
            let t = &VIEWS[d.1];
            cx.new(|_| Word(t.name.into(), t.icon))
        })
        .drag_over::<BarDrag>(move |d, b, _, _| {
            let d = d.bg(rgb(0x3a3d46)).border_color(white());
            if b.0 > i { d.border_l_4() } else if b.0 < i { d.border_r_4() } else { d }
        })
        .on_drop(cx.listener(move |t, d: &BarDrag, _, cx| t.bar_move(d.0, i, cx)))
    }

    // ---- going back ----------------------------------------------------------------------------

    /// Where this is. The Vault is never remembered.
    fn place(&self) -> Option<Place> {
        match self.view {
            View::Vault => None,
            View::Notes => Some(Some(self.front_path()).filter(|p| !p.is_empty()).map_or(Place::View(View::Notes), Place::Note)),
            v => Some(Place::View(v)),
        }
    }

    /// Called on every drawing, so nothing that changes the view has to remember to.
    pub fn mark_place(&mut self) {
        self.tree_follow();
        if self.switch.is_some() {
            return;
        }
        if let Some(p) = self.place().filter(|p| self.recent.first() != Some(p)) {
            self.recent.retain(|r| *r != p);
            self.recent.insert(0, p);
            self.recent.truncate(40);
        }
    }

    /// Latest first: what was used, then open notes and views not used yet.
    fn places(&self) -> Vec<Place> {
        let open = self.open_paths();
        let here = self.place();
        let mut v: Vec<Place> = vec![];
        let all = self.recent.iter().cloned().chain(open.iter().cloned().map(Place::Note)).chain(self.order().into_iter().map(|i| Place::View(VIEWS[i].view)));
        for p in all {
            let there = match &p {
                Place::Note(p) => open.contains(p),
                // Notes is its open files, unless it has none.
                Place::View(View::Notes) => open.is_empty() || here.as_ref() == Some(&p),
                _ => true,
            };
            if there && !v.contains(&p) {
                v.push(p);
            }
        }
        v.truncate(12);
        v
    }

    /// ⌃Tab. While the modifier is held it walks the list; letting go goes there.
    pub fn switch_step(&mut self, by: i64, window: &mut Window, cx: &mut Context<Self>) {
        let v = self.places();
        let n = v.len() as i64;
        let at = match &self.switch {
            Some((_, v, i)) => (*i as i64 + by).rem_euclid(v.len().max(1) as i64),
            // From the Vault the last place is the first of them.
            None if self.place().is_none() => if by > 0 { 0 } else { n - 1 },
            None => by.rem_euclid(n.max(1)),
        };
        let (since, v) = match self.switch.take() {
            Some((s, v, _)) => (s, v),
            None => (Instant::now(), v),
        };
        self.switch = Some((since, v, at as usize));
        let m = window.modifiers();
        if !(m.control || m.alt || m.platform) {
            // From the palette or a menu nothing is held.
            return self.switch_go(window, cx);
        }
        // A quick press goes straight back without showing anything.
        cx.spawn(async move |t, cx| {
            cx.background_executor().timer(Duration::from_millis(130)).await;
            t.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
        cx.notify();
    }

    pub fn switch_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, v, i)) = self.switch.take() else { return };
        cx.notify();
        let Some(p) = v.get(i).cloned() else { return };
        self.close_settings(cx);
        self.pal = None;
        self.edit = None;
        match p {
            Place::View(v) => {
                window.focus(&self.focus, cx);
                self.set_view(v, cx);
            }
            Place::Note(p) => {
                self.set_view(View::Notes, cx);
                match self.find_tab(&p) {
                    Some((id, t)) => self.go_tab(id, t, window, cx),
                    None => self.new_tab(&p, window, cx),
                }
            }
        }
    }

    pub fn render_switch(&self, k: Ink, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, v, at) = self.switch.as_ref().filter(|s| s.0.elapsed() >= Duration::from_millis(120))?;
        let w = 340.;
        let left = (f32::from(window.viewport_size().width) - w) / 2.;
        let rows = v.iter().enumerate().map(|(i, p)| {
            let on = i == *at;
            let (icon, colour, name, more) = match p {
                Place::View(x) => {
                    let t = VIEWS.iter().find(|t| t.view == *x).unwrap();
                    (t.icon.to_string(), None, t.name.to_string(), String::new())
                }
                Place::Note(p) => {
                    let (icon, name) = self.tab_face(p);
                    (icon, None::<&str>, name, p.rsplit_once('/').map_or(String::new(), |d| d.0.into()))
                }
            };
            div()
                .id(("sw", i))
                .h(px(32.))
                .px_2()
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .when(on, |d| d.bg(k.go).text_color(k.on_go))
                .when(!on, |d| d.hover(|d| d.bg(k.hover)))
                .child(tile(&icon, colour, 22., k))
                .child(div().flex_1().min_w_0().truncate().child(if matches!(p, Place::View(_)) { chicago(name).into_any_element() } else { div().truncate().child(name).into_any_element() }))
                .child(div().max_w(px(120.)).truncate().text_size(px(11.5)).text_color(if on { k.on_go } else { k.soft }).child(more))
                .on_click(cx.listener(move |t, _, w, cx| {
                    if let Some(s) = &mut t.switch {
                        s.2 = i;
                    }
                    t.switch_go(w, cx)
                }))
        });
        Some(
            div()
                .id("switch")
                .absolute()
                .size_full()
                .occlude()
                .on_click(cx.listener(|t, _, _, cx| {
                    t.switch = None;
                    cx.notify()
                }))
                .child(div().absolute().left(px(left)).top(px(110.)).w(px(w)).bg(k.sheet).border_2().border_color(k.ink).shadow_lg().occlude().children(rows))
                .into_any_element(),
        )
    }
}

/// The saved order, with whatever it does not mention after it.
pub fn bar(was: &[String]) -> Vec<usize> {
    let mut v: Vec<usize> = vec![];
    for i in was.iter().filter_map(|n| VIEWS[..BAR].iter().position(|t| t.name == n)).chain(0..BAR) {
        if !v.contains(&i) {
            v.push(i);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn tabs_keep_their_order_and_none_goes_missing() {
        assert_eq!(bar(&[]), [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(bar(&["Notes".into(), "Gone".into(), "Notes".into(), "Board".into()]), [4, 1, 0, 2, 3, 5, 6]);
    }
}
