# teauxdeaux — functional specification

Everything the app does, precisely enough to rebuild from. For *why* things are the way
they are see [`../DECISIONS.md`](../DECISIONS.md); for the schema and API see
[`DATA-MODEL.md`](DATA-MODEL.md) and [`API.md`](API.md); for the visual system see
[`../DESIGN.md`](../DESIGN.md).

**Scope**: one user, one machine, one pinned browser tab. No auth, no multi-tenancy, no
deployment. Phase 2 views (Eisenhower, Kanban, Stats) are **not built**, though the
schema already carries the fields they need.

---

## 1. Core model

The whole app rests on one idea: **identity is separate from placement**.

- An **item** is what a thing *is* — its title, notes, status, dates, flags.
- A **placement** is where it *appears* — a day column, a list, Important, the Inbox.

One item, many placements. Every surface in the app is the same placement query with a
different `container_type`, which is why they all behave consistently for free.

### Container kinds

| Kind | Container id | What it means |
|---|---|---|
| `inbox` | tray id | A **tray** — a named holding tab. `inbox` and `later` ship built in. |
| `day` | `YYYY-MM-DD` | Scheduled for that day. |
| `sublist` | sublist id | Filed under a list (a "tag"). |
| `important` | `NULL` | Starred. Pinned, always visible. |
| `kanban` | column name | Reserved for Phase 2. |

### The three rules

1. **Copy across kinds, move within a kind.**
   - `day → day`, `sublist → sublist`: **moves**. Nobody means "due on two days" or
     "lives in two categories".
   - `sublist → day`, `day → important`, etc.: **copies**. Filing something and
     scheduling it are different statements, and both remain true.
   - Same container: **reorder** (the unique index re-stamps rather than duplicating).
   - **Trays are staging areas**, so two extra rules apply: dragging *out of* a tray
     always moves (otherwise the Inbox never drains), and dragging a *day* **into** a
     tray also moves (parking something for later is exactly the act of taking it off
     that day). A *list* dragged into a tray still copies — being filed under Reading
     and flagged to look at later are both true at once.

2. **The redundancy toggle is a view filter, never a mutation.** Set per surface
   (`redundancy.day`, `redundancy.important`) to `all` or `latest`. Under `latest` only
   the most recent placement per item renders, where the days and Important count as
   one timeline (an item scheduled and then flagged shows only in Important, and vice
   versa); lists and trays are each their own group. The rest are hidden, never
   deleted. Flipping back restores them exactly.

3. **Ranking happens before container filtering.** If an item's newest placement falls
   outside the visible date window, `latest` hides its older in-window appearance rather
   than promoting it.

### Derived facts kept in step

- **A day placement is the due date.** `item.due_date` resolves from the most recent
  `day` placement, or clears when the last one is removed. Without this nothing dragged
  onto a column would ever sync to the phone.
- **`is_important` and the Important placement are one fact.** Dragging in sets the
  flag; taking out clears it; toggling the flag adds or removes the appearance.

---

## 2. Items

### States

| State | Meaning | Appearance |
|---|---|---|
| `open` | default | normal |
| `done` | completed | greyed, struck through, sinks below open work |
| `wont_do` | decided against | greyed, **no** strikethrough, dotted ochre left rule, sinks below `done` |
| deleted | `deleted_at` set | hidden everywhere; the row survives so undo always works |

- The **checkbox means `done`, and only `done`.** Won't-do is set from the card's hover
  controls, the context menu, or the detail popup.
- Won't-do **stays on the board** by default (`wontdo.show`), because a decision you
  made should remain visible, just quiet. It can still be filtered out entirely.
- Deletion is heavier than won't-do: it always leaves an undo toast.

### Overdue

