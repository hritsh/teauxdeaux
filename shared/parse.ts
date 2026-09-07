/**
 * Stage-1 quick-capture parse. Pure, dependency-free, and shared verbatim by the
 * browser (⌘K, on every keystroke) and the server (/api/ingest). It must be
 * synchronous and fast enough to run per-keystroke — no network, no allocation
 * storms, no date library.
 *
 * Stage 2 (the model) only ever fills in what this leaves blank. See server/ai.
 */

export type Daypart = 'morning' | 'afternoon' | 'evening' | 'night';
export type ChipKind = 'date' | 'time' | 'daypart' | 'tag' | 'sublist' | 'urgent' | 'important';
export type ChipSource = 'local' | 'ai';

export interface Chip {
  kind: ChipKind;
  label: string;
  value: string | boolean;
  source: ChipSource;
  /** the text this chip consumed, so the UI can show what it ate */
  text?: string;
  /** true when the model proposes a list/tag that does not exist yet */
  isNew?: boolean;
}

export interface ParseResult {
  title: string;
  dueDate?: string; // YYYY-MM-DD
  dueTime?: string; // HH:MM
  daypart?: Daypart;
  tags: string[];
  sublist?: string;
  isUrgent: boolean;
  isImportant: boolean;
  chips: Chip[];
}

