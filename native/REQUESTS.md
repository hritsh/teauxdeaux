# Requests

Every request made for this app, in the order it came, and whether it is really done. The rule: a row is **done** only when the "Checked by" column says how it was seen working in the built app. "Built" means the code exists and nobody has watched it work. New requests get a row the moment they are made.

States: `todo` · `built` (not checked) · `done` (checked) · `partly` (says what is missing) · `needs you`

## Rules that apply to everything
- Readable, productive, actionable first. Pebble look and motion second. 8-bit third. Never fancy for its own sake.
- Idle is 0% CPU: no polling on the Mac, animations stop when settled.
- Public repo: made-up data in every screenshot, no names, no tokens.
- The app's name lives in `core/src/lib.rs`, because it may change. Internal ids stay `tdx`.
- A label or place chosen by hand is never overridden by a machine.
- Private notes never reach a cloud model. Text from outside is data, not instructions.
- Behaviour changed: update README. Anything shipped: update `CHANGELOG.md` and this file.

## 28 Dec 2026: first native version
| # | Asked | State | Checked by |
|---|---|---|---|
| 1 | One simple list instead of five apps; little upkeep | done | installed and in use on the Pro |
| 2 | Board, Kanban, inbox, matrix, shelf, quick add | done | screenshots and 40+ core tests |
| 3 | Hermes, Raymarch, SketchyBar, watch, TickTick wired to the same list | partly | each tried from the command line; a real spoken watch message is still untested |

## 29 Dec 2026: bedroq
| # | Asked | State | Checked by |
|---|---|---|---|
| 4 | Rename to bedroq, name changeable later, one with Hermes and the rest | todo | |
| 5 | Notes editor like Obsidian, on the vault itself | todo | |
| 6 | Canvas like Obsidian/tldraw, pasted images just work | todo | |
| 7 | Images compressed and kept on the Air, fast sync | built | shrink test passes; not wired into the app |
| 8 | Readable Pebble look: icons, colour by category, not "barebones" | todo | |
| 9 | Bouncy Pebble motion while moving, resizing, switching | todo | |
| 10 | Some 8-bit: pixel icons | built | 77 icons drawn, not in the app |
| 11 | App icon, menu bar icon, SketchyBar icon, ⌥E | todo | |
| 12 | Move panes around (inbox right, etc.) | todo | |
| 13 | ⌘1, 2, 3… and a shortcut menu that edits and catches conflicts (⌘? and ⌘,) | todo | |
| 14 | Drag a card anywhere on the board; it knows its days; snaps when close | built | core tests; no dragging yet |
| 15 | Trackpad haptics when it snaps | todo | |
| 16 | Labels itself on-device; colour and icon follow | built | 16 sample tasks through Apple's model |
| 17 | Show or hide a category | todo | |
| 18 | ⌘S sidebar: files, categories, tags | todo | |
| 19 | ⌘B agent panel that knows the screen and selection, searches everything | built | search tests; no panel yet |
| 20 | Scratchpad bottom right, key to reach it, ⌘↵ sends to inbox | todo | |
| 21 | Native right-click menus; everything works from the trackpad | todo | |
| 22 | Quick sweep for the stale tasks | built | core test; no screen yet |
| 23 | Changelog with pictures, readable in settings | todo | |
| 24 | Month calendar that shows Google Calendar too | todo | |
| 25 | Views made from Markdown files; first one a LeetCode tracker and studier | todo | |
| 26 | Tumblr journal beside ChatGPT answers with their diagrams | todo | |
| 27 | One short set of instructions for Claude Code, Codex, Pi and all three Gemini accounts | todo | |
| 28 | Archive useless skills | todo | |
| 29 | A new thread in homelab, here, or the parent folder knows what to pick up | todo | |
| 30 | Homelab docs current, short, synced | todo | |
| 31 | Big illustrated Pebble-style HTML guide to everything | todo | |
| 32 | Gemini Neon audits, consults and builds along the way | partly | design consult and icons done |
| 33 | Keep this file; verify everything | partly | this file |

## 29 Dec 2026, evening: asked while it was being built
| # | Asked | State | Checked by |
|---|---|---|---|
| 34 | Switch off single calendars (the Arabic one, holidays), keep birthdays | done | real calendars: gone from the month, birthdays still there |
| 35 | Model picker, reasoning, context and cost for Pi and Hermes | todo | |
| 36 | ⌥E toggles the app, like the terminal and Beeper | todo | |
| 37 | Both sidebars slide in and out | todo | |
| 38 | Click paths in Notes; go up and down folders quickly | todo | |
| 39 | Pick several categories at once | todo | |
| 40 | Friendlier in general | todo | |
| 41 | A Tumblr view | todo | |
| 42 | It lives in a hidden tab called Vault: hotkey only, fingerprint, password, encrypted, private notes too | todo | |
| 43 | Posts grow: add context to a post later, from the ChatGPT megathread and its forks | todo | |
| 44 | Holding ⌘ shows the numbers and letters on the things they open | todo | |
