# teauxdeaux, native

One place for to-dos, ideas, notes and things to read. Rust + GPUI on the Mac, a small Rust hub on the Air. v1 (the web app in the folder above) is separate and untouched.

| Part | What |
|---|---|
| `core/` | storage, rules, date parsing, ramble splitter, sync, TickTick, document import |
| `cli/` | `tdx`: everything from the terminal, and `tdx serve`, the hub |
| `app/` | the window. Every shortcut is in `src/keys.rs`; press `?` in the app |
| `deploy/` | the Air's LaunchAgent, `tdx-capture` (watch to list), the Hermes skill |
| `integrations/` | Raymarch commands and the SketchyBar dot |

```sh
cargo test -p tdx-core
./bundle.sh && ditto teauxdeaux.app /Applications/teauxdeaux.app      # quit the app first
scp teauxdeaux.app/Contents/MacOS/tdx air:.local/bin/tdx.new           # then mv it over tdx and
ssh air 'mv ~/.local/bin/tdx.new ~/.local/bin/tdx; launchctl kickstart -k gui/$(id -u)/com.hritish.teauxdeaux-hub'
GPUI_KIT_DRIVER=stdin TDX_DIR=<copy of data> target/debug/teauxdeaux   # scripted UI, needs --features driver
```

## How it works

- **Data** is in `~/.config/teauxdeaux/native/` (`TDX_DIR` overrides). SQLite, plus images named by their hash. `tdx backup <file>` makes a safe copy; copying a live `tdx.db` does not.
- **An item is not its position.** Where a task sits (day, list, floating spot, span) is a separate row, so TickTick or a tag never moves your layout.
- **Sync** sends changed fields, newest wins per field. A Mac holds one request open and the hub answers when something changes, so there is no polling. Deletes are flags, which is also how undo works.
- **Days are plain dates**, never timestamps, so they do not shift between Dubai and Chicago. The app records the Mac's timezone and the Air uses it for "tomorrow".
- **Captures** keep the exact words and a stable id, so a retry adds nothing. Rules split first. Hermes improves long rambles only if nobody touched the pieces.
- **Pi** can look, and propose changes. Nothing applies until you approve. It never sees private items.
- **Imported documents** are cleaned and shown as text and pictures. Nothing in them runs.

## Decisions

- Notes that should outlive this app stay as Markdown in Obsidian. This syncs its own data because per-field merging beats conflict copies.
- TickTick is a mirror for the phone widget, limited to its own list "teauxdeaux". No webhooks exist, so the hub checks every 3 minutes, and 8 seconds after a change here.
- "Doing" time on the Kanban and focus-timer time are different numbers on purpose.

## Known limits

- The scratchpad syncs as one document: type in it on two Macs at once and the last one wins.
- Subtasks do not go to TickTick. Moving a task to another TickTick list counts as deleting it here (undo brings it back). Reopening a finished task makes a new one there.

## TickTick setup

TickTick web app > Settings > Account > API Token, copy it, then on the Pro:
`pbpaste | ssh air 'umask 077; cat > ~/.config/teauxdeaux/native/ticktick.token'`. To stop, delete that file.

## Going back to v1

v1's code and `~/.config/teauxdeaux/data.db` were never changed; just run it. To remove this one: delete `/Applications/teauxdeaux.app`, `~/.local/bin/tdx`, `~/.config/raymarch/commands/teaux-*.lua`, the two `teauxdeaux` spots in `sketchybarrc`. On the Air: `launchctl bootout gui/$(id -u)/com.hritish.teauxdeaux-hub`, `tailscale serve --https=7879 off`, and restore the two files in `~/.hermes/backups/teauxdeaux-20261228-102847/`.