Unfinished (open) items whose last scheduled day has passed roll onto today, once per
calendar day, at the top of the column with the longest-late first. The card keeps a
red rail down its left edge and a `late · Nd` chip (just `late` in compact), from
`item.overdue_since` — the first day it was due, preserved across repeated rolls.
Moving it to another day or re-dating it clears the mark; completing it hides it.
Done and won't-do items stay on their own day. Items also scheduled on a future day
are planned, not late, and do not roll. `rollover.enabled` turns it off.

The highlighted day is the server's calendar day, re-read on every state load and
pushed over SSE at midnight, so an open tab moves to the new day on its own.

### Ordering within a column

`status → manual`:

1. Open (0), done (1), won't-do (2). Won't-do always sinks; done sinks when
   `completed.sink` is on.
2. Then the hand-set fractional `sort_order`. Every container type, alike.

**The clock seats a card; the hand keeps it.** A card arriving on a day without a drop
position of its own is inserted just above the first card currently rendering later
than it — by its clock, by the middle of its part of the day (morning 09:00, afternoon
14:00, evening 18:00, night 21:00), or at the end when it has neither. So an untouched
day still reads chronologically. From then on the order is yours: drag anything above
anything, timed or not, and it stays. Editing `due_time` or `daypart` re-seats the card,
since naming a time is a statement about where it belongs; no other edit moves it.

`order.timeline = 'clock'` restores a strict timetable, where the clock outranks the
hand and a drag on a timed card has nothing to move. Like the redundancy toggle it only
changes `ORDER BY` — switch back and the hand order is exactly as you left it.

### Fields

`title`, `notes_doc` (ProseMirror JSON), `due_date`, `due_time`, `daypart`,
`remind_at`, `is_urgent`, `is_important`, `bg_color`, `checkbox_color` (renders as an
*outline*), `collapsed`, `parent_id`.

### Subtasks

- A subtask is an item with `parent_id`. No separate table, no separate type.
- **Two levels maximum** (parent → child), enforced by database triggers *and* the API.
  A subtask cannot have subtasks; a task with subtasks cannot become one. This matches
  what TickTick can represent.
- A parent shows `done/total` and can be collapsed; the collapsed state is per-item and
  persisted.
- Completing a parent does **not** auto-complete children — it asks, and the answer can
  be remembered (`parent.completes_children`: `ask` | `always` | `never`).
- A subtask can carry **its own placement** and appear on its own day, while remaining
  nested under its parent. If a child and its parent are both visible in the *same*
  container, the child's standalone row is suppressed so it is not drawn twice.
- Subtasks inherit nothing automatically.

### Priority

Two booleans drive everything, and map explicitly to TickTick:

| urgent | important | badge | TickTick priority |
|---|---|---|---|
| ✓ | ✓ | `‼` (red) — "very urgent" | 5 |
| ✗ | ✓ | `★` (accent) | 3 |
| ✓ | ✗ | `!` (red) | 1 |
| ✗ | ✗ | — | 0 |

Badges sit **inside the card's top-right corner**. They used to overhang the edge,
which looked fine on a wide card and overflowed a narrow column — and on the leftmost
pane spilled outside the app entirely.

### Notes on a card

A card with notes shows a small three-line glyph. **Hovering the card for ~380ms
reveals the note itself** in a floating preview (up to 8 lines, `pointer-events: none`
so it can never steal the hover that opened it). Notes you cannot see are notes you
never read again — the whole reason this app exists.

### Colour and texture

Colours are stored as **token names** (`red`, `orange`, `amber`, `lime`, `mint`, `sky`,
`violet`, `pink`), never hex — each resolves to a different value per theme.

Card background precedence:

1. The item's own `bg_color`.
2. The colour of the list it is filed in (most recently filed list wins).
3. Red, if `important.red` is on and the item is important.
4. Plain surface.

`checkbox_color` draws a **second ring outside the card's border** — a user highlight.
A **category's** colour tints its tab and its badge in the All view **only**; it never
reaches cards, because lists already tint those and two levels of tint leaves no signal.

