<script lang="ts">
  import { clockToday } from '$lib/clock.svelte';
  import { getMonthGrid, isSameDay, formatShortDate, formatMonthYear, weekdayNames } from '$lib/utils';
  import { t } from '$lib/i18n/index.svelte';
  import { firstDayOfWeek, dateFormatPattern, formatLocale } from '$lib/regional.svelte';
  import { parseTypedDate } from '$lib/calendarTime';

  interface Props {
    value: string;      // YYYY-MM-DD, bindable
    id?: string;
    placeholder?: string;
    /** Clearing the field empties the value instead of being refused. */
    optional?: boolean;
  }

  let { value = $bindable(''), id, placeholder, optional = false }: Props = $props();

  let text  = $state('');
  let dirty = $state(false);
  let error = $state('');
  const errorId = `dp-${Math.random().toString(36).slice(2, 8)}-error`;

  $effect(() => {
    const shown = selected ? formatShortDate(selected) : '';
    if (!dirty) text = shown;
  });

  /** Day, month and year in the order the regional short date shows them. */
  function fieldOrder(): ('d' | 'M' | 'y')[] {
    const pattern = dateFormatPattern();
    const letters = pattern
      ? pattern.replace(/'[^']*'/g, '').match(/[dMy]/g) ?? []
      : new Intl.DateTimeFormat(formatLocale(), { year: 'numeric', month: 'numeric', day: 'numeric' })
          .formatToParts(new Date(2024, 0, 2)).map((p) => ({ day: 'd', month: 'M', year: 'y' })[p.type as string] ?? '');
    const order = [...new Set(letters.filter(Boolean))] as ('d' | 'M' | 'y')[];
    return order.length === 3 ? order : ['d', 'M', 'y'];
  }

  /** Applies typed text; text that is not a date leaves the value as it was and says so. */
  function commit() {
    if (!dirty) return;
    if (!text.trim() && optional) { value = ''; dirty = false; error = ''; return; }
    const parsed = parseTypedDate(text, fieldOrder(), new Date().getFullYear());
    if (!parsed) {
      error = t('datePicker.notADate', { text: text.trim(), example: formatShortDate(new Date(new Date().getFullYear(), 11, 24)) });
      return;
    }
    const [y, m, d] = parsed;
    value = `${y}-${String(m).padStart(2, '0')}-${String(d).padStart(2, '0')}`;
    dirty = false;
    error = '';
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && (dirty || error)) { e.preventDefault(); commit(); }
    else if (e.key === 'Escape' && (dirty || error || open)) {
      e.preventDefault(); e.stopPropagation();
      dirty = false; error = ''; open = false;
      text = selected ? formatShortDate(selected) : '';
    } else if (e.key === 'ArrowDown' && e.altKey) { e.preventDefault(); toggle(); }
  }

  let today = $derived(clockToday());

  let open      = $state(false);
  let viewMonth = $state(new Date().getMonth());
  let viewYear  = $state(new Date().getFullYear());
  let popupStyle = $state('');
  let triggerEl  = $state<HTMLDivElement | null>(null);

  // Parse value to a local-midnight Date so there are no UTC-offset surprises
  let selected = $derived(value ? new Date(value + 'T12:00:00') : null);
  let grid     = $derived(getMonthGrid(viewYear, viewMonth, firstDayOfWeek()));

  function toggle() {
    if (open) { open = false; return; }
    if (selected) {
      viewMonth = selected.getMonth();
      viewYear  = selected.getFullYear();
    }
    if (triggerEl) {
      const r = triggerEl.getBoundingClientRect();
      popupStyle = `top:${r.bottom + 4}px;left:${r.left}px;width:228px`;
    }
    open = true;
  }

  function pick(day: Date) {
    const y = day.getFullYear();
    const m = String(day.getMonth() + 1).padStart(2, '0');
    const d = String(day.getDate()).padStart(2, '0');
    value = `${y}-${m}-${d}`;
    dirty = false;
    error = '';
    open = false;
  }

  function prevMonth() {
    if (viewMonth === 0) { viewMonth = 11; viewYear--; } else viewMonth--;
  }
  function nextMonth() {
    if (viewMonth === 11) { viewMonth = 0; viewYear++; } else viewMonth++;
  }
</script>