const WEEKDAYS = ['sunday', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday'];
const WD_SHORT = ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'];
const MONTHS = ['january', 'february', 'march', 'april', 'may', 'june', 'july',
  'august', 'september', 'october', 'november', 'december'];

const DAYPART_HINT: Record<Daypart, string> = {
  morning: '09:00', afternoon: '14:00', evening: '18:00', night: '21:00',
};

/** Locale decides whether 9/5 is Sep 5 or 5 Sep. en-US → month first. */
const MONTH_FIRST = (() => {
  try {
    return new Intl.DateTimeFormat().formatToParts(new Date(2020, 0, 2))
      .filter(p => p.type === 'month' || p.type === 'day')[0]?.type === 'month';
  } catch { return true; }
})();

const pad = (n: number) => String(n).padStart(2, '0');
export const toISODate = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const addDays = (d: Date, n: number) => { const x = new Date(d); x.setDate(x.getDate() + n); return x; };

interface Match { start: number; end: number; apply: (r: ParseResult) => void; priority: number }

export function parse(input: string, now: Date = new Date()): ParseResult {
  const r: ParseResult = { title: '', tags: [], isUrgent: false, isImportant: false, chips: [] };
  const text = input;
  const lower = text.toLowerCase();
  const matches: Match[] = [];

  const chip = (c: Chip) => r.chips.push(c);
  const setDate = (d: Date, label: string, src: string) => (rr: ParseResult) => {
    if (rr.dueDate) return;
    rr.dueDate = toISODate(d);
    chip({ kind: 'date', label, value: rr.dueDate, source: 'local', text: src });
  };

  const add = (m: RegExpMatchArray, priority: number, apply: (r: ParseResult) => void) =>
    matches.push({ start: m.index!, end: m.index! + m[0].length, apply, priority });

  // ── explicit tokens ──────────────────────────────────────────────────────
  for (const m of text.matchAll(/(?:^|\s)#([\p{L}\p{N}_-]+)/gu)) {
    const tag = m[1];
    matches.push({
      start: m.index! + m[0].indexOf('#'), end: m.index! + m[0].length, priority: 100,
      apply: rr => {
        if (rr.tags.includes(tag)) return;
        rr.tags.push(tag);
        chip({ kind: 'tag', label: tag, value: tag, source: 'local', text: `#${tag}` });
      },
    });
  }
  for (const m of text.matchAll(/(?:^|\s)@([\p{L}\p{N}_ -]*[\p{L}\p{N}])/gu)) {
    const list = m[1].trim();
    matches.push({
      start: m.index! + m[0].indexOf('@'), end: m.index! + m[0].length, priority: 100,
      apply: rr => {
        if (rr.sublist) return;
        rr.sublist = list;
        chip({ kind: 'sublist', label: list, value: list, source: 'local', text: `@${list}` });
      },
    });
  }
  // Priority flags, in two forms.
  //
  //  · With a bang: !urgent !important !urg !imp !u !i !both !*
  //  · Bare: urg / imp only. Neither is an English word, so there is nothing to
  //    collide with. The long forms deliberately still need the bang — "important
  //    meeting" and "urgent care" are ordinary phrases and must not become flags.
  const flag = (m: RegExpMatchArray, kind: string, offset: number) => {
    matches.push({
      start: m.index! + offset, end: m.index! + m[0].length, priority: 100,
      apply: rr => {
        const urgent = ['urgent', 'urg', 'u', 'both', '*'].includes(kind);
        const important = ['important', 'imp', 'i', 'both', '*'].includes(kind);
        if (urgent && !rr.isUrgent) {
          rr.isUrgent = true;
          chip({ kind: 'urgent', label: 'urgent', value: true, source: 'local', text: m[0].trim() });
        }
        if (important && !rr.isImportant) {
          rr.isImportant = true;
          chip({ kind: 'important', label: 'important', value: true, source: 'local', text: m[0].trim() });
        }
      },
    });
  };

  for (const m of lower.matchAll(/(?:^|\s)!(urgent|important|urg|imp|u|i|both|\*)(?![\p{L}\p{N}])/gu))
    flag(m, m[1], m[0].indexOf('!'));

  for (const m of lower.matchAll(/(?:^|\s)(urg|imp)(?![\p{L}\p{N}])/gu))
    flag(m, m[1], m[0].length - m[1].length);

  // ── relative days ────────────────────────────────────────────────────────
  const rel: [RegExp, number, string][] = [
    [/\btoday\b|\btd\b/g, 0, 'today'],
    [/\btonight\b|\btn\b/g, 0, 'tonight'],
    [/\btomorrow\b|\btmr\b|\btmw\b|\btm\b/g, 1, 'tomorrow'],
    [/\bday after tomorrow\b|\bdat\b/g, 2, 'in 2 days'],
    [/\byesterday\b|\byd\b/g, -1, 'yesterday'],
  ];
  for (const [re, delta, label] of rel)
    for (const m of lower.matchAll(re)) {
      const isTonight = m[0] === 'tonight' || m[0] === 'tn';
      const setD = setDate(addDays(now, delta), label, m[0]);
      // one match, one apply: a companion match over the same span would be
      // discarded by overlap resolution below.
      add(m, 50, rr => {
        setD(rr);
        if (isTonight && !rr.daypart && !rr.dueTime) {
          rr.daypart = 'night';
          chip({ kind: 'daypart', label: 'night', value: 'night', source: 'local', text: 'tonight' });
        }
      });
    }

  // "in 3 days" / "in 2 weeks"
  for (const m of lower.matchAll(/\bin (\d+) (day|days|week|weeks|month|months)\b/g)) {
    const n = Number(m[1]);
    const mult = m[2].startsWith('day') ? 1 : m[2].startsWith('week') ? 7 : 30;
    add(m, 50, setDate(addDays(now, n * mult), `in ${n} ${m[2]}`, m[0]));
  }

  // ── weekdays: "fri", "next friday", "this fri" ───────────────────────────
  const wdAlt = WEEKDAYS.map((w, i) => `${w}|${WD_SHORT[i]}`).join('|');
  for (const m of lower.matchAll(new RegExp(`\\b(next |this |on |coming )?(${wdAlt})\\b`, 'g'))) {
    const qualifier = (m[1] || '').trim();
    const name = m[2];
    const target = WEEKDAYS.findIndex(w => w === name || WD_SHORT[WEEKDAYS.indexOf(w)] === name);
    if (target < 0) continue;
    // bare weekday with no qualifier: only trust it if it isn't an ordinary word
    let delta = (target - now.getDay() + 7) % 7;
    if (qualifier === 'next') delta += 7;              // "next friday" = the following week's
    add(m, 45, setDate(addDays(now, delta), WEEKDAYS[target], m[0]));
  }

  // ── explicit calendar dates ──────────────────────────────────────────────
  const monthAlt = MONTHS.map(mo => `${mo}|${mo.slice(0, 3)}`).join('|') + '|sept';
  // "dec 25", "december 25th"
  for (const m of lower.matchAll(new RegExp(`\\b(${monthAlt})\\.?\\s+(\\d{1,2})(?:st|nd|rd|th)?\\b`, 'g'))) {
    const mo = monthIndex(m[1]); const day = Number(m[2]);
    if (mo < 0 || day < 1 || day > 31) continue;
    add(m, 60, setDate(nextOccurrence(now, mo, day), `${MONTHS[mo].slice(0, 3)} ${day}`, m[0]));
  }
  // "25 dec", "25th december"
  for (const m of lower.matchAll(new RegExp(`\\b(\\d{1,2})(?:st|nd|rd|th)?\\s+(${monthAlt})\\b`, 'g'))) {
    const mo = monthIndex(m[2]); const day = Number(m[1]);
    if (mo < 0 || day < 1 || day > 31) continue;
    add(m, 60, setDate(nextOccurrence(now, mo, day), `${MONTHS[mo].slice(0, 3)} ${day}`, m[0]));
  }
  // "9/5", "09/05/2026"
  for (const m of lower.matchAll(/\b(\d{1,2})\/(\d{1,2})(?:\/(\d{2,4}))?\b/g)) {
    let a = Number(m[1]), b = Number(m[2]);
    let mo = MONTH_FIRST ? a - 1 : b - 1;
    let day = MONTH_FIRST ? b : a;
    if (a > 12) { mo = b - 1; day = a; }        // unambiguous: first number is a day
    else if (b > 12) { mo = a - 1; day = b; }
    if (mo < 0 || mo > 11 || day < 1 || day > 31) continue;
    const year = m[3] ? (m[3].length === 2 ? 2000 + Number(m[3]) : Number(m[3])) : null;
    const d = year != null ? new Date(year, mo, day) : nextOccurrence(now, mo, day);
    add(m, 60, setDate(d, `${MONTHS[mo].slice(0, 3)} ${day}`, m[0]));
  }

  // ── dayparts ─────────────────────────────────────────────────────────────
  for (const m of lower.matchAll(/\b(this |tomorrow |tmr )?(morning|afternoon|evening|night)\b/g)) {
    const dp = m[2] as Daypart;
    const shift = /tomorrow|tmr/.test(m[1] || '') ? 1 : 0;
    add(m, 55, rr => {
      if (!rr.daypart && !rr.dueTime) {
        rr.daypart = dp;
        chip({ kind: 'daypart', label: dp, value: dp, source: 'local', text: m[0].trim() });
      }
      if (!rr.dueDate) {
        rr.dueDate = toISODate(addDays(now, shift));
        chip({ kind: 'date', label: shift ? 'tomorrow' : 'today', value: rr.dueDate, source: 'local', text: m[0].trim() });
      }
    });
  }

  // ── times ────────────────────────────────────────────────────────────────
  // "4pm", "4:30 pm", "16:00", "at 7"
  for (const m of lower.matchAll(/\b(?:at\s+)?(\d{1,2})(?::(\d{2}))?\s*(am|pm)\b/g)) {
    let h = Number(m[1]); const min = Number(m[2] ?? 0);
    if (h > 12) continue;
    if (m[3] === 'pm' && h !== 12) h += 12;
    if (m[3] === 'am' && h === 12) h = 0;
    add(m, 70, timeSetter(h, min, m[0], chip));
  }
  // Unambiguously 24-hour: a leading zero (09:30) or an hour past noon (16:00).
  for (const m of lower.matchAll(/\b(?:at\s+)?(0\d|1[3-9]|2[0-3]):([0-5]\d)\b(?!\s*(?:am|pm))/g))
    add(m, 70, timeSetter(Number(m[1]), Number(m[2]), m[0], chip));
  // Bare "at 6": resolve to the next time the clock actually reads 6. If the item
  // is for today, that means whichever of 06:00/18:00 is still ahead of us; if it
  // lands on a later date there is no "next", so fall back to the usual reading
  // (1–7 pm, 8–12 am).
  // "4:30" (no leading zero, hour <= 12) is ambiguous, and a bare "at 6" even more
  // so. Both resolve against the clock. The colon form does not need "at"; the bare
  // form does, otherwise it would eat "read chapter 3".
  for (const m of lower.matchAll(/\b(?:at\s+(\d{1,2})(?::([0-5]\d))?|(\d{1,2}):([0-5]\d))\b(?!\s*(?:am|pm|\/))/g)) {
    const raw = Number(m[1] ?? m[3]);
    const min = Number(m[2] ?? m[4] ?? 0);
    if (!raw || raw > 12) continue;
    add(m, 65, (rr: ParseResult) => {
      if (rr.dueTime) return;
      const h = upcomingHour(raw, min, now, rr.dueDate);
      timeSetter(h, min, m[0], chip)(rr);
      // "at 6" on a day that has already begun implies today unless stated
      if (!rr.dueDate) {
        const rolled = h * 60 + min <= now.getHours() * 60 + now.getMinutes();
        rr.dueDate = toISODate(addDays(now, rolled ? 1 : 0));
        chip({ kind: 'date', label: rolled ? 'tomorrow' : 'today', value: rr.dueDate,
               source: 'local', text: m[0].trim() });
      }
    });
  }

  // ── resolve: highest priority first, skipping overlaps ───────────────────
  matches.sort((a, b) => b.priority - a.priority || a.start - b.start);
  const taken: Match[] = [];
  for (const m of matches) {
    if (taken.some(t => m.start < t.end && t.start < m.end)) continue;
    taken.push(m);
  }
  // Two passes: everything that is not a time first, then times. A time matcher
  // needs to know whether a date was already established ("friday at 6" resolves
  // differently from a bare "at 6"), and match position alone cannot guarantee that.
  const byPosition = [...taken].sort((a, b) => a.start - b.start);
  for (const m of byPosition) if (m.priority < 65) m.apply(r);
  for (const m of byPosition) if (m.priority >= 65) m.apply(r);

  // ── strip consumed spans from the title ──────────────────────────────────
  const spans = [...taken].sort((a, b) => b.start - a.start);
  let title = text;
  for (const s of spans) title = title.slice(0, s.start) + ' ' + title.slice(s.end);
  r.title = title.replace(/\s+/g, ' ').replace(/\s+([,.;:!?])/g, '$1').trim();

  return r;
}

function timeSetter(h: number, min: number, src: string, chip: (c: Chip) => void) {
  return (rr: ParseResult) => {
    if (rr.dueTime) return;
    rr.dueTime = `${pad(h)}:${pad(min)}`;
    // an explicit time wins over a vague daypart
    if (rr.daypart) {
      rr.daypart = undefined;
      const i = rr.chips.findIndex(c => c.kind === 'daypart');
      if (i >= 0) rr.chips.splice(i, 1);
    }
    chip({ kind: 'time', label: formatTime(rr.dueTime), value: rr.dueTime, source: 'local', text: src.trim() });
  };
}

/**
 * Which reading of a bare hour did they mean? For today, the next one that has not
 * happened yet. For any other day there is no "next", so use the convention people
 * actually follow: 1–7 is afternoon, 8–12 is morning.
 */
function upcomingHour(raw: number, min: number, now: Date, dueDate?: string): number {
  const am = raw === 12 ? 0 : raw;
  const pm = raw === 12 ? 12 : raw + 12;
  const isToday = !dueDate || dueDate === toISODate(now);
  if (isToday) {
    const nowMins = now.getHours() * 60 + now.getMinutes();
    if (am * 60 + min > nowMins) return am;
    if (pm * 60 + min > nowMins) return pm;
    return am;                       // both gone: it rolls to tomorrow morning
  }
  return raw >= 1 && raw <= 7 ? pm : am;
}

function monthIndex(name: string): number {
  if (name === 'sept') return 8;
  const full = MONTHS.indexOf(name);
  if (full >= 0) return full;
  return MONTHS.findIndex(m => m.slice(0, 3) === name);
}

/** The next time this month/day comes round — this year if still ahead, else next. */
function nextOccurrence(now: Date, month: number, day: number): Date {
  const d = new Date(now.getFullYear(), month, day);
  if (d < new Date(now.getFullYear(), now.getMonth(), now.getDate())) d.setFullYear(d.getFullYear() + 1);
  return d;
}

export function formatTime(hhmm: string): string {
  const [h, m] = hhmm.split(':').map(Number);
  const ampm = h < 12 ? 'am' : 'pm';
  const h12 = h % 12 === 0 ? 12 : h % 12;
  return m === 0 ? `${h12}${ampm}` : `${h12}:${pad(m)}${ampm}`;
}

/** Time a daypart implies, for scheduling reminders on daypart-only items. */
export const daypartTime = (d: Daypart) => DAYPART_HINT[d];
