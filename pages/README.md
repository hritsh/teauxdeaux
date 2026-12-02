# The pages build

The `pages` branch runs teauxdeaux on GitHub Pages with no Bun server. It ships
the same SvelteKit UI and the same `server/` code as `main`.

## How it works

`pages/sw.ts` is a service worker that serves the real `server/api/router.ts`.
The UI's `fetch('/api/...')`, `EventSource('/api/events')` and
`<img src="/images/...">` requests land there instead of on Bun. The UI is unchanged.

- **SQLite**: `sql.js`, with a small `bun:sqlite` shim (`shims/bun-sqlite.ts`).
  Every query in `server/` runs as written. After each write, the whole database is
  exported to IndexedDB *before* the response goes out, because the browser may
  stop a service worker at any moment.
- **Node built-ins**: `shims/fs.ts` and `shims/node.ts`, aliased in
  `vite.sw.config.ts`. Migrations are bundled with `import.meta.glob`, and
  `db/index.ts` still finds them through `readdirSync`.
- **Images**: kept in the Cache API (`teauxdeaux-images`).
- **Boot**: `register.js` holds SvelteKit's boot script until the worker controls
  the page. Otherwise the first `GET /api/state` would reach GitHub and get a 404.
  `build.ts` fails if it can't find that boot script to patch.

## What does not work here

- **TickTick sync and AI enrichment**: these need secrets and cross-origin calls, so
  they stay off. With no config file, `loadConfig()` uses the defaults.
- **Reminders**: these depend on a server-side poll.
- **`/api/ingest`** (Raycast, Shortcuts): nothing outside the browser can reach it.
- **Link unfurling**: CORS blocks most sites, so links fall back to plain cards.

Data lives in this browser, for this origin only. Clearing site data deletes it.

## Keeping up with main

    git switch pages && git merge main && git push

Pushing to `pages` builds and deploys (`.github/workflows/pages.yml`). The branch
adds new files and changes only one line in `svelte.config.js` (`paths.base`),
plus `package.json` and `bun.lock`. Merges from `main` should be clean. If a new
migration or a new `node:`/`Bun.` call in `server/` breaks the worker, fix it with
a shim here, not by editing `server/`.

## Local check

    bun run build:pages
    # serve the PARENT of build/ so the app sits under /teauxdeaux/, as on Pages
    mkdir -p /tmp/site && ln -sfn "$PWD/build" /tmp/site/teauxdeaux
    python3 -m http.server -d /tmp/site 8765   # → http://localhost:8765/teauxdeaux/
