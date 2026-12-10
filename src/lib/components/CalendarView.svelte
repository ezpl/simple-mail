<script lang="ts">
  import { resizableDialog } from '$lib/resizableDialog';
  import type { AccountGroup, AccountHeadActions, CalendarEvent, CalendarCategory, CalendarViewMode, EventAttendee, FullContact } from '$lib/types';
  import AccountHead from './AccountHead.svelte';
  import { shownSince, sinceDate } from '$lib/shownSince.svelte';
  import { contactColour } from '$lib/contactColour';
  import {
    getWeekDays,
    getMonthGrid,
    isSameDay,
    formatTime,
    formatTimeRange,
    formatDayHeader,
    formatMonthYear,
    formatRegional,
    formatShortDate,
    weekdayNames,
    weekNumber,
  } from '$lib/utils';
  import { draggedStartMinutes, endAfterStartChange, minutesAtY, oneHourFrom, occurrenceOn, lastDayOf } from '$lib/calendarTime';
  import { clockNow, clockToday } from '$lib/clock.svelte';
  import { flushSync, untrack } from 'svelte';
  import { open as shellOpen } from '@tauri-apps/plugin-shell';
  import { t, locale } from '$lib/i18n/index.svelte';
  import { firstDayOfWeek, firstWeekRule, showWeekNumbers, formatLocale } from '$lib/regional.svelte';
  import DatePicker from './DatePicker.svelte';
  import Select from './Select.svelte';
  import { calendarKey, calendarPickerOptions, preferredCalendar, rememberCalendar } from '$lib/calendarPicker.svelte';
  import TimePicker from './TimePicker.svelte';
  import type { LinkedMail } from '$lib/data/dataService';

  interface Props {
    events: CalendarEvent[];
    categories: CalendarCategory[];
    viewMode: CalendarViewMode;
    contacts?: FullContact[];
    /** `accountId` is the chosen calendar's account; a saved event whose calendar changed moves there. */
    onSaveEvent?: (event: CalendarEvent, accountId?: string) => void;
    /** A copy of a saved event in the chosen calendar, of any account. */
    onDuplicateEvent?: (eventId: string, accountId: string | undefined, calendarId: string) => void;
    onDeleteEvent?: (eventId: string, instanceDate?: string, deleteMode?: 'single' | 'future' | 'all') => void;
    requestNewEvent?: number;
    onResetNewEvent?: () => void;
    /** A new event opened filled in: a meeting with a contact, or the AI service's suggestion from a message
     *  (its own id, local start and end as "YYYY-MM-DDTHH:MM" or a date, place and calendar). */
    prefillMeeting?: { title: string; attendees: EventAttendee[]; id?: string; start?: string; end?: string; allDay?: boolean; location?: string; calendarKey?: string } | null;
    onResetPrefillMeeting?: () => void;
    searchQuery?: string;
    calFocusedPane?: 'none' | 'cal-sidebar' | 'cal-main';
    calInnerPane?: 'none' | 'cal-list-inner' | 'cal-mini-inner' | 'cal-main-inner';
    onFocusPaneRequest?: (pane: 'cal-list-inner'| 'cal-mini-inner' | 'cal-main') => void;
    /** Change the user's answer to someone else's meeting. */
    onRespondEvent?: (event: CalendarEvent, response: 'accepted' | 'declined' | 'tentative' | 'followed', comment?: string) => Promise<boolean | undefined> | void;
    /** The meeting was declined but is kept to follow. */
    isFollowed?: (event: CalendarEvent) => boolean;
    /** A calendar was shown or hidden. */
    onVisibilityChange?: () => void;
    /** The account's own addresses, lower case: an organiser not among them makes an event an invitation. */
    ownAddresses?: string[];
    /** One header per account above its calendars; empty with a single account. */
    accountGroups?: AccountGroup[];
    accountHead?: AccountHeadActions;
    /** The mail and tickets linked to an event, shown in its details. */
    loadLinkedMail?: (eventId: string) => Promise<LinkedMail[]>;
    onOpenLinkedAttachment?: (mail: LinkedMail, index: number) => void;
  }

  let { events, categories, viewMode, contacts = [], onSaveEvent, onDuplicateEvent, onDeleteEvent, requestNewEvent, onResetNewEvent, prefillMeeting = null, onResetPrefillMeeting, searchQuery = '', calFocusedPane = 'none', calInnerPane = 'none', onFocusPaneRequest, onRespondEvent, onVisibilityChange, ownAddresses = [], accountGroups = [], accountHead, loadLinkedMail, onOpenLinkedAttachment, isFollowed }: Props = $props();

  /** Another person's missing answer to someone else's meeting is unknown, not "no answer yet". */
  function statusKnown(a: { email: string; status?: string }): boolean {
    const e = selectedEvent ?? searchSelectedEvent;
    return a.status !== 'NEEDS-ACTION' || !e || !isInvitation(e) || ownAddresses.includes(a.email.toLowerCase());
  }

  /** Someone else organised it: only the user's own answer can change. */
  function isInvitation(e: CalendarEvent): boolean {
    return !!e.organizer && !ownAddresses.includes(e.organizer.email.toLowerCase());
  }

  /** A task shown from the Tasks view: read here, changed there. */
  function isTask(e: CalendarEvent): boolean {
    return e.id.startsWith('task:');
  }

  function ownStatus(e: CalendarEvent): string | undefined {
    if (isFollowed?.(e)) return 'FOLLOWED';
    return e.attendees?.find((a) => ownAddresses.includes(a.email.toLowerCase()))?.status;
  }

  const isTentative = (e: CalendarEvent) => isInvitation(e) && ownStatus(e) === 'TENTATIVE';
  const isUnanswered = (e: CalendarEvent) => isInvitation(e) && (ownStatus(e) ?? 'NEEDS-ACTION') === 'NEEDS-ACTION';

  function statusLabel(status?: string): string {
    return t(`invite.status.${status || 'NEEDS-ACTION'}`);
  }

  const CALENDAR_NAME_KEYS: Record<string, string> = {
    'Calendar': 'calendar.calPersonal',
    'Personal': 'calendar.calPersonal',
    'Work': 'calendar.calWork',
    'Birthdays': 'calendar.calBirthdays',
    'Holidays': 'calendar.calHolidays',
    'US Holidays': 'calendar.calHolidays',
  };

  function calendarDisplayName(cat: CalendarCategory): string {
    const key = CALENDAR_NAME_KEYS[cat.name];
    return key ? t(key) : cat.name;
  }

  // The hours stretch to fill the day and week views; in a low window they keep this height and scroll.
  const MIN_HOUR_HEIGHT = 48;
  let gridHeight = $state(0);
  let hourHeight = $derived(Math.max(MIN_HOUR_HEIGHT, gridHeight / 24));
  const SLOT_MINUTES = 15;
  const START_HOUR = 0;
  const END_HOUR = 24;
  const hours = Array.from({ length: END_HOUR - START_HOUR }, (_, i) => i + START_HOUR);
  // Today follows the clock, so the app left open overnight moves to the new day.
  let today = $derived(clockToday());

  let currentDate = $state(new Date());
  let selectedEvent = $state<CalendarEvent | null>(null);
  // The note sent with an answer to an invitation; each event starts empty.
  let rsvpComment = $state('');
  let rsvpEventId = $derived(selectedEvent?.id);
  $effect(() => {
    rsvpEventId;
    rsvpComment = '';
  });

  async function respondToSelected(response: 'accepted' | 'declined' | 'tentative' | 'followed') {
    if (await onRespondEvent?.(selectedEvent!, response, rsvpComment)) rsvpComment = '';
  }
  let miniCalMonth = $state(new Date().getMonth());
  let miniCalYear = $state(new Date().getFullYear());

  let weekDays = $derived(getWeekDays(currentDate, firstDayOfWeek()));
  let miniCalGrid = $derived(getMonthGrid(miniCalYear, miniCalMonth, firstDayOfWeek()));
  let visibleCategories = $derived(categories.filter((c) => c.visible).map((c) => c.id));

  // ── Keyboard nav state ──
  let calListFocusedIndex = $state(-1);

  // ── Event detail card focus ──
  let detailEditBtnEl = $state<HTMLButtonElement | null>(null);
  let detailDeleteBtnEl = $state<HTMLButtonElement | null>(null);

  $effect(() => {
    if (selectedEvent) {
      // Focus the Edit button once the card renders; someone else's meeting has none, and focus on an
      // answer button would let Enter mail a reply, so the card itself takes it.
      setTimeout(() => (detailEditBtnEl ?? document.querySelector<HTMLElement>('.event-detail-card'))?.focus(), 0);
    }
  });

  // Past events before the chosen limit are left out; a series is cut there, its later occurrences stay.
  const since = $derived(sinceDate(shownSince.calendar));
  let filteredEvents = $derived(
    events.filter((e) => (visibleCategories.includes(e.calendarId) || isTask(e)) &&
      !(since && (e.recurrence ? e.recurrence.endDate && new Date(e.recurrence.endDate + 'T23:59:59') < since : e.end < since))).map((e) => {
      const moved = drag?.moved && !drag.cancelled && drag.id === e.id ? drag : pendingMoves[e.id];
      if (!moved) return [e];
      return e.recurrence ? [e, { ...e, recurrence: undefined, start: moved.start, end: moved.end }] : [{ ...e, start: moved.start, end: moved.end }];
    }).flat()
  );

  // ── Search results ──
  let isSearching = $derived(searchQuery.trim().length > 0);
  let searchSelectedEvent = $state<CalendarEvent | null>(null);

  let searchResults = $derived.by(() => {
    if (!isSearching) return { upcoming: [] as CalendarEvent[], past: [] as CalendarEvent[] };
    const q = searchQuery.trim().toLowerCase();
    const now = clockNow();

    const matched = filteredEvents.filter(e =>
      e.title.toLowerCase().includes(q) ||
      (e.location ?? '').toLowerCase().includes(q) ||
      (e.description ?? '').toLowerCase().includes(q) ||
      (e.attendees ?? []).some(a => a.name.toLowerCase().includes(q))
    );

    // Deduplicate recurring events: keep only the nearest instance per base ID
    const deduped = new Map<string, CalendarEvent>();
    for (const e of matched) {
      const baseId = e.recurrence ? e.id.replace(/_\d{8}T\d{6}$/, '') : e.id;
      const existing = deduped.get(baseId);
      if (!existing) {
        deduped.set(baseId, e);
      } else {
        // Prefer the instance closest to now (upcoming > past)
        const existDist = Math.abs(existing.start.getTime() - now.getTime());
        const newDist = Math.abs(e.start.getTime() - now.getTime());
        if (e.start >= now && existing.start < now) {
          deduped.set(baseId, e); // prefer upcoming
        } else if (!(existing.start >= now && e.start < now) && newDist < existDist) {
          deduped.set(baseId, e); // prefer closer to now
        }
      }
    }

    const all = Array.from(deduped.values());
    const upcoming = all.filter(e => e.end >= now).sort((a, b) => a.start.getTime() - b.start.getTime());
    const past = all.filter(e => e.end < now).sort((a, b) => b.start.getTime() - a.start.getTime());
    return { upcoming, past };
  });

  // Search result navigation state
  let searchFocusedIndex = $state(-1);
  let searchListScrollEl = $state<HTMLDivElement | undefined>();
  let allSearchResults = $derived([...searchResults.upcoming, ...searchResults.past]);

  // Reset search nav state when search query changes
  $effect(() => {
    searchQuery; // track
    searchSelectedEvent = null;
    searchFocusedIndex = -1;
  });

  export function focusSearchResults() {
    const all = allSearchResults;
    if (all.length > 0) {
      searchFocusedIndex = 0;
      searchSelectedEvent = all[0];
      requestAnimationFrame(() => {
        searchListScrollEl?.querySelector('.search-event-item.active')?.scrollIntoView({ block: 'nearest' });
      });
    } else {
      searchFocusedIndex = -1;
      searchSelectedEvent = null;
    }
  }

  /** Returns true if the key was handled, false if the caller should handle it (e.g. ArrowLeft → go to cal-sidebar). */
  export function navigateSearchResults(key: string): boolean {
    const all = allSearchResults;
    if (key === 'ArrowDown') {
      const next = searchFocusedIndex === -1 ? 0 : Math.min(searchFocusedIndex + 1, all.length - 1);
      searchFocusedIndex = next;
      searchSelectedEvent = all[next] ?? null;
      requestAnimationFrame(() => {
        searchListScrollEl?.querySelector('.search-event-item.active')?.scrollIntoView({ block: 'nearest' });
      });
      return true;
    }
    if (key === 'ArrowUp') {
      if (searchFocusedIndex <= 0) return true;
      const next = searchFocusedIndex - 1;
      searchFocusedIndex = next;
      searchSelectedEvent = all[next] ?? null;
      requestAnimationFrame(() => {
        searchListScrollEl?.querySelector('.search-event-item.active')?.scrollIntoView({ block: 'nearest' });
      });
      return true;
    }
    if (key === 'ArrowLeft') return false; // let page handler move to cal-sidebar
    if (key === 'ArrowRight') return true; // nowhere to go right
    return true;
  }

  export function editSearchSelectedEvent() {
    if (searchSelectedEvent) openEditEvent(searchSelectedEvent);
  }

  export function joinMeeting(): boolean {
    const ev = searchSelectedEvent ?? selectedEvent;
    if (!ev?.isOnlineMeeting || !ev.meetingUrl || ev.end < new Date()) return false;
    shellOpen(ev.meetingUrl).catch(() => window.open(ev.meetingUrl, '_blank', 'noopener,noreferrer'));
    return true;
  }

  export function deleteSearchSelectedEvent() {
    if (searchSelectedEvent) {
      const ev = searchSelectedEvent;
      confirmDeleteEvent(ev);
      if (!ev.recurrence) searchSelectedEvent = null;
    }
  }

  /** Go to an event and open its card. */
  export function showEvent(event: CalendarEvent, on: Date = event.start) {
    selectMiniCalDay(on);
    selectedEvent = event;
  }

  export function goToToday() {
    const now = new Date();
    currentDate = now;
    miniCalMonth = now.getMonth();
    miniCalYear = now.getFullYear();
    if (viewMode !== 'month') {
      const minutes = Math.floor((now.getHours() * 60 + now.getMinutes()) / 30) * 30;
      selectedSlot = { date: now, minutes };
      scrollSlotIntoView(minutes);
    }
  }

  function navigateWeek(delta: number) {
    const d = new Date(currentDate);
    if (viewMode === 'month') {
      d.setMonth(d.getMonth() + delta);
    } else if (viewMode === 'day') {
      d.setDate(d.getDate() + delta);
    } else {
      d.setDate(d.getDate() + delta * 7);
    }
    currentDate = d;
  }

  function miniCalPrev() {
    if (miniCalMonth === 0) {
      miniCalMonth = 11;
      miniCalYear--;
    } else {
      miniCalMonth--;
    }
  }

  function miniCalNext() {
    if (miniCalMonth === 11) {
      miniCalMonth = 0;
      miniCalYear++;
    } else {
      miniCalMonth++;
    }
  }

  function selectMiniCalDay(date: Date) {
    currentDate = date;
    miniCalMonth = date.getMonth();
    miniCalYear = date.getFullYear();
  }

  /** Check whether a date falls in the same week as currentDate */
  function isInSelectedWeek(date: Date): boolean {
    const week = getWeekDays(currentDate, firstDayOfWeek());
    return week.some((d) => isSameDay(d, date));
  }

  function getEventTooltip(event: CalendarEvent): string {
    let tip = event.title;
    tip += '\n' + (spansDays(event) ? whenText(event) : formatTimeRange(event.start, event.end));
    if (event.location) tip += '\n' + event.location;
    return tip;
  }

  /** A virtual instance of a recurring event on `day`, or null when the series does not land on that day. */
  function getRecurringInstanceForDay(event: CalendarEvent, day: Date): CalendarEvent | null {
    const moved = event.changed?.find((c) => onDay(c, day));
    if (moved) return { ...event, title: moved.title, location: moved.location, start: moved.start, end: moved.end };
    // An occurrence that started on an earlier day and runs into this one shows here too.
    const length = event.end.getTime() - event.start.getTime();
    for (let k = 0; k <= Math.ceil(length / 86400000); k++) {
      const from = new Date(day.getFullYear(), day.getMonth(), day.getDate() - k);
      const instStart = since && from < since ? null : occurrenceOn(event, from);
      if (!instStart) continue;
      const end = new Date(instStart.getTime() + length);
      if (k === 0 || end > startOfDay(day)) return { ...event, start: instStart, end };
    }
    return null;
  }

  // A day or longer goes with the all-day events: as columns it would cover whole days.
  const inAllDayRow = (e: CalendarEvent) => e.isAllDay || e.end.getTime() - e.start.getTime() >= 86400000;
  const spansDays = (e: CalendarEvent) => !isSameDay(e.start, lastDayOf(e));
  const dayText = (d: Date) => formatRegional(d, { weekday: 'short', month: 'short', day: 'numeric' });

  /** The event's days, and its times where it has them. */
  function whenText(e: CalendarEvent): string {
    if (e.isAllDay) return `${t('calendar.allDay')} — ${dayText(e.start)}${spansDays(e) ? ` – ${dayText(lastDayOf(e))}` : ''}`;
    if (!spansDays(e)) return `${dayText(e.start)}, ${formatTimeRange(e.start, e.end)}`;
    return `${dayText(e.start)}, ${formatTime(e.start)} – ${dayText(e.end)}, ${formatTime(e.end)}`;
  }

  const startOfDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
  /** Whether a single event starts on `day` or runs into it from an earlier day. */
  const onDay = (e: Pick<CalendarEvent, 'start' | 'end'>, day: Date) => isSameDay(e.start, day) || (e.start < startOfDay(day) && e.end > startOfDay(day));

  function getEventsForDay(day: Date): CalendarEvent[] {
    const result: CalendarEvent[] = [];
    for (const e of filteredEvents) {
      if (e.recurrence) {
        const inst = getRecurringInstanceForDay(e, day);
        if (inst && !inAllDayRow(inst)) result.push(inst);
      } else if (!inAllDayRow(e) && onDay(e, day)) {
        result.push(e);
      }
    }
    return result.sort((a, b) => a.start.getTime() - b.start.getTime());
  }

  function getOverlappingEvents(event: CalendarEvent): CalendarEvent[] {
    return getEventsForDay(event.start).filter(e => e.start < event.end && event.start < e.end);
  }

  function handleDetailKeydown(e: KeyboardEvent) {
    e.stopPropagation();

    if (e.key === 'Escape') {
      selectedEvent = null;
      return;
    }

    if (e.target instanceof HTMLTextAreaElement) return;

    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      e.preventDefault();
      const focused = document.activeElement;
      if (focused === detailEditBtnEl) {
        detailDeleteBtnEl?.focus();
      } else {
        detailEditBtnEl?.focus();
      }
      return;
    }

    if ((e.key === 'ArrowUp' || e.key === 'ArrowDown') && selectedEvent) {
      e.preventDefault();
      const peers = viewMode === 'month'
        ? getEventsForDay(selectedEvent.start)
        : getOverlappingEvents(selectedEvent);
      if (peers.length > 1) {
        const idx = peers.findIndex(ev => ev.id === selectedEvent!.id);
        const next = e.key === 'ArrowDown'
          ? (idx + 1) % peers.length
          : (idx - 1 + peers.length) % peers.length;
        selectedEvent = peers[next];
      }
      return;
    }

    if (e.key === 'j' && e.ctrlKey && selectedEvent?.isOnlineMeeting) {
      e.preventDefault();
      if (selectedEvent.meetingUrl && selectedEvent.end >= new Date()) {
        shellOpen(selectedEvent.meetingUrl).catch(() => window.open(selectedEvent!.meetingUrl!, '_blank', 'noopener,noreferrer'));
        selectedEvent = null;
      }
    }
  }

  function getAllDayEventsForDay(day: Date): CalendarEvent[] {
    const result: CalendarEvent[] = [];
    for (const e of filteredEvents) {
      if (e.recurrence) {
        const inst = getRecurringInstanceForDay(e, day);
        if (inst && inAllDayRow(inst)) result.push(inst);
      } else if (inAllDayRow(e) && onDay(e, day)) {
        result.push(e);
      }
    }
    return result;
  }

  function getMonthEventsForDay(day: Date): CalendarEvent[] {
    const result: CalendarEvent[] = [];
    for (const e of filteredEvents) {
      if (e.recurrence) {
        const inst = getRecurringInstanceForDay(e, day);
        if (inst) result.push(inst);
      } else if (onDay(e, day)) {
        result.push(e);
      }
    }
    return result.sort((a, b) => {
      if (a.isAllDay !== b.isAllDay) return a.isAllDay ? -1 : 1;
      return a.start.getTime() - b.start.getTime();
    });
  }

  function layoutEventsForDay(events: CalendarEvent[]): { event: CalendarEvent; column: number; totalColumns: number }[] {
    const sorted = [...events].sort((a, b) => a.start.getTime() - b.start.getTime());
    const columnEnds: Date[] = [];
    const eventColumns: number[] = [];

    for (const event of sorted) {
      let col = 0;
      while (col < columnEnds.length && columnEnds[col] > event.start) col++;
      eventColumns.push(col);
      columnEnds[col] = event.end;
    }

    return sorted.map((event, i) => {
      let maxCol = eventColumns[i];
      for (let j = 0; j < sorted.length; j++) {
        if (i !== j && sorted[i].start < sorted[j].end && sorted[j].start < sorted[i].end) {
          maxCol = Math.max(maxCol, eventColumns[j]);
        }
      }
      return { event, column: eventColumns[i], totalColumns: maxCol + 1 };
    });
  }

  function getEventStyle(event: CalendarEvent, column = 0, totalColumns = 1, day = event.start): string {
    // A part of an event that crosses midnight fills the day from its start or to its end.
    const dayStart = startOfDay(day), dayEnd = new Date(dayStart.getFullYear(), dayStart.getMonth(), dayStart.getDate() + 1);
    const startMinutes = event.start < dayStart ? 0 : event.start.getHours() * 60 + event.start.getMinutes();
    const endMinutes = event.end >= dayEnd ? 24 * 60 : event.end.getHours() * 60 + event.end.getMinutes();
    const top = (startMinutes / 60) * hourHeight;
    const height = Math.max(((endMinutes - startMinutes) / 60) * hourHeight, 20);
    const widthPct = 100 / totalColumns;
    const leftPct = column * widthPct;
    return `top: ${top}px; height: ${height}px; left: calc(${leftPct}% + 2px); width: calc(${widthPct}% - 6px); background: ${event.color}80; border-left: 4px solid ${event.color}; color: var(--text-primary);`;
  }

  function getHeaderLabel(): string {
    if (viewMode === 'day') {
      return formatRegional(currentDate, { weekday: 'long', month: 'long', day: 'numeric', year: 'numeric' });
    }
    if (viewMode === 'month') {
      return formatMonthYear(currentDate);
    }
    const week = getWeekDays(currentDate, firstDayOfWeek());
    return new Intl.DateTimeFormat(formatLocale(), { month: 'long', day: 'numeric', year: 'numeric' }).formatRange(week[0], week[6]);
  }

  function weekLabel(day: Date): string {
    return t('calendar.weekNumber', { number: weekNumber(day, firstDayOfWeek(), firstWeekRule()) });
  }

  function getMonthViewGrid(): Date[] {
    return getMonthGrid(currentDate.getFullYear(), currentDate.getMonth(), firstDayOfWeek());
  }

  let timeGridScrollEl = $state<HTMLDivElement | null>(null);

  // ── Click-to-select slot ──
  // null means nothing selected; minutes=null means date-only (month view)
  let selectedSlot = $state<{ date: Date; minutes: number | null } | null>(null);

  // ── Selected period: dragged over empty space or extended with Shift+Up/Down, one day column only ──
  let selection = $state<{ date: Date; anchor: number; from: number; to: number } | null>(null);
  let selectionDrag: { date: Date; anchor: number; y: number; moved: boolean } | null = null;
  let clearSelectionTimer: ReturnType<typeof setTimeout> | undefined;

  function columnMinutes(e: MouseEvent, col: HTMLElement): number {
    // getBoundingClientRect().top is already scroll-adjusted (viewport coords)
    return minutesAtY(e.clientY - col.getBoundingClientRect().top, hourHeight);
  }

  function selectBetween(date: Date, anchor: number, slot: number) {
    selection = { date, anchor, from: Math.min(anchor, slot), to: Math.max(anchor, slot) + SLOT_MINUTES };
  }

  function inSelection(date: Date, minutes: number): boolean {
    return !!selection && isSameDay(selection.date, date) && minutes >= selection.from && minutes < selection.to;
  }

  export function clearSelection(): boolean {
    if (!selection) return false;
    selection = null;
    return true;
  }

  function startSelect(e: PointerEvent, day: Date) {
    if (e.button !== 0 || (e.target as HTMLElement).closest('.event-block')) return;
    const col = e.currentTarget as HTMLElement;
    selectionDrag = { date: day, anchor: columnMinutes(e, col), y: e.clientY, moved: false };
    const move = (ev: PointerEvent) => {
      if (!selectionDrag) return;
      if (!selectionDrag.moved && Math.abs(ev.clientY - selectionDrag.y) < 4) return;
      selectionDrag.moved = true;
      selectBetween(selectionDrag.date, selectionDrag.anchor, columnMinutes(ev, col));
    };
    const finish = (ev: Event) => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', finish);
      window.removeEventListener('keydown', escape, true);
      if (selectionDrag?.moved && ev.type === 'pointerup') swallowNextClick();
      selectionDrag = null;
    };
    const escape = (ev: KeyboardEvent) => {
      if (ev.key !== 'Escape') return;
      ev.preventDefault();
      ev.stopPropagation();
      selection = null;
      finish(ev);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', finish);
    window.addEventListener('keydown', escape, true);
  }

  function handleDayColumnClick(e: MouseEvent, day: Date) {
    const target = e.target as HTMLElement;
    if (target.closest('.event-block')) return;
    const minutes = columnMinutes(e, e.currentTarget as HTMLElement);
    selectedSlot = { date: day, minutes };
    // A click inside the selection may be the first half of a double-click that uses it.
    clearTimeout(clearSelectionTimer);
    if (e.detail === 1 && inSelection(day, minutes)) clearSelectionTimer = setTimeout(() => (selection = null), 400);
    else if (e.detail === 1) selection = null;
  }

  function handleDayColumnDblClick(e: MouseEvent, day: Date) {
    if ((e.target as HTMLElement).closest('.event-block')) return;
    clearTimeout(clearSelectionTimer);
    createAt(day, columnMinutes(e, e.currentTarget as HTMLElement));
  }

  function atMinutes(day: Date, minutes: number): Date {
    return new Date(day.getFullYear(), day.getMonth(), day.getDate(), 0, minutes);
  }

  let gridStatus = $derived.by(() => {
    const longDay = (d: Date) => formatRegional(d, { weekday: 'long', day: 'numeric', month: 'long' });
    if (selection) {
      return t('calendar.selectedPeriod', { date: longDay(selection.date), start: formatTime(atMinutes(selection.date, selection.from)), end: formatTime(atMinutes(selection.date, selection.to)) });
    }
    if (selectedSlot?.minutes != null) return t('calendar.focusedSlot', { date: longDay(selectedSlot.date), time: formatTime(atMinutes(selectedSlot.date, selectedSlot.minutes)) });
    return '';
  });

  /** Double-click and Enter both land here: the selected period when `minutes` falls inside it, otherwise one hour from `minutes`. */
  function createAt(date: Date, minutes: number) {
    const range = inSelection(date, minutes) ? { from: selection!.from, to: selection!.to } : oneHourFrom(minutes);
    selectedSlot = { date, minutes };
    openNewEvent({ date, ...range });
  }

  function handleMonthCellClick(e: MouseEvent, day: Date) {
    const target = e.target as HTMLElement;
    if (target.closest('.month-event-pill')) return;
    currentDate = day;
    selectedSlot = null;
  }

  // ── Drag an event to a new time or day ──
  // A dropped occurrence of a series asks which occurrences move, as an edit does.
  type DragKind = 'timed' | 'allDay' | 'month';
  let drag = $state<{
    id: string; grabbed: string; kind: DragKind; x: number; y: number; origStart: Date; origEnd: Date;
    start: Date; end: Date; moved: boolean; cancelled: boolean;
  } | null>(null);
  /** Dropped events shown at their new place until the saved copy comes back from the server. */
  let pendingMoves = $state<Record<string, { start: Date; end: Date }>>({});

  $effect(() => {
    for (const [id, m] of Object.entries(pendingMoves)) {
      const e = events.find((ev) => ev.id === id);
      if (!e || e.start.getTime() === m.start.getTime()) delete pendingMoves[id];
    }
  });

  function dayKey(d: Date): string {
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
  }

  // At a new day, a view that showed the old today moves to the new one; a view the person
  // navigated elsewhere stays. Waits while an event is dragged; selection and forms are untouched.
  let shownToday = new Date().toDateString();
  $effect(() => {
    const now = today;
    if (drag || now.toDateString() === shownToday) return;
    const old = new Date(shownToday);
    shownToday = now.toDateString();
    const showedOld = untrack(() =>
      viewMode === 'day' ? isSameDay(currentDate, old)
      : viewMode === 'week' ? getWeekDays(currentDate, firstDayOfWeek()).some((d) => isSameDay(d, old))
      : currentDate.getFullYear() === old.getFullYear() && currentDate.getMonth() === old.getMonth());
    if (!showedOld) return;
    currentDate = now;
    miniCalMonth = now.getMonth();
    miniCalYear = now.getFullYear();
  });

  function startDrag(e: PointerEvent, event: CalendarEvent, kind: DragKind) {
    if (e.button !== 0 || isInvitation(event) || isTask(event)) return;
    const grabbed = (e.currentTarget as HTMLElement).closest<HTMLElement>('[data-drop-day]')?.dataset.dropDay ?? dayKey(event.start);
    drag = { id: event.id, grabbed, kind, x: e.clientX, y: e.clientY, origStart: event.start, origEnd: event.end, start: event.start, end: event.end, moved: false, cancelled: false };
    window.addEventListener('pointermove', moveDrag);
    window.addEventListener('pointerup', endDrag);
    window.addEventListener('keydown', dragKeydown, true);
  }

  function moveDrag(e: PointerEvent) {
    if (!drag || drag.cancelled) return;
    if (!drag.moved && Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 4) return;
    const key = (document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null)?.closest<HTMLElement>('[data-drop-day]')?.dataset.dropDay;
    const [y, m, d] = key ? key.split('-').map(Number) : [drag.start.getFullYear(), drag.start.getMonth() + 1, drag.start.getDate()];
    const o = drag.origStart;
    const duration = drag.origEnd.getTime() - o.getTime();
    // A whole-day move shifts both ends by calendar days, so a clock change on the way adds no day.
    const days = Math.round((new Date(y, m - 1, d).getTime() - new Date(drag.grabbed + 'T00:00:00').getTime()) / 86400000);
    const [oy, om, od] = [o.getFullYear(), o.getMonth(), o.getDate() + days];
    // An event of a day or more is not held inside one day.
    const held = duration < 86400000 ? duration / 60000 : 0;
    const start = drag.kind === 'timed'
      ? new Date(oy, om, od, 0, draggedStartMinutes(o.getHours() * 60 + o.getMinutes(), e.clientY - drag.y, hourHeight, held))
      : new Date(oy, om, od, o.getHours(), o.getMinutes(), o.getSeconds());
    drag.start = start;
    const oe = drag.origEnd;
    drag.end = drag.kind === 'timed'
      ? new Date(start.getTime() + duration)
      : new Date(oe.getFullYear(), oe.getMonth(), oe.getDate() + days, oe.getHours(), oe.getMinutes(), oe.getSeconds());
    drag.moved = true;
  }

  function endDrag() {
    const d = drag;
    stopDrag();
    if (!d?.moved) return;
    swallowNextClick();
    if (d.cancelled || d.start.getTime() === d.origStart.getTime()) return;
    const original = events.find((ev) => ev.id === d.id);
    if (!original) return;
    if (original.recurrence) { pendingEdit = { series: original, occStart: d.origStart, edited: { ...original, start: d.start, end: d.end } }; return; }
    pendingMoves[d.id] = { start: d.start, end: d.end };
    onSaveEvent?.({ ...original, start: d.start, end: d.end });
  }

  function dragKeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape' || !drag) return;
    e.preventDefault();
    e.stopPropagation();
    drag.cancelled = true;
  }

  function stopDrag() {
    drag = null;
    window.removeEventListener('pointermove', moveDrag);
    window.removeEventListener('pointerup', endDrag);
    window.removeEventListener('keydown', dragKeydown, true);
  }

  /** The click that ends a drag neither opens the event nor selects a slot. */
  function swallowNextClick() {
    const stop = (ev: Event) => { ev.stopPropagation(); ev.preventDefault(); };
    window.addEventListener('click', stop, { capture: true, once: true });
    setTimeout(() => window.removeEventListener('click', stop, true), 0);
  }

  // Day and week views open centred on 12:00; scrolling afterwards is the user's own.
  let centredView = '';
  $effect(() => {
    if (viewMode === 'month') { centredView = ''; return; }
    if (!timeGridScrollEl || !gridHeight || centredView === viewMode) return;
    centredView = viewMode;
    const noon = 12 * untrack(() => hourHeight);
    requestAnimationFrame(() => {
      if (timeGridScrollEl) timeGridScrollEl.scrollTop = noon - timeGridScrollEl.clientHeight / 2;
    });
  });

  // ── Event Edit/Create Modal ──
  let showEventModal = $state(false);
  let editingEventId = $state<string | null>(null);
  /** The id a new event opened from a suggestion is saved under, so its mail can be linked once saved. */
  let prefillId: string | null = null;
  /** Start of the occurrence a series was opened from, for the choice of occurrences on save. */
  let editingOccurrence: Date | null = null;

  let evTitle = $state('');
  let evDate = $state('');
  let evStartTime = $state('09:00');
  let evEndTime = $state('10:00');
  /** Whole days from the start date to the end date, so the end follows when the start date moves. */
  let evEndDays = $state(0);
  // Until an end date is picked, the end time alone decides between the same day and the next.
  let endDatePicked = false;

  const toMinutes = (hhmm: string) => { const [h, m] = hhmm.split(':').map(Number); return h * 60 + m; };
  const fromMinutes = (min: number) => `${String(Math.floor(min / 60)).padStart(2, '0')}:${String(min % 60).padStart(2, '0')}`;

  /** A new start time moves the end by the same amount, so the duration standing now is kept. */
  function setStartTime(v: string) {
    const end = endAfterStartChange(toMinutes(evStartTime), evEndDays * 1440 + toMinutes(evEndTime), toMinutes(v));
    evStartTime = v;
    evEndDays = Math.floor(end / 1440);
    evEndTime = fromMinutes(end % 1440);
  }

  /** Within a span under a day, an end time before the start falls on the next day, any other on the start day. */
  function setEndTime(v: string) {
    const start = toMinutes(evStartTime);
    if (!endDatePicked && evEndDays * 1440 + toMinutes(evEndTime) - start < 1440) evEndDays = toMinutes(v) < start ? 1 : 0;
    else if (evEndDays === 0 && toMinutes(v) < start) evEndDays = 1;
    evEndTime = v;
  }

  /** An end date before the start date becomes the start date; the end time never falls before the start. */
  function setEndDate(v: string) {
    evEndDays = Math.max(0, Math.round((new Date(v + 'T00:00:00').getTime() - new Date(evDate + 'T00:00:00').getTime()) / 86400000));
    endDatePicked = true;
    const start = toMinutes(evStartTime);
    if (!evIsAllDay && evEndDays === 0 && toMinutes(evEndTime) < start) evEndTime = fromMinutes(Math.min(start + 60, 24 * 60 - 1));
  }

  function toggleAllDay() {
    evIsAllDay = !evIsAllDay;
    // A timed end at midnight belongs to the day before.
    if (evIsAllDay && evEndDays > 0 && evEndTime === '00:00') evEndDays -= 1;
  }

  let evEndDate = $derived.by(() => {
    if (!evDate) return null;
    const [y, m, d] = evDate.split('-').map(Number);
    return new Date(y, m - 1, d + evEndDays);
  });
  let evLocation = $state('');
  let evDescription = $state('');
  // The chosen calendar as "account|calendar": two accounts may use the same calendar id.
  let evCalendarKey = $state('');
  let evCalendarId = $derived(evCalendarKey.slice(evCalendarKey.indexOf('|') + 1));
  let evCalendarAccount = $derived(evCalendarKey.slice(0, Math.max(0, evCalendarKey.indexOf('|'))) || undefined);
  let evIsAllDay = $state(false);
  let evIsOnline = $state(false);
  let evMeetingUrl = $state('');

  // Attendees
  type AttendeeForm = { name: string; email: string; initials: string; color: string; role: 'required' | 'optional'; photoUrl?: string; status?: string };
  let evAttendees = $state<AttendeeForm[]>([]);
  let evAttendeeQuery = $state('');
  let evAttendeeDropdownOpen = $state(false);
  let evModalBodyEl = $state<HTMLDivElement | null>(null);
  let evModalEl = $state<HTMLDivElement | null>(null);
  let attSearchEl = $state<HTMLInputElement | null>(null);
  let attDropdownStyle = $state('');
  let evAttendeeResults = $derived(
    evAttendeeQuery.trim().length < 1 ? [] :
    contacts
      .filter((c) =>
        (c.name.toLowerCase().includes(evAttendeeQuery.toLowerCase()) ||
         c.email.toLowerCase().includes(evAttendeeQuery.toLowerCase())) &&
        !evAttendees.some((a) => a.email.toLowerCase() === c.email.toLowerCase())
      )
      .slice(0, 6)
  );

  function openAttendeeDropdown() {
    if (attSearchEl) {
      const r = attSearchEl.getBoundingClientRect();
      attDropdownStyle = `bottom:${window.innerHeight - r.top + 4}px;left:${r.left}px;width:${r.width}px`;
    }
    evAttendeeDropdownOpen = true;
  }

  function addAttendee(c: FullContact) {
    evAttendees = [...evAttendees, { name: c.name, email: c.email, initials: c.initials, color: c.color, role: 'required', photoUrl: c.photoUrl }];
    evAttendeeQuery = '';
    requestAnimationFrame(() => evModalBodyEl?.scrollTo({ top: evModalBodyEl.scrollHeight, behavior: 'smooth' }));
  }

  function removeAttendee(email: string) {
    const key = email.toLowerCase();
    evAttendees = evAttendees.filter((a) => a.email.toLowerCase() !== key);
  }

  function toggleAttendeeRole(email: string) {
    const key = email.toLowerCase();
    evAttendees = evAttendees.map((a) =>
      a.email.toLowerCase() === key ? { ...a, role: a.role === 'required' ? 'optional' : 'required' } : a
    );
  }

  // Recurrence
  let evRepeats = $state(false);
  let evRecurFreq = $state<'daily' | 'weekly' | 'monthly' | 'yearly'>('weekly');
  let evRecurInterval = $state(1);
  let evRecurEndDate = $state('');
  /** 'date' = same day-of-month, 'weekday' = Nth weekday (monthly only) */
  let evRecurByDayMode = $state<'date' | 'weekday'>('date');

  // Auto-enable yearly repeat for birthday/anniversary calendars
  $effect(() => {
    const name = (categories.find(c => c.id === evCalendarId)?.name ?? '').toLowerCase();
    if (name.includes('birthday') || name.includes('anniversary')) {
      if (!evRepeats) {
        evRepeats = true;
        evRecurFreq = 'yearly';
        evRecurInterval = 1;
      }
    }
  });

  // Alert
  let evAlertMinutes = $state<number | null>(null);
  const ALERT_OPTIONS: { key: string; value: number | null }[] = [
    { key: 'calendar.alertNone', value: null },
    { key: 'calendar.alertAtTime', value: 0 },
    { key: 'calendar.alert5min', value: 5 },
    { key: 'calendar.alert15min', value: 15 },
    { key: 'calendar.alert30min', value: 30 },
    { key: 'calendar.alert1hour', value: 60 },
    { key: 'calendar.alert1day', value: 1440 },
  ];

  // Derived so the dropdowns re-translate when the locale changes.
  let alertOptions = $derived(ALERT_OPTIONS.map((o) => ({ value: o.value, label: t(o.key) })));

  let recurFreqOptions = $derived([
    { value: 'daily',   label: t('calendar.days') },
    { value: 'weekly',  label: t('calendar.weeks') },
    { value: 'monthly', label: t('calendar.months') },
    { value: 'yearly',  label: t('calendar.years') },
  ]);

  // Any account's calendar, for a new event and for moving or duplicating a saved one.
  // A saved event's own calendar, listed even when read-only.
  let ownCalendarKey = $state('');
  let calendarOptions = $derived(calendarPickerOptions(categories, accountGroups, ownCalendarKey, calendarDisplayName));

  let showDeleteRecurDialog = $state(false);
  /** An edit or drop of one occurrence of a series, waiting for the choice of occurrences it applies to. */
  let pendingEdit = $state<{ series: CalendarEvent; occStart: Date; edited: CalendarEvent; accountId?: string } | null>(null);

  function closeRecurDialog() {
    showDeleteRecurDialog = false;
    pendingDeleteEvent = null;
    pendingEdit = null;
  }

  const chooseRecur = (mode: 'single' | 'future' | 'all') => (pendingEdit ? applyRecurEdit(mode) : executeRecurDelete(mode));

  function applyRecurEdit(mode: 'single' | 'future' | 'all') {
    const p = pendingEdit;
    pendingEdit = null;
    const rec = p?.series.recurrence;
    if (!p || !rec) return;
    const { series, occStart, edited, accountId } = p;
    const day = dayKey(occStart);
    const length = edited.end.getTime() - edited.start.getTime();
    if (mode === 'all' || (mode === 'future' && day === dayKey(series.start))) {
      // The series keeps its first day; a change of day or time moves every occurrence alike.
      const days = Math.round((startOfDay(edited.start).getTime() - startOfDay(occStart).getTime()) / 86400000);
      const s = series.start;
      const start = new Date(s.getFullYear(), s.getMonth(), s.getDate() + days, edited.start.getHours(), edited.start.getMinutes());
      onSaveEvent?.({ ...edited, start, end: new Date(start.getTime() + length) }, accountId);
      return;
    }
    // The series stops before this occurrence, or skips it; the change becomes an event of its own.
    const before = new Date(occStart.getFullYear(), occStart.getMonth(), occStart.getDate() - 1);
    onSaveEvent?.({ ...series, recurrence: mode === 'single' ? { ...rec, exdates: [...(rec.exdates ?? []), day] } : { ...rec, endDate: dayKey(before) } });
    const recurrence = mode === 'single' || !edited.recurrence ? undefined : { ...edited.recurrence, exdates: edited.recurrence.exdates?.filter((d) => d > day) };
    onSaveEvent?.({ ...edited, id: crypto.randomUUID(), uid: undefined, recurrence }, accountId);
  }
  let pendingDeleteEvent = $state<CalendarEvent | null>(null);
  let pendingDeleteInstanceDate = $state<string>('');

  function focusFirst(node: HTMLElement) {
    requestAnimationFrame(() => {
      const btn = node.querySelector('button') as HTMLElement | null;
      btn?.focus();
    });
  }

  function confirmDeleteEvent(event: CalendarEvent) {
    if (isTask(event)) return;
    if (event.recurrence) {
      pendingDeleteEvent = event;
      pendingDeleteInstanceDate = `${event.start.getFullYear()}-${String(event.start.getMonth() + 1).padStart(2, '0')}-${String(event.start.getDate()).padStart(2, '0')}`;
      showDeleteRecurDialog = true;
    } else {
      onDeleteEvent?.(event.id);
      selectedEvent = null;
    }
  }

  function executeRecurDelete(mode: 'single' | 'future' | 'all') {
    if (!pendingDeleteEvent) return;
    onDeleteEvent?.(pendingDeleteEvent.id, pendingDeleteInstanceDate, mode);
    showDeleteRecurDialog = false;
    pendingDeleteEvent = null;
    selectedEvent = null;
    searchSelectedEvent = null;
    if (editingEventId) { showEventModal = false; editingEventId = null; }
  }

  const WDAY_ABBR = ['SU', 'MO', 'TU', 'WE', 'TH', 'FR', 'SA'] as const;
  function localizedWeekday(dayIndex: number): string {
    return new Date(2024, 0, 7 + dayIndex).toLocaleDateString(locale(), { weekday: 'long' });
  }
  function localizedMonth(monthIndex: number): string {
    return new Date(2024, monthIndex, 1).toLocaleDateString(locale(), { month: 'long' });
  }
  const ORDINALS = ['', '1st', '2nd', '3rd', '4th', 'last'];

  /** Derive BYDAY token from a date string: "3TU", "-1MO", etc. */
  function deriveByDay(dateStr: string): string {
    const d = new Date(dateStr + 'T00:00:00');
    const wday = WDAY_ABBR[d.getDay()];
    const day = d.getDate();
    const daysInMonth = new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate();
    if (day + 7 > daysInMonth) return `-1${wday}`;
    return `${Math.ceil(day / 7)}${wday}`;
  }

  /** Human-readable label for the derived BYDAY: "the 3rd Tuesday", "the last Monday" */
  function byDayLabel(dateStr: string): string {
    const token = deriveByDay(dateStr);
    const m = token.match(/^(-?\d+)(MO|TU|WE|TH|FR|SA|SU)$/);
    if (!m) return '';
    const n = parseInt(m[1]);
    const wdayName = localizedWeekday(WDAY_ABBR.indexOf(m[2] as typeof WDAY_ABBR[number]));
    const ord = n === -1 ? ORDINALS[5] : ORDINALS[n] ?? `${n}th`;
    return `the ${ord} ${wdayName}`;
  }

  function byDayLabelYearly(dateStr: string): string {
    const d = new Date(dateStr + 'T00:00:00');
    return `${byDayLabel(dateStr)} in ${localizedMonth(d.getMonth())}`;
  }

  function openNewEvent(range?: { date: Date; from: number; to: number }) {
    editingEventId = null;
    prefillId = null;
    editingOccurrence = null;
    const d = range?.date ?? selectedSlot?.date ?? currentDate;
    const { from, to } = range ?? oneHourFrom(selectedSlot?.minutes ?? 9 * 60);
    evDate = dayKey(d);
    evStartTime = fromMinutes(from);
    evEndTime = fromMinutes(to % 1440);
    evEndDays = Math.floor(to / 1440);
    endDatePicked = false;
    evTitle = '';
    evLocation = '';
    evDescription = '';
    ownCalendarKey = '';
    evCalendarKey = preferredCalendar(categories);
    evIsAllDay = false;
    evIsOnline = false;
    evMeetingUrl = '';
    evAttendees = [];
    evAttendeeQuery = '';
    evRepeats = false;
    evRecurFreq = 'weekly';
    evRecurInterval = 1;
    evRecurEndDate = '';
    evRecurByDayMode = 'date';
    evAlertMinutes = null;
    showEventModal = true;
  }

  function openEditEvent(event: CalendarEvent) {
    // Someone else's meeting opens read-only, with the answer buttons.
    if (isInvitation(event) || isTask(event)) { selectedEvent = event; return; }
    editingEventId = event.id;
    editingOccurrence = event.recurrence ? event.start : null;
    const s = event.start;
    evDate = `${s.getFullYear()}-${String(s.getMonth() + 1).padStart(2, '0')}-${String(s.getDate()).padStart(2, '0')}`;
    evStartTime = `${String(s.getHours()).padStart(2, '0')}:${String(s.getMinutes()).padStart(2, '0')}`;
    const e = event.end;
    evEndTime = `${String(e.getHours()).padStart(2, '0')}:${String(e.getMinutes()).padStart(2, '0')}`;
    const endDay = event.isAllDay ? lastDayOf(event) : startOfDay(e);
    evEndDays = Math.max(0, Math.round((endDay.getTime() - startOfDay(s).getTime()) / 86400000));
    endDatePicked = evEndDays > 0;
    // Times to start from if all-day is switched off.
    if (event.isAllDay) { evStartTime = '09:00'; evEndTime = '10:00'; }
    evTitle = event.title;
    evLocation = event.location ?? '';
    evDescription = event.description ?? '';
    evCalendarKey = ownCalendarKey = calendarKey(categories.find((c) => c.id === event.calendarId));
    evIsAllDay = event.isAllDay;
    evIsOnline = event.isOnlineMeeting ?? false;
    evMeetingUrl = event.meetingUrl ?? '';
    evAttendees = (event.attendees ?? []).map((a) => {
      const key = a.email.toLowerCase();
      const contact = contacts.find((c) =>
        c.email.toLowerCase() === key ||
        (c.emails ?? []).some((e) => e.email.toLowerCase() === key)
      );
      return {
        name: a.name, email: a.email, initials: a.initials, color: a.color,
        role: (a.role === 'optional' ? 'optional' : 'required') as 'required' | 'optional',
        photoUrl: contact?.photoUrl,
        status: a.status,
      };
    });
    evAttendeeQuery = '';
    const rec = event.recurrence;
    evRepeats = !!rec;
    evRecurFreq = (rec?.freq ?? 'weekly') as 'daily' | 'weekly' | 'monthly' | 'yearly';
    evRecurInterval = rec?.interval ?? 1;
    evRecurEndDate = rec?.endDate ?? '';
    evRecurByDayMode = (rec?.byDay && (evRecurFreq === 'monthly' || evRecurFreq === 'yearly')) ? 'weekday' : 'date';
    evAlertMinutes = event.alertMinutes ?? null;
    selectedEvent = null;
    showEventModal = true;
  }

  function closeEventModal() {
    showEventModal = false;
  }

  $effect(() => {
    if (!showEventModal) return;
    const timer = setTimeout(() => {
      (document.getElementById('ev-title') as HTMLInputElement | null)?.focus();
    }, 0);
    function trapTab(e: KeyboardEvent) {
      if (e.key !== 'Tab' || !evModalEl) return;
      const focusable = Array.from(evModalEl.querySelectorAll<HTMLElement>(
        'button:not([disabled]):not([tabindex="-1"]), input:not([disabled]), select:not([disabled]), textarea:not([disabled])'
      ));
      if (!focusable.length) { e.preventDefault(); return; }
      const first = focusable[0], last = focusable[focusable.length - 1];
      const active = document.activeElement;
      if (e.shiftKey) {
        if (!evModalEl.contains(active) || active === first) { e.preventDefault(); last.focus(); }
      } else {
        if (!evModalEl.contains(active) || active === last) { e.preventDefault(); first.focus(); }
      }
    }
    document.addEventListener('keydown', trapTab, true);
    return () => { clearTimeout(timer); document.removeEventListener('keydown', trapTab, true); };
  });

  function saveEvent() {
    flushSync();
    const invalid = evModalEl?.querySelector<HTMLElement>('[aria-invalid="true"]');
    if (invalid) { invalid.focus(); return; }
    if (!evTitle.trim() || !evDate) return;
    const [y, m, d] = evDate.split('-').map(Number);
    const [sh, sm] = evStartTime.split(':').map(Number);
    const [eh, em] = evEndTime.split(':').map(Number);
    const start = new Date(y, m - 1, d, evIsAllDay ? 0 : sh, evIsAllDay ? 0 : sm);
    const end = new Date(y, m - 1, d + evEndDays, evIsAllDay ? 23 : eh, evIsAllDay ? 59 : em);
    if (end < start) { document.getElementById('ev-end')?.focus(); return; }
    const cat = categories.find((c) => calendarKey(c) === evCalendarKey);
    rememberCalendar(evCalendarKey);

    // Auto-set yearly recurrence for birthday/anniversary calendars
    const catName = (cat?.name ?? '').toLowerCase();
    const isBirthdayOrAnniversary = catName.includes('birthday') || catName.includes('anniversary');
    const series = editingEventId ? events.find((e) => e.id === editingEventId) : undefined;
    const storedRec = series?.recurrence;
    const autoYearly = isBirthdayOrAnniversary && !evRepeats;
    const recurrence = (evRepeats || autoYearly) ? {
      freq: autoYearly ? 'yearly' : evRecurFreq,
      interval: autoYearly ? 1 : evRecurInterval,
      endDate: autoYearly ? undefined : (evRecurEndDate || undefined),
      byDay: autoYearly ? undefined
        : (evRecurFreq === 'monthly' || evRecurFreq === 'yearly') && evRecurByDayMode === 'weekday' ? deriveByDay(evDate)
        : evRecurFreq === 'weekly' && storedRec?.freq === 'weekly' ? storedRec.byDay : undefined,
      exdates: storedRec?.exdates,
    } : undefined;

    const ev: CalendarEvent = {
      id: editingEventId ?? prefillId ?? crypto.randomUUID(),
      title: evTitle.trim(),
      start,
      end,
      color: cat?.color ?? '#0078d4',
      location: evLocation.trim() || undefined,
      description: evDescription.trim() || undefined,
      isAllDay: evIsAllDay,
      calendarId: evCalendarId,
      calendarName: cat?.name ?? '',
      isOnlineMeeting: evIsOnline || undefined,
      meetingUrl: evIsOnline && evMeetingUrl.trim() ? evMeetingUrl.trim() : undefined,
      attendees: evAttendees.length > 0 ? evAttendees : undefined,
      recurrence,
      alertMinutes: evAlertMinutes ?? undefined,
    };

    showEventModal = false;
    if (series?.recurrence && editingOccurrence) { pendingEdit = { series, occStart: editingOccurrence, edited: ev, accountId: evCalendarAccount }; return; }
    onSaveEvent?.(ev, evCalendarAccount);
    if (!editingEventId) selection = null;
  }

  function deleteEvent() {
    if (editingEventId) {
      const ev = events.find(e => e.id === editingEventId);
      if (ev) {
        // Build instance with the date from the edit form
        const [y, m, d] = evDate.split('-').map(Number);
        const instanceEvent = { ...ev, start: editingOccurrence ?? new Date(y, m - 1, d) };
        confirmDeleteEvent(instanceEvent);
      }
      return;
    }
  }

  // Reset calListFocusedIndex when leaving cal-list focus
  $effect(() => {
    if (calFocusedPane !== 'cal-sidebar' || calInnerPane !== 'cal-list-inner') calListFocusedIndex = -1;
  });

  export function navigateCalList(key: string): 'at-top' | 'at-bottom' | 'moved' {
    const n = categories.length;
    if (n === 0) return 'moved';
    if (key === 'ArrowUp') {
      if (calListFocusedIndex <= 0) { calListFocusedIndex = -1; return 'at-top'; }
      calListFocusedIndex--;
      return 'moved';
    } else {
      if (calListFocusedIndex >= n - 1) return 'at-bottom';
      calListFocusedIndex = calListFocusedIndex === -1 ? 0 : calListFocusedIndex + 1;
      return 'moved';
    }
  }

  /** Toggle visibility of the calendar item at the current keyboard-focused index. */
  export function toggleFocusedCalListItem(): boolean {
    if (calListFocusedIndex < 0 || calListFocusedIndex >= categories.length) return false;
    categories[calListFocusedIndex].visible = !categories[calListFocusedIndex].visible;
    onVisibilityChange?.();
    return true;
  }

  export function navigateMiniCal(key: string): void {
    // Month mode: Left/Right move by month; Up/Down ignored
    if (viewMode === 'month') {
      if (key === 'ArrowLeft' || key === 'ArrowRight') {
        let m = miniCalMonth + (key === 'ArrowLeft' ? -1 : 1);
        let y = miniCalYear;
        if (m < 0) { m = 11; y--; } else if (m > 11) { m = 0; y++; }
        miniCalMonth = m;
        miniCalYear = y;
        const d = new Date(currentDate);
        d.setFullYear(y);
        d.setMonth(m);
        currentDate = d;
      }
      // Up/Down: ignored in month mode
      return;
    }
    // Week mode: Left/Right scroll mini-cal display month only, don't touch currentDate
    if (viewMode === 'week' && (key === 'ArrowLeft' || key === 'ArrowRight')) {
      let m = miniCalMonth + (key === 'ArrowLeft' ? -1 : 1);
      let y = miniCalYear;
      if (m < 0) { m = 11; y--; } else if (m > 11) { m = 0; y++; }
      miniCalMonth = m;
      miniCalYear = y;
      return;
    }
    // Day mode (and week Up/Down): navigate currentDate
    const d = new Date(currentDate);
    if (key === 'ArrowLeft') d.setDate(d.getDate() - 1);
    else if (key === 'ArrowRight') d.setDate(d.getDate() + 1);
    else if (key === 'ArrowUp') d.setDate(d.getDate() - 7);
    else if (key === 'ArrowDown') d.setDate(d.getDate() + 7);
    currentDate = d;
    miniCalMonth = d.getMonth();
    miniCalYear = d.getFullYear();
  }

  function scrollSlotIntoView(minutes: number): void {
    if (!timeGridScrollEl) return;
    const slotTop = (minutes / 60) * hourHeight;
    const slotBottom = slotTop + hourHeight;
    const { scrollTop, clientHeight } = timeGridScrollEl;
    if (slotTop < scrollTop) {
      timeGridScrollEl.scrollTop = slotTop;
    } else if (slotBottom > scrollTop + clientHeight) {
      timeGridScrollEl.scrollTop = slotBottom - clientHeight;
    }
  }

  export function navigateMainCal(key: string, shift = false): void {
    if (viewMode === 'month') {
      if (key === 'Enter') {
        const first = getMonthEventsForDay(currentDate)[0];
        if (first) selectedEvent = first;
        return;
      }
      const d = new Date(currentDate);
      if (key === 'ArrowLeft') d.setDate(d.getDate() - 1);
      else if (key === 'ArrowRight') d.setDate(d.getDate() + 1);
      else if (key === 'ArrowUp') d.setDate(d.getDate() - 7);
      else if (key === 'ArrowDown') d.setDate(d.getDate() + 7);
      currentDate = d;
      return;
    }
    // Day / Week mode: navigate time slots
    const slotDate = selectedSlot?.date ?? new Date(currentDate);
    const slotMin  = selectedSlot?.minutes ?? 9 * 60;
    // Enter does what a double-click at the focused slot does: open the event there, otherwise create one.
    if (key === 'Enter') {
      const focusedBlock = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>('.event-block, .all-day-event');
      if (focusedBlock) { focusedBlock.click(); return; }
      if (selection) { createAt(selection.date, selection.from); return; }
      const first = getEventsForDay(slotDate).find(e => {
        const startMin = e.start.getHours() * 60 + e.start.getMinutes();
        const endMin   = e.end.getHours() * 60 + e.end.getMinutes();
        return startMin < slotMin + SLOT_MINUTES && endMin > slotMin;
      });
      if (first) selectedEvent = first;
      else createAt(slotDate, slotMin);
      return;
    }
    if (key === 'ArrowUp' || key === 'ArrowDown') {
      const m = Math.max(0, Math.min(24 * 60 - SLOT_MINUTES, slotMin + (key === 'ArrowUp' ? -SLOT_MINUTES : SLOT_MINUTES)));
      if (shift) selectBetween(slotDate, selection && isSameDay(selection.date, slotDate) ? selection.anchor : slotMin, m);
      else selection = null;
      selectedSlot = { date: slotDate, minutes: m };
      scrollSlotIntoView(m);
    } else if (key === 'ArrowLeft' || key === 'ArrowRight') {
      const d = new Date(viewMode === 'day' ? currentDate : slotDate);
      d.setDate(d.getDate() + (key === 'ArrowLeft' ? -1 : 1));
      currentDate = d;
      selectedSlot = { date: d, minutes: slotMin };
      selection = null;
    }
  }

  export function hasDetailModal(): boolean {
    return !!selectedEvent;
  }

  // The mail and tickets linked to the event whose details are open.
  let linkedMail = $state<LinkedMail[]>([]);
  $effect(() => {
    const id = selectedEvent?.id;
    linkedMail = [];
    if (!id || !loadLinkedMail) return;
    loadLinkedMail(id).then((list) => { if (selectedEvent?.id === id) linkedMail = list; }).catch(() => {});
  });

  // React to external request to open new event modal
  $effect(() => {
    if (requestNewEvent && requestNewEvent > 0) {
      openNewEvent();
      onResetNewEvent?.();
    }
  });

  // React to prefilled meeting request (e.g. from Contacts "Meet" button)
  $effect(() => {
    const p = prefillMeeting;
    if (p) untrack(() => {
      openNewEvent();
      evTitle = p.title;
      evAttendees = p.attendees;
      if (p.start) {
        prefillId = p.id ?? null;
        evLocation = p.location ?? '';
        if (p.calendarKey && categories.some((c) => !c.readOnly && calendarKey(c) === p.calendarKey)) evCalendarKey = p.calendarKey;
        evIsAllDay = !!p.allDay;
        evDate = p.start.slice(0, 10);
        if (p.start.length >= 16) setStartTime(p.start.slice(11, 16));
        if (p.end && p.end.slice(0, 10) >= evDate) {
          evEndDays = Math.round((new Date(p.end.slice(0, 10) + 'T00:00:00').getTime() - new Date(evDate + 'T00:00:00').getTime()) / 86400000);
          endDatePicked = true;
          if (p.end.length >= 16) evEndTime = p.end.slice(11, 16);
        }
        currentDate = new Date(evDate + 'T00:00:00');
      } else {
        evIsOnline = true;
      }
      onResetPrefillMeeting?.();
    });
  });
