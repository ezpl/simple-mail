import { formatLocale, useHour12, dateFormatPattern } from '$lib/regional.svelte';

/** Format in the regional locale; the 12- or 24-hour choice applies wherever hours are shown. */
export function formatRegional(date: Date, options: Intl.DateTimeFormatOptions): string {
  const opts = options.hour !== undefined ? { ...options, hour12: useHour12() } : options;
  return date.toLocaleString(formatLocale(), opts);
}

/** Numeric date in the short date pattern (`dd.MM.yyyy` and the like); `withYear` false drops the year. */
export function formatShortDate(date: Date, withYear = true, pattern = dateFormatPattern()): string {
  if (!pattern) {
    return formatRegional(date, withYear
      ? { year: 'numeric', month: 'numeric', day: 'numeric' }
      : { month: 'numeric', day: 'numeric' });
  }
  if (!withYear) pattern = pattern.replace(/[^dM']*y+[^dM']*/, '');
  const pad = (n: number) => String(n).padStart(2, '0');
  return pattern.replace(/'[^']*'|d+|M+|y+|g+/g, (tok) => {
    const n = tok.length;
    switch (tok[0]) {
      case "'": return tok.slice(1, -1);
      case 'd': return n === 1 ? String(date.getDate()) : n === 2 ? pad(date.getDate()) : formatRegional(date, { weekday: n === 3 ? 'short' : 'long' });
      case 'M': return n === 1 ? String(date.getMonth() + 1) : n === 2 ? pad(date.getMonth() + 1) : formatRegional(date, { month: n === 3 ? 'short' : 'long' });
      case 'y': return n <= 2 ? pad(date.getFullYear() % 100) : String(date.getFullYear());
      default: return '';
    }
  });
}

/** `now` defaults to the clock; passing the reactive clock makes a list re-label at midnight. */
export function formatDate(date: Date, now: Date = new Date()): string {
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const emailDate = new Date(date.getFullYear(), date.getMonth(), date.getDate());
  const diffDays = Math.floor((today.getTime() - emailDate.getTime()) / (1000 * 60 * 60 * 24));

  if (diffDays === 0) return formatTime(date);
  if (diffDays < 7) return formatRegional(date, { weekday: 'short', hour: 'numeric', minute: '2-digit' });
  if (diffDays < 28) return `${formatRegional(date, { weekday: 'short' })} ${formatShortDate(date, false)}`;
  return formatShortDate(date);
}

export function formatFullDate(date: Date): string {
  return formatRegional(date, {
    weekday: 'long',
    year: 'numeric',
    month: 'long',
    day: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
  });
}

/* ── Calendar Helpers ── */

/** Get the week containing a given date; `firstDay` is on the getDay() scale (0=Sun) */
export function getWeekDays(date: Date, firstDay: number): Date[] {
  const d = new Date(date);
  const offset = (d.getDay() - firstDay + 7) % 7;
  const start = new Date(d.getFullYear(), d.getMonth(), d.getDate() - offset);
  return Array.from({ length: 7 }, (_, i) => {
    const dt = new Date(start);
    dt.setDate(start.getDate() + i);
    return dt;
  });
}

/** Get all dates in a month grid (6 rows × 7 columns, starting on `firstDay`) */
export function getMonthGrid(year: number, month: number, firstDay: number): Date[] {
  const first = new Date(year, month, 1);
  const offset = (first.getDay() - firstDay + 7) % 7;
  const start = new Date(year, month, 1 - offset);
  return Array.from({ length: 42 }, (_, i) => {
    const dt = new Date(start);
    dt.setDate(start.getDate() + i);
    return dt;
  });
}

/** Week number under `rule`: 0 = week holding 1 January, 1 = first full week, 2 = first week with four days */
export function weekNumber(date: Date, firstDay: number, rule: 0 | 1 | 2): number {
  const minDays = [1, 7, 4][rule];
  const dayNo = (y: number, m: number, d: number) => Date.UTC(y, m, d) / 86400000;
  const week1Start = (y: number) => {
    const jan1 = dayNo(y, 0, 1);
    const offset = (new Date(y, 0, 1).getDay() - firstDay + 7) % 7;
    return jan1 - offset + (7 - offset >= minDays ? 0 : 7);
  };
  const today = dayNo(date.getFullYear(), date.getMonth(), date.getDate());
  let year = date.getFullYear();
  if (today >= week1Start(year + 1)) year++;
  else if (today < week1Start(year)) year--;
  return Math.floor((today - week1Start(year)) / 7) + 1;
}

/** Check if two dates are the same day */
export function isSameDay(a: Date, b: Date): boolean {
  return (
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate()
  );
}

/** Time of day in the regional format */
export function formatTime(date: Date): string {
  return formatRegional(date, { hour: 'numeric', minute: '2-digit' });
}

export function formatTimeRange(start: Date, end: Date): string {
  return `${formatTime(start)} – ${formatTime(end)}`;
}

export function formatDayHeader(date: Date): { weekday: string; day: number } {
  return { weekday: formatRegional(date, { weekday: 'long' }), day: date.getDate() };
}

export function formatMonthYear(date: Date): string {
  return formatRegional(date, { month: 'long', year: 'numeric' });
}

/** Weekday names in display order, starting on `firstDay` (getDay() scale) */
export function weekdayNames(firstDay: number, weekday: 'long' | 'short' | 'narrow'): string[] {
  return Array.from({ length: 7 }, (_, i) => formatRegional(new Date(2024, 0, 7 + (firstDay + i) % 7), { weekday }));
}

/** Pragmatic email check — local@domain.tld with a 2+ char TLD.
 *  Not RFC 5322; rejects whitespace, missing @, missing TLD, and trailing dots. */
const EMAIL_RE = /^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$/;
export function isLikelyEmail(s: string): boolean {
  return EMAIL_RE.test(s.trim());
}
