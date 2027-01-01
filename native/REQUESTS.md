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
| 4 | Rename to bedroq, name changeable later, one with Hermes and the rest | done | named in one constant; Hermes, Raymarch, SketchyBar, watch and `tdx` all call it bedroq. The data folder, the TickTick list and the LaunchAgent keep the old name on purpose |
| 5 | Notes editor like Obsidian, on the vault itself | done | typed, linked, renamed, read, edited from outside at the same time (merged), vim keys; on the real vault |
| 6 | Canvas like Obsidian/tldraw, pasted images just work | partly | moved, resized, joined, zoomed, undone, reopened in the driven app. Pasting a real picture onto a canvas was not tried by hand |
| 7 | Images compressed and kept on the Air, fast sync | done | shrunk to WebP and fetched back from the Air. Not tried on a second Mac |
| 8 | Readable Pebble look: icons, colour by category, not "barebones" | done | screenshots in dark and light; text contrast measured |
| 9 | Bouncy Pebble motion while moving, resizing, switching | done | cards, bars, sidebars and tabs caught mid-movement in screenshots |
| 10 | Some 8-bit: pixel icons | done | pixel icons and headings in the app; body text stays plain on purpose |
| 11 | App icon, menu bar icon, SketchyBar icon, ⌥E | partly | app, SketchyBar and ⌥E are set up; the ⌥E press itself needs a human |
| 12 | Move panes around (inbox right, etc.) | done | inbox, scratchpad and lists moved and hidden from Settings and by dragging |
| 13 | ⌘1, 2, 3… and a shortcut menu that edits and catches conflicts (⌘? and ⌘,) | done | a key changed, a clash with another command and one with macOS both caught |
| 14 | Drag a card anywhere on the board; it knows its days; snaps when close | done | dragged across days, snapped, held exact with ⌘, undone. A day's list now flows past placed cards |
| 15 | Trackpad haptics when it snaps | built | called when something lines up; only a finger can feel it |
| 16 | Labels itself on-device; colour and icon follow | done | new tasks got their icons by themselves in the bundled app |
| 17 | Show or hide a category | done | eye toggles; hidden ones leave every view |
| 18 | ⌘S sidebar: files, categories, tags | done | opened, clicked through, slid in and out |
| 19 | ⌘B agent panel that knows the screen and selection, searches everything | done | Pi and Hermes both answered real questions about what was on screen |
| 20 | Scratchpad bottom right, key to reach it, ⌘↵ sends to inbox | done | ⌘J, typed, ⌘↵, and it was in the inbox |
| 21 | Native right-click menus; everything works from the trackpad | partly | menus are native and their commands were run; a screenshot cannot show the menu itself |
| 22 | Quick sweep for the stale tasks | done | swept made-up stale tasks with the keys and undid it |
| 23 | Changelog with pictures, readable in settings | done | this app's Settings, Changelog, with pictures from made-up data |
| 24 | Month calendar that shows Google Calendar too | done | the real calendars showed up in Month and on the board |
| 25 | Views made from Markdown files; first one a LeetCode tracker and studier | done | a problem added as one line, sorted, reviewed; the note changed on disk |
| 26 | Tumblr journal beside ChatGPT answers with their diagrams | done | became the Vault and the Saved AI shelf, see 41 to 43 |
| 27 | One short set of instructions for Claude Code, Codex, Pi and all three Gemini accounts | done | one file; Claude Code, Codex, Pi, Gemini and Cursor point at it. Codex confirmed it reads it, the others were checked by path only |
| 28 | Archive useless skills | done | about 196 moved to `~/.agents/skills-archive`, 16 left, nothing deleted |
| 29 | A new thread in homelab, here, or the parent folder knows what to pick up | done | a short map in each folder and a PICKUP.md in each project |
| 30 | Homelab docs current, short, synced | done | cut, corrected, committed, and copied to the Air by the hook |
| 31 | Big illustrated Pebble-style HTML guide to everything | done | `homelab/guide/index.html`, looked at in light, dark and phone width |
| 32 | Gemini Neon audits, consults and builds along the way | done | design consult, icons, and a final audit. Its eight bugs were checked in the code and fixed; two small speed notes and four layout ideas were left out on purpose |
| 33 | Keep this file; verify everything | done | this file |