</script>

<div class="calendar-view">
  <!-- Sidebar -->
  <div class="calendar-sidebar" class:pane-focused={calFocusedPane === 'cal-sidebar'}>
    <!-- Mini Month Calendar -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="mini-cal" onmousedown={() => onFocusPaneRequest?.('cal-mini-inner')}>
      <div class="mini-cal-header">
        <div class="mini-cal-color"></div>
        <span class="mini-cal-title" class:active={calInnerPane === 'cal-mini-inner'}>{formatMonthYear(new Date(miniCalYear, miniCalMonth))}</span>
        <div class="mini-cal-nav">
          <button class="mini-cal-btn" tabindex="-1" onclick={miniCalPrev} data-tooltip={t('calendar.previousMonth')} data-tooltip-position="bottom" aria-label={t('calendar.previousMonth')}>
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 18 9 12 15 6"/></svg>
          </button>
          <button class="mini-cal-btn" tabindex="-1" onclick={miniCalNext} data-tooltip={t('calendar.nextMonth')} data-tooltip-position="bottom" aria-label={t('calendar.nextMonth')}>
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 6 15 12 9 18"/></svg>
          </button>
        </div>
      </div>
      <div class="mini-cal-weekdays" class:with-weeks={showWeekNumbers()}>
        {#if showWeekNumbers()}<span class="mini-cal-week"></span>{/if}
        {#each weekdayNames(firstDayOfWeek(), 'narrow') as day}
          <span class="mini-cal-weekday">{day}</span>
        {/each}
      </div>
      <div class="mini-cal-days" class:week-mode={viewMode === 'week'} class:with-weeks={showWeekNumbers()}>
        {#each miniCalGrid as day, i}
          {#if showWeekNumbers() && i % 7 === 0}
            <span class="mini-cal-week" title={weekLabel(day)}>{weekNumber(day, firstDayOfWeek(), firstWeekRule())}</span>
          {/if}
          <button
            class="mini-cal-day"
            class:other-month={day.getMonth() !== miniCalMonth}
            class:today={isSameDay(day, today)}
            class:selected={viewMode !== 'week' && isSameDay(day, currentDate)}
            class:week-selected={viewMode === 'week' && isInSelectedWeek(day)}
            class:has-event={filteredEvents.some((e) => onDay(e, day))}
            onclick={() => {
              if (viewMode === 'month') {
                const d = new Date(currentDate);
                d.setFullYear(day.getFullYear());
                d.setMonth(day.getMonth());
                currentDate = d;
                miniCalMonth = day.getMonth();
                miniCalYear = day.getFullYear();
              } else {
                selectMiniCalDay(day);
              }
            }}
          >
            {day.getDate()}
          </button>
        {/each}
      </div>
    </div>

    <!-- My Calendars + Other Calendars -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="cal-list-wrapper">
      {#each accountGroups.length ? accountGroups : [null] as group (group?.id ?? '')}
      {@const mine = group ? categories.filter((c) => c.accountId === group.id) : categories}
      {#if group}<AccountHead {group} actions={accountHead} />{/if}
      {#if !group || !accountHead?.collapsed(group.id)}
      <div class="calendar-list" onmousedown={() => onFocusPaneRequest?.('cal-list-inner')}>
        {#each mine.filter(c => c.group !== 'other') as cat}
          {@const idx = categories.indexOf(cat)}
          <label class="calendar-item sidebar-row" class:item-focused={calFocusedPane === 'cal-sidebar' && calInnerPane === 'cal-list-inner' && calListFocusedIndex === idx}>
            <button
              type="button"
              class="toggle-switch"
              class:on={cat.visible}
              style="--toggle-color: {cat.color}"
              onclick={() => { cat.visible = !cat.visible; onVisibilityChange?.(); }}
              aria-label={t('calendar.toggle', { name: calendarDisplayName(cat) })}
            ><span class="toggle-knob"></span></button>
            <span class="calendar-item-name" title={calendarDisplayName(cat)}>{calendarDisplayName(cat)}</span>
          </label>
        {/each}
      </div>

      {#if mine.some(c => c.group === 'other')}
      <div class="calendar-list" onmousedown={() => onFocusPaneRequest?.('cal-list-inner')}>
        <h3 class="sidebar-section-title">{t('calendar.otherCalendars')}</h3>
        {#each mine.filter(c => c.group === 'other') as cat}
          {@const idx = categories.indexOf(cat)}
          <label class="calendar-item sidebar-row" class:item-focused={calFocusedPane === 'cal-sidebar' && calInnerPane === 'cal-list-inner' && calListFocusedIndex === idx}>
            <button
              type="button"
              class="toggle-switch"
              class:on={cat.visible}
              style="--toggle-color: {cat.color}"
              onclick={() => { cat.visible = !cat.visible; onVisibilityChange?.(); }}
              aria-label={t('calendar.toggle', { name: calendarDisplayName(cat) })}
            ><span class="toggle-knob"></span></button>
            <span class="calendar-item-name" title={calendarDisplayName(cat)}>{calendarDisplayName(cat)}</span>
          </label>
        {/each}
      </div>
      {/if}
      {/if}
      {/each}
    </div>
  </div>

  <!-- Main Calendar Area -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="calendar-main" class:pane-focused={calFocusedPane === 'cal-main'} onmousedown={() => onFocusPaneRequest?.('cal-main')}>
    {#if isSearching}
    <!-- Search Results Pane -->
    <div class="search-results-pane">
      <div class="search-list" class:pane-focused={calFocusedPane === 'cal-main'}>
        <div class="search-list-header">
          <div class="cal-header-color"></div>
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/></svg>
          <span>{t('calendar.resultsFor', { query: searchQuery })}</span>
        </div>
        <div class="search-list-scroll" bind:this={searchListScrollEl}>
          {#if searchResults.upcoming.length > 0}
            <div class="search-group-label">{t('calendar.upNext')}</div>
            {#each searchResults.upcoming as event}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <div
                class="search-event-item"
                class:active={searchSelectedEvent?.id === event.id}
                tabindex="-1"
                onclick={() => (searchSelectedEvent = event)}
              >
                <div class="search-event-color" style="background: {event.color}"></div>
                <div class="search-event-info">
                  <span class="search-event-title">{event.title}</span>
                  <span class="search-event-time">
                    {#if spansDays(event)}
                      {whenText(event)}
                    {:else}
                      {formatRegional(event.start, { weekday: 'short', month: 'short', day: 'numeric' })}
                      {#if !event.isAllDay}
                      — {formatTimeRange(event.start, event.end)}
                    {:else}
                      — {t('calendar.allDay')}
                    {/if}
                    {/if}
                  </span>
                  {#if event.location}
                    <span class="search-event-location">{event.location}</span>
                  {/if}
                </div>
                <div class="search-event-badges">
                    <div class="search-hover-actions">
                        <button class="search-hover-btn" tabindex="-1" aria-label="Edit event" data-tooltip={t('calendar.editEvent')} onclick={(e) => { e.stopPropagation(); searchSelectedEvent = event; openEditEvent(event); }}>
                            <svg width="14" height="14" viewBox="0 0 24 24"><path fill="currentColor" d="M13.25 4a.75.75 0 0 1 0 1.5h-7A1.75 1.75 0 0 0 4.5 7.25v10.5c0 .966.784 1.75 1.75 1.75h10.5a1.75 1.75 0 0 0 1.75-1.75v-7a.75.75 0 0 1 1.5 0v7A3.25 3.25 0 0 1 16.75 21H6.25A3.25 3.25 0 0 1 3 17.75V7.25A3.25 3.25 0 0 1 6.25 4zm6.47-.78a.75.75 0 1 1 1.06 1.06L10.59 14.47L9 15l.53-1.59z"/></svg>
                        </button>
                        <button class="search-hover-btn search-hover-delete" tabindex="-1" aria-label="Delete event" data-tooltip={t('calendar.deleteEvent')} onclick={(e) => { e.stopPropagation(); searchSelectedEvent = event; confirmDeleteEvent(event); if (!event.recurrence) searchSelectedEvent = null; }}>
                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6l-1 14a2 2 0 01-2 2H8a2 2 0 01-2-2L5 6"/><path d="M10 11v6"/><path d="M14 11v6"/><path d="M9 6V4a1 1 0 011-1h4a1 1 0 011 1v2"/></svg>
                        </button>
                    </div>
                    {#if event.recurrence}
                        <svg class="search-event-recur" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-label={t('calendar.recurring')}>
                            <polyline points="23 4 23 10 17 10"/><polyline points="1 20 1 14 7 14"/><path d="M3.51 9a9 9 0 0114.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0020.49 15"/>
                        </svg>
                    {/if}
                </div>
              </div>
            {/each}
          {/if}
          {#if searchResults.past.length > 0}
            <div class="search-group-label">{t('calendar.past')}</div>
            {#each searchResults.past as event}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <div
                class="search-event-item"
                class:active={searchSelectedEvent?.id === event.id}
                tabindex="-1"
                onclick={() => (searchSelectedEvent = event)}
              >
                <div class="search-event-color" style="background: {event.color}"></div>
                <div class="search-event-info">
                  <span class="search-event-title">{event.title}</span>
                  <span class="search-event-time">
                    {#if spansDays(event)}
                      {whenText(event)}
                    {:else}
                      {formatRegional(event.start, { weekday: 'short', month: 'short', day: 'numeric', year: 'numeric' })}
                      {#if !event.isAllDay}
                      — {formatTimeRange(event.start, event.end)}
                    {:else}
                      — {t('calendar.allDay')}
                    {/if}
                    {/if}
                  </span>
                  {#if event.location}
                    <span class="search-event-location">{event.location}</span>
                  {/if}
                </div>
                <div class="search-event-badges">
                    <div class="search-hover-actions">
                        <button class="search-hover-btn" tabindex="-1" aria-label="Edit event" data-tooltip={t('calendar.editEvent')} onclick={(e) => { e.stopPropagation(); searchSelectedEvent = event; openEditEvent(event); }}>
                            <svg width="14" height="14" viewBox="0 0 24 24"><path fill="currentColor" d="M13.25 4a.75.75 0 0 1 0 1.5h-7A1.75 1.75 0 0 0 4.5 7.25v10.5c0 .966.784 1.75 1.75 1.75h10.5a1.75 1.75 0 0 0 1.75-1.75v-7a.75.75 0 0 1 1.5 0v7A3.25 3.25 0 0 1 16.75 21H6.25A3.25 3.25 0 0 1 3 17.75V7.25A3.25 3.25 0 0 1 6.25 4zm6.47-.78a.75.75 0 1 1 1.06 1.06L10.59 14.47L9 15l.53-1.59z"/></svg>
                        </button>
                        <button class="search-hover-btn search-hover-delete" tabindex="-1" aria-label="Delete event" data-tooltip={t('calendar.deleteEvent')} onclick={(e) => { e.stopPropagation(); searchSelectedEvent = event; confirmDeleteEvent(event); if (!event.recurrence) searchSelectedEvent = null; }}>
                            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6l-1 14a2 2 0 01-2 2H8a2 2 0 01-2-2L5 6"/><path d="M10 11v6"/><path d="M14 11v6"/><path d="M9 6V4a1 1 0 011-1h4a1 1 0 011 1v2"/></svg>
                        </button>
                        </div>
                        {#if event.recurrence}
                        <svg class="search-event-recur" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-label={t('calendar.recurring')}>
                            <polyline points="23 4 23 10 17 10"/><polyline points="1 20 1 14 7 14"/><path d="M3.51 9a9 9 0 0114.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0020.49 15"/>
                        </svg>
                        {/if}
                    </div>
                </div>
            {/each}
          {/if}
          {#if searchResults.upcoming.length === 0 && searchResults.past.length === 0}
            <div class="search-empty">
              <svg width="32" height="32" viewBox="0 0 24 24" fill="none" stroke="var(--text-tertiary)" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/></svg>
              <p>{t('calendar.noEventsFound')}</p>
            </div>
          {/if}
        </div>
      </div>
      <div class="search-detail">
        {#if searchSelectedEvent}
          <div class="search-detail-card">
            <div class="search-detail-header">
              <div class="search-detail-color" style="background: {searchSelectedEvent.color}"></div>
              <h2 class="search-detail-title">{searchSelectedEvent.title}</h2>
            </div>
            <div class="search-detail-body">
              <div class="event-detail-row">
                <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/></svg>
                <span>
                  {whenText(searchSelectedEvent)}
                </span>
              </div>
              {#if searchSelectedEvent.recurrence}
                <div class="event-detail-row">
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
                    <polyline points="23 4 23 10 17 10"/><polyline points="1 20 1 14 7 14"/><path d="M3.51 9a9 9 0 0114.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0020.49 15"/>
                  </svg>
                  <span>Repeats {searchSelectedEvent.recurrence.freq}{searchSelectedEvent.recurrence.interval > 1 ? ` every ${searchSelectedEvent.recurrence.interval}` : ''}{searchSelectedEvent.recurrence.endDate ? ` until ${formatShortDate(new Date(searchSelectedEvent.recurrence.endDate + 'T12:00:00'))}` : ''}</span>
                </div>
              {/if}
              {#if searchSelectedEvent.location}
                <div class="event-detail-row">
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M21 10c0 7-9 13-9 13s-9-6-9-13a9 9 0 0118 0z"/><circle cx="12" cy="10" r="3"/></svg>
                  <span>{searchSelectedEvent.location}</span>
                </div>
              {/if}
              {#if searchSelectedEvent.isOnlineMeeting}
                {@const ended = searchSelectedEvent.end < new Date()}
                <div class="event-detail-row event-detail-link" class:disabled={ended || !searchSelectedEvent.meetingUrl}>
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M15 10l5-3v10l-5-3z"/><rect x="1" y="6" width="14" height="12" rx="2"/></svg>
                  {#if searchSelectedEvent.meetingUrl && !ended}
                    <a href={searchSelectedEvent.meetingUrl} data-tooltip={searchSelectedEvent.meetingUrl} onclick={(e) => { e.preventDefault(); shellOpen(searchSelectedEvent!.meetingUrl!); }}>{t('calendar.joinMeetingShortcutJ')}</a>
                  {:else if ended}
                    <span>{t('calendar.meetingEnded')}</span>
                  {:else}
                    <span>{t('calendar.joinMeeting')}</span>
                  {/if}
                </div>
              {/if}
              {#if searchSelectedEvent.calendarName}
                <div class="event-detail-row">
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="18" rx="2"/><line x1="3" y1="10" x2="21" y2="10"/><line x1="8" y1="2" x2="8" y2="6"/><line x1="16" y1="2" x2="16" y2="6"/></svg>
                  <span>{searchSelectedEvent.calendarName}</span>
                </div>
              {/if}
              {#if searchSelectedEvent.description}
                <div class="event-detail-desc">{searchSelectedEvent.description}</div>
              {/if}
              {#if searchSelectedEvent.attendees && searchSelectedEvent.attendees.length > 0}
                <div class="event-detail-attendees">
                  <h4>{t('calendar.attendees')}</h4>
                  {#each searchSelectedEvent.attendees as a}
                    {@const photo = contacts.find((c) => { const k = a.email.toLowerCase(); return c.email.toLowerCase() === k || (c.emails ?? []).some((e) => e.email.toLowerCase() === k); })?.photoUrl}
                    <div class="event-attendee">
                      {#if photo}
                        <img class="event-attendee-avatar" src={photo} alt="" />
                      {:else}
                        <span class="event-attendee-avatar" style="background: {contactColour(a.email)}">{a.initials}</span>
                      {/if}
                      <span>{a.name}</span>
                    </div>
                  {/each}
                </div>
              {/if}
            </div>
          </div>
        {:else}
          <div class="search-detail-empty">
            <svg width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="var(--text-tertiary)" stroke-width="0.75" stroke-linecap="round" stroke-linejoin="round">
              <rect x="3" y="4" width="18" height="18" rx="2"/><line x1="3" y1="10" x2="21" y2="10"/><line x1="8" y1="2" x2="8" y2="6"/><line x1="16" y1="2" x2="16" y2="6"/>
            </svg>
            <p>{t('calendar.selectEventDetails')}</p>
          </div>
        {/if}
      </div>
    </div>
    {:else}
    <!-- Calendar Header -->
    <div class="calendar-header">
      <div class="cal-header-left">
      <div class="cal-header-color"></div>
        <button class="cal-today-btn" onclick={goToToday} data-tooltip={t('calendar.goToToday')} data-tooltip-position="bottom-start">{t('common.today')}</button>
        <div class="cal-nav-arrows">
          <button class="cal-nav-btn" onclick={() => navigateWeek(-1)} data-tooltip={t('common.previous')} data-tooltip-position="bottom" aria-label={t('common.previous')}>
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 18 9 12 15 6"/></svg>
          </button>
          <button class="cal-nav-btn" onclick={() => navigateWeek(1)} data-tooltip={t('common.next')} data-tooltip-position="bottom" aria-label={t('common.next')}>
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 6 15 12 9 18"/></svg>
          </button>
        </div>
        <span class="cal-header-title">{getHeaderLabel()}</span>
      </div>
    </div>

    {#if viewMode === 'month'}
      <!-- Month View -->
      <div class="month-view">
        <div class="month-weekday-headers">
          {#each weekdayNames(firstDayOfWeek(), 'long') as day}
            <div class="month-weekday-header">{day}</div>
          {/each}
        </div>
        <div class="month-grid">
          {#each getMonthViewGrid() as day, i}
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <div
              class="month-cell"
              class:other-month={day.getMonth() !== currentDate.getMonth()}
              class:today={isSameDay(day, today)}
              class:selected={isSameDay(day, currentDate)}
              data-drop-day={dayKey(day)}
              onclick={(e) => handleMonthCellClick(e, day)}
            >
              {#if showWeekNumbers() && i % 7 === 0}
                <span class="month-cell-week">{weekLabel(day)}</span>
              {/if}
              <span class="month-cell-day" class:today-circle={isSameDay(day, today)}>{day.getDate()}</span>
              <div class="month-cell-events">
                {#each getMonthEventsForDay(day).slice(0, 3) as event}
                  <button
                    class="month-event-pill"
                    class:dragging={drag?.moved && drag.id === event.id}
                    class:tentative={isTentative(event)}
                    class:unanswered={isUnanswered(event)}
                    class:followed={isInvitation(event) && ownStatus(event) === 'FOLLOWED'}
                    onpointerdown={(e) => startDrag(e, event, 'month')}
                    style="background: {event.color}80; color: var(--text-primary); border-left: 4px solid {event.color};"
                    onclick={() => (selectedEvent = event)}
                    data-tooltip={event.title}
                    data-tooltip-position="bottom"
                  >
                    {#if !event.isAllDay}
                      <span class="month-event-time">{formatTime(event.start)}</span>
                    {/if}
                    <span>{event.title}</span>
                  </button>
                {/each}
                {#if getMonthEventsForDay(day).length > 3}
                  <span class="month-more">{t('calendar.more', { count: getMonthEventsForDay(day).length - 3 })}</span>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      </div>
    {:else}
      <!-- Day / Week View -->
      <div class="week-view">
        <!-- Day column headers -->
        <div class="week-header">
          <div class="time-gutter-header week-number-label">{showWeekNumbers() ? weekLabel(currentDate) : ''}</div>
          {#each viewMode === 'day' ? [currentDate] : weekDays as day}
            {@const hdr = formatDayHeader(day)}
            <div class="day-column-header" class:today={isSameDay(day, today)}>
              <span class="day-number">{hdr.day}</span>
              <span class="day-weekday">{hdr.weekday}</span>
            </div>
          {/each}
        </div>

        <!-- All-day events row -->
        <div class="all-day-row">
          <div class="time-gutter-header"></div>
          {#each viewMode === 'day' ? [currentDate] : weekDays as day}
            <div class="all-day-cell" data-drop-day={dayKey(day)}>
              {#each getAllDayEventsForDay(day) as event}
                <button
                  class="all-day-event"
                  class:dragging={drag?.moved && drag.id === event.id}
                  class:tentative={isTentative(event)}
                  class:unanswered={isUnanswered(event)}
                  class:followed={isInvitation(event) && ownStatus(event) === 'FOLLOWED'}
                  onpointerdown={(e) => startDrag(e, event, 'allDay')}
                  style="background: {event.color}80; color: var(--text-primary); border-left: 4px solid {event.color};"
                  onclick={() => (selectedEvent = event)}
                  data-tooltip={event.title}
                >
                  {event.title}
                </button>
              {/each}
            </div>
          {/each}
        </div>

        <!-- Time grid -->
        <div class="time-grid-scroll" bind:this={timeGridScrollEl} bind:clientHeight={gridHeight}>
          <div class="time-grid" style="height: {(END_HOUR - START_HOUR) * hourHeight}px">
            <!-- Hour lines -->
            <div class="time-gutter-col">
              {#each hours as hour}
                <div class="time-label" style="top: {hour * hourHeight}px">
                  {#if hour !== 0}
                    {formatRegional(new Date(2024, 0, 1, hour), { hour: 'numeric' })}
                  {/if}
                </div>
              {/each}
            </div>

            <div class="day-columns" role="region" aria-label={t('calendar.timeGrid')} aria-describedby="cal-grid-status">
              <div id="cal-grid-status" class="visually-hidden" aria-live="polite">{gridStatus}</div>
              {#each hours as hour}
                <div class="hour-line" style="top: {hour * hourHeight}px"></div>
                <div class="half-hour-line" style="top: {hour * hourHeight + hourHeight / 2}px"></div>
              {/each}

              {#each viewMode === 'day' ? [currentDate] : weekDays as day}
                {@const isWeekday = day.getDay() >= 1 && day.getDay() <= 5}
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                <div
                  class="day-column"
                  class:today={isSameDay(day, today)}
                  data-drop-day={dayKey(day)}
                  onpointerdown={(e) => startSelect(e, day)}
                  onclick={(e) => handleDayColumnClick(e, day)}
                  ondblclick={(e) => handleDayColumnDblClick(e, day)}
                >
                  {#if viewMode === 'week' && !isWeekday}
                    <div class="non-working-shade" style="top: 0; bottom: 0"></div>
                  {:else if viewMode === 'week' && isWeekday}
                    <div class="non-working-shade" style="top: 0; height: {8 * hourHeight}px"></div>
                    <div class="non-working-shade" style="top: {17 * hourHeight}px; bottom: 0"></div>
                  {/if}
                  {#if selectedSlot && isSameDay(selectedSlot.date, day) && selectedSlot.minutes !== null}
                    <div
                      class="slot-highlight"
                      style="top: {(selectedSlot.minutes / 60) * hourHeight}px; height: {hourHeight * SLOT_MINUTES / 60}px"
                    ></div>
                  {/if}
                  {#if selection && isSameDay(selection.date, day)}
                    <div
                      class="selection-block"
                      style="top: {(selection.from / 60) * hourHeight}px; height: {((selection.to - selection.from) / 60) * hourHeight}px"
                    >{formatTimeRange(atMinutes(day, selection.from), atMinutes(day, selection.to))}</div>
                  {/if}
                  {#each layoutEventsForDay(getEventsForDay(day)) as { event, column, totalColumns }}
                    <button
                      class="event-block"
                      class:dragging={drag?.moved && drag.id === event.id}
                      class:tentative={isTentative(event)}
                      class:unanswered={isUnanswered(event)}
                      class:followed={isInvitation(event) && ownStatus(event) === 'FOLLOWED'}
                      onpointerdown={(e) => startDrag(e, event, 'timed')}
                      style={getEventStyle(event, column, totalColumns, day)}
                      onclick={() => (selectedEvent = event)}
                      data-tooltip={getEventTooltip(event)}
                      data-tooltip-position="right"
                      aria-label={event.title}
                    >
                      <span class="event-title">{event.title}</span>
                      {#if drag?.moved && drag.id === event.id}
                        <span class="event-location">{formatTimeRange(event.start, event.end)}</span>
                      {:else if event.location}
                        <span class="event-location">{event.location}</span>
                      {/if}
                    </button>
                  {/each}
                </div>
              {/each}
            </div>

            <!-- Current time indicator -->
            {#if (viewMode === 'day' ? [currentDate] : weekDays).some((d) => isSameDay(d, today))}
              {@const nowMinutes = clockNow().getHours() * 60 + clockNow().getMinutes()}
              {@const dayIndex = (viewMode === 'day' ? [currentDate] : weekDays).findIndex((d) => isSameDay(d, today))}
              {#if dayIndex >= 0}
                <div
                  class="now-dashline"
                  style="top: {(nowMinutes / 60) * hourHeight}px; left: 60px; width: calc({dayIndex} * (100% - 60px) / {viewMode === 'day' ? 1 : 7})"
                ></div>
                <div
                  class="now-indicator"
                  style="top: {(nowMinutes / 60) * hourHeight}px; left: calc(60px + {dayIndex} * (100% - 60px) / {viewMode === 'day' ? 1 : 7}); width: calc((100% - 60px) / {viewMode === 'day' ? 1 : 7})"
                >
                  <div class="now-dot"></div>
                  <div class="now-line"></div>
                </div>
              {/if}
            {/if}
          </div>
        </div>
      </div>
    {/if}
    {/if}
  </div>

  <!-- Event Detail Popup -->
  {#if selectedEvent}
    <div class="event-detail-overlay" onclick={() => (selectedEvent = null)} role="presentation">
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="event-detail-card" use:resizableDialog={'eventDetails'} onclick={(e) => e.stopPropagation()} onkeydown={handleDetailKeydown} role="dialog" tabindex="-1">
        <div class="event-detail-header" style="border-left: 4px solid {selectedEvent.color}">
          <h2 class="event-detail-title">{selectedEvent.title}</h2>
          <button class="event-detail-close" onclick={() => (selectedEvent = null)} data-tooltip={t('common.close')} data-tooltip-position="bottom" aria-label={t('common.close')}>
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
          </button>
        </div>
        <div class="event-detail-body">
          <div class="event-detail-row">
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/></svg>
            <span>
              {whenText(selectedEvent)}
              {#if !selectedEvent.isAllDay}
                {#if selectedEvent.sourceTzid && selectedEvent.sourceTzid !== Intl.DateTimeFormat().resolvedOptions().timeZone}
                  <br />{t('invite.zoneNote', { zone: selectedEvent.sourceTzid })}
                {/if}
              {/if}
            </span>
          </div>
          {#if selectedEvent.location}
            <div class="event-detail-row">
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M21 10c0 7-9 13-9 13s-9-6-9-13a9 9 0 0118 0z"/><circle cx="12" cy="10" r="3"/></svg>
              <span>{selectedEvent.location}</span>
            </div>
          {/if}
          {#if selectedEvent.isOnlineMeeting}
            {@const ended = selectedEvent.end < new Date()}
            <div class="event-detail-row event-detail-link" class:disabled={ended || !selectedEvent.meetingUrl}>
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M15 10l5-3v10l-5-3z"/><rect x="1" y="6" width="14" height="12" rx="2"/></svg>
              {#if selectedEvent.meetingUrl && !ended}
                <a href={selectedEvent.meetingUrl} data-tooltip={selectedEvent.meetingUrl} onclick={(e) => { e.preventDefault(); shellOpen(selectedEvent!.meetingUrl!); selectedEvent = null; }}>{t('calendar.joinMeetingShortcut')}</a>
              {:else if ended}
                <span>{t('calendar.meetingEnded')}</span>
              {:else}
                <span>{t('calendar.joinMeeting')}</span>
              {/if}
            </div>
          {/if}
          {#if selectedEvent.description}
            <div class="event-detail-desc">{selectedEvent.description}</div>
          {/if}
          {#if linkedMail.length > 0}
            <div class="event-detail-attendees">
              <h4>{t('calendarSuggest.linkedMail')}</h4>
              {#each linkedMail as mail (mail.emailId)}
                <div class="event-linked-mail">
                  <span>{mail.subject} · {mail.from} · {formatRegional(new Date(mail.date), { month: 'short', day: 'numeric' })}</span>
                  {#each mail.attachments as a (a.index)}
                    <button type="button" class="btn btn-secondary event-linked-file" onclick={() => onOpenLinkedAttachment?.(mail, a.index)}>{a.filename}</button>
                  {/each}
                </div>
              {/each}
            </div>
          {/if}
          {#if selectedEvent.organizer}
            <div class="event-detail-row">
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0116 0"/></svg>
              <span>{t('invite.organizer')}: {selectedEvent.organizer.name}{#if selectedEvent.organizer.name !== selectedEvent.organizer.email}{` <${selectedEvent.organizer.email}>`}{/if}</span>
            </div>
          {/if}
          {#if selectedEvent.attendees && selectedEvent.attendees.length > 0}
            <div class="event-detail-attendees">
              <h4>{t('calendar.attendees')}</h4>
              {#each selectedEvent.attendees as a}
                {@const photo = contacts.find((c) => { const k = a.email.toLowerCase(); return c.email.toLowerCase() === k || (c.emails ?? []).some((e) => e.email.toLowerCase() === k); })?.photoUrl}
                <div class="event-attendee">
                  {#if photo}
                    <img class="event-attendee-avatar" src={photo} alt="" />
                  {:else}
                    <span class="event-attendee-avatar" style="background: {contactColour(a.email)}">{a.initials}</span>
                  {/if}
                  <span>{a.name}</span>
                  {#if a.status && statusKnown(a)}<span class="event-attendee-status" data-status={a.status}>{statusLabel(a.status)}</span>{/if}
                </div>
              {/each}
            </div>
          {/if}
          {#if isInvitation(selectedEvent)}
            {@const mine = ownStatus(selectedEvent)}
            <p class="event-detail-note">{t('calendar.readOnlyInvitation')}</p>
            <div class="event-detail-respond" role="group" aria-label={t('calendar.yourAnswer')}>
              <span class="event-detail-respond-label">{t('invite.yourResponse', { status: statusLabel(mine) })}</span>
              <textarea class="event-detail-comment" rows="2" bind:value={rsvpComment} placeholder={t('invite.comment')} aria-label={t('invite.comment')}></textarea>
              <button class="btn btn-secondary" aria-pressed={mine === 'ACCEPTED'} onclick={() => respondToSelected('accepted')}>{t('invite.accept')}</button>
              <button class="btn btn-secondary" aria-pressed={mine === 'TENTATIVE'} onclick={() => respondToSelected('tentative')}>{t('invite.tentative')}</button>
              <button class="btn btn-secondary" aria-pressed={mine === 'FOLLOWED'} disabled={mine === 'FOLLOWED'} onclick={() => respondToSelected('followed')}>{t('invite.follow')}</button>
              <button class="btn btn-secondary" aria-pressed={mine === 'DECLINED'} onclick={() => respondToSelected('declined')}>{t('invite.decline')}</button>
            </div>
          {/if}
          {#if !isTask(selectedEvent)}
          <div class="event-detail-actions">
            {#if !isInvitation(selectedEvent)}
            <button bind:this={detailEditBtnEl} class="btn btn-primary" onclick={() => openEditEvent(selectedEvent!)}>
              <svg width="14" height="14" viewBox="0 0 24 24">
                <path fill="currentColor" d="M13.25 4a.75.75 0 0 1 0 1.5h-7A1.75 1.75 0 0 0 4.5 7.25v10.5c0 .966.784 1.75 1.75 1.75h10.5a1.75 1.75 0 0 0 1.75-1.75v-7a.75.75 0 0 1 1.5 0v7A3.25 3.25 0 0 1 16.75 21H6.25A3.25 3.25 0 0 1 3 17.75V7.25A3.25 3.25 0 0 1 6.25 4zm6.47-.78a.75.75 0 1 1 1.06 1.06L10.59 14.47L9 15l.53-1.59z"/>
              </svg>
              {t('calendar.editBtn')}
            </button>
            {/if}
            <button bind:this={detailDeleteBtnEl} class="btn btn-danger" onclick={() => confirmDeleteEvent(selectedEvent!)}>
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
                <polyline points="3 6 5 6 21 6"/><path d="M19 6l-1 14a2 2 0 01-2 2H8a2 2 0 01-2-2L5 6"/><path d="M10 11v6"/><path d="M14 11v6"/><path d="M9 6V4a1 1 0 011-1h4a1 1 0 011 1v2"/>
              </svg>
              {t('calendar.deleteBtn')}
            </button>
          </div>
          {/if}
        </div>
      </div>
    </div>
  {/if}
</div>

<!-- Event Edit/Create Modal -->
{#if showEventModal}
  <div class="ev-modal-overlay" onclick={closeEventModal} role="presentation">
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="ev-modal" use:resizableDialog={'eventEdit'} bind:this={evModalEl} onclick={(e) => e.stopPropagation()} role="dialog" tabindex="-1" onkeydown={(e) => {
      if (e.key === 'Escape') { e.preventDefault(); closeEventModal(); }
      else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey) && evTitle.trim()) {
        e.preventDefault();
        // Leaving the field commits a time or date still being typed before the save reads it.
        (document.activeElement as HTMLElement | null)?.blur();
        saveEvent();
      }
      e.stopPropagation();
    }}>
      <div class="ev-modal-header">
        <h2 class="ev-modal-title">{editingEventId ? t('calendar.editEventTitle') : t('calendar.newEventTitle')}</h2>
        <button class="ev-modal-close" tabindex="-1" onclick={closeEventModal} data-tooltip={t('common.close')} data-tooltip-position="bottom" aria-label={t('common.close')}>
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
        </button>
      </div>
      <div class="ev-modal-body" bind:this={evModalBodyEl}>
        <div class="ev-field">
          <label class="ev-label" for="ev-title">{t('calendar.title')}</label>
          <input autocomplete="off" id="ev-title" type="text" class="ev-input" bind:value={evTitle} placeholder={t('calendar.addTitle')} />
        </div>

        <div class="ev-time-row">
          <div class="ev-field ev-field-half">
            <label class="ev-label" for="ev-date">{t('calendar.startDate')}</label>
            <DatePicker id="ev-date" bind:value={evDate} placeholder={t('calendar.pickDate')} />
          </div>
          <div class="ev-field ev-field-half">
            <label class="ev-label" for="ev-end-date">{t('calendar.endDate')}</label>
            <DatePicker id="ev-end-date" bind:value={() => (evEndDate ? dayKey(evEndDate) : ''), setEndDate} placeholder={t('calendar.pickDate')} />
          </div>
        </div>

        {#if !evIsAllDay}
          <div class="ev-time-row">
            <div class="ev-field ev-field-half">
              <label class="ev-label" for="ev-start">{t('calendar.start')}</label>
              <TimePicker id="ev-start" bind:value={() => evStartTime, setStartTime} />
            </div>
            <div class="ev-field ev-field-half">
              <label class="ev-label" for="ev-end">{t('calendar.end')}</label>
              <TimePicker id="ev-end" bind:value={() => evEndTime, setEndTime} durationFrom={evEndDays === 0 ? toMinutes(evStartTime) : undefined} />
            </div>
          </div>
        {/if}

        <div class="ev-row">
          <label class="ev-checkbox-label">
            <button type="button" class="toggle-switch" class:on={evIsAllDay} onclick={toggleAllDay} aria-label={t('calendar.toggleAllDay')}><span class="toggle-knob"></span></button>
            {t('calendar.allDay')}
          </label>
        </div>

        <!-- Recurrence -->
        <div class="ev-row">
          <label class="ev-checkbox-label">
            <button type="button" class="toggle-switch" class:on={evRepeats} onclick={() => evRepeats = !evRepeats} aria-label={t('calendar.toggleRepeats')}><span class="toggle-knob"></span></button>
            {t('calendar.repeats')}
          </label>
        </div>
        {#if evRepeats}
          <div class="ev-recur-row">
            <span class="ev-recur-label">{t('calendar.every')}</span>
            <input autocomplete="off" type="text" inputmode="numeric" class="ev-input ev-input-small"
              value={evRecurInterval}
              onkeydown={(e) => { if (!/^[0-9]$/.test(e.key) && !['Backspace','Delete','ArrowLeft','ArrowRight','Tab','Home','End'].includes(e.key)) e.preventDefault(); }}
              oninput={(e) => { const raw = (e.target as HTMLInputElement).value.replace(/\D/g, '').slice(0, 3); (e.target as HTMLInputElement).value = raw; const v = parseInt(raw); evRecurInterval = v > 0 ? v : evRecurInterval; }}
            />
            <div class="ev-input-freq">
              <Select bind:value={evRecurFreq} options={recurFreqOptions} ariaLabel={t('calendar.repeats')} />
            </div>
          </div>
          {#if (evRecurFreq === 'monthly' || evRecurFreq === 'yearly') && evDate}
            <div class="ev-recur-byday">
              <label class="ev-byday-opt">
                <input autocomplete="off" type="radio" bind:group={evRecurByDayMode} value="date" />
                {t('calendar.onDay', { day: new Date(evDate + 'T00:00:00').getDate() })}
              </label>
              <label class="ev-byday-opt">
                <input autocomplete="off" type="radio" bind:group={evRecurByDayMode} value="weekday" />
                On {evRecurFreq === 'yearly' ? byDayLabelYearly(evDate) : byDayLabel(evDate)}
              </label>
            </div>
          {/if}
          <div class="ev-field">
            <label class="ev-label" for="ev-recur-end">{t('calendar.endDateOptional')}</label>
            <DatePicker id="ev-recur-end" bind:value={evRecurEndDate} placeholder={t('calendar.noEndDate')} optional />
          </div>
        {/if}

        <div class="ev-field">
          <label class="ev-label" for="ev-location">{t('calendar.location')}</label>
          <input autocomplete="off" id="ev-location" type="text" class="ev-input" bind:value={evLocation} placeholder={t('calendar.addLocation')} />
        </div>

        <div class="ev-row">
          <label class="ev-checkbox-label">
            <button type="button" class="toggle-switch" class:on={evIsOnline} onclick={() => evIsOnline = !evIsOnline} aria-label={t('calendar.toggleOnlineMeeting')}><span class="toggle-knob"></span></button>
            {t('calendar.onlineMeeting')}
          </label>
        </div>
        {#if evIsOnline}
          <div class="ev-field">
            <label class="ev-label" for="ev-meeting-url">{t('calendar.meetingUrl')}</label>
            <input autocomplete="off" id="ev-meeting-url" class="ev-input" type="url" placeholder="https://..." bind:value={evMeetingUrl} />
          </div>
        {/if}

        <div class="ev-field">
          <label class="ev-label" for="ev-alert">{t('calendar.alert')}</label>
          <Select id="ev-alert" bind:value={evAlertMinutes} options={alertOptions} />
        </div>

        <div class="ev-field">
          <label class="ev-label" for="ev-calendar">{t('calendar.calendarLabel')}</label>
          <Select id="ev-calendar" bind:value={evCalendarKey} options={calendarOptions} />
        </div>

        <div class="ev-field ev-field-desc">
          <label class="ev-label" for="ev-desc">{t('calendar.description')}</label>
          <textarea autocomplete="off" id="ev-desc" class="ev-input ev-textarea" bind:value={evDescription} placeholder={t('calendar.addDescription')} rows="3"></textarea>
        </div>

        <!-- Attendees -->
        <div class="ev-field">
          <span class="ev-label">{t('calendar.attendees')}</span>

          {#if evAttendees.length > 0}
            <div class="ev-att-list">
              {#each evAttendees as att}
                <div class="ev-att-chip">
                  <div class="ev-att-chip-name-group">
                    {#if att.photoUrl}
                      <img class="ev-att-chip-avatar" src={att.photoUrl} alt="" />
                    {:else}
                      <span class="ev-att-chip-avatar" style="background:{contactColour(att.email)}">{att.initials}</span>
                    {/if}
                    <span class="ev-att-chip-name">{att.name || att.email}</span>
                    <button class="ev-att-remove-btn" onclick={() => removeAttendee(att.email)} aria-label={t('common.remove')}>×</button>
                  </div>
                  <label class="ev-att-required-toggle">
                    <button type="button" class="toggle-switch toggle-switch-sm" class:on={att.role === 'required'} onclick={() => toggleAttendeeRole(att.email)} aria-label={t('calendar.required')}><span class="toggle-knob"></span></button>
                    <span class="ev-att-required-label">{t('calendar.required')}</span>
                  </label>
                </div>
              {/each}
            </div>
          {/if}

          <div class="ev-att-search-wrap">
            <input autocomplete="off"
              bind:this={attSearchEl}
              type="text"
              class="ev-input"
              placeholder={t('calendar.searchContacts')}
              bind:value={evAttendeeQuery}
              onfocus={openAttendeeDropdown}
              onblur={() => setTimeout(() => (evAttendeeDropdownOpen = false), 150)}
            />
            {#if evAttendeeDropdownOpen && evAttendeeResults.length > 0}
              <div class="ev-att-dropdown" style={attDropdownStyle}>
                {#each evAttendeeResults as c}
                  <button class="ev-att-option" onmousedown={(e) => { e.preventDefault(); addAttendee(c); }}>
                    {#if c.photoUrl}
                      <img class="ev-att-av" src={c.photoUrl} alt="" />
                    {:else}
                      <span class="ev-att-av" style="background:{contactColour(c.email)}">{c.initials}</span>
                    {/if}
                    <div class="ev-att-info">
                      <span class="ev-att-name">{c.name}</span>
                      <span class="ev-att-email">{c.email}</span>
                    </div>
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        </div>
      </div>
      <div class="ev-modal-footer">
        {#if editingEventId}
          <button class="btn btn-danger" onclick={deleteEvent}>{t('common.delete')}</button>
          {#if onDuplicateEvent}
            <button class="btn btn-secondary" data-tooltip={t('calendar.duplicateHint')}
              onclick={() => { if (editingEventId) { rememberCalendar(evCalendarKey); onDuplicateEvent(editingEventId, evCalendarAccount, evCalendarId); } closeEventModal(); }}>{t('calendar.duplicate')}</button>
          {/if}
        {/if}
        <div class="ev-footer-spacer"></div>
        <button class="btn btn-secondary" onclick={closeEventModal}>{t('common.cancel')}</button>
        <button class="btn btn-primary" onclick={saveEvent} disabled={!evTitle.trim()}>{t('common.save')}</button>
      </div>
    </div>
  </div>
{/if}

{#if (showDeleteRecurDialog && pendingDeleteEvent) || pendingEdit}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="ev-modal-overlay" onclick={closeRecurDialog}
    onkeydown={(e) => {
      e.stopPropagation();
      if (e.key === 'Escape') { closeRecurDialog(); return; }
      if (e.key === 'Tab') { e.preventDefault(); return; }
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        const btns = [...(e.currentTarget as HTMLElement).querySelectorAll('.ev-delete-recur-dialog button')] as HTMLElement[];
        const idx = btns.indexOf(document.activeElement as HTMLElement);
        const next = e.key === 'ArrowDown' ? (idx + 1) % btns.length : (idx - 1 + btns.length) % btns.length;
        btns[next]?.focus();
      }
    }}>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="ev-delete-recur-dialog" onclick={(e) => e.stopPropagation()} use:focusFirst>
      <h3 class="ev-delete-recur-title">{t(pendingEdit ? 'calendar.editRecurring' : 'calendar.deleteRecurring')}</h3>
      <p class="ev-delete-recur-desc">{t(pendingEdit ? 'calendar.editRecurringDesc' : 'calendar.deleteRecurringDesc', { title: pendingEdit?.series.title ?? pendingDeleteEvent?.title ?? '' })}</p>
      <div class="ev-delete-recur-actions">
        <button class="btn btn-secondary" onclick={() => chooseRecur('single')}>{t('calendar.thisEventOnly')}</button>
        <button class="btn btn-secondary" onclick={() => chooseRecur('future')}>{t('calendar.thisAndFuture')}</button>
        <button class="btn {pendingEdit ? 'btn-secondary' : 'btn-danger'}" onclick={() => chooseRecur('all')}>{t('calendar.allEvents')}</button>
      </div>
      <button class="btn btn-secondary ev-delete-recur-cancel" onclick={closeRecurDialog}>{t('common.cancel')}</button>
    </div>
  </div>
{/if}

<style>
  .event-attendee-status { margin-left: auto; font-size: 12px; color: var(--text-secondary); }
  .event-attendee-status[data-status='ACCEPTED'] { color: var(--success, #107c10); }
  .event-attendee-status[data-status='DECLINED'] { color: var(--danger); }
  .event-detail-note { margin: 8px 0 4px; font-size: 12px; color: var(--text-secondary); }
  .event-detail-respond { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin: 4px 0 8px; }
  .event-detail-respond-label { flex-basis: 100%; font-size: 12px; font-weight: 600; }
  .event-detail-comment {
    flex-basis: 100%;
    box-sizing: border-box;
    padding: 6px 8px;
    font: inherit;
    font-size: 12px;
    color: var(--text-primary);
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 4px;
    resize: vertical;
  }
  .event-detail-respond button[aria-pressed='true'] { box-shadow: inset 0 0 0 2px var(--accent); }
  .event-detail-card button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

  .calendar-view {
    display: flex;
    flex: 1;
    overflow: hidden;
    gap: 4px;
  }

  /* ── Sidebar ── */
  .calendar-sidebar {
    flex-shrink: 0;
    background-color: var(--bg-primary);
    width: 225px;
    gap: 24px;
    display: flex;
    flex-direction: column;
  }

  /* Mini Calendar */
  .mini-cal {
    justify-items: center;
    background-color: var(--bg-secondary);
    padding-bottom: 8px;
    border-radius: 4px;
  }

  .mini-cal-header {
    display: flex;
    align-items: center;
    width: 100%;
    justify-content: space-between;
    margin-bottom: 8px;
  }

  .mini-cal-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .mini-cal-title.active {
    color: var(--accent-text-active);
  }

  .mini-cal-nav {
    display: flex;
    gap: 2px;
  }

  .mini-cal-btn {
    width: 24px;
    height: 24px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 4px;
    color: var(--text-secondary);
  }

  .mini-cal-btn:hover {
    background: var(--bg-hover);
  }

  .mini-cal-weekdays {
    display: grid;
    grid-template-columns: repeat(7, 0fr);
    text-align: center;
    margin-bottom: 2px;
  }

  .mini-cal-weekday {
    width: 32px;
    font-size: 10px;
    color: var(--text-secondary);
    padding: 2px;
  }

  .mini-cal-days {
    display: grid;
    grid-template-columns: repeat(7, 0fr);
  }

  .mini-cal-weekdays.with-weeks, .mini-cal-days.with-weeks {
    grid-template-columns: repeat(8, 0fr);
  }

  .with-weeks .mini-cal-weekday, .with-weeks .mini-cal-day {
    width: 28px;
  }

  .mini-cal-week {
    width: 22px;
    font-size: 9px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .month-cell-week {
    align-self: flex-end;
    font-size: 10px;
    color: var(--text-secondary);
    height: 0;
    overflow: visible;
  }

  .week-number-label {
    font-size: 11px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .mini-cal-day {
    width: 32px;
    height: 28px;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 11px;
    color: var(--text-primary);
    cursor: pointer;
    position: relative;
    isolation: isolate;
    outline: none;
  }

  .mini-cal-day:hover {
    background: var(--bg-hover);
  }

  .mini-cal-day.other-month {
    color: var(--text-tertiary);
  }

  .mini-cal-day.today {
    color: var(--text-on-accent);
    font-weight: 600;
  }

  .mini-cal-day.today::before {
    content: '';
    position: absolute;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    background: var(--accent);
    z-index: -1;
  }

  .mini-cal-day.selected {
    background: var(--bg-selected, rgba(0, 120, 212, 0.2));
    color: var(--text-primary);
  }

  .mini-cal-day.week-selected {
    background: var(--bg-selected, rgba(0, 120, 212, 0.2));
    color: var(--text-primary);
  }

  .mini-cal-day.week-selected.today {
    color: var(--text-on-accent);
  }

  .mini-cal-day.week-selected.today::before {
    content: '';
    position: absolute;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    background: var(--accent);
    z-index: -1;
  }

  .mini-cal-day.has-event:not(.today) {
    border-bottom: 2px solid var(--accent-text);
  }

  .mini-cal-day:focus{
    z-index: 99;
  }

  /* Pane focus indicators */
  .calendar-sidebar.pane-focused .mini-cal-color {
    background-color: var(--accent-active);
  }

  .mini-cal-color {
    width: 4px;
    min-height: 40px;
    flex-shrink: 0;
  }

  .cal-list-wrapper {
    display: block;
  }

  .calendar-list:has(.item-focused) .sidebar-section-title {
    color: var(--accent-text-active);
  }

  .calendar-item.item-focused {
    background: var(--bg-hover);
  }

  /* Calendar list */
  .sidebar-section-title {
    padding: 8px 12px 0 20px;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
    margin-bottom: 8px;
    letter-spacing: 0.3px;
  }

  .calendar-item { cursor: pointer; }

  .toggle-switch {
    position: relative;
    width: 32px;
    height: 18px;
    border-radius: 9px;
    border: none;
    padding: 0;
    cursor: pointer;
    background: var(--border);
    flex-shrink: 0;
    transition: background 0.15s;
    outline: none;
  }

  .toggle-switch.on {
    background: var(--toggle-color, var(--accent));
  }
  
  .toggle-knob {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: white;
    transition: transform 0.15s;
    pointer-events: none;
  }
  
  .toggle-switch.on .toggle-knob {
    transform: translateX(14px);
  }

  .calendar-item-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  /* ── Main Calendar ── */
  .calendar-main {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    border-left: 2px solid transparent;
    background-color: var(--bg-secondary);
    border-radius: 4px;
  }

  .calendar-main.pane-focused .cal-header-color {
    background-color: var(--accent-active);
  }

    .calendar-main.pane-focused .calendar-header {
        color: var(--accent-text-active);
    }

  .cal-header-color {
    width: 4px;
    min-height: 40px;
    flex-shrink: 0;
  }

  .month-cell.selected {
    background: var(--bg-selected, rgba(0, 120, 212, 0.2));
  }

  .calendar-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    border-bottom: 1px solid var(--border-light);
    flex-shrink: 0;
    height: 40px;
    color: var(--text-secondary);
  }

  .cal-header-left {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .cal-today-btn {
    padding: 4px 12px;
    border: 1px solid var(--border);
    border-radius: 4px;
    font-size: 12px;
    font-weight: 600;
    background: var(--bg-primary);
  }

  .cal-today-btn:hover {
    background: var(--bg-hover);
  }

  .cal-nav-arrows {
    display: flex;
    gap: 1px;
  }

  .cal-nav-btn {
    width: 28px;
    height: 28px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 4px;
    color: var(--text-secondary);
  }

  .cal-nav-btn:hover {
    background: var(--bg-hover);
  }

  .cal-header-title {
    font-size: 14px;
    font-weight: 600;
  }



  /* ── Week / Day View ── */
  .week-view {
    display: flex;
    flex-direction: column;
    flex: 1;
    overflow: hidden;
  }

  .week-header {
    display: flex;
    flex-shrink: 0;
    border-bottom: 1px solid var(--border-light);
    align-items: stretch;
    overflow-y: auto;
    scrollbar-gutter: stable;
  }

  .time-gutter-header {
    width: 60px;
    flex-shrink: 0;
  }

  .day-column-header {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    padding: 6px 10px;
    gap: 0;
    border-left: 1px solid var(--border-light);
    border-top: 3px solid transparent;
  }

  .day-column-header.today {
    border-top: 3px solid var(--accent-active);
  }

  .day-weekday {
    font-size: 11px;
    color: var(--text-secondary);
    letter-spacing: 0.3px;
  }

  .day-number {
    font-size: 20px;
    font-weight: 600;
    color: var(--accent-light);
    line-height: 1.2;
  }

  .day-column-header.today .day-weekday,
  .day-column-header.today .day-number {
    color: var(--accent-text-active);
  }

  /* Month view today circle */
  .today-circle {
    background: var(--accent-active);
    color: var(--text-on-accent) !important;
    font-weight: 600 !important;
  }

  /* All-day row */
  .all-day-row {
    display: flex;
    flex-shrink: 0;
    border-bottom: 1px solid var(--border-light);
    min-height: 24px;
    overflow-y: auto;
    scrollbar-gutter: stable;
  }

  .all-day-cell {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 2px 4px;
    align-items: center;
    border-left: 1px solid var(--border-light);
    overflow: hidden;
  }

  .all-day-event {
    font-size: 11px;
    padding: 0 6px;
    height: 20px;
    line-height: 20px;
    width: 100%;
    text-align: start;
    border-radius: 3px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    cursor: pointer;
  }

  .all-day-event:hover {
    filter: brightness(0.95);
  }

  /* Time grid */
  .time-grid-scroll {
    flex: 1;
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-gutter: stable;
  }

  .time-grid {
    position: relative;
    min-width: 100%;
  }

  .time-gutter-col {
    position: absolute;
    left: 0;
    top: 0;
    width: 60px;
    height: 100%;
  }

  .time-label {
    position: absolute;
    width: 60px;
    text-align: right;
    padding-right: 8px;
    font-size: 10px;
    color: var(--text-tertiary);
    transform: translateY(-6px);
    user-select: none;
  }

  .day-columns {
    position: absolute;
    left: 60px;
    right: 0;
    top: 0;
    height: 100%;
    display: flex;
  }

  .hour-line {
    position: absolute;
    left: 0;
    right: 0;
    height: 1px;
    background: var(--border-light);
    pointer-events: none;
  }

  .half-hour-line {
    position: absolute;
    left: 0;
    right: 0;
    height: 1px;
    background: var(--border-light);
    opacity: 0.45;
    pointer-events: none;
  }

  .day-column {
    flex: 1;
    position: relative;
    border-left: 1px solid var(--border-light);
    cursor: crosshair;
  }

  .day-column.today {
    background: rgba(0, 120, 212, 0.03);
  }

  .selection-block {
    position: absolute;
    left: 0;
    right: 0;
    padding: 2px 6px;
    font-size: 11px;
    color: var(--text-primary);
    background: color-mix(in srgb, var(--accent) 25%, transparent);
    border: 1px solid var(--accent-active);
    border-radius: 4px;
    pointer-events: none;
    z-index: 1;
    overflow: hidden;
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .slot-highlight {
    position: absolute;
    left: 0;
    right: 0;
    background: color-mix(in srgb, var(--accent) 40%, transparent);
    border-left: 4px solid var(--accent-active);
    pointer-events: none;
    z-index: 1;
    opacity: 0.7;
  }

  .non-working-shade {
    position: absolute;
    left: 0;
    right: 0;
    background: rgba(0, 0, 0, 0.025);
    pointer-events: none;
    z-index: 0;
  }

  /* Event blocks */
  .event-block {
    position: absolute;
    border-radius: 4px;
    padding: 3px 6px;
    overflow: visible;
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 1px;
    z-index: 1;
    transition: filter 0.1s;
    text-align: left;
  }

  .event-block:hover {
    filter: brightness(0.92);
    z-index: 999;
  }

  .event-block, .all-day-event, .month-event-pill { touch-action: none; user-select: none; }
  /* Hatched like a tentative slot; !important because the colour comes inline as the background shorthand. */
  .event-block.followed, .all-day-event.followed, .month-event-pill.followed {
    opacity: 0.55;
    outline: 1px dashed var(--text-secondary);
    outline-offset: -2px;
  }

  .event-block.tentative, .all-day-event.tentative, .month-event-pill.tentative {
    background-image: repeating-linear-gradient(135deg, transparent 0 5px, color-mix(in srgb, var(--bg-primary) 55%, transparent) 5px 10px) !important;
  }
  /* Unanswered: outline only, with a question mark. */
  .event-block.unanswered, .all-day-event.unanswered, .month-event-pill.unanswered {
    background: transparent !important;
    box-shadow: inset 0 0 0 1px var(--text-tertiary);
  }
  .all-day-event.unanswered, .month-event-pill.unanswered { position: relative; }
  .event-block.unanswered::after, .all-day-event.unanswered::after, .month-event-pill.unanswered::after {
    content: '?';
    position: absolute;
    top: 0;
    right: 4px;
    font-weight: 700;
    color: var(--text-secondary);
  }
  .event-block.dragging, .all-day-event.dragging, .month-event-pill.dragging {
    cursor: grabbing;
    opacity: 0.85;
    z-index: 1000;
  }

  .event-title {
    font-size: 11px;
    font-weight: 600;
    line-height: 1.3;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .event-location {
    font-size: 10px;
    opacity: 0.7;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  /* Now indicator */
  .now-dashline {
    position: absolute;
    z-index: 3;
    pointer-events: none;
    height: 0;
    border-top: 1px dashed var(--accent-light);
  }

  .now-indicator {
    position: absolute;
    z-index: 3;
    pointer-events: none;
  }

  .now-dot {
    position: absolute;
    left: -4px;
    top: -4px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent-text-active);
  }

  .now-line {
    position: absolute;
    left: 0;
    right: 0;
    height: 2px;
    background: var(--accent-text-active);
  }

  /* ── Month View ── */
  .month-view {
    display: flex;
    flex-direction: column;
    flex: 1;
    overflow: hidden;
  }

  .month-weekday-headers {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    border-bottom: 1px solid var(--border-light);
    flex-shrink: 0;
  }

  .month-weekday-header {
    padding: 6px 8px;
    font-size: 11px;
    color: var(--text-secondary);
    text-align: left;
    letter-spacing: 0.3px;
    border-left: 1px solid var(--border-light);
  }

  .month-grid {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    grid-template-rows: repeat(6, 1fr);
    flex: 1;
    overflow: hidden;
  }

  .month-cell {
    border-right: 1px solid var(--border-light);
    border-bottom: 1px solid var(--border-light);
    padding: 4px;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    min-height: 0;
    cursor: pointer;
  }

  .month-cell.other-month {
    background: var(--bg-secondary);
  }

  .month-cell.today {
    border: 1px solid var(--accent-text-active);
  }

  .month-cell-day {
    font-size: 12px;
    color: var(--text-primary);
    text-align: center;
    width: 24px;
    height: 24px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 50%;
    margin-bottom: 2px;
    flex-shrink: 0;
  }

  .month-cell-events {
    display: flex;
    flex-direction: column;
    gap: 3px;
    overflow: hidden;
    flex: 1;
  }

  .month-event-pill {
    font-size: 10px;
    padding: 2px 4px;
    border-radius: 2px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    cursor: pointer;
    display: flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
    text-align: left;
  }

  .month-event-pill:hover {
    filter: brightness(0.92);
  }

  .month-event-time {
    font-weight: 600;
    flex-shrink: 0;
  }

  .month-more {
    font-size: 10px;
    color: var(--text-tertiary);
    padding: 1px 4px;
  }

  /* ── Event Detail Overlay ── */
  .event-detail-overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.3);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1000;
  }

  .event-detail-card {
    background: var(--bg-secondary);
    border-radius: 8px;
    box-shadow: var(--shadow-lg);
    width: 360px;
    max-height: 80vh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    z-index: 1001;
  }

  .event-detail-header {
    flex-shrink: 0;
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    padding: 8px 16px;
    gap: 12px;
  }

  .event-detail-title {
    font-size: 18px;
    font-weight: 600;
    color: var(--text-primary);
    flex: 1;
    line-height: 1.3;
  }

  .event-detail-close {
    width: 28px;
    height: 28px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 4px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .event-detail-close:hover {
    background: var(--bg-hover);
  }

  .event-detail-body {
    min-height: 0;
    overflow-y: auto;
    padding: 0 16px 16px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .event-detail-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    color: var(--text-secondary);
  }

  .event-detail-row svg {
    flex-shrink: 0;
  }

  .event-detail-link {
    color: var(--accent-text);
    cursor: pointer;
  }

  .event-detail-link a {
    color: inherit;
    text-decoration: none;
  }

  .event-detail-link:hover a {
    text-decoration: underline;
  }

  .event-detail-link.disabled {
    color: var(--text-tertiary);
    cursor: default;
    opacity: 0.6;
  }

  .event-detail-link.disabled:hover {
    text-decoration: none;
  }

  .event-detail-desc {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 240px;
    overflow-y: auto;
    flex-shrink: 0;
    font-size: 13px;
    color: var(--text-primary);
    line-height: 1.5;
    padding-top: 8px;
    border-top: 1px solid var(--border-light);
    margin-top: 4px;
  }

  /* A size set by hand gives the description the extra height. */
  :global(.event-detail-card.sized) .event-detail-body { flex: 1; }
  :global(.event-detail-card.sized) .event-detail-desc { flex: 1 0 120px; max-height: none; }

  .event-linked-mail {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    color: var(--text-primary);
  }

  .event-linked-file {
    font-size: 12px;
    padding: 2px 8px;
  }

  .event-detail-attendees {
    padding-top: 8px;
    border-top: 1px solid var(--border-light);
    margin-top: 4px;
  }

  .event-detail-attendees h4 {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
    margin-bottom: 6px;
  }

  .event-attendee {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 3px 0;
    font-size: 13px;
    color: var(--text-primary);
  }

  .event-attendee-avatar {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 10px;
    font-weight: 600;
    color: white;
    flex-shrink: 0;
    object-fit: cover;
  }

  /* ── Event Detail Actions ── */
  .event-detail-actions {
    display: flex;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border-light);
    margin-top: 4px;
  }

  .btn {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 5px 12px;
    border-radius: 4px;
    font-size: 12px;
    cursor: pointer;
    transition: background 0.1s;
    outline: none;
  }

  .btn:focus {
    border: 1px solid var(--accent-text-active);
  }

  .btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .btn-primary {
    background: var(--accent);
    color: var(--text-on-accent);
  }

  .btn-primary:hover {
    background: var(--accent-hover);
  }

  .btn-primary:focus {
    background: var(--accent-active);
  }

  .btn-secondary {
    background: var(--bg-tertiary);
  }

  .btn-secondary:hover {
    background: var(--bg-hover);
  }
  
  .btn-danger {
    background: transparent;
    color: var(--danger, #d13438);
    border: 1px solid var(--danger, #d13438);
  }

  .btn-danger:hover {
    background: rgba(var(--danger-rgb, 209, 52, 56), 0.2);
  }
  
  .btn-danger:focus {
    background: rgba(var(--danger-rgb, 209, 52, 56), 0.3);
  }

  /* ── Event Edit/Create Modal ── */
  .ev-modal-overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.3);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 200;
  }

  .ev-modal {
    background: var(--bg-secondary);
    border-radius: 8px;
    box-shadow: var(--shadow-lg, 0 8px 32px rgba(0, 0, 0, 0.18));
    width: 440px;
    max-height: 80vh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .ev-modal-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 16px 20px 12px;
    flex-shrink: 0;
  }

  .ev-modal-title {
    font-size: 18px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .ev-modal-close {
    width: 28px;
    height: 28px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 4px;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .ev-modal-close:hover {
    background: var(--bg-hover);
  }

  .ev-modal-body {
    padding: 0 20px 16px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .ev-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .ev-field-half {
    min-width: 0;
    flex: 1;
  }

  .ev-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .ev-input {
    padding: 7px 10px;
    font-size: 13px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-secondary);
    color: var(--text-primary);
    transition: border-color 0.15s;
  }

  .ev-input:focus {
    outline: none;
    border-color: var(--accent-text-active);
  }

  .ev-textarea {
    resize: vertical;
    min-height: 60px;
    font-family: inherit;
  }

  :global(.ev-modal.sized) .ev-modal-body { flex: 1; }
  :global(.ev-modal.sized) .ev-field-desc { flex: 1 0 auto; }
  :global(.ev-modal.sized) .ev-field-desc .ev-textarea { flex: 1; }

  .ev-time-row {
    display: flex;
    gap: 12px;
  }

  .ev-row {
    display: flex;
    align-items: center;
  }

  .ev-checkbox-label {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    color: var(--text-primary);
    cursor: pointer;
  }

  .ev-checkbox-label .toggle-switch {
    --toggle-color: var(--accent);
    outline: none;
  }

  .ev-checkbox-label .toggle-switch:focus {
    border: 1px solid var(--accent-text-active);
  }

  .ev-modal-footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 20px;
    border-top: 1px solid var(--border-light);
    flex-shrink: 0;
  }

  .ev-footer-spacer {
    flex: 1;
  }

  /* ── Attendees ── */
  .ev-att-search-wrap {
    position: relative;
  }

  .ev-att-search-wrap .ev-input {
    width: 100%;
    box-sizing: border-box;
  }

  .ev-att-dropdown {
    position: fixed;
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: var(--shadow-lg);
    z-index: 2000;
    overflow: hidden;
  }

  .ev-att-option {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 8px 12px;
    text-align: left;
    cursor: pointer;
    color: var(--text-primary);
  }

  .ev-att-option:hover {
    background: var(--bg-hover);
  }

  .ev-att-av {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 11px;
    font-weight: 600;
    color: white;
    flex-shrink: 0;
    object-fit: cover;
  }

  .ev-att-info {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .ev-att-name {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .ev-att-email {
    font-size: 11px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ev-att-list {
    display: flex;
    flex-direction: column;
    gap: 3px;
    margin: 4px 0;
  }

  .ev-att-chip {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
  }

  .ev-att-chip-avatar {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 10px;
    font-weight: 600;
    color: white;
    flex-shrink: 0;
    object-fit: cover;
  }

  .ev-att-chip-name {
    flex: 1;
    font-size: 12px;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  
  .ev-att-chip-name-group {
    display: flex;
    align-items: center;
    width: 100%;
    gap: 6px;
    padding: 4px 8px;
    border-radius: 6px;
    background: var(--bg-secondary);
    border: 1px solid var(--border-light);
  }

  .ev-att-required-toggle {
    display: flex;
    align-items: center;
    gap: 4px;
    margin-left: 4px;
    flex-shrink: 0;
  }

  .ev-att-required-label {
    font-size: 11px;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .toggle-switch-sm {
    width: 26px;
    height: 14px;
    border-radius: 7px;
  }
  .toggle-switch-sm .toggle-knob {
    width: 10px;
    height: 10px;
    top: 2px;
    left: 2px;
  }
  .toggle-switch-sm.on .toggle-knob {
    transform: translateX(12px);
  }

  .ev-att-remove-btn {
    font-size: 14px;
    line-height: 1;
    width: 18px;
    height: 18px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 50%;
    color: var(--text-secondary);
    cursor: pointer;
    flex-shrink: 0;
  }

  .ev-att-remove-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  /* ── Recurrence ── */
  .ev-recur-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .ev-recur-label {
    font-size: 13px;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .ev-input-small {
    width: 64px;
    text-align: center;
  }

  .ev-input-freq {
    flex: 1;
  }

  .ev-recur-byday {
    display: flex;
    gap: 24px;
    padding: 4px 0 2px 2px;
  }

  .ev-byday-opt {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    color: var(--text-primary);
    cursor: pointer;
  }

  .ev-byday-opt input[type="radio"] {
    -webkit-appearance: none;
    appearance: none;
    width: 18px;
    height: 18px;
    border: 2px solid var(--text-secondary);
    border-radius: 50%;
    margin: 0;
    cursor: pointer;
    position: relative;
    flex-shrink: 0;
    transition: border-color 0.15s;
  }
  .ev-byday-opt input[type="radio"]:checked {
    border-color: var(--accent-text);
  }
  .ev-byday-opt input[type="radio"]:checked::after {
    content: '';
    position: absolute;
    top: 3px;
    left: 3px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent-active);
  }

  /* ── Search Results Pane ── */
  .search-results-pane {
    display: flex;
    flex: 1;
    overflow: hidden;
    gap: 6px;
    background-color: var(--bg-primary);
  }

  .search-list {
    width: 25%;
    min-width: 300px;
    max-width: 500px;
    display: flex;
    flex-direction: column;
    background: var(--bg-secondary);
    gap: 4px;
  }

  .search-list-header {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    border-bottom: 1px solid var(--border-light);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .search-list-header svg {
    flex-shrink: 0;
  }

  .search-list-scroll {
    display: flex;
    flex-direction: column;
    flex: 1;
    overflow-y: auto;
    gap: 2px;
  }

  .search-group-label {
    padding: 6px 16px;
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.5px;
    color: var(--accent-text);
    border-bottom: 1px solid var(--border-light);    
    gap: 2px;
  }

  .search-event-item {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    text-align: left;
    border-bottom: 1px solid var(--border-light);
    cursor: pointer;
    transition: background 0.1s;
    outline: none;
  }
 
  .search-event-item:hover {
    background-color: var(--bg-hover);
  }

  .search-event-item.active,
  .search-event-item.active:hover {
    background: var(--bg-selected);
  }

  .search-event-color {
    width: 4px;
    min-height: 60px;
    flex-shrink: 0;
    opacity: 0.4;
  }

  .search-event-item.active .search-event-color {
    opacity: 1;
  }

  .search-event-item.active:hover .search-event-title {
    color: var(--text-secondary);
  }

  .search-event-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .search-event-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .search-event-time {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .search-event-location {
    font-size: 11px;
    color: var(--text-tertiary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .search-event-badges {
    display: flex;
    flex-direction: column;
    gap: 4px;
    height: 100%;
    padding: 5px;
  }

  .search-event-recur {
    flex-shrink: 0;
    color: var(--text-tertiary);
  }

  .search-hover-actions {
    display: flex;
    align-self: flex-start;
    gap: 2px;
    flex-shrink: 0;
  }

  .search-hover-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    border-radius: 4px;
    color: var(--text-tertiary);
    opacity: 0;
    pointer-events: none;
    transition: background 0.1s, color 0.1s, opacity 0.1s;
    background: none;
    border: none;
    cursor: pointer;
    padding: 0;
  }

  .search-event-item:hover .search-hover-btn,
  .search-event-item.active .search-hover-btn {
    opacity: 1;
    pointer-events: auto;
  }

  .search-hover-btn:hover,
  .search-hover-btn:focus {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .search-hover-delete:hover,
  .search-hover-delete:focus {
    color: var(--danger, #d13438);
  }

  .search-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 48px 16px;
    gap: 12px;
    color: var(--text-tertiary);
    font-size: 13px;
  }

  .search-detail {
    flex: 1;
    overflow-y: auto;
    display: flex;
    align-items: flex-start;
  }

  .search-detail-color {
    width: 4px;
    min-height: 50px;
    flex-shrink: 0;
    opacity: 1;    
  }

  .search-detail-card {
    width: 100%;
    max-width: 800px;
    overflow: hidden;
  }

  .search-detail-header {
    display: flex;
    align-items: center;
  }

  .search-detail-title {
    font-size: 18px;
    font-weight: 600;
    color: var(--text-primary);
    margin: 0 24px;
    padding: 16px 0;
    border-bottom: 1px solid var(--border-light);
    flex-grow: 1;
  }

  .search-detail-body {
    padding: 24px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .search-detail-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    width: 100%;
    height: 100%;
    gap: 16px;
    color: var(--text-tertiary);
    font-size: 14px;
  }

  /* ── Delete recurring dialog ── */
  .ev-delete-recur-dialog {
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 10px;
    box-shadow: var(--shadow-lg);
    padding: 20px;
    max-width: 360px;
    width: 90%;
  }

  .ev-delete-recur-title {
    margin: 0 0 8px;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .ev-delete-recur-desc {
    margin: 0 0 16px;
    font-size: 13px;
    color: var(--text-secondary);
  }

  .ev-delete-recur-actions {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 10px;
  }

  .ev-delete-recur-cancel {
    width: 100%;
  }
</style>
