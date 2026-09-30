# Data model

SQLite at `~/.config/teauxdeaux/data.db`, WAL mode, `synchronous = NORMAL`,
`foreign_keys = ON`. Migrations are numbered `.sql` files in
`server/db/migrations/`, applied once each and recorded in `migration`.

The load-bearing idea is in [`SPEC.md §1`](SPEC.md#1-core-model): **identity is separate
from placement**.

---

## `item` — what a thing *is*

| Column | Type | Notes |
|---|---|---|
| `id` | TEXT PK | sortable id: base36 time + random |
| `type` | TEXT | `task` \| `note` |
| `title` | TEXT | |
| `parent_id` | TEXT → item | subtasks; `NULL` = top level |
| `status` | TEXT | `open` \| `done` \| `wont_do` |
| `closed_at` | INTEGER | epoch ms |
| `notes_doc` | TEXT | ProseMirror doc, JSON |
| `due_date` | TEXT | `YYYY-MM-DD`, derived from the newest `day` placement |
| `daypart` | TEXT | `morning` \| `afternoon` \| `evening` \| `night` |
| `due_time` | TEXT | `HH:MM` |
| `remind_at` | INTEGER | mirrors the next live reminder; **not** the due date |
| `is_urgent`, `is_important` | INTEGER | drive Eisenhower and TickTick priority |
| `bg_color` | TEXT | colour **token name**, never hex |
| `texture` | TEXT | `stripes` \| `dots` \| `grid` \| `hatch` \| `checks` |
| `checkbox_color` | TEXT | legacy name — renders as the card's **outline** colour |
| `collapsed` | INTEGER | per-item, persisted |
| `created_at`, `updated_at` | INTEGER | |
| `deleted_at` | INTEGER | soft delete; **the row is never removed** |
| `ticktick_id`, `ticktick_project_id`, `ticktick_etag`, `sync_state` | | mirror state |

**Triggers enforce the two-level nesting cap** (`item_depth_insert`,
`item_depth_update`, `item_depth_promote`): a subtask may not have subtasks, and a task
with subtasks cannot become one. The API checks the same rule, so a bad write can never
corrupt the tree.

## `placement` — where it *appears*

| Column | Type | Notes |
|---|---|---|
| `id` | INTEGER PK AUTOINCREMENT | monotonic, so it breaks `created_at` ties |
| `item_id` | TEXT → item | ON DELETE CASCADE |
| `container_type` | TEXT | `day` \| `sublist` \| `important` \| `kanban` \| `inbox` |
| `container_id` | TEXT | date \| sublist id \| **tray id** \| `NULL` \| column name |
| `sort_order` | TEXT | **fractional index string**, not a float |
| `created_at` | INTEGER | drives "latest placement wins" |

```sql
UNIQUE (item_id, container_type, IFNULL(container_id, ''))
```

One appearance per container: re-dropping where an item already is re-stamps
`sort_order` and `created_at` instead of duplicating, which makes it a plain reorder and
keeps "latest wins" following the most recent drag.

`sort_order` is a base-62 string from `fractional-indexing`, **not** the `REAL` the
original brief sketched — floats exhaust precision after ~50 insertions at one gap and
then force exactly the reindex the design avoids. A test inserts 200 times at one gap.

### The display predicate

```sql
WITH ranked AS (
  SELECT p.*, ROW_NUMBER() OVER (
    PARTITION BY p.item_id, p.container_type
    ORDER BY p.created_at DESC, p.id DESC) AS rn
  FROM placement p                     -- NOT filtered by container yet
)
SELECT … FROM ranked r JOIN item i ON i.id = r.item_id
 WHERE r.container_type = ?
   AND i.deleted_at IS NULL
   AND (<container filter>)            -- applied AFTER ranking
   AND (:mode = 'all' OR r.rn = 1)   -- rn partitions by (item, SURFACE): day+important are one
 ORDER BY r.container_id, <status>, [<clock> only when order.timeline='clock'], r.sort_order
```

Ranking before filtering is the subtle part: filter first and an item whose newest
placement sits outside the visible window would wrongly promote its stale in-window one.

The clock is absent from that ORDER BY by default. It has already had its say at write
time: `chronoOrder()` seats a new day placement above the first card rendering later
than it, and `sort_order` alone renders from then on, so a drag is never overruled. Set
`order.timeline = 'clock'` and the clock rejoins the ORDER BY, outranking the hand.

## `category` / `sublist`

`category(id, name, color, sort_order, created_at, deleted_at)`
`sublist(id, category_id, name, emoji, color, color_scope, texture, sort_order, created_at, deleted_at)`

Both soft-delete. `sort_order` is a fractional index, so lists reorder with one row
write. A sublist **is** the tag concept — there is no separate tag table. `color_scope` decides how far its `color` reaches — `card` tints the items, `tag` colours
only their tag chip. Its `texture` flows down to every item filed in it; its `name` and `emoji` travel with those
items as a tag chip.

## `tray`

`(id, name, emoji, built_in, sort_order, created_at, deleted_at)`

Named holding tabs, addressed by `placement.container_type = 'inbox'` with
`container_id = <tray id>`. Generalising the old single hard-coded Inbox into a table
gives "Saved for later" and any further tab with **no new container kind and no new
query path**. `built_in` marks the two that ship: renameable, not deletable, because
capture has to have somewhere guaranteed to land.

## `reminder`

`(id, item_id, fire_at, fired_at, dismissed_at, snooze_of → reminder, created_at)`

Polled, never held as timers. `snooze_of` chains, so snooze history survives.
Partial index on `fire_at WHERE fired_at IS NULL`.

## `time_entry` — Phase 2

`(id, item_id, started_at, ended_at)`. Timestamps, never an accumulating counter, so
elapsed survives tab throttling and restarts at zero idle cost.

## `sync_queue` / `tombstone`

`sync_queue(id, item_id, op, payload, attempts, last_error, next_try_at, created_at)` —
drained with exponential backoff `[0, 5s, 30s, 2m, 10m, 30m]`. Nothing is enqueued
while sync is disabled.

`tombstone(id, item_id, ticktick_id, deleted_at)` — so a local delete can propagate.

## `setting` / `sync_meta` / `migration`

Plain key–value.

---

## Invariants worth testing against

1. A drag within one container kind removes the old placement; across kinds it does not.
   Dragging out of `inbox` always removes the inbox placement.
2. Reading under any redundancy mode never writes.
3. `item.due_date` always equals the newest `day` placement's `container_id`, or `NULL`.
4. `is_important` is true exactly when an `important` placement exists.
5. No item reachable from a capture path has zero placements.
6. No item has a grandchild.
7. `note_preview` is non-null exactly when `notes_doc` contains text, and never exceeds
   400 characters.
8. Dragging out of a tray leaves no tray placement; dragging a day into a tray leaves
   no placement for *that* day (and only that day).

## Overdue

`item.overdue_since TEXT` (migration `008`) — the first day an unfinished item was due,
set when `rollOver()` carries it onto today and kept across repeated rolls. Cleared when
the item is placed on a different day or its `due_date` is edited. Display only: the
placement and `due_date` already say where the item is now.
