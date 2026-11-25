// Regional format: the computer's settings from the backend, the overrides
// chosen in Settings, and the effective values all formatting reads.
// ISO 8601 week rules and the webview's default locale until the backend answers or outside Tauri.

import { loadSetting } from '$lib/data/dataService';
import { fireSetSetting } from '$lib/stores/settingsStore.svelte';

/** 0 = week holding 1 January, 1 = first full week, 2 = first week with four days. */
export type FirstWeekRule = 0 | 1 | 2;

export interface RegionalValues {
  /** BCP 47 locale for date, time and number formatting. */
  locale: string;
  /** First day of the week on the getDay() scale (0 = Sunday). */
  firstDay: number;
  firstWeek: FirstWeekRule;
  /** Short date pattern such as `dd.MM.yyyy`; empty means the locale's own numeric date. */
  dateFormat: string;
  hour12: boolean;
}

/** Overrides chosen in Settings; null means the computer setting. */
export interface RegionalOverrides {
  firstDay: number | null;
  firstWeek: FirstWeekRule | null;
  dateFormat: string | null;
  hour12: boolean | null;
  showWeekNumbers: boolean;
}

const browserLocale = new Intl.DateTimeFormat().resolvedOptions().locale;

function localeHour12(loc: string): boolean {
  const cycle = new Intl.DateTimeFormat(loc, { hour: 'numeric' }).resolvedOptions().hourCycle;
  return cycle === 'h12' || cycle === 'h11';
}

let computer = $state<RegionalValues>({
  locale: browserLocale,
  firstDay: 1,
  firstWeek: 2,
  dateFormat: '',
  hour12: localeHour12(browserLocale),
});

let overrides = $state<RegionalOverrides>({
  firstDay: null,
  firstWeek: null,
  dateFormat: null,
  hour12: null,
  showWeekNumbers: false,
});

export function computerRegional(): RegionalValues {
  return computer;
}

export function regionalOverrides(): RegionalOverrides {
  return overrides;
}

export function formatLocale(): string {
  return computer.locale;
}

export function firstDayOfWeek(): number {
  return overrides.firstDay ?? computer.firstDay;
}

export function firstWeekRule(): FirstWeekRule {
  return overrides.firstWeek ?? computer.firstWeek;
}

export function dateFormatPattern(): string {
  return overrides.dateFormat ?? computer.dateFormat;
}

export function useHour12(): boolean {
  return overrides.hour12 ?? computer.hour12;
}

export function showWeekNumbers(): boolean {
  return overrides.showWeekNumbers;
}

const KEYS = {
  firstDay: 'regional.firstDay',
  firstWeek: 'regional.firstWeek',
  dateFormat: 'regional.dateFormat',
  hour12: 'regional.timeFormat',
  showWeekNumbers: 'regional.showWeekNumbers',
} as const;

/** Store one override; null returns the setting to the computer's value. */
export function setRegionalOverride<K extends keyof RegionalOverrides>(key: K, value: RegionalOverrides[K]): void {
  overrides[key] = value;
  const stored =
    value === null ? ''
    : key === 'hour12' ? (value ? '12' : '24')
    : String(value);
  fireSetSetting(KEYS[key], stored);
}

export async function loadRegional(): Promise<void> {
  if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) return;
  const { invoke } = await import('@tauri-apps/api/core');
  const r = await invoke<{ locale: string; firstDay: number; firstWeek: FirstWeekRule; shortDate: string; shortTime: string }>('regional_settings');
  const loc = r.locale && Intl.DateTimeFormat.supportedLocalesOf(r.locale).length ? r.locale : browserLocale;
  computer = {
    locale: loc,
    firstDay: (r.firstDay + 1) % 7, // Monday = 0 in Windows, Sunday = 0 in getDay()
    firstWeek: r.firstWeek,
    dateFormat: r.shortDate,
    // In a Windows time pattern 'h' is the 12-hour clock and 'H' the 24-hour clock.
    hour12: r.shortTime ? /h/.test(r.shortTime.replace(/'[^']*'/g, '')) : localeHour12(loc),
  };

  const [firstDay, firstWeek, dateFormat, timeFormat, weekNumbers] = await Promise.all(
    Object.values(KEYS).map((k) => loadSetting(k)),
  );
  overrides = {
    firstDay: firstDay ? Number(firstDay) : null,
    firstWeek: firstWeek ? (Number(firstWeek) as FirstWeekRule) : null,
    dateFormat: dateFormat || null,
    hour12: timeFormat === '12' ? true : timeFormat === '24' ? false : null,
    showWeekNumbers: weekNumbers === 'true',
  };
}
