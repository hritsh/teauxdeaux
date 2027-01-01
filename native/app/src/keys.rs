//! One table drives the key bindings, the menus, the command palette and the shortcut
//! editor, so they cannot disagree. Single letters only fire when no text field has focus.

use gpui_kit::*;
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = tdx, no_json)]
pub struct Run(pub SharedString);

pub fn run(cmd: impl Into<SharedString>) -> Box<dyn Action> {
    Box::new(Run(cmd.into()))
}

/// (command, keys, what the palette calls it, group). An empty name keeps it out of the palette.
pub const KEYS: &[(&str, &str, &str, &str)] = &[
    ("palette", "cmd-k", "Search (notes in Notes, everything elsewhere)", "Go"),
    ("palette-keys", "/", "", ""),
    ("commands", ":", "Commands, tasks and everything else", "Go"),
    ("files", "cmd-o", "Go to a note", "Go"),
    ("side-notes", "cmd-shift-e", "Into the list of notes, and back", "Go"),
    ("folder", "-", "Look around in this folder", "Go"),
    ("today", "t", "Go to today", "Go"),
    ("view-0", "cmd-1", "Space (cards anywhere)", "Go"),
    ("view-1", "cmd-2", "Board", "Go"),
    ("view-2", "cmd-3", "Kanban", "Go"),
    ("view-3", "cmd-4", "Month", "Go"),
    ("view-4", "cmd-5", "Notes", "Go"),
    ("view-5", "cmd-6", "Matrix (urgent × important)", "Go"),
    ("view-6", "cmd-7", "Shelf (reading, saved answers)", "Go"),
    ("view-7", "cmd-8", "Vault", "Go"),
    ("vault", "cmd-shift-v", "The Vault, in or out", "Go"),
    ("tabs", "", "Tabs: hide, show and reorder", "App"),
    ("recent", "ctrl-tab", "Switch to a recent view or note (hold ⌃)", "Go"),
    ("recent-back", "ctrl-shift-tab", "Recent views and notes, backwards", "Go"),
    ("view-next", "cmd-}", "Next view, or next tab in Notes", "Go"),
    ("view-prev", "cmd-{", "Previous view, or previous tab in Notes", "Go"),
    ("resume", "R", "Resume what I was doing", "Go"),
    ("week-back", "[", "Back a week or month", "Go"),
    ("week-on", "]", "On a week or month", "Go"),
    ("region", "tab", "Next area", "Go"),
    ("pad", "cmd-j p", "Write in the scratchpad", "Panels"),
    ("sidebar", "cmd-s", "Sidebar: categories, tags, files", "Panels"),
    ("agent", "cmd-b", "Agent", "Panels"),
    ("ask", "cmd-l", "Ask the agent about this", "Panels"),
    ("agent-model", "", "Agent: which model", "Panels"),
    ("agent-effort", "", "Agent: how hard it thinks", "Panels"),
    ("toggle-pad", "", "Show / hide the scratchpad", "Panels"),
    ("toggle-inbox", "", "Show / hide the inbox", "Panels"),
    ("toggle-lists", "b", "Show / hide the lists", "Panels"),
    ("toggle-parts", "", "Show / hide afternoon, evening and night on the board", "Panels"),
    ("toggle-done", "", "Show / hide finished tasks", "Panels"),
    ("reset-layout", "", "Put the panels back", "Panels"),
    ("settings", "cmd-,", "Settings", "Panels"),
    ("help", "cmd-? ?", "Shortcuts", "Panels"),
    ("sweep", "S", "Sweep old tasks", "Panels"),
    ("new-inbox", "cmd-n", "New (task, or note in Notes)", "Make"),
    ("new", "n o", "New task here", "Make"),
    ("sub", "a", "Add subtask", "Make"),
    ("new-note", "cmd-shift-n", "New note", "Make"),
    ("new-canvas", "", "New canvas", "Make"),
    ("list-new", "", "New list", "Make"),
    ("list-rename", "", "Rename this list", "Make"),
    ("list-colour", "", "Next colour for this list", "Make"),
    ("list-delete", "", "Delete this list (its tasks stay)", "Make"),
    ("research", "", "New research", "Make"),
    ("paste", "cmd-v", "Paste (picture, answer to read, or tasks)", "Make"),
    ("import", "cmd-shift-o", "Open a Markdown file to read later", "Make"),
    ("open", "enter", "Open", "Task"),
    ("rename", "r i", "Rename", "Task"),
    ("done", "x d", "Done / not done", "Task"),
    ("wont", "w", "Won't do", "Task"),
    ("delete", "cmd-backspace D", "Delete", "Task"),
    ("timer", "s space", "Start / stop focus timer", "Task"),
    ("when", "e", "Schedule…", "Task"),
    ("unschedule", "u", "Take off the calendar", "Task"),
    ("deadline", "", "Set deadline…", "Task"),
    ("estimate", "", "Set estimate…", "Task"),
    ("category", "c", "Category…", "Task"),
    ("icon", "", "Icon…", "Task"),
    ("tag", "# +", "List…", "Task"),
    ("urgent", "!", "Toggle urgent", "Task"),
    ("important", "*", "Toggle important", "Task"),
    ("color", "", "Cycle card colour", "Task"),
    ("private", "", "Toggle private (hidden from agents and TickTick)", "Task"),
    ("make-note", "", "Turn into a note", "Task"),
    ("copy", "y", "Copy as text", "Task"),
    ("export", "", "Copy as Markdown", "Task"),
    ("float", "f", "Float freely / back into the day", "Move"),
    ("bigger", "z", "Bigger card", "Move"),
    ("smaller", "Z", "Smaller card", "Move"),
    ("stretch", ">", "One day longer", "Move"),
    ("shrink", "<", "One day shorter", "Move"),
    ("move-left", "H shift-left", "Move left (day, column)", "Move"),
    ("move-right", "L shift-right", "Move right (day, column)", "Move"),
    ("move-down", "J shift-down", "Move down", "Move"),
    ("move-up", "K shift-up", "Move up", "Move"),
    ("space-in", "v", "Onto the Space / off it", "Move"),
    ("space-out", "backspace", "Take off the Space", "Move"),
    ("space-split", "V", "Space: split in To do, Doing, Done", "Move"),
    ("space-peek", "", "Space: let what is due peek in", "Move"),
    ("space-clear", "", "Space: clear finished cards", "Move"),
    ("space-map", "M", "Space: show or hide the map", "Move"),
    ("space-home", ".", "Space: to the middle of everything", "Move"),
    ("space-all", "cmd-9", "Space: see everything", "Move"),
    ("draw-pen", "P", "Draw: pen", "Draw"),
    ("draw-line", "", "Draw: line", "Draw"),
    ("draw-arrow", "A", "Draw: arrow (holds on to cards)", "Draw"),
    ("draw-box", "B", "Draw: box (takes what is inside along)", "Draw"),
    ("draw-oval", "", "Draw: oval", "Draw"),
    ("draw-text", "T", "Draw: words", "Draw"),
    ("draw-rub", "E", "Draw: eraser", "Draw"),
    ("zoom-in", "cmd-=", "Zoom in: days, the Space, or the panel under the pointer", "Move"),
    ("zoom-out", "cmd--", "Zoom out, the same", "Move"),
    ("zoom-fit", "cmd-0", "Back to the normal size", "Move"),
    ("down", "j down", "", ""),
    ("up", "k up", "", ""),
    ("left", "h left", "", ""),
    ("right", "l right", "", ""),
    ("first", "g", "", ""),
    ("last", "G", "", ""),
    ("read", "cmd-e", "Read / edit a note", "Notes"),
    ("tab-new", "cmd-t", "New tab", "Notes"),
    ("tab-close", "", "Close tab (⌘W)", "Notes"),
    ("tab-reopen", "cmd-shift-t", "Bring back the closed tab", "Notes"),
    ("split-right", "cmd-\\", "Split: same file to the right", "Notes"),
    ("split-down", "cmd-|", "Split: same file below", "Notes"),
    ("pane-next", "ctrl-w", "Next pane", "Notes"),
    ("outline", "cmd-shift-l", "Outline of the note", "Notes"),
    ("daily", "cmd-shift-d", "Today's note", "Notes"),
    ("follow", "", "Open the link or tick the box under the cursor (⌘↵)", "Notes"),
    ("note-back", "cmd-[", "Back a note", "Notes"),
    ("note-on", "cmd-]", "On a note", "Notes"),
    ("view-leetcode", "", "LeetCode tracker", "Notes"),
    ("view-jobs", "", "Job tracker", "Notes"),
    ("note-tasks", "", "Send a note's open checkboxes to the inbox", "Notes"),
    ("note-reveal", "", "Show in Finder", "Notes"),
    ("note-obsidian", "", "Open in Obsidian", "Notes"),
    ("note-vault", "", "Move this note into the Vault (encrypts it)", "Notes"),
    ("note-delete", "", "Move note to trash", "Notes"),
    ("undo", "cmd-z", "Undo", "App"),
    ("redo", "cmd-shift-z ctrl-r", "Redo", "App"),
    ("sync", "", "Sync now", "App"),
];

