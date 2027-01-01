//! Where the panels are on this Mac. Saved beside the database, never synced: another
//! screen wants another arrangement.

use serde::{Deserialize, Serialize};
use tdx_core::{models::Choice, store::data_dir};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Panel {
    Inbox,
    Pad,
    Lists,
}

impl Panel {
    pub const ALL: [Panel; 3] = [Panel::Inbox, Panel::Pad, Panel::Lists];
    pub fn name(self) -> &'static str {
        match self {
            Panel::Inbox => "Inbox",
            Panel::Pad => "Scratchpad",
            Panel::Lists => "Lists",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Panel::Inbox => "inbox",
            Panel::Pad => "pencil",
            Panel::Lists => "tag",
        }
    }
    /// The block of colour its title starts with.
    pub fn colour(self) -> &'static str {
        match self {
            Panel::Inbox => "blue",
            Panel::Pad => "yellow",
            Panel::Lists => "purple",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
    Bottom,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Layout {
    pub left: Vec<Panel>,
    pub right: Vec<Panel>,
    pub bottom: Vec<Panel>,
    pub left_w: f32,
    pub right_w: f32,
    pub bottom_h: f32,
    /// How a side's height is shared by its first two panels.
    pub split: f32,
    pub side_w: f32,
    pub agent_w: f32,
    pub sidebar: bool,
    /// Notes has its own: there the sidebar is how you get around.
    pub side_notes: bool,
    pub agent: bool,
    pub day_w: f32,
    /// Categories not shown.
    pub hidden: Vec<String>,
    /// Categories picked to look at. None picked is all of them.
    pub picked: Vec<String>,
    pub hide_events: bool,
    /// Calendars not shown, as account/name.
    pub cals_off: Vec<String>,
    pub haptics: bool,
    /// Notes open for reading instead of editing.
    pub reading: bool,
    pub vim: bool,
    /// Where the window was: x, y, width, height.
    pub window: Option<[f32; 4]>,
    /// The agent panel is on Hermes, not Pi.
    pub hermes: bool,
    /// The models chosen here for Pi and for Hermes. Empty leaves it to them.
    pub minds: [Choice; 2],
    /// Models chosen lately, newest first.
    pub lately: Vec<String>,
    /// Finished tasks have a place at the bottom of their list, and where it is open.
    pub done: bool,
    pub done_open: Vec<String>,
    /// Notes: columns of panes, each with its share, its tab in front and its files.
    pub tabs: Vec<TabCol>,
    /// The pane in use, counted across the columns.
    pub tab_at: usize,
    pub outline: bool,
    /// Notes whose text is centred (1) or on the right (2).
    pub aligned: std::collections::BTreeMap<String, u8>,
    /// The tabs at the top, in order, by name.
    pub bar: Vec<String>,
    /// The ones without a tab. The Vault has none until asked for.
    pub bar_off: Vec<String>,
    /// How the inbox is ordered (`order::SORTS`) and what it is grouped by (`order::GROUPS`).
    pub inbox_sort: String,
    pub inbox_group: String,
    /// The Space: the page point in its corner and the zoom, whether it is split in three,
    /// what the list at its side shows (nothing is shut), and whether what is due peeks in.
    pub space: [f32; 3],
    pub space_split: bool,
    pub space_side: String,
    pub space_peek: bool,
    /// What one writes there is a note, not a task.
    pub space_note: bool,
    pub space_map: bool,
    /// What one draws with there: colour, thickness, and whether boxes are filled in.
    pub pen: (String, f32, bool),
    /// Days on the board have an afternoon, an evening and a night, and where each begins.
    pub parts: bool,
    pub parts_at: [f32; 3],
    /// How big each panel is drawn, by name; what is not here is at 1.
    pub zooms: std::collections::BTreeMap<String, f32>,
}

pub type TabCol = (f32, Vec<(f32, usize, Vec<String>)>);

impl Default for Layout {
    fn default() -> Self {
        Self {
            left: vec![],
            right: vec![Panel::Inbox, Panel::Pad],
            bottom: vec![Panel::Lists],
            left_w: 280.,
            right_w: 290.,
            bottom_h: 220.,
            split: 0.6,
            side_w: 240.,
            agent_w: 360.,
            sidebar: false,
            side_notes: true,
            agent: false,
            day_w: 230.,
            hidden: vec![],
            picked: vec![],
            hide_events: false,
            cals_off: vec![],
            haptics: true,
            reading: false,
            vim: obsidian_vim(),
            window: None,
            hermes: false,
            minds: Default::default(),
            lately: vec![],
            done: true,
            done_open: vec![],
            tabs: vec![],
            tab_at: 0,
            outline: false,
            aligned: Default::default(),
            bar: vec![],
            bar_off: vec!["Vault".into()],
            inbox_sort: "new".into(),
            inbox_group: String::new(),
            space: [-40., -40., 1.],
            space_split: false,
            space_side: String::new(),
            space_peek: true,
            space_note: false,
            space_map: true,
            pen: ("red".into(), 4., false),
            parts: true,
            parts_at: [0.46, 0.64, 0.82],
            zooms: Default::default(),
        }
    }
}

/// Start the way Obsidian is set up.
fn obsidian_vim() -> bool {
    tdx_core::vault::Vault::open().and_then(|v| std::fs::read_to_string(v.root.join(".obsidian/app.json")).ok()).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).is_some_and(|v| v["vimMode"] == true)
}

