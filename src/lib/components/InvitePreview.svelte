<script lang="ts">
  /**
   * InvitePreview.svelte — a meeting invitation shown in the reading pane.
   *
   * Every value is text from the invitation, rendered as plain text; nothing
   * from the message's HTML and nothing remote. A reply goes out only when a
   * button is pressed.
   */
  import type { CalendarCategory, CalendarInvite, AccountGroup } from '$lib/types';
  import { contactColour } from '$lib/contactColour';
  import Select from './Select.svelte';
  import { calendarKey, calendarPickerOptions, preferredCalendar, rememberCalendar } from '$lib/calendarPicker.svelte';
  import { untrack } from 'svelte';
  import { formatFullDate } from '$lib/utils';
  import { bodyShowsText, inviteRepeats, inviteWhen } from '$lib/inviteText';
  import { t } from '$lib/i18n/index.svelte';

  interface Props {
    invite: CalendarInvite;
    /** The mail body shown below the card; a description it repeats is left out. */
    bodyHtml?: string;
    /** Calendars an accepted meeting can be filed in; the first is preselected. */
    categories: CalendarCategory[];
    /** The user's own answer as saved in the calendar, when the meeting is there. */
    savedStatus?: string;
    /** The meeting is in the calendar (matched by UID). */
    inCalendar?: boolean;
    /** The cancellation comes from the stored meeting's organiser and names its occurrence. */
    canRemove?: boolean;
    onRespond: (response: 'accepted' | 'declined' | 'tentative' | 'followed', calendarId: string, accountId?: string, comment?: string) => Promise<boolean | undefined>;
    accountGroups?: AccountGroup[];
    /** The calendar the meeting is already in. */
    currentCalendarId?: string;
    /** When the saved answer was given, where known. */
    answeredAt?: Date;
    /** Take a cancelled meeting out of the calendar. */
    onRemove: () => void;
    /** Open the calendar on the stored meeting; absent when it is not there. */
    onShow?: () => void;
    onSaveAs: () => void;
    /** A reply is in flight — the buttons stay disabled until it lands. */
    sending?: boolean;
  }

  let { invite, bodyHtml, categories, accountGroups = [], currentCalendarId, answeredAt, savedStatus, inCalendar = false, canRemove = false, onRespond, onRemove, onShow, onSaveAs, sending = false }: Props = $props();

  // An RSVP needs a meeting request and someone to send the answer to.
  let canRespond = $derived(invite.method === 'REQUEST' && !!invite.organizer);

  let picked = $state('');
  $effect(() => {
    if (!picked) picked = untrack(() => calendarKey(categories.find((c) => c.id === currentCalendarId))) || preferredCalendar(categories);
  });

  let calendarOptions = $derived(calendarPickerOptions(categories, accountGroups, picked));

  // Kept when sending fails; each invitation starts empty.
  let comment = $state('');
  let inviteUid = $derived(invite.uid);
  $effect(() => {
    inviteUid;
    comment = '';
  });

  async function respond(response: 'accepted' | 'declined' | 'tentative' | 'followed') {
    const cat = categories.find((c) => calendarKey(c) === picked);
    rememberCalendar(picked);
    if (await onRespond(response, cat?.id ?? '', cat?.accountId, comment)) comment = '';
  }

  // Once answered, the answer is stated and only a small control changes it.
  let answered = $derived(['ACCEPTED', 'TENTATIVE', 'DECLINED', 'FOLLOWED'].includes(savedStatus ?? '') ? savedStatus!.toLowerCase() : '');
  let calendarName = $derived(categories.find((c) => c.id === currentCalendarId)?.name ?? '');
  let datesValid = $derived(!isNaN(new Date(invite.start).getTime()) && !isNaN(new Date(invite.end).getTime()));
  let repeatsBody = $derived(bodyShowsText(bodyHtml, invite.description ?? ''));
  let whenLabel = $derived(inviteWhen(invite));
  let repeatLabel = $derived(inviteRepeats(invite));

  /** The METHOD tells the user whether this adds, changes, or cancels. */
  let methodLabel = $derived.by(() => {
    switch (invite.method) {
      case 'REQUEST': return t('invite.methodRequest');
      case 'CANCEL': return t('invite.methodCancel');
      case 'REPLY': return t('invite.methodReply');
      default: return t('invite.methodEvent');
    }
  });

  function statusLabel(status?: string): string {
    return t(`invite.status.${status || 'NEEDS-ACTION'}`);
  }
</script>

