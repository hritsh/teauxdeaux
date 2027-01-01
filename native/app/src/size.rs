//! Cards pulled to any size. Whatever the corner is dragged to, what is in the card grows
//! until it fills it: the checkbox, the icon and the words together.

use crate::{app::{*, View}, board::{Fit, PART_HEAD}, motion::Tap, pix, theme::*};
use gpui_kit::{component::input::Input, prelude::FluentBuilder, *};
use crate::zoom::{px, real};
use serde_json::{Value, json};
use std::time::Instant;
use tdx_core::model::*;

/// The words and the line a card has at its ordinary size.
const TEXT: f32 = 13.5;
const LINE: f32 = 18.;
/// How near to its ordinary height a card lets go and is ordinary again.
const PLAIN: f32 = 8.;
pub const STEPS: [f64; 4] = [100., 180., 320., 560.];

/// What has to go in, measured at a font size of one point.
pub struct Goods {
    pub words: Vec<f32>,
    pub space: f32,
    pub check: bool,
    /// Widths of the small line below and of each subtask.
    pub meta: f32,
    pub kids: Vec<f32>,
}

fn small(s: f32) -> f32 {
    1. + (s - 1.) * 0.4
}

/// Big type wants its lines closer together.
fn line(s: f32) -> f32 {
    if s > 1.4 { TEXT * 1.16 * s } else { LINE * s }
}

/// Lines the words take, or None if one of them would have to be cut in two.
fn lines(g: &Goods, s: f32, room: f32) -> Option<f32> {
    let (mut n, mut at) = (1., 0.);
    for w in g.words.iter().map(|w| w * TEXT * s) {
        if w > room && s > 1. {
            return None;
        }
        if at > 0. && at + g.space * TEXT * s + w > room {
            (n, at) = (n + 1., w);
        } else {
            at += w + if at > 0. { g.space * TEXT * s } else { 0. };
        }
    }
    Some(n)
}

/// Everything under the title.
fn under(g: &Goods, s: f32, w: f32) -> f32 {
    let m = small(s);
    let meta = if g.meta > 0. { (g.meta * 11.5 * m / (w - 14. * s).max(20.)).ceil() * 16. * m } else { 0. };
    meta + g.kids.iter().map(|k| 4. * m + (k * 12.5 * m * 1.08 / (w - 14. * s - 23. * m).max(20.)).ceil() * LINE * m).sum::<f32>()
}

fn tall(g: &Goods, s: f32, w: f32, stack: bool) -> Option<f32> {
    let lead = if g.check { 50. } else { 27. };
    let room = (w - 14. * s - if stack { 0. } else { lead * s }) * 0.98;
    // The checkbox and icon side by side have to fit too.
    if s > 1. && w - 14. * s < if g.check { 43. } else { 20. } * s {
        return None;
    }
    let n = lines(g, s, room.max(10.))?;
    Some(12. * s + n * line(s) + if stack { 25. * s } else { 0. } + under(g, s, w))
}

/// How high the card is when nobody has pulled it.
pub fn plain(g: &Goods, w: f32) -> f32 {
    tall(g, 1., w, false).unwrap_or(34.).max(34.)
}

/// The biggest everything can be in a card `w` by `h`.
pub fn fit(g: &Goods, w: f32, h: f32) -> Fit {
    let best = |stack: bool| {
        let mut s = 14.;
        while s > 1.04 {
            if tall(g, s, w, stack).is_some_and(|t| t <= h) {
                return s;
            }
            s *= 0.985;
        }
        1.
    };
    let (side, over) = (best(false), best(true));
    if side.max(over) <= 1.04 {
        return Fit { s: 1., m: 1., icon: 20., stack: false };
    }
    // Room the words cannot use goes to the icon.
    let stack = over > side * 0.94;
    let s = if stack { over } else { side };
    let left = if stack { (h - tall(g, s, w, true).unwrap_or(h)).max(0.) } else { 0. };
    let widest = (w - 14. * s) * if g.check { 0.5 } else { 0.9 };
    Fit { s, m: small(s), icon: (20. * s + left).min(widest.max(20. * s)), stack }
}

impl Tdx {
    /// The height a floating card is drawn at. A finished one gives its room back.
    pub fn height(&self, p: &Placement) -> f64 {
        if self.b.item(&p.item_id).is_some_and(|i| !i.open() && i.image.is_none()) { p.h.min(52.) } else { p.h }
    }

    fn wide(&self, text: &str, cx: &App) -> f32 {
        let t = cx.text_system();
        let id = t.resolve_font(&Font { weight: FontWeight::BOLD, ..font(".SystemUIFont") });
        text.chars().map(|c| t.advance(id, real(1.), c).map_or(0.9, |a| f32::from(a.width))).sum()
    }

