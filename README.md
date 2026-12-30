# teauxdeaux

A local-first daily planning surface. A TeuxDeux-shaped timeline with real categories,
lists, subtasks, notes and quick capture — and, once credentials exist, TickTick sync so
dated things reach your phone.

One user, one machine, one pinned tab.

![the board](docs/board.png)

## Run it

```bash
bun install
bun run build
bun run start          # → http://localhost:4321
```

Development is two processes:

```bash
bun run dev:api        # :4321  API, SQLite, sync, reminders
bun run dev:ui         # :5173  vite, proxies /api
```

First run writes `~/.config/teauxdeaux/config.toml` and prints an ingest secret.

## Where things live

| | |
|---|---|
| `~/.config/teauxdeaux/data.db` | everything, SQLite + WAL |
| `~/.config/teauxdeaux/config.toml` | keys, AI provider, TickTick, ingest secret |
| `~/.config/teauxdeaux/images/` | pasted note images, never uploaded anywhere |
| `~/.config/teauxdeaux/logs/` | rotating sync and AI debug logs |

## The shape of it

Two halves, split by a divider you can drag. **Inbox** top-left beside the days;
**Important** bottom-left beside the categories. The timeline scrolls indefinitely both
ways.

Click a card's **title** to rename it in place; click **anywhere else** to open it. Hover
for inline tag / won't-do / more. Drag to move — within a kind of container it moves,
across kinds it copies. Drag anything onto the bin that appears to delete it.

`⌘K` capture · `t` today · `[` `]` scroll · `d` theme · `n` notebook skin · `c` compact ·
`w` won't-do · `,` settings · `↵` open · `⇧↵` subtask · `⌘⌫` delete

## Documentation

| | |
|---|---|
| [`docs/SPEC.md`](docs/SPEC.md) | **every feature and behaviour**, precisely enough to rebuild from |
| [`docs/DATA-MODEL.md`](docs/DATA-MODEL.md) | schema, the display predicate, invariants |
| [`docs/API.md`](docs/API.md) | the HTTP API |
| [`DESIGN.md`](DESIGN.md) | palette, type, motion, the visual system |
| [`DECISIONS.md`](DECISIONS.md) | one paragraph per non-obvious choice, and why |
| [`docs/V1-NOTES.md`](docs/V1-NOTES.md) | v1: conventions and the rules that must not be broken |

## State of play

Built and verified: Inbox and Important, an indefinitely scrolling timeline, three task
states plus soft delete, drag with copy/move semantics, subtasks, categories and lists
with emoji and colour, inline everything, detail popup, notes editor, reminders, ⌘K with
both parse stages, `/api/ingest` + Raycast, light and dark themes, a **notebook skin**
for when the board is too loud, and compact mode.

The AI pass is wired and working but **off** — the local parse handles what you type,
instantly and for free. Set `provider = "openai-compatible"` in the config to enable it.

**Not verified: TickTick.** Phase 0 could not run without credentials. Start at
[`spikes/README.md`](spikes/README.md).

Not built, deliberately: Eisenhower, Kanban, Stats. They are Phase 2; the schema already
carries the fields they need.

## Tests

```bash
bun test                          # 122 unit tests
node scripts/verify2.mjs /tmp/s   # 21 browser interaction checks
node scripts/verify3.mjs /tmp/s   # 23 more
node scripts/perf.mjs             # the performance budget
```
