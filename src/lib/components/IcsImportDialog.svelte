<script lang="ts">
  /**
   * IcsImportDialog.svelte — choose which events of an iCalendar file to import, and where.
   * Nothing is written until Import is pressed, and no organiser is ever sent a reply.
   */
  import type { CalendarCategory, CalendarEvent, CalendarInvite } from '$lib/types';
  import { untrack } from 'svelte';
  import Select from './Select.svelte';
  import { inviteRepeats, inviteWhen } from '$lib/inviteText';
  import { t } from '$lib/i18n/index.svelte';

  interface Props {
    fileName: string;
    invites: CalendarInvite[];
    /** Writable calendars only. */
    categories: CalendarCategory[];
    events: CalendarEvent[];
    initialCalendarId: string;
    /** Called once with every selected event, after none of them was refused. */
    onImport: (calendarId: string, selected: CalendarInvite[]) => void;
    onClose: () => void;
  }

  let { fileName, invites, categories, events, initialCalendarId, onImport, onClose }: Props = $props();

  // The dialog opens on one file; later prop changes do not reset the choices made in it.
  let calendarId = $state(untrack(() => (categories.some((c) => c.id === initialCalendarId) ? initialCalendarId : (categories[0]?.id ?? ''))));
  let selected = $state<boolean[]>(untrack(() => invites.map(() => true)));
  let refused = $state<string[]>([]);
  let dialogEl: HTMLDivElement | undefined = $state();

  let calendarOptions = $derived(categories.map((c) => ({ value: c.id, label: c.name })));
  let selectedCount = $derived(selected.filter(Boolean).length);
  let existingUids = $derived(new Set(events.filter((e) => e.calendarId === calendarId).map((e) => e.uid ?? e.id)));

  $effect(() => {
    const first = dialogEl?.querySelector<HTMLElement>('.ics-calendar button, .ics-calendar select, input[type=checkbox]');
    first?.focus();
  });

  function setAll(value: boolean) {
    selected = invites.map(() => value);
    refused = [];
  }

  /** All or nothing: one unreadable event in the selection refuses the whole selection. */
  function doImport() {
    const chosen = invites.filter((_, i) => selected[i]);
    const bad = chosen.filter((i) => i.problem);
    if (bad.length > 0) {
      refused = bad.map((i) => i.title || t('invite.untitled'));
      return;
    }
    if (chosen.length > 0 && calendarId) onImport(calendarId, chosen);
  }

  function handleKeydown(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === 'Escape') { e.preventDefault(); onClose(); return; }
    if (e.key !== 'Tab' || !dialogEl) return;
    const focusable = Array.from(dialogEl.querySelectorAll<HTMLElement>('button:not([disabled]), input:not([disabled]), select:not([disabled])'));
    if (!focusable.length) return;
    const first = focusable[0], last = focusable[focusable.length - 1];
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  }
</script>

