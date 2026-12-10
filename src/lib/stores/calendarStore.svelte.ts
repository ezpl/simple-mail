/**
 * calendarStore.svelte.ts — Phase 2 calendar bridge.
 *
 * Same pattern as `mailStore.svelte.ts`: fire-and-forget actions for
 * `save_calendar_event`, `delete_calendar_event`, `sync_calendars`; subscribers
 * for `calendar:event-upserted`, `calendar:event-removed`, `calendar:sync-completed`.
 */

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from './safeListen';
import { incNetwork, decNetwork, type Activity } from '$lib/networkActivity.svelte';
import type { CalendarEvent } from '$lib/types';
import { invitationTexts } from '$lib/inviteText';

export interface CalendarEventUpsertedEvent {
  accountId: string;
  requestedId: string;
  event: CalendarEvent;
  seq: number;
}

export interface CalendarEventRemovedEvent {
  accountId: string;
  eventId: string;
  seq: number;
}

/** What a save, delete or retry sent to a meeting's attendees, and what it could not send. */
export interface CalendarInvitationResultEvent {
  accountId: string;
  eventId: string;
  title: string;
  invited: string[];
  updated: string[];
  cancelled: string[];
  failed: string[];
  /** Those of `failed` whose message is sent again with the outbox. */
  retrying?: string[];
  /** [code, detail]: invalidAddress, lineBreak, notConfigured, unreachable, rejected, failed. */
  error: [string, string] | null;
}

export async function subscribeInvitationResult(handler: (ev: CalendarInvitationResultEvent) => void): Promise<UnlistenFn> {
  return listen<CalendarInvitationResultEvent>('calendar:invitation-result', (event) => handler(event.payload));
}

export interface CalendarSyncCompletedEvent {
  accountId: string;
  ok: boolean;
  newCount: number;
  updatedCount: number;
  deletedCount: number;
  error: string | null;
  seq: number;
}

// ── In-flight bookkeeping ───────────────────────────────
// Per-operation key. Body-fetched / preview-style ops are scoped by entity
// id; sync is scoped by account id.

const inFlightCounts = new Map<string, number>();
const seqKey = (scope: string, id: string) => `${scope}:${id}`;

/** Network-activity tokens per op key, so an echo releases its own entry. */
const activityTokens = new Map<string, number[]>();

function incOp(key: string, activity: Activity) {
  inFlightCounts.set(key, (inFlightCounts.get(key) ?? 0) + 1);
  activityTokens.set(key, [...(activityTokens.get(key) ?? []), incNetwork(activity)]);
}

function decOp(key: string) {
  const next = (inFlightCounts.get(key) ?? 0) - 1;
  if (next <= 0) inFlightCounts.delete(key); else inFlightCounts.set(key, next);
  const list = activityTokens.get(key);
  const token = list?.shift();
  if (list && list.length === 0) activityTokens.delete(key);
  decNetwork(token);
}

// ── Subscriptions ───────────────────────────────────────

export type EventUpsertedHandler = (ev: CalendarEventUpsertedEvent) => void;
export type EventRemovedHandler = (ev: CalendarEventRemovedEvent) => void;
export type CalSyncCompletedHandler = (ev: CalendarSyncCompletedEvent) => void;

export async function subscribeEventUpserted(handler: EventUpsertedHandler): Promise<UnlistenFn> {
  return listen<CalendarEventUpsertedEvent>('calendar:event-upserted', (event) => {
    const ev = event.payload;
    const k = seqKey('event', ev.requestedId);
    if (inFlightCounts.has(k)) decOp(k);
    handler(ev);
  });
}

export async function subscribeEventRemoved(handler: EventRemovedHandler): Promise<UnlistenFn> {
  return listen<CalendarEventRemovedEvent>('calendar:event-removed', (event) => {
    const ev = event.payload;
    const k = seqKey('event', ev.eventId);
    if (inFlightCounts.has(k)) decOp(k);
    handler(ev);
  });
}

export async function subscribeCalendarSyncCompleted(handler: CalSyncCompletedHandler): Promise<UnlistenFn> {
  return listen<CalendarSyncCompletedEvent>('calendar:sync-completed', (event) => {
    const ev = event.payload;
    const k = seqKey('sync', ev.accountId);
    if (inFlightCounts.has(k)) decOp(k);
    handler(ev);
  });
}

// ── Actions (fire-and-forget) ───────────────────────────

export interface SaveCalendarEventArgs {
  accountId: string;
  eventId: string;
  title: string;
  start: string;
  end: string;
  location?: string;
  description?: string;
  isAllDay: boolean;
  calendarId: string;
  attendees: { name: string; email: string; initials: string; color: string; role: string; status?: string }[];
  recurrence?: { freq: string; interval: number; endDate?: string; byDay?: string; exdates?: string[] };
  isOnlineMeeting: boolean;
  meetingUrl?: string;
  alertMinutes?: number;
  /** Someone else's meeting: saved with them as organiser, never mailed to the attendees. */
  organizer?: { name: string; email: string; initials: string; color: string; role: string };
  /** UID for a new event, so an invitation or imported event keeps its own. */
  uid?: string;
  /** False files the event without mailing its attendees (an import, a filed invitation, an answer). */
  notify?: boolean;
  /** The SEQUENCE a filed invitation carried. */
  sequence?: number;
  /** The organiser's time zone and a filed invitation's DTSTAMP; absent keeps the stored ones. */
  sourceTzid?: string;
  dtstamp?: string | null;
}

/** Resolves true once the backend has stored the event, false when it refused. */
export function fireSaveCalendarEvent(args: SaveCalendarEventArgs): Promise<boolean> {
  const k = seqKey('event', args.eventId);
  incOp(k, { kind: 'caldav', accountId: args.accountId });
  return invoke('save_calendar_event', {
    accountId: args.accountId,
    eventId: args.eventId,
    title: args.title,
    start: args.start,
    end: args.end,
    location: args.location ?? null,
    description: args.description ?? null,
    isAllDay: args.isAllDay,
    calendarId: args.calendarId,
    attendees: args.attendees,
    recurrence: args.recurrence ?? null,
    isOnlineMeeting: args.isOnlineMeeting,
    meetingUrl: args.meetingUrl ?? null,
    alertMinutes: args.alertMinutes ?? null,
    organizer: args.organizer ?? null,
    uid: args.uid ?? null,
    notify: args.notify ?? null,
    sequence: args.sequence ?? null,
    sourceTzid: args.sourceTzid ?? null,
    dtstamp: args.dtstamp ?? null,
    texts: invitationTexts({ start: new Date(args.start), end: new Date(args.end), isAllDay: args.isAllDay, recurrence: args.recurrence as CalendarEvent['recurrence'] }),
  }).then(() => true, (err) => {
    console.error('save_calendar_event rejected:', err);
    decOp(k);
    return false;
  });
}

/** `event` gives the cancellation its texts; without it the cancellation is in English. */
export function fireDeleteCalendarEvent(accountId: string, eventId: string, event?: CalendarEvent): void {
  const k = seqKey('event', eventId);
  incOp(k, { kind: 'caldav', accountId });
  const texts = event ? invitationTexts(event) : null;
  invoke('delete_calendar_event', { accountId, eventId, texts }).catch((err) => {
    console.error('delete_calendar_event rejected:', err);
    decOp(k);
  });
}

export function fireSyncCalendars(accountId: string): void {
  const k = seqKey('sync', accountId);
  incOp(k, { kind: 'caldav', accountId });
  invoke('sync_calendars', { accountId }).catch((err) => {
    console.error('sync_calendars rejected:', err);
    decOp(k);
  });
}

