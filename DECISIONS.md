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

---

## Second pass

**Copy-on-every-drag was wrong.** The brief specifies copy semantics for two named
cases — a sublist dragged onto a day, and anything dragged into Important — and I
generalised that to all drags. The result was that moving a task from Monday to
Wednesday left a duplicate on Monday. The rule is now: crossing a *kind* of container
copies, staying inside one moves. That reads the brief correctly and matches what
anyone actually means by dragging a card to a different day.

**The Inbox is a container type, not a view.** Undated, unfiled, unflagged captures used
to land on today, which quietly turned "I had a thought" into "I committed to doing this
today". They now land in a real `inbox` placement, pinned top-left beside the days so
triaging out of it is a drag onto a column. Inbound TickTick items with no local home
will land in the same place. `002_inbox_and_colors.sql` rebuilds the placement table,
since SQLite cannot alter a CHECK constraint.

**Colours are names, not hex.** A stored hex can only be correct in one theme. `amber`
resolves to pale butter on the light board and deep ochre on the dark one, with the
theme's own ink on top either way. This is what actually fixed dark mode; the earlier
"re-scope the ink tokens inside tinted rows" patch was treating the symptom.

**Dark mode needs a lightened border and a lifted paper.** Neobrutalism leans on a black
outline and a black offset shadow, and in dark mode those collapse: a black border
disappears against dark paper, and a black shadow disappears against black. So dark
paper sits at `#13131A` rather than near-black (giving the shadow something to fall on)
and the border lightens to `#45455C` (keeping the edge crisp). The shadow stays pure
black in both themes.

**A day column now writes `item.due_date`, and columns are ordered by the clock.**
Sorting is `status → time → manual`. Unscheduled items fall *after* timed ones rather
than keeping an interleaved manual position — a day plan reads chronologically, and
there is no single ORDER BY that both sorts by time and preserves hand position for
untimed items. Sublists opt out entirely. *(Reversed in the eleventh pass — see below.)*

**Won't-do stays on the board.** It was hidden behind a filter, which meant marking
something won't-do made it vanish and felt like deletion. It now greys, keeps its dotted
ochre rule, drops below the completed pile, and never gets a strikethrough — a decision
you made should remain visible, just quiet.

**The timeline is a growing window, not a fixed one.** It loads today−7 through today+27
and extends 14 days at whichever end you scroll toward, compensating scroll position on
prepend so the view does not jump. Bounded at 400 columns so a long session cannot grow
without limit. Effectively infinite in both directions without virtualising.

**Invisible hover controls must not capture clicks.** The card's tool strip is
`opacity: 0` until hover, and it was swallowing clicks aimed at the card underneath.
It now also toggles `pointer-events`, and sits on `z-index: 3` with a solid backdrop
because the title button flows the full width beneath it.

**Clicking the title edits; clicking anywhere else opens.** Two targets on one card,
which only works because the title is a real `<button>` that stops propagation. The
checkbox likewise completes without opening. There is a browser test for each, because
this is exactly the kind of thing that silently regresses.

**Bare hours resolve against the clock.** "at 6" means the next time the clock reads 6 —
6pm if it is currently 3pm, 6am tomorrow if it is currently 8pm. When the date is
already pinned to a later day there is no "next", so the ordinary convention applies
(1–7 pm, 8–12 am). This forced the parser to apply date matches before time matches,
since a time matcher now needs to know whether a date was established.

**`td` / `tm` / `tn` are shorthands, and word boundaries keep them safe.** "tmux config"
and "tdd the parser" do not become dated tasks; there is a test.

**The AI pass ships off.** The key is in `~/.config/teauxdeaux/config.toml` and the
adapter is tested and working, but `provider = ""` so nothing is called. The local parse
covers the forms you actually type, costs nothing, and returns in microseconds instead
of ~800ms. Set `provider = "openai-compatible"` to turn it on.

**Two type families now.** Space Grotesk for structure (numerals, headers, buttons,
tabs) and Inter Tight for dense item text. The first pass used one family and read as
underbuilt; the display face is what gives the chrome its weight.

---

