<script lang="ts">
  import FlagIcon from './FlagIcon.svelte';
  import { flagOf, flagActionKey } from '$lib/flag';
  import { clockNow } from '$lib/clock.svelte';
  import type { Email } from '$lib/types';
  import { formatDate } from '$lib/utils';
  import { contactColour } from '$lib/contactColour';
  import { t } from '$lib/i18n/index.svelte';
  import { beginFolderDrag } from '$lib/folderDrag.svelte';
  import { dueOf, formatReminder } from '$lib/starReminders.svelte';
  import { stripReplyPrefixes } from '$lib/threading';
  import { sortingLine } from '$lib/sortingLine';
  import { mailView, setThreadPreview, type ThreadPreview } from '$lib/mailView.svelte';
  import { firstDayOfWeek } from '$lib/regional.svelte';
  import { isCalendarAttachment } from '$lib/utils/attachments';
  import type { Snippet } from 'svelte';

  interface Props {
    emails: Email[];
    selectedEmail: Email | null;
    currentFolder: string;
    folderName: string;
    onSelectEmail: (email: Email) => void;
    onOpenDraft?: (email: Email) => void;
    /** Double-click on a message that is not a draft: open it in its own window. */
    onOpenWindow?: (email: Email) => void;
    onToggleStar?: (email: Email) => void;
    onTogglePin?: (email: Email) => void;
    onToggleFocused?: (email: Email) => void;
    onDeleteEmail?: (email: Email) => void;
    onClearSelection?: () => void;
    /** Right-click on a row. */
    onContextMenu?: (email: Email, ev: MouseEvent) => void;
    /** Fired when a row with an empty preview scrolls into the viewport.
     *  Parent uses this to fetch previews for the anchor plus nearby rows. */
    onPreviewMissing?: (email: Email) => void;
    visibleList?: Email[];
    active?: boolean;
    checkedIds?: Set<string>;
    /** One row per conversation. */
    threaded?: boolean;
    /** Every message of the conversation holding `email`, oldest first. */
    conversationOf?: (email: Email) => Email[];
    ownAddresses?: string[];
    /** Display name of a folder, for conversation messages filed elsewhere. */
    folderLabel?: (folderId: string) => string;
    /** Ids of the messages standing for a whole conversation row. */
    threadRowIds?: Set<string>;
    /** A row took keyboard focus. */
    onFocusList?: () => void;
    /** Rows with these ids started a drag; returns how many messages the drag carries. */
    onDragMessages?: (ids: string[]) => number;
    /** Sort the rows with this instead of pinned first, newest first. */
    order?: (a: Email, b: Email) => number;
    /** The reminder menu for a message: arrow or right-click on its star. */
    onStarMenu?: (email: Email, ev: MouseEvent) => void;
    /** The account a message belongs to, marked on its row; given in the combined inbox. */
    accountsOf?: (email: Email) => { name: string; colour: string }[];
    /** Shown under the list: sync progress and errors that need action. */
    footer?: Snippet;
  }

  let { emails, selectedEmail, currentFolder, folderName, onSelectEmail, onOpenDraft, onOpenWindow, onToggleStar, onTogglePin, onToggleFocused, onDeleteEmail, onClearSelection, onContextMenu, onPreviewMissing, visibleList = $bindable([]), active = false, checkedIds = $bindable(new Set<string>()), threaded = false, conversationOf = (e: Email) => [e], ownAddresses = [], folderLabel = (id: string) => id, threadRowIds = $bindable(new Set<string>()), onFocusList, onDragMessages, order, onStarMenu, accountsOf, footer }: Props = $props();

  let activeTab = $state<'focused' | 'other'>('focused');
  /** Quick filters, as in Outlook's filter menu. */
  const FILTERS = {
    all: () => true,
    unread: (e: Email) => !e.isRead,
    flagged: (e: Email) => e.isStarred,
    toMe: (e: Email) => e.to.some((c) => ownAddresses.includes(c.email.toLowerCase())),
    files: (e: Email) => e.hasAttachment,
    mentions: (e: Email) => !!e.mentions?.some((a) => ownAddresses.includes(a)),
    invites: (e: Email) => !!e.attachments?.some((a) => isCalendarAttachment(a.filename, a.mimeType)),
  };
  type Filter = keyof typeof FILTERS;
  let filter = $state<Filter>('all');
  let showFilterMenu = $state(false);

  let isInbox = $derived(currentFolder === 'inbox');
  let isSent = $derived(currentFolder === 'sent');

  let focusedEmails = $derived(emails.filter((e) => e.isFocused !== false));
  let otherEmails = $derived(emails.filter((e) => e.isFocused === false));
  let focusedUnread = $derived(focusedEmails.filter((e) => !e.isRead).length);
  let otherUnread = $derived(otherEmails.filter((e) => !e.isRead).length);

  // Auto-select the non-empty tab when one is empty
  $effect(() => {
    if (!isInbox) return;
    if (focusedEmails.length === 0 && otherEmails.length > 0) {
      activeTab = 'other';
    } else if (otherEmails.length === 0 && focusedEmails.length > 0) {
      activeTab = 'focused';
    }
  });

  /** Switch between Focused/Other tabs — called from global key handler */
  export function cycleInboxTab(): boolean {
    if (!isInbox) return false;
    const target = activeTab === 'focused' ? 'other' : 'focused';
    const targetHasEmails = target === 'focused' ? focusedEmails.length > 0 : otherEmails.length > 0;
    if (!targetHasEmails) return false;
    activeTab = target;
    onClearSelection?.();
    return true;
  }

  let visibleEmails = $derived.by(() => {
    let list = isInbox
      ? (activeTab === 'focused' ? focusedEmails : otherEmails)
      : emails;
    list = list.filter(FILTERS[filter]);
    list = [...list].sort(order ?? ((a, b) => {
      if (a.isPinned !== b.isPinned) return a.isPinned ? -1 : 1;
      return new Date(b.date).getTime() - new Date(a.date).getTime();
    }));
    return list;
  });

  interface Row { email: Email; child: boolean; members: Email[]; key: string; pinned?: boolean }
  let expanded = $state<Set<string>>(new Set());
  const isOwn = (e: Email) => ownAddresses.includes(e.from.email.toLowerCase());

  /** What a message in a conversation is: one received (or received and replied to), or the user's own reply, forward or new message. */
  type ResponseKind = 'received' | 'replied' | 'forwarded' | 'sent';
  const FORWARD_PREFIX = /^\s*(fwd?|fw|wg|vs|tr|rv)\s*:/i;
  function responseKind(e: Email): ResponseKind {
    if (!isOwn(e)) return e.isReplied ? 'replied' : 'received';
    if (FORWARD_PREFIX.test(e.subject)) return 'forwarded';
    return e.inReplyTo || stripReplyPrefixes(e.subject) !== e.subject ? 'replied' : 'sent';
  }

  /** Everyone who wrote in the conversation, most recent first, each once. */
  function participants(members: Email[]): string {
    const seen = new Set<string>();
    const names: string[] = [];
    for (const m of [...members].reverse()) {
      const key = m.from.email.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      names.push(m.from.name || m.from.email);
    }
    return names.join('; ');
  }

  function representative(members: Email[], preview: ThreadPreview): Email {
    const latest = members[members.length - 1];
    if (preview === 'latestReceived') return members.findLast((m) => !isOwn(m)) ?? latest;
    if (preview === 'firstUnread') return members.find((m) => !m.isRead) ?? latest;
    return latest;
  }

  let rows = $derived.by((): Row[] => {
    if (!threaded) return visibleEmails.map((e) => ({ email: e, child: false, members: [e], key: e.id, pinned: e.isPinned }));
    const seen = new Set<string>();
    const groups: { members: Email[]; key: string; pinned: boolean; latest: number }[] = [];
    for (const e of visibleEmails) {
      const members = conversationOf(e);
      const key = members[0].id;
      if (seen.has(key)) continue;
      seen.add(key);
      groups.push({ members, key, pinned: e.isPinned, latest: new Date(members[members.length - 1].date).getTime() });
    }
    groups.sort((a, b) => (a.pinned !== b.pinned ? (a.pinned ? -1 : 1) : b.latest - a.latest));
    const out: Row[] = [];
    for (const g of groups) {
      const head = representative(g.members, mailView.preview);
      out.push({ email: head, child: false, members: g.members, key: g.key, pinned: g.pinned });
      if (expanded.has(g.key)) {
        for (const m of [...g.members].reverse()) if (m.id !== head.id) out.push({ email: m, child: true, members: [m], key: g.key });
      }
    }
    return out;
  });

  /** Date sections in date order: Today, Yesterday, Last week (from the start of the previous week,
   *  by the regional first weekday), Last month (from the 1st of the previous month), Older.
   *  Keyed by the head row starting each; pinned rows stay on top without one. */
  type Section = 'today' | 'yesterday' | 'lastWeek' | 'lastMonth' | 'older';
  let today = $derived.by(() => { const n = clockNow(); return new Date(n.getFullYear(), n.getMonth(), n.getDate()).getTime(); });
  let sections = $derived.by(() => {
    const heads = new Map<string, Section>();
    if (order) return heads;
    const t0 = new Date(today), y = t0.getFullYear(), m = t0.getMonth(), d = t0.getDate();
    const back = (t0.getDay() - firstDayOfWeek() + 7) % 7;
    const starts: [Section, number][] = [['today', today], ['yesterday', new Date(y, m, d - 1).getTime()],
      ['lastWeek', new Date(y, m, d - back - 7).getTime()], ['lastMonth', new Date(y, m - 1, 1).getTime()]];
    let last: Section | undefined;
    for (const r of rows) {
      if (r.child || r.pinned) continue;
      const at = new Date(r.members[r.members.length - 1].date).getTime();
      const s = starts.find(([, from]) => at >= from)?.[0] ?? 'older';
      if (s !== last) heads.set(r.email.id, (last = s));
    }
    return heads;
  });

  $effect(() => { threadRowIds = new Set(threaded ? rows.filter((r) => !r.child && r.members.length > 1).map((r) => r.email.id) : []); });

  function toggleExpanded(e: Event, key: string) {
    e.stopPropagation();
    const next = new Set(expanded);
    if (next.has(key)) next.delete(key); else next.add(key);
    expanded = next;
  }

  // ── Multi-select ──
  let multiActive = $derived(checkedIds.size > 1);
  let headRows = $derived(rows.filter((r) => !r.child).map((r) => r.email));
  let allChecked = $derived(headRows.length > 0 && headRows.every(e => checkedIds.has(e.id)));

  function toggleCheck(e: Event, emailId: string) {
    e.stopPropagation();
    const next = new Set(checkedIds);
    if (next.has(emailId)) next.delete(emailId);
    else next.add(emailId);
    checkedIds = next;
  }

  function toggleAll() {
    if (allChecked) {
      checkedIds = new Set();
    } else {
      checkedIds = new Set(headRows.map(e => e.id));
    }
  }

  // ── Windows list selection: Ctrl toggles, Shift extends from the anchor ──
  let anchorId = $state<string | null>(null);
  let cursorId: string | null = null;

  function rangeTo(id: string): Set<string> {
    const ids = headRows.map((e) => e.id);
    const from = ids.indexOf(anchorId ?? selectedEmail?.id ?? id);
    const to = ids.indexOf(id);
    if (from < 0 || to < 0) return new Set([id]);
    return new Set(ids.slice(Math.min(from, to), Math.max(from, to) + 1));
  }

  function clickRow(email: Email, ev: MouseEvent) {
    if (ev.ctrlKey || ev.metaKey) {
      const next = new Set(checkedIds.size > 0 ? checkedIds : selectedEmail ? [selectedEmail.id] : []);
      if (next.has(email.id)) next.delete(email.id); else next.add(email.id);
      checkedIds = next;
      anchorId = email.id;
      return;
    }
    if (ev.shiftKey) {
      checkedIds = rangeTo(email.id);
      cursorId = email.id;
      return;
    }
    anchorId = cursorId = email.id;
    onSelectEmail(email);
  }

  /** Shift+arrow: move the range's moving end to the next row and select from the anchor to it. */
  export function extend(down: boolean): Email | null {
    const next = step(selectedEmail?.id ?? cursorId, down);
    if (!next) return null;
    if (!anchorId || checkedIds.size === 0) anchorId = selectedEmail?.id ?? next.id;
    cursorId = next.id;
    checkedIds = rangeTo(next.id);
    return next;
  }

  /** Ctrl+A: every message in the folder, whichever tab or filter shows them. */
  export function selectAll() {
    checkedIds = new Set(emails.map((e) => e.id));
  }

  /** Drag a row: the selection when the row is in it, else the row alone. */
  function dragRow(ev: PointerEvent, email: Email) {
    if ((ev.target as HTMLElement).closest('button, input, a')) return;
    const ids = checkedIds.has(email.id) ? [...checkedIds] : [email.id];
    beginFolderDrag(ev, 'messages', email.id, () => String(onDragMessages?.(ids) ?? ids.length));
  }

  // Clear reading pane if selected email isn't in the current visible list
  // (or, with conversations, in none of the listed conversations).
  $effect(() => {
    if (selectedEmail && !rows.some((r) => r.members.some((m) => m.id === selectedEmail!.id))) {
      onClearSelection?.();
    }
  });

  // Expose the visible (sorted+filtered) rows to parent for keyboard navigation
  $effect(() => { visibleList = rows.map((r) => r.email); });

  function handleAction(e: MouseEvent, action: () => void) {
    e.stopPropagation();
    action();
  }

  /** Arrow: the row after or before the open message; it becomes the anchor of a later Shift+arrow. */
  export function neighbour(down: boolean): Email | null {
    const next = step(selectedEmail?.id ?? null, down);
    if (next) anchorId = cursorId = next.id;
    return next;
  }

  function step(fromId: string | null, down: boolean): Email | null {
    if (rows.length === 0) return null;
    let i = rows.findIndex((r) => r.email.id === fromId);
    if (i < 0) i = rows.findIndex((r) => !r.child && r.members.some((m) => m.id === fromId));
    if (i < 0) return rows[0].email;
    return rows[Math.max(0, Math.min(rows.length - 1, i + (down ? 1 : -1)))].email;
  }

  // Scroll selected email into view when selection changes via keyboard
  let emailItemsEl: HTMLDivElement | undefined = $state();
  $effect(() => {
    if (!selectedEmail || !emailItemsEl) return;
    const el = emailItemsEl.querySelector('.email-item.selected') as HTMLElement | null;
    if (el) el.scrollIntoView({ block: 'nearest' });
  });

  // ── Viewport-triggered preview prefetch ──
  // When a row with no preview becomes visible, notify the parent with that
  // row as the anchor. The parent batches one IMAP round trip covering the
  // anchor plus a window around it, so scrolling slowly loads in groups and
  // a fast Ctrl+End / jump keeps the next visible rows primed too.
  const firedAnchors = new Set<string>(); // anchors already requested this session
  let pendingAnchor: Email | null = null;
  let pendingTimer: ReturnType<typeof setTimeout> | null = null;

  function scheduleFetch(email: Email) {
    if (firedAnchors.has(email.id)) return;
    pendingAnchor = email;
    if (pendingTimer) return;
    pendingTimer = setTimeout(() => {
      pendingTimer = null;
      const target = pendingAnchor;
      pendingAnchor = null;
      if (!target || firedAnchors.has(target.id)) return;
      firedAnchors.add(target.id);
      onPreviewMissing?.(target);
    }, 150);
  }

  /** Svelte action: observe a row and trigger a prefetch when it enters view. */
  function observePreview(node: HTMLElement, email: Email) {
    let observer: IntersectionObserver | null = null;
    let currentEmail = email;

    const setup = (e: Email) => {
      observer?.disconnect();
      observer = null;
      // Only observe rows that actually need a preview.
      if (e.preview && e.preview.length > 0) return;
      if (firedAnchors.has(e.id)) return;
      if (!('IntersectionObserver' in window)) {
        scheduleFetch(e);
        return;
      }
      observer = new IntersectionObserver((entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) {
            scheduleFetch(currentEmail);
            observer?.disconnect();
            observer = null;
            break;
          }
        }
      }, { root: emailItemsEl ?? null, rootMargin: '200px 0px', threshold: 0.01 });
      observer.observe(node);
    };

    setup(currentEmail);

    return {
      update(next: Email) {
        const changed = next.id !== currentEmail.id || (!currentEmail.preview && !!next.preview);
        currentEmail = next;
        if (changed) setup(next);
      },
      destroy() {
        observer?.disconnect();
      },
    };
  }
