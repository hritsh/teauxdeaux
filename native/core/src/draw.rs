//! What is drawn on the Space: lines, shapes and loose words. Each is one synced row, so two
//! machines drawing at once keep both, and undo is the same undo as everywhere.

use crate::store::{Store, now_ms};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub type Pt = (f32, f32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Pen,
    Line,
    Arrow,
    Box,
    Oval,
    Text,
}

/// Short names, because there may be many and each is sent whole.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Shape {
    #[serde(skip)]
    pub id: String,
    pub k: Kind,
    /// Every point of a pen line; two ends; or two opposite corners (top left first).
    pub p: Vec<Pt>,
    /// "ink", or a colour's name.
    pub c: String,
    /// How thick the line is. For words, what their size follows.
    pub w: f32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub f: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub t: String,
    /// The cards or shapes a line's ends hold on to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub b: Option<String>,
    /// When it was made: later ones lie on top.
    pub n: i64,
}

pub type Box4 = (f32, f32, f32, f32);

impl Shape {
    /// Left, top, right, bottom.
    pub fn bounds(&self) -> Box4 {
        let b = self.p.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, q| (b.0.min(q.0), b.1.min(q.1), b.2.max(q.0), b.3.max(q.1)));
        if self.k == Kind::Text && !self.p.is_empty() {
            let (w, h) = words(&self.t, self.size());
            return (b.0, b.1, b.0 + w, b.1 + h);
        }
        if self.p.is_empty() { (0., 0., 0., 0.) } else { b }
    }

    pub fn size(&self) -> f32 {
        10. + self.w * 4.
    }

    pub fn shift(&mut self, dx: f32, dy: f32) {
        for q in &mut self.p {
            *q = (q.0 + dx, q.1 + dy);
        }
    }

    /// Whether a point within `near` of it touches it. An empty box is only its edge.
    pub fn touched(&self, at: Pt, near: f32) -> bool {
        let (l, t, r, b) = self.bounds();
        let near = near + if self.k == Kind::Text { 0. } else { self.w / 2. };
        if at.0 < l - near || at.0 > r + near || at.1 < t - near || at.1 > b + near {
            return false;
        }
        match self.k {
            Kind::Text => true,
            Kind::Box => self.f || at.0 < l + near || at.0 > r - near || at.1 < t + near || at.1 > b - near,
            Kind::Oval => {
                let (rx, ry) = (((r - l) / 2.).max(1.), ((b - t) / 2.).max(1.));
                let d = ((at.0 - (l + r) / 2.) / rx).hypot((at.1 - (t + b) / 2.) / ry);
                d <= 1. + near / rx.min(ry) && (self.f || d >= 1. - near / rx.min(ry))
            }
            _ if self.p.len() == 1 => true,
            _ => self.p.windows(2).any(|s| off(at, s[0], s[1]) <= near),
        }
    }

    fn sane(&self) -> bool {
        !self.p.is_empty() && self.p.iter().all(|q| q.0.is_finite() && q.1.is_finite()) && (self.k == Kind::Pen || self.k == Kind::Text || self.p.len() == 2)
    }
}

/// About how much room words take.
pub fn words(t: &str, size: f32) -> Pt {
    let n = t.lines().map(|l| l.chars().count()).max().unwrap_or(0).max(1);
    (n as f32 * size * 0.58 + 4., t.lines().count().max(1) as f32 * size * 1.3)
}

/// How far a point is from a stretch of line.
fn off(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let n = dx * dx + dy * dy;
    let t = if n > 0. { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / n).clamp(0., 1.) } else { 0. };
    (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dy * t)
}

/// A hand-drawn line with the points that say nothing left out. A long stroke goes from
/// hundreds of points to a few dozen.
pub fn thin(p: &[Pt], slack: f32) -> Vec<Pt> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let mut keep = vec![false; p.len()];
    (keep[0], keep[p.len() - 1]) = (true, true);
    let mut todo = vec![(0, p.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let far = (a + 1..b).map(|i| (off(p[i], p[a], p[b]), i)).max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((d, i)) = far && d > slack {
            keep[i] = true;
            todo.extend([(a, i), (i, b)]);
        }
    }
    let round = |v: f32| (v * 10.).round() / 10.;
    p.iter().zip(keep).filter(|k| k.1).map(|(q, _)| (round(q.0), round(q.1))).collect()
}