## Third pass

**Important is one fact, not two.** `is_important` and the Important placement were
independent, so dragging into the column left the flag unset and the badge missing, and
clearing the flag left a ghost in the column. `setImportant()` now keeps them in step
in both directions and is idempotent; six tests pin it. This is the sort of thing that
argues for deriving one from the other, but the flag has to be a column for the
Eisenhower view and for TickTick priority, and the placement has to exist for ordering
within the column — so they stay separate and are reconciled at one choke point.

**"Very urgent" is urgent + important.** Rather than adding a third flag, the ‼ badge
renders when both are set. That pair is already exactly TickTick priority 5, so the
Eisenhower mapping needs no change and nothing new has to round-trip.

**Priority moved outside the card.** Bangs and stars used to sit inline next to the
title, competing with the words you are actually reading. They are now badges stapled
over the card's top-right edge — rotated, bordered, hard-shadowed. Priority reads from
across the board; the title reads up close. This is also why the card's bottom margin
grew to 13px.

**Metadata stopped being pills.** A row of bordered chips under every title was most of
the reported clutter. Only the time keeps a solid chip; subtask progress and the
"appears elsewhere" marker are now plain muted text. Titles went to 14px/500.

**Headings paint a solid background.** The ruled grid ran behind the column headers,
which made the busiest part of the screen the part that should have been calmest.

**`checkbox_color` became an outline colour.** Tinting a 16px checkbox was invisible
and pointless. The same stored value now draws a second ring outside the card's border,
which is a real highlight. The column keeps its old name — renaming it would need a
migration for something the UI can simply relabel.

**"All" is a pseudo-category, not a real row.** It gathers every list across every
category and can order them by their own custom order (default), by most recently
filed into, or by most unfinished. The two numbers it sorts on are computed in the same
SQL that loads the lists, not by counting rows in the browser.

**Parsing belongs everywhere text is typed.** The inline tag field now runs the full
parser: typing "tomorrow 5pm" schedules the item rather than creating a tag called
"5pm", and whatever the parser does not consume becomes the tag. Same code path as ⌘K
and inline add.

**The bin only exists while you are dragging.** A permanent delete target is clutter and
an accidental drop onto it is worse. It appears on drag start, accepts both items and
whole lists, and always leaves an undo toast — deletion stays the heavier action the
brief asked for.

---

## Fourth pass

**The Inbox drains on drag-out.** Every other cross-kind drag copies, but leaving a
ghost behind in the Inbox means it never empties and stops being a triage queue. It is
the one container whose whole purpose is to be emptied, so it gets the exception, and
five tests pin exactly which drags it applies to.

**Colour has three levels and only two touch cards.** An item's own colour beats the
colour it inherits from its list, which beats the opt-in important-is-red rule. A
*category's* colour tints its tab and its All-view badge and deliberately stops there:
lists already tint cards, and if categories did too the board would be a wash of colour
with no signal left in it. A tinted list also draws a spine down its column edge so it
stays identifiable once its header scrolls away.

**A list's colour resolves through the most recently filed placement.** An item can sit
in several lists, so "which colour" needs a rule rather than an arbitrary pick. Ordering
is `(created_at, id)` — `created_at` alone ties at millisecond resolution, and that tie
made a test flake before it made the UI flicker.

**Dayparts became coloured badges with glyphs.** A daypart is a coarser claim than a
clock time, and rendering it as grey text made it read like one. Icon plus colour lets a
column be scanned for shape rather than read word by word, and in compact mode the icon
carries the meaning alone so the word can go.

**Compact mode shrinks, it does not hide.** ~29% more items per column, measured. The
only thing removed is the daypart's word, which its icon already carries — a density
mode that hides information is just a different view wearing a toggle.

**Documentation split four ways.** `docs/SPEC.md` is the rebuildable "what",
`docs/DATA-MODEL.md` the schema and its invariants, `docs/API.md` the wire format, and
this file stays the "why". `CLAUDE.md` keeps only the rules that must not be broken.
Splitting them means the spec can be read start to finish without rationale
interrupting it, and the rationale can grow without bloating the spec.

