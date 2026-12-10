// How far back mail and past calendar events are shown: "2 year" and the like, or '' for everything.
// A display filter only; nothing is deleted and sync is unchanged.

import { loadSetting } from '$lib/data/dataService';
import { fireSetSetting } from '$lib/stores/settingsStore.svelte';

export const SINCE_UNITS = ['day', 'week', 'month', 'year'] as const;
export type SinceUnit = (typeof SINCE_UNITS)[number];
export type SinceKind = 'mail' | 'calendar';

export const shownSince = $state<Record<SinceKind, string>>({ mail: '', calendar: '' });

export async function loadShownSince(): Promise<void> {
  const [mail, calendar] = await Promise.all([loadSetting('shownSince.mail'), loadSetting('shownSince.calendar')]);
  shownSince.mail = mail ?? '';
  shownSince.calendar = calendar ?? '';
}

export function setShownSince(kind: SinceKind, value: string): void {
  shownSince[kind] = value;
  fireSetSetting(`shownSince.${kind}`, value);
}

/** The stored value read as count and unit; null for everything. */
export function parseSince(value: string): { count: number; unit: SinceUnit } | null {
  const [n, unit] = value.split(' ');
  const count = Math.floor(Number(n));
  return count >= 1 && (SINCE_UNITS as readonly string[]).includes(unit) ? { count, unit: unit as SinceUnit } : null;
}

/** Local midnight `count` units before today; null where everything is shown. */
export function sinceDate(value: string, now = new Date()): Date | null {
  const s = parseSince(value);
  if (!s) return null;
  const d = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  if (s.unit === 'day') d.setDate(d.getDate() - s.count);
  else if (s.unit === 'week') d.setDate(d.getDate() - 7 * s.count);
  else if (s.unit === 'month') d.setMonth(d.getMonth() - s.count);
  else d.setFullYear(d.getFullYear() - s.count);
  return d;
}
