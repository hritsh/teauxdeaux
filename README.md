# teauxdeaux

a daily planner that runs on my own machine. i liked [teuxdeux](https://teuxdeux.com)'s layout but wanted lists, subtasks and notes in it, so this has a timeline of days on top, categories underneath, and you drag things between them.

everything sits in one sqlite file. it's made for one person on one machine.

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
for inline tag / won't-do / more. Drag to move, within a kind of container it moves,
across kinds it copies. Drag anything onto the bin that appears to delete it.

`⌘K` capture · `t` today · `[` `]` scroll · `d` theme · `n` notebook skin · `c` compact ·
`w` won't-do · `,` settings · `↵` open · `⇧↵` subtask · `⌘⌫` delete

## Tests

```bash
bun test                          # 122 unit tests
node scripts/verify2.mjs /tmp/s   # 21 browser interaction checks
node scripts/verify3.mjs /tmp/s   # 23 more
node scripts/perf.mjs             # the performance budget
```
