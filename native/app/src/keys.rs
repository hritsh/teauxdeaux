//! One table drives the key bindings, the command palette and the cheat sheet, so they
//! cannot disagree. Single letters only fire when no text field has focus.

use gpui_kit::*;

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = tdx, no_json)]
pub struct Run(pub &'static str);

/// (command, keys, what the palette calls it). An empty name keeps it out of the palette.
pub const KEYS: &[(&str, &str, &str)] = &[
    ("palette", "cmd-k", ""),
    ("palette", "/", ""),
    ("palette", ":", ""),
    ("new", "n o", "New task here"),
    ("new-inbox", "cmd-n", "New task in inbox"),
    ("open", "enter", "Open"),
    ("rename", "r i", "Rename"),
    ("done", "x d", "Done / not done"),
    ("wont", "w", "Won't do"),
    ("delete", "cmd-backspace D", "Delete"),
    ("timer", "s space", "Start / stop focus timer"),
    ("tag", "# +", "Tag…"),
    ("when", "e", "Schedule…"),
    ("deadline", "", "Set deadline…"),
    ("estimate", "", "Set estimate…"),
    ("unschedule", "u", "Take off the calendar"),
    ("urgent", "!", "Toggle urgent"),
    ("important", "*", "Toggle important"),
    ("color", "c", "Cycle colour"),
    ("private", "", "Toggle private (hidden from Pi and TickTick)"),
    ("sub", "a", "Add subtask"),
    ("float", "f", "Float freely / snap back to the day"),
    ("stretch", ">", "Stretch one day longer"),
    ("shrink", "<", "One day shorter"),
    ("move-left", "H shift-left", "Move left (day, column)"),
    ("move-right", "L shift-right", "Move right (day, column)"),
    ("move-down", "J shift-down", "Move down"),
    ("move-up", "K shift-up", "Move up"),
    ("down", "j down", ""),
    ("up", "k up", ""),
    ("left", "h left", ""),
    ("right", "l right", ""),
    ("first", "g", ""),
    ("last", "G", ""),
    ("region", "tab", "Next area"),
    ("today", "t", "Go to today"),
    ("week-back", "[", "A week back"),
    ("week-on", "]", "A week on"),
    ("resume", "R", "Resume what I was doing"),
    ("view-next", "ctrl-tab", "Next view"),
    ("view-prev", "ctrl-shift-tab", "Previous view"),
    ("view-0", "cmd-1", "Board"),
    ("view-1", "cmd-2", "Kanban"),
    ("view-2", "cmd-3", "Matrix (Eisenhower)"),
    ("view-3", "cmd-4", "Shelf"),
    ("pad", "p", "Write in the scratchpad"),
    ("toggle-pad", "cmd-b", "Show / hide the scratchpad"),
    ("toggle-lower", "b", "Show / hide the lists"),
    ("pi", "cmd-/", "Pi"),
    ("paste", "cmd-v", "Paste (image, answer to read, or tasks)"),
    ("import", "cmd-o", "Open a Markdown file to read later"),
    ("research", "", "New research"),
    ("undo", "cmd-z", "Undo"),
    ("redo", "cmd-shift-z ctrl-r", "Redo"),
    ("copy", "y", "Copy as text"),
    ("export", "", "Copy as Markdown"),
    ("sync", "", "Sync now"),
    ("help", "?", "All shortcuts"),
];

pub fn bindings() -> Vec<KeyBinding> {
    let mut v = vec![];
    for (cmd, keys, _) in KEYS {
        for k in keys.split_whitespace() {
            // The binding wants a static string; this table is built once per launch.
            // Chords with ⌘ or ⌃ work while typing too, except the ones text fields own.
            let owned = ["cmd-v", "cmd-z", "cmd-shift-z", "cmd-backspace", "ctrl-r"].contains(&k);
            let global = (k.starts_with("cmd-") || k.starts_with("ctrl-")) && !owned;
            let key = match k.chars().next() {
                Some(c) if k.len() == 1 && c.is_ascii_uppercase() => format!("shift-{}", c.to_ascii_lowercase()),
                _ => k.to_string(),
            };
            v.push(KeyBinding::new(String::leak(key), Run(cmd), Some(if global { "Tdx" } else { "Normal" })));
        }
    }
    v
}

pub fn shown(cmd: &str) -> String {
    let k = KEYS.iter().find(|k| k.0 == cmd).map_or("", |k| k.1).split_whitespace().next().unwrap_or("");
    k.replace("cmd-", "⌘").replace("ctrl-", "⌃").replace("shift-", "⇧").replace("backspace", "⌫").replace("enter", "↵").replace("tab", "⇥")
}