    pub fn goods(&self, i: &Item, meta: &[String], cx: &App) -> Goods {
        let title = if i.title.is_empty() { "Untitled" } else { &i.title };
        Goods {
            words: title.split_whitespace().map(|w| self.wide(w, cx)).collect(),
            space: self.wide(" ", cx),
            check: i.is_task(),
            meta: meta.iter().map(|m| self.wide(m, cx) + 0.8).sum(),
            kids: self.b.children.get(&i.id).into_iter().flatten().filter_map(|c| self.b.item(c)).map(|c| self.wide(&c.title, cx)).collect(),
        }
    }

    /// The height asked for, with the hand or the spring on it. None is as high as it needs.
    pub fn size_of(&self, i: &Item, ctype: &str, cid: &str) -> Option<f32> {
        if !i.open() {
            return None;
        }
        if let Some(Pull::Size { item, at, now, .. }) = &self.pull && *item == i.id && (at.0.as_str(), at.1.as_str()) == (ctype, cid) {
            return Some(*now);
        }
        let bump = if self.bump.0 == i.id { self.bump.2 } else { 0. };
        i.size.map(|s| s as f32 + bump).or((bump.abs() > 0.5).then(|| self.plain_of(i, ctype, cid) + bump))
    }

    fn plain_of(&self, i: &Item, ctype: &str, cid: &str) -> f32 {
        self.seen_at(i, ctype, cid).map_or(34., |b| if i.size.is_some() { 34. } else { f32::from(b.size.height) / self.zoom_at(ctype) })
    }

    fn seen_at(&self, i: &Item, ctype: &str, cid: &str) -> Option<Bounds<Pixels>> {
        self.motion.borrow().seen.get(crate::board::slot(ctype, crate::board::cid2(ctype, cid), &i.id).as_str()).copied()
    }

    /// The width of a card in a list. The board knows; elsewhere it is what it last was.
    pub fn width_of(&self, i: &Item, ctype: &str, cid: &str) -> Option<f32> {
        if ctype == DAY && self.view == View::Board { Some(self.lay.day_w - 11.) } else { self.seen_at(i, ctype, cid).map(|b| f32::from(b.size.width) / self.zoom_at(ctype)) }
    }

    /// The corner to pull. It shows when the card is under the pointer or selected.
    pub fn corner(&self, i: &Item, ctype: &str, cid: &str, here: bool, k: Ink, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (id, ctype, cid) = (i.id.clone(), ctype.to_string(), cid.to_string());
        let c = if here { k.on_go } else { k.ink };
        div()
            .id("corner")
            .absolute()
            .right_0()
            .bottom_0()
            .size(px(16.))
            .cursor_nwse_resize()
            .occlude()
            .child(div().absolute().right(px(2.)).bottom(px(2.)).size(px(9.)).border_r_2().border_b_2().border_color(c).when(!here, |d| d.invisible().group_hover("card", |d| d.visible())))
            .on_mouse_down(MouseButton::Left, cx.listener(move |t, e: &MouseDownEvent, w, cx| {
                cx.stop_propagation();
                w.focus(&t.focus, cx);
                t.edit = None;
                t.grab_corner(&id, &ctype, &cid, e.click_count > 1, e.position, cx)
            }))
            // The card must not take the end of a pull for a click.
            .on_click(|_, _, cx| cx.stop_propagation())
    }

    fn grab_corner(&mut self, id: &str, ctype: &str, cid: &str, twice: bool, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(i) = self.b.item(id).cloned() else { return };
        // A bar over several days is drawn by itself, under its own name.
        let long = ctype == DAY && self.view == View::Board && self.b.placed(id, DAY).is_some_and(|p| p.span > 1);
        let b = if long { self.motion.borrow().seen.get(format!("day|{id}").as_str()).copied() } else { self.seen_at(&i, ctype, cid) };
        let Some(b) = b else { return };
        self.select(ctype, cid, Some(id.into()), cx);
        if twice {
            self.pull = None;
            return self.resize(id, None, cx);
        }
        let meta = self.meta_text(&i, ctype, cid, cx);
        let z = self.zoom_at(ctype);
        let plain = plain(&self.goods(&i, &meta, cx), f32::from(b.size.width) / z);
        self.pull = Some(Pull::Size { item: id.into(), at: (ctype.into(), cid.into()), from: at, was: b, now: f32::from(b.size.height) / z, plain, long });
        cx.notify();
    }

