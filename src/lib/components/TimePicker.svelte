<script lang="ts">
  import { t } from '$lib/i18n/index.svelte';
  import { formatTime } from '$lib/utils';
  import { parseTypedTime } from '$lib/calendarTime';

  interface Props {
    value: string;   // HH:MM (24-hour), bindable
    id?: string;
    /** Start in minutes after midnight; when set, each entry shows the duration from it. */
    durationFrom?: number;
  }

  let { value = $bindable('09:00'), id, durationFrom }: Props = $props();

  const STEP = 15;
  const TIMES: number[] = Array.from({ length: (24 * 60) / STEP }, (_, i) => i * STEP);
  const uid = `tp-${Math.random().toString(36).slice(2, 8)}`;

  let open       = $state(false);
  let active     = $state(-1);
  let popupStyle = $state('');
  let text       = $state('');
  let dirty      = $state(false);
  let error      = $state('');
  let fieldEl    = $state<HTMLDivElement | null>(null);
  let inputEl    = $state<HTMLInputElement | null>(null);
  let listEl     = $state<HTMLDivElement | null>(null);

  const toMinutes = (v: string) => { const [h, m] = v.split(':').map(Number); return h * 60 + m; };
  const toValue = (min: number) => `${String(Math.floor(min / 60)).padStart(2, '0')}:${String(min % 60).padStart(2, '0')}`;
  const fmt = (min: number) => formatTime(new Date(2024, 0, 1, Math.floor(min / 60), min % 60));

  // Typing not yet committed stays; otherwise the text follows the value and the regional format.
  $effect(() => {
    const shown = value ? fmt(toMinutes(value)) : '';
    if (!dirty) text = shown;
  });

  function durationLabel(min: number): string {
    if (durationFrom === undefined || min < durationFrom) return '';
    const d = min - durationFrom, h = Math.floor(d / 60), m = d % 60;
    const hours = h === 0 ? '' : h === 1 ? t('timePicker.oneHour') : t('timePicker.hours', { count: h });
    const minutes = m === 0 && h > 0 ? '' : t('timePicker.minutes', { count: m });
    return [hours, minutes].filter(Boolean).join(' ');
  }

  const nearestIndex = (min: number) => Math.min(TIMES.length - 1, Math.round(min / STEP));

  function scrollActive(block: ScrollLogicalPosition = 'nearest') {
    requestAnimationFrame(() => listEl?.querySelector(`#${uid}-${active}`)?.scrollIntoView({ block }));
  }

  function openList() {
    if (fieldEl) {
      const r = fieldEl.getBoundingClientRect();
      const below = window.innerHeight - r.bottom;
      popupStyle = below >= 212 || below >= r.top
        ? `top:${r.bottom + 4}px;left:${r.left}px;min-width:${r.width}px`
        : `bottom:${window.innerHeight - r.top + 4}px;left:${r.left}px;min-width:${r.width}px`;
    }
    const typed = dirty ? parseTypedTime(text) : null;
    active = nearestIndex(typed ?? (value ? toMinutes(value) : 9 * 60));
    open = true;
    inputEl?.select();
    scrollActive('center');
  }

  function setMinutes(min: number) {
    value = toValue(min);
    dirty = false;
    error = '';
    text = fmt(min);
  }

  /** Applies typed text; text that is not a time leaves the value as it was and says so. */
  function commit(): boolean {
    if (!dirty) return true;
    const min = parseTypedTime(text);
    if (min === null) {
      error = t('timePicker.notATime', { text: text.trim(), example: fmt(9 * 60 + 30) });
      return false;
    }
    setMinutes(min);
    return true;
  }

  function restore() {
    dirty = false;
    error = '';
    text = value ? fmt(toMinutes(value)) : '';
    open = false;
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      if (open || dirty || error) { e.preventDefault(); e.stopPropagation(); restore(); }
      return;
    }
    if (e.key === 'ArrowDown' && e.altKey) { e.preventDefault(); if (open) open = false; else openList(); return; }
    if (open) {
      const moves: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, PageDown: 4, PageUp: -4 };
      if (e.key in moves) active = Math.max(0, Math.min(TIMES.length - 1, active + moves[e.key]));
      else if (e.key === 'Home') active = 0;
      else if (e.key === 'End') active = TIMES.length - 1;
      else if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); setMinutes(TIMES[active]); open = false; return; }
      else return;
      e.preventDefault();
      scrollActive();
      return;
    }
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      e.stopPropagation();
      if (!commit()) return;
      const cur = value ? toMinutes(value) : 9 * 60;
      const next = e.key === 'ArrowDown' ? Math.floor(cur / STEP) * STEP + STEP : Math.ceil(cur / STEP) * STEP - STEP;
      setMinutes((next + 24 * 60) % (24 * 60));
      requestAnimationFrame(() => inputEl?.select());
      return;
    }
    if (e.key === 'Enter' && (dirty || error)) { e.preventDefault(); commit(); }
  }

  function onInput(e: Event) {
    text = (e.target as HTMLInputElement).value;
    dirty = true;
    error = '';
    if (open) {
      const min = parseTypedTime(text);
      if (min !== null) { active = nearestIndex(min); scrollActive(); }
    }
  }

  function onBlur() {
    open = false;
    commit();
  }
