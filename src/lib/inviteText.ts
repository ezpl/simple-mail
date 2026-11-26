// Plain-text labels for an invitation's time and repeat rule, in the regional format.
import type { CalendarInvite } from '$lib/types';
import { formatRegional, formatShortDate, formatTime, formatTimeRange } from '$lib/utils';
import { t } from '$lib/i18n/index.svelte';

/** "Tuesday, 16 September 2026, 14:00 – 15:00" — or just the day for all-day events. */
export function inviteWhen(invite: CalendarInvite): string {
  const start = new Date(invite.start);
  const end = new Date(invite.end);
  if (isNaN(start.getTime())) return invite.start;
  const day = formatRegional(start, { weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' });
  if (invite.isAllDay) return `${day} · ${t('invite.allDay')}`;
  if (isNaN(end.getTime())) return `${day}, ${formatTime(start)}`;
  // A meeting that runs past midnight needs the end date spelled out too.
  if (start.toDateString() !== end.toDateString()) {
    return `${day}, ${formatTime(start)} – ${formatRegional(end, { month: 'long', day: 'numeric' })}, ${formatTime(end)}`;
  }
  return `${day}, ${formatTimeRange(start, end)}`;
}

export function inviteRepeats(invite: CalendarInvite): string {
  const r = invite.recurrence;
  if (!r) return '';
  const every = r.interval > 1 ? t('invite.repeatsEvery', { interval: r.interval, freq: t(`invite.freq.${r.freq}`) })
                               : t(`invite.repeats.${r.freq}`);
  return r.endDate ? `${every} · ${t('invite.until', { date: formatShortDate(new Date(r.endDate + 'T12:00:00')) })}` : every;
}