    /// The hand moved. True if a corner is what it holds.
    pub fn pull_corner(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        let z = match &self.pull { Some(Pull::Size { at, .. }) => self.zoom_at(&at.0), _ => 1. };
        let Some(Pull::Size { item, at, from, was, now, plain, long }) = &mut self.pull else { return false };
        let d = e.position - *from;
        let (dx, dy) = (f32::from(d.x), f32::from(d.y));
        let dw = self.lay.day_w;
        // Pulled out over the next day, or a bar pulled down: it leaves the list and lies on top.
        if at.0 == DAY && self.view == View::Board && if *long { dy.abs() > 14. } else { dx > dw * 0.3 } {
            let (item, from, was) = (item.clone(), *from, *was);
            let o = self.body.get().origin;
            let r = [f32::from(was.origin.x - o.x) + self.scroll_x, f32::from(was.origin.y - o.y), was.size.width.into(), was.size.height.into()];
            let today = self.today.clone();
            self.motion.borrow_mut().forget(&format!("free|{item}"));
            let y = self.rest_at(self.b.item(&item).map_or(0, |i| self.day_part(i)), r[1]);
            self.act(cx, |s| s.float(&item, None, &today, ((r[0] / dw) as f64, y as f64, (r[2] / dw) as f64, r[3] as f64)));
            self.pull = Some(Pull::Free { item, edge: Edge::Corner, from, was: r, now: [r[0], r[1], r[2] + dx, (r[3] + dy).max(34.)] });
            self.tap(Tap::Snap);
            cx.notify();
            return true;
        }
        if *long {
            return true;
        }
        let was_plain = *now <= *plain + PLAIN;
        *now = ((f32::from(was.size.height) + dy) / z).clamp(*plain, 1600.);
        if (*now <= *plain + PLAIN) != was_plain {
            self.tap(Tap::Snap);
        }
        cx.notify();
        true
    }

    /// Let go of a corner: it springs a little, and small is ordinary again.
    pub fn corner_end(&mut self, item: &str, was: f32, now: f32, plain: f32, cx: &mut Context<Self>) {
        if (now - was).abs() < 1. {
            return;
        }
        let to = (now > plain + PLAIN).then_some(now as f64);
        self.settle = Some((item.into(), Instant::now(), 0., ((now - was) * 0.2).clamp(-36., 36.)));
        self.act(cx, |s| s.edit(item, "resize", &[("size", json!(to))]));
        self.tap(Tap::Land);
    }

    /// Give a card a height; None is its own. It springs there from what it was.
    pub fn resize(&mut self, id: &str, to: Option<f64>, cx: &mut Context<Self>) {
        let Some(i) = self.b.item(id).cloned() else { return };
        if let Some(p) = self.b.placed(id, DAY).filter(|p| p.free || p.span > 1).cloned() {
            let dw = self.lay.day_w as f64;
            let meta = self.meta_text(&i, DAY, &p.cid, cx);
            let (x, y, w) = if p.free { (p.x, p.y, p.w) } else { (0.03, if self.day_part(&i) > 0 { PART_HEAD as f64 + 4. } else { self.clear_y(&p.cid) as f64 }, p.span as f64 - 0.06) };
            let h = to.unwrap_or(plain(&self.goods(&i, &meta, cx), (w * dw) as f32) as f64 + 2.);
            self.settle = Some((id.into(), Instant::now(), 0., (if p.free { p.h } else { 34. } - h) as f32));
            self.act(cx, |s| {
                s.batch("resize", |s| {
                    s.set_free(id, &p.cid, Some((x, y, w, h)))?;
                    s.edit(id, "", &[("size", to.map_or(Value::Null, |t| json!(t)))])
                })
            });
        } else {
            let (ctype, cid) = (self.cur.ctype.clone(), self.cur.cid.clone());
            let was = self.seen_at(&i, &ctype, &cid).map_or(34., |b| f32::from(b.size.height) / self.zoom_at(&ctype));
            let next = to.map_or_else(|| plain(&self.goods(&i, &self.meta_text(&i, &ctype, &cid, cx), cx), self.width_of(&i, &ctype, &cid).unwrap_or(230.)), |t| t as f32);
            self.settle = Some((id.into(), Instant::now(), 0., was - next));
            self.act(cx, |s| s.edit(id, "resize", &[("size", json!(to))]));
        }
        self.tap(Tap::Land);
    }

    /// One step bigger or smaller, from the keys.
    pub fn resize_step(&mut self, id: &str, up: bool, cx: &mut Context<Self>) {
        let free = self.b.placed(id, DAY).filter(|p| p.free).map(|p| p.h);
        let now = free.or(self.b.item(id).and_then(|i| i.size)).unwrap_or(0.);
        let to = if up { STEPS.iter().copied().find(|s| *s > now + 4.).unwrap_or(now.max(STEPS[3])) } else { STEPS.iter().rev().copied().find(|s| *s < now - 4.).unwrap_or(0.) };
        if to != now {
            self.resize(id, (to > 0.).then_some(to), cx)
        }
    }

