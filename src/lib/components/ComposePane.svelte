<script lang="ts">
  import type { Email, ComposeMode, Contact, ComposeDraft, RecipientSuggestion } from '$lib/types';
  import { contactColour } from '$lib/contactColour';
  import { isLikelyEmail } from '$lib/utils';
  import { open } from '@tauri-apps/plugin-dialog';
  import { invoke } from '@tauri-apps/api/core';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { isOverCompose } from '$lib/composeDrop';
  import { getContactLists } from '$lib/data/dataService';
  import { untrack } from 'svelte';
  import { t } from '$lib/i18n/index.svelte';
  import { restoreRemoteImages, sanitizeComposeHtml } from '$lib/sanitizeHtml';
  import { replyRecipient, replySubject, buildQuotedBody, signatureBlock as sharedSignatureBlock } from '$lib/replyBody';
  import RichEditor from './RichEditor.svelte';
  import Select from './Select.svelte';
  import { stripReplyPrefixes } from '$lib/threading';

  interface Attachment {
    name: string;
    path: string;
    size: number;
  }

  interface Props {
    mode: ComposeMode;
    replyTo?: Email | null;
    draft?: ComposeDraft | null;
    accountId?: string;
    signature?: string;
    onDraftChange?: (draft: ComposeDraft) => void;
    onSend: (draft: { to: string; cc: string; bcc: string; subject: string; body: string; attachments: Attachment[] }) => void;
    /** True when editing a draft that already exists in the Drafts folder —
     * discard then only reverts the edits, so the confirm wording changes. */
    isSavedDraft?: boolean;
    /** Focus the composer on mount. Selection-driven opens (arrowing through
     * the Drafts folder) pass false so the message list keeps its focus. */
    autoFocus?: boolean;
    onDiscard: () => void;
    /** Deletes a saved draft; Escape still only discards the edits. */
    onDelete?: () => void;
    onSaveDraft: () => void;
    /** Show the AI Draft button — AI is on and this is a reply to a known email.
     * The generated text arrives later through `insertAiDraft`. */
    aiDraftEnabled?: boolean;
    aiDraftLoading?: boolean;
    onAiDraft?: () => void;
    /** Lowercased addresses and aliases of the account the message reached. */
    ownAddresses?: string[];
    /** The accounts the message can be sent from; the field shows with two or more. */
    fromAccounts?: { id: string; email: string }[];
    fromAccountId?: string;
    onChangeFrom?: (accountId: string) => void;
  }

  let { ownAddresses = [], mode, replyTo = null, draft = null, accountId = '', signature = '', onDraftChange, onSend, onDiscard, onDelete, onSaveDraft, isSavedDraft = false, autoFocus = true, aiDraftEnabled = false, aiDraftLoading = false, onAiDraft, fromAccounts = [], fromAccountId = '', onChangeFrom }: Props = $props();

  // Pre-fill fields based on compose mode
  let toField = $state('');
  let ccField = $state('');
  let subjectField = $state('');
  let bodyHtml = $state('');
  let showCc = $state(false);
  let showBcc = $state(false);
  let bccField = $state('');
  let editor: RichEditor | undefined = $state();
  const editorEl = () => editor?.element();
  let attachments = $state<Attachment[]>([]);
  let composePaneEl: HTMLElement | undefined = $state();
  let toInputEl: HTMLInputElement | undefined = $state();
  let ccInputEl: HTMLInputElement | undefined = $state();
  let bccInputEl: HTMLInputElement | undefined = $state();
  let subjectInputEl: HTMLInputElement | undefined = $state();
  let sendBtnEl: HTMLButtonElement | undefined = $state();
  let discardBtnEl: HTMLButtonElement | undefined = $state();
  let showDiscardConfirm = $state(false);
  let discardCancelBtnEl: HTMLButtonElement | undefined = $state();
  let discardConfirmBtnEl: HTMLButtonElement | undefined = $state();

  // Track whether content has been modified from initial state
  let initialSnapshot = '';
  let isDirty = $derived.by(() => {
    const current = `${toField}|${ccField}|${bccField}|${subjectField}|${bodyHtml}|${attachments.length}`;
    return current !== initialSnapshot;
  });


  // ── Recipient chip + autocomplete state ──
  interface RecipientChip {
    name: string;
    email: string;
    display: string; // "Name <email>" or just "email"
  }

  let toChips = $state<RecipientChip[]>([]);
  let ccChips = $state<RecipientChip[]>([]);
  let bccChips = $state<RecipientChip[]>([]);
  let toInput = $state('');
  let ccInput = $state('');
  let bccInput = $state('');
  let suggestions = $state<RecipientSuggestion[]>([]);
  let activeField = $state<'to' | 'cc' | 'bcc' | null>(null);
  let highlightedIdx = $state(-1);
  let suggestionsEl: HTMLDivElement | undefined = $state();
  let searchTimer: ReturnType<typeof setTimeout> | undefined;

  /** Parse "Name <email>" or bare "email" into a chip */
  function parseRecipient(raw: string): RecipientChip | null {
    const s = raw.trim();
    if (!s) return null;
    const match = s.match(/^(.+?)\s*<([^>]+)>$/);
    if (match) {
      return { name: match[1].trim(), email: match[2].trim(), display: s };
    }
    // Bare email
    if (s.includes('@')) {
      return { name: '', email: s, display: s };
    }
    // Treat as email anyway (user might be typing a local address)
    return { name: '', email: s, display: s };
  }

  /** Parse a semicolon-separated string into chips.
   *  We split on semicolons first, then only split on commas for segments
   *  that don't look like "Name <email>" (to preserve "Last, First <email>"). */
  function parseRecipientString(str: string): RecipientChip[] {
    // First split on semicolons (our canonical separator from chipsToString)
    const semiParts = str.split(';');
    const parts: string[] = [];
    for (const seg of semiParts) {
      // If the segment contains angle brackets, it's a "Name <email>" — keep it whole
      if (seg.includes('<') && seg.includes('>')) {
        parts.push(seg);
      } else {
        // Safe to split on commas for bare emails like "a@b.com, c@d.com"
        parts.push(...seg.split(','));
      }
    }
    return parts.map(parseRecipient).filter((c): c is RecipientChip => c !== null);
  }

  /** Serialize chips back to the semicolon-separated string for draft storage */
  function chipsToString(chips: RecipientChip[]): string {
    return chips.map((c) => c.display).join('; ');
  }

  // Keep toField/ccField/bccField in sync with chips (for draft persistence)
  $effect(() => { toField = chipsToString(toChips); });
  $effect(() => { ccField = chipsToString(ccChips); });
  $effect(() => { bccField = chipsToString(bccChips); });

  function commitInput(field: 'to' | 'cc' | 'bcc') {
    const input = field === 'to' ? toInput : field === 'cc' ? ccInput : bccInput;
    const chip = parseRecipient(input);
    if (chip) {
      if (field === 'to') { toChips = [...toChips, chip]; toInput = ''; }
      else if (field === 'cc') { ccChips = [...ccChips, chip]; ccInput = ''; }
      else { bccChips = [...bccChips, chip]; bccInput = ''; }
    }
    suggestions = [];
    highlightedIdx = -1;
  }

  function removeChip(field: 'to' | 'cc' | 'bcc', idx: number) {
    if (field === 'to') toChips = toChips.filter((_, i) => i !== idx);
    else if (field === 'cc') ccChips = ccChips.filter((_, i) => i !== idx);
    else bccChips = bccChips.filter((_, i) => i !== idx);
  }

  async function selectSuggestion(s: RecipientSuggestion) {
    if (s.source === 'list' && s.listId) {
      // Expand list members into individual chips
      const lists = await getContactLists(accountId);
      const list = lists.find(l => l.id === s.listId);
      if (list) {
        const existingEmails = new Set(
          (activeField === 'to' ? toChips : activeField === 'cc' ? ccChips : bccChips)
            .map(c => c.email.toLowerCase())
        );
        const newChips: RecipientChip[] = list.members
          .filter(m => !existingEmails.has(m.email.toLowerCase()))
          .map(m => ({
            name: m.name,
            email: m.email,
            display: m.name ? `${m.name} <${m.email}>` : m.email,
          }));
        if (activeField === 'to') { toChips = [...toChips, ...newChips]; toInput = ''; }
        else if (activeField === 'cc') { ccChips = [...ccChips, ...newChips]; ccInput = ''; }
        else if (activeField === 'bcc') { bccChips = [...bccChips, ...newChips]; bccInput = ''; }
      }
    } else {
      const chip: RecipientChip = {
        name: s.name,
        email: s.email,
        display: s.name ? `${s.name} <${s.email}>` : s.email,
      };
      if (activeField === 'to') { toChips = [...toChips, chip]; toInput = ''; }
      else if (activeField === 'cc') { ccChips = [...ccChips, chip]; ccInput = ''; }
      else if (activeField === 'bcc') { bccChips = [...bccChips, chip]; bccInput = ''; }
    }
    suggestions = [];
    highlightedIdx = -1;
  }

  async function searchRecipients(query: string) {
    if (query.trim().length < 1) { suggestions = []; return; }
    try {
      suggestions = await invoke<RecipientSuggestion[]>('search_recipients', { query: query.trim(), accountId });
      highlightedIdx = -1;
    } catch { suggestions = []; }
  }

  function handleRecipientInput(field: 'to' | 'cc' | 'bcc', value: string) {
    if (field === 'to') toInput = value;
    else if (field === 'cc') ccInput = value;
    else bccInput = value;
    activeField = field;
    // Debounce search
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => searchRecipients(value), 150);
  }

  function handleRecipientKeydown(field: 'to' | 'cc' | 'bcc', e: KeyboardEvent) {
    const input = field === 'to' ? toInput : field === 'cc' ? ccInput : bccInput;

    if (e.key === 'ArrowDown' && suggestions.length > 0) {
      e.preventDefault();
      highlightedIdx = Math.min(highlightedIdx + 1, suggestions.length - 1);
      return;
    }
    if (e.key === 'ArrowUp' && suggestions.length > 0) {
      e.preventDefault();
      highlightedIdx = Math.max(highlightedIdx - 1, 0);
      return;
    }
    if (e.key === 'Enter') {
      e.preventDefault();
      if (highlightedIdx >= 0 && highlightedIdx < suggestions.length) {
        selectSuggestion(suggestions[highlightedIdx]);
      } else {
        commitInput(field);
      }
      return;
    }
    if (e.key === ';' || e.key === ',') {
      e.preventDefault();
      commitInput(field);
      return;
    }
    if (e.key === 'Tab' && input.trim()) {
      e.preventDefault();
      if (highlightedIdx >= 0 && highlightedIdx < suggestions.length) {
        selectSuggestion(suggestions[highlightedIdx]);
      } else {
        commitInput(field);
      }
      return;
    }
    if (e.key === 'Backspace' && !input) {
      const chips = field === 'to' ? toChips : field === 'cc' ? ccChips : bccChips;
      if (chips.length > 0) removeChip(field, chips.length - 1);
      return;
    }
    if (e.key === 'Escape') {
      suggestions = [];
      highlightedIdx = -1;
    }
  }

  function handleRecipientBlur(field: 'to' | 'cc' | 'bcc') {
    // Delay to allow click on suggestion to fire first
    setTimeout(() => {
      const input = field === 'to' ? toInput : field === 'cc' ? ccInput : bccInput;
      if (input.trim()) commitInput(field);
      if (activeField === field) { suggestions = []; activeField = null; }
    }, 200);
  }

  // Initialize fields: restore from saved draft, or build from mode + replyTo
  let initialized = false;
  $effect(() => {
    if (initialized) return;
    initialized = true;

    if (draft) {
      // Restore from saved draft
      toChips = parseRecipientString(draft.to);
      ccChips = parseRecipientString(draft.cc);
      bccChips = parseRecipientString(draft.bcc);
      subjectField = draft.subject;
      // Drafts can come from the server or a generator, so they never reach
      // the editor raw; their remote images stay inert until the mail is sent.
      bodyHtml = sanitizeComposeHtml(draft.body);
      showCc = draft.showCc;
      showBcc = draft.showBcc;
      attachments = [...draft.attachments];
    } else {
      // Build fresh from compose mode
      attachments = [];
      const sig = signatureBlock();
      if (mode === 'new') {
        toChips = [];
        ccChips = [];
        subjectField = '';
        bodyHtml = `<br>${sig}`;
      } else if (mode === 'reply' && replyTo) {
        toChips = [replyRecipient(replyTo)];
        ccChips = [];
        subjectField = replySubject(replyTo);
        bodyHtml = `<br>${sig}${buildQuotedBody(replyTo)}`;
      } else if (mode === 'replyAll' && replyTo) {
        // The receiving account's own addresses never go back to it.
        const isOwn = (address: string) => ownAddresses.includes(address.toLowerCase());
        const chip = (c: Contact): RecipientChip => ({ name: c.name, email: c.email, display: c.name ? `${c.name} <${c.email}>` : c.email });
        const sender = replyRecipient(replyTo);
        toChips = isOwn(sender.email) ? replyTo.to.filter((c) => !isOwn(c.email)).map(chip) : [sender];
        const seen = new Set(toChips.map((c) => c.email.toLowerCase()));
        ccChips = [...(isOwn(sender.email) ? [] : replyTo.to), ...(replyTo.cc ?? [])]
          .filter((c) => !isOwn(c.email) && !seen.has(c.email.toLowerCase()) && !!seen.add(c.email.toLowerCase()))
          .map(chip);
        if (ccChips.length > 0) showCc = true;
        subjectField = replySubject(replyTo);
        bodyHtml = `<br>${sig}${buildQuotedBody(replyTo)}`;
      } else if (mode === 'forward' && replyTo) {
        toChips = [];
        ccChips = [];
        subjectField = `Fwd: ${stripReplyPrefixes(replyTo.subject.replace(/^Fwd: /i, ''))}`;
        bodyHtml = `<br>${sig}${buildQuotedBody(replyTo)}`;
      }
    }
  });

  // Capture initial snapshot for dirty detection (runs after init effect populates derived fields)
  let snapshotCaptured = false;
  $effect(() => {
    // Access reactive fields to track them — we want this to run after init
    const snap = `${toField}|${ccField}|${bccField}|${subjectField}|${bodyHtml}|${attachments.length}`;
    if (initialized && !snapshotCaptured) {
      snapshotCaptured = true;
      initialSnapshot = snap;
    }
  });

  // Sync draft state up to parent whenever fields change
  $effect(() => {
    // Access all reactive fields to track them
    const d: ComposeDraft = {
      to: toField,
      cc: ccField,
      bcc: bccField,
      subject: subjectField,
      // The saved draft keeps the images as they will be sent; only the editor shows them inert.
      body: restoreRemoteImages(bodyHtml),
      showCc,
      showBcc,
      attachments: [...attachments],
    };
    // untrack prevents parent reactive reads (emails, activeDraftId) from
    // becoming dependencies of this effect, which would cause an infinite loop
    untrack(() => onDraftChange?.(d));
  });

  const signatureBlock = () => sharedSignatureBlock(signature);

  let sendError = $state('');
  /** Send, with any address still typed in To, Cc or Bcc taken as a recipient first. */
  export function handleSend() {
    if (toInput.trim()) commitInput('to');
    if (ccInput.trim()) commitInput('cc');
    if (bccInput.trim()) commitInput('bcc');
    const allChips = [...toChips, ...ccChips, ...bccChips];
    if (allChips.some(c => !isLikelyEmail(c.email))) {
      sendError = t('compose.invalidRecipients');
      return;
    }
    sendError = '';
    onSend({ to: chipsToString(toChips), cc: chipsToString(ccChips), bcc: chipsToString(bccChips), subject: subjectField, body: restoreRemoteImages(bodyHtml), attachments });
  }

  async function openFilePicker() {
    try {
      const selected = await open({
        multiple: true,
        title: t('compose.attachFiles'),
      });
      if (selected) addAttachments(Array.isArray(selected) ? selected : [selected]);
    } catch (e) {
      console.error('File picker error:', e);
    }
  }

  function addAttachments(paths: string[]) {
    for (const filePath of paths) {
      if (!filePath) continue;
      const name = filePath.split(/[\\/]/).pop() ?? filePath;
      // Avoid duplicates by path
      if (!attachments.some((a) => a.path === filePath)) {
        attachments.push({ name, path: filePath, size: 0 });
      }
    }
  }

  // Files dragged from Explorer onto the compose pane become attachments.
  $effect(() => {
    if (!('__TAURI_INTERNALS__' in window)) return;
    let unlisten: (() => void) | undefined;
    let gone = false;
    getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type !== 'drop' || !isOverCompose(e.payload.position)) return;
      addAttachments(e.payload.paths);
    }).then((u) => { if (gone) u(); else unlisten = u; }).catch(() => {});
    return () => { gone = true; unlisten?.(); };
  });

  function removeAttachment(path: string) {
    attachments = attachments.filter((a) => a.path !== path);
  }

  /** Expose focus method so parent can direct focus into the compose pane */
  export function focus() {
    editor?.focus();
  }

  /** Put an AI-generated reply at the top of the body, above the signature and
   *  the quoted original. What the user typed there is kept, below the draft;
   *  a blank typing area (the initial `<br>`) is replaced outright. Parsed
   *  through a <template> rather than Range.createContextualFragment, which
   *  would run any <script> in the model's output on insertion. */
  export function insertAiDraft(html: string) {
    const editorEl = editor?.element();
    if (!editorEl) return;
    const tail = Array.from(editorEl.childNodes).find(
      (n) => n instanceof HTMLElement && (n.classList.contains('signature-block') || n.classList.contains('quote-block')),
    );
    const head = document.createRange();
    head.setStart(editorEl, 0);
    if (tail) head.setEndBefore(tail); else head.setEnd(editorEl, editorEl.childNodes.length);
    if (head.toString().trim() === '') {
      head.deleteContents();
      // With no signature the cleared range held the quote's `<br><br>`
      // spacer too — put it back so the draft doesn't butt against the quote.
      if (tail instanceof HTMLElement && tail.classList.contains('quote-block')) html += '<br><br>';
    }
    const tpl = document.createElement('template');
    tpl.innerHTML = sanitizeComposeHtml(html);
    head.collapse(true);
    head.insertNode(tpl.content);
    bodyHtml = editorEl.innerHTML;
    editorEl.focus();
  }

  function getModeLabel(): string {
    switch (mode) {
      case 'new': return t('compose.newMessage');
      case 'reply': return t('compose.reply');
      case 'replyAll': return t('compose.replyAll');
      case 'forward': return t('compose.forward');
    }
  }

  // Auto-focus when the compose pane mounts: body for reply/forward (To is pre-filled), To for new
  $effect(() => {
    if (!autoFocus) return;
    if (mode === 'new' || mode === 'forward') {
      if (toInputEl) requestAnimationFrame(() => toInputEl?.focus());
    } else {
      if (editor) requestAnimationFrame(() => editor?.focus());
    }
  });

  /** Get ordered list of tabbable elements within the compose pane */
  function getTabbableElements(): HTMLElement[] {
    const els: HTMLElement[] = [];
    if (toInputEl) els.push(toInputEl);
    if (showCc && ccInputEl) els.push(ccInputEl);
    if (showBcc && bccInputEl) els.push(bccInputEl);
    if (subjectInputEl) els.push(subjectInputEl);
    const body = editorEl();
    if (body) els.push(body);
    if (sendBtnEl) els.push(sendBtnEl);
    if (discardBtnEl) els.push(discardBtnEl);
    return els;
  }

  function requestDiscard() {
    if (isDirty) {
      showDiscardConfirm = true;
      requestAnimationFrame(() => discardCancelBtnEl?.focus());
    } else {
      onDiscard();
    }
  }

  function confirmDiscard() {
    showDiscardConfirm = false;
    onDiscard();
  }

  function cancelDiscard() {
    editor?.focus();
    showDiscardConfirm = false;
  }

  function handleComposeKeydown(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;

    // ── Ctrl+Shift+S: Send ──
    if (mod && e.shiftKey && e.key === 'S') {
      e.preventDefault();
      handleSend();
      return;
    }

    // ── Ctrl+S: Save draft and close ──
    if (mod && e.key === 's') {
      e.preventDefault();
      onSaveDraft();
      return;
    }

    // ── Escape: Discard (with confirmation if dirty) ──
    if (e.key === 'Escape') {
      e.preventDefault();
      requestDiscard();
      return;
    }

    // ── Alt+C: toggle Cc, Alt+B: toggle Bcc ──
    if (e.altKey && !mod && e.key === 'c') {
      e.preventDefault();
      if (showCc && (ccChips.length > 0 || ccInput.trim())) return; // don't hide if has values
      showCc = !showCc;
      if (showCc) requestAnimationFrame(() => ccInputEl?.focus());
      return;
    }
    if (e.altKey && !mod && e.key === 'b') {
      e.preventDefault();
      if (showBcc && (bccChips.length > 0 || bccInput.trim())) return; // don't hide if has values
      showBcc = !showBcc;
      if (showBcc) requestAnimationFrame(() => bccInputEl?.focus());
      return;
    }

    // ── Tab trap ──
    if (e.key !== 'Tab') return;

    // If a child handler already handled Tab (e.g. committing a recipient chip), don't also move focus
    if (e.defaultPrevented) return;

    e.preventDefault();
    const els = getTabbableElements();
    if (els.length === 0) return;

    const active = document.activeElement as HTMLElement;
    let idx = els.indexOf(active);

    if (e.shiftKey) {
      idx = idx <= 0 ? els.length - 1 : idx - 1;
    } else {
      idx = idx >= els.length - 1 ? 0 : idx + 1;
    }

    els[idx].focus();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="compose-pane" aria-label={getModeLabel()} bind:this={composePaneEl} onkeydown={handleComposeKeydown}>
  <!-- Compose Header -->
  <div class="compose-header">
    <h2 class="compose-title">{getModeLabel()}</h2>
    <div class="compose-header-actions">
      {#if aiDraftEnabled}
        <button class="compose-ai-btn" onclick={() => onAiDraft?.()} disabled={aiDraftLoading} data-tooltip={t('commandBar.aiDraft')} data-tooltip-position="bottom">
          <svg width="16" height="16" viewBox="0 0 24 24"><path fill="currentColor" d="M9.5 3.25a.75.75 0 0 1 .71.51l1.06 3.14a4 4 0 0 0 2.5 2.5l3.14 1.06a.75.75 0 0 1 0 1.42l-3.14 1.06a4 4 0 0 0-2.5 2.5l-1.06 3.14a.75.75 0 0 1-1.42 0l-1.06-3.14a4 4 0 0 0-2.5-2.5L1.59 11.88a.75.75 0 0 1 0-1.42l3.14-1.06a4 4 0 0 0 2.5-2.5L8.29 3.76a.75.75 0 0 1 .71-.51m8 10.5a.75.75 0 0 1 .71.51l.49 1.45a2 2 0 0 0 1.24 1.24l1.45.49a.75.75 0 0 1 0 1.42l-1.45.49a2 2 0 0 0-1.24 1.24l-.49 1.45a.75.75 0 0 1-1.42 0l-.49-1.45a2 2 0 0 0-1.24-1.24l-1.45-.49a.75.75 0 0 1 0-1.42l1.45-.49a2 2 0 0 0 1.24-1.24l.49-1.45a.75.75 0 0 1 .71-.51"/></svg>
          <span>{t('compose.aiDraft')}</span>
        </button>
      {/if}
      <button class="compose-header-btn" onclick={onSaveDraft} data-tooltip={t('compose.saveDraftShortcut')} data-tooltip-position="bottom" aria-label={t('compose.saveDraft')}>
        <svg width="18" height="18" viewBox="0 0 16 16">
          <path fill="currentColor" d="M4 3a1 1 0 0 0-1 1v8a1 1 0 0 0 1 1V9.5A1.5 1.5 0 0 1 5.5 8h5A1.5 1.5 0 0 1 12 9.5V13a1 1 0 0 0 1-1V5.621a1 1 0 0 0-.293-.707l-1.621-1.621A1 1 0 0 0 10.379 3H10v1.5A1.5 1.5 0 0 1 8.5 6h-2A1.5 1.5 0 0 1 5 4.5V3zm2 0v1.5a.5.5 0 0 0 .5.5h2a.5.5 0 0 0 .5-.5V3zm5 10V9.5a.5.5 0 0 0-.5-.5h-5a.5.5 0 0 0-.5.5V13zM2 4a2 2 0 0 1 2-2h6.379a2 2 0 0 1 1.414.586l1.621 1.621A2 2 0 0 1 14 5.621V12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2z"/>
        </svg>
      </button>
      <button class="compose-header-btn" onclick={isSavedDraft && onDelete ? onDelete : requestDiscard} data-tooltip={t(isSavedDraft && onDelete ? 'common.delete' : 'compose.discardShortcut')} data-tooltip-position="bottom" aria-label={t(isSavedDraft && onDelete ? 'common.delete' : 'compose.discard')}>
        <svg width="18" height="18" viewBox="0 0 24 24">
          <path fill="currentColor" d="M10 5h4a2 2 0 1 0-4 0M8.5 5a3.5 3.5 0 1 1 7 0h5.75a.75.75 0 0 1 0 1.5h-1.32l-1.17 12.111A3.75 3.75 0 0 1 15.026 22H8.974a3.75 3.75 0 0 1-3.733-3.389L4.07 6.5H2.75a.75.75 0 0 1 0-1.5zm2 4.75a.75.75 0 0 0-1.5 0v7.5a.75.75 0 0 0 1.5 0zM14.25 9a.75.75 0 0 1 .75.75v7.5a.75.75 0 0 1-1.5 0v-7.5a.75.75 0 0 1 .75-.75m-7.516 9.467a2.25 2.25 0 0 0 2.24 2.033h6.052a2.25 2.25 0 0 0 2.24-2.033L18.424 6.5H5.576z"/>
        </svg>
      </button>
    </div>
  </div>

  <!-- Address Fields -->
  <div class="compose-fields">
    {#if fromAccounts.length > 1}
      <div class="field-row">
        <span class="field-label">{t('readingPane.from')}</span>
        <div class="from-field">
          <Select value={fromAccountId} ariaLabel={t('readingPane.from')} onchange={(v) => onChangeFrom?.(v as string)}
            options={fromAccounts.map((a) => ({ value: a.id, label: a.email }))} />
        </div>
      </div>
    {/if}
    <div class="field-row">
      <label class="field-label" for="compose-to">{t('compose.to')}</label>
      <div class="chip-field">
        {#each toChips as chip, i}
          <span class="recipient-chip" class:invalid={!isLikelyEmail(chip.email)} data-tooltip={isLikelyEmail(chip.email) ? chip.display : `${chip.display} — ${t('compose.invalidEmail')}`}>
            <span class="chip-text">{chip.name || chip.email}</span>
            <button class="chip-remove" onclick={() => removeChip('to', i)} aria-label={t('common.remove')}>
              <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                <line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/>
              </svg>
            </button>
          </span>
        {/each}
        <input autocomplete="off"
          id="compose-to"
          class="chip-input"
          type="text"
          placeholder={toChips.length === 0 ? t('compose.recipients') : ''}
          value={toInput}
          oninput={(e) => handleRecipientInput('to', (e.target as HTMLInputElement).value)}
          onkeydown={(e) => handleRecipientKeydown('to', e)}
          onfocus={() => { activeField = 'to'; if (toInput.trim()) searchRecipients(toInput); }}
          onblur={() => handleRecipientBlur('to')}
          bind:this={toInputEl}
        />
      </div>
      <div class="field-extras">
        {#if !showCc}
          <button class="field-toggle" onclick={() => (showCc = true)}>{t('compose.cc')}</button>
        {/if}
        {#if !showBcc}
          <button class="field-toggle" onclick={() => (showBcc = true)}>{t('compose.bcc')}</button>
        {/if}
      </div>
    </div>

    {#if showCc}
      <div class="field-row">
        <label class="field-label" for="compose-cc">{t('compose.cc')}</label>
        <div class="chip-field">
          {#each ccChips as chip, i}
            <span class="recipient-chip" class:invalid={!isLikelyEmail(chip.email)} data-tooltip={isLikelyEmail(chip.email) ? chip.display : `${chip.display} — ${t('compose.invalidEmail')}`}>
              <span class="chip-text">{chip.name || chip.email}</span>
              <button class="chip-remove" onclick={() => removeChip('cc', i)} aria-label={t('common.remove')}>
                <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                  <line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/>
                </svg>
              </button>
            </span>
          {/each}
          <input autocomplete="off"
            id="compose-cc"
            class="chip-input"
            type="text"
            placeholder={ccChips.length === 0 ? t('compose.ccRecipients') : ''}
            value={ccInput}
            oninput={(e) => handleRecipientInput('cc', (e.target as HTMLInputElement).value)}
            onkeydown={(e) => handleRecipientKeydown('cc', e)}
            onfocus={() => { activeField = 'cc'; if (ccInput.trim()) searchRecipients(ccInput); }}
            onblur={() => handleRecipientBlur('cc')}
            bind:this={ccInputEl}
          />
        </div>
      </div>
    {/if}

    {#if showBcc}
      <div class="field-row">
        <label class="field-label" for="compose-bcc">{t('compose.bcc')}</label>
        <div class="chip-field">
          {#each bccChips as chip, i}
            <span class="recipient-chip" class:invalid={!isLikelyEmail(chip.email)} data-tooltip={isLikelyEmail(chip.email) ? chip.display : `${chip.display} — ${t('compose.invalidEmail')}`}>
              <span class="chip-text">{chip.name || chip.email}</span>
              <button class="chip-remove" onclick={() => removeChip('bcc', i)} aria-label={t('common.remove')}>
                <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                  <line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/>
                </svg>
              </button>
            </span>
          {/each}
          <input autocomplete="off"
            id="compose-bcc"
            class="chip-input"
            type="text"
            placeholder={bccChips.length === 0 ? t('compose.bccRecipients') : ''}
            value={bccInput}
            oninput={(e) => handleRecipientInput('bcc', (e.target as HTMLInputElement).value)}
            onkeydown={(e) => handleRecipientKeydown('bcc', e)}
            onfocus={() => { activeField = 'bcc'; if (bccInput.trim()) searchRecipients(bccInput); }}
            onblur={() => handleRecipientBlur('bcc')}
            bind:this={bccInputEl}
          />
        </div>
      </div>
    {/if}

    <!-- Autocomplete dropdown -->
    {#if suggestions.length > 0 && activeField}
      <div class="suggestions-dropdown" bind:this={suggestionsEl}>
        {#each suggestions as s, i}
          <button
            class="suggestion-item"
            class:highlighted={i === highlightedIdx}
            onmousedown={(e) => { e.preventDefault(); selectSuggestion(s); }}
            onmouseenter={() => (highlightedIdx = i)}
          >
            <span class="suggestion-avatar" style="background-color: {s.source === 'list' ? s.color : contactColour(s.email)}">
              {#if s.source === 'list'}
                <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M23 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/>
                </svg>
              {:else if s.photoUrl}
                <img class="suggestion-avatar-img" src={s.photoUrl} alt="" />
              {:else}
                {s.initials}
              {/if}
            </span>
            <div class="suggestion-info">
              <span class="suggestion-name">
                {s.name || s.email}
                {#if s.isFavorite}
                  <svg class="suggestion-star" width="12" height="12" viewBox="0 0 24 24" fill="var(--warning, #e8a517)" stroke="none"><path d="M12 2l3.09 6.26L22 9.27l-5 4.87 1.18 6.88L12 17.77l-6.18 3.25L7 14.14 2 9.27l6.91-1.01z"/></svg>
                {/if}
              </span>
              {#if s.source === 'list'}
                <span class="suggestion-email">{s.email}</span>
              {:else if s.name}
                <span class="suggestion-email">{s.email}</span>
              {/if}
            </div>
            <span class="suggestion-source">{s.source === 'list' ? t('compose.sourceList') : s.source === 'contact' ? t('compose.sourceContact') : t('compose.sourceSender')}</span>
          </button>
        {/each}
      </div>
    {/if}

    <div class="field-row">
      <label class="field-label" for="compose-subject">{t('compose.subject')}</label>
      <input autocomplete="off"
        id="compose-subject"
        class="field-input"
        type="text"
        placeholder={t('compose.addSubject')}
        bind:value={subjectField}
        bind:this={subjectInputEl}
      />
    </div>
  </div>

  <!-- Attachments, shown between the formatting toolbar and the body -->
  {#snippet attachmentsBar()}
    {#if attachments.length > 0}
      <div class="attachments-bar">
        {#each attachments as att (att.path)}
          <div class="attachment-chip">
            <svg class="attachment-chip-icon" width="14" height="14" viewBox="0 0 16 16">
              <path fill="currentColor" d="M2.283 7.975a.5.5 0 0 0 .854.354l4.595-4.597a2.5 2.5 0 1 1 3.536 3.536l-5.303 5.303a1 1 0 0 1-1.414-1.414l5.303-5.303a.5.5 0 0 0-.708-.708L3.843 10.45a2 2 0 1 0 2.828 2.828l5.303-5.303a3.5 3.5 0 1 0-4.95-4.95L2.43 7.621a.5.5 0 0 0-.146.354"/>
            </svg>
            <span class="attachment-chip-name" data-tooltip={att.path}>{att.name}</span>
            <button class="attachment-chip-remove" onclick={() => removeAttachment(att.path)} aria-label={t('compose.removeAttachment', { name: att.name })}>
              <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round">
                <line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/>
              </svg>
            </button>
          </div>
        {/each}
      </div>
    {/if}
  {/snippet}

  {#snippet attachButton()}
    <button class="toolbar-btn" data-tooltip={t('compose.attachFile')} data-tooltip-position="bottom" aria-label={t('compose.attachFile')} onclick={openFilePicker}>
      <svg width="16" height="16" viewBox="0 0 16 16">
        <path fill="currentColor" d="M2.283 7.975a.5.5 0 0 0 .854.354l4.595-4.597a2.5 2.5 0 1 1 3.536 3.536l-5.303 5.303a1 1 0 0 1-1.414-1.414l5.303-5.303a.5.5 0 0 0-.708-.708L3.843 10.45a2 2 0 1 0 2.828 2.828l5.303-5.303a3.5 3.5 0 1 0-4.95-4.95L2.43 7.621a.5.5 0 0 0-.146.354"/>
      </svg>
    </button>
  {/snippet}

  <!-- Formatting toolbar and body: the editor shared with the reply box -->
  <RichEditor bind:this={editor} bind:html={bodyHtml} variant="full" toolbarExtra={attachButton} between={attachmentsBar} />

  <!-- Footer Actions -->
  <div class="compose-footer">
    {#if sendError}
      <span class="send-error" role="alert">{sendError}</span>
    {/if}
    <button class="send-btn" data-tooltip={t('compose.sendShortcut')} data-tooltip-position="top" onclick={handleSend} bind:this={sendBtnEl}>
      <svg width="14" height="14" viewBox="0 0 24 24">
        <path fill="currentColor" d="M5.694 12L2.299 3.272a.75.75 0 0 1 .942-.982l.093.039l18 9a.75.75 0 0 1 .097 1.284l-.097.058l-18 9c-.583.291-1.217-.245-1.065-.848l.03-.095zL2.299 3.272zM4.402 4.54l2.61 6.71h6.627a.75.75 0 0 1 .743.648l.007.102a.75.75 0 0 1-.649.743l-.101.007H7.01l-2.609 6.71L19.322 12z"/>
      </svg>
      {t('compose.send')}
    </button>
  </div>

  <!-- Discard Confirmation Dialog -->
  {#if showDiscardConfirm}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="discard-overlay" onmousedown={cancelDiscard} role="presentation"></div>
    <div class="discard-dialog" role="alertdialog" tabindex="-1" aria-labelledby="discard-dialog-title" onkeydown={(e) => {
      e.stopPropagation();
      if (e.key === 'Tab' || e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
        e.preventDefault();
        const btns = [discardConfirmBtnEl, discardCancelBtnEl].filter(Boolean) as HTMLButtonElement[];
        const idx = btns.indexOf(document.activeElement as HTMLButtonElement);
        const next = idx === 0 ? 1 : 0;
        btns[next]?.focus();
      } else if (e.key === 'Escape') {
        e.preventDefault();
        cancelDiscard();
      } else if (e.key === 'Enter') {
        e.preventDefault();
        (document.activeElement as HTMLButtonElement)?.click();
      }
    }}>
      <p id="discard-dialog-title" class="discard-dialog-text">{t(isSavedDraft ? 'compose.discardChangesConfirm' : 'compose.discardConfirm')}</p>
      <div class="discard-dialog-actions">
        <button class="discard-dialog-btn danger" onclick={confirmDiscard} bind:this={discardConfirmBtnEl}>{t('compose.discard')}</button>
        <button class="discard-dialog-btn" onclick={cancelDiscard} bind:this={discardCancelBtnEl}>{t('common.cancel')}</button>
      </div>
    </div>
  {/if}
</section>

<style>
  .compose-pane {
    flex: 1;
    background: var(--bg-primary);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    min-width: 300px;
    position: relative;
  }

  /* ── Header ── */
  .compose-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 12px 24px 8px;
    flex-shrink: 0;
  }

  .compose-title {
    font-size: 16px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .compose-header-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .compose-ai-btn {
    height: 30px;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 12px;
    margin-right: 4px;
    border-radius: 4px;
    background: var(--accent);
    color: var(--text-on-accent);
    font-size: 13px;
    font-weight: 600;
    outline: none;
  }

  .compose-ai-btn:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  .compose-ai-btn:active:not(:disabled) {
    background: var(--accent-active);
  }

  .compose-ai-btn:focus-visible {
    outline: 2px solid var(--accent-text);
    outline-offset: 2px;
  }

  .compose-ai-btn:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .compose-header-btn {
    width: 30px;
    height: 30px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 4px;
    color: var(--text-secondary);
    outline: none;
  }

  .compose-header-btn:hover {
    color: var(--accent-text-hover);
  }

  /* ── Address Fields ── */
  .compose-fields {
    padding: 0 24px;
    flex-shrink: 0;
    position: relative;
  }

  .field-row {
    display: flex;
    align-items: center;
    border-bottom: 1px solid var(--border-light);
    min-height: 36px;
  }

  .field-label {
    font-size: 13px;
    color: var(--text-secondary);
    width: 56px;
    flex-shrink: 0;
    font-weight: 500;
    align-self: flex-start;
    padding-top: 8px;
  }

  .from-field {
    padding: 4px 0;
  }

  .chip-field {
    flex: 1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
    padding: 4px 0;
    min-width: 0;
    min-height: 32px;
  }

  .recipient-chip {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 2px 4px 2px 8px;
    background: var(--bg-tertiary);
    border: 1px solid var(--border-light);
    border-radius: 6px;
    font-size: 12px;
    color: var(--text-primary);
    max-width: 200px;
    white-space: nowrap;
  }

  .chip-text {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .recipient-chip.invalid {
    border-color: #d83b01;
    color: #d83b01;
    background: rgba(216, 59, 1, 0.08);
  }

  .send-error {
    color: #d83b01;
    font-size: 12px;
    margin-right: 8px;
    align-self: center;
  }

  .chip-remove {
    flex-shrink: 0;
    width: 16px;
    height: 16px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 50%;
    color: var(--text-tertiary);
    cursor: pointer;
    padding: 0;
  }

  .chip-remove:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .chip-input {
    flex: 1;
    min-width: 80px;
    font-size: 13px;
    padding: 4px 0;
    color: var(--text-primary);
    border: none;
    outline: none;
    background: transparent;
  }

  .chip-input::placeholder {
    color: var(--text-tertiary);
  }

  .field-input {
    width: 100%;
  }
  
  .field-extras {
    display: flex;
    gap: 2px;
    flex-shrink: 0;
    align-self: flex-start;
    padding-top: 6px;
  }

  .field-toggle {
    font-size: 12px;
    color: var(--text-secondary);
    padding: 2px 8px;
    border-radius: 3px;
  }

  .field-toggle:hover {
    background: var(--bg-hover);
    color: var(--accent-text);
  }

  /* ── Autocomplete Suggestions ── */
  .suggestions-dropdown {
    position: absolute;
    left: 24px;
    right: 24px;
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: var(--shadow-lg);
    z-index: 100;
    max-height: 240px;
    overflow-y: auto;
    padding: 4px 0;
  }

  .suggestion-item {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 6px 12px;
    font-size: 13px;
    color: var(--text-primary);
    cursor: pointer;
    text-align: left;
  }

  .suggestion-item:hover,
  .suggestion-item.highlighted {
    background: var(--bg-hover);
  }

  .suggestion-avatar {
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
    overflow: hidden;
  }

  .suggestion-avatar-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .suggestion-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .suggestion-name {
    font-weight: 500;
    display: flex;
    align-items: center;
    gap: 4px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .suggestion-star {
    flex-shrink: 0;
  }

  .suggestion-email {
    font-size: 11px;
    color: var(--text-tertiary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .suggestion-source {
    font-size: 10px;
    color: var(--text-tertiary);
    flex-shrink: 0;
    text-transform: uppercase;
    letter-spacing: 0.5px;
  }

  /* The attach button sits in the shared editor's toolbar, styled like its neighbours. */
  .toolbar-btn {
    width: 28px;
    height: 28px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 4px;
    color: var(--text-secondary);
    transition: background 0.1s;
  }

  .toolbar-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  /* ── Attachments ── */
  .attachments-bar {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding: 8px 24px;
    border-bottom: 1px solid var(--border-light);
    flex-shrink: 0;
  }

  .attachment-chip {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px 4px 8px;
    background: var(--bg-secondary);
    border: 1px solid var(--border-light);
    border-radius: 4px;
    font-size: 12px;
    color: var(--text-primary);
    max-width: 220px;
  }

  .attachment-chip-icon {
    flex-shrink: 0;
    color: var(--text-secondary);
  }

  .attachment-chip-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .attachment-chip-remove {
    flex-shrink: 0;
    width: 18px;
    height: 18px;
    display: flex;
    align-items: center;
    justify-content: center;
    background: none;
    border: none;
    border-radius: 3px;
    cursor: pointer;
    color: var(--text-secondary);
    padding: 0;
  }

  .attachment-chip-remove:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  /* ── Footer ── */
  .compose-footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 24px;
    border-top: 1px solid var(--border-light);
    flex-shrink: 0;
  }

  .send-btn {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 7px 20px;
    background: var(--accent);
    color: var(--text-on-accent);
    font-size: 13px;
    font-weight: 600;
    border-radius: 5px;
    transition: background 0.1s;
    outline: none;
  }

  .send-btn:hover {
    background: var(--accent-hover);
  }

  .send-btn:active {
    background: var(--accent-active);
  }

  .send-btn:focus {
    background: var(--accent-active);
  }

  /* ── Discard Confirmation Dialog ── */
  .discard-overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.3);
    z-index: 10000;
  }

  .discard-dialog {
    position: fixed;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    background: var(--bg-secondary);
    border: 1px solid var(--border-light);
    border-radius: 8px;
    padding: 24px;
    z-index: 10001;
    box-shadow: 0 8px 32px rgba(0, 0, 0, 0.2);
    min-width: 320px;
  }

  .discard-dialog-text {
    margin: 0 0 20px;
    font-size: 14px;
    color: var(--text-primary);
    line-height: 1.5;
  }

  .discard-dialog-actions {
    display: flex;
    justify-content: center;
    gap: 8px;
  }

  .discard-dialog-btn {
    padding: 6px 16px;
    border-radius: 4px;
    font-size: 13px;
    cursor: pointer;
    border: 1px solid var(--border);
    background: var(--bg-secondary);
    color: var(--text-secondary);
    outline: none;
  }

  .discard-dialog-btn:hover {
    color: white;
    background: var(--bg-hover);
  }

  .discard-dialog-btn:focus {
    color: white;
    background: #777;
  }

  .discard-dialog-btn.danger:focus {
    background: rgba(209, 52, 56, 0.3);
  }

  .discard-dialog-btn.danger {
    background: transparent;
    color: var(--danger, #d13438);
    border: 1px solid var(--danger, #d13438);
  }

  .discard-dialog-btn.danger:hover {
    background: rgba(209, 52, 56, 0.2);
  }
</style>