## 29 Dec 2026, evening: asked while it was being built
| # | Asked | State | Checked by |
|---|---|---|---|
| 34 | Switch off single calendars (the Arabic one, holidays), keep birthdays | done | real calendars: gone from the month, birthdays still there |
| 35 | Model picker, reasoning, context and cost for Pi and Hermes | done | picked another model for each, asked it something, and it answered as that model with context and cost shown |
| 36 | ⌥E toggles the app, like the terminal and Beeper | partly | set in Raymarch the way Beeper is; the press itself needs a human |
| 37 | Both sidebars slide in and out | done | caught mid-slide in screenshots |
| 38 | Click paths in Notes; go up and down folders quickly | done | clicked paths in reading and writing; ⌘⇧E, `-` and ⌫ went up and down |
| 39 | Pick several categories at once | done | three at once, and the top bar says so while the sidebar is shut |
| 40 | Friendlier in general | partly | add button, plainer words, Settings no longer lets keys through to hidden tasks; buttons for start, urgent, important and delete in an open task, a way back to today, shorter command list. Yours to judge |
| 41 | A Tumblr view | done | made-up blog with pictures, tags and a map of the days; posts stay unread by any agent |
| 42 | It lives in a hidden tab called Vault: hotkey only, fingerprint, password, encrypted, private notes too | partly | password, encryption, locking, delete and undo all seen; no readable trace left on disk after moving a note in. The fingerprint needs yours |
| 43 | Posts grow: add context to a post later, from the ChatGPT megathread and its forks | partly | seen with a made-up export with forks. Needs your real ChatGPT export |
| 44 | Holding ⌘ shows the numbers and letters on the things they open | done | ⌘ held for a moment shows them |

## 30 Dec 2026
| # | Asked | State | Checked by |
|---|---|---|---|
| 45 | A deleted task still shows as a TickTick event | done | gone from the real board in 3.1. TickTick had already dropped it; bedroq now hides events its calendar still shows for deleted tasks |
| 46 | Panels look like one mess | done | gaps, titles and colours seen on every view, light and dark |
| 47 | Notes: tabs, split views, more features | done | opened, split, dragged, closed, brought back, restarted; outline, daily note, moving files by dragging; random input |
| 48 | Canvas is a type of note, as in Obsidian | done | opens in a tab, beside a note |
| 49 | Finished tasks at the bottom, faded, foldable, with a setting to hide them | done | folded, unfolded, and switched off |
| 50 | What is Shelf? | answered | saved things to read, saved AI answers, ideas. Not a research base; a rename was offered |
| 51 | `j` and `k` go down but the view does not follow | done | walked past the end in Matrix, the board and a Month day; the selected task stayed in sight |
| 52 | Delete, reorder, edit, add and colour lists | done | each done and undone on made-up lists, from the strip and the sidebar. The right-click menu itself needs a human |
| 53 | Reorder the main tabs | done | dragged Month to the front; ⌘1 opened it |
| 54 | ⌃Tab menu of recent places | done | held it, walked to a note, let go, and it opened |
| 55 | In Notes, the notes come first in the sidebar, easy to move to and from | done | sidebar opens with notes on top; moved, opened, folded, trashed and made notes by keys, in a folder of 45; light and dark |
| 56 | Fuzzy search for notes on ⌘K | done | initials, swapped letters and words inside notes all found; ⌘K again searches everything |
| 57 | Resize any card on the board, comically, like Samsung's Good Lock | done | corners pulled in the board, inbox and over several days, by keys and undone; sizes seen in Kanban; random pulling. Not felt with a real trackpad |

