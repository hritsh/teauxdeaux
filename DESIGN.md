# Design — teauxdeaux

Second pass. The first was a quiet, hairline-ruled planning surface; it read as
underbuilt. This one is **neobrutalist, built on a whiteboard**: ruled grid ground,
cards with hard black borders and offset shadows, saturated colour, chunky hit targets,
and motion that responds to touch.

The discipline underneath is unchanged — density, alignment, and colour that means
something. What changed is confidence.

## The metaphor

A whiteboard you plan the week on. The ground is ruled graph paper. Items are cards
stuck to it — they have real edges, cast a hard shadow, lift when you reach for them,
and press down when you click. Nothing is a flat rectangle floating in whitespace.

## Palette

Both themes are first-class. Every value is a token; nothing is a bare hex in a
component.

### Light

| Token | Value | Role |
|---|---|---|
| `--paper` | `#F7F6F1` | the board — warm, not clinical |
| `--grid` | `#E2E0D6` | ruled lines on the board |
| `--surface` | `#FFFFFF` | card faces |
| `--ink` | `#12121A` | text and every border |
| `--ink-soft` | `#5B5B69` | metadata |
| `--line` | `#12121A` | 2px borders — the same black as the ink |
| `--shadow` | `#12121A` | hard offset shadow, no blur |
| `--accent` | `#3B32FF` | today, focus, selection |

### Dark

| Token | Value | Role |
|---|---|---|
| `--paper` | `#0F0F14` | |
| `--grid` | `#1E1E28` | |
| `--surface` | `#1B1B24` | |
| `--ink` | `#F2F1EC` | |
| `--ink-soft` | `#9A9AAA` | |
| `--line` | `#000000` | borders stay black; the shadow does the lifting |
| `--shadow` | `#000000` | |
| `--accent` | `#8B84FF` | |

### Card colours

Stored as **names**, not hex — `amber`, `sky`, `mint`, `violet`, `pink`, `orange`,
`lime`. Each name resolves to a light value and a dark value, so a yellow card is pale
butter on the light board and deep ochre on the dark one, with the theme's own ink on
top of it either way. This was the single worst bug in the first pass: a stored pastel
hex plus dark-mode white text gave 1.1:1 contrast.

## Type

| | |
|---|---|
| **Space Grotesk** 500/700 | day numerals, headers, buttons, tabs — anything structural |
| **Inter Tight** 400/500/600 | item text, metadata — anything dense |

Space Grotesk has the slightly mechanical, wide-aperture feel neobrutalism wants
without tipping into novelty. Inter Tight still does the close reading.

Scale: today's numeral 44px/700 · other numerals 20px/700 · column labels 12px/700 ·
item titles 13.5px/450 · metadata 11.5px.

## The rules

1. **Every surface has a 2px border and a hard offset shadow.** `3px 3px 0 var(--shadow)`
   at rest. No blur anywhere except modal scrims. If it has no border it is not a
   surface; it is a gap.
2. **Things move when you touch them.** Hover lifts a card by 1px and deepens the
   shadow to 4px. Press drops it to `translate(2px, 2px)` with the shadow gone, so it
   physically bottoms out against the board. Every button, tab and card obeys this.
3. **The board is ruled, the cards are not.** Grid lines live only on `--paper`.
   Card faces are flat colour so item text always sits on something plain.
4. **Colour still carries meaning.** Card colours, emoji tags, and priority are the
   user's. Chrome uses black, white, and exactly one accent.
5. **Boldness now lives in two places** — today's numeral, and the physicality of the
   whole surface. The numeral is still the largest type by a wide margin.
6. **Motion answers action, never ambience.** Hover, press, drop-settle, completion
   stamp, panel slide. Nothing loops. Nothing runs while the tab is hidden. All of it
   collapses under `prefers-reduced-motion`.

## Layout

Two halves, split by a **draggable divider** the user can put wherever they like.

```
┌──────────────────────────────────────────────────────────────────────────────┐
│  teauxdeaux        [‹ today ›]                      ⌘K   ☀/☾   ⚙             │
├────────────┬─────────────────────────────────────────────────────────────────┤
│            │  Fri      │  SAT      │  Sun     │  Mon     │  Tue     │        │
│  INBOX     │  4        │  5        │  6       │  7       │  8       │  ...   │
│            │           │  ▲44px    │          │          │          │        │
│  ┌───────┐ │ ┌───────┐ │ ┌───────┐ │          │ ┌──────┐ │          │        │
│  │ card  │ │ │ card  │ │ │ card  │ │          │ │ card │ │          │        │
│  └───────┘ │ └───────┘ │ └───────┘ │          │ └──────┘ │          │        │
│            │           │           │          │          │          │        │
│  ← unfiled captures and anything pulled from TickTick land here              │
├════════════╪═════════════════════════════════════════════════════════════════┤  ← drag me
│            │  Work · Personal · Music                                  + cat │
│  IMPORTANT │ ┌─────────┐ ┌─────────┐ ┌─────────┐                             │
│            │ │📕Reading│ │🎧 Studio│ │🧾 Admin │   ← lists drag between       │
│  ┌───────┐ │ │ ┌─────┐ │ │ ┌─────┐ │ │         │      categories             │
│  │ card  │ │ │ │card │ │ │ │card │ │ │         │                             │
│  └───────┘ │ │ └─────┘ │ │ └─────┘ │ │         │                             │
└────────────┴─────────────────────────────────────────────────────────────────┘
```

