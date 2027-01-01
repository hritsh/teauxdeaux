# What changed

## 3.8, 1 January 2027

### The Space: draw, snap, find your way
![The Space with a group of tasks, an arrow, a ring and the map, all made up](docs/shots/space.webp)

- **Draw.** The bar at the bottom has a pen, lines, arrows, boxes, ovals, words and an eraser, in eight colours and three thicknesses. P takes out the pen; then A, B, T and E are arrow, box, words and eraser, and esc puts it away. An arrow started or ended on a card follows it when it moves.
- **Snap tasks together**, like Scratch blocks. Drop one card under another and it clicks in as a step; drag it out again to free it. Steps can have their own dates and colours.
- **A map** in the corner. Click or drag on it to move. M hides it.
- **Zoom buttons** beside the map: minus, plus, the percentage (click it for 100%), to the middle of everything (.) and see everything (⌘9).

### ⌘+ and ⌘− on one panel
- They now make only the panel under the pointer bigger or smaller: the inbox, scratchpad, agent, notes, categories or a whole tab. ⌘0 puts it back. On the board they still change the width of a day, and on the Space the page.

### Faster and safer
- Kanban and Matrix take about half the work with a very long list, the Space a third. Doing nothing still costs nothing.
- A slow TickTick can no longer hold up syncing.
- Links in canvases and on the Space only open web, mail and Obsidian addresses, and the data folder can only be read by you.
- `tdx` knows the Space: `tdx list space`, `tdx list soon`, `tdx space`, `tdx into`, `tdx out`. Hermes and the watch use the same.

## 3.7.3, 1 January 2027

- **Put a card back from the Space.** Drag it to the right edge, or to the inbox, or point at it and press the arrow in its corner. What is due goes back to the side, the rest to the inbox. ⌘Z undoes it.
- **Hide and reorder the tabs** in Settings, Tabs, or right-click a tab. ⌘K still opens a hidden one.
- **The Vault can be a tab.** It is hidden until you show it there, and asks for your fingerprint or password either way.
- A card can now be dropped on top of another, and the last one put down stays on top. Pictures stay under words.

## 3.7.2, 1 January 2027

- **The inbox shows the newest first**, and a new task is written at the top.
- **Sort and group it** with the button at its top: newest, oldest, due soonest, priority, A to Z, or your own order. Group by category, due date, when it was added, or kind.
- To arrange it by dragging, pick “My order”. The order you had before is still there.

## 3.7.1, 1 January 2027

- **The inbox and the scratchpad are at the right of the Space too**, where they are on the board. Drag between them and the page.
- The list at the left of the Space is now only what is due and the categories, and starts closed. ⌘S or the Categories button opens it, and the cards stay put.

## 3.7, 1 January 2027

### The Space: put things anywhere
![The Space, with made-up tasks](docs/shots/space.webp)

- **A new first tab, ⌘1: one endless page for tasks, notes and pictures.** The other tabs moved up by one. You can still drag them into another order.
- **The colour says how close it is**: red is late, orange is within hours, yellow is today, green tomorrow, blue this week. It changes by itself as time passes, and the card says it in words too.
- **Double-click to write.** ⇥ switches between a task and a note, ↵ saves. "Ring the plumber tomorrow 3pm" still understands the date.
- **Paste** a picture, a link or text, or drop files on it. One line of text becomes a task, several become a note.
- **Pull a corner** and the whole card grows, words and all. The right edge only makes it wider.
- **What is due peeks in from the right.** Point at one to read it, drag it in to work on it. What is due and every category are at the left, to drag from and back to.
- **“To do, Doing, Done” (`V`) splits the page in three.** Cards lie anywhere inside each part, and moving one across really starts or finishes it. They keep their places on the free page.
- Scroll or drag the paper to move, ⌘scroll or pinch to zoom, ⌘0 to see everything. `v` puts a task on the Space from any tab and takes it off again.
- They are the same tasks as everywhere else: tick one here and it is ticked on the board.

### Afternoon, evening and night on the board
![The board with its days in parts](docs/shots/parts.webp)

- **Every day has its own afternoon, evening and night.** Put a card in one, in the list or floating freely, and it belongs to it. Tasks with a time go to the right one by themselves.
- Drag a line to give a part more room. `K` and `J` carry a task from one part into the next. Settings, General, “Parts of the day” brings whole days back.
- Moving a task with a set time into another part of the day takes the time off.

## 3.6, 1 January 2027