impl Layout {
    fn path() -> std::path::PathBuf {
        data_dir().join("layout.json")
    }

    pub fn load() -> Self {
        let mut l: Self = std::fs::read(Self::path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        l.tidy();
        l
    }

    pub fn save(&self) {
        let p = Self::path();
        let t = p.with_extension("tmp");
        if serde_json::to_vec_pretty(self).is_ok_and(|b| std::fs::write(&t, b).is_ok()) {
            std::fs::rename(t, p).ok();
        }
    }

    /// Sane whatever the file says: each panel once, sizes usable.
    fn tidy(&mut self) {
        let mut seen = vec![];
        for v in [&mut self.left, &mut self.right, &mut self.bottom] {
            v.retain(|p| !seen.contains(p) && { seen.push(*p); true });
        }
        let fix = |v: &mut f32, lo: f32, hi: f32| *v = if v.is_finite() { v.clamp(lo, hi) } else { lo };
        fix(&mut self.left_w, 200., 560.);
        fix(&mut self.right_w, 200., 560.);
        fix(&mut self.side_w, 180., 420.);
        fix(&mut self.agent_w, 280., 720.);
        fix(&mut self.bottom_h, 90., 700.);
        fix(&mut self.split, 0.15, 0.85);
        fix(&mut self.day_w, 130., 560.);
        // 3.7 kept the inbox there; it is a panel again.
        if self.space_side == "inbox" {
            self.space_side.clear();
        }
        self.zooms.retain(|_, z| z.is_finite());
        self.zooms.values_mut().for_each(|z| *z = z.clamp(0.7, 2.));
        fix(&mut self.space[0], -1e6, 1e6);
        fix(&mut self.space[1], -1e6, 1e6);
        fix(&mut self.space[2], 0.15, 3.);
        for n in 0..3 {
            let low = if n == 0 { 0.15 } else { self.parts_at[n - 1] + 0.08 };
            fix(&mut self.parts_at[n], low, 0.76 + n as f32 * 0.08);
        }
    }

    pub fn dock(&mut self, s: Side) -> &mut Vec<Panel> {
        match s {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
            Side::Bottom => &mut self.bottom,
        }
    }

    pub fn sifted(&self) -> bool {
        !self.hidden.is_empty() || !self.picked.is_empty()
    }

    pub fn shows(&self, cat: &str) -> bool {
        !self.hidden.iter().any(|h| h == cat) && (self.picked.is_empty() || self.picked.iter().any(|p| p == cat))
    }

    pub fn shown(&self, p: Panel) -> bool {
        self.left.contains(&p) || self.right.contains(&p) || self.bottom.contains(&p)
    }

    /// Fold or unfold the finished tasks of one list. Days pile up, so only the latest are kept.
    pub fn flip_done(&mut self, at: &str) {
        let n = self.done_open.len();
        self.done_open.retain(|d| d != at);
        if self.done_open.len() == n {
            self.done_open.push(at.into());
            if self.done_open.len() > 60 {
                self.done_open.remove(0);
            }
        }
        self.save();
    }

    pub fn hide(&mut self, p: Panel) {
        for v in [&mut self.left, &mut self.right, &mut self.bottom] {
            v.retain(|x| *x != p);
        }
    }

    pub fn put(&mut self, p: Panel, s: Side, before: Option<Panel>) {
        if before == Some(p) {
            return;
        }
        self.hide(p);
        let d = self.dock(s);
        let i = before.and_then(|b| d.iter().position(|x| *x == b)).unwrap_or(d.len());
        d.insert(i, p);
    }

    /// Back where it normally lives.
    pub fn show(&mut self, p: Panel) {
        if !self.shown(p) {
            let d = Layout::default();
            self.put(p, if d.bottom.contains(&p) { Side::Bottom } else { Side::Right }, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_panel_is_only_ever_in_one_place() {
        let mut l = Layout::default();
        l.put(Panel::Pad, Side::Left, None);
        l.put(Panel::Lists, Side::Left, Some(Panel::Pad));
        assert_eq!((l.left.clone(), l.right.clone(), l.bottom.clone()), (vec![Panel::Lists, Panel::Pad], vec![Panel::Inbox], vec![]));
        l.put(Panel::Pad, Side::Left, Some(Panel::Pad));
        assert_eq!(l.left.len(), 2);
        l.hide(Panel::Pad);
        assert!(!l.shown(Panel::Pad));
        l.show(Panel::Pad);
        assert_eq!(l.right, [Panel::Inbox, Panel::Pad]);
        let mut bad: Layout = serde_json::from_str(r#"{"left":["Pad","Pad"],"right":["Pad","Inbox"],"day_w":-4}"#).unwrap();
        bad.tidy();
        assert_eq!((bad.left.len(), bad.right.len(), bad.day_w), (1, 1, 130.));
    }
}