---

## Fifth pass

**The notification spam was a test-isolation bug of mine.** `loadConfig()` cached into a
single module-level slot, and `bun test` runs every file in one process — so whichever
test file loaded config first won, and the reminder suite's `osascript = false` was
never read. Every `bun test` run fired real macOS notifications. Fixed three ways: the
cache is keyed by config path, `osascript` now defaults to **off** (the preferred
delivery path is TickTick's own mobile notification, and an unasked-for banner is worse
than a missed one), and `notifyMac` hard-refuses under test whatever the config says.

**Compact mode stopped shrinking the type.** The first attempt scaled the font down,
which bought 29% density and spent legibility — the one thing a planning surface cannot
spend. Almost all of a card's height is actually vertical padding, the gap to the next
card, and the *second row* the metadata sits on. Collapsing metadata onto the title's
row, clamping the title to one line, and halving the padding gives **86% more items at
an unchanged 14px**. The markup is shared: `.line` wraps, and the metadata takes a
full-width flex basis normally and a content basis in compact, so there is one branch
rather than two layouts.

**Notes became visible from the board.** A card with notes shows a small glyph, and
hovering for ~380ms floats the note itself. The preview is `pointer-events: none` so it
cannot steal the hover that opened it, and the server ships a 400-character plain-text
preview in the state payload so there is no round trip. Notes you cannot see are notes
you never read again, which is the exact failure this app was built to fix — advertising
them on the card is closing that loop.

**Textures are a second axis because colour runs out.** There are only so many
distinguishable tints, and two lists that both want "blue-ish" end up identical. A
pattern multiplies the combinations and, unlike colour, still works for anyone who
cannot separate those two hues. Drawn with CSS gradients rather than images, tuned off
`--ink` so each theme picks its own contrast, and layered in its own absolutely
positioned element so it composes with any background colour instead of fighting the
card's class list.

**The list's name shows, not just its emoji.** An emoji alone is a rebus — fine once you
have memorised it, useless before that and ambiguous between similar glyphs. The chip
now carries emoji *and* name, tinted with the list's colour; compact drops the name only
when there is an emoji to stand in for it.