## 31 Dec 2026
| # | Asked | State | Checked by |
|---|---|---|---|
| 58 | Bring in the real ChatGPT export | partly | its shape was checked by counting (890 chats, nothing read), and a made-up export as big went all the way through. The real one needs a finger on the sensor |
| 59 | How do I get to Tumblr | done | ⌘⇧V. 186 posts are already in |
| 60 | Fill in the blog from what was told to ChatGPT | done | ticked, added on the right days, edited, opened the chat; made-up data. Stays in the Vault: posting to Tumblr itself was not built, it is a separate yes |
| 61 | A mood graph over the years | done | 28 of 30 made-up passages judged sensibly; drawn from a made-up export of 890 chats. Not seen with the real words |
| 62 | A TextEdit-like place to write a new note, Pebble themed, like the retro TextEdit window | done | ruled title bar, buttons and ruler seen in the little window, in Notes and in the Vault; light and dark |
| 63 | ⌃⌥N: a little window in the current space, pinned like a sticky note, see-through | built | opened, put away, brought back, pinned, faded, kept over a restart in a test copy. In the real app ⌃⌥N reached it, and it opened in the space on screen, with bedroq hidden or assigned to another desktop. Full-screen apps need a human |
| 64 | ⌘↵ sends it to notes, ⌘⇧↵ to the Vault | done | the note's file appeared; with the Vault locked, nothing readable was stored and it was there on opening |
| 65 | Pebble animations for sending, archiving and deleting, very quick | done | every frame looked at slowed down; plays in 0.2 s |
| 66 | In vim's normal mode the cursor is a block everywhere, thin only in insert mode | done | empty lines, line ends and letters in a note, the little window and the scratchpad. A task's notes and canvas cards use the same code, not tried by hand |
| 67 | ⌘⇧{ ⌘⇧\| ⌘⇧} align all the text, as in TextEdit | done | left, centre and right in the little window; centre in a note, in edit and reading view |
| 68 | Reels sent to goysleoop land in the inbox, a moodboard or notes, with words alongside to steer it | done | 27 real ones sent through Beeper, each in a sensible place; the moodboard and a note looked at. Shared from the phone's own share button: same message format, not tried |
| 69 | Talk back to it, and get a confirmation in the chat | done | "rename it, set it for next Saturday, and drop the other one" was done and answered |
| 70 | Put a reel in goysleoop's posting queue, stretched | partly | one is in the drafts as a stretched video. Queueing and a real post were not tried, they are public |
| 71 | Hauls: the links to the sellers, and the pictures too | done | two real haul reels are in the inbox with their sellers and on the Moodboard; one was sent again and went to both by itself |
| 72 | A canvas tab, free and messy, for dragging tasks and notes onto | done | the Space, ⌘1. Dragged in from the inbox and the edge, moved, undone |
| 73 | Cards change colour by due date or time | done | all five seen, in light and dark |
| 74 | A switch that splits it in three, with cards still free inside | done | a card moved to Doing started its timer, one moved to Done was ticked |
| 75 | Paste pictures, resize cards in proportion, double-click for a task or note | done | a picture pasted from a test file, not from the real clipboard; dropping a file was not tried |
| 76 | What is due peeks in from the side; inbox and categories at the side | done | hovered, dragged in, and a card dragged back to the inbox |
| 77 | Afternoon, evening and night for each day on the board; free cards attach to them | done | cards placed freely, in the list and by keys; lines dragged; also with the parts off |
| 78 | The inbox and scratchpad at the right of the Space, like the board | done | a task dragged in from the inbox and back to it, a line typed in the scratchpad |
| 79 | Inbox: newest first, with sort and group by | done | newest, A to Z and category groups seen; the other orders by test. The menu itself was not clicked |
| 80 | Put cards from the Space back at the side or in the inbox | done | dragged to the edge and to the inbox, the arrow pressed, and undone |
| 81 | Hide and reorder tabs in Settings, the Vault included | done | hidden, shown, dragged, a hidden one opened from ⌘K, the Vault tab clicked and locked as it should be. The right-click menu and the fingerprint were not tried |
| 82 | Space: a minimap, jump to the centre, back to the original size, zoom buttons on the page | done | map dragged, buttons and keys used |
| 83 | Space: cards snap together in groups, like blocks in Scratch | done | snapped, reordered, pulled out, undone, also in the three sections |
| 84 | Space: draw with shapes, lines and colours, like tldraw, with Pebble animations | done | every tool used; still there after a restart |
| 85 | ⌘+ and ⌘− on one panel at a time | done | inbox, scratchpad, side lists, agent and every tab |
| 86 | Audit: speed, efficiency and security | done | timed with 35 and 1,519 tasks; what was found is fixed, see 3.8 in the changelog |
| 87 | Check the connection to Hermes | done | asked from the same path the app uses: Hermes ran `tdx list space` and answered in 10 s; the bridge answers over the internet and refuses without its token |
| 88 | bedroq on the watch: works with the Space and the new ways, tidied | built | 0.10.0 is on the watch and starts cleanly. The new lists were seen in both emulators with a made-up list, not yet by hand on the watch |