<div class="dp">
  <div class="dp-trigger" class:invalid={!!error} bind:this={triggerEl}>
    <input
      {id}
      type="text"
      class="dp-input"
      autocomplete="off"
      spellcheck="false"
      placeholder={placeholder ?? t('datePicker.selectDate')}
      aria-invalid={!!error}
      aria-describedby={error ? errorId : undefined}
      value={text}
      oninput={(e) => { text = (e.currentTarget as HTMLInputElement).value; dirty = true; error = ''; }}
      onkeydown={onKeydown}
      onfocus={(e) => (e.currentTarget as HTMLInputElement).select()}
      onblur={commit}
    />
    <button type="button" class="dp-open" tabindex="-1" onclick={toggle} aria-haspopup="dialog" aria-expanded={open} aria-label={t('datePicker.datePicker')}>
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <rect x="3" y="4" width="18" height="18" rx="2"/><line x1="16" y1="2" x2="16" y2="6"/>
        <line x1="8" y1="2" x2="8" y2="6"/><line x1="3" y1="10" x2="21" y2="10"/>
      </svg>
    </button>
  </div>
  {#if error}
    <div class="dp-error" id={errorId} role="alert">{error}</div>
  {/if}

  {#if open}
    <div class="dp-backdrop" onclick={() => (open = false)} role="presentation"></div>
    <div class="dp-popup" style={popupStyle} role="dialog" aria-label={t('datePicker.datePicker')}>
      <div class="dp-header">
        <button type="button" class="dp-nav" onclick={prevMonth} aria-label={t('datePicker.previousMonth')}>
          <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="15 18 9 12 15 6"/></svg>
        </button>
        <span class="dp-month">{formatMonthYear(new Date(viewYear, viewMonth))}</span>
        <button type="button" class="dp-nav" onclick={nextMonth} aria-label={t('datePicker.nextMonth')}>
          <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 6 15 12 9 18"/></svg>
        </button>
      </div>
      <div class="dp-weekdays">
        {#each weekdayNames(firstDayOfWeek(), 'short') as name}<span>{name}</span>{/each}
      </div>
      <div class="dp-grid">
        {#each grid as day}
          <button
            type="button"
            class="dp-cell"
            class:other={day.getMonth() !== viewMonth}
            class:today={isSameDay(day, today)}
            class:sel={!!selected && isSameDay(day, selected)}
            onclick={() => pick(day)}
          >{day.getDate()}</button>
        {/each}
      </div>
    </div>
  {/if}
</div>

<style>
  .dp { position: relative; width: 100%; }

  .dp-trigger {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 0 4px 0 10px;
    border: 1px solid var(--border);
    border-radius: 4px;
    transition: border-color 0.15s;
  }
  .dp-trigger:hover        { border-color: var(--accent-text); }
  .dp-trigger:focus-within { border-color: var(--accent-text-active); box-shadow: 0 0 0 1px var(--accent-text-active); }
  .dp-trigger.invalid      { border-color: var(--danger, #d13438); }
  .dp-trigger svg          { color: var(--text-secondary); flex-shrink: 0; }
  .dp-input {
    flex: 1;
    min-width: 0;
    padding: 6px 0;
    border: none;
    background: none;
    color: var(--text-primary);
    font-size: 13px;
    font-family: inherit;
    outline: none;
  }
  .dp-input::placeholder { color: var(--text-tertiary); }
  .dp-open {
    display: flex; align-items: center;
    padding: 4px;
    border: none; background: none;
    cursor: pointer;
    border-radius: 3px;
  }
  .dp-open:hover { background: var(--bg-hover); }
  .dp-error { margin-top: 4px; font-size: 12px; color: var(--danger, #d13438); }

  .dp-backdrop {
    position: fixed;
    inset: 0;
    z-index: 1999;
  }

  .dp-popup {
    position: fixed;
    z-index: 2000;
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: var(--shadow-md, 0 4px 16px rgba(0, 0, 0, 0.18));
    padding: 12px;
    min-width: 228px;
  }

  .dp-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 8px;
  }
  .dp-month { font-size: 13px; font-weight: 600; color: var(--text-primary); }

  .dp-nav {
    width: 24px; height: 24px;
    display: flex; align-items: center; justify-content: center;
    border-radius: 4px;
    color: var(--text-secondary);
    cursor: pointer;
  }
  .dp-nav:hover { background: var(--bg-hover); }

  .dp-weekdays {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    text-align: center;
    margin-bottom: 2px;
  }
  .dp-weekdays span {
    font-size: 10px;
    color: var(--text-secondary);
    padding: 2px 0;
  }

  .dp-grid {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
  }

  .dp-cell {
    height: 28px;
    display: flex; align-items: center; justify-content: center;
    font-size: 11px;
    color: var(--text-primary);
    cursor: pointer;
    border-radius: 50%;
    position: relative;
    isolation: isolate;
    font-family: inherit;
  }
  .dp-cell:hover   { background: var(--bg-hover); }
  .dp-cell.other   { color: var(--text-tertiary); }

  .dp-cell.today {
    color: var(--text-on-accent);
    font-weight: 600;
  }
  .dp-cell.today::before {
    content: '';
    position: absolute;
    inset: 2px;
    border-radius: 50%;
    background: var(--accent);
    z-index: -1;
  }
  .dp-cell.sel:not(.today) {
    background: var(--bg-selected);
    font-weight: 600;
  }
</style>