A card also carries its **list as a tag**, right-aligned at the end of the metadata row —
emoji and name, tinted with the list's colour. **Inside** the card rather than stapled to
its edge: a badge hanging off the bottom needs a strip of padding to hang into, which
left every card with a visibly empty band under its content. Only priority is stapled.

**Nothing a card draws may land on its own text, and nothing leaves the card.** Priority
floats a spacer at the *start* of the title, so only the first line shortens. A browser
check asserts no badge escapes its card or its column.

**Nothing in a metadata row may break across two lines.** The subtask counter is one
token (`nowrap`, `flex: 0 0 auto`); when the row is tight the tags give way instead,
since they can ellipsise.

There is a browser check for this, and getting it right took two attempts. It must
measure **glyph** rects, not container boxes — a full-width title box always intersects
a corner badge even when no text is near it. And it must **clamp those rects to their
clipping box**, because `Range.getClientRects()` reports where text *would* be, ignoring
`overflow: hidden`, so an ellipsised title looks like it runs under a badge it is in fact
clipped well short of.

**How far a list's colour reaches** is per-list (`color_scope`): `card` tints every
item filed in it, which suits a list you want to spot across the whole board; `tag`
colours only the tag chip, which suits a list you want labelled but not shouted —
otherwise one busy list floods the board with a single hue and colour stops meaning
anything. The list's emoji, texture and column spine apply either way.

**Textures** (`stripes`, `dots`, `grid`, `hatch`, `checks`) are a second, colour-
independent axis, settable on an item or on a list (where they flow down like colour).
Colour alone runs out fast — two lists that both want a blue become indistinguishable —
and a pattern still reads for anyone who cannot separate those two hues. Drawn with CSS
gradients, so there are no image requests, and tuned off `--ink` so each theme gets its
own contrast.

### Tags

The list **is** the tag. An item filed in a list carries that list's **name and emoji**
wherever it appears, tinted with the list's colour. There is no separate tag entity.

---

## 3. Layout

Two halves split by a **draggable divider** whose position is remembered.

```
┌──────────────────────────────────────────────────────────────────┐
│ teauxdeaux   ‹ today ›                       ⌘K  ⇕  ◐  ⚙        │
├────────────┬─────────────────────────────────────────────────────┤
│  INBOX     │  Fri 4 │ SAT 5 │ Sun 6 │ Mon 7 │ Tue 8 │ …          │
│            │        │ ▲44px │       │       │       │            │
│  (cards)   │  (cards, scrolling indefinitely both ways)          │
├════════════╪═════════════════════════════════════════════════════┤ ← drag
│ IMPORTANT  │  All · Work · Personal · Music      + cat    sort ▾ │
│            │  📕 Reading │ 🎧 Studio │ 🧾 Admin │                │
│  (cards)   │  (cards)    │ (cards)   │ (cards)  │                │
└────────────┴─────────────────────────────────────────────────────┘
```

- **Inbox** is pinned top-left, beside the days, because triaging out of it means
  dragging onto a column.
- **Important** is pinned bottom-left, beside the categories, because it is a standing
  list rather than a moment in the week.
- The timeline **scrolls indefinitely** in both directions: it loads today−7 to
  today+27 and extends 14 days at whichever end you approach, compensating scroll
  position on prepend so the view never jumps. Bounded at 400 columns.
- **Compact mode** (`view.compact`, `c`) **keeps the type at full size** and instead
  collapses the metadata onto the title's own row, clamps the title to one line, and
  halves the padding and inter-card gap. Result: **86% more items** per column at an
  unchanged 14px. Shrinking the type was the earlier approach and it was wrong — it
  bought a few pixels and spent legibility, which a planning surface cannot spend.

  **Priority stays stapled in compact.** A 28px row has no vertical slack for a badge
  to hang into, so rather than move the badge the row gives up the width underneath it:
  the title (which already ellipsises) yields first. The list tag is inline in both
  modes; compact shows its emoji alone when it has one.

  What happens to a title that still does not fit is `compact.overflow`:
  - `truncate` (default) — one line with an ellipsis; **hovering expands the card in
    place** and shows the whole thing wrapped.
  - `wrap` — it simply flows onto another line.

  Either way a column's width is **fixed**: `.day` pins `min-width: 0`, because a flex
  item defaults to `min-width: auto` and one long unbreakable card would otherwise
  override the fixed basis and stretch the whole column.

