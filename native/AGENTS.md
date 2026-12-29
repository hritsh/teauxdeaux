# bedroq (native)

Read `PICKUP.md` first, then only what the task needs: `README.md` (how it works, where data is), `REQUESTS.md` (what was asked, what is still unproven).

## Rules
- Readable and useful first, Pebble look second. Idle must cost nothing: no polling, no timers left running.
- The name is one constant, `APP` in `core/src/lib.rs`. Internal ids, the data folder and the TickTick list keep the old name.
- The repo is public. Screenshots, tests and docs use made-up data. No blog name, no tokens, no real notes.
- Never open the live data folder or the vault to test. Set `TDX_DIR` to a copy or a made-up folder.
- Anything an agent can read goes through `Vault::hidden`. The Vault view's contents go nowhere.
- A choice made by hand is never changed by a machine. Everything a person does can be undone.

## Working on it
- Drive it instead of guessing: see Build in the README. `BEDROQ_HELPER=/usr/bin/false` avoids Touch ID prompts.
- New command: one row in `app/src/keys.rs`, one arm in a `run*` function. It then appears in ⌘K, Settings and ⌘-hints.
- `impl Tdx` is split over files, so method names must be unique across `app/src`.
- Helpers that return `impl IntoElement` need `+ use<>`.
- `bundle.sh install` restarts the app the person is using. Data survives, but ask or wait if they are typing.

## When done
Update the row in `REQUESTS.md` with how it was seen working, `CHANGELOG.md` if a person would notice, `README.md` if behaviour changed, and replace `PICKUP.md`.
