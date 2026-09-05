# teauxdeaux

A local-first daily planning surface. TeuxDeux-shaped timeline, real categories and
sublists, subtasks, notes, quick capture, and (once credentials exist) TickTick sync so
dated things show up on the phone.

One user, one machine, one pinned tab.

## Run it

```bash
bun install
bun run build
bun run start          # http://localhost:4321
```

Development, two processes:

```bash
bun run dev:api        # :4321  — API, SQLite, sync, reminders
bun run dev:ui         # :5173  — vite, proxies /api
```

First run writes `~/.config/teauxdeaux/config.toml` and prints an ingest secret.

## Where things are

| | |
|---|---|
| `~/.config/teauxdeaux/data.db` | everything, SQLite + WAL |
| `~/.config/teauxdeaux/config.toml` | keys, provider, TickTick, ingest secret |
| `~/.config/teauxdeaux/images/` | pasted note images, never uploaded anywhere |
| `~/.config/teauxdeaux/logs/` | rotating sync + AI debug logs |

## Keyboard

`⌘K` capture · `t` today · `[` `]` shift the range · `w` toggle won't-do · `,` settings
· `↵` open · `⇧↵` subtask · `⌘⌫` delete · double-click empty space to add

## State of play

Built and verified: timeline, Important, three task states plus soft delete, drag with
copy semantics, subtasks, categories and sublists, detail popup, notes editor, ⌘K with
both parse stages, `/api/ingest` + Raycast, reminders (server scheduler, macOS
notification, browser notification).

**Not verified: TickTick.** Phase 0 could not run without credentials. See
`spikes/README.md`, then `DECISIONS.md`.

Not built, deliberately: Eisenhower, Kanban, Stats. They are Phase 2, and the schema
already carries the fields they need.

## Docs

- `DESIGN.md` — palette, type, the one bold move, timeline wireframe
- `CLAUDE.md` — conventions, the data model's three load-bearing rules, TickTick mapping
- `DECISIONS.md` — why the non-obvious things are the way they are