---

## 3a. Trays and the floating panel

A **tray** is a named holding tab: neither a day nor a list. Two ship built in —
**Inbox** (where unfiled captures land) and **Saved for later** — and any number more
can be added, browser-tab style. Built-ins can be renamed but not closed, because
capture must always have somewhere guaranteed to land.

They live in a **floating panel** anchored bottom-left: draggable by its tab strip,
resizable from its top-right corner, collapsible to just the strip, with position and
size remembered. It **starts collapsed** — a panel that covers the Important column
before you have asked for it is worse than one extra click.

**Inbox and Important are panes**, not trays, but they are placed and coloured the same
way. Drag a pane by its heading onto the other half or onto the floating panel's tab
strip; right-click the heading to colour it. `pane.<id>.place` is `top`, `bottom` or
`floating`, and `pane.<id>.color` tints the pane so it reads as separate from the
ordinary day and list columns. Trays are colourable too — right-click a tab.

## 3b. Skins

Two skins, on an axis **orthogonal to light/dark** — so notebook works in the dark, and
board works in daylight. Set with `view.skin`, or `n`.

- **board** (default) — the neobrutalist whiteboard: graph-paper ground, 2px borders,
  hard offset shadows, saturated colour, a display face, priority stapled over the card's
  edge.
- **notebook** — ruled paper, and **high contrast rather than washed out**: black on
  white, centred headings with the weekday over the date (today underlined), a rule
  under every row that continues into the empty space below, round checkboxes, one
  typeface, no borders or shadows. Priority becomes a plain `!`, `‼` or `★`; metadata
  and tags become plain text; textures are off; chrome reduces to text with the active
  tab underlined.

  **Cell shading is kept.** A coloured card is still a coloured card — the shading is
  information, and it is the one thing carrying colour once the borders are gone.

Nothing is removed between them — every affordance is in the same place, just turned
down. Most of the skin is token overrides, so components need no skin-specific branches.

## 4. Categories and lists

- A **category** holds many **sublists**. A sublist is the app's only tag concept: an
  item filed in a sublist carries that sublist's emoji everywhere it appears.
- Categories: create, rename (double-click), colour (right-click), delete.
- Lists: create, rename (click the name), pick an emoji (Notion-style picker), pick a
  colour, reorder among each other (drag by the header), move between categories (drop
  on a tab), delete (× on hover, or the bin).
- **All** is a pseudo-category showing every list across every category, each badged
  with where it came from. Orderable by:
  - `custom` (default) — the lists' own order
  - `recent` — most recently filed into
  - `open` — most unfinished items

  Both sort keys are computed in the same SQL that loads the lists.

---

## 5. Capture

### Local parse (stage 1)

Pure, dependency-free, shared verbatim by the browser and the server, sub-millisecond so
it can run on every keystroke. Used by ⌘K, inline add, the inline tag field, and
`/api/ingest` — **parsing is available everywhere text is typed.**

