/**
 * Dayparts are a coarser statement than a clock time — "sometime this evening" —
 * so they read as a labelled badge rather than as a time. Each gets its own colour
 * and glyph so a column can be scanned for shape rather than read word by word.
 */
export const DAYPARTS = {
  morning:   { label: 'morning',   icon: '🌅', color: 'amber'  },
  afternoon: { label: 'afternoon', icon: '☀️', color: 'orange' },
  evening:   { label: 'evening',   icon: '🌆', color: 'violet' },
  // Night is the one that should read as dark rather than as another hue.
  night:     { label: 'night',     icon: '🌙', color: 'night'  },
} as const;

export type Daypart = keyof typeof DAYPARTS;
export const DAYPART_LIST = Object.keys(DAYPARTS) as Daypart[];
export const daypart = (d: string | null | undefined) =>
  (d && d in DAYPARTS) ? DAYPARTS[d as Daypart] : null;
