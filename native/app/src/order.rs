//! How the inbox is ordered and grouped.

use crate::{app::*, keys::run};
use chrono::{DateTime, Local, NaiveDateTime};
use gpui_kit::{component::native_menu::NativeMenu, *};
use tdx_core::model::*;

/// (name in the settings, on the button, in the menu)
pub const SORTS: [(&str, &str, &str); 6] = [
    ("new", "Newest", "Newest first"),
    ("old", "Oldest", "Oldest first"),
    ("due", "Due", "Due soonest"),
    ("weight", "Priority", "Urgent and important first"),
    ("name", "A to Z", "A to Z"),
    ("hand", "My order", "My order (drag them)"),
];
pub const GROUPS: [(&str, &str); 5] = [("", "No groups"), ("cat", "Group by category"), ("due", "Group by due date"), ("added", "Group by when added"), ("kind", "Group by kind")];

/// Where an item goes in a grouping: the group's place, and its name.
fn group_of(i: &Item, by: &str, cat: Option<usize>, now: NaiveDateTime) -> (usize, &'static str) {
    let pick = |n: usize, names: &[&'static str]| (n, names[n]);
    match by {
        "cat" => cat.map_or((CATS.len(), "Unsorted"), |n| (n, CATS[n].1)),
        "due" => pick(match heat(i, now).0 { Heat::Late => 0, Heat::Soon | Heat::Today => 1, Heat::Tomorrow => 2, Heat::Week => 3, Heat::Far => 4, Heat::None => 5 }, &["Late", "Today", "Tomorrow", "This week", "Later", "No date"]),
        "added" => {
            let d = DateTime::from_timestamp_millis(i.created_at).map_or(0, |t| (now.date() - t.with_timezone(&Local).date_naive()).num_days());
            pick(match d { ..1 => 0, 1 => 1, 2..7 => 2, 7..31 => 3, _ => 4 }, &["Added today", "Added yesterday", "In the last week", "In the last month", "Older"])
        }
        "kind" => pick(["task", "idea", "note", "research", "doc", "link", "image"].iter().position(|k| *k == i.kind).unwrap_or(7), &["Tasks", "Ideas", "Notes", "Research", "Reading", "Links", "Pictures", "Other"]),
        _ => (0, ""),
    }
}

/// What is compared within a group. Equal ones keep the order they were put in by hand.
fn rank(i: &Item, by: &str) -> (String, i64) {
    let day = |d: &Option<String>| d.clone().unwrap_or("9999".into());
    match by {
        "old" => (String::new(), i.created_at),
        "due" => (day(&i.due_date).min(day(&i.deadline)), i.minute() as i64),
        "weight" => (String::new(), -(i.urgent as i64 * 2 + i.important as i64)),
        "name" => (i.title.to_lowercase(), 0),
        "hand" => (String::new(), 0),
        _ => (String::new(), -i.created_at),
    }
}

impl Tdx {
    pub fn inbox_group(&self, i: &Item) -> (usize, &'static str) {
        let cat = self.b.cat(i).and_then(|c| CATS.iter().position(|x| x.0 == c.0));
        group_of(i, &self.lay.inbox_group, cat, now_local())
    }

    pub fn order_inbox(&self, v: &mut [String]) {
        v.sort_by_cached_key(|id| self.b.item(id).map(|i| (self.inbox_group(i).0, rank(i, &self.lay.inbox_sort))));
    }

    /// True, and says why, if the inbox orders itself and so nothing in it can be moved by hand.
    pub fn sorted_inbox(&mut self, cx: &mut Context<Self>) -> bool {
        let yes = self.lay.inbox_sort != "hand";
        if yes {
            self.say("The inbox sorts itself. Pick “My order” at its top to arrange it", cx);
        }
        yes
    }

    pub fn order_menu(&self) -> NativeMenu {
        let m = SORTS.iter().fold(NativeMenu::new(), |m, s| m.menu_with_check(s.2, self.lay.inbox_sort == s.0, run(format!("insort:{}", s.0))));
        GROUPS.iter().fold(m.separator(), |m, g| m.menu_with_check(g.1, self.lay.inbox_group == g.0, run(format!("ingroup:{}", g.0))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn item(title: &str, at: i64, due: Option<&str>) -> Item {
        Item { title: title.into(), kind: "task".into(), status: "open".into(), created_at: at, due_date: due.map(String::from), ..Default::default() }
    }

    #[test]
    fn the_inbox_sorts_each_way() {
        let mut v = [item("b", 1, Some("2030-01-02")), item("C", 3, None), item("a", 2, Some("2030-01-01"))];
        let mut by = |s: &str| {
            v.sort_by_cached_key(|i| rank(i, s));
            v.iter().map(|i| i.title.as_str()).collect::<String>()
        };
        assert_eq!((by("new"), by("old")), ("Cab".into(), "baC".into()));
        assert_eq!((by("due"), by("name")), ("abC".into(), "abC".into()));
    }

    #[test]
    fn groups_are_in_an_order_that_makes_sense() {
        let now = "2030-01-01T09:00:00".parse().unwrap();
        let g = |d| group_of(&item("x", 0, d), "due", None, now);
        assert_eq!(g(Some("2029-12-30")), (0, "Late"));
        assert_eq!(g(Some("2030-01-01")).1, "Today");
        assert_eq!(g(None), (5, "No date"));
        assert_eq!(group_of(&item("x", 0, None), "", None, now).1, "");
        assert_eq!(group_of(&item("x", 0, None), "added", None, now).1, "Older");
    }
}
