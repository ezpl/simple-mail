// Calendar time arithmetic with no Svelte or regional dependencies, so scripts/check-calendar-time.mjs can load it.

import type { CalendarEvent } from './types';

/** Minutes after midnight for a typed time, or null; without an am/pm marker the hour is on the 24-hour clock. */
export function parseTypedTime(text: string): number | null {
  const s = text.trim().toLowerCase().replace(/\s+/g, ' ');
  const marker = s.match(/\s?([ap])\.?(?:m\.?)?$/);
  const body = marker ? s.slice(0, marker.index).trim() : s;
  const parts = body.match(/^(\d{1,2})(?:[:.,h ](\d{2}))?$/) ?? body.match(/^(\d{1,2})(\d{2})$/);
  if (!parts) return null;
  let h = Number(parts[1]);
  const m = parts[2] === undefined ? 0 : Number(parts[2]);
  if (m > 59) return null;
  if (marker) {
    if (h < 1 || h > 12) return null;
    h = (h % 12) + (marker[1] === 'p' ? 12 : 0);
  } else if (h > 23) {
    return null;
  }
  return h * 60 + m;
}

/** A typed date as [year, month, day] in the regional field order, or null; no year means this year. */
export function parseTypedDate(text: string, order: ('d' | 'M' | 'y')[], currentYear: number): [number, number, number] | null {
  const nums = text.trim().split(/\D+/).filter(Boolean).map(Number);
  const fields = nums.length === 3 ? order : nums.length === 2 ? order.filter((f) => f !== 'y') : null;
  if (!fields) return null;
  const v: Record<string, number> = { y: currentYear };
  fields.forEach((f, i) => (v[f] = nums[i]));
  if (v.y < 100) v.y += 2000;
  const date = new Date(v.y, v.M - 1, v.d);
  if (date.getFullYear() !== v.y || date.getMonth() !== v.M - 1 || date.getDate() !== v.d) return null;
  return [v.y, v.M, v.d];
}

/** End, in minutes after the start day's midnight, once the start moves: the duration standing then is kept. */
export function endAfterStartChange(oldStart: number, oldEnd: number, newStart: number): number {
  return newStart + Math.max(0, oldEnd - oldStart);
}

/** Slot start for a point `y` px down a day column, snapped down to `snap` minutes. */
export function minutesAtY(y: number, hourHeight: number, snap = 15): number {
  return Math.max(0, Math.min(24 * 60 - snap, Math.floor((y / hourHeight) * 60 / snap) * snap));
}

/** A new appointment of one hour from `start`, ending at midnight at the latest. */
export function oneHourFrom(start: number): { from: number; to: number } {
  return { from: start, to: Math.min(start + 60, 24 * 60) };
}

/** Start of an event dragged `deltaPx` down the grid, snapped to `snap` minutes, end kept inside the day.
 *  Less than half a step keeps the start, and an event already past midnight is never pulled earlier. */
export function draggedStartMinutes(startMinutes: number, deltaPx: number, hourHeight: number, durationMinutes: number, snap = 15): number {
  const steps = Math.round(((deltaPx / hourHeight) * 60) / snap);
  if (steps === 0) return startMinutes;
  const snapped = Math.round((startMinutes + steps * snap) / snap) * snap;
  return Math.max(0, Math.min(snapped, Math.max(startMinutes, 24 * 60 - Math.max(durationMinutes, snap))));
}

/** The next local midnight after `now`, from the calendar date, so a 23- or 25-hour day still lands on 00:00. */
export function nextLocalMidnight(now: Date): Date {
  return new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
}

const zoneFormats = new Map<string, Intl.DateTimeFormat | null>();

