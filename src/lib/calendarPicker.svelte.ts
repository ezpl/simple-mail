// The calendar pickers: writable calendars under their account, the last used one preselected.
import { loadSetting, saveSetting } from '$lib/data/dataService';
import type { AccountGroup, CalendarCategory } from '$lib/types';

const SETTING = 'calendar.lastUsed';
let lastUsed = $state('');

export const loadLastCalendar = () => loadSetting(SETTING).then((v) => { if (v) lastUsed = v; }).catch(() => {});

export const calendarKey = (c: CalendarCategory | undefined) => (c ? `${c.accountId ?? ''}|${c.id}` : '');

export function rememberCalendar(key: string) {
  if (!key) return;
  lastUsed = key;
  saveSetting(SETTING, key).catch(() => {});
}

/** A calendar on a server (CalDAV or Google), not a local one. */
export const onServer = (c: CalendarCategory) => c.id.startsWith('http');

/** Where a new event starts: the last used calendar while it is writable and shown, else the server's default
 *  calendar, else the first server calendar, else the first writable one. */
export function preferredCalendar(categories: CalendarCategory[]): string {
  const writable = categories.filter((c) => !c.readOnly);
  const shown = writable.filter((c) => c.visible);
  return calendarKey(
    shown.find((c) => calendarKey(c) === lastUsed) ?? shown.find((c) => onServer(c) && c.isDefault) ?? shown.find(onServer) ?? shown[0] ?? writable[0],
  );
}

/** Options with a header per account where there are several. A read-only calendar is listed only
 *  while it is the current one, so that its name still shows. */
export function calendarPickerOptions(categories: CalendarCategory[], groups: AccountGroup[], current: string, name = (c: CalendarCategory) => c.name) {
  const listed = categories.filter((c) => !c.readOnly || calendarKey(c) === current);
  const option = (c: CalendarCategory) => ({ value: calendarKey(c), label: name(c) });
  if (!groups.length) return listed.map(option);
  return groups.flatMap((g) => {
    const own = listed.filter((c) => c.accountId === g.id);
    return own.length ? [{ value: g.id, label: g.label, disabled: true, heading: true }, ...own.map(option)] : [];
  });
}
