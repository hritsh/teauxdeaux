//! Movement the way PebbleOS does it. Its "moook" curve hesitates, jumps, overshoots by a
//! few pixels and settles. The watch steps it at 30 fps; the shape and timing here are the
//! same but drawn at the screen's own rate. Anything that changes place springs there.
//! When nothing moves, nothing is drawn.

use gpui_kit::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Instant};

pub const LENGTH: f32 = 280.;

/// What is left of a journey of `d` points after `ms`, or None once it has arrived.
/// Negative means it has gone past and is coming back.
pub fn moook(ms: f32, d: f32) -> Option<f32> {
    let a = d.abs();
    if ms >= LENGTH || a < 0.5 {
        return None;
    }
    let over = (a * 0.12).min(8.);
    let keys = [(0., a), (33., a - a.min(1.)), (66., a - a.min(20.).min(a * 0.25)), (133., -over), (200., -over * 0.45), (LENGTH, 0.)];
    let i = keys.iter().rposition(|k| k.0 <= ms)?;
    let ((t0, v0), (t1, v1)) = (keys[i], keys[(i + 1).min(keys.len() - 1)]);
    let t = ((ms - t0) / (t1 - t0).max(1.)).clamp(0., 1.);
    Some(d.signum() * (v0 + (v1 - v0) * t * t * (3. - 2. * t)))
}

pub fn ms(since: Instant) -> f32 {
    since.elapsed().as_secs_f32() * 1000.
}

struct Rest {
    at: Point<Pixels>,
    from: Point<Pixels>,
    start: Instant,
}

impl Rest {
    fn off(&self) -> Option<Point<Pixels>> {
        let (x, y) = (f32::from(self.from.x), f32::from(self.from.y));
        let d = (x * x + y * y).sqrt();
        let f = moook(ms(self.start), d)? / d;
        Some(point(px(x * f), px(y * f)))
    }
}

/// Where everything on screen last came to rest.
#[derive(Default)]
pub struct Motion {
    rests: HashMap<SharedString, Rest>,
    /// Where each thing was last drawn, in the window.
    pub seen: HashMap<SharedString, Bounds<Pixels>>,
    /// The frame itself changed (window size, a panel, zoom): move without animating.
    pub snap: bool,
}

pub type Stage = Rc<RefCell<Motion>>;

impl Motion {
    pub fn clear(&mut self) {
        self.rests.clear();
        self.seen.clear();
    }
    /// Pretend it rested at `at`, so its next place is reached from there.
    pub fn put(&mut self, key: &str, at: Point<Pixels>) {
        self.rests.insert(SharedString::from(key.to_string()), Rest { at, from: Point::default(), start: Instant::now() });
    }
    pub fn forget(&mut self, key: &str) {
        self.rests.remove(key);
    }
}

/// Wraps an element so that it springs whenever its place changes. `origin` cancels
/// scrolling that the layout does by hand.
pub struct Slide {
    key: SharedString,
    child: AnyElement,
    stage: Stage,
    origin: Point<Pixels>,
    pop: bool,
}

pub fn slide(key: impl Into<SharedString>, stage: &Stage, origin: Point<Pixels>, pop: bool, child: impl IntoElement) -> Slide {
    Slide { key: key.into(), child: child.into_any_element(), stage: stage.clone(), origin, pop }
}

impl Element for Slide {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        // The layout position without any scrolling: only a real move counts as one.
        let rest = bounds.origin - window.element_offset() + self.origin;
        let still = cx.reduce_motion();
        let off = {
            let mut m = self.stage.borrow_mut();
            let snap = m.snap || still;
            let r = m.rests.entry(self.key.clone()).or_insert_with(|| Rest { at: if self.pop && !still { rest - point(px(0.), px(16.)) } else { rest }, from: Point::default(), start: Instant::now() });
            let d = r.at - rest;
            if snap {
                (r.at, r.from) = (rest, Point::default());
            } else if f32::from(d.x).abs() > 0.6 || f32::from(d.y).abs() > 0.6 {
                r.from = d + r.off().unwrap_or_default();
                (r.at, r.start) = (rest, Instant::now());
            }
            let off = r.off();
            m.seen.insert(self.key.clone(), bounds);
            off
        };
        match off {
            Some(o) => {
                window.request_animation_frame();
                window.with_element_offset(o, |w| self.child.prepaint(w, cx));
            }
            None => {
                self.child.prepaint(window, cx);
            }
        }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.paint(window, cx);
    }
}

#[derive(Clone, Copy)]
pub enum Tap {
    /// Something lined up.
    Snap,
    /// Something landed.
    Land,
}

/// A tap from the trackpad, like Final Cut's snapping. Macs without one do nothing.
pub fn tap(t: Tap) {
    use objc2_app_kit::{NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime, NSHapticFeedbackPerformer};
    let p = match t {
        Tap::Snap => NSHapticFeedbackPattern::Alignment,
        Tap::Land => NSHapticFeedbackPattern::Generic,
    };
    NSHapticFeedbackManager::defaultPerformer().performFeedbackPattern_performanceTime(p, NSHapticFeedbackPerformanceTime::Now);
}

#[cfg(test)]
mod tests {
    use super::moook;

    #[test]
    fn it_starts_there_overshoots_and_stops() {
        for d in [4., 40., -600.] {
            assert_eq!(moook(0., d), Some(d));
            assert!(moook(133., d).unwrap() * f32::signum(d) < 0., "goes past");
            assert!(moook(133., d).unwrap().abs() <= 8.);
            assert_eq!(moook(281., d), None);
            // No jumps bigger than a frame of a fast slide.
            let v: Vec<f32> = (0..280).filter_map(|t| moook(t as f32, d)).collect();
            assert!(v.windows(2).all(|w| (w[0] - w[1]).abs() < f32::abs(d) * 0.05 + 0.5));
        }
        assert_eq!(moook(10., 0.2), None);
    }
}