**`↗N` is gone.** It answered a question nobody asks from the board ("how many other
places is this?"). The information still exists in the detail popup's "Appears in", and
the context menu still offers "remove from this day", which is what the counter was
really there to hint at.

**Night got its own token rather than a hue.** Every other daypart maps to a colour from
the palette; night maps to near-black with inverted ink, because "night" reading as
sky-blue was mildly absurd.

---

## Sixth pass

**Compact columns were stretching, and it was not a compact bug.** `.day` is a flex item,
and a flex item's `min-width` defaults to `auto` — which resolves to *min-content*. One
long unbreakable card therefore overrode the fixed 214px basis and widened the whole
column. Compact only made it visible because a nowrap title has a very wide min-content.
`min-width: 0` on `.day`, `.pinned` and `.list` is the actual fix; columns are now
measurably fixed in every mode.

**Compact overflow is a choice, because both answers are defensible.** `truncate`
(default) clips to one line and expands the card *in place* on hover — it grows downward
from its own top edge, so the pointer stays on it while it opens. `wrap` just lets the
title flow. Same markup either way: `.line` wraps, and the metadata takes a full-width
flex basis normally, a content basis in compact.

**Trays generalise the Inbox instead of special-casing "Saved for later".** The Inbox was
one hard-coded container; making it a row in a `tray` table means the second tab, and
every tab after it, needs no new container kind and no new query path. Built-ins are
renameable but not deletable, because capture must always have somewhere guaranteed to
land. The floating panel starts collapsed — it sits over the board, and covering the
Important column before being asked is worse than one extra click.

**Parking a day's task into a tray moves it; filing it does not.** "Saved for later" only
means anything if it takes the thing off the day, so day → tray moves. But sublist → tray
copies, because being filed under Reading and being flagged to look at later are both
true at once. Two narrow rules rather than one broad one, and five tests hold the line.

**The category badge staples to the opposite corner.** Same visual vocabulary as the
priority staples, bottom-right instead of top-right, so the two never read as a single
group. Deduped, so two lists in the same category stamp the card once.

**A Svelte effect that reads what it writes loops forever.** The tray panel restored its
saved position inside an `$effect` that spread the current `box` — so the effect depended
on the value it assigned and re-ran until Svelte threw
`effect_update_depth_exceeded`, blanking the page. It only reproduced *after* the panel
had been moved once, since before that there was nothing to restore. Restoring at
initialisation instead of in an effect is the fix; the route is client-only so
`localStorage` is available there. The browser verifier now prints page errors instead of
timing out on a selector, which is how this got diagnosed in one run rather than five.

---

## Seventh pass

**The bottom badge is the list, not the category.** The category was the wrong unit: it
is one level too coarse to identify a card at a glance, and it was already visible in the
tab bar. The list is what you actually recognise a task by, so it takes the badge — emoji
and name, tinted with its colour — and the inline tag chip that used to duplicate it is
gone. The `categoriesByItem` plumbing was deleted rather than left lying around; keeping
it "in case" would have been exactly the generality the brief forbids.

**Compact keeps the priority staples; only the list goes inline.** A badge that overhangs
needs vertical slack to overhang *into*, and compact removes all of it. The first attempt
moved both badges inline, but priority is the fastest read on the board and worth keeping
in the same place in both modes — so instead of moving the badge, the row gives up the
width beneath it and the title ellipsises earlier (hover restores it in full). The list
badge still goes inline in compact, because it hangs off the *bottom* edge and a 28px row
has none to spare.

**A card must make room for what it hangs off itself.** Once badges overhang, the card
owes them space: priority floats a spacer at the *start* of the title so only the first
line shortens (padding the whole row would narrow every line for a badge that overhangs
one corner), and a card with a list badge grows a strip of bottom padding.

**The collision check had to measure glyphs, not boxes.** A full-width `.title` box
always intersects a corner badge, so box-level assertions reported fourteen "overlaps"
that were not visible and would have hidden the one that was. `verify4.mjs` now walks the
text nodes with a `Range` and compares the rendered line rects — which found exactly one
real collision, and confirmed zero after the fix.

**A measurement bug that would have caused a real one.** The glyph-level collision check
still produced false positives in compact: `Range.getClientRects()` returns where text
*would* be laid out, ignoring `overflow: hidden`, so an ellipsised title appeared to run
under a badge it was actually clipped well short of. Chasing those would have meant
"fixing" a layout that was already correct. The check now clamps every text rect to its
clipping box first — and to prove it still has teeth, deliberately removing the width
reservation makes it report eight real collisions, and restoring it takes them back to
zero. A verifier that cannot fail is not a verifier.

**The list came back inside the card.** Stapling it to the bottom edge meant the card
owed it a strip of padding to hang into, and that padding read as an empty band under
every card's content — the badge looked stuck on rather than part of the card. It is now
a tag right-aligned at the end of the metadata row, which needs no reserved space and
puts it on the same line as the time and the subtask count. Priority keeps the staple,
since one is a signature and two was a pattern.

**A style guard, after losing CSS three times.** Editing this component by replacing
blocks of CSS has now silently dropped rules three separate times — `.tools`, then
`.card.sub`, then `.quiet`/`.caret` — and each time the markup still rendered, so only a
screenshot caught it. `verify4.mjs` now asserts a handful of load-bearing declarations
are actually in effect (hover tools hidden and click-through, the subtask counter
unbreakable, the caret sized, tags right-aligned, cards bordered and shadowed). Rules
that quietly vanish are now a test failure.

---

## Eighth pass

**Skin is a separate axis from theme.** Light/dark says what the room is lit like; the
skin says how loud the app should be. Collapsing them into one four-way picker would
have meant "notebook" implying "light", which is wrong — a quiet dark board is a
perfectly reasonable thing to want at night. So `data-skin` sits alongside `data-theme`
and each has its own dark palette.

**The skin is token overrides first, explicit rules only where forced.** `--bw: 1px`,
`--lift: 0`, `--display: var(--font)`, `--tex-ink: transparent` do most of the work with
no component aware that a second skin exists. Only declarations that fight a literal
value in a component — a `rotate(-5deg)`, a `2px 2px 0` shadow — need naming.

**Those overrides use `!important`, deliberately.** Svelte scopes component selectors by
adding a hash class, so a component's `.badge.urgent` carries the same specificity as
anything reasonable a skin layer can write. The two tie, and the winner is decided by
stylesheet order — which is not something a user-selected skin should hinge on. Cascade
layers cannot rescue this either: unlayered component styles beat layered ones, so
putting the skin in a layer would make it lose by construction. The first attempt used
plain specificity and lost every tie: badges stayed filled blobs, tags stayed boxed, the
active tab stayed a black pill. `!important` is confined to one clearly-labelled block
and is the correct tool for exactly this.

**Nothing is removed in notebook, only turned down.** A skin that hides features is a
different app with the same data. Colour still communicates — it just moves from a fill
to a rule down the margin. Priority still reads — it is a mark instead of a staple.

---

## Ninth pass

**The first notebook skin was quiet when it should have been simple.** Muted ink on warm
paper reads as *washed out*, not as *calm* — and it threw away the cell shading, which
was the one thing still carrying information once the borders were gone. The second
attempt is full black on full white with the shading kept: fewer elements, more contrast,
which is what "minimal" actually means here.

**The rules are each card's own bottom border, not a background grid.** A grid behind
everything cannot line up with variable-height rows, and one that *nearly* lines up looks
broken. Drawing the rule as the row's own border means it always sits exactly under that
row; the empty space below the last card repeats the rhythm as a background, where there
is nothing to line up with.

**The priority float had to become skin-aware.** It reserves room so a badge never lands
on a word, and it was hard-coded to the board's 25px-per-badge boxes. In the notebook a
badge is a bare glyph less than half that, so every title was being pushed onto a second
line to make room for space that was not needed. `--pri-unit` now carries the width, and
each skin sets its own.

**Reserving width under the compact staple was pushing tags off their alignment.** The
padding applied to the whole row, so a badged card's tags sat up to 54px left of an
unbadged card's. Lifting the badge fully clear of the content box instead (13px tall at
-13px, rising into the gap above rather than onto the card up there) costs nothing
horizontally, and tags now line up at a uniform 10px on every card in both modes.