/** Minutes the zone is ahead of UTC at `instant`, or null for a name Intl does not know (a Windows zone). */
function zoneOffset(instant: Date, tz: string): number | null {
  let f = zoneFormats.get(tz);
  if (f === undefined) {
    try {
      f = new Intl.DateTimeFormat('en-GB', { timeZone: tz, hourCycle: 'h23', year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', second: 'numeric' });
    } catch { f = null; }
    zoneFormats.set(tz, f);
  }
  if (!f) return null;
  const n = (type: string) => Number(f!.formatToParts(instant).find((p) => p.type === type)?.value);
  return Math.round((Date.UTC(n('year'), n('month') - 1, n('day'), n('hour'), n('minute'), n('second')) - instant.getTime() + instant.getMilliseconds()) / 60000);
}

/** An occurrence placed at the series' local wall-clock time, moved so it keeps the organiser's wall-clock time
 *  instead; a clock change the two zones do not share moves it by the difference. */
export function occurrenceInZone(local: Date, seriesStart: Date, tz: string | undefined): Date {
  if (!tz) return local;
  const now = zoneOffset(local, tz), then = zoneOffset(seriesStart, tz);
  if (now === null || then === null) return local;
  const localShift = seriesStart.getTimezoneOffset() - local.getTimezoneOffset();
  return new Date(local.getTime() + (localShift - (now - then)) * 60000);
}

const WDAY_ABBR = ['SU', 'MO', 'TU', 'WE', 'TH', 'FR', 'SA'] as const;

/** Whether `date` matches a BYDAY token such as "3TU" or "-1MO". */
export function matchesByDay(byDay: string, date: Date): boolean {
  const m = byDay.match(/^(-?\d+)(MO|TU|WE|TH|FR|SA|SU)$/);
  if (!m) return false;
  const n = parseInt(m[1]);
  const targetWday = WDAY_ABBR.indexOf(m[2] as typeof WDAY_ABBR[number]);
  if (date.getDay() !== targetWday) return false;
  const year = date.getFullYear(), month = date.getMonth(), day = date.getDate();
  if (n > 0) {
    const firstOffset = (targetWday - new Date(year, month, 1).getDay() + 7) % 7;
    return day === 1 + firstOffset + (n - 1) * 7;
  }
  const lastDay = new Date(year, month + 1, 0);
  const lastOffset = (lastDay.getDay() - targetWday + 7) % 7;
  return day === lastDay.getDate() - lastOffset;
}

/** Start of a recurring event's occurrence on `day`, or null when the series does not land on that day. */
export function occurrenceOn(event: Pick<CalendarEvent, 'start' | 'isAllDay' | 'sourceTzid' | 'recurrence' | 'changed'>, day: Date): Date | null {
  const { recurrence } = event;
  if (!recurrence) return null;

  const base = event.start;
  const baseDate = new Date(base.getFullYear(), base.getMonth(), base.getDate());
  const targetDate = new Date(day.getFullYear(), day.getMonth(), day.getDate());

  if (targetDate < baseDate) return null;

  if (recurrence.endDate) {
    const [ey, em, ed] = recurrence.endDate.split('-').map(Number);
    if (targetDate > new Date(ey, em - 1, ed)) return null;
  }

  const diffDays = Math.round((targetDate.getTime() - baseDate.getTime()) / 86400000);
  let occurs = false;

  switch (recurrence.freq) {
    case 'daily':
      occurs = diffDays % recurrence.interval === 0;
      break;
    case 'weekly': {
      // A day list ("MO,WE,FR") repeats in weeks counted from the Monday of the first week; the start always counts.
      const days = (recurrence.byDay ?? '').split(',').map((t) => WDAY_ABBR.indexOf(t.trim().slice(-2) as typeof WDAY_ABBR[number])).filter((d) => d >= 0);
      if (!days.length) { occurs = diffDays % (recurrence.interval * 7) === 0; break; }
      const week = Math.floor((diffDays + (baseDate.getDay() + 6) % 7) / 7);
      occurs = diffDays === 0 || (week % recurrence.interval === 0 && days.includes(targetDate.getDay()));
      break;
    }
    case 'monthly': {
      const monthDiff =
        (targetDate.getFullYear() - baseDate.getFullYear()) * 12 +
        (targetDate.getMonth() - baseDate.getMonth());
      if (monthDiff % recurrence.interval !== 0) break;
      occurs = recurrence.byDay
        ? matchesByDay(recurrence.byDay, targetDate)
        : targetDate.getDate() === baseDate.getDate();
      break;
    }
    case 'yearly': {
      const yearDiff = targetDate.getFullYear() - baseDate.getFullYear();
      if (yearDiff % recurrence.interval !== 0 || targetDate.getMonth() !== baseDate.getMonth()) break;
      occurs = recurrence.byDay
        ? matchesByDay(recurrence.byDay, targetDate)
        : targetDate.getDate() === baseDate.getDate();
      break;
    }
  }

  if (!occurs) return null;

  // Exception dates are single occurrences deleted from the series; a changed one shows at its changed time instead.
  const targetStr = `${targetDate.getFullYear()}-${String(targetDate.getMonth() + 1).padStart(2, '0')}-${String(targetDate.getDate()).padStart(2, '0')}`;
  if (recurrence.exdates?.includes(targetStr) || event.changed?.some((c) => c.date === targetStr)) return null;

  const local = new Date(targetDate);
  local.setHours(base.getHours(), base.getMinutes(), base.getSeconds(), 0);
  return event.isAllDay ? local : occurrenceInZone(local, base, event.sourceTzid);
}

/** The last day an event covers. An all-day end is either the next midnight, as iCalendar has it, or 23:59. */
export function lastDayOf(e: Pick<CalendarEvent, 'start' | 'end'>): Date {
  const last = new Date(Math.max(e.start.getTime(), e.end.getTime() - 1));
  return new Date(last.getFullYear(), last.getMonth(), last.getDate());
}