<div class="ics-overlay" role="presentation" onclick={onClose}>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div
    class="ics-import"
    role="dialog"
    aria-modal="true"
    aria-labelledby="ics-import-heading"
    tabindex="-1"
    bind:this={dialogEl}
    onclick={(e) => e.stopPropagation()}
    onkeydown={handleKeydown}
  >
    <h2 id="ics-import-heading" class="ics-heading">{t('icsImport.heading', { selected: selectedCount, total: invites.length })}</h2>
    <p class="ics-file">{fileName}</p>

    <label class="ics-calendar">
      <span>{t('calendar.calendarLabel')}</span>
      <Select bind:value={calendarId} options={calendarOptions} disabled={calendarOptions.length === 0} placeholder={t('invite.noCalendars')} ariaLabel={t('calendar.calendarLabel')} />
    </label>

    <div class="ics-select-row">
      <button class="ics-btn" onclick={() => setAll(true)}>{t('icsImport.selectAll')}</button>
      <button class="ics-btn" onclick={() => setAll(false)}>{t('icsImport.selectNone')}</button>
    </div>

    <ul class="ics-list">
      {#each invites as invite, i (invite.uid + i)}
        <li class="ics-item" class:problem={!!invite.problem}>
          <label class="ics-item-label">
            <input type="checkbox" bind:checked={selected[i]} onchange={() => (refused = [])} />
            <span class="ics-item-body">
              <span class="ics-item-title">{invite.title || t('invite.untitled')}</span>
              <span class="ics-item-line">{invite.problem ? t('icsImport.unreadable') : inviteWhen(invite)}</span>
              {#if invite.location}<span class="ics-item-line">{invite.location}</span>{/if}
              {#if invite.recurrence}<span class="ics-item-line">{inviteRepeats(invite)}</span>{/if}
              {#if invite.organizer}<span class="ics-item-note">{t('icsImport.invitationFrom', { name: invite.organizer.name })}</span>{/if}
              {#if invite.hasChangedOccurrences}<span class="ics-item-note">{t('icsImport.changedOccurrences')}</span>{/if}
              {#if existingUids.has(invite.uid)}<span class="ics-item-note ics-exists">{t('icsImport.exists')}</span>{/if}
            </span>
          </label>
        </li>
      {/each}
    </ul>

    {#if refused.length > 0}
      <p class="ics-error" role="alert">{t('icsImport.refused', { titles: refused.join(', ') })}</p>
    {/if}

    <div class="ics-actions">
      <button class="ics-btn" onclick={onClose}>{t('invite.close')}</button>
      <button class="ics-btn ics-btn-primary" onclick={doImport} disabled={selectedCount === 0 || !calendarId}>{t('icsImport.import')}</button>
    </div>
  </div>
</div>

<style>
  .ics-overlay {
    position: fixed;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    background: rgba(0, 0, 0, 0.35);
    z-index: 2000;
  }

  .ics-import {
    background: var(--bg-primary);
    border: 1px solid var(--border-light);
    border-radius: 8px;
    box-shadow: 0 12px 40px rgba(0, 0, 0, 0.25);
    padding: 18px 22px 16px;
    width: min(560px, 92vw);
    max-height: 84vh;
    display: flex;
    flex-direction: column;
    gap: 10px;
    font-size: 13px;
    color: var(--text-primary);
  }

  .ics-heading { margin: 0; font-size: 16px; font-weight: 600; }
  .ics-file { margin: 0; font-size: 11px; color: var(--text-secondary); overflow-wrap: anywhere; }

  .ics-calendar { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-secondary); }

  .ics-select-row { display: flex; gap: 8px; }

  .ics-list {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    border: 1px solid var(--border-light);
    border-radius: 4px;
  }

  .ics-item + .ics-item { border-top: 1px solid var(--border-light); }
  .ics-item.problem { background: var(--bg-secondary); }

  .ics-item-label { display: flex; gap: 10px; padding: 8px 10px; cursor: pointer; align-items: flex-start; }
  .ics-item-label input { margin-top: 3px; }
  .ics-item-label input:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

  .ics-item-body { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .ics-item-title { font-weight: 600; overflow-wrap: anywhere; }
  .ics-item-line { color: var(--text-secondary); font-size: 12px; overflow-wrap: anywhere; }
  .ics-item-note { font-size: 11px; color: var(--text-secondary); font-style: italic; }
  .ics-exists { color: var(--accent); font-style: normal; font-weight: 500; }

  .ics-error { margin: 0; color: var(--danger); font-size: 12px; }

  .ics-actions { display: flex; justify-content: flex-end; gap: 8px; }

  .ics-btn {
    padding: 6px 14px;
    font-size: 13px;
    border-radius: 4px;
    cursor: pointer;
    background: var(--bg-secondary);
    color: var(--text-primary);
    border: 1px solid var(--border);
  }

  .ics-btn:hover { background: var(--bg-hover); }
  .ics-btn:disabled { opacity: 0.5; cursor: default; }
  .ics-btn:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .ics-btn-primary { background: var(--accent); color: var(--text-on-accent); border-color: transparent; }
  .ics-btn-primary:hover { background: var(--accent-hover); }
</style>