/// What the person changed: command to keys, empty for none.
pub type Own = BTreeMap<String, String>;

pub fn of(cmd: &str, own: &Own) -> String {
    own.get(cmd).cloned().unwrap_or_else(|| KEYS.iter().find(|k| k.0 == cmd).map_or(String::new(), |k| k.1.into()))
}

/// Works while typing too: anything with ⌘ or ⌃, except what text fields use themselves.
fn global(k: &str) -> bool {
    (k.starts_with("cmd-") || k.starts_with("ctrl-")) && !["cmd-v", "cmd-z", "cmd-shift-z", "cmd-backspace", "ctrl-r"].contains(&k)
}

/// The spelling GPUI matches (it wants a static string; this runs at launch and when a
/// shortcut is edited, so leaking is bounded): a capital is shift and the letter.
fn spelled(k: &str) -> String {
    match k.chars().next() {
        Some(c) if k.len() == 1 && c.is_ascii_uppercase() => format!("shift-{}", c.to_ascii_lowercase()),
        _ => k.to_string(),
    }
}

/// Every binding, given what was bound before (so a changed key stops working at once).
pub fn bindings(own: &Own, before: &Own) -> Vec<KeyBinding> {
    let ctx = |k: &str| Some(if global(k) { "Tdx" } else { "Normal" });
    let mut v = vec![];
    for (cmd, ..) in KEYS {
        let (was, now) = (of(cmd, before), of(cmd, own));
        for k in was.split_whitespace().filter(|k| !now.split_whitespace().any(|n| n == *k)) {
            v.push(KeyBinding::new(String::leak(spelled(k)), NoAction {}, ctx(k)));
        }
    }
    for (cmd, ..) in KEYS {
        for k in of(cmd, own).split_whitespace() {
            v.push(KeyBinding::new(String::leak(spelled(k)), Run(if *cmd == "palette-keys" { "palette" } else { cmd }.into()), ctx(k)));
        }
    }
    v
}

