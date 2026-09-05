# teauxdeaux — conventions and hard-won facts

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

1. **A drag never destroys a placement.** `place()` inserts, or re-stamps an existing
   row in the same container. It never deletes. Dragging out of a sublist onto Tuesday
   leaves the sublist membership intact — the item now exists in both.
2. **The redundancy toggle is a view filter, never a mutation.** `visiblePlacements()`
   applies it at query time. If you ever find yourself deleting a placement to satisfy
   a setting, you have implemented it wrong. Flipping the setting back restores every
   hidden appearance exactly, because nothing was destroyed.
3. **Ranking happens before container filtering.** In `visiblePlacements`, `ROW_NUMBER()`
   partitions over *all* placements of that `container_type`, and only then is the
   container filter applied. Filtering first would promote a stale in-window appearance
   when the newest one lives outside the visible date range. There is a test for this.

`sort_order` is a **fractional index string** (`fractional-indexing`), not the REAL the
brief sketched. Strings never exhaust precision, so a drop is permanently one row
update and a list is never reindexed.

**A day placement is the due date.** `place()` calls `syncDueDate()`, which resolves
`item.due_date` from the most recent `day` placement (or clears it when the last one is
removed). Without this, dragging something onto Tuesday would never reach the phone —
which is the entire reason sync exists.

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
| `wontdo.show` | bool | won't-do is hidden from the timeline by default |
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

`bun test` — 89 tests. The placement and parse suites are load-bearing: every drag
behaviour in the app falls out of them. `node scripts/verify.mjs <outdir>` drives a real
browser and asserts copy-semantics, the redundancy round trip, header alignment and
dark-mode contrast. `node scripts/perf.mjs` checks the budget.

## Conventions

- TypeScript everywhere, `.ts` extensions in imports (Bun resolves them).
- No state management library. Svelte 5 runes plus `store.svelte.ts`.
- Ask before adding a dependency.
- Comments explain *why*, never *what*.
