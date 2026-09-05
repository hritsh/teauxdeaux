# Capture integrations

Every capture path — ⌘K, Raycast, Shortcuts, the shell — goes through the single
`POST /api/ingest` endpoint and runs the identical two-stage parse. There is no
per-client route, and adding a new client never means touching the server.

```
POST /api/ingest
  x-teauxdeaux-secret: <secret from ~/.config/teauxdeaux/config.toml>
  { "text": "Call the bank tomorrow at 4pm #finance !urgent",
    "source": "raycast",       // free-form, for the logs
    "ai": true }               // false to skip the model and use the local parse only
→ 201 { id, title, due_date, due_time, daypart, is_urgent, is_important, placements, … }
```

- `raycast/` — Script Command plus setup notes.
- `shell/` — a `td` function for zsh.
- **Shortcuts** — a "Get Contents of URL" action pointed at the same endpoint: method
  POST, one header `x-teauxdeaux-secret`, JSON body `{"text": <Shortcut Input>,
  "source": "shortcuts"}`. That is the whole recipe; it falls out of the endpoint free.

Items created with a due date sync to TickTick on the next queue drain, so they appear
on the phone.