{#snippet showButton()}
  {#if onShow}<button class="invite-btn" onclick={onShow}>{t('invite.showInCalendar')}</button>{/if}
{/snippet}

{#snippet commentField()}
  <textarea class="invite-comment" rows="2" bind:value={comment} disabled={sending} placeholder={t('invite.comment')} aria-label={t('invite.comment')}></textarea>
{/snippet}

<section class="invite-card" aria-label={invite.title || methodLabel}>
  <div class="invite-head">
    <span class="invite-method" class:cancel={invite.method === 'CANCEL'}>{methodLabel}</span>
    <h3 class="invite-title">{invite.title || t('invite.untitled')}</h3>
  </div>

  <dl class="invite-facts">
    <dt>{t('invite.when')}</dt>
    <dd>
      {whenLabel}
      {#if repeatLabel}<span class="invite-sub">{repeatLabel}</span>{/if}
      {#if invite.sourceTzid && !invite.isAllDay}
        <span class="invite-sub">{t('invite.zoneNote', { zone: invite.sourceTzid })}</span>
      {/if}
    </dd>

    {#if invite.location}
      <dt>{t('invite.where')}</dt>
      <dd>{invite.location}</dd>
    {/if}

    {#if invite.organizer}
      <dt>{t('invite.organizer')}</dt>
      <dd>
        {invite.organizer.name}
        {#if invite.organizer.name !== invite.organizer.email}
          <span class="invite-email">&lt;{invite.organizer.email}&gt;</span>
        {/if}
      </dd>
    {/if}

    {#if invite.attendees.length > 0}
      <dt>{t('invite.attendees')}</dt>
      <dd>
        <ul class="invite-attendees">
          {#each invite.attendees as a (a.email)}
            <li class="invite-attendee" title={a.email}>
              <span class="invite-avatar" style="background:{contactColour(a.email)}">{a.initials}</span>
              <span>{a.name}{#if a.role === 'optional'}<span class="invite-optional">{t('invite.optional')}</span>{/if}</span>
              {#if a.status && a.status !== 'NEEDS-ACTION'}<span class="invite-status" data-status={a.status}>{statusLabel(a.status)}</span>{/if}
            </li>
          {/each}
        </ul>
      </dd>
    {/if}
  </dl>

  {#if invite.description && !repeatsBody}
    <div class="invite-description">{invite.description}</div>
  {/if}

  {#if invite.method === 'CANCEL'}
    <p class="invite-note">{!inCalendar ? t('invite.notInCalendar') : canRemove ? t('invite.cancelledNote') : t('invite.cancelNotMatching')}</p>
    <div class="invite-actions">
      <button class="invite-btn" onclick={onSaveAs}>{t('readingPane.attachSaveAs')}</button>
      {@render showButton()}
      {#if inCalendar && canRemove}
        <button class="invite-btn invite-btn-primary" onclick={onRemove}>{t('invite.removeFromCalendar')}</button>
      {/if}
    </div>
  {:else if canRespond && answered}
    <p class="invite-note">
      <strong>{answeredAt ? t(`invite.answeredOn.${answered}`, { when: formatFullDate(answeredAt) }) : t(`invite.answered.${answered}`)}</strong>
      {#if calendarName}<span class="invite-sub">{t('calendar.calendarLabel')}: {calendarName}</span>{/if}
      {#if !inCalendar}<span class="invite-sub">{t('invite.notInCalendar')}</span>{/if}
    </p>
    {@render commentField()}
    <div class="invite-actions">
      <button class="invite-btn" onclick={onSaveAs}>{t('readingPane.attachSaveAs')}</button>
      {@render showButton()}
      <div class="invite-buttons" role="group" aria-label={t('invite.changeAnswer')}>
        <button class="invite-btn" aria-pressed={answered === 'followed'} onclick={() => respond('followed')} disabled={sending || !datesValid || answered === 'followed'}>{t('invite.follow')}</button>
        <button class="invite-btn" aria-pressed={answered === 'declined'} onclick={() => respond('declined')} disabled={sending || answered === 'declined'}>{t('invite.decline')}</button>
        <button class="invite-btn" aria-pressed={answered === 'tentative'} onclick={() => respond('tentative')} disabled={sending || !datesValid || answered === 'tentative'}>{t('invite.tentative')}</button>
        <button class="invite-btn" aria-pressed={answered === 'accepted'} onclick={() => respond('accepted')} disabled={sending || !datesValid || answered === 'accepted'}>{t('invite.accept')}</button>
      </div>
    </div>
  {:else if canRespond}
    <p class="invite-note">{t('invite.rsvpNote', { organizer: invite.organizer?.email ?? '' })}</p>
    {@render commentField()}
    <div class="invite-actions">
      <label class="invite-calendar">
        <span>{t('invite.addTo')}</span>
        <Select
          bind:value={picked}
          options={calendarOptions}
          disabled={calendarOptions.length === 0}
          placeholder={t('invite.noCalendars')}
          ariaLabel={t('invite.addTo')}
        />
      </label>
      <div class="invite-buttons">
        <button class="invite-btn" onclick={onSaveAs}>{t('readingPane.attachSaveAs')}</button>
        {@render showButton()}
        <button class="invite-btn" onclick={() => respond('followed')} disabled={sending || !datesValid}>{t('invite.follow')}</button>
        <button class="invite-btn" aria-pressed={savedStatus === 'DECLINED'} onclick={() => respond('declined')} disabled={sending}>{t('invite.decline')}</button>
        <button class="invite-btn" aria-pressed={savedStatus === 'TENTATIVE'} onclick={() => respond('tentative')} disabled={sending || !datesValid}>{t('invite.tentative')}</button>
        <button class="invite-btn invite-btn-primary" aria-pressed={savedStatus === 'ACCEPTED'} onclick={() => respond('accepted')} disabled={sending || !datesValid}>
          {sending ? t('invite.sending') : t('invite.accept')}
        </button>
      </div>
    </div>
  {:else}
    <div class="invite-actions">
      <button class="invite-btn" onclick={onSaveAs}>{t('readingPane.attachSaveAs')}</button>
      {@render showButton()}
    </div>
  {/if}
</section>

<style>
  .invite-comment {
    display: block;
    box-sizing: border-box;
    width: 100%;
    margin-bottom: 10px;
    padding: 6px 8px;
    font: inherit;
    color: var(--text-primary);
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 4px;
    resize: vertical;
  }
  .invite-card {
    margin: 12px 0 4px;
    padding: 14px 16px;
    border: 1px solid var(--border-light);
    border-left: 4px solid var(--accent);
    border-radius: 6px;
    background: var(--bg-secondary);
    font-size: 13px;
  }

  .invite-head {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 10px;
  }

  .invite-method {
    flex-shrink: 0;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.4px;
    padding: 2px 7px;
    border-radius: 3px;
    background: var(--accent);
    color: var(--text-on-accent);
  }

  .invite-method.cancel { background: var(--danger); }

  .invite-title {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.3;
  }

  .invite-facts {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 6px 14px;
    margin: 0 0 10px;
  }

  .invite-facts dt { color: var(--text-secondary); font-weight: 500; }
  .invite-facts dd { margin: 0; color: var(--text-primary); min-width: 0; overflow-wrap: anywhere; }

  .invite-sub { display: block; color: var(--text-secondary); font-size: 12px; }
  .invite-email { color: var(--text-secondary); }

  .invite-attendees {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .invite-attendee { display: flex; align-items: center; gap: 6px; }

  .invite-avatar {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    color: #fff;
    font-size: 9px;
    font-weight: 600;
  }

  .invite-optional { margin-left: 4px; color: var(--text-secondary); font-size: 11px; }

  .invite-status { margin-left: auto; color: var(--text-secondary); font-size: 12px; }
  .invite-status[data-status='ACCEPTED'] { color: var(--success, #107c10); }
  .invite-status[data-status='DECLINED'] { color: var(--danger); }

  .invite-description {
    max-height: 160px;
    overflow-y: auto;
    padding: 8px 10px;
    margin-bottom: 10px;
    border: 1px solid var(--border-light);
    border-radius: 4px;
    background: var(--bg-primary);
    font-size: 12px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .invite-note { margin: 0 0 8px; font-size: 12px; color: var(--text-secondary); line-height: 1.5; }

  .invite-actions {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .invite-calendar {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
    color: var(--text-secondary);
    min-width: 180px;
  }

  .invite-buttons { display: flex; gap: 8px; margin-left: auto; flex-wrap: wrap; }

  .invite-btn {
    padding: 6px 14px;
    font-size: 13px;
    font-weight: 500;
    border-radius: 4px;
    cursor: pointer;
    background: var(--bg-primary);
    color: var(--text-primary);
    border: 1px solid var(--border);
  }

  .invite-btn:hover { background: var(--bg-hover); }
  .invite-btn[aria-pressed='true'] { border-color: var(--accent); box-shadow: inset 0 0 0 1px var(--accent); }

  .invite-btn-primary { background: var(--accent); color: var(--text-on-accent); border-color: transparent; }
  .invite-btn-primary:hover { background: var(--accent-hover); }

  .invite-btn:disabled { opacity: 0.5; cursor: default; }
  .invite-btn[aria-pressed='true']:disabled { opacity: 1; }

  .invite-btn:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
</style>