    /// What is in a card that was pulled bigger: the checkbox, icon and words at the size
    /// that fills it, then the small print, subtasks and as much of its notes as there is room for.
    #[allow(clippy::too_many_arguments)]
    pub fn blown(&self, i: &Item, f: Fit, meta: Vec<AnyElement>, here: bool, renaming: bool, h: f32, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let Fit { s, m, icon: at, stack } = f;
        let (icon, colour) = self.face(i);
        let soft = if here { k.on_go } else { k.soft };
        let badge = i.badge();
        let title = if renaming {
            div().bg(k.sheet).text_color(k.ink).child(Input::new(&self.input).appearance(false).bordered(false).text_size(px((TEXT * s).min(28.))).line_height(px((LINE * s).min(36.))).h(px((20. * s).min(40.)))).into_any_element()
        } else {
            div().w_full().text_size(px(TEXT * s)).line_height(px(line(s))).font_weight(if s > 1.5 { FontWeight::BOLD } else { FontWeight::MEDIUM }).child(if i.title.is_empty() { "Untitled".into() } else { i.title.clone() }).into_any_element()
        };
        let lead = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7. * s))
            .when(i.is_task(), |d| d.child(self.check_at(i, if stack { at * 0.8 } else { 16. * s }, soft, k, cx)))
            .child(pix::tile_at(&icon, colour, at, k))
            .when(stack && !badge.is_empty(), |d| d.child(div().text_size(px(at * 0.8)).line_height(px(at)).font_weight(FontWeight::BOLD).text_color(if here { k.on_go } else if i.urgent { k.red } else { k.ink }).child(badge)));
        let kids = self.b.children.get(&i.id).cloned().unwrap_or_default();
        let kids: Vec<_> = kids
            .iter()
            .filter_map(|c| self.b.item(c))
            .map(|c| div().flex_none().pt(px(4. * m)).flex().gap(px(7. * m)).text_size(px(12.5 * m)).line_height(px(LINE * m)).when(!here && !c.open(), |d| d.text_color(k.faint)).child(self.check_at(c, 16. * m, soft, k, cx)).child(div().flex_1().min_w_0().child(c.title.clone())))
            .collect();
        let body = (!i.body.trim().is_empty() && h > 110.).then(|| div().flex_1().min_h_0().overflow_hidden().pt(px(4. * m)).text_size(px(12.5 * m)).line_height(px(LINE * m)).text_color(soft).child(i.body.chars().take(1200).collect::<String>()));
        div()
            .size_full()
            .overflow_hidden()
            .px(px(7. * s))
            .py(px(6. * s))
            .flex()
            .flex_col()
            .when(body.is_none(), |d| d.justify_center())
            .child(if stack { div().flex_none().flex().flex_col().gap(px(5. * s)).child(lead).child(title) } else { div().flex_none().flex().gap(px(7. * s)).child(lead.items_start()).child(div().flex_1().min_w_0().child(title)).when(!badge.is_empty(), |d| d.child(div().flex_none().text_size(px(TEXT * s)).line_height(px(line(s))).font_weight(FontWeight::BOLD).child(badge))) })
            .when(!meta.is_empty(), |d| d.child(div().flex_none().flex().flex_wrap().gap_x(px(8. * m)).text_size(px(11.5 * m)).line_height(px(16. * m)).children(meta)))
            .children(kids)
            .children(body)
            .into_any_element()
    }

    /// The fit for a card of this size. With notes in it, they get the last third.
    pub fn fit_of(&self, i: &Item, meta: &[String], w: f32, h: f32, cx: &App) -> Fit {
        let h2 = if i.body.trim().is_empty() || h <= 110. { h } else { h * 0.66 };
        fit(&self.goods(i, meta, cx), w - 2., h2 - 2.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn g(words: &[usize], meta: f32, kids: usize) -> Goods {
        Goods { words: words.iter().map(|n| *n as f32 * 0.55).collect(), space: 0.28, check: true, meta, kids: vec![6.; kids] }
    }

    #[test]
    fn everything_grows_to_fill_the_card() {
        for goods in [g(&[4, 4], 0., 0), g(&[4, 3, 6, 7, 3], 9., 0), g(&[14], 5., 2), g(&[], 0., 0)] {
            for w in [120., 220., 900.] {
                let mut last = 0.;
                for h in [30., 60., 100., 200., 400., 900.] {
                    let f = fit(&goods, w, h);
                    assert!(f.s >= last * 0.9, "bigger card, bigger words: {w} {h}");
                    last = f.s;
                    if f.s > 1. {
                        assert!(tall(&goods, f.s, w, f.stack).unwrap() <= h, "it fits: {w} {h}");
                        assert!(f.icon <= w, "so does the icon");
                    }
                }
            }
        }
        let f = fit(&g(&[3, 4], 0., 0), 220., 400.);
        assert!(f.s > 2.8 && f.stack && f.icon > 60., "comically: {} {}", f.s, f.icon);
        assert_eq!(fit(&g(&[3, 4], 0., 0), 220., 30.).s, 1.);
    }
}