- **Reels you send to goysleoop on Instagram end up here.** Things to try, buy or read go to the inbox with the link. Ones to keep become notes in `Reels`. Inspiration goes on a canvas called Moodboard, picture and all. Memes go nowhere.
- **Hauls go to both**: a task in the inbox to find the sellers, and the pictures on the Moodboard. Ticking off the task leaves the pictures.
- Move one in bedroq or by answering in the DM, and its note or card follows. A note you have edited is never taken away, and a card you delete stays deleted.
- On a canvas, a card that is only a named link shows the name. Double-click opens it; rename still edits it.
- `tdx keep` saves or moves a reel from the terminal.

## 3.5, 31 December 2026

### A little window for writing, wherever you are
![The little window, and one pinned; made-up notes](docs/shots/sticky.webp)

- **⌃⌥N opens a small TextEdit-like window in the space you are in.** The app you were in stays in front. ⌃⌥N again, or Esc, puts it away, and what you wrote is there next time.
- ⌘↵ saves it to your notes, named by its first line. **⌘⇧↵ locks it in the Vault**, under Notes, even while the Vault is shut. Open the Vault once in this version first. ⌘⇧⌫ deletes it; ⌘Z in an empty one brings it back until bedroq quits.
- The pin, or ⌘P, keeps it on top of everything in every space, like a sticky note. The slider beside it makes the paper see-through; the words stay solid. Pinned ones come back after a restart.
- Saving, locking away and deleting each have a short Pebble animation: it flies off, drops into a strongbox, or goes through a shredder. A fifth of a second.
- **Writing a note in bedroq has the same buttons and ruler**: title, bold, lists, checkboxes and so on. A new note starts empty with the cursor in it, and its first line becomes its name.
- **⌘⇧{ ⌘⇧| ⌘⇧}** put all of a note's text left, centred or right, as in TextEdit. There are buttons for it too. bedroq remembers it for each note; the file itself is not changed. While you are typing in a note these keys no longer switch tabs.
- **Vim: a block in normal mode, always.** On an empty line and at the end of a line it was a thin one. Thin now means insert mode.
- With vim keys on, the little window, the scratchpad, a task's notes and canvas cards have vim too. They start in insert mode; Esc is normal mode, and Esc again leaves.

### How it felt, over the years
![The Mood page, with made-up chats](docs/shots/mood.webp)

- **The Vault has a Mood page.** Every post, and everything personal you told ChatGPT, is read by the model built into this Mac and drawn month by month. Nothing is sent anywhere. Click a month for its days and what you wrote, and click one of those to read it.
- Blog and ChatGPT can be looked at apart, which matters: people write differently in each.
- **Bringing in a ChatGPT export: "Tick the personal ones"** goes through all of it and ticks the chats about your own life, so you don't have to. It carries on if you leave the Vault.
- **Fill in the blog from ChatGPT.** Under Blog, it lists what you told ChatGPT and never posted. Tick some and they become posts on the day you wrote them. Edit them, copy them, or jump to the chat they came from. Nothing goes to Tumblr.
- Fixed: the Cancel button ran off the edge in the list of conversations.
- Fixed: a very big import could have been too much for one sync. It goes up in pieces now.
- Fixed: buttons in the Vault could go blank under a still mouse.

## 3.4, 30 December 2026

### Cards as big as you like
![One card pulled far bigger than the others](docs/shots/big.webp)

- Drag the bottom right corner of any card. The checkbox, icon and words grow until they fill it, as far as you care to go. Works on the board, Kanban, Matrix, the inbox and lists.
- On the board, pull it sideways past its day and it lifts out of the list and lies over the days. As with any card there, the days it covers become its days.
- `z` is bigger, `Z` is smaller. Double-click the corner for its ordinary size. Right-click, Size, goes up to Absurd.
- A big card keeps its size everywhere and on every Mac. Ticking it off makes it small.
- Smaller floating cards always lie on top of bigger ones.

## 3.3, 30 December 2026

- **In Notes the sidebar starts with your notes.** They come first, under buttons for back, forward, today's note and a new note. Categories and lists are below.
- Notes remembers its own sidebar: open there, shut on the board, or the other way round. ⌘S still toggles the one you see.
- The sidebar always shows the note in front: its folders open and it scrolls there.
- ⌘⇧E moves the keys into the list of notes and back. `j` `k` move, `l` or ↵ opens, `h` folds, `n` makes a note in that folder, `D` moves one to the trash.
- **⌘K in Notes finds notes.** Loose typing is fine: `trw` finds Trapping Rain Water, words can be in any order, and one wrong letter is forgiven. Notes with the words inside them come after. Before you type, it lists the notes used last, so ⌘K ↵ goes back to the previous one.
- ⌘K again looks for the same words in tasks and commands. `:` opens commands directly.

## 3.2, 30 December 2026

