import { describe, expect, test } from 'bun:test';
import { parse, formatTime } from '../shared/parse.ts';

// Thursday 2026-09-03, 10:00 local
const NOW = new Date(2026, 8, 3, 10, 0, 0);
const p = (s: string) => parse(s, NOW);

describe('shorthands', () => {
  test('td / tm / tn / yd', () => {
    expect(p('gym td').dueDate).toBe('2026-09-03');
    expect(p('gym tm').dueDate).toBe('2026-09-04');
    expect(p('notes yd').dueDate).toBe('2026-09-02');
  });
  test('tn is tonight: today, at night', () => {
    expect(p('call mum tn')).toMatchObject({ dueDate: '2026-09-03', daypart: 'night', title: 'call mum' });
  });
  test('shorthands are stripped from the title', () => {
    expect(p('ship the thing tm').title).toBe('ship the thing');
  });
  test('a word merely containing the shorthand is left alone', () => {
    expect(p('tmux config').dueDate).toBeUndefined();
    expect(p('tdd the parser').dueDate).toBeUndefined();
  });
});

describe('relative dates', () => {
  test('today / tomorrow / yesterday', () => {
    expect(p('ship it today').dueDate).toBe('2026-09-03');
    expect(p('ship it tomorrow').dueDate).toBe('2026-09-04');
    expect(p('tmr standup').dueDate).toBe('2026-09-04');
    expect(p('yesterday notes').dueDate).toBe('2026-09-02');
  });
  test('in N days / weeks', () => {
    expect(p('review in 3 days').dueDate).toBe('2026-09-06');
    expect(p('retro in 2 weeks').dueDate).toBe('2026-09-17');
  });
  test('tonight implies today at night', () => {
    const r = p('call mum tonight');
    expect(r.dueDate).toBe('2026-09-03');
    expect(r.daypart).toBe('night');
    expect(r.title).toBe('call mum');
  });
});

describe('weekdays', () => {
  test('bare weekday is the upcoming one', () => {
    expect(p('gym fri').dueDate).toBe('2026-09-04');      // Thu -> Fri is tomorrow
    expect(p('gym monday').dueDate).toBe('2026-09-07');
  });
  test('today counts as its own weekday', () => {
    expect(p('thing thursday').dueDate).toBe('2026-09-03');
  });
  test('"next" means the following week', () => {
    expect(p('gym next friday').dueDate).toBe('2026-09-11');
    expect(p('gym next thursday').dueDate).toBe('2026-09-10');
  });
});

describe('calendar dates', () => {
  test('month-name forms, both orders', () => {
    expect(p('gift dec 25').dueDate).toBe('2026-12-25');
    expect(p('gift 25 december').dueDate).toBe('2026-12-25');
    expect(p('gift december 25th').dueDate).toBe('2026-12-25');
    expect(p('sept 9 thing').dueDate).toBe('2026-09-09');
  });
  test('numeric dates use the locale order', () => {
    expect(p('thing 12/25').dueDate).toBe('2026-12-25');   // en-US: month first
    expect(p('thing 12/25/2027').dueDate).toBe('2027-12-25');
  });
  test('a first number above 12 is unambiguously a day', () => {
    expect(p('thing 25/12').dueDate).toBe('2026-12-25');
  });
  test('a past month rolls to next year', () => {
    expect(p('taxes jan 5').dueDate).toBe('2027-01-05');
  });
});

describe('times', () => {
  test('12-hour forms', () => {
    expect(p('call bank 4pm').dueTime).toBe('16:00');
    expect(p('call bank at 4:30 pm').dueTime).toBe('16:30');
    expect(p('breakfast 9am').dueTime).toBe('09:00');
    expect(p('midnight 12am').dueTime).toBe('00:00');
    expect(p('noon 12pm').dueTime).toBe('12:00');
  });
  test('24-hour forms', () => {
    expect(p('standup at 16:00').dueTime).toBe('16:00');
    expect(p('standup 09:30').dueTime).toBe('09:30');
  });
  test('a bare hour resolves to the next time the clock reads it', () => {
    // NOW is Thursday 10:00
    expect(p('call at 4').dueTime).toBe('16:00');    // 4am gone, 4pm ahead
    expect(p('call at 9').dueTime).toBe('21:00');    // 9am gone, 9pm ahead
    expect(p('call at 11').dueTime).toBe('11:00');   // 11am still ahead
    expect(p('standup at 6').dueTime).toBe('18:00'); // 6am gone, 6pm ahead
  });

  test('a bare hour still ahead today stays today; one already past rolls over', () => {
    expect(p('call at 11').dueDate).toBe('2026-09-03');
    expect(p('call at 4').dueDate).toBe('2026-09-03');   // 4pm is later today
    // 10am has been and gone, and so has 10pm's am reading — next 10 is 22:00 today
    expect(p('call at 10')).toMatchObject({ dueTime: '22:00', dueDate: '2026-09-03' });
  });

  test('with an explicit later date there is no "next", so convention applies', () => {
    expect(p('meeting friday at 6').dueTime).toBe('18:00');
    expect(p('flight friday at 9').dueTime).toBe('09:00');
    expect(p('call tomorrow at 4')).toMatchObject({ dueTime: '16:00', dueDate: '2026-09-04' });
  });

  test('bare hours accept minutes too', () => {
    expect(p('call at 4:30').dueTime).toBe('16:30');
  });
  test('an explicit time overrides a daypart', () => {
    const r = p('gym this evening at 7pm');
    expect(r.dueTime).toBe('19:00');
    expect(r.daypart).toBeUndefined();
    expect(r.chips.filter(c => c.kind === 'daypart')).toHaveLength(0);
  });
});

