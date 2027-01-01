//! Finding the way on the Space: the little map, the zoom buttons, and the flight there.

use crate::{app::*, motion::{LENGTH, moook, ms}, pix::pix, theme::*};
use gpui_kit::{prelude::FluentBuilder, *};
use std::time::Instant;
use tdx_core::draw::Box4;

const MAP: (f32, f32) = (168., 108.);

/// The piece of the page the map shows, and how small.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sheet {
    pub x: f32,
    pub y: f32,
    pub s: f32,
}

fn join(v: impl Iterator<Item = Box4>) -> Option<Box4> {
    v.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
}

/// Everything and the view, in the middle of the map.
fn sheet(all: Box4) -> Sheet {
    let (w, h) = ((all.2 - all.0).max(1.) * 1.08, (all.3 - all.1).max(1.) * 1.08);
    let s = (MAP.0 / w).min(MAP.1 / h);
    Sheet { x: (all.0 + all.2) / 2. - MAP.0 / s / 2., y: (all.1 + all.3) / 2. - MAP.1 / s / 2., s }
}

/// Part of the way from one view to another: the middle travels straight, the zoom evenly.
fn between(a: [f32; 3], b: [f32; 3], size: (f32, f32), p: f32) -> [f32; 3] {
    let c = |v: [f32; 3]| (v[0] + size.0 / v[2] / 2., v[1] + size.1 / v[2] / 2.);
    let (ca, cb) = (c(a), c(b));
    let z = a[2] * (b[2] / a[2]).powf(p.clamp(0., 1.));
    [ca.0 + (cb.0 - ca.0) * p - size.0 / z / 2., ca.1 + (cb.1 - ca.1) * p - size.1 / z / 2., z]
}

impl Tdx {
    fn page_size(&self) -> (f32, f32) {
        let f = self.sp.frame.get().size;
        (f32::from(f.width).max(1.), f32::from(f.height).max(1.))
    }

    /// Everything on the page, as one box.
    pub fn extent(&self) -> Option<Box4> {
        join(self.taken().into_iter().map(|t| (t.0, t.1, t.0 + t.2, t.1 + t.3)).chain(self.art_bounds()))
    }

    /// Go there on Pebble's curve. Ends exactly on it.
    pub fn fly(&mut self, to: [f32; 3], cx: &mut Context<Self>) {
        if self.lay.space != to {
            self.sp.fly = Some((self.lay.space, to, Instant::now()));
            self.sp.still = true;
            cx.notify();
        }
    }

    pub fn flying(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((from, to, t)) = self.sp.fly else { return };
        self.sp.still = true;
        match moook(ms(t), 100.).filter(|_| !cx.reduce_motion()) {
            Some(left) => self.lay.space = between(from, to, self.page_size(), 1. - left / 100.),
            None => {
                debug_assert!(ms(t) >= LENGTH || cx.reduce_motion());
                self.lay.space = to;
                self.sp.fly = None;
                self.lay.save();
            }
        }
        window.request_animation_frame();
    }

    /// Where a flight is going, or where we are.
    fn bound(&self) -> [f32; 3] {
        self.sp.fly.map_or(self.lay.space, |f| f.1)
    }

    /// The same middle, another zoom.
    pub fn zoom_to(&mut self, z: f32, cx: &mut Context<Self>) {
        let (w, h) = self.page_size();
        let [x, y, was] = self.bound();
        let z = z.clamp(0.15, 3.);
        self.fly([x + w / was / 2. - w / z / 2., y + h / was / 2. - h / z / 2., z], cx);
    }

    pub fn zoom_step(&mut self, by: f32, cx: &mut Context<Self>) {
        let z = self.bound()[2] * by;
        // Passing 100% stops there.
        let was = self.bound()[2];
        self.zoom_to(if (was < 0.99 && z > 0.93 || was > 1.01 && z < 1.07) && (z - 1.).abs() < 0.2 { 1. } else { z }, cx);
    }

    /// The middle of everything, as big as it is now.
    pub fn go_home(&mut self, cx: &mut Context<Self>) {
        let (w, h) = self.page_size();
        let z = self.bound()[2];
        let (x, y) = self.extent().map_or((w / 2. - 40., h / 2. - 40.), |b| ((b.0 + b.2) / 2., (b.1 + b.3) / 2.));
        self.fly([x - w / z / 2., y - h / z / 2., z], cx);
    }

    fn map_go(&mut self, at: Point<Pixels>, glide: bool, cx: &mut Context<Self>) {
        let Some(m) = self.sp.map_held else { return };
        let (w, h) = self.page_size();
        let z = self.bound()[2];
        let d = at - self.sp.map_at.get().origin;
        let to = [m.x + f32::from(d.x) / m.s - w / z / 2., m.y + f32::from(d.y) / m.s - h / z / 2., z];
        if glide {
            return self.fly(to, cx);
        }
        self.sp.fly = None;
        self.lay.space = to;
        self.sp.still = true;
        cx.notify();
    }