| Input | Result |
|---|---|
| `today` `td`, `tomorrow` `tm` `tmr`, `tonight` `tn`, `yesterday` `yd` | relative dates |
| `day after tomorrow`, `dat` | +2 days |
| `in 3 days`, `in 2 weeks`, `in 1 month` | offsets |
| `fri`, `friday`, `next friday`, `this fri` | weekdays (`next` = the following week's) |
| `dec 25`, `25 december`, `sept 9`, `12/25`, `12/25/2027` | calendar dates (locale decides `12/25`; a first number > 12 is unambiguously a day) |
| `4pm`, `4:30 pm`, `16:00`, `09:30` | times |
| `at 6`, `at 4:30` | **the next time the clock reads that** — 6pm if it's 3pm, 6am tomorrow if it's 8pm. With a later date pinned there is no "next", so 1–7 → pm, 8–12 → am |
| `this evening`, `tomorrow morning`, `night` | dayparts (an explicit time overrides one) |
| `#tag` | files under that list, creating it if needed |
| `@list` | assigns a list |
| `urg`, `imp` | priority flags — **no bang needed**, neither is an English word |
| `!urgent` `!important` `!u` `!i` `!both` `!*` | the long forms still need the bang, since "important meeting" and "urgent care" are ordinary phrases |

Everything matched is stripped from the title. Word boundaries are respected, so
`tmux config` and `tdd the parser` are not dated.

Dates resolve **before** times, because `friday at 6` must behave differently from a
bare `at 6`.

### AI pass (stage 2) — optional, off by default

- One module speaking the OpenAI-compatible `/chat/completions` shape, so OpenRouter,
  Gemini's compat endpoint, Groq or a local server are all a config change.
- **Additive only**: fills what stage 1 left blank, never overrides it.
- Structured output against a JSON schema, with a `json_object` fallback for providers
  that lack `json_schema`. The user's real category, sublist and tag names go into the
  prompt so it maps onto what exists.
- Chips it adds are visually distinct (dashed) and one click to dismiss; new lists/tags
  are marked `new`.
- **Enter always commits immediately** — the request is aborted, never awaited. There is
  no spinner that gates submit.
- A `null` provider is fully supported. Keys never reach the browser.
- Every request and response is logged to a rotating debug file.

### Where a capture lands

1. An explicit target container (the column you typed in).
2. Else its parsed date → that day.
3. Else important → Important.
4. Else filed by a tag → that list only.
5. Else → **Inbox**.

**No capture can ever end up with zero placements.** That was the original failure this
app exists to fix.

### Ingest endpoint

`POST /api/ingest` with a shared secret runs the identical two-stage parse. One endpoint
serves ⌘K, Raycast, Shortcuts and the shell — there is no client-specific route.

---

## 6. Notes

Full TipTap editor, **lazy-loaded with the detail popup** so it never enters the initial
bundle. Markdown input rules (`#`, `-`, `1.`, `>`, ``` ``` ```, `---`), auto-continuing
lists, autolink, link-cards that unfurl a URL pasted on its own line (fetched
server-side, degrading to just the domain), image paste/drop with drag-to-resize.

Images live in `~/.config/teauxdeaux/images/` and **never leave the machine**. When a
note syncs, the Markdown body carries a visible placeholder plus a footer saying how
many images were left behind — content is never silently dropped.

---

## 7. Reminders

`remind_at` is **distinct from the due date**: "poke me at 6" is rarely when a thing is
actually due.

- Quick presets (in 1h, this evening, tomorrow 9am, next week) plus a custom picker.
- Reminders are **listed, editable and deletable** on the card.
- **Snoozing chains** — a new row with `snooze_of` pointing at the original — so
  repeated snoozing shows up in history rather than silently overwriting.
- The server polls the `reminder` table every 30s. There is **never a `setTimeout` per
  reminder**, so reminders survive restarts and machine sleep. Anything overdue on wake
  fires once, collapsed into a single "3 reminders while you were away".

Delivery, in order of preference:

1. **Push to TickTick** so their mobile app fires it — reaches you away from the laptop.
   *(Depends on Phase 0 Q8; not yet verified.)*
2. **macOS notification** from the server via `osascript` — works with the tab closed.
   **Off by default** (`[reminders] osascript`): the preferred path is TickTick's own
   mobile notification, and an unasked-for banner is worse than a missed one. Verified
   working when enabled, and hard-guarded off under test.
3. **Browser Notification API** — only useful when the tab is already focused.

---

## 8. TickTick sync — **not yet verified**

Phase 0 never ran: there were no credentials. `spikes/ticktick-spike.mjs` answers the
eight open questions; every wire-level guess in `server/ticktick/adapter.ts` is marked
`ASSUMPTION` with the question that settles it.

Design, once it runs:

- **SQLite is the source of truth. TickTick is a mirror, not a peer.**
- All access behind one module, so a breaking upstream change is a one-file fix.
- Outbound: writes go to `sync_queue`, drained with exponential backoff. The UI never
  waits on a network call. **Nothing is queued while sync is disabled** — an inert app
  must not accumulate work it can never do.
- Inbound: polling only (there are no webhooks), on the server, paused when no tab is
  connected.
- Conflicts: last-write-wins on `updated_at`, with a non-blocking notice.
- Won't-do (`-1`) and subtask parenting round-trip in both directions.

Known constraints: **V1 cannot see the Inbox** and its tag support is inconsistent,
which is why the adapter targets V2 exclusively. Auth is the `t` session cookie.

---

## 9. Settings

| Key | Values | Effect |
|---|---|---|
| `redundancy.day` / `redundancy.important` | `all` \| `latest` | display filter, per surface |
| `completed.sink` | bool | completed items sink |
| `rollover.enabled` | bool (default **true**) | unfinished past items roll onto today, marked late |
| `order.timeline` | `hand` \| `clock` | `hand` lets a drag stick; `clock` pins timed cards. Display only |
| `wontdo.show` | bool (default **true**) | won't-do visible |
| `parent.completes_children` | `ask` \| `always` \| `never` | |
| `important.red` | bool | important items auto-paint red |
| `view.skin` | `board` \| `notebook` | how loud the app is — see below |
| `view.compact` | bool | denser cards |
| `compact.overflow` | `truncate` \| `wrap` | what a too-long compact title does |
| `pane.inbox.place` / `pane.important.place` | `top` \| `bottom` \| `floating` | which half a pinned pane sits in, or the floating panel |
| `pane.inbox.color` / `pane.important.color` | colour token | so a pane reads as separate from ordinary columns |
| `lists.sort` | `custom` \| `recent` \| `open` | the All view's order |
| `show.dates` / `show.dayparts` / `show.priority` / `show.emoji` / `show.colors` / `show.subtask_progress` | bool | per-attribute visibility |

Theme (`system`/`light`/`dark`) and the divider position live in `localStorage` — they
are per-browser rather than per-user.

---

## 10. Keyboard

| Key | Action |
|---|---|
| `⌘K` | quick capture |
| `t` | scroll to today |
| `[` `]` | scroll the timeline |
| `d` | cycle theme · `c` compact rows · `n` notebook skin |
| `w` | toggle won't-do visibility |
| `,` | settings |
| `↵` | open the focused card · `⇧↵` add a subtask |
| `⌘⌫` | delete the focused card |
| `Esc` | close any overlay |

Mouse: **click a card's title to rename it in place; click anywhere else to open it.**
The checkbox completes without opening. Double-click empty column space to add. Hover a
card for its inline tag / won't-do / more controls. Drag anything while the bin is
showing to delete it.

---

## 11. Performance budget (acceptance criteria)

| Budget | Measured |
|---|---|
| Idle CPU ~0% | **0.07%** over 30s, **zero** app-scheduled animation frames |
| 60fps drag with 500+ items | p95 **16.7ms** at 1062 cards |
| Cold load < 500ms | **7ms** (FCP 104ms) |
| JS < 200KB gz excluding the editor | **79KB** gz; the editor is a separate 95KB lazy chunk |
| Sync polling server-side, paused with no client | yes (`clientCount() === 0`) |

Enforced by construction: no `setInterval` in the browser (server-sent events push, plus
refresh on window focus); no accumulating timers for elapsed time (`time_entry` rows are
timestamped and elapsed is computed at render); no `setTimeout` per reminder.