**Inbox** takes the top-left slot: it is the landing pad, and it belongs beside the days
because triaging out of it means dragging onto a day. **Important** takes the
bottom-left, beside the categories, because it is a standing list rather than a moment
in the week. Both are pinned; the days scroll horizontally and indefinitely in both
directions.

## Interaction rules

- **Click a card** anywhere → opens it. **Click its title** → edits it in place.
  Those are different targets and must never be confused.
- **Hover a card** reveals its controls: `+` to tag, `⊘` to mark won't-do, `⋯` for the
  rest. They occupy reserved space so nothing reflows on hover.
- **Done** greys and strikes, then sinks. **Won't-do** greys *without* a strike, drops a
  dotted rule down its left edge, and sinks below the done pile. It never disappears —
  a decision you made should remain visible, just quiet.
- Drag **across kinds** of container copies; **within a kind** it moves.

## Dayparts

A daypart is a coarser statement than a clock time, so it reads as a labelled badge
rather than as a time. Each carries its own colour and glyph, so a column can be scanned
for shape rather than read word by word.

| | | |
|---|---|---|
| morning | 🌅 | amber |
| afternoon | ☀️ | orange |
| evening | 🌆 | violet |
| night | 🌙 | **near-black** — night should read dark, not as another hue |

## Colour ownership

Three levels, and only two of them touch cards:

- **Item** — its own `bg_color`, and an `outline` ring. Beats everything.
- **List** — flows down to every item filed in it, so a whole area of work is
  recognisable without colouring cards one at a time. A tinted list also carries a spine
  down its column edge, so it stays identifiable when scrolled past its header.
- **Category** — tints its **tab and badge only**. Deliberately never reaches cards: if
  both levels tinted them the board would be a wash with no signal left.

## Badges

Priority sits **inside** the card's top-right corner: `!` urgent, `‼` very urgent
(urgent *and* important), `★` important. Bordered, flat, not rotated.

They overhung the edge at first, which read well on a wide card and overflowed a narrow
column — and on the leftmost pane spilled outside the window. An element that hangs off
its container is only safe when the container has room to spare, and a 214px column
never does.

The **list** is a tag *inside* the card, right-aligned at the end of the metadata row,
tinted with the list's colour. It was stapled to the bottom edge first, and that was
wrong: an overhanging badge needs a strip of padding to hang into, which left every card
with an empty band under its content.

The card still makes room for it — a float spacer at the start of the title, so only the
first line shortens. A badge that lands on a word, or escapes its card, is a bug, and
there are checks for both.

**Compact keeps the priority staples** — they are the fastest read on the board and
worth the width. With no vertical slack to hang into, the row gives up horizontal space
underneath them instead and the title ellipsises earlier (hover restores it in full).
Only the list badge goes inline there, since a 28px row has no bottom edge to spare.

## Textures

A second axis, independent of colour: `stripes`, `dots`, `grid`, `hatch`, `checks`.
Colour alone runs out — two lists that both want a blue become indistinguishable — and
a pattern keeps working for anyone who cannot separate those hues in the first place.
Drawn with CSS gradients off `--ink`, so no image requests and correct contrast in both
themes. Settable on an item or a list; a list's texture flows down like its colour.

## Compact mode

**The type does not change size.** Shrinking it was the first attempt and it was the
wrong lever — a few pixels bought, legibility spent, and legibility is the one thing a
planning surface cannot spend.

Most of a card's height is vertical padding, the gap to the next card, and the second
row the metadata sits on. So compact collapses the metadata onto the title's own row,
clamps the title to one line with an ellipsis (the title yields width first, so the
row never wraps), and halves the padding and the gap.

Measured: **59px → 28px per card, ~7 → ~13 per column, 86% more, at an unchanged 14px.**

---

## The notebook skin

A second skin on an axis orthogonal to light/dark, for when the board is too much. Not a
reduced feature set and **not low contrast** — the point is simplicity, not quietness.

| | board | notebook |
|---|---|---|
| ground | graph-paper grid | a rule under every row, continuing past the last one |
| card | 2px border, hard offset shadow | no border, no shadow, a ruled line beneath |
| **cell shading** | **kept** | **kept** — it is the only colour left, so it carries more |
| heading | weekday small, numeral large, left-aligned | centred, weekday bold over the date, today underlined |
| checkbox | rounded square | circle |
| priority | stapled badge, bordered, rotated | a plain `!` `‼` `★` |
| tags & metadata | bordered pills | plain text |
| chrome | filled tabs, bordered buttons | text, active tab underlined |
| type | Space Grotesk + Inter Tight | one typeface |
| textures | on | off |
| ink | `#15171C` on `#FAFAFB` | **`#000` on `#FFF`** |

The rules are each card's own bottom border, so they sit exactly under a row however
tall it is; the empty space below the last card repeats the same rhythm as a background.
A background grid behind everything cannot line up with variable-height rows, and one
that *nearly* lines up looks broken.

Almost all of it is token overrides — `--bw: 1px`, `--lift: 0`, `--display: var(--font)`,
`--tex-ink: transparent`, `--pri-unit: 15px` — so components carry no skin-specific
branches. Only the declarations that fight a literal component value need an explicit
rule.