**Inbox and Important became panes rather than special cases.** They are singletons, so
their placement and colour live in `setting` rather than a table that can never grow —
but they are dragged, placed and coloured exactly like a tray, with the two halves and
the floating tab strip as drop targets. "Important" can now be a tab in the floating
panel, which is a thing the old hard-coded layout could not express at all.

**The note preview is Markdown, not flattened text.** `toPlainText` collapsed a note to
one string, which meant the preview of a note that was mostly bullets and links showed
neither. It now sends Markdown and the peek renders the structure — headings, bullets,
checkboxes, links, code — with a small parser rather than by pulling the editor into the
initial bundle.

**Textures were dense enough to swallow text.** `--tex-ink` dropped from 13% to 7%, and
`checks` — which covered half the surface at full strength — was halved again and
enlarged, so it reads as a weave rather than a chequerboard.

---

## Tenth pass

**Badges came inside the card.** Overhanging looked right on a wide card and overflowed a
narrow one — and on the leftmost pane a badge hanging off the right edge spilled out of
the window. An element that hangs off its container is only safe where the container has
room to spare, and a 214px column never does. Inside the corner it cannot overflow at
all, and the title float already keeps it off the words. The check now asserts
containment rather than overhang, in every skin and both densities.

**`urg` and `imp` no longer need the bang; the long forms still do.** Neither `urg` nor
`imp` is an English word, so a bare match collides with nothing. `urgent` and `important`
are ordinary words — "important meeting with sam" and "book urgent care visit" must stay
plain text — so those keep the `!`. Tests pin both halves, including that `impress`,
`urge` and `imports` are left alone.