/// Where a line from the middle of a box towards `to` leaves the box, with a little air.
pub fn leave(b: Box4, to: Pt, air: f32) -> Pt {
    let (x, y) = ((b.0 + b.2) / 2., (b.1 + b.3) / 2.);
    let (dx, dy) = (to.0 - x, to.1 - y);
    let (hw, hh) = ((b.2 - b.0) / 2. + air, (b.3 - b.1) / 2. + air);
    let f = (hw / dx.abs().max(0.001)).min(hh / dy.abs().max(0.001)).min(1.);
    (x + dx * f, y + dy * f)
}

const KEY: &str = "draw:";

impl Store {
    /// Bottom one first.
    pub fn drawings(&self) -> Result<Vec<Shape>> {
        let mut q = self.conn.prepare_cached("SELECT id, value FROM pref WHERE id >= 'draw:' AND id < 'draw;' AND deleted_at IS NULL AND value IS NOT NULL")?;
        let mut v: Vec<Shape> = q
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .filter_map(|r| r.ok())
            .filter_map(|(id, t)| Some(Shape { id: id[KEY.len()..].into(), ..serde_json::from_str(&t).ok()? }))
            .filter(Shape::sane)
            .collect();
        v.sort_by(|a, b| (a.n, &a.id).cmp(&(b.n, &b.id)));
        Ok(v)
    }

    pub fn draw(&mut self, s: &Shape) -> Result<()> {
        let mut s = s.clone();
        if s.n == 0 {
            s.n = now_ms();
        }
        let id = format!("{KEY}{}", s.id);
        self.batch("draw", |st| st.write("pref", &id, &[("value", json!(serde_json::to_string(&s)?)), ("deleted_at", Value::Null)]))
    }

    pub fn rub_out(&mut self, id: &str) -> Result<()> {
        let id = format!("{KEY}{id}");
        self.batch("rub out", |s| s.write("pref", &id, &[("deleted_at", json!(now_ms()))]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(k: Kind, p: &[Pt]) -> Shape {
        Shape { id: format!("{k:?}"), k, p: p.to_vec(), c: "red".into(), w: 4., ..Default::default() }
    }

    #[test]
    fn a_drawing_is_kept_undone_and_rubbed_out() {
        let mut st = Store::memory().unwrap();
        let mut a = s(Kind::Box, &[(0., 0.), (100., 50.)]);
        st.draw(&a).unwrap();
        st.draw(&s(Kind::Pen, &[(1., 2.), (3., 4.)])).unwrap();
        assert_eq!(st.drawings().unwrap().len(), 2);
        a.c = "blue".into();
        a.n = 1;
        st.draw(&a).unwrap();
        assert_eq!(st.drawings().unwrap()[0].c, "blue");
        st.undo().unwrap();
        assert!(st.drawings().unwrap().iter().all(|d| d.c == "red"));
        st.rub_out("Pen").unwrap();
        assert_eq!(st.drawings().unwrap().len(), 1);
        st.undo().unwrap();
        st.undo().unwrap();
        assert_eq!(st.drawings().unwrap().len(), 1, "undoing a new one takes it away");
        // Rubbish from elsewhere is skipped, not fatal.
        st.write("pref", "draw:bad", &[("value", json!("{\"k\":\"box\",\"p\":[]}"))]).unwrap();
        st.write("pref", "draw:worse", &[("value", json!("nope"))]).unwrap();
        assert_eq!(st.drawings().unwrap().len(), 1);
    }

    #[test]
    fn touching() {
        let b = s(Kind::Box, &[(0., 0.), (100., 50.)]);
        assert!(b.touched((1., 25.), 4.) && !b.touched((50., 25.), 4.) && !b.touched((120., 25.), 4.));
        assert!(Shape { f: true, ..b }.touched((50., 25.), 4.));
        let o = s(Kind::Oval, &[(0., 0.), (100., 100.)]);
        assert!(o.touched((0., 50.), 4.) && !o.touched((50., 50.), 4.) && !o.touched((3., 3.), 4.));
        let l = s(Kind::Line, &[(0., 0.), (100., 100.)]);
        assert!(l.touched((50., 52.), 4.) && !l.touched((20., 80.), 4.));
    }

    #[test]
    fn long_strokes_get_short_and_keep_their_shape() {
        let p: Vec<Pt> = (0..500).map(|i| (i as f32, (i as f32 / 40.).sin() * 60.)).collect();
        let t = thin(&p, 0.6);
        assert!(t.len() < 90, "{}", t.len());
        assert!(p.iter().all(|q| t.windows(2).any(|s| off(*q, s[0], s[1]) < 0.9)));
    }

    #[test]
    fn a_line_stops_at_the_edge_of_what_it_holds() {
        assert_eq!(leave((0., 0., 100., 50.), (500., 25.), 4.), (104., 25.));
        assert_eq!(leave((0., 0., 100., 50.), (50., -300.), 4.).1, -4.);
    }
}
