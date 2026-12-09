// Reminders on starred messages: the store, the suggested times and the notification when one falls due.
// Keyed by Message-ID (the local id where a message has none); stored by the backend and carried by the
// settings sync.

import { invoke } from '@tauri-apps/api/core';
import type { Email } from '$lib/types';
import { formatRegional } from '$lib/utils';

/** Where a working day starts: the hour every morning suggestion uses. */
export const WORKDAY_START_HOUR = 8;
const EVENING_HOUR = 18;
const WEEKEND_HOUR = 9;
/** "Later today" is left out when three hours on would pass this hour. */
const LATE_EVENING_HOUR = 21;

interface StoredReminder {
  messageId: string;
  dueAt: string;
  emailId: string | null;
  loginId: string | null;
  subject: string | null;
  fromName: string | null;
  fromEmail: string | null;
  isStarred: boolean;
}

/** Due time per reminder key, as milliseconds. */
export const reminders = $state<Record<string, number>>({});

export const reminderKey = (e: Pick<Email, 'id' | 'messageId'>) => e.messageId || e.id;

export function dueOf(e: Pick<Email, 'id' | 'messageId'>): Date | null {
  const ms = reminders[reminderKey(e)];
  return ms === undefined ? null : new Date(ms);
}

export function isDue(e: Pick<Email, 'id' | 'messageId' | 'isStarred'>, now: number = Date.now()): boolean {
  const ms = reminders[reminderKey(e)];
  return e.isStarred && ms !== undefined && ms <= now;
}

/** Order of the Starred view: due first, then upcoming by time, then those without a time, newest first. */
export function starredOrder(a: Email, b: Email): number {
  const now = Date.now();
  const rank = (e: Email) => {
    const ms = reminders[reminderKey(e)];
    return ms === undefined ? 2 : ms <= now ? 0 : 1;
  };
  const ra = rank(a), rb = rank(b);
  if (ra !== rb) return ra - rb;
  if (ra < 2) return reminders[reminderKey(a)] - reminders[reminderKey(b)];
  return new Date(b.date).getTime() - new Date(a.date).getTime();
}

export function setReminder(key: string, due: Date | null) {
  if (due) reminders[key] = due.getTime();
  else delete reminders[key];
  invoke('star_reminder_set', { messageId: key, dueAt: due ? due.toISOString() : null })
    .catch(() => {})
    .finally(() => void refresh());
}

/** Forget reminders the backend has already dropped (their messages were deleted). */
export function forgetReminders(keys: string[]) {
  for (const k of keys) delete reminders[k];
}

// ── Suggested times ─────────────────────────────────────

export type SuggestionId = 'laterToday' | 'tonight' | 'tomorrow' | 'weekend' | 'nextWeek' | 'month';

function at(base: Date, dayOffset: number, hour: number): Date {
  return new Date(base.getFullYear(), base.getMonth(), base.getDate() + dayOffset, hour, 0, 0, 0);
}

/** The suggestions that make sense now, each with the time it sets. */
export function suggestions(now: Date = new Date()): { id: SuggestionId; at: Date }[] {
  const out: { id: SuggestionId; at: Date }[] = [];
  const later = new Date(now.getTime() + 3 * 3600_000);
  later.setSeconds(0, 0);
  later.setMinutes(Math.ceil(later.getMinutes() / 5) * 5);
  if (later.getDate() === now.getDate() && later.getHours() < LATE_EVENING_HOUR) out.push({ id: 'laterToday', at: later });
  if (now.getHours() < EVENING_HOUR) out.push({ id: 'tonight', at: at(now, 0, EVENING_HOUR) });
  out.push({ id: 'tomorrow', at: at(now, 1, WORKDAY_START_HOUR) });
  const day = now.getDay();
  if (day !== 6 && day !== 0) out.push({ id: 'weekend', at: at(now, 6 - day, WEEKEND_HOUR) });
  out.push({ id: 'nextWeek', at: at(now, ((8 - day) % 7) || 7, WORKDAY_START_HOUR) });
  // The same day next month, or its last day when that month is shorter.
  const lastDay = new Date(now.getFullYear(), now.getMonth() + 2, 0).getDate();
  out.push({ id: 'month', at: new Date(now.getFullYear(), now.getMonth() + 1, Math.min(now.getDate(), lastDay), WORKDAY_START_HOUR) });
  return out;
}

/** Day and time in the regional format; the date is added beyond the coming week. */
export function formatReminder(d: Date, now: Date = new Date()): string {
  const far = d.getTime() - now.getTime() > 6 * 86400_000 || d.getTime() < now.getTime() - 86400_000;
  return formatRegional(d, far
    ? { weekday: 'short', day: 'numeric', month: 'short', hour: 'numeric', minute: '2-digit' }
    : { weekday: 'short', hour: 'numeric', minute: '2-digit' });
}

// ── Notifications ───────────────────────────────────────

/** What a notification click opens. */
export interface ReminderTarget { emailId: string; loginId: string }

let onOpen: ((target: ReminderTarget) => void) | null = null;
let timer: ReturnType<typeof setTimeout> | null = null;
/** Reminders already announced in this run, with the due time announced; a new time announces again. */
const announced = new Map<string, number>();

/** Load the reminders, announce those due (also those that fell due while the app was closed) and
 *  wait for the next. */
export async function startReminders(open: (target: ReminderTarget) => void) {
  onOpen = open;
  await refresh();
}

async function refresh() {
  let rows: StoredReminder[];
  try {
    rows = await invoke<StoredReminder[]>('star_reminders_list');
  } catch {
    return;
  }
  const seen = new Set<string>();
  for (const r of rows) {
    const ms = Date.parse(r.dueAt);
    if (Number.isNaN(ms)) continue;
    reminders[r.messageId] = ms;
    seen.add(r.messageId);
  }
  for (const k of Object.keys(reminders)) if (!seen.has(k)) delete reminders[k];
  announce(rows);
}

function announce(rows: StoredReminder[]) {
  if (timer) clearTimeout(timer);
  timer = null;
  const now = Date.now();
  let next = Infinity;
  for (const r of rows) {
    const ms = Date.parse(r.dueAt);
    if (!r.isStarred || !r.emailId || !r.loginId || Number.isNaN(ms)) continue;
    if (ms > now) { next = Math.min(next, ms); continue; }
    if (announced.get(r.messageId) === ms) continue;
    announced.set(r.messageId, ms);
    notify(r, { emailId: r.emailId, loginId: r.loginId });
  }
  // setTimeout holds at most about 24 days; a later reminder is looked at again then.
  if (next !== Infinity) timer = setTimeout(() => void refresh(), Math.min(next - now + 500, 2 ** 31 - 1));
}

function notify(r: StoredReminder, target: ReminderTarget) {
  if (typeof Notification === 'undefined' || Notification.permission !== 'granted') return;
  const n = new Notification(r.fromName || r.fromEmail || '', { body: r.subject ?? '', tag: `star-reminder:${r.messageId}` });
  n.onclick = () => {
    window.focus();
    onOpen?.(target);
    n.close();
  };
}