</script>

<div class="tp">
  <div class="tp-field" class:invalid={!!error} bind:this={fieldEl}>
    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/>
    </svg>
    <input
      bind:this={inputEl}
      {id}
      type="text"
      class="tp-input"
      autocomplete="off"
      spellcheck="false"
      role="combobox"
      aria-autocomplete="list"
      aria-expanded={open}
      aria-controls="{uid}-list"
      aria-activedescendant={open && active >= 0 ? `${uid}-${active}` : undefined}
      aria-invalid={!!error}
      aria-describedby={error ? `${uid}-error` : undefined}
      value={text}
      oninput={onInput}
      onkeydown={onKeydown}
      onfocus={(e) => (e.currentTarget as HTMLInputElement).select()}
      onblur={onBlur}
    />
    <button
      type="button"
      class="tp-chevron"
      tabindex="-1"
      aria-label={t('timePicker.showTimes')}
      onmousedown={(e) => e.preventDefault()}
      onclick={() => { inputEl?.focus(); if (open) open = false; else openList(); }}
    >
      <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><polyline points="6 9 12 15 18 9"/></svg>
    </button>
  </div>
  {#if error}
    <div class="tp-error" id="{uid}-error" role="alert">{error}</div>
  {/if}

  {#if open}
    <div class="tp-popup" id="{uid}-list" style={popupStyle} role="listbox" aria-label={t('timePicker.selectTime')} bind:this={listEl}>
      {#each TIMES as min, i}
        {@const duration = durationLabel(min)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          id="{uid}-{i}"
          class="tp-option"
          class:active={i === active}
          class:current={value === toValue(min)}
          role="option"
          tabindex="-1"
          aria-selected={i === active}
          onmousedown={(e) => e.preventDefault()}
          onclick={() => { setMinutes(min); open = false; }}
        >
          <span>{fmt(min)}</span>
          {#if duration}<span class="tp-duration">{duration}</span>{/if}
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .tp { position: relative; width: 100%; }

  .tp-field {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 0 4px 0 10px;
    border: 1px solid var(--border);
    border-radius: 4px;
    transition: border-color 0.15s;
  }
  .tp-field:hover { border-color: var(--accent-text); }
  .tp-field:focus-within { border-color: var(--accent-text-active); box-shadow: 0 0 0 1px var(--accent-text-active); }
  .tp-field.invalid { border-color: var(--danger, #d13438); }
  .tp-field > svg { color: var(--text-secondary); flex-shrink: 0; }

  .tp-input {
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

  .tp-chevron {
    display: flex;
    align-items: center;
    padding: 4px;
    border: none;
    background: none;
    color: var(--text-secondary);
    cursor: pointer;
    border-radius: 3px;
  }
  .tp-chevron:hover { background: var(--bg-hover); }

  .tp-error {
    margin-top: 4px;
    font-size: 12px;
    color: var(--danger, #d13438);
  }

  .tp-popup {
    position: fixed;
    z-index: 2000;
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: var(--shadow-md, 0 4px 16px rgba(0, 0, 0, 0.18));
    overflow-y: auto;
    max-height: 208px;
    padding: 4px;
  }

  .tp-option {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    padding: 5px 10px;
    font-size: 13px;
    color: var(--text-primary);
    cursor: pointer;
    border-radius: 4px;
    white-space: nowrap;
  }
  .tp-option:hover   { background: var(--bg-hover); }
  .tp-option.current { color: var(--accent-text); font-weight: 600; }
  .tp-option.active  { background: var(--bg-selected); outline: 1px solid var(--accent-text-active); }
  .tp-duration { color: var(--text-secondary); font-weight: 400; }
</style>
