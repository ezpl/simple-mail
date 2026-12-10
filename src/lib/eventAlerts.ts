/**
 * eventAlerts.ts — Calendar event notification scheduler.
 *
 * Maintains a sorted FIFO queue of upcoming event alerts. When the next alert
 * time arrives, fires an OS notification via the Web Notification API. The
 * queue is rebuilt whenever events change (add/edit/delete/sync).
 */

import type { CalendarEvent } from '$lib/types';
import { formatTime } from '$lib/utils';
import { occurrenceOn } from '$lib/calendarTime';

interface AlertEntry {
  eventId: string;       // base event id
  instanceKey: string;   // unique key: eventId or eventId + instance date
  title: string;
  location?: string;
  alertTime: number;     // ms timestamp when notification should fire
  eventStart: Date;
}

let queue: AlertEntry[] = [];
let timerId: ReturnType<typeof setTimeout> | null = null;
let firedKeys = new Set<string>();  // avoid re-firing after rebuild

/** Request notification permission (call once on app startup). */
export function requestNotificationPermission() {
  if (typeof Notification !== 'undefined' && Notification.permission === 'default') {
    Notification.requestPermission();
  }
}

/** Rebuild the alert queue from all calendar events across all accounts. */
export function rebuildAlertQueue(allEvents: CalendarEvent[]) {
  const now = Date.now();
  const horizon = now + 7 * 24 * 60 * 60 * 1000; // look ahead 7 days
  const entries: AlertEntry[] = [];

  for (const event of allEvents) {
    if (event.alertMinutes == null) continue;

    if (event.recurrence) {
      // Generate upcoming instances within the horizon
      const instances = expandRecurringInstances(event, now, horizon);
      for (const inst of instances) {
        const alertTime = inst.start.getTime() - event.alertMinutes * 60000;
        if (alertTime <= now) continue;
        const dateStr = formatDateKey(inst.start);
        const key = `${event.id}_${dateStr}`;
        if (firedKeys.has(key)) continue;
        entries.push({
          eventId: event.id,
          instanceKey: key,
          title: event.title,
          location: event.location,
          alertTime,
          eventStart: inst.start,
        });
      }
      // A moved occurrence is not on its original date, so the expansion skips it; it alerts at its new time.
      for (const c of event.changed ?? []) {
        const alertTime = c.start.getTime() - event.alertMinutes * 60000;
        if (alertTime <= now || alertTime > horizon) continue;
        const key = `${event.id}_moved_${c.date}`;
        if (firedKeys.has(key)) continue;
        entries.push({ eventId: event.id, instanceKey: key, title: c.title, location: c.location, alertTime, eventStart: c.start });
      }
    } else {
      const alertTime = event.start.getTime() - event.alertMinutes * 60000;
      if (alertTime <= now) continue;
      if (alertTime > horizon) continue;
      const key = event.id;
      if (firedKeys.has(key)) continue;
      entries.push({
        eventId: event.id,
        instanceKey: key,
        title: event.title,
        location: event.location,
        alertTime,
        eventStart: event.start,
      });
    }
  }

  // Sort by alert time (earliest first)
  entries.sort((a, b) => a.alertTime - b.alertTime);
  queue = entries;

  scheduleNext();
}

/** Stop the scheduler and clear the queue. */
export function clearAlertQueue() {
  if (timerId != null) {
    clearTimeout(timerId);
    timerId = null;
  }
  queue = [];
  firedKeys.clear();
}

// ── Internal ────────────────────────────────────────────

function scheduleNext() {
  if (timerId != null) {
    clearTimeout(timerId);
    timerId = null;
  }

  if (queue.length === 0) return;

  const next = queue[0];
  const delay = Math.max(0, next.alertTime - Date.now());

  timerId = setTimeout(() => {
    timerId = null;
    fireAlert(next);
    queue.shift();
    firedKeys.add(next.instanceKey);
    scheduleNext();
  }, delay);
}

function fireAlert(entry: AlertEntry) {
  if (typeof Notification === 'undefined') return;
  if (Notification.permission !== 'granted') return;

  const timeStr = formatTime(entry.eventStart);
  const body = entry.location
    ? `${timeStr} — ${entry.location}`
    : timeStr;

  new Notification(entry.title, { body, icon: undefined });
}

function formatDateKey(d: Date): string {
  return `${d.getFullYear()}${String(d.getMonth() + 1).padStart(2, '0')}${String(d.getDate()).padStart(2, '0')}T${String(d.getHours()).padStart(2, '0')}${String(d.getMinutes()).padStart(2, '0')}${String(d.getSeconds()).padStart(2, '0')}`;
}

/** Concrete instances of a recurring event whose alert falls after `startMs` and that start by `endMs`. */
function expandRecurringInstances(event: CalendarEvent, startMs: number, endMs: number): { start: Date; end: Date }[] {
  const duration = event.end.getTime() - event.start.getTime();
  const alertLead = (event.alertMinutes ?? 0) * 60000;
  const results: { start: Date; end: Date }[] = [];
  const first = new Date(startMs - alertLead);
  for (let day = new Date(first.getFullYear(), first.getMonth(), first.getDate()); day.getTime() <= endMs; day.setDate(day.getDate() + 1)) {
    const instStart = occurrenceOn(event, day);
    if (instStart && instStart.getTime() - alertLead > startMs && instStart.getTime() <= endMs) {
      results.push({ start: instStart, end: new Date(instStart.getTime() + duration) });
    }
  }
  return results;
}