pub fn pretty(k: &str) -> String {
    let (mut out, mut rest) = (String::new(), k.to_string());
    for (m, s) in [("ctrl-", "⌃"), ("alt-", "⌥"), ("shift-", "⇧"), ("cmd-", "⌘")] {
        if let Some(i) = rest.find(m) {
            out += s;
            rest.replace_range(i..i + m.len(), "");
        }
    }
    let name = match rest.as_str() {
        "backspace" => "⌫",
        "enter" => "↵",
        "tab" => "⇥",
        "escape" => "esc",
        "left" => "←",
        "right" => "→",
        "up" => "↑",
        "down" => "↓",
        // A bare letter stays as typed; with a modifier it is shown the way menus do.
        r if r.len() == 1 && !out.is_empty() => return out + &r.to_uppercase(),
        r => r,
    };
    out + name
}

pub fn shown(cmd: &str, own: &Own) -> String {
    of(cmd, own).split_whitespace().next().map(pretty).unwrap_or_default()
}

/// Keys as this app writes them, from a real press.
pub fn from_press(k: &Keystroke) -> Option<String> {
    let m = &k.modifiers;
    if ["shift", "control", "alt", "platform", "cmd", "ctrl", "function", "fn", ""].contains(&k.key.as_str()) {
        return None;
    }
    let mut s = String::new();
    for (on, n) in [(m.control, "ctrl-"), (m.alt, "alt-"), (m.shift, "shift-"), (m.platform, "cmd-")] {
        if on {
            s += n;
        }
    }
    let s = s.replace("shift-cmd-", "cmd-shift-") + &k.key;
    Some(match s.strip_prefix("shift-") {
        Some(l) if l.len() == 1 && l.as_bytes()[0].is_ascii_lowercase() => l.to_uppercase(),
        _ => s,
    })
}