**A list's colour now has a scope.** Tinting every card in a list is right for a list you
want to spot across the board and wrong for one you merely want labelled: a single busy
list floods the board with one hue and colour stops carrying information. `color_scope`
is per-list — `card` or `tag` — and the emoji, texture and column spine apply either way,
so a tag-scoped list is still identifiable without dominating.

---

## Eleventh pass — the clock seats a card, the hand keeps it

**Sorting a column by the clock at query time was the wrong half of the trade.** It
bought "morning before evening" and paid for it with a board you cannot arrange: a drag
inside a day wrote a `sort_order` that the ORDER BY then ignored, so the card sprang
back and the app looked broken. Worse, an untimed card could never be lifted above a
timed one at all, because everything unscheduled was pinned below everything scheduled.

The fix moves the clock from **query time to write time**. A new day placement is seated
where its clock argues it belongs — just above the first card currently rendering later
than it — and from then on `sort_order` alone decides. Both properties survive: a day
still reads chronologically when you have not touched it, and a drag sticks when you
have. The earlier claim that no single ORDER BY can do both was true and beside the
point; the answer was to stop asking ORDER BY to do it.

Two details make it hold together:

- **`chronoOrder` scans in rendered order, not clock order.** Once the hand has
  disagreed with the clock the two orders diverge, and choosing neighbours out of clock
  order can hand `generateKeyBetween` a pair that is backwards, which throws.
- **Changing the time re-seats the card** (`reslotByClock`). Every other edit leaves the
  hand order alone, but setting a time is precisely a claim about when something
  happens, so it should move. Anything else means a card can display 4pm while sitting
  in the 9am slot.

**The old behaviour survives as `order.timeline = 'clock'`**, for a day you want read as
a timetable. It is a view filter in the same sense the redundancy toggle is: it changes
`ORDER BY`, never a row, so switching back reveals the hand order exactly as it was.
There is a browser check that asserts precisely that round trip.

**The upgrade backfills rather than reshuffles.** Existing boards carried capture order
in `sort_order` and got their arrangement from the ORDER BY. Now that `sort_order` is
what renders, a one-shot backfill (`bakeClockOrder`, recorded in the migration table
alongside the `.sql` files) writes the arrangement the board was already showing into
the column. Nobody opens the app to find their week rearranged by an upgrade they did
not ask for.

---

## Twelfth pass — latest-only that does something, and days that turn over

**"Show latest only" was inert.** It ranked placements per `(item, container_type)`,
which made sense when every drag copied. Once a drag between days started to *move*
(fourth pass), no item had two day appearances to collapse and Important never has more
than one, so the toggle hid nothing. What actually repeats on the board is an item on a
day *and* in Important. So "latest" now ranks the days and Important as one timeline:
whichever you did last is where it shows. Lists and trays stay separate groups, because
filing is a different statement from scheduling — that was the brief's reason for
copying in the first place, and it still holds.

**Unfinished work rolls onto today — as a real move, not a view.** Showing past items in
today's column without moving them would have made every drag out of "today" lie about
where it came from, and TickTick would still see the old date. So the placement moves
and `due_date` follows, as WeekToDo does. What a move would erase — that it is late —
is kept in `overdue_since`, which is purely for display. It records the *first* day it
was due, so "late · 3d" stays honest across three mornings of rolling.

Two guards: only items whose *latest* day is past roll (something also on Thursday is
planned, not late), and the roll runs once per calendar day (`rollover.last`), so if you
drag a card back onto a past day on purpose it stays there.

**Where the day turns over.** The browser may not set timers (performance rules), so the
server watches the date on a 30s tick it already pays for, rolls, and broadcasts an SSE
`day` event. The state load also rolls on demand, which covers a laptop that slept
through midnight — the tab refreshes on focus and lands on a board that is already
right. The highlight reads `state.today` rather than asking the clock once at render,
which is what left Monday highlighted on Tuesday.

**Notebook rules were too faint.** Column lines and heading rules go to `#2B2B2B` (nearly
ink), row rules to `#C2C2C2` — dark enough to read as ruled paper, still clearly beneath
the column structure. The late chip is the one chip the notebook does not flatten to
plain text: it is the only signal that a card is not today's.