</script>

<svelte:window onclick={() => { showFilterMenu = false; }} />

{#snippet kindIcon(kind: ResponseKind)}
  <span class="response-kind" aria-label={t(`messageList.kind_${kind}`)} data-tooltip={t(`messageList.kind_${kind}`)} data-tooltip-position="bottom">
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      {#if kind === 'received'}<path d="M17 7L7 17M7 9v8h8" />
      {:else if kind === 'replied'}<polyline points="9 17 4 12 9 7" /><path d="M20 18v-2a4 4 0 00-4-4H4" />
      {:else if kind === 'forwarded'}<polyline points="15 17 20 12 15 7" /><path d="M4 18v-2a4 4 0 014-4h12" />
      {:else}<path d="M7 17L17 7M9 7h8v8" />{/if}
    </svg>
  </span>
{/snippet}

<section class="message-list">
  <!-- Focused / Other Tabs + Filter -->
  <div class="tab-bar">
    {#if multiActive}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <label class="select-all-check" onclick={(e) => e.stopPropagation()}>
        <input type="checkbox" checked={allChecked} onchange={toggleAll} />
        <span class="check-count">{t('messageList.selectedCount', { count: checkedIds.size })}</span>
      </label>
    {:else if isInbox}
    <div class="tab-button">
      <button
        class="tab"
        class:active={activeTab === 'focused'}
        onclick={() => { activeTab = 'focused'; if (selectedEmail && selectedEmail.isFocused === false) onClearSelection?.(); }}
      >
        {t('messageList.priority')}
      </button>
      {#if focusedUnread > 0}
          {#if activeTab == 'focused'}
          <span class="tab-badge active">{focusedUnread}</span>
          {:else}
          <span class="tab-badge">{focusedUnread}</span>
          {/if}
      {/if}
    </div>
    <div class="tab-button">
      <button
        class="tab"
        class:active={activeTab === 'other'}
        onclick={() => { activeTab = 'other'; if (selectedEmail && (selectedEmail.isFocused ?? true) !== false) onClearSelection?.(); }}
      >
        {t('messageList.regular')}
      </button>
      {#if otherUnread > 0}
        {#if activeTab == 'other'}
        <span class="tab-badge active">{otherUnread}</span>
        {:else}
        <span class="tab-badge">{otherUnread}</span>
        {/if}
      {/if}
    </div>
    {:else}
      <span class="folder-title">{folderName}</span>
    {/if}
    <div class="tab-spacer"></div>
    <div class="filter-wrapper">
      <button class="filter-btn" class:filter-active={filter !== 'all'} data-tooltip="Filter" aria-label="Filter" onclick={(e) => { e.stopPropagation(); showFilterMenu = !showFilterMenu; }}>
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
          <circle cx="12" cy="12" r="1" /><circle cx="12" cy="5" r="1" /><circle cx="12" cy="19" r="1" />
        </svg>
      </button>
      {#if showFilterMenu}
        <div class="filter-menu" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()}>
          {#each (Object.keys(FILTERS) as Filter[]) as value (value)}
            <button class="filter-option" class:active={filter === value} onclick={() => { filter = value; showFilterMenu = false; }}>{t(`messageList.filter_${value}`)}</button>
          {/each}
          {#if threaded}
            <div class="filter-heading">{t('messageList.conversationPreview')}</div>
            {#each [['latest', 'messageList.previewLatest'], ['latestReceived', 'messageList.previewLatestReceived'], ['firstUnread', 'messageList.previewFirstUnread']] as [value, label] (value)}
              <button class="filter-option" class:active={mailView.preview === value} onclick={() => { setThreadPreview(value as ThreadPreview); showFilterMenu = false; }}>
                {t(label)}
              </button>
            {/each}
          {/if}
        </div>
      {/if}
    </div>
  </div>

  <!-- Email Items -->
  <div class="email-items" class:active class:threaded bind:this={emailItemsEl} onfocusin={() => onFocusList?.()}>
    {#each rows as row (row.email.id)}
      {@const email = row.email}
      {@const isThread = row.members.length > 1}
      {@const unreadInThread = row.members.filter((m) => !m.isRead).length}
      {@const kind = responseKind(email)}
      {@const accts = accountsOf?.(email) ?? []}
      {#if sections.has(email.id)}<div class="date-section">{t(`messageList.section_${sections.get(email.id)}`)}</div>{/if}
      {#if row.child}
      <div
        class="email-item thread-child"
        class:selected={selectedEmail?.id === email.id || checkedIds.has(email.id)}
        class:unread={!email.isRead}
        role="button"
        tabindex="0"
        onpointerdown={(e) => dragRow(e, email)}
        onclick={(e) => clickRow(email, e)}
        oncontextmenu={(e) => onContextMenu?.(email, e)}
        ondblclick={() => onOpenWindow?.(email)}
        onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); onSelectEmail(email); } }}
      >
        <span class="avatar-face cell-avatar" style="background-color: {contactColour(email.from.email)}">
          {#if email.from.photoUrl}<img class="avatar-img" src={email.from.photoUrl} alt={email.from.name} />{:else}{email.from.initials}{/if}
        </span>
        <span class="cell-l1 sender-name">{email.from.name || email.from.email}</span>
        <span class="cell-r1">{@render kindIcon(kind)}</span>
        <span class="cell-l2 email-preview">{email.preview}</span>
        <span class="cell-r2">
          {#if email.folder !== currentFolder}<span class="folder-chip">{folderLabel(email.folder)}</span>{/if}
          {#if email.autoMoved?.startsWith('ai')}<span class="ai-mark" data-tooltip={t(email.autoMoved === 'ai_code' ? 'codeExpiry.movedTooltip' : 'rules.movedByAiRule')}>AI</span>{:else if email.autoMoved === 'rule'}<span class="rule-mark" data-tooltip={t('rules.movedByRule')} aria-label={t('rules.movedByRule')}>↳</span>{/if}
          <span class="email-date">{formatDate(email.date, clockNow())}</span>
        </span>
      </div>
      {:else}
      <div
        use:observePreview={email}
        class="email-item"
        class:selected={selectedEmail?.id === email.id || (isThread && !expanded.has(row.key) && row.members.some((m) => m.id === selectedEmail?.id))}
        class:unread={threaded ? unreadInThread > 0 : !email.isRead}
        class:pinned={email.isPinned}
        class:checked={checkedIds.has(email.id)}
        role="button"
        tabindex="0"
        onpointerdown={(e) => dragRow(e, email)}
        onclick={(e) => clickRow(email, e)}
        oncontextmenu={(e) => onContextMenu?.(email, e)}
        ondblclick={() => { if (email.folder === 'drafts') onOpenDraft?.(email); else onOpenWindow?.(email); }}
        onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); onSelectEmail(email); } }}
      >
        {#if isThread}
          <button class="thread-toggle" tabindex="-1" aria-expanded={expanded.has(row.key)} aria-label={expanded.has(row.key) ? t('messageList.collapseConversation') : t('messageList.expandConversation')} data-tooltip={expanded.has(row.key) ? t('messageList.collapseConversation') : t('messageList.expandConversation')} onclick={(e) => toggleExpanded(e, row.key)}>
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.25" stroke-linecap="round" stroke-linejoin="round" class:open={expanded.has(row.key)} aria-hidden="true">
              <polyline points="9 6 15 12 9 18" />
            </svg>
          </button>
        {/if}
        <!-- Avatar / Checkbox (hidden for Sent folder) -->
        {#if !isSent}
          {#if multiActive}
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
            <label class="avatar-checkbox cell-avatar" onclick={(e) => e.stopPropagation()}>
              <input type="checkbox" checked={checkedIds.has(email.id)} onchange={(e) => toggleCheck(e, email.id)} />
            </label>
          {:else}
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
            <span class="avatar-wrapper cell-avatar" role="button" tabindex="-1" onclick={(e) => toggleCheck(e, email.id)}>
              <span class="avatar-face" style="background-color: {contactColour(email.from.email)}">
                {#if email.from.photoUrl}
                  <img class="avatar-img" src={email.from.photoUrl} alt={email.from.name} />
                {:else}
                  {email.from.initials}
                {/if}
              </span>
              <span class="avatar-check">
                <input type="checkbox" checked={checkedIds.has(email.id)} tabindex="-1" onclick={(e) => e.stopPropagation()} onchange={(e) => toggleCheck(e, email.id)} />
              </span>
            </span>
          {/if}
        {/if}
        {#each accts as a, i}<span class="account-line" style:background={a.colour} style:margin-right="{8 + i * 5}px"></span>{/each}

            {#if isThread}
              <span class="cell-l1 sender-name">{participants(row.members)}</span>
            {:else if email.folder === 'drafts'}
              <span class="cell-l1 sender-name draft-sender">
                <span class="draft-tag">[Draft]</span>
                {#if email.to.length > 0}
                  {email.to.map(c => c.name || c.email).join(', ')}
                {:else}
                  (No recipients)
                {/if}
              </span>
            {:else if isSent}
              <span class="cell-l1 sender-name">
                {#if email.to.length > 0}
                  {email.to.map(c => c.name || c.email).join(', ')}
                {:else}
                  (No recipients)
                {/if}
              </span>
            {:else}
              <span class="cell-l1 sender-name">{email.from.name || email.from.email}</span>
            {/if}
            <div class="cell-r1">
            <div class="hover-actions">
                <button class="hover-btn" tabindex="-1" class:active={flagOf(email) !== 'none'} aria-label={t(flagActionKey(email))} data-tooltip={t(flagActionKey(email))} data-tooltip-position="bottom" onclick={(e) => handleAction(e, () => onToggleStar?.(email))} oncontextmenu={(e) => onStarMenu?.(email, e)}>
                  <FlagIcon flag={flagOf(email)} />
                </button>
                {#if onStarMenu}
                  <button class="hover-btn flag-arrow" tabindex="-1" aria-label={t('star.remindMe')} aria-haspopup="menu" data-tooltip={t('star.remindMe')} data-tooltip-position="bottom" onclick={(e) => onStarMenu(email, e)}>
                    <svg width="9" height="9" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 9l6 6l6-6" /></svg>
                  </button>
                {/if}
                <button class="hover-btn" tabindex="-1" class:active={email.isPinned} aria-label="Pin" data-tooltip={email.isPinned ? t('messageList.unpin') : t('messageList.pin')} data-tooltip-position="bottom" onclick={(e) => handleAction(e, () => onTogglePin?.(email))}>
                  <svg width="14" height="14" viewBox="0 0 24 24" fill='none' stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
                    <path d="m16.243 2.932l4.825 4.826a2.75 2.75 0 0 1-.715 4.404l-4.87 2.435a.75.75 0 0 0-.374.426l-1.44 4.166a1.25 1.25 0 0 1-2.065.476L8.5 16.561L4.06 21H3v-1.062L7.44 15.5l-3.105-3.104a1.25 1.25 0 0 1 .476-2.066l4.166-1.439a.75.75 0 0 0 .426-.374l2.435-4.87a2.75 2.75 0 0 1 4.405-.715m3.765 5.886l-4.826-4.825a1.25 1.25 0 0 0-2.002.324l-2.435 4.871a2.25 2.25 0 0 1-1.278 1.12l-3.789 1.31l6.705 6.704l1.308-3.788a2.25 2.25 0 0 1 1.12-1.278l4.872-2.436a1.25 1.25 0 0 0 .325-2.002"/>
                  </svg>
                </button>
                {#if isInbox}
                  <button class="hover-btn" tabindex="-1" aria-label={(email.isFocused ?? true) ? t('messageList.moveToRegular') : t('messageList.moveToPriority')} data-tooltip={[(email.isFocused ?? true) ? t('messageList.moveToRegular') : t('messageList.moveToPriority'), sortingLine(email)].filter(Boolean).join(' — ')} data-tooltip-position="bottom" onclick={(e) => handleAction(e, () => onToggleFocused?.(email))}>
                    <!-- Arrow to a line: up to Priority, down to Regular. -->
                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      {#if email.isFocused ?? true}
                        <path d="M5 20h14" /><path d="M12 4v12" /><path d="m7 11l5 5l5-5" />
                      {:else}
                        <path d="M5 4h14" /><path d="M12 20V8" /><path d="m7 13l5-5l5 5" />
                      {/if}
                    </svg>
                  </button>
                {/if}
                <button class="hover-btn delete-btn" tabindex="-1" aria-label="Delete" data-tooltip={t('common.delete')} data-tooltip-position="bottom" onclick={(e) => handleAction(e, () => onDeleteEmail?.(email))}>
                  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
                    <polyline points="3 6 5 6 21 6" /><path d="M19 6l-1 14a2 2 0 01-2 2H8a2 2 0 01-2-2L5 6" /><path d="M10 11v6" /><path d="M14 11v6" /><path d="M9 6V4a1 1 0 011-1h4a1 1 0 011 1v2" />
                  </svg>
                </button>
              </div>
              {#if email.hasAttachment}
                <svg class="indicator-icon" width="14" height="14" viewBox="0 0 16 16" aria-hidden="true">
                  <path fill="currentColor" d="M2.283 7.975a.5.5 0 0 0 .854.354l4.595-4.597a2.5 2.5 0 1 1 3.536 3.536l-5.303 5.303a1 1 0 0 1-1.414-1.414l5.303-5.303a.5.5 0 0 0-.708-.708L3.843 10.45a2 2 0 1 0 2.828 2.828l5.303-5.303a3.5 3.5 0 1 0-4.95-4.95L2.43 7.621a.5.5 0 0 0-.146.354"/>
                </svg>
              {/if}
              {#if flagOf(email) !== 'none'}
                {@const due = email.isStarred ? dueOf(email) : undefined}
                {#if due}
                  <span class="reminder-mark" class:due={due.getTime() <= clockNow().getTime()} data-tooltip={formatReminder(due, clockNow())}>
                    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><circle cx="12" cy="12" r="9" /><path d="M12 7v5l3 2" /></svg>
                  </span>
                {/if}
                <span class="indicator-icon star-mark"><FlagIcon flag={flagOf(email)} size={13} /></span>
              {/if}
              {@render kindIcon(kind)}
            </div>
            <span class="cell-l2 email-subject">{email.subject || t('messageList.noSubject')}</span>
            <span class="cell-r2">
            {#if isThread}
              {@const sent = row.members.filter(isOwn).length}
              <span class="thread-count" aria-label={t('messageList.conversationCount', { received: row.members.length - sent, sent })} data-tooltip={t('messageList.conversationCount', { received: row.members.length - sent, sent })}>
                <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 7L7 17M7 9v8h8" /></svg>{row.members.length - sent}
                <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 17L17 7M9 7h8v8" /></svg>{sent}
              </span>
              {#if unreadInThread > 0}<span class="thread-unread" data-tooltip={t('messageList.unreadInConversation', { count: unreadInThread })}>{unreadInThread}</span>{/if}
            {/if}
            {#if accts.length}<span class="account-name">{accts.map((a) => a.name).join(', ')}</span>{/if}
            {#if email.autoMoved?.startsWith('ai')}<span class="ai-mark" data-tooltip={t(email.autoMoved === 'ai_code' ? 'codeExpiry.movedTooltip' : 'rules.movedByAiRule')}>AI</span>{:else if email.autoMoved === 'rule'}<span class="rule-mark" data-tooltip={t('rules.movedByRule')} aria-label={t('rules.movedByRule')}>↳</span>{/if}
            <span class="email-date">{formatDate(email.date, clockNow())}</span>
            </span>
            {#if !isThread}<span class="cell-l3 email-preview">{email.preview}</span>{/if}
      </div>
      {/if}
    {/each}

    {#if visibleEmails.length === 0}
      <div class="empty-state">
        <svg width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="var(--text-tertiary)" stroke-width="1" stroke-linecap="round" stroke-linejoin="round">
          <rect x="2" y="4" width="20" height="16" rx="2" />
          <path d="M2 7l10 6 10-6" />
        </svg>
        <p>{filter === 'all' ? t('messageList.noMessages') : t('messageList.noMatch')}</p>
      </div>
    {/if}
  </div>
  {@render footer?.()}
</section>

<style>
  .ai-mark {
    display: inline-block;
    margin-right: 4px;
    padding: 0 3px;
    border-radius: 3px;
    font-size: 9px;
    font-weight: 600;
    line-height: 12px;
    color: var(--accent-text);
    border: 1px solid currentColor;
  }
  .rule-mark { margin-right: 4px; color: var(--text-tertiary); font-size: 11px; }
  .message-list {
    width: 30%;
    height: 100%;
    min-width: 350px;
    max-width: 550px;
    background: var(--bg-secondary);
    border-right: 1px solid var(--border-light);
    border-radius: 4px;
    display: flex;
    flex-direction: column;
    flex-shrink: 0;
    overflow: hidden;
  }

  /* ── Tab Bar ── */
  .tab-bar {
    display: flex;
    align-items: center;
    padding: 0 12px;
    margin-top: 0;
    border-bottom: 1px solid var(--border-light);
    gap: 0;
  }

  .tab {
    padding: 8px 16px;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-secondary);
    position: relative;
    margin-bottom: 6px;
    transition: color 0.12s;
    outline: none;
  }

  .tab:hover {
    color: var(--text-primary);
  }

  .tab.active {
    color: var(--text-primary);
    font-weight: 600;
  }

  .tab.active::after {
    content: '';
    position: absolute;
    bottom: -1px;
    left: 20px;
    right: 20px;
    height: 2px;
    background: var(--accent-text-active);
  }

  .tab-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    border-radius: 8px;
    background: var(--accent);
    color: var(--text-on-accent);
    font-size: 10px;
    font-weight: 700;
    margin-left: -14px;
    opacity: 0.6;
  }

  .tab-badge.active {
    opacity: 1;
  }

  .folder-title {
    padding: 8px 16px;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .tab-spacer {
    flex: 1;
  }

  /* ── Filter ── */
  .filter-wrapper {
    position: relative;
  }

  .filter-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border-radius: 4px;
    color: var(--text-secondary);
    transition: background 0.1s, color 0.1s;
  }

  .filter-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .filter-btn.filter-active {
    color: var(--accent-text);
  }

  .filter-menu {
    position: absolute;
    top: 100%;
    right: 0;
    margin-top: 4px;
    background: var(--bg-primary);
    border: 1px solid var(--border-light);
    border-radius: 6px;
    box-shadow: var(--shadow-md, 0 8px 32px rgba(0, 0, 0, 0.18));
    z-index: 100;
    min-width: 160px;
  }

  .filter-option {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 7px 10px;
    font-size: 12.5px;
    color: var(--text-primary);
    border-radius: 4px;
    text-align: left;
    transition: background 0.1s;
  }

  .filter-option:hover {
    background: var(--bg-hover);
  }

  .filter-option.active {
    color: var(--accent-text);
    font-weight: 600;
  }

  /* ── Email Items ── */
  .email-items {
    flex: 1;
    overflow-y: auto;
    padding: 4px 0;
  }

  /* One grid for every row: expand arrow | picture | text | right-edge column. */
  .email-items {
    --lead: 0px;
  }

  .email-items.threaded {
    --lead: 24px;
  }

  .email-item {
    display: grid;
    grid-template-columns: var(--lead) var(--avatar-col, 40px) minmax(0, 1fr) auto;
    grid-template-rows: auto auto auto;
    align-items: center;
    row-gap: 1px;
    width: 100%;
    padding: 9px 8px 9px 4px;
    text-align: left;
    border-radius: 0;
    transition: background 0.1s ease;
    position: relative;
    border-left: 4px solid transparent;
    border-bottom: 1px solid var(--border-light);
    min-height: 48px;
    cursor: pointer;
    user-select: none;
    /* Native off-screen rendering skip — keeps thousands-of-item lists snappy */
    content-visibility: auto;
    contain-intrinsic-size: auto 70px;
  }

  .thread-toggle {
    grid-column: 1;
    grid-row: 1 / 3;
  }

  .cell-avatar {
    grid-column: 2;
    grid-row: 1 / 3;
    align-self: start;
  }

  /* Room for the account bar, so it stands clear of the text. */
  .email-items:has(.account-line) {
    --avatar-col: 48px;
  }

  .account-line {
    grid-column: 2;
    grid-row: 1 / 3;
    justify-self: end;
    align-self: stretch;
    width: 3px;
    border-radius: 2px;
  }

  .account-name {
    max-width: 120px;
    margin-right: 6px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
    color: var(--text-secondary);
  }

  .cell-l1 { grid-column: 3; grid-row: 1; }
  .cell-l2 { grid-column: 3; grid-row: 2; }
  .cell-l3 { grid-column: 3 / 5; grid-row: 3; }

  .cell-r1,
  .cell-r2 {
    grid-column: 4;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 4px;
    padding-left: 8px;
    min-width: 0;
  }

  .cell-r1 { grid-row: 1; }
  .cell-r2 { grid-row: 2; }

  .email-item:focus {
    outline: none;
  }

  .email-item:hover {
    background: var(--bg-hover);
    border-left-color: var(--border-hover);
  }

  .email-item.selected,
  .email-item.checked {
    background: var(--bg-selected);
  }

  .email-items.active .email-item.selected {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }

  .email-item.selected:hover {
    border-left-color: var(--accent-text);
  }

  .email-item.selected:hover .sender-name {
    color: var(--text-secondary);
  }

  .email-items.active .email-item.selected,
  .email-items.active .email-item.selected:hover {
    border-left-color: var(--accent-text-active);
  }

  .email-item.unread:not(:hover) {
    border-left-color: var(--accent-text);
  }

  /* ── Avatar / Checkbox ── */
  .avatar-wrapper {
    position: relative;
    width: 32px;
    height: 32px;
    margin-top: 2px;
    cursor: pointer;
    outline: none;
  }

  .avatar-face {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 11px;
    font-weight: 600;
    color: white;
    overflow: hidden;
  }

  .avatar-wrapper:hover .avatar-face,
  .avatar-wrapper:has(input:checked) .avatar-face {
    visibility: hidden;
  }

  .avatar-check {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    opacity: 0;
    transition: opacity 0.1s;
    border-radius: 50%;
  }

  /* Shared outline-only checkbox style */
  .avatar-check input[type="checkbox"],
  .avatar-checkbox input[type="checkbox"],
  .select-all-check input[type="checkbox"] {
    -webkit-appearance: none;
    appearance: none;
    width: 16px;
    height: 16px;
    border: 1.5px solid var(--text-tertiary);
    border-radius: 3px;
    background: transparent;
    cursor: pointer;
    position: relative;
    transition: border-color 0.1s;
    flex-shrink: 0;
  }

  .avatar-check input[type="checkbox"]:hover,
  .avatar-checkbox input[type="checkbox"]:hover,
  .select-all-check input[type="checkbox"]:hover {
    border-color: var(--text-secondary);
  }

  .avatar-check input[type="checkbox"]:checked,
  .avatar-checkbox input[type="checkbox"]:checked,
  .select-all-check input[type="checkbox"]:checked {
    border-color: var(--text-secondary);
  }

  .avatar-check input[type="checkbox"]:checked::after,
  .avatar-checkbox input[type="checkbox"]:checked::after,
  .select-all-check input[type="checkbox"]:checked::after {
    content: '';
    position: absolute;
    left: 4px;
    top: 1px;
    width: 5px;
    height: 9px;
    border: solid var(--text-secondary);
    border-width: 0 2px 2px 0;
    transform: rotate(45deg);
  }

  .avatar-wrapper:hover .avatar-check,
  .avatar-wrapper .avatar-check:has(input:checked) {
    opacity: 1;
  }

  .avatar-checkbox {
    width: 32px;
    height: 32px;
    margin-top: 2px;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .avatar-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: 50%;
  }

  /* ── Select All (header) ── */
  .select-all-check {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 16px;
    cursor: pointer;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .check-count {
    white-space: nowrap;
  }

  /* ── Content ── */
  .sender-name {
    font-family: var(--font-heading, inherit);
    font-size: 13px;
    font-weight: 400;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .unread .sender-name {
    font-weight: 600;
  }

  .unread .email-subject, 
  .unread .email-date {
    color: var(--accent-text-active);
    font-weight: 600;
  }

  .draft-sender {
    display: flex;
    align-items: baseline;
    gap: 4px;
    min-width: 0;
  }

  .draft-tag {
    color: #c50f1f;
    font-weight: 600;
    font-size: 12px;
    flex-shrink: 0;
  }

  :global([data-theme="dark"]) .draft-tag {
    color: #f87171;
  }

  /* ── Hover Actions ── */
  .hover-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }

  .hover-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    color: var(--text-tertiary);
    opacity: 0;
    pointer-events: none;
    transition: background 0.1s, color 0.1s, opacity 0.1s;
  }

  .hover-btn.flag-arrow {
    width: 14px;
    margin-left: -4px;
  }

  .hover-btn.active {
    opacity: 1;
    pointer-events: auto;
    color: var(--accent-text-active);
  }

  .email-item:hover .hover-btn {
    opacity: 1;
    pointer-events: auto;
  }

  .hover-btn:hover {
    color: var(--text-primary);
  }

  .hover-btn.delete-btn:hover {
    color: #c50f1f;
  }

  :global([data-theme="dark"]) .hover-btn.delete-btn:hover {
    color: #f87171;
  }

  .email-subject {
    font-size: 12.5px;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .unread .email-subject {
    font-weight: 600;
  }

  .email-date {
    font-size: 11px;
    color: var(--text-tertiary);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .email-preview {
    font-size: 12px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* ── Indicators ── */

  .thread-toggle {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    align-self: center;
    border-radius: 4px;
    color: var(--text-primary);
  }

  .thread-toggle:hover {
    color: var(--accent-text-active);
  }

  .thread-toggle svg {
    transition: transform 0.12s;
  }

  .thread-toggle svg.open {
    transform: rotate(90deg);
  }

  .thread-count,
  .thread-unread {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
    font-size: 11px;
    padding: 0 5px;
    border-radius: 8px;
    color: var(--text-secondary);
    background: var(--bg-hover);
  }

  .thread-unread {
    color: var(--text-on-accent);
    background: var(--accent);
    font-weight: 700;
  }

  /* A message inside an opened conversation: indented one step, picture under the conversation's text. */
  .thread-child {
    grid-template-columns: calc(var(--lead) + var(--avatar-col, 40px)) 40px minmax(0, 1fr) auto;
    grid-template-rows: auto auto;
  }

  .thread-child .cell-avatar {
    margin-top: 2px;
  }

  .response-kind {
    display: inline-flex;
    flex-shrink: 0;
    width: 16px;
    justify-content: center;
    color: var(--text-secondary);
  }

  .folder-chip {
    max-width: 110px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 10.5px;
    line-height: 15px;
    padding: 0 6px;
    border-radius: 8px;
    border: 1px solid var(--border-light);
    background: var(--bg-hover);
    color: var(--text-secondary);
  }

  .filter-heading {
    padding: 7px 10px 3px;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    border-top: 1px solid var(--border-light);
  }

  .indicator-icon {
    color: var(--text-tertiary);
  }

  .star-mark {
    display: inline-flex;
    color: var(--accent-text-active);
  }

  .reminder-mark {
    display: inline-flex;
    color: var(--text-secondary);
  }

  .reminder-mark.due {
    color: #d13438;
  }

  .date-section {
    padding: 10px 12px 4px;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  /* ── Empty State ── */
  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 48px 24px;
    color: var(--text-tertiary);
    font-size: 13px;
  }
</style>