- The selected task stays in sight. `j`, `k` and the rest now scroll every list with them. In Month, going past what fits opens the day.
- **Lists are yours to change.** Right-click one to rename, colour, move or delete it. Drag it by its name to reorder, double-click the name to rename. "+ New list" is at the end of the strip, and "+" in the sidebar.
- Deleting a list keeps its tasks: any that were nowhere else go to the inbox. ⌘Z brings the list back.
- The lists in the inbox, such as "Saved for later", can be renamed, moved and deleted too.
- Drag the tabs at the top into any order. ⌘1 to ⌘6 follow the order you chose.
- Hold ⌃ and press Tab to pick from the views and notes used last. A quick ⌃Tab goes back to the one before.
- ⌘} and ⌘{ go to the next and previous view, or tab in Notes. ⌃Tab used to do that.
- A day's list keeps clear of cards placed over it while it scrolls.

## 3.1, 30 December 2026

### Panels you can tell apart
Every panel has a gap around it, its own title and a colour: Inbox blue, Scratchpad yellow, Lists purple.

### Tabs and splits in Notes
![A note, a canvas and another note side by side](docs/shots/split.webp)

- ⌘T opens a tab, ⌘W closes it, ⌘⇧T brings it back. ⌃Tab goes to the next one.
- ⌘\ splits to the right, ⌘| splits down, ⌃W goes to the next pane. Drag the line between them.
- Drag a tab, or a file from the sidebar, onto the edge of a pane to split it. Drag a file onto a folder to move it.
- Tabs and splits are still there after a restart.
- ⌘⇧L lists the headings of a note. ⌘⇧D opens today's note.

### Canvas is a kind of note
It opens in a tab like any other file, and next to one. Its own view is gone, so Matrix is ⌘5 and Shelf is ⌘6.

### Finished tasks
They wait at the bottom of each list under "Done", faded and folded. Click to unfold. Settings, or a right-click on empty space, hides them completely.

### Fixed
- A deleted task no longer comes back as an event from TickTick's calendar.
- `i` on a note types. It used to rename the file.


## 3.0.1, 30 December 2026

After an outside review of the whole app.

- A canvas in a private folder is no longer offered to Pi or Hermes. Notes there never were.
- If a note changed twice elsewhere while you typed, your words are kept every time.
- `a` and `o` on a note you are reading start typing at once.
- Opening a canvas opens that one, not the latest one.
- Odd digits or emoji in a task or note cannot stop the app or the hub.
- An open task has buttons to start, flag and delete it. The board has a way back to today.
- The Vault has Lock and Cancel buttons, and Esc leaves its password screen.
- Vim keys can be switched off in Settings.

## 3.0, December 2026

teauxdeaux becomes bedroq: tasks, notes, canvases, calendar and both agents in one window.

### The board
![Board](docs/shots/board.webp)

- Drag a card anywhere. It snaps to days and to other cards, with a tap from the trackpad. Hold ⌘ to place it exactly.
- Pull a card's edge to make it last several days.
- A day's list flows past cards you placed by hand, so nothing gets covered.
- Tasks label themselves on this Mac. What you choose is never changed.

### Notes, on your real Obsidian folder
![Reading a note](docs/shots/reading.webp)

- Links, checkboxes, tables, callouts, diagrams, maths, pictures, vim keys. ⌘E switches between reading and writing.
- Paths can be clicked. ⌘⇧E looks around in the folder, and `-` goes up.
- If a note changed somewhere else while you typed, both changes are kept.

### Canvas
![Canvas](docs/shots/canvas.webp)

Cards, notes, pictures, links, groups and arrows, in Obsidian's own format. Double-click for a card, drag from an edge to join two.

### Month
![Month](docs/shots/month.webp)

Tasks and Google Calendar together. Any calendar can be switched off, birthdays kept.

### Pi and Hermes, side by side
![Picking a model](docs/shots/models.webp)

⌘B. They see what you have selected. Pick the model and how hard it thinks; the context used and the cost are shown.

### Holding ⌘ shows the keys
![Key hints](docs/shots/keys.webp)

⌘? lists every shortcut, changes any of them, and says who already has a key.

### The Vault
![The Vault, with a made-up blog](docs/shots/vault.webp)

⌘⇧V and nothing else opens it. Encrypted, with your fingerprint or a password. Your blog, private notes and the ChatGPT threads that grew out of them. No agent can see it.

### Views made from notes
![LeetCode tracker](docs/shots/leetcode.webp)

A LeetCode tracker that says what to review, and a job tracker. Each is a note you can edit or copy.

### And
- Sidebar (⌘S) with several categories at once; the top bar says when some are hidden.
- Everything slides, and stops when Reduce Motion is on.
- Panels go left, right, bottom or away.
- Search by words and by meaning, over tasks and notes, without leaving this Mac.
- `tdx search`, `tdx read` and `tdx save` for the terminal and for agents.