/// Who already has this key: another command here, macOS, or a Raymarch hotkey.
pub fn clash(cmd: &str, key: &str, own: &Own) -> Option<String> {
    const MAC: &[(&str, &str)] = &[
        ("cmd-q", "Quit"), ("cmd-w", "Close window"), ("cmd-h", "Hide"), ("cmd-m", "Minimise"), ("cmd-c", "Copy"), ("cmd-x", "Cut"), ("cmd-a", "Select all"),
        ("cmd-tab", "the app switcher"), ("cmd-space", "Spotlight"), ("cmd-`", "window switching"), ("cmd-shift-3", "screenshots"), ("cmd-shift-4", "screenshots"),
        ("cmd-shift-5", "screenshots"), ("ctrl-left", "Spaces"), ("ctrl-right", "Spaces"), ("ctrl-up", "Mission Control"), ("ctrl-down", "Mission Control"), ("escape", "closing things"),
    ];
    if let Some(m) = MAC.iter().find(|m| m.0 == key) {
        return Some(format!("macOS uses it for {}", m.1));
    }
    if let Some(k) = KEYS.iter().find(|k| k.0 != cmd && of(k.0, own).split_whitespace().any(|x| x == key)) {
        return Some(format!("“{}” has it", if k.2.is_empty() { k.0 } else { k.2 }));
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let ray = std::fs::read_to_string(format!("{home}/.config/raymarch/config.toml")).unwrap_or_default();
    let want: std::collections::BTreeSet<&str> = key.split('-').collect();
    ray.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .flat_map(|l| l.split('"').skip(1).step_by(2).map(move |q| (l, q)))
        .find(|(_, q)| q.contains('+') && q.replace("super", "cmd").replace("opt+", "alt+").split('+').collect::<std::collections::BTreeSet<_>>() == want)
        .map(|(l, _)| format!("Raymarch has it ({})", l.split('=').next().unwrap_or("").trim().trim_matches('"')))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn no_two_commands_share_a_key() {
        let own = Own::new();
        for (c, keys, ..) in KEYS {
            for k in keys.split_whitespace() {
                let who = clash(c, k, &own);
                assert!(who.as_ref().is_none_or(|w| w.starts_with("Raymarch")), "{c} {k}: {who:?}");
            }
        }
    }

    #[test]
    fn changed_keys_are_caught_and_shown() {
        let mut own = Own::new();
        own.insert("agent".into(), "cmd-u".into());
        assert!(clash("sidebar", "cmd-u", &own).unwrap().contains("Agent"));
        assert_eq!(clash("sidebar", "cmd-b", &own), None);
        assert!(clash("sidebar", "cmd-q", &own).unwrap().contains("macOS"));
        assert_eq!((shown("agent", &own), pretty("cmd-shift-n"), pretty("G"), pretty("t")), ("⌘U".into(), "⇧⌘N".into(), "G".into(), "t".into()));
    }
}
