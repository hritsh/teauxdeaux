> **This describes v1, the web app.** The app in use now is bedroq: `native/AGENTS.md`.

# teauxdeaux — conventions and hard-won facts

> Full feature spec: [`docs/SPEC.md`](docs/SPEC.md) ·
> schema: [`docs/DATA-MODEL.md`](docs/DATA-MODEL.md) ·
> API: [`docs/API.md`](docs/API.md) · rationale: [`DECISIONS.md`](DECISIONS.md)

Single user, single machine, pinned tab. No auth, no multi-tenancy, no deploy story.
Never add a feature "for generality."

## Shape

```
Bun server on :4321
├── serves the built SvelteKit SPA from build/
├── owns ~/.config/teauxdeaux/data.db  (SQLite, WAL)
├── exposes /api/*
└── is the ONLY thing that talks to TickTick or to the AI provider
```

Dev runs two processes: `bun run dev:api` (:4321) and `bun run dev:ui` (:5173, proxies
`/api` and `/images`). Production is one process: `bun run build && bun run start`.

## The data model — read this before changing anything

**Identity is separate from placement.** `item` is what a thing *is*; `placement` is
where it *appears*. One item, many placements. The Important column, the timeline,
sublists, and (later) Kanban are all the same query with a different `container_type`.

Three rules that everything else depends on:

1. **Copy across kinds of container; move within one.** `place()` takes a `from`
   argument. If the drag stays inside one `container_type` — Monday to Wednesday,
   Admin to Shipping — the old appearance is removed, because nobody means "due on
   two days" or "lives in two categories". If it crosses kinds — a sublist onto a
   day, anything into Important — both are kept, because filing something and
   scheduling it are different statements. Dropping into the same container is a
   plain reorder (the unique index re-stamps rather than duplicating). **Dragging out
   of the Inbox always moves**, whatever the destination — it is a staging area, and if
   it did not drain triage would never finish.
2. **The redundancy toggle is a view filter, never a mutation.** `visiblePlacements()`
   applies it at query time. If you ever find yourself deleting a placement to satisfy
   a setting, you have implemented it wrong. Flipping the setting back restores every
   hidden appearance exactly, because nothing was destroyed. **"Latest" competes across
   the days and Important together** (`SURFACE` in `placements.ts`): they are one plan,
   so an item scheduled and then flagged shows only where you put it last. Lists and
   trays are each their own group — filing never hides a card from its day. Ranking per
   `container_type` alone made the toggle inert once day→day drags started to move.
3. **Ranking happens before container filtering.** In `visiblePlacements`, `ROW_NUMBER()`
   partitions over *all* placements of that surface, and only then is the
   container filter applied. Filtering first would promote a stale in-window appearance
   when the newest one lives outside the visible date range. There is a test for this.

`sort_order` is a **fractional index string** (`fractional-indexing`), not the REAL the
brief sketched. Strings never exhaust precision, so a drop is permanently one row
update and a list is never reindexed.

**A day placement is the due date.** `place()` calls `syncDueDate()`, which resolves
`item.due_date` from the most recent `day` placement (or clears it when the last one is
removed). Without this, dragging something onto Tuesday would never reach the phone —
which is the entire reason sync exists.

**Containers** are `day`, `sublist`, `important`, `inbox`, and (Phase 2) `kanban`.
The **Inbox** is where anything undated, unfiled and unflagged lands, so no capture can
ever end up with zero placements and become invisible. It is also where inbound
TickTick items with no local home will go.

**`is_important` and the Important placement are one fact.** `setImportant()` in
`placements.ts` is the only thing allowed to change either; it is called on place,
unplace, and any `is_important` update. They must never be able to disagree.

**Priority rendering**: urgent + important → one `‼` badge (this pair is TickTick
priority 5, so "very urgent" needed no new field); urgent alone → `!`; important → `★`.
Rendered **inside** the card's top-right corner — never overhanging, since a badge that
hangs off a 214px column overflows it.
Because both overhang, the card reserves room for them — a float spacer in the title for
priority, bottom padding for the list. **Priority stays stapled in compact**; the row reserves horizontal
width under it (`--pw`) and the title ellipsises earlier. Only the list badge goes inline
there. `verify4.mjs` proves no badge lands on text — it measures glyph rects **clamped to
their clipping box**, because `Range.getClientRects()` ignores `overflow: hidden`.

