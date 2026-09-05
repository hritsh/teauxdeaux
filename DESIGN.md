# Design plan — teauxdeaux

> Required by the brief before UI code. Written without a review round because the
> build ran overnight. **Everything here is a proposal; argue with any of it.**

## What this is

A daily planning surface. Dense, text-first, read at a glance dozens of times a day,
lived in for months. There is almost no imagery — type *is* the interface.

Explicitly not: a landing page, a dashboard, a "productivity product."

## Palette — 6 values

| Token | Hex | Role |
|---|---|---|
| `--paper` | `#FAFAFB` | The ground. Cool off-white, deliberately not cream. |
| `--surface` | `#FFFFFF` | Items sit *lighter* than the ground, never darker. |
| `--ink` | `#15171C` | Primary text. Near-black with a blue cast, not pure black. |
| `--ink-soft` | `#5A5F6B` | Weekday labels, metadata, secondary text. |
| `--rule` | `#E4E6EB` | Hairlines. **All structure is drawn with these.** |
| `--accent` | `#2B44FF` | Today, focus rings, selection. Nothing else. |

One semantic extra: `--wont` `#8A7A5C`, a muted ochre used *only* for won't-do marks.
Deliberately drab — a won't-do is a decision, not an achievement, and must not glow.

The chrome is otherwise achromatic. **Every saturated pixel in the app is user data** —
emoji tags, item background colors, checkbox colors — or the single accent.

## Type

**Inter Tight**, one family, three weights (400/500/600). Inter's narrower sibling: same
legibility engineering at 12–14px, ~5% narrower so more words survive in a 200px column,
and it doesn't read as default-Inter. `font-variant-numeric: tabular-nums` on all dates.

| Role | Size / weight |
|---|---|
| Today's day numeral | 40px / 600 / -0.03em |
| Other day numerals | 17px / 500 |
| Weekday label | 11px / 500, `--ink-soft` — sentence case, **not** tracked-out caps |
| Item title | 13.5px / 400, 1.35 line-height |
| Metadata, chips | 11.5px / 400 |

No monospace anywhere. No serif anywhere.

## Where the boldness goes

**Today's day numeral, at 40px.** It is the only type above 20px in the entire
application.

Defence: the single question you ask this surface most often, dozens of times a day, is
*where am I in the week* — and you ask it peripherally, mid-scroll, without focusing. A
40pt numeral answers it before you've looked at it. Every other column carries the same
structure at 17px, so the hierarchy is one continuous system rather than a special case.

The rejected alternatives: making the Important column a colored panel (fights the rule
that user color must read clearly), and a lavish completion animation (the brief already
caps that at one restrained moment).

## Principles

1. **Rules, not shadows.** Structure is hairlines. No item has a shadow. Elevation is
   reserved for things that genuinely float — the detail popup and ⌘K.
2. **Rows, not cards.** Items are rows on a 28px grid, not rounded boxes. Density comes
   from rhythm and alignment, not from shrinking type.
3. **One large numeral.** See above.
4. **Chrome stays quiet** so user color reads loudly.
5. **Done and won't-do get different vocabularies.** Done: greys, strikes, sinks. Won't-do:
   dims, dotted left rule, no strike — striking through reads as "handled."
6. **Nothing animates unless you caused it.** No ambient motion, nothing while backgrounded.

## Timeline wireframe

```
┌─────────────────────────────────────────────────────────────────────────────────┐
│ teauxdeaux                              ⌘K        ‹  this week  ›            ⚙  │ 40px, hairline under
├────────────┬────────────┬────────────┬────────────┬────────────┬────────────────┤
│            │ Mon        │ Tue        │ Wed        │ Thu        │ Fri            │
│ Important  │ 8          │ 9          │            │ 11         │ 12             │
│            │            │            │  10        │            │                │
│            │            │            │ ▲ today — 40px, the one bold thing       │
├────────────┼────────────┼────────────┼────────────┼────────────┼────────────────┤
│ ☐ Fix sync │ ☐ 📕 Read  │ ☐ Call the │ ☐ Ship the │            │                │
│   bug      │   ch. 3    │   bank 4pm │   spike    │            │                │
│ ☐ 🎧 Mix   │ ☐ Standup  │ ⊘ Skip gym │ ☑ o̶l̶d̶ ̶t̶h̶i̶n̶g̶│            │                │
│   v2       │   ▾  2/5   │   ╎ dotted │   ▲ sunk   │            │                │
│            │   ├ ☐ intro│            │            │            │                │
│            │   └ ☐ outro│            │            │            │                │
│            │            │            │            │            │                │
│ +          │ +          │ +          │ +          │ +          │ +              │
├────────────┴────────────┴────────────┴────────────┴────────────┴────────────────┤
│ Work · Personal · Music                                    show: latest ▾   ⌄   │ categories
│ 📕 Reading    🎧 Studio    🧾 Admin                                              │ sublists
└─────────────────────────────────────────────────────────────────────────────────┘
```

The Important column is pinned leftmost and recessed — it sits on `--paper` while day
columns sit on `--surface`, separated by a hairline. Distinct by tone and position, not
by color.

## Motion

One moment: on completion the checkbox fills, the row desaturates over 140ms, and it
translates down to its sunk position over 220ms `cubic-bezier(.2,.7,.3,1)`. That is the
whole animation budget. Popups fade+scale from 0.98 in 120ms. Drops settle in 160ms.

All of it behind `prefers-reduced-motion` and a `document.hidden` guard.
