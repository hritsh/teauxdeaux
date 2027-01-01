# bedroq

Tasks, notes, canvases, calendar, and two agents, in one Mac window. Rust and GPUI, no web view, nothing running when nothing happens. A small hub on the Air syncs it and connects Hermes, the watch and TickTick.

![The Space: tasks, notes and pictures anywhere, coloured by how close they are](docs/shots/space.webp)

![The board](docs/shots/parts.webp)

(Every picture here is made-up data.)

| Folder | What |
|---|---|
| `core/` | storage, rules, dates, sync, the notes folder, search, canvas files, the Vault's encryption, Tumblr, TickTick |
| `app/` | the window. Every shortcut is in `src/keys.rs` |
| `cli/` | `tdx` (also `bedroq`): everything from the terminal, and `tdx serve`, the hub |
| `helper/` | Swift, for what only Apple offers: on-device labels, meaning search, calendar, Touch ID |
| `deploy/`, `integrations/` | the Air (hub, watch capture, Hermes skill); Raymarch and SketchyBar |
| `docs/views/` | the LeetCode and job trackers, as Markdown you can copy |

`REQUESTS.md` is what was asked for and whether it was seen working. `CHANGELOG.md` is what changed. `PICKUP.md` is where work stopped.

## Build

```sh
cargo test --workspace
sh bundle.sh install          # builds, signs, replaces /Applications/bedroq.app, starts it
sh deploy/air.sh              # then the same tdx and the Hermes skill on the Air
```

To drive the window from a script, with made-up data:
`cargo build -p bedroq --features driver`, then `GPUI_KIT_DRIVER=stdin TDX_DIR=<folder> target/debug/bedroq` and send lines like `key cmd-1`, `click 400 95`, `wait 300`, `screenshot /tmp/a.png`.

`TDX_LIGHT=1` shows light mode in a debug build.

## Where everything lives

| What | Where |
|---|---|
| Tasks, scratchpad, layout | `~/.config/teauxdeaux/native/` (`TDX_DIR` overrides). The folder keeps its old name so nothing had to move |
| Notes and canvases | `~/Documents/Obsidian Vault` itself, as ordinary files. A file called `vault` in the data folder can name another path |
| Pictures | named by their hash, shrunk to WebP, kept on the Air and fetched when needed |
| The Vault | encrypted rows in the same database, so they sync and back up, but the hub, the agents and a stolen disk see only noise |
| Older versions of notes | `versions/` |
| Keys and tokens | the Keychain, or files only you can read. Never in here |

`tdx backup <file>` makes a safe copy of the database; copying a live `tdx.db` does not.

## How it works

- **An item is not its position.** Where a task sits (day, list, free spot, span) is a separate row, so TickTick or a category never moves your layout.
- **Sync** sends changed fields and the newest wins per field. The Mac holds one request open and the hub answers when something changes, so there is no polling. Deletes are flags, which is also how undo works.
- The sidebar's tree of notes and its keys are in `app/src/tree.rs`. Notes keeps its own open or shut (`lay.side_notes`).
- **The little window** (⌃⌥N, set in Raymarch, which runs `tdx sticky`) is `app/src/compose.rs`, with the buttons above every note. Unsent text waits in `stickies.json` in the data folder, readable by you only but not encrypted.
- **Vim** decides in `app/src/vim.rs` and acts in `app/src/pen.rs`, in every box where more than a line is written. `vendor/gpui-base` is a copy of the editor library with two small changes; see `vendor/README.md`.
- **Notes** open in tabs and split panes (`app/src/tabs.rs`). A canvas is a file like any other.
- **Notes are never overwritten blindly.** If a file changed elsewhere, changes in different places are merged; in the same place, both are kept and you choose.
- **Days are plain dates**, so nothing shifts between time zones.
- **Labels** come from Apple's on-device model. One you chose is never changed.
- **Search** is words plus meaning, on this Mac, over tasks and notes.
- **Pi and Hermes** see what is ticked above the box: the view, the selected task or note, the next days. Pi proposes changes and nothing happens until you approve. Pick the model, effort and see context and cost at the top of the panel.
- **Captures** (watch, Hermes, Raymarch) keep the exact words and a stable id, so a retry adds nothing.

## What agents never see

1. The Vault: encrypted, no way in without the password or your finger.
2. Notes and folders listed in Settings, Private, and any note with `private: true` at its top. They open with Touch ID.
3. Notes with `agents: no` at the top. They open normally.
4. Tasks marked private.

Some free models keep what they are sent. The panel warns when one is picked.

## The Vault

⌘⇧V is the only way in. The first time it asks for a password; after that a fingerprint is enough. **Nobody can reset the password.** It locks when you go to another view, and a minute after you go to another app.

- **Blog**: `tdx tumblr <blog>` asks for the app's key, and for a private blog the secret. Posts are copied in when the Vault opens. Bedroq never posts.
- **Chats**: ChatGPT, Settings, Data controls, Export. Pick the zip under Chats and choose which conversations to keep, forks included. Delete the zip afterwards.
- **Filling in the blog**: "Fill in from ChatGPT" lists the personal things you told it and never posted. The ones you tick become posts on the day you wrote them, here only, to edit or copy.
- **Mood**: a graph of how your posts and chats felt, month by month. Apple's model on this Mac judges each one (`core/src/mood.rs`, `helper/main.swift`); no text leaves the Mac and the results are encrypted too. A day counts once however much was written.
- **Notes**: private notes. ⌘⇧↵ in the little window puts one here even while it is locked: it is sealed with a public key and only opening the Vault can read it. "Move this note into the Vault" encrypts an existing one and removes the readable copy.
- Add to any post later; passages from chats that belong to a post are linked both ways.

## Views made from Markdown

A note with `bedroq: view` at its top describes a table, board or review deck over other notes, in Obsidian's Bases syntax. Copy one from `docs/views/`, or run "LeetCode tracker" from ⌘K. Each row is a note, so changing a cell changes a line at the top of that note.

## TickTick

A mirror for the phone, limited to its own list "teauxdeaux". TickTick has no webhooks, so the hub checks every 3 minutes, and 8 seconds after a change here. TickTick web app, Settings, Account, API Token, copy it, then:
`pbpaste | ssh air 'umask 077; cat > ~/.config/teauxdeaux/native/ticktick.token'`. To stop, delete that file.

## Known limits

- The scratchpad syncs as one document: type in it on two Macs at once and the last one wins.
- Notes reach the phone only while Obsidian is open on this Mac, because its LiveSync plugin does that part.
- Subtasks do not go to TickTick. Moving a task to another TickTick list counts as deleting it here (undo brings it back).
- Calendar events are read only.
- Canvas files keep to Obsidian's format, so anything it cannot store is not offered.

## Going back

Before 3.0: quit bedroq, put back the app and `tdx-before-bedroq-*.db` from `~/.config/teauxdeaux/native/backups/`. Integrations as they were are in the same folder. Notes need nothing: they are your own files.

To the web app before that: it is in the folder above, untouched, with its own `~/.config/teauxdeaux/data.db`. On the Air: `launchctl bootout gui/$(id -u)/com.hritish.teauxdeaux-hub`, then `tailscale serve --https=7879 off`.
