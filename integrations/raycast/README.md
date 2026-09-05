# Raycast

`teauxdeaux-add.sh` is a Raycast Script Command. Raycast runs on the same machine as
the server, so it is a plain curl against localhost — there is no Raycast-specific
route on the server, just the one `/api/ingest` endpoint that ⌘K and every other
capture path also use.

**Setup.** Copy the script into your Raycast scripts directory (Raycast → Extensions →
Scripts → Add Script Directory), then either paste your ingest secret into `SECRET=` or
export `TEAUXDEAUX_SECRET` in the environment Raycast inherits. The secret is generated
on first run and printed to the server console; it also lives in
`~/.config/teauxdeaux/config.toml` under `[ingest]`. Assign it a hotkey and you have
capture from anywhere on the machine.

Off-network capture from a phone is out of scope. If you want it later, put a Tailscale
or Cloudflare tunnel in front of the same endpoint — no code change.
