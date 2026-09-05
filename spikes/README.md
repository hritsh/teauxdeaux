# Phase 0 spike — throwaway

Answers the 8 TickTick questions in `BRIEF.md` before any app code is written.

```
cp .env.example .env && $EDITOR .env
node ticktick-spike.mjs                # all probes, cleans up after itself
node ticktick-spike.mjs --keep         # leave the [SPIKE] tasks in the Inbox
node ticktick-spike.mjs --latency 300  # then watch 5 min for a change made on mobile
```

Creates a handful of tasks titled `[SPIKE] …` in the Inbox and deletes them at the
end unless `--keep`. Writes a request log to `findings.json`.

Runs on the installed Node 22 — no dependencies, no bun needed yet.
