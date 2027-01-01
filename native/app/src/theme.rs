//! Pebble's look: a black bar, flat blocks of one strong colour, square corners. Colour
//! always means something (a view, a category, today, late), so most of the screen is paper.
//! Every pair of text and background here passes WCAG AA.

use gpui_kit::{component::{Theme, ThemeMode}, *};
use crate::zoom::px;

#[derive(Clone, Copy)]
pub struct Ink {
    pub dark: bool,
    pub paper: Hsla,
    /// What the panels lie on. It shows between them, so each reads as its own thing.
    pub desk: Hsla,
    pub panel: Hsla,
    /// A panel's title bar, and the line around it.
    pub head: Hsla,
    pub edge: Hsla,
    /// Cards, and anything floating.
    pub sheet: Hsla,
    pub hover: Hsla,
    pub ink: Hsla,
    pub soft: Hsla,
    pub faint: Hsla,
    pub rule: Hsla,
    pub red: Hsla,
    pub green: Hsla,
    /// The top bar, black in both modes like the watch.
    pub bar: Hsla,
    /// The current view's colour, and the text that goes on it.
    pub go: Hsla,
    pub on_go: Hsla,
    pub today: Hsla,
}

/// (name, solid, solid text, light tint, dark tint)
const COLOURS: [(&str, u32, u32, u32, u32); 10] = [
    ("red", 0xc92a1d, 0xffffff, 0xfde8e6, 0x3a1d1d),
    ("orange", 0xf28522, 0x000000, 0xfdeedb, 0x382517),
    ("yellow", 0xffdd33, 0x000000, 0xfef7cc, 0x332c12),
    ("green", 0x49c74b, 0x000000, 0xe3f6e5, 0x183320),
    ("cyan", 0x3cc7e8, 0x000000, 0xdff5fa, 0x143038),
    ("blue", 0x0066cc, 0xffffff, 0xe3eefc, 0x182940),
    ("purple", 0x6b34c9, 0xffffff, 0xefe8fc, 0x2a1f40),
    ("pink", 0xe0559b, 0x000000, 0xfce8f2, 0x3a1c2c),
    ("teal", 0x1a9a94, 0x000000, 0xddf3f1, 0x12302f),
    ("slate", 0x4e525e, 0xffffff, 0xecece8, 0x25272e),
];

fn hex(c: u32) -> Hsla {
    rgb(c).into()
}

/// Names the first version used for list colours.
fn row(name: &str) -> Option<&'static (&'static str, u32, u32, u32, u32)> {
    let n = plain(name);
    COLOURS.iter().find(|r| r.0 == n)
}

/// The colour's name today.
fn plain(name: &str) -> &str {
    match name {
        "amber" => "yellow",
        "sky" => "blue",
        "mint" | "lime" => "green",
        "violet" => "purple",
        n => n,
    }
}

pub fn same_colour(a: &str, b: &str) -> bool {
    plain(a) == plain(b)
}

impl Ink {
    pub fn of(cx: &App) -> Self {
        let dark = Theme::global(cx).mode.is_dark();
        let c = |l: u32, d: u32| hex(if dark { d } else { l });
        Self {
            dark,
            paper: c(0xf7f6f2, 0x111215),
            desk: c(0xc9c5ba, 0x000000),
            panel: c(0xf1eee7, 0x17191f),
            head: c(0xe2ded3, 0x2b2f3a),
            edge: c(0x9d998e, 0x3f4452),
            sheet: c(0xffffff, 0x232731),
            hover: c(0xe9e5dc, 0x2b2f3a),
            ink: c(0x111113, 0xf4f4f6),
            soft: c(0x52525b, 0xa6a8b2),
            faint: c(0x66666f, 0x949aa8),
            rule: c(0xd2cec4, 0x333845),
            red: c(0xb3261a, 0xff8a7d),
            green: c(0x1c7a35, 0x55c96e),
            bar: c(0x111113, 0x000000),
            go: c(0x0066cc, 0x4da3ff),
            on_go: c(0xffffff, 0x000000),
            today: hex(0xffdd33),
        }
    }

    /// The same ink with a view's own accent.
    pub fn accent(mut self, light: u32, dark: u32, on: u32) -> Self {
        self.go = hex(if self.dark { dark } else { light });
        self.on_go = hex(if self.dark { 0x000000 } else { on });
        self
    }

    pub fn tint(&self, name: &str) -> Option<Hsla> {
        row(name).map(|r| hex(if self.dark { r.4 } else { r.3 }))
    }

    /// The full-strength colour and what can be read on it.
    pub fn solid(&self, name: &str) -> (Hsla, Hsla) {
        row(name).map_or((self.hover, self.ink), |r| (hex(r.1), hex(r.2)))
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
            t.colors.muted_foreground = k.faint;
            t.colors.caret = k.go;
            t.colors.selection = k.go.opacity(0.28);
            t.colors.primary = k.go;
            t.colors.primary_foreground = k.on_go;
            t.colors.ring = k.go;
            t.colors.link = k.go;
            t.colors.link_hover = k.go;
            t.colors.popover = k.sheet;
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

/// The gap between panels, which is also the handle that resizes them.
pub const GAP: f32 = 6.;

pub const CHICAGO: &str = "ChicagoFLF";

pub fn chicago(s: impl Into<SharedString>) -> Div {
    div().font_family(CHICAGO).text_size(px(12.)).child(s.into())
}

pub fn fonts(cx: &App) {
    cx.text_system().add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!("../fonts/ChicagoFLF.ttf"))]).ok();
}

/// Follow the system between light and dark.
pub fn follow(window: &mut Window, cx: &mut App) {
    let dark = matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark) && !(cfg!(debug_assertions) && std::env::var_os("TDX_LIGHT").is_some());
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, Some(window), cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn lum(c: u32) -> f32 {
        let f = |s: u32| {
            let v = ((c >> s) & 255) as f32 / 255.;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0)
    }
    fn ratio(a: u32, b: u32) -> f32 {
        let (a, b) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
        (a + 0.05) / (b + 0.05)
    }

    #[test]
    fn everything_can_be_read() {
        for (n, solid, on, light, dark) in COLOURS {
            assert!(ratio(solid, on) >= 4.5, "{n} solid {}", ratio(solid, on));
            assert!(ratio(light, 0x52525b) >= 4.5 && ratio(dark, 0xa6a8b2) >= 4.5, "{n} tint");
        }
        for (text, papers) in [(0x66666f, [0xf1eee7, 0xffffff]), (0xb3261a, [0xe9e5dc, 0xf1eee7]), (0x949aa8, [0x111215, 0x232731]), (0xff8a7d, [0x2b2f3a, 0x232731]), (0x52525b, [0xe2ded3, 0xf1eee7]), (0xa6a8b2, [0x2b2f3a, 0x232731])] {
            for p in papers {
                assert!(ratio(text, p) >= 4.5, "{text:x} on {p:x} is {}", ratio(text, p));
            }
        }
    }
}
