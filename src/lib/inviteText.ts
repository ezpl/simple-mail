// Plain-text labels for an invitation's time and repeat rule, in the regional format.
import type { CalendarInvite } from '$lib/types';
import { formatRegional, formatShortDate, formatTime, formatTimeRange } from '$lib/utils';
import { t } from '$lib/i18n/index.svelte';
import { lastDayOf } from '$lib/calendarTime';
import { formatLocale } from '$lib/regional.svelte';

/** "Tuesday, 16 September 2026, 14:00 – 15:00" — or just the day for all-day events. */
export function inviteWhen(invite: Pick<CalendarInvite, 'start' | 'end' | 'isAllDay'>): string {
  const start = new Date(invite.start);
  const end = new Date(invite.end);
  if (isNaN(start.getTime())) return invite.start;
  const day = formatRegional(start, { weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' });
  if (invite.isAllDay) {
    const last = isNaN(end.getTime()) ? start : lastDayOf({ start, end });
    const until = last.toDateString() === start.toDateString() ? '' : ` – ${formatRegional(last, { weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' })}`;
    return `${day}${until} · ${t('invite.allDay')}`;
  }
  if (isNaN(end.getTime())) return `${day}, ${formatTime(start)}`;
  // A meeting that runs past midnight needs the end date spelled out too.
  if (start.toDateString() !== end.toDateString()) {
    return `${day}, ${formatTime(start)} – ${formatRegional(end, { month: 'long', day: 'numeric' })}, ${formatTime(end)}`;
  }
  return `${day}, ${formatTimeRange(start, end)}`;
}

export function inviteRepeats(invite: Pick<CalendarInvite, 'recurrence'>): string {
  const r = invite.recurrence;
  if (!r) return '';
  const every = r.interval > 1 ? t('invite.repeatsEvery', { interval: r.interval, freq: t(`invite.freq.${r.freq}`) })
                               : t(`invite.repeats.${r.freq}`);
  return r.endDate ? `${every} · ${t('invite.until', { date: formatShortDate(new Date(r.endDate + 'T12:00:00')) })}` : every;
}

/** The computer's zone in the regional language, such as "Central European Time", else its IANA name. */
function zoneName(at: Date): string {
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  try {
    const part = new Intl.DateTimeFormat(formatLocale(), { timeZone: zone, timeZoneName: 'longGeneric' })
      .formatToParts(at).find((p) => p.type === 'timeZoneName');
    return part?.value ?? zone;
  } catch {
    return zone;
  }
}

/** Texts for a sent invitation, update or cancellation, in the app's language and regional format. */
export function invitationTexts(ev: { start: Date; end: Date; isAllDay: boolean; recurrence?: CalendarInvite['recurrence'] }) {
  const start = new Date(ev.start);
  const end = new Date(ev.end);
  let when = inviteWhen({ start: start.toISOString(), end: end.toISOString(), isAllDay: ev.isAllDay });
  const lastDay = new Date(end.getTime() - 1);
  if (ev.isAllDay && lastDay.toDateString() !== start.toDateString()) {
    const day = (d: Date) => formatRegional(d, { weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' });
    when = `${day(start)} – ${day(lastDay)} · ${t('invite.allDay')}`;
  }
  if (!ev.isAllDay) when = t('invitation.inZone', { when, zone: zoneName(start) });
  const repeats = inviteRepeats({ recurrence: ev.recurrence });
  return {
    subjectNew: t('invitation.subjectNew'),
    subjectUpdate: t('invitation.subjectUpdate'),
    subjectCancel: t('invitation.subjectCancel'),
    headingNew: t('invitation.headingNew'),
    headingUpdate: t('invitation.headingUpdate'),
    headingCancel: t('invitation.headingCancel'),
    whenLabel: t('invite.when'),
    whereLabel: t('invite.where'),
    when: repeats ? `${when} · ${repeats}` : when,
  };
}

/** Letters and digits only, without list markers and link addresses, so HTML and plain text of one wording compare equal. */
function comparable(text: string): string {
  return text
    .replace(/<(https?:|mailto:|tel:)[^>\s]*>/gi, ' ')
    .replace(/^[ \t ]*(?:[-*•·▪◦§]|o(?=[ \t ])|\d{1,3}[.)](?=\s))[ \t ]*/gm, '')
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, '');
}

/** Whether the mail body already shows the invitation's description. */
export function bodyShowsText(bodyHtml: string | undefined, description: string): boolean {
  const wanted = comparable(description);
  if (!bodyHtml || !wanted) return false;
  const lined = bodyHtml.replace(/<\/?(br|p|div|li|tr|td|th|h[1-6]|blockquote)\b[^>]*>/gi, '$&\n');
  // An inert document: nothing in it loads or runs.
  const doc = new DOMParser().parseFromString(lined, 'text/html');
  doc.querySelectorAll('style, script').forEach((e) => e.remove());
  return comparable(doc.body.textContent ?? '').includes(wanted);
}