**Columns pin `min-width: 0`.** A flex item defaults to `min-width: auto` = min-content,
so one long card would override the fixed basis and stretch the column. This applies to
`.day`, `.pinned` and `.list`.

**Never read a value inside an `$effect` that also writes it.** The tray panel restored
its position that way and looped until Svelte threw `effect_update_depth_exceeded`,
blanking the page. Restore at initialisation instead; the route is `ssr = false`, so
`localStorage` is available there.

**Trays** are rows in `tray`, addressed as `container_type = 'inbox'` with
`container_id = <tray id>`. Built-ins (`inbox`, `later`) cannot be deleted.

**Textures** (`item.texture`, `sublist.texture`) are a colour-independent second axis,
rendered as CSS gradients in an absolutely-positioned `.tex` layer inside the card — not
as a class on the card itself, which would collide with its own class list.

**`loadConfig()` caches per config path**, not in one slot. `bun test` runs every file in
one process, and a single cached config leaks the first file's settings into all the
others — which is how the reminder suite fired real notifications for a while.
`notifyMac()` additionally refuses to run under test.

**`checkbox_color` is the card's outline colour**, despite the name — it draws a second
ring outside the border. The column name is legacy; the UI calls it "Outline".

**Ordering inside a column** is `status → manual`. Won't-do always sinks; completed
sinks when `completed.sink` is on; everything else is `sort_order`, in every container
type alike.

**The clock seats a card, the hand keeps it.** A day placement created without an
explicit position (`chronoOrder()`) lands just above the first card currently rendering
later than it — its clock, its daypart's midpoint, or the end of the day if it has
neither. After that the position is the user's: a drag writes `sort_order` and nothing
overrules it. Changing `due_time` or `daypart` re-seats every day appearance
(`reslotByClock()`), because stating a time *is* a statement about where it belongs.
`chronoOrder` scans in **rendered** order, not clock order — once hand and clock
disagree, picking neighbours out of clock order can hand `keyBetween` a backwards pair.

`order.timeline = 'clock'` restores the old strict behaviour: the clock outranks
`sort_order` at query time (`clockFirst`), and a drag on a timed card has nothing to
move. It is a view filter like the redundancy toggle — flipping back reveals the hand
order intact, because nothing was rewritten.

**Unfinished work rolls forward** (`lib/rollover.ts`). Once per calendar day, every
open item whose *latest* day placement is in the past moves onto today — top of the
column, longest-late first — and `item.overdue_since` records the earliest day it was
due (kept across repeated rolls). The card shows a red rail and a `late · 3d` chip.
Putting it on a different day, or re-dating it, clears `overdue_since`; reordering it
within today does not. It runs from `GET /api/state` (so a laptop that slept through
midnight catches up on focus) and from a 30s server-side day watcher that broadcasts an
SSE `day` event. `rollover.last` makes it once-a-day, so a card you deliberately drag
back onto a past day stays there. Test fixtures that use fixed past dates set
`rollover.last` to today in `beforeEach`.

**"Today" comes from the server** (`state.today`) and is re-read on every load. Calling
`isToday()` at render froze the highlight on whatever day the tab was opened.

**Two-level nesting cap**, enforced by database triggers *and* the API. A subtask may
not have subtasks, and a task with subtasks cannot become one. This matches what
TickTick can represent, so local structure and phone structure agree.

**Soft delete only.** `deleted_at` is set; the row stays. A `tombstone` row records it
for sync. Undo is therefore always possible.

## Settings that change behaviour

| key | values | note |
|---|---|---|
| `redundancy.day` / `redundancy.important` | `all` \| `latest` | independent per surface, **display only** |
| `completed.sink` | bool | ORDER BY clause, not a mutation |
| `order.timeline` | `hand` \| `clock` | `hand`: the clock only seats new cards. **display only** |
| `rollover.enabled` | bool (default true) | unfinished past items move onto today, marked late |
| `wontdo.show` | bool | **default true** — won't-do greys and sinks rather than vanishing |
| `parent.completes_children` | `ask` \| `always` \| `never` | |
| `show.*` | bool | per-attribute visibility |

## TickTick — UNVERIFIED, read before trusting

**Phase 0 never ran.** There were no credentials, so every wire-level assumption in
`server/ticktick/adapter.ts` is marked `ASSUMPTION` with the spike question that settles
it. Run `node spikes/ticktick-spike.mjs` first and reconcile.

What is already known from the brief and from a previous project of Hritish's
(`~/Documents/cs/agents/anti-notion`, V1-only):