describe('dayparts', () => {
  test('this evening / tomorrow morning', () => {
    expect(p('gym this evening')).toMatchObject({ daypart: 'evening', dueDate: '2026-09-03' });
    expect(p('gym tomorrow morning')).toMatchObject({ daypart: 'morning', dueDate: '2026-09-04' });
  });
});

describe('explicit tokens', () => {
  test('#tag, @list, !urgent, !important', () => {
    const r = p('fix the thing #work @Admin !urgent !important');
    expect(r.tags).toEqual(['work']);
    expect(r.sublist).toBe('Admin');
    expect(r.isUrgent).toBe(true);
    expect(r.isImportant).toBe(true);
    expect(r.title).toBe('fix the thing');
  });
  test('shorthand flags', () => {
    expect(p('x !u')).toMatchObject({ isUrgent: true, isImportant: false });
    expect(p('x !i')).toMatchObject({ isUrgent: false, isImportant: true });
    expect(p('x !both')).toMatchObject({ isUrgent: true, isImportant: true });
  });

  test('!urg and !imp are the shorthands people actually type', () => {
    expect(p('ship it !urg')).toMatchObject({ isUrgent: true, isImportant: false, title: 'ship it' });
    expect(p('ship it !imp')).toMatchObject({ isUrgent: false, isImportant: true, title: 'ship it' });
    expect(p('ship it !urg !imp')).toMatchObject({ isUrgent: true, isImportant: true, title: 'ship it' });
  });

  test('a word merely starting with the shorthand is not a flag', () => {
    expect(p('review the !urgently worded email').isUrgent).toBe(false);
  });

  test('urg and imp work without the bang', () => {
    expect(p('ship it urg')).toMatchObject({ isUrgent: true, isImportant: false, title: 'ship it' });
    expect(p('ship it imp')).toMatchObject({ isUrgent: false, isImportant: true, title: 'ship it' });
    expect(p('ship it urg imp')).toMatchObject({ isUrgent: true, isImportant: true, title: 'ship it' });
  });

  test('but the long forms still need it, since they are ordinary words', () => {
    expect(p('important meeting with sam')).toMatchObject({ isImportant: false, title: 'important meeting with sam' });
    expect(p('book urgent care visit')).toMatchObject({ isUrgent: false, title: 'book urgent care visit' });
  });

  test('a longer word containing the shorthand is left alone', () => {
    expect(p('impress the client').isImportant).toBe(false);
    expect(p('urge them to reply').isUrgent).toBe(false);
    expect(p('fix the imports').isImportant).toBe(false);
  });
  test('multiple tags', () => {
    expect(p('a #one #two').tags).toEqual(['one', 'two']);
  });
});

describe('title extraction', () => {
  test('every consumed span is stripped', () => {
    expect(p('Call the bank tomorrow at 4pm #finance !urgent').title).toBe('Call the bank');
    expect(p('dec 25 buy gifts').title).toBe('buy gifts');
    expect(p('read chapter 3').title).toBe('read chapter 3');
  });
  test('a plain sentence is left completely alone', () => {
    const r = p('think about the thing');
    expect(r.title).toBe('think about the thing');
    expect(r.chips).toHaveLength(0);
    expect(r.dueDate).toBeUndefined();
  });
  test('empty input is safe', () => {
    expect(p('')).toMatchObject({ title: '', tags: [], chips: [] });
  });
});

describe('chips', () => {
  test('every parsed attribute produces a removable chip carrying its source text', () => {
    const r = p('Call bank tomorrow 4pm #finance !urgent');
    const kinds = r.chips.map(c => c.kind).sort();
    expect(kinds).toEqual(['date', 'tag', 'time', 'urgent']);
    expect(r.chips.every(c => c.source === 'local')).toBe(true);
    expect(r.chips.every(c => !!c.text)).toBe(true);
  });
  test('overlapping matches resolve once, not twice', () => {
    const r = p('thing tomorrow');
    expect(r.chips.filter(c => c.kind === 'date')).toHaveLength(1);
  });
});

describe('formatTime', () => {
  test('renders the way people write it', () => {
    expect(formatTime('16:00')).toBe('4pm');
    expect(formatTime('16:30')).toBe('4:30pm');
    expect(formatTime('09:00')).toBe('9am');
    expect(formatTime('00:00')).toBe('12am');
    expect(formatTime('12:00')).toBe('12pm');
  });
});

describe('performance', () => {
  test('parses fast enough to run on every keystroke', () => {
    const s = 'Call the bank tomorrow at 4:30pm #finance #urgent @Admin !important';
    const t0 = performance.now();
    for (let i = 0; i < 1000; i++) parse(s, NOW);
    const per = (performance.now() - t0) / 1000;
    expect(per).toBeLessThan(1); // sub-millisecond per parse
  });
});
