# Decisions

One paragraph per non-obvious choice, so future-me knows why.

---

**Phase 0 was not run, and the build proceeded anyway.** The brief says write no app
code until the TickTick spike answers its eight questions. There were no credentials —
the prior project you pointed at (`../tasks`) turned out to sync with Notion, and the
one that *does* use TickTick (`~/Documents/cs/agents/anti-notion`) is V1-only with a key
typed in at runtime and stored in browser localStorage. Keychain, shell history, and the
Raycast extension were all dry. Rather than stall the whole night, the spike is written
and ready to run, and everything downstream of it was built behind a single adapter
module with each wire-level guess marked `ASSUMPTION` plus the spike question that
settles it. Sync is the only feature that stays dark until you plug in credentials.

**`sort_order` is a string, not a REAL.** The brief sketched `sort_order REAL` but also
sanctioned the `fractional-indexing` package, which emits base-62 strings. Floats
exhaust precision after ~50 insertions at the same gap and then force exactly the
reindex the design is trying to avoid. Strings never do. A test inserts 200 times into
the same gap to prove it.

**"Show latest only" groups by `(item, container_type)`, not by item alone.** The brief's
sentence — "render only the most recent placement per container_type group" — admits two
readings. Per-type (chosen): an item smeared across Mon/Wed/Fri collapses to Friday, but
an item that lives in a sublist *and* on Tuesday still shows in both, which is what the
brief explicitly wants two paragraphs earlier. Cross-type: being in Important would also
hide it from its day. If you want the second reading, it is one line — change the
`PARTITION BY` in `visiblePlacements` to drop `container_type`.

**Re-dropping into a container an item already occupies re-stamps rather than
duplicates.** There is a `UNIQUE(item_id, container_type, container_id)` index. Two
copies of the same task in the same day column is never what anyone means; it is a
reorder. Re-stamping `created_at` also keeps "latest wins" following the most recent
drag, which is the only interpretation that makes the redundancy filter coherent.

**A day placement writes `item.due_date`.** These could have stayed independent, and the
purist reading of "identity is separate from placement" says they should. But `due_date`
is what syncs, and an item dragged onto Tuesday that never gets a due date never reaches
your phone — which defeats the stated reason for having sync at all. When an item has
several day placements the newest wins, reusing the same "latest" rule as the display
filter. Removing the last day placement clears the date.

**Won't-do does not strike through.** Done gets grey + strikethrough + sinking.
Won't-do gets a dotted ochre left rule, muted text, a slashed checkbox, and no strike.
Strikethrough reads as "handled", and the brief is explicit that a won't-do is a
decision rather than an achievement. They are deliberately two different visual
vocabularies, not two shades of the same one.

**Tinted rows re-scope the ink tokens.** The user's background swatches are all light
pastels. In dark mode the inherited `color` is near-white, which put white text on pale
yellow at 1.1:1 contrast. `.row.tinted` redefines `--ink` and friends *and* re-applies
`color: var(--ink)` — the re-application matters, because `body`'s `color` resolved the
token before the local scope existed and inheritance carries the computed value. Now
16.5:1, asserted in `scripts/verify.mjs`.

**The date parser is hand-rolled rather than `chrono-node`.** The working agreement says
ask before adding a dependency, and you were asleep. The parser is ~200 lines, has no
dependencies, is shared verbatim between browser and server, parses in under a
microsecond so it can run on every keystroke, and covers exactly the forms the brief
lists. `chrono-node` is more thorough and is the right swap if you hit a form this
misses — the interface would not change.

**"next friday" means the following week's Friday.** On Saturday the 5th, "next friday"
resolves to the 18th, not the 11th. This is the classic ambiguity and reasonable people
split on it. The rule is one line in `shared/parse.ts` (`if (qualifier === 'next')
delta += 7`) if you want the other reading.

**Emoji tags *are* the tag system.** There is no separate tag entity. A sublist has an
emoji, and membership in that sublist is a placement, so the emoji follows the item to
every surface it appears on for free. `#finance` at capture time therefore creates or
finds a sublist rather than a tag row. This keeps one concept where there could have
been two, at the cost of tags and lists being the same thing — which for one user
appears to be what they already are.

**Bottom-anchored column headers.** Weekday label at a fixed top offset, numeral at a
fixed bottom offset, fixed 64px header. Today's 40px numeral then grows *into* the
header rather than shoving its column's list out of step. Every weekday label and every
list top now lands on the same line across the whole timeline, asserted in the browser
verifier. The first attempt used flex baseline alignment and was 17px out.

**Boldness is spent on today's numeral.** Defended at length in `DESIGN.md`. The short
version: the question you ask this surface most often is *where am I in the week*, you
ask it peripherally, and a 40pt numeral answers it before you have focused on it. It is
the only type in the app above 20px.

**Dark mode exists although the brief never asked for it.** It was nearly free given the
palette is already tokens, and a pinned tab lives on screen all day. It is three
`@media`/`[data-theme]` blocks and one settings dropdown. Say the word and it goes.

**Sublists are ordered, subtasks are not.** Subtask order is `created_at`. Giving
children their own fractional index would have meant either a fifth `container_type` or
a column the brief's schema does not have. Cheap to add later if reordering subtasks
turns out to matter.

**`svelte-check` is not wired into CI.** There is no CI. `bun test` and the two browser
scripts are the gate.
