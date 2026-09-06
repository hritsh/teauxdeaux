# HTTP API

Everything is JSON over `http://localhost:4321`. No auth — the server binds localhost
and there is one user. The single exception is `/api/ingest`, which takes a shared
secret because other programs call it.

## State

### `GET /api/state?start=YYYY-MM-DD&days=N`
The whole board in one request. `days` is capped at 400.

```jsonc
{
  "settings":        { "redundancy.day": "all", … },
  "range":           { "start": "2026-08-29", "days": 35, "dates": ["2026-08-29", …] },
  "items":           { "<id>": { …item, "note_preview": "…" } },  // preview ≤ 400 chars
  "childrenByParent":{ "<parentId>": ["<childId>"] },
  "emojiByItem":     { "<id>": ["📕"] },              // from the lists it is filed in
  "listsByItem":     { "<id>": [{ "id", "name", "emoji", "color" }] },  // the tag chips
  "categoriesByItem":{ "<id>": [{ "id", "name", "color" }] },          // the bottom badge
  "listTextureByItem": { "<id>": "stripes" },
  "listColorByItem": { "<id>": "amber" },            // newest filed list wins
  "appearances":     { "<id>": [{ "type": "day", "id": "2026-09-07" }] },
  "hiddenPlacements":[12, 34],                       // hidden by the redundancy filter
  "trays":           [ { …column, "id", "name", "emoji", "built_in" } ],
  "important":       { … },
  "days":            [ { … }, … ],
  "categories":      [ { "id", "name", "color",
                         "sublists": [ { …column, "id", "name", "emoji", "color",
                                         "last_added_at", "open_count" } ] } ]
}
```

A `row` is `{ placementId, itemId, sortOrder }`.

## Items

| Method | Path | Body / notes |
|---|---|---|
| `POST` | `/api/items` | item fields, plus optional `containerType`, `containerId`, `beforeId`, `afterId`, `sublistId`, `remindAt` |
| `GET` | `/api/items/:id` | item + `children`, `placements`, `reminders` |
| `PATCH` | `/api/items/:id` | partial; `is_important` also adds/removes the Important placement |
| `POST` | `/api/items/:id/status` | `{ status, cascadeChildren? }` |
| `POST` | `/api/items/:id/subtask` | creates a child; **422** past two levels |
| `DELETE` | `/api/items/:id` | soft delete + tombstone |
| `POST` | `/api/items/:id/restore` | undo |

## Placements

| Method | Path | Body |
|---|---|---|
| `POST` | `/api/placements` | `{ itemId, containerType, containerId, beforeId?, afterId?, from? }` |
| `DELETE` | `/api/placements/:id` | remove one appearance |

`from: { containerType, containerId }` is what makes a drag a **move** rather than a
**copy** — see [`SPEC.md §1`](SPEC.md#the-three-rules). Omitting it always copies.

## Categories and lists

| Method | Path | Body |
|---|---|---|
| `GET` `POST` | `/api/categories` | `{ name }` |
| `PATCH` `DELETE` | `/api/categories/:id` | `{ name?, color? }` |
| `POST` | `/api/sublists` | `{ categoryId, name, emoji?, color? }` |
| `PATCH` | `/api/sublists/:id` | `{ name?, emoji?, color?, texture?, categoryId?, beforeId?, afterId?, restore? }` |
| `DELETE` | `/api/sublists/:id` | soft delete |

## Trays

| Method | Path | Body |
|---|---|---|
| `GET` `POST` | `/api/trays` | `{ name, emoji? }` |
| `PATCH` | `/api/trays/:id` | `{ name?, emoji?, beforeId?, afterId? }` |
| `DELETE` | `/api/trays/:id` | **422** for a built-in tray |

## Capture

| Method | Path | Body |
|---|---|---|
| `POST` | `/api/capture/commit` | `{ text, chips?, containerType?, containerId?, defaults? }` — stage 1 only, no model call |
| `POST` | `/api/capture/enrich` | `{ text }` → `{ chips, enabled }` — stage 2 only |
| `POST` | `/api/ingest` | `{ text, source?, ai? }` + `x-teauxdeaux-secret` header → the created item |

Splitting commit from enrich is what lets ⌘K render chips instantly and commit on Enter
without ever awaiting the model.

## Reminders

| Method | Path | Body |
|---|---|---|
| `GET` | `/api/reminders` | everything currently due |
| `POST` | `/api/reminders` | `{ itemId, fireAt }` |
| `PATCH` | `/api/reminders/:id` | `{ fireAt }` — a correction, not a snooze |
| `POST` | `/api/reminders/:id/snooze` | `{ fireAt }` — chains a new row |
| `POST` | `/api/reminders/:id/dismiss` | |
| `DELETE` | `/api/reminders/:id` | |

## Misc

| Method | Path | |
|---|---|---|
| `GET` `PATCH` | `/api/settings` | key–value |
| `POST` | `/api/images` | multipart `file` → `{ url: "/images/…" }`, stored locally |
| `GET` | `/api/unfurl?url=` | server-side metadata fetch for link cards; never errors to the user |
| `GET` | `/api/sync/status` | `{ configured, queued, lastError }` |
| `POST` | `/api/sync/probe` \| `/api/sync/now` | test the connection / drain the queue |
| `GET` | `/api/health` | `{ ok, clients, ai, sync }` |
| `GET` | `/api/events` | server-sent events: `{ type: "reminders" \| "sync", … }` |

`/api/events` is why the client needs no polling at all, and how the server knows
whether any tab is connected.
