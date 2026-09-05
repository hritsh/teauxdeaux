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

`⌘K` capture · `t` today · `[` `]` scroll · `d` theme · `w` won't-do filter · `,` settings
· `↵` open · `⇧↵` subtask · `⌘⌫` delete · double-click empty space to add

Click a card's **title** to rename it in place; click **anywhere else** on the card to
open it. Hover a card for its inline tag / won't-do / more controls. Drag the divider
to resize the halves.

## State of play

Built and verified: the Inbox and Important columns, an indefinitely scrolling
timeline, three task states plus soft delete, drag that copies across kinds of container
and moves within one, subtasks, categories and sublists with an emoji picker, inline
rename and inline tagging, detail popup, notes editor, reminder management, ⌘K with both
parse stages, `/api/ingest` + Raycast, light and dark themes.

The AI pass is wired and working but **switched off** — the local parse handles what you
type, instantly and for free. Set `provider = "openai-compatible"` in the config to
enable it.

**Not verified: TickTick.** Phase 0 could not run without credentials. See
`spikes/README.md`, then `DECISIONS.md`.

Not built, deliberately: Eisenhower, Kanban, Stats. They are Phase 2, and the schema
already carries the fields they need.

## Docs

- `DESIGN.md` — palette, type, the one bold move, timeline wireframe
- `CLAUDE.md` — conventions, the data model's three load-bearing rules, TickTick mapping
- `DECISIONS.md` — why the non-obvious things are the way they are
