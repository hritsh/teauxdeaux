//! ⌘+ and ⌘− on one panel. A panel's parts ask `px` here for their sizes; while that panel is
//! being put together it answers in that panel's own scale. Everywhere else it is plain points.

use crate::{app::{*, View}, layout::Panel};
use gpui_kit::{AnyElement, App, Bounds, Context, Element, ElementId, Focusable, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, TextStyleRefinement, Window};
use std::cell::{Cell, RefCell};
use tdx_core::model::*;

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.) };
    /// Where each panel was last drawn, to know which one the pointer is on.
    static PLACES: RefCell<Vec<(&'static str, Bounds<Pixels>)>> = const { RefCell::new(vec![]) };
}

pub fn px(v: f32) -> Pixels {
    gpui_kit::px(v * SCALE.get())
}

/// Points whatever the zoom: widths of panels, places under the pointer.
pub fn real(v: f32) -> Pixels {
    gpui_kit::px(v)
}

pub fn scale() -> f32 {
    SCALE.get()
}

/// Puts the old scale back when it goes out of sight, whatever happens in between.
pub struct Scaled(f32);

pub fn scaled(to: f32) -> Scaled {
    Scaled(SCALE.replace(to))
}

impl Drop for Scaled {
    fn drop(&mut self) {
        SCALE.set(self.0);
    }
}

/// A panel's content, with its words and its spacing at that scale too, also in the parts
/// that are only put together while it is laid out.
pub struct Zoomed {
    key: &'static str,
    z: f32,
    el: AnyElement,
}

pub fn zoomed(key: &'static str, z: f32, el: impl IntoElement) -> Zoomed {
    Zoomed { key, z, el: el.into_any_element() }
}

impl Zoomed {
    fn within<R>(&mut self, window: &mut Window, f: impl FnOnce(&mut AnyElement, &mut Window) -> R) -> R {
        let _s = scaled(self.z);
        let el = &mut self.el;
        if self.z == 1. {
            return f(el, window);
        }
        let rem = window.rem_size() * self.z;
        let style = TextStyleRefinement { font_size: Some(px(13.5).into()), line_height: Some(px(18.).into()), ..Default::default() };
        window.with_rem_size(Some(rem), |w| w.with_text_style(Some(style), |w| f(el, w)))
    }
}

impl Element for Zoomed {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.within(window, |el, w| el.request_layout(w, cx)), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, at: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        PLACES.with_borrow_mut(|v| match v.iter_mut().find(|p| p.0 == self.key) {
            Some(p) => p.1 = at,
            None => v.push((self.key, at)),
        });
        self.within(window, |el, w| { el.prepaint(w, cx); })
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.within(window, |el, w| el.paint(w, cx))
    }
}

const NAMES: [(&str, &str); 11] = [("inbox", "Inbox"), ("pad", "Scratchpad"), ("lists", "Lists"), ("side", "Sidebar"), ("space-side", "Categories"), ("agent", "Agent"), ("notes", "Notes"), ("kanban", "Kanban"), ("matrix", "Matrix"), ("month", "Month"), ("shelf", "Shelf")];

pub fn panel_key(p: Panel) -> &'static str {
    match p {
        Panel::Inbox => "inbox",
        Panel::Pad => "pad",
        Panel::Lists => "lists",
    }
}

impl Tdx {
    pub fn zoom_of(&self, key: &str) -> f32 {
        self.lay.zooms.get(key).copied().unwrap_or(1.)
    }

    /// The scale of the list a card is in.
    pub fn zoom_at(&self, ctype: &str) -> f32 {
        self.zoom_of(match ctype {
            TRAY => "inbox",
            CAT if self.view == View::Space => "space-side",
            STAGE => "kanban",
            QUAD => "matrix",
            LIST | IMPORTANT => "lists",
            DAY if self.view == View::Month => "month",
            _ => return 1.,
        })
    }

    /// The panel ⌘+ is about: the one being written in, else the one under the pointer, else
    /// the view. None if the view has a zoom of its own.
    fn zoom_target(&self, window: &Window, cx: &Context<Self>) -> Option<&'static str> {
        if self.pad.read(cx).focus_handle(cx).is_focused(window) {
            return Some("pad");
        }
        if self.pi_input.read(cx).focus_handle(cx).is_focused(window) {
            return Some("agent");
        }
        let at = window.mouse_position();
        let here = |key: &str| PLACES.with_borrow(|v| v.iter().any(|p| p.0 == key && p.1.contains(&at)));
        let there = |key: &str| match key {
            "agent" => self.lay.agent,
            "side" => self.side() && self.view != View::Space,
            "space-side" => self.view == View::Space && !self.lay.space_side.is_empty(),
            "inbox" => self.lay.shown(Panel::Inbox),
            "pad" => self.lay.shown(Panel::Pad),
            "lists" => self.lay.shown(Panel::Lists) && !matches!(self.view, View::Space | View::Notes),
            _ => false,
        };
        if let Some(n) = NAMES.iter().find(|n| there(n.0) && here(n.0)) {
            return Some(n.0);
        }
        match self.view {
            View::Notes if !self.on_canvas() => Some("notes"),
            View::Kanban => Some("kanban"),
            View::Matrix => Some("matrix"),
            View::Month => Some("month"),
            View::Shelf => Some("shelf"),
            _ => None,
        }
    }

    /// True if a panel took it.
    pub fn zoom_panel(&mut self, cmd: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.view == View::Vault {
            return false;
        }
        let Some(key) = self.zoom_target(window, cx) else { return false };
        let z = stepped(self.zoom_of(key), cmd);
        if z == 1. {
            self.lay.zooms.remove(key);
        } else {
            self.lay.zooms.insert(key.into(), z);
        }
        self.lay.save();
        let name = NAMES.iter().find(|n| n.0 == key).map_or(key, |n| n.1);
        self.say(format!("{name} {:.0}%", z * 100.), cx);
        true
    }
}

fn stepped(z: f32, cmd: &str) -> f32 {
    let z = match cmd { "zoom-in" => z + 0.1, "zoom-out" => z - 0.1, _ => 1. };
    ((z * 10.).round() / 10.).clamp(0.7, 2.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn only_inside_and_back_after() {
        assert_eq!(px(10.), gpui_kit::px(10.));
        {
            let _a = scaled(1.5);
            assert_eq!(px(10.), gpui_kit::px(15.));
            {
                let _b = scaled(0.8);
                assert_eq!(px(10.), gpui_kit::px(8.));
            }
            assert_eq!(scale(), 1.5);
        }
        assert_eq!(scale(), 1.);
    }

    #[test]
    fn steps_are_even_and_come_back() {
        let mut z = 1.;
        for _ in 0..30 { z = stepped(z, "zoom-in"); }
        assert_eq!(z, 2.);
        for _ in 0..10 { z = stepped(z, "zoom-out"); }
        assert_eq!(z, 1.);
        assert_eq!(stepped(1.7, "zoom-fit"), 1.);
    }
}
