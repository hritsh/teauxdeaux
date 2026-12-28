//! The notebook look: paper, ink, one rule weight, flat tints. Two typefaces, no gradients.

use gpui_kit::{component::{Theme, ThemeMode}, *};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct Ink {
    pub dark: bool,
    pub paper: Hsla,
    pub ink: Hsla,
    pub soft: Hsla,
    pub faint: Hsla,
    pub rule: Hsla,
    pub hover: Hsla,
    pub red: Hsla,
}

impl Ink {
    pub fn of(cx: &App) -> Self {
        let dark = Theme::global(cx).mode.is_dark();
        let c = |l: u32, d: u32| -> Hsla { rgb(if dark { d } else { l }).into() };
        Self {
            dark,
            paper: c(0xffffff, 0x0b0b0c),
            ink: c(0x000000, 0xffffff),
            soft: c(0x5f5f5f, 0xa2a2a6),
            faint: c(0x8f8f8f, 0x77777c),
            rule: c(0xdcdcdc, 0x2c2c30),
            hover: c(0xf1f1f1, 0x1b1b1e),
            red: c(0xc4261d, 0xff7b72),
        }
    }

    pub fn tint(&self, name: &str) -> Option<Hsla> {
        let (l, d) = match name {
            "red" => (0xffe0de, 0x4a2523),
            "orange" => (0xffe7cf, 0x4a3324),
            "amber" => (0xfff3c4, 0x463d1c),
            "lime" => (0xe9f5c9, 0x35401f),
            "mint" => (0xd3f0dd, 0x1e4130),
            "sky" => (0xd6e7fa, 0x1e3550),
            "violet" => (0xe4dbfa, 0x33285a),
            "pink" => (0xfbdcea, 0x47223a),
            _ => return None,
        };
        Some(rgb(if self.dark { d } else { l }).into())
    }

    /// Point the component library at the same paper and ink.
    pub fn apply(&self, cx: &mut App) {
        let k = *self;
        Theme::update(cx, |t| {
            t.colors.background = k.paper;
            t.colors.foreground = k.ink;
            t.colors.border = k.rule;
            t.colors.input = k.rule;
            t.colors.muted = k.hover;
            t.colors.muted_foreground = k.soft;
            t.colors.caret = k.ink;
            t.colors.ring = k.ink;
            t.colors.link = k.ink;
            t.colors.link_hover = k.ink;
            t.colors.popover = k.paper;
            t.colors.table_head = k.hover;
            t.colors.table_head_foreground = k.ink;
            t.colors.table_row_border = k.rule;
            t.radius = px(0.);
            t.radius_lg = px(0.);
            t.shadow = false;
            t.focus_ring = false;
            t.font_size = px(14.);
        });
    }
}

pub const CHICAGO: &str = "ChicagoFLF";

pub fn fonts(cx: &App) {
    cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!("../fonts/ChicagoFLF.ttf"))]).ok();
}

/// Follow the system between light and dark.
pub fn follow(window: &mut Window, cx: &mut App) {
    let dark = matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, Some(window), cx);
}

/// PebbleOS's "moook": two frames of hesitation, a jump, then a 4px overshoot that
/// settles. Stepped at 33 ms with nothing in between, as on the watch.
pub const FRAME: Duration = Duration::from_millis(33);
const STEPS: usize = 7;

/// Offset from rest along a journey of `d` pixels, or None once settled.
pub fn moook(started: Instant, d: f32) -> Option<f32> {
    let n = (started.elapsed().as_millis() / FRAME.as_millis()) as usize;
    if n >= STEPS {
        return None;
    }
    let toward = |k: f32| d.signum() * d.abs().min(k);
    Some(match n {
        0 => d,
        1 => d - toward(1.),
        2 => d - toward(20.),
        3 => -toward(4.),
        4 => -toward(2.),
        5 => -toward(1.),
        _ => 0.,
    })
}

pub fn settled(started: Instant) -> bool {
    started.elapsed() > FRAME * STEPS as u32
}