    pub fn render_hud(&self, blocks: Vec<(Box4, Hsla)>, k: Ink, cx: &mut Context<Self>) -> AnyElement {
        let (w, h) = self.page_size();
        let [x, y, z] = self.lay.space;
        let view = (x, y, x + w / z, y + h / z);
        let b = |id: &'static str, say: Option<String>, icon: &'static str, tip: &'static str, cx: &mut Context<Self>| {
            let key = self.key(id);
            let tip = if key.is_empty() { tip.to_string() } else { format!("{tip}  {key}") };
            div().id(id).h(px(26.)).min_w(px(20.)).flex_1().flex().items_center().justify_center().cursor_pointer().hover(|d| d.bg(k.go).text_color(k.on_go)).map(|d| match say { Some(s) => d.child(chicago(s)), None => d.child(pix(icon, 16.)) }).tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx)).on_click(cx.listener(move |t, _, w, cx| {
                t.run_space(id, w, cx);
            }))
        };
        let row = div().flex().w_full()
            .child(b("zoom-out", Some("−".into()), "", "Smaller", cx))
            .child(b("zoom-fit", Some(format!("{:.0}%", z * 100.)), "", "Back to 100%", cx).min_w(px(42.)))
            .child(b("zoom-in", Some("+".into()), "", "Bigger", cx))
            .child(b("space-home", None, "centre", "To the middle of everything", cx))
            .child(b("space-all", None, "expand", "See everything", cx))
            .child(b("space-map", None, "map", "Show or hide the map", cx));
        let map = (self.lay.space_map && !blocks.is_empty()).then(|| {
            let m = self.sp.map_held.unwrap_or_else(|| sheet(join(blocks.iter().map(|b| b.0).chain([view])).unwrap_or(view)));
            let at = self.sp.map_at.clone();
            let paint = canvas(move |b, _, _| at.set(b), move |b, _, window, _| {
                let to = |q: Box4| {
                    let p = |x: f32, y: f32| b.origin + point(px(((x - m.x) * m.s).clamp(0., MAP.0)), px(((y - m.y) * m.s).clamp(0., MAP.1)));
                    Bounds::from_corners(p(q.0, q.1), p(q.2, q.3))
                };
                for (q, c) in &blocks {
                    let mut r = to(*q);
                    // Far out a card is less than a point; it must still be seen.
                    r.size = size(r.size.width.max(px(2.5)), r.size.height.max(px(2.5)));
                    window.paint_quad(fill(r, *c));
                }
                window.paint_quad(quad(to(view), px(0.), hsla(0., 0., 0., 0.), px(2.), k.go, BorderStyle::Solid));
            }).size_full();
            div().id("map").w(px(MAP.0)).h(px(MAP.1)).bg(k.paper).border_b_1().border_color(k.edge).cursor_pointer().overflow_hidden().child(paint)
                .on_mouse_down(MouseButton::Left, cx.listener(move |t, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    t.sp.map_held = Some(m);
                    t.map_go(e.position, true, cx)
                }))
                .on_mouse_move(cx.listener(|t, e: &MouseMoveEvent, _, cx| if e.pressed_button == Some(MouseButton::Left) { t.map_go(e.position, false, cx) } else { t.sp.map_held = None }))
                .on_mouse_up(MouseButton::Left, cx.listener(|t, _, _, cx| { t.sp.map_held = None; cx.notify() }))
                .on_mouse_up_out(MouseButton::Left, cx.listener(|t, _, _, cx| if t.sp.map_held.take().is_some() { cx.notify() }))
        });
        div().id("hud").absolute().left(px(12.)).bottom(px(12.)).w(px(MAP.0 + 4.)).occlude().bg(k.panel).border_2().border_color(k.ink).shadow_lg().children(map).child(row).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_flight_begins_and_ends_where_it_should() {
        let (a, b) = ([-40., -40., 1.], [900., 300., 0.5]);
        let near = |p: [f32; 3], q: [f32; 3]| p.iter().zip(q).all(|(x, y)| (x - y).abs() < 0.01);
        assert!(near(between(a, b, (1000., 700.), 0.), a) && near(between(a, b, (1000., 700.), 1.), b));
        assert!(between(a, b, (1000., 700.), 1.08)[2] >= 0.5, "goes past in place, never in size");
    }

    #[test]
    fn the_map_holds_everything() {
        for all in [(0., 0., 100., 4000.), (-5000., 10., 5000., 20.), (3., 3., 3., 3.)] {
            let m = sheet(all);
            let at = |x: f32, y: f32| ((x - m.x) * m.s, (y - m.y) * m.s);
            let (p, q) = (at(all.0, all.1), at(all.2, all.3));
            assert!(p.0 >= 0. && p.1 >= 0. && q.0 <= MAP.0 && q.1 <= MAP.1, "{all:?}");
        }
    }
}