- **V1 cannot see the Inbox** and its tag support is inconsistent. That is why the
  adapter targets V2 exclusively.
- **There are no webhooks.** All inbound sync is polling.
- Auth is the `t` session cookie, from `POST /api/v2/user/signon` or pasted from a
  logged-in browser. An `x-device` header is required.

Field mapping (Eisenhower ↔ priority) is explicit in `adapter.ts` and round-trips:

| local | TickTick `priority` |
|---|---|
| urgent + important | 5 |
| important | 3 |
| urgent | 1 |
| neither | 0 |

| local `status` | TickTick `status` |
|---|---|
| `open` | 0 |
| `done` | 2 |
| `wont_do` | **-1** (assumed; spike Q6 confirms) |

Notes push as Markdown via `lib/notes.ts`. **Images do not round-trip** — they stay in
`~/.config/teauxdeaux/images/` and the pushed body carries a visible placeholder plus a
footer saying how many were left behind. Never drop content silently.

While `[ticktick] enabled = false`, `enqueue()` is a no-op. An inert app must not
accumulate a queue of work it can never do.

## Quick capture

Two stages, and **stage 1 never waits for stage 2**.

- Stage 1 (`shared/parse.ts`) is pure, dependency-free, sub-millisecond, and shared
  verbatim by the browser and `/api/ingest`. It runs on every keystroke.
- Stage 2 (`server/ai/provider.ts`) fills only what stage 1 left blank. Pressing enter
  before it returns must work — the UI aborts the request and commits stage 1. A `null`
  provider is a fully supported configuration.

`/api/ingest` is the single endpoint behind ⌘K, Raycast, Shortcuts and the shell. Do not
add a client-specific route.

## Skins

`data-skin="notebook"` on the root is a second skin, **orthogonal to `data-theme`**.
It is mostly token overrides (`--bw`, `--lift`, `--display`, `--tex-ink`, `--pri-unit`,
the palette),
so components need no skin branches. The explicit rules at the bottom of `app.css` use
`!important` on purpose: Svelte's hash class makes component selectors tie with anything
a skin layer can write, and ties resolve by stylesheet order. Do not try to win those on
specificity — the first attempt did, and lost every one.

## Colours

Card background precedence: the item's own `bg_color` → the colour of the list it is
filed in (newest filed list wins) → red if `important.red` is on and it is important →
plain surface. A **category's** colour tints its tab and its All-view badge only, never
cards: lists already tint those, and two levels of tint leaves no signal.

`bg_color` and `checkbox_color` store **token names** (`amber`, `sky`, …), never hex.
Each name resolves to a light value and a dark value in `app.css`, so a card is legible
in both themes. Storing hex was the worst bug of the first pass: a pastel plus dark-mode
white text gave 1.1:1 contrast. Migration `002` converts any legacy hex.

## Performance rules

- **No `setInterval` in the browser.** Server-sent events push; the client also
  refreshes on window focus. Verified: 0.06% idle CPU, zero app-scheduled animation
  frames over 30s.
- **No accumulating timers for elapsed time.** `time_entry` rows carry timestamps;
  elapsed is computed at render.
- **No `setTimeout` per reminder.** The server polls the `reminder` table every 30s, so
  reminders survive restarts and machine sleep.
- Sync polling is server-side and pauses when no tab is connected (`clientCount() === 0`).
- The editor is dynamically imported so it stays out of the initial bundle
  (72.9 KB gz initial, 95 KB gz editor loaded with the detail popup).

## Testing

`bun test` — 176 tests. The placement and parse suites are load-bearing: every drag
behaviour in the app falls out of them. `node scripts/verify2.mjs <outdir>` drives a real
browser and asserts 21 interaction behaviours, `verify3.mjs` a further 33, and `verify4.mjs` 52 more
(Important round-tripping, the All view and its sorts, list reordering and deletion,
the drag bin, parsing inside the tag field) (inline rename vs open, copy/move
drag semantics, won't-do, tag picker, emoji picker, list moves, the divider, infinite
scroll, theme). `node scripts/perf.mjs` checks the budget; `scripts/shots.mjs` takes
screenshots.

## Conventions

- TypeScript everywhere, `.ts` extensions in imports (Bun resolves them).
- No state management library. Svelte 5 runes plus `store.svelte.ts`.
- Ask before adding a dependency.
- Comments explain *why*, never *what*.
