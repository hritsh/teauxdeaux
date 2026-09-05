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
