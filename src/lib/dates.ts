import { format, parseISO, addDays as add, isToday as isTodayFn, isWeekend as isWknd } from 'date-fns';

export const todayISO = () => format(new Date(), 'yyyy-MM-dd');
export const addDays = (iso: string, n: number) => format(add(parseISO(iso), n), 'yyyy-MM-dd');
export const weekdayShort = (iso: string) => format(parseISO(iso), 'EEE');
export const weekdayLong = (iso: string) => format(parseISO(iso), 'EEEE');
export const dayNumber = (iso: string) => format(parseISO(iso), 'd');
export const monthShort = (iso: string) => format(parseISO(iso), 'MMM');
export const isToday = (iso: string) => isTodayFn(parseISO(iso));
export const isWeekend = (iso: string) => isWknd(parseISO(iso));
export const isPast = (iso: string) => iso < todayISO();
export const prettyDate = (iso: string) => format(parseISO(iso), 'EEE d MMM');

/** How long something has been late, as the card says it: "1d", "3d", "2w". */
export function lateLabel(since: string, today = todayISO()): string {
  const d = Math.max(1, Math.round((parseISO(today).getTime() - parseISO(since).getTime()) / 86_400_000));
  return d < 14 ? `${d}d` : `${Math.floor(d / 7)}w`;
}
