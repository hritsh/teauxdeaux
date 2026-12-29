//! Old tasks, one at a time, one key each. Never runs by itself.

use crate::{app::*, motion::{Tap, slide}, pix::tile, theme::*};
use gpui_kit::{prelude::FluentBuilder, *};
use tdx_core::model::*;

pub struct Sweep {
    ids: Vec<String>,
    at: usize,
    tally: [usize; 4],
}

const WAYS: [(&str, &str, &str, &str); 4] = [("k", "Keep", "still true, leave it", "blue"), ("t", "Today", "do it today", "yellow"), ("s", "Someday", "out of sight, on the shelf", "purple"), ("x", "Drop", "not doing this", "red")];

impl Tdx {
    pub fn start_sweep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.b.quiet(&self.today).iter().map(|i| i.id.clone()).collect();
        if ids.is_empty() {
            return self.say("Nothing old to sweep", cx);
        }
        self.sweep = Some(Sweep { ids, at: 0, tally: [0; 4] });
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// True if the key belonged to the sweep.
    pub fn sweep_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.sweep.is_none() {
            return false;
        }
        match key {
            "k" | "t" | "s" | "x" => self.sweep_do(WAYS.iter().position(|w| w.0 == key).unwrap(), cx),
            "z" | "left" => {
                if self.sweep.as_ref().is_some_and(|s| s.at > 0) {
                    self.act(cx, |s| s.undo());
                    if let Some(s) = &mut self.sweep {
                        s.at -= 1;
                    }
                }
            }
            "right" | "space" | "enter" => self.sweep_next(cx),
            _ => return false,
        }
        true
    }

    fn sweep_do(&mut self, way: usize, cx: &mut Context<Self>) {
        let Some(id) = self.sweep.as_ref().and_then(|s| s.ids.get(s.at)).cloned() else { return };
        let today = self.today.clone();
        self.act(cx, |s| match way {
            0 => s.keep(&id),
            1 => s.schedule(&id, Some(&today), None, None),
            2 => s.batch("someday", |s| {
                s.schedule(&id, None, None, None)?;
                s.unplace(&id, TRAY, INBOX)?;
                s.edit(&id, "", &[("kind", serde_json::json!("idea")), ("stage", serde_json::json!(null))])
            }),
            _ => s.set_status(&id, "wont_do"),
        });
        self.tap(Tap::Land);
        if let Some(s) = &mut self.sweep {
            s.tally[way] += 1;
        }
        self.sweep_next(cx);
    }

    fn sweep_next(&mut self, cx: &mut Context<Self>) {
        let Some(s) = &mut self.sweep else { return };
        s.at += 1;
        if s.at >= s.ids.len() {
            let t = s.tally;
            self.sweep = None;
            self.say(format!("Swept. Kept {}, today {}, someday {}, dropped {}", t[0], t[1], t[2], t[3]), cx);
        }
        cx.notify();
    }

    pub fn render_sweep(&self, k: Ink, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.sweep.as_ref()?;
        let i = self.b.item(s.ids.get(s.at)?)?;
        let (icon, colour) = self.face(i);
        let days = (tdx_core::store::now_ms() - i.created_at) / 86_400_000;
        let done = s.at as f32 / s.ids.len() as f32;
        let ways = WAYS.iter().enumerate().map(|(n, (key, name, what, col))| {
            let (bg, on) = k.solid(col);
            div()
                .id(*key)
                .flex_1()
                .p_3()
                .bg(bg)
                .text_color(on)
                .cursor_pointer()
                .hover(|d| d.opacity(0.85))
                .child(div().flex().gap_2().child(chicago(key.to_uppercase()).text_size(px(17.))).child(chicago(*name).text_size(px(15.))))
                .child(div().pt_1().text_size(px(12.)).child(*what))
                .on_click(cx.listener(move |t, _, _, cx| t.sweep_do(n, cx)))
        });
        let ways: Vec<_> = ways.collect();
        // Each card slides in from the side the last one left by.
        let card = div()
            .p_5()
            .flex()
            .gap_4()
            .items_center()
            .child(tile(&icon, colour, 56., k))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(20.)).line_height(px(27.)).font_weight(FontWeight::MEDIUM).child(i.title.clone()))
                    .child(div().pt_1().text_color(k.soft).child(format!("{days} days old{}", i.due_date.as_ref().map(|d| format!(", was for {}", short_date(d, &self.today))).unwrap_or_default())))
                    .when(!i.body.is_empty(), |d| d.child(div().pt_1().text_color(k.soft).line_clamp(3).child(i.body.clone()))),
            );
        let key = format!("sweep{}", s.at);
        self.motion.borrow_mut().forget(&format!("sweep{}", s.at + 1));
        Some(
            div()
                .id("sweep")
                .absolute()
                .size_full()
                .occlude()
                .bg(k.paper.opacity(0.94))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(640.))
                        .bg(k.sheet)
                        .border_2()
                        .border_color(k.ink)
                        .child(div().h(px(6.)).w_full().bg(k.hover).child(div().h_full().w(relative(done)).bg(rgb(0x49c74b))))
                        .child(div().px_5().pt_3().flex().text_color(k.soft).child(chicago(format!("Sweep  {} of {}", s.at + 1, s.ids.len()))).child(div().flex_1()).child(div().child("space skips, z goes back, esc stops")))
                        .child(slide(key, &self.motion, Point::default(), true, card))
                        .child(div().flex().children(ways)),
                )
                .into_any_element(),
        )
    }
}
