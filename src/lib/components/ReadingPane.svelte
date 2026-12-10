<script lang="ts">
  import FlagIcon from './FlagIcon.svelte';
  import { flagOf, flagActionKey } from '$lib/flag';
  import type { Snippet } from 'svelte';
  import { untrack } from 'svelte';
  import { authVerdict } from '$lib/authVerdict';
  import { attended, READ_DELAY_MS } from '$lib/readDelay';
  import { SvelteMap } from 'svelte/reactivity';
  import type { Email } from '$lib/types';
  import { open as openFileDialog } from '@tauri-apps/plugin-dialog';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import RichEditor from './RichEditor.svelte';
  import { hasFormatting, htmlToPlainText } from '$lib/richText';
  import { textToHtml } from '$lib/replyBody';
  import { isOverChatReply } from '$lib/composeDrop';
  import { formatDate, formatFullDate, formatRegional, formatTime } from '$lib/utils';
  import { learnedSignature, refreshLearnedSignature } from '$lib/learnedSignatures.svelte';
  import SendCountdownLine from './SendCountdownLine.svelte';
  import { replySubject, type PendingReply, type QuickReplyOptions } from '$lib/replyBody';
  import { getExtension, isCalendarAttachment, shouldForceSaveAs } from '$lib/utils/attachments';
  import AttachmentPreview from './AttachmentPreview.svelte';
  import { blockedTypes } from '$lib/blockedTypes.svelte';
  import { ensureReadableTextColors } from '$lib/readableColors';
  import { fonts, fontFaces, fontStacks } from '$lib/fonts.svelte';
  import { buildMailDocument, hasRemoteContent, isHtmlDocument, unwrapHtmlDocument } from '$lib/emailBody';
  import { escapeHtml, sanitizeMailHtml } from '$lib/sanitizeHtml';
  import { installRenderTraceConsole } from '$lib/renderTrace';
  import { t } from '$lib/i18n/index.svelte';
  import { sortingLine } from '$lib/sortingLine';
  import { dueOf, formatReminder } from '$lib/starReminders.svelte';
  import { clockNow } from '$lib/clock.svelte';
  import { contactColour } from '$lib/contactColour';
  import { PICTURE_ACCEPT } from '$lib/picture';
  import { splitBody, visibleBody, type ShowParts } from '$lib/quoteStrip';
  import { remoteImagesAlwaysAllowed, allowSender, allowDomain, domainOf } from '$lib/remoteImages.svelte';
  import MailBodyFrame from './MailBodyFrame.svelte';
  import { open as shellOpen } from '@tauri-apps/plugin-shell';
  import { unsubscribeTarget } from '$lib/data/dataService';

  interface Props {
    email: Email | null;
    /** A mailto link in a body was clicked; opens this app's compose. */
    onMailto?: (href: string) => void;
    loadingBody?: boolean;
    /** The last fetch for this message was rejected; nothing will arrive. */
    bodyFailed?: boolean;
    darkMode?: boolean;
    isJunk?: boolean;
    focused?: boolean;
    onFocus?: () => void;
    onOpenAttachment?: (index: number, email: Email) => void;
    onSaveAttachment?: (index: number, filename: string, email: Email) => void;
    /** Put an attachment on the clipboard as a file. */
    onCopyAttachment?: (index: number, email: Email) => void;
    /** An attachment's bytes for the in-app preview. */
    onLoadAttachment?: (index: number, email: Email) => Promise<ArrayBuffer>;
    /** Save every attachment of the message into a chosen folder. */
    onSaveAllAttachments?: (email: Email) => void;
    /** Show an .ics attachment's contents in-app. Calendar invitations get
     * this instead of Open: a desktop with no .ics handler can't open them,
     * and the user wants to read the invitation before importing it. */
    onPreviewCalendar?: (index: number, email: Email) => void;
    /** Open a draft's attachment — a local file recorded in its draftData,
     * not a synced MIME part, so it takes a different backend path. */
    onOpenDraftAttachment?: (index: number) => void;
    showAllHeaders?: boolean;
    multiSelectCount?: number;
    /** Fired when a label chip is clicked. Parent uses this to route to a
     *  label:<name> search query. */
    onLabelClick?: (label: string) => void;
    /** A meeting invitation in this message, shown in place of its .ics attachments. */
    invitationCard?: Snippet;
    /** The AI service's calendar suggestion for this message, shown at its top. */
    calendarLine?: Snippet;
    /** Every message of the conversation, oldest first, this one included. */
    conversation?: Email[];
    /** The conversation's grouping key, which a message joining it does not change. */
    threadKey?: string;
    newestFirst?: boolean;
    onSelectMessage?: (email: Email) => void;
    /** Mark messages of the open conversation read (a card clicked, or Mark all read). */
    onMarkRead?: (emails: Email[]) => void;
    /** The user's addresses, lowercased: their messages are the sent ones. */
    ownAddresses?: string[];
    /** A conversation message without its body came into view. */
    onNeedBody?: (email: Email) => void;
    /** Send the typed text as a reply to the message. */
    onQuickReply?: (email: Email, text: string, options: QuickReplyOptions) => void;
    /** Continue the reply, typed text and files included, in the full composer. */
    onFullReply?: (email: Email, text: string, options: QuickReplyOptions) => void;
    /** Leave the mailing list the message came from; resolves once done. */
    onUnsubscribe?: (email: Email) => Promise<boolean>;
    /** Reverse the conversation order (a stored setting). */
    onToggleOrder?: () => void;
    /** The stored view choice: conversations the user has written in read as a chat. */
    chatView?: boolean;
    /** The view was switched on a conversation; the choice is remembered. */
    onToggleView?: (chat: boolean) => void;
    /** The accounts a reply can be sent from, the active one first. */
    sendAccounts?: { id: string; email: string }[];
    /** Replies from the reply box not yet back as sent copies. */
    pendingReplies?: PendingReply[];
    /** Undo the reply whose countdown is running. */
    onUndoPending?: () => void;
    /** Send the reply whose countdown is running at once. */
    onSendPendingNow?: () => void;
    /** An undone reply to put back into the reply box. */
    restoreReply?: { replyToId: string; text: string; options: QuickReplyOptions } | null;
    onReplyRestored?: () => void;
    /** A picture chosen for a sender's avatar: saved to that sender's contact, or a new local one. */
    onSetSenderPicture?: (sender: { name: string; email: string }, file: File) => void;
    /** An emoji reaction chosen for a message. */
    onReact?: (email: Email, emoji: string) => void;
    onToggleStar?: (email: Email) => void;
    /** The reminder menu for a message, from the arrow beside its star or a right-click on the star. */
    onStarMenu?: (email: Email, ev: MouseEvent) => void;
    /** A due reminder was marked done: the star goes. */
    onReminderDone?: (email: Email) => void;
    /** Show the AI Draft button in the reply box; the text arrives through `insertAiDraft`. */
    aiDraftEnabled?: boolean;
    /** A draft is being generated; a press meanwhile is ignored. */
    aiDraftBusy?: boolean;
    onAiDraft?: (email: Email) => void;
  }

  let { email, onMailto,loadingBody = false, bodyFailed = false, darkMode = false, isJunk = false, focused = false, onFocus, onOpenAttachment, onSaveAttachment, onCopyAttachment, onLoadAttachment, onSaveAllAttachments, onPreviewCalendar, onOpenDraftAttachment, showAllHeaders = $bindable(false), multiSelectCount = 0, onLabelClick, invitationCard, calendarLine, conversation = [], threadKey = '', newestFirst = true, onSelectMessage, onMarkRead, ownAddresses = [], onNeedBody, onQuickReply, onFullReply, onUnsubscribe, onToggleOrder, chatView = true, onToggleView, sendAccounts = [], pendingReplies = [], onUndoPending, onSendPendingNow, restoreReply = null, onReplyRestored, onSetSenderPicture, onReact, onToggleStar, onStarMenu, onReminderDone, aiDraftEnabled = false, aiDraftBusy = false, onAiDraft }: Props = $props();

  const REACTIONS = ['👍', '❤️', '😆', '😮', '😢', '🎉'];
  // The message whose reaction choices are open.
  let reactingTo = $state<string | null>(null);

  // The sender whose avatar was clicked, waiting for the file picker.
  let pictureInput = $state<HTMLInputElement>(undefined!);
  let pictureSender: { name: string; email: string } | null = null;
  function pickSenderPicture(e: MouseEvent, sender: { name: string; email: string }) {
    e.stopPropagation();
    pictureSender = sender;
    pictureInput?.click();
  }

  // Messages whose list was left this session; their link goes.
  let unsubscribedIds = $state(new Set<string>());
  let unsubscribing = $state<string | null>(null);
  // The question asked before leaving: which message, and who the unsubscribe reaches.
  let leaveAsk = $state<{ email: Email; target: string } | null>(null);
  async function askLeave(m: Email) {
    try {
      leaveAsk = { email: m, target: await unsubscribeTarget(m.id) };
    } catch (e) {
      leaveAsk = null;
      console.warn('Unsubscribe target unknown:', e);
    }
  }
  async function leaveList(m: Email) {
    leaveAsk = null;
    if (!onUnsubscribe || unsubscribing) return;
    unsubscribing = m.id;
    try {
      if (await onUnsubscribe(m)) unsubscribedIds = new Set([...unsubscribedIds, m.id]);
    } finally {
      unsubscribing = null;
    }
  }

  const isOwn = (m: Email) => ownAddresses.includes(m.from.email.toLowerCase());

  // A conversation reads as a chat when the user has written in it and the stored choice is chat;
  // the view toggle overrides that per conversation for this session and becomes the stored choice.
  // The stored view choice applies to every conversation, a single received message included, so the
  // first answer can be written in the chat; the toggle overrides it per conversation for this session.
  let thread = $derived(conversation);
  let isThread = $derived(!!email && thread.some((m) => m.id === email.id));
  let conversationKey = $derived(thread.length > 0 ? threadKey : '');
  const viewChoice = new SvelteMap<string, boolean>();
  let chatOn = $derived(isThread && (viewChoice.get(conversationKey) ?? chatView));
  /** True when `m`, opened with `conv` as its conversation of several messages, shows as a chat; opening it there marks nothing read. */
  // A link in a pending reply: mailto opens compose, a web link the browser; nothing navigates the app.
  function pendingLinkClick(evt: MouseEvent) {
    const anchor = (evt.target as Element)?.closest?.('a');
    if (!anchor) return;
    evt.preventDefault();
    const href = (anchor.getAttribute('href') ?? '').trim();
    if (/^mailto:/i.test(href)) onMailto?.(href);
    else if (/^https?:\/\//i.test(href)) void shellOpen(href).catch(() => {});
  }

  export function opensAsChat(m: Email, conv: Email[], key: string): boolean {
    if (conv.length < 2 || !conv.some((c) => c.id === m.id)) return false;
    return viewChoice.get(key) ?? chatView;
  }
  let unreadInThread = $derived(thread.filter((m) => !m.isRead));

  function toggleView() {
    const next = !chatOn;
    viewChoice.set(conversationKey, next);
    onToggleView?.(next);
  }

  let orderedConversation = $derived(chatOn ? (newestFirst ? [...thread].reverse() : thread) : []);
  let inConversation = $derived(chatOn);
  const senderName = (m: Email) => m.from.name || m.from.email;
  const recipientNames = (m: Email) => [...m.to, ...(m.cc ?? [])].map((r) => r.name || r.email).join(', ');
  let summary = $derived.by(() => {
    const sent = orderedConversation.filter(isOwn).length;
    const people = new Map<string, string>();
    for (const m of orderedConversation) {
      for (const c of [m.from, ...m.to, ...(m.cc ?? [])]) {
        const address = c.email.toLowerCase();
        if (address && !ownAddresses.includes(address) && !people.has(address)) people.set(address, c.name || c.email);
      }
    }
    return t('readingPane.conversationSummary', {
      count: orderedConversation.length, sent, received: orderedConversation.length - sent, people: [...people.values()].join(', '),
    });
  });

  // What each message shows of its quoted history, signature and original. Read per message, so
  // folding one out re-renders that message alone.
  const NOTHING_SHOWN: ShowParts = { full: false, quoted: false, signature: false };
  const shownParts = new SvelteMap<string, ShowParts>();
  const showFor = (id: string) => shownParts.get(id) ?? NOTHING_SHOWN;
  function toggleShown(id: string, part: keyof ShowParts) {
    const s = showFor(id);
    shownParts.set(id, { ...s, [part]: !s[part] });
  }

  // Conversation messages render their bodies once near the viewport; bodies not in memory are asked
  // for only while visible, which keeps the request count bounded by the screen, not the conversation.
  let visibleIds = $state(new Set<string>());
  let cardObserver: IntersectionObserver | null = null;
  let cardObserverRoot: Element | null = null;
  // Cards actually on screen, with the time each got there: a narrower test than the render margin above.
  const onScreen = new Map<string, number>();
  let screenObserver: IntersectionObserver | null = null;
  function watchCard(node: HTMLElement, id: string) {
    node.dataset.cardId = id;
    const root = node.closest('.conversation-scroll');
    if (!cardObserver || cardObserverRoot !== root) {
      cardObserver?.disconnect();
      cardObserverRoot = root;
      cardObserver = new IntersectionObserver((entries) => {
        const next = new Set(visibleIds);
        for (const e of entries) {
          const cardId = (e.target as HTMLElement).dataset.cardId;
          if (!cardId) continue;
          if (e.isIntersecting) next.add(cardId);
          else next.delete(cardId);
        }
        visibleIds = next;
      }, { root, rootMargin: '600px 0px' });
      screenObserver?.disconnect();
      onScreen.clear();
      screenObserver = new IntersectionObserver((entries) => {
        for (const e of entries) {
          const cardId = (e.target as HTMLElement).dataset.cardId!;
          if (!e.isIntersecting) onScreen.delete(cardId);
          else if (!onScreen.has(cardId)) onScreen.set(cardId, Date.now());
        }
      }, { root, rootMargin: '-48px 0px' });
    }
    const observer = cardObserver;
    const screen = screenObserver!;
    observer.observe(node);
    screen.observe(node);
    cardSizes?.observe(node);
    return { destroy() { observer.unobserve(node); screen.unobserve(node); onScreen.delete(id); cardSizes?.unobserve(node); } };
  }
  $effect(() => () => { cardObserver?.disconnect(); screenObserver?.disconnect(); });

  // A message already seen as read while the conversation is open, then unread again, was marked
  // unread by hand and is left that way.
  const wasRead = new Set<string>();
  let wasReadKey = '';
  $effect(() => {
    if (conversationKey !== wasReadKey) { wasReadKey = conversationKey; wasRead.clear(); }
    for (const m of thread) if (m.isRead) wasRead.add(m.id);
  });

  // Cards that stay on screen long enough are marked read, those due together in one call.
  $effect(() => {
    if (!inConversation || !onMarkRead) return;
    const timer = setInterval(() => {
      const now = Date.now();
      if (!attended()) { for (const id of onScreen.keys()) onScreen.set(id, now); return; }
      const due = orderedConversation.filter((m) => !m.isRead && !wasRead.has(m.id) && m.folder !== 'drafts'
        && now - (onScreen.get(m.id) ?? now) >= READ_DELAY_MS);
      if (due.length) onMarkRead(due);
    }, 250);
    return () => clearInterval(timer);
  });

  $effect(() => {
    if (!inConversation) return;
    for (const m of orderedConversation) {
      if (!m.body && m.id !== email?.id && m.folder !== 'drafts' && visibleIds.has(m.id)) onNeedBody?.(m);
    }
  });

  // A conversation opens, and its order turns, with the newest message in full view beside the reply
  // box; another message chosen within it is brought into view.
  let scrollEl: HTMLDivElement | undefined = $state();
  let shownKey = '';
  $effect(() => {
    const id = email?.id;
    const key = `${conversationKey}|${newestFirst}`;
    if (!inConversation || !id || !scrollEl) { shownKey = ''; return; }
    untrack(() => {
      if (key !== shownKey) {
        shownKey = key;
        requestAnimationFrame(() => showNewest());
      } else {
        scrollEl?.querySelector<HTMLElement>(`[data-card-id="${CSS.escape(id)}"]`)?.scrollIntoView({ block: 'nearest' });
      }
    });
  });

  // Cards grow as their bodies render; while the newest end is in view it stays there.
  const cardSizes = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(() => { if (atNewest) showNewest(); });
  $effect(() => () => cardSizes?.disconnect());

  // Each sender's signature is learned from their stored mail, again whenever a newer message shows up.
  $effect(() => {
    if (!inConversation) return;
    const newest = new Map<string, string>();
    for (const m of thread) newest.set(m.from.email.toLowerCase(), `${m.id}:${m.body ? 1 : 0}`);
    untrack(() => { for (const [address, key] of newest) refreshLearnedSignature(address, key); });
  });
  const senderOf = (m: Email) => ({ name: m.from.name, email: m.from.email });

  // ── Reply box: answers the newest message ──
  // The reply body as the shared editor holds it. Plain mode sends its text as today; formatted
  // mode sends the HTML itself.
  let replyHtml = $state('');
  let replyFormatted = $state(false);
  let askPlain = $state(false);
  let replyText = $derived(htmlToPlainText(replyHtml));
  let replyAll = $state(true);
  let replyFiles = $state<QuickReplyOptions['attachments']>([]);
  let replyMenuOpen = $state(false);
  let fromMenuOpen = $state(false);
  let replyAccountId = $state('');
  $effect(() => {
    void conversationKey;
    untrack(() => { clearReply(); replyAll = true; replyMenuOpen = false; fromMenuOpen = false; replyAccountId = ''; });
  });
  let replyTarget = $derived(thread.length ? thread[thread.length - 1] : null);
  let replyFrom = $derived(sendAccounts.find((a) => a.id === replyAccountId) ?? sendAccounts[0] ?? null);
  // The newest message's body is quoted in the reply, so it is fetched even when out of view.
  $effect(() => {
    const target = replyTarget;
    if (inConversation && target && !target.body && target.folder !== 'drafts' && target.id !== email?.id) untrack(() => onNeedBody?.(target));
  });
  // A sender flagged no-reply is not answered from here, as the command bar's Reply.
  let replyBlocked = $derived(!!replyTarget?.noReply);
  let canQuickReply = $derived(!!replyTarget && !!replyFrom && !replyBlocked && (!!replyText.trim() || (replyFormatted && /<img\b/i.test(replyHtml)))
    && (!!replyTarget.body || (replyTarget.id === email?.id && bodyFailed)));

  // "Larsen, Glenn" and "Glenn R. Larsen (Odal)" both answer to Glenn; an address alone to its local part.
  function firstName(c: { name: string; email: string }): string {
    const name = c.name.replace(/\([^)]*\)|\[[^\]]*\]|["']/g, ' ').trim();
    const comma = /^[^,]+,\s*(\S+)/.exec(name);
    const first = comma ? comma[1] : name.split(/\s+/)[0];
    return first && !first.includes('@') ? first : c.email.split('@')[0];
  }
  let replyToName = $derived.by(() => {
    const m = replyTarget;
    if (!m) return '';
    const person = isOwn(m) ? [...m.to, ...(m.cc ?? [])].find((r) => !ownAddresses.includes(r.email.toLowerCase())) : m.from;
    return person ? firstName(person) : '';
  });
  let lastReplyAt = $derived(replyTarget ? formatDate(new Date(replyTarget.date)) : '');

  const replyOptions = (): QuickReplyOptions => ({
    all: replyAll, accountId: replyFrom?.id ?? '', attachments: replyFiles,
    html: replyFormatted ? replyHtml : undefined,
  });
  function clearReply() {
    replyHtml = ''; replyFiles = []; replyFormatted = false; askPlain = false; heldAiDraft = null;
  }

  // An AI draft for the reply box: it fills an empty box at once, and replaces typed text only after a confirm.
  let heldAiDraft = $state<string | null>(null);
  /** Put a generated draft (sanitised HTML) into the reply box, if it still answers `replyToId`. */
  export function insertAiDraft(replyToId: string, html: string) {
    if (replyTarget?.id !== replyToId) return;
    if (replyText.trim()) { heldAiDraft = html; return; }
    applyAiDraft(html);
  }
  function applyAiDraft(html: string) {
    if (hasFormatting(html)) { replyHtml = html; replyFormatted = true; }
    else { replyHtml = textToHtml(htmlToPlainText(html).trim()); replyFormatted = false; }
    askPlain = false; heldAiDraft = null;
    replyEditor?.focus();
  }
  function requestAiDraft() {
    if (aiDraftBusy || !replyTarget) return;
    onAiDraft?.(replyTarget);
  }
  function sendQuickReply() {
    if (!replyTarget || !canQuickReply) return;
    onQuickReply?.(replyTarget, replyText.trim(), replyOptions());
    clearReply();
  }
  function openFullReply() {
    if (!replyTarget || replyBlocked) return;
    onFullReply?.(replyTarget, replyText.trim(), replyOptions());
    clearReply();
  }
  // The "Formatted text" button: on at once; off asks first when formatting would be lost.
  function toggleFormatted() {
    if (!replyFormatted) { replyFormatted = true; replyEditor?.focus(); return; }
    if (hasFormatting(replyHtml)) { askPlain = true; return; }
    replyFormatted = false;
    replyEditor?.focus();
  }
  function confirmPlain() {
    replyHtml = textToHtml(replyText);
    replyFormatted = false;
    askPlain = false;
    replyEditor?.focus();
  }
  function replyKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); sendQuickReply(); }
  }
  function addReplyFiles(paths: string[]) {
    const added = paths.filter((p, i) => p && paths.indexOf(p) === i && !replyFiles.some((f) => f.path === p))
      .map((p) => ({ name: p.split(/[\\/]/).pop() ?? p, path: p, size: 0 }));
    if (added.length) replyFiles = [...replyFiles, ...added];
  }
  async function attachReplyFiles() {
    try {
      const picked = await openFileDialog({ multiple: true, title: t('compose.attachFiles') });
      addReplyFiles(!picked ? [] : Array.isArray(picked) ? picked : [picked]);
    } catch (e) {
      console.error('File picker error:', e);
    }
  }

  // Files dragged from Explorer anywhere onto the chat view are attached to the reply.
  // The window's file drop arrives as a Tauri event with paths; a drag inside the page
  // (messages onto a folder) carries no paths and is left alone.
  let replyDropActive = $state(false);
  $effect(() => {
    if (!inConversation || !('__TAURI_INTERNALS__' in window)) return;
    let unlisten: (() => void) | undefined;
    let gone = false;
    let files = false;
    getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === 'enter') files = p.paths.length > 0;
      if (p.type === 'leave') { files = false; replyDropActive = false; return; }
      const over = files && isOverChatReply(p.position);
      if (p.type === 'drop') {
        if (over) addReplyFiles(p.paths);
        files = false;
        replyDropActive = false;
        return;
      }
      replyDropActive = over;
    }).then((u) => { if (gone) u(); else unlisten = u; }).catch(() => {});
    return () => { gone = true; unlisten?.(); replyDropActive = false; };
  });

  // An undone reply comes back into the box, as it was.
  $effect(() => {
    const r = restoreReply;
    if (!r) return;
    untrack(() => {
      if (thread.some((m) => m.id === r.replyToId)) {
        replyHtml = r.options.html ?? textToHtml(r.text); replyFormatted = !!r.options.html; askPlain = false;
        replyAll = r.options.all; replyFiles = [...r.options.attachments]; replyAccountId = r.options.accountId;
        replyEditor?.focus();
      }
      onReplyRestored?.();
    });
  });

  /** True when the reply box holds no text and no files. */
  export function replyIsEmpty(): boolean {
    return !replyText.trim() && replyFiles.length === 0 && !/<img\b/i.test(replyHtml);
  }

  // Toasts at the foot of the window rise above the reply box while it sits at the bottom.
  let replyBoxEl: HTMLDivElement | undefined = $state();
  $effect(() => {
    const box = replyBoxEl;
    if (!box || !inConversation || newestFirst) return;
    const root = document.documentElement;
    const lift = () => root.style.setProperty('--toast-lift', `${Math.max(0, Math.round(window.innerHeight - box.getBoundingClientRect().top - 16))}px`);
    lift();
    const observer = new ResizeObserver(lift);
    observer.observe(box);
    window.addEventListener('resize', lift);
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', lift);
      root.style.removeProperty('--toast-lift');
    };
  });

  // The field starts at four lines and grows with the text up to half the pane, then scrolls.
  let replyEditor: RichEditor | undefined = $state();
  let paneHeight = $state(600);
  let replyMax = $derived(Math.max(96, paneHeight / 2));

  // Replies sent from here show at the newest end until their sent copy is in the conversation.
  let shownPending = $derived(inConversation
    ? pendingReplies
      .filter((p) => thread.some((m) => m.id === p.replyToId)
        && !(p.sent && thread.some((m) => isOwn(m) && new Date(m.date).getTime() >= p.createdAt - 1000)))
      .sort((a, b) => (newestFirst ? b.createdAt - a.createdAt : a.createdAt - b.createdAt))
    : []);

  // The newest message stays in full view above the reply box: after a reply is sent off, when its
  // sent copy takes its place, and while the reply box grows (the scroll area shrinks by as much).
  // A scroll this component makes itself is followed by layout still settling (body frames sizing,
  // signature buttons appearing); for a moment after it the newest end stays held, so a card that
  // grows meanwhile is brought fully into view, its border and the gap after it included.
  let atNewest = false;
  let heldUntil = 0;
  function showNewest(hold = true) {
    const el = scrollEl;
    if (!el) return;
    el.scrollTop = newestFirst ? 0 : el.scrollHeight;
    atNewest = true;
    if (hold) heldUntil = performance.now() + 400;
  }
  function trackNewest() {
    const el = scrollEl;
    if (!el) return;
    const there = newestFirst ? el.scrollTop < 4 : el.scrollHeight - el.scrollTop - el.clientHeight < 4;
    if (!there && atNewest && performance.now() < heldUntil) { requestAnimationFrame(() => showNewest(false)); return; }
    atNewest = there;
  }
  let lastPendingIds = '';
  let lastNewestId = '';
  $effect(() => {
    const ids = shownPending.map((p) => p.id).join();
    const newest = thread.length ? thread[thread.length - 1].id : '';
    untrack(() => {
      const added = shownPending.some((p) => !lastPendingIds.split(',').includes(p.id));
      const replaced = !!lastPendingIds && newest !== lastNewestId;
      lastPendingIds = ids; lastNewestId = newest;
      if (added || replaced) requestAnimationFrame(() => showNewest());
    });
  });
  $effect(() => {
    const el = scrollEl;
    if (!el) return;
    const observer = new ResizeObserver(() => { if (atNewest) showNewest(); });
    observer.observe(el);
    return () => observer.disconnect();
  });

  $effect(() => {
    if (!replyMenuOpen && !fromMenuOpen) return;
    const close = () => { replyMenuOpen = false; fromMenuOpen = false; };
    const onEsc = (ev: KeyboardEvent) => { if (ev.key === 'Escape') close(); };
    window.addEventListener('click', close);
    window.addEventListener('keydown', onEsc);
    return () => {
      window.removeEventListener('click', close);
      window.removeEventListener('keydown', onEsc);
    };
  });

  // While the invitation card is shown, the open message's raw .ics parts are not listed as attachments.
  const listedAttachments = (m: Email) =>
    (m.attachments ?? []).filter((a) => m.id !== email?.id || !invitationCard || !isCalendarAttachment(a.filename, a.mimeType));

  // The backend starts the body of a message whose winmail.dat it converted with this mark.
  const WINMAIL_CONVERTED = '<!--simple-mail:winmail-converted-->';

  // ── Attachment context menu ──
  let attachMenu: { x: number; y: number; index: number; filename: string; unsafe: boolean; calendar: boolean; email: Email } | null = $state(null);

  /** The attachment preview: the message and the position of the attachment shown. */
  let preview = $state<{ email: Email; list: import('$lib/types').Attachment[]; start: number } | null>(null);

  function openPreview(m: Email, index: number) {
    const list = listedAttachments(m).filter((a) => !isCalendarAttachment(a.filename, a.mimeType));
    const start = list.findIndex((a) => a.index === index);
    if (start >= 0 && onLoadAttachment) preview = { email: m, list, start };
    else onOpenAttachment?.(index, m);
  }

  /** The chip whose menu is open, to return focus to when it closes. */
  let attachMenuChip: HTMLElement | null = null;
  let attachMenuEl: HTMLDivElement | undefined = $state();

  /** Opens the menu at the pointer, or below the chip when `e` is a key or the arrow button. */
  function openAttachMenu(e: MouseEvent | KeyboardEvent, m: Email, index: number, filename: string, mimeType: string) {
    e.preventDefault();
    e.stopPropagation();
    const chip = (e.currentTarget as HTMLElement).closest('.attachment-chip') as HTMLElement | null;
    const box = chip?.getBoundingClientRect();
    const atPointer = e instanceof MouseEvent && e.type === 'contextmenu';
    attachMenuChip = chip;
    attachMenu = {
      x: atPointer || !box ? (e as MouseEvent).clientX : box.left,
      y: atPointer || !box ? (e as MouseEvent).clientY : box.bottom + 2,
      index, filename, email: m,
      unsafe: shouldForceSaveAs(filename, mimeType, blockedTypes.list),
      calendar: isCalendarAttachment(filename, mimeType),
    };
  }

  function closeAttachMenu() {
    const hadFocus = attachMenuEl?.contains(document.activeElement);
    attachMenu = null;
    if (hadFocus) (attachMenuChip?.querySelector('.attachment-body') as HTMLElement | null)?.focus();
  }

  // The menu takes focus on its first enabled item and keeps itself inside the window.
  $effect(() => {
    const menu = attachMenuEl;
    if (!menu || !attachMenu) return;
    const r = menu.getBoundingClientRect();
    if (r.right > window.innerWidth) menu.style.left = `${Math.max(4, window.innerWidth - r.width - 4)}px`;
    if (r.bottom > window.innerHeight) menu.style.top = `${Math.max(4, window.innerHeight - r.height - 4)}px`;
    (menu.querySelector('button:not(:disabled)') as HTMLElement | null)?.focus();
  });

  function attachMenuKeydown(e: KeyboardEvent) {
    const items = Array.from(attachMenuEl?.querySelectorAll<HTMLButtonElement>('button:not(:disabled)') ?? []);
    const at = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const step = e.key === 'ArrowDown' ? 1 : -1;
      items[(at + step + items.length) % items.length]?.focus();
    } else if (e.key === 'Home' || e.key === 'End') {
      e.preventDefault();
      items[e.key === 'Home' ? 0 : items.length - 1]?.focus();
    } else if (e.key === 'Escape' || e.key === 'Tab') {
      e.preventDefault();
      e.stopPropagation();
      closeAttachMenu();
    }
  }

  /** Enter previews (the button's own click); the menu key or Shift+F10 opens the menu. */
  function chipKeydown(e: KeyboardEvent, m: Email, index: number, filename: string, mimeType: string) {
    if (e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) openAttachMenu(e, m, index, filename, mimeType);
  }

  type FileKind = 'calendar' | 'pdf' | 'image' | 'text' | 'archive' | 'word' | 'excel' | 'powerpoint' | 'file';
  const KIND_BY_EXTENSION: Record<string, FileKind> = {
    pdf: 'pdf',
    png: 'image', jpg: 'image', jpeg: 'image', gif: 'image', webp: 'image', bmp: 'image', svg: 'image', heic: 'image', tif: 'image', tiff: 'image',
    txt: 'text', csv: 'text', log: 'text', md: 'text', json: 'text', xml: 'text', rtf: 'text',
    zip: 'archive', '7z': 'archive', rar: 'archive', gz: 'archive', tar: 'archive', tgz: 'archive',
    doc: 'word', docx: 'word', odt: 'word',
    xls: 'excel', xlsx: 'excel', xlsm: 'excel', ods: 'excel',
    ppt: 'powerpoint', pptx: 'powerpoint', odp: 'powerpoint',
  };
  function fileKind(filename: string, mimeType: string): FileKind {
    if (isCalendarAttachment(filename, mimeType)) return 'calendar';
    return KIND_BY_EXTENSION[getExtension(filename)] ?? (mimeType.startsWith('image/') ? 'image' : 'file');
  }
  /** The badge on a file icon: its label and colour. */
  const KIND_BADGE: Partial<Record<FileKind, [string, string]>> = {
    pdf: ['PDF', '#c4302b'], text: ['TXT', '#5f6b7a'], archive: ['ZIP', '#8a6a1f'],
    word: ['W', '#2b579a'], excel: ['X', '#217346'], powerpoint: ['P', '#c43e1c'],
  };

  function activateAttachment(m: Email, index: number, filename: string, mimeType: string) {
    if (isCalendarAttachment(filename, mimeType) && onPreviewCalendar) {
      onPreviewCalendar(index, m);
    } else {
      openPreview(m, index);
    }
  }

  function doPreviewAttach() {
    const menu = attachMenu;
    closeAttachMenu();
    if (!menu) return;
    if (menu.calendar && onPreviewCalendar) onPreviewCalendar(menu.index, menu.email);
    else if (!menu.unsafe) openPreview(menu.email, menu.index);
  }

  function doCopyAttach() {
    if (attachMenu && !attachMenu.unsafe) onCopyAttachment?.(attachMenu.index, attachMenu.email);
    closeAttachMenu();
  }

  function doOpenAttach() {
    if (attachMenu && !attachMenu.unsafe) onOpenAttachment?.(attachMenu.index, attachMenu.email);
    closeAttachMenu();
  }

  function doSaveAttach() {
    if (attachMenu) onSaveAttachment?.(attachMenu.index, attachMenu.filename, attachMenu.email);
    closeAttachMenu();
  }

  function doSaveAllAttach() {
    if (attachMenu) onSaveAllAttachments?.(attachMenu.email);
    closeAttachMenu();
  }

  $effect(() => {
    if (!attachMenu) return;
    const onClick = () => closeAttachMenu();
    const onEsc = (ev: KeyboardEvent) => { if (ev.key === 'Escape') closeAttachMenu(); };
    window.addEventListener('click', onClick);
    window.addEventListener('keydown', onEsc);
    return () => {
      window.removeEventListener('click', onClick);
      window.removeEventListener('keydown', onEsc);
    };
  });

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  let contentEl: HTMLDivElement | undefined = $state();

  function formatAuthBadges(authResults: string): string {
    return authResults.split(/\s+/).map((part) => {
      const [proto, result] = part.split('=');
      // The sender controls these values through a forged header.
      if (!proto || !result) return escapeHtml(part);
      const cls = result === 'pass' ? 'auth-pass' : result === 'fail' || result === 'softfail' ? 'auth-fail' : 'auth-neutral';
      return `<span class="auth-badge ${cls}">${escapeHtml(proto.toUpperCase())}=${escapeHtml(result)}</span>`;
    }).join(' ');
  }

  export function focus() {
    (inConversation ? scrollEl : contentEl)?.focus();
  }

  export function scroll(delta: number) {
    const el = inConversation ? scrollEl : contentEl;
    if (el) el.scrollTop += delta;
  }

  let hoveredLink: string | null = $state(null);

  /** Build the self-contained document written into the iframe. The assembly
   *  lives in $lib/emailBody, where it stays pure and measurable. */
  function bodySrcdoc(body: string, allowRemote: boolean): string {
    const font = fonts.choice === 'system' ? undefined : { faces: fontFaces(), ...fontStacks() };
    return buildMailDocument(body, { darkMode, isJunk, allowRemote, ensureReadableTextColors, font });
  }

  // Remote content stays blocked until the reader allows it for this message, its sender or its domain.
  let remoteAllowedIds: string[] = $state([]);
  const remoteAllowedOn = (m: Email) => remoteAllowedIds.includes(m.id) || remoteImagesAlwaysAllowed(m.from.email);
  let remoteAllowed = $derived(!!email && remoteAllowedOn(email));
  const remoteBlockedOn = (m: Email) => !remoteAllowedOn(m) && !isJunk && !!m.body && hasRemoteContent(m.body);
  /** The message whose "Load images" menu is open, if any. */
  let remoteMenuFor: string | null = $state(null);

  function chooseRemote(m: Email, choice: 'message' | 'sender' | 'domain') {
    remoteMenuFor = null;
    if (choice === 'message') remoteAllowedIds = [...remoteAllowedIds, m.id];
    else if (choice === 'sender') allowSender(m.from.email);
    else allowDomain(m.from.email);
  }

  $effect(() => {
    if (!remoteMenuFor) return;
    const close = () => (remoteMenuFor = null);
    const onEsc = (ev: KeyboardEvent) => { if (ev.key === 'Escape') close(); };
    window.addEventListener('click', close);
    window.addEventListener('keydown', onEsc);
    return () => {
      window.removeEventListener('click', close);
      window.removeEventListener('keydown', onEsc);
    };
  });

  // Long To and Cc lists show their first few names until expanded; another message starts collapsed.
  const RECIPIENTS_SHOWN = 3;
  let recipientsOpenFor: string | null = $state(null);
  let recipientsOpen = $derived(!!email && recipientsOpenFor === email.id);

  /** Extract just the body content for the print-only div. It lives in the
   *  app's own document, so it is sanitised rather than inserted as received. */
  function printBody(body: string): string {
    const content = isHtmlDocument(body) ? unwrapHtmlDocument(body) : body;
    return sanitizeMailHtml(content, { allowRemote: remoteAllowed && !isJunk });
  }

  // Expose __mailRenderTrace so render timing can be switched on from the
  // devtools console in a running build. Registration only; tracing stays off
  // until enabled (and the setting persists across restarts).
  installRenderTraceConsole();
</script>

<input autocomplete="off" type="file" accept={PICTURE_ACCEPT} class="sender-picture-input" bind:this={pictureInput}
  onchange={(e) => { const input = e.currentTarget; const file = input.files?.[0]; if (file && pictureSender) onSetSenderPicture?.(pictureSender, file); input.value = ''; }} />

{#snippet recipientLine(label: string, list: Email['to'])}
  {@const hidden = list.length - RECIPIENTS_SHOWN}
  <div class="meta-to">
    {label}: {(hidden > 0 && !recipientsOpen ? list.slice(0, RECIPIENTS_SHOWN) : list).map((r) => r.name || r.email).join(', ')}
    {#if hidden > 0}
      <button type="button" class="more-recipients" aria-expanded={recipientsOpen} onclick={() => (recipientsOpenFor = recipientsOpen ? null : (email?.id ?? null))}>
        {recipientsOpen ? t('readingPane.fewerRecipients') : t('readingPane.moreRecipients', { count: hidden })}
      </button>
    {/if}
  </div>
{/snippet}

{#snippet remoteControl(m: Email)}
      {@const menuOpen = remoteMenuFor === m.id}
      <div class="remote-images">
        <button type="button" class="remote-images-btn" title={t('readingPane.remoteBlocked')} aria-haspopup="menu" aria-expanded={menuOpen} onclick={(e) => { e.stopPropagation(); remoteMenuFor = menuOpen ? null : m.id; }}>
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <rect x="3" y="4" width="18" height="16" rx="2" />
            <circle cx="9" cy="10" r="2" />
            <path d="M21 17l-5-5-9 8" />
          </svg>
          {t('readingPane.loadRemote')}
          <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg>
        </button>
        {#if menuOpen}
          <div class="remote-images-menu" role="menu">
            <button type="button" role="menuitem" class="attach-menu-item" onclick={() => chooseRemote(m, 'message')}>{t('readingPane.loadRemoteMessage')}</button>
            <button type="button" role="menuitem" class="attach-menu-item" onclick={() => chooseRemote(m, 'sender')}>{t('readingPane.loadRemoteSender', { address: m.from.email })}</button>
            <button type="button" role="menuitem" class="attach-menu-item" onclick={() => chooseRemote(m, 'domain')}>{t('readingPane.loadRemoteDomain', { domain: domainOf(m.from.email) })}</button>
          </div>
        {/if}
      </div>
{/snippet}

{#snippet starControl(m: Email)}
  {#if onToggleStar && m.folder !== 'drafts' && m.folder !== 'outbox'}
    {@const due = dueOf(m)}
    <span class="star-control">
      <button type="button" class="star-btn"
        aria-label={t(flagActionKey(m))} title={`${t(flagActionKey(m))} (Insert)`}
        onclick={(e) => { e.stopPropagation(); onToggleStar(m); }} oncontextmenu={(e) => onStarMenu?.(m, e)}>
        <FlagIcon flag={flagOf(m)} size={16} />
      </button>
      <button type="button" class="star-arrow" aria-label={t('star.remindMe')} title={t('star.remindMe')} aria-haspopup="menu" onclick={(e) => onStarMenu?.(m, e)}>
        <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 9l6 6l6-6" /></svg>
      </button>
      {#if m.isStarred && due}<span class="star-due" class:due={due.getTime() <= clockNow().getTime()}>{formatReminder(due, clockNow())}</span>{/if}
    </span>
  {/if}
{/snippet}

{#snippet dueBar(m: Email)}
  {@const due = dueOf(m)}
  {#if m.isStarred && due && due.getTime() <= clockNow().getTime()}
    <div class="reminder-due" role="status">
      <span>{t('star.due')}</span>
      <button type="button" class="part-toggle" onclick={() => onReminderDone?.(m)}>{t('star.done')}</button>
      <button type="button" class="part-toggle" aria-haspopup="menu" onclick={(e) => onStarMenu?.(m, e)}>{t('star.postpone')}</button>
    </div>
  {/if}
{/snippet}

{#snippet subjectRow(m: Email)}
  {@render dueBar(m)}
  <div class="email-subject-row">
    <h1 class="email-subject">{m.subject}</h1>
    {@render starControl(m)}
    <!-- The chat view shows the control on each card instead. -->
    {#if !inConversation && remoteBlockedOn(m)}{@render remoteControl(m)}{/if}
    {#if m.canUnsubscribe && onUnsubscribe && !unsubscribedIds.has(m.id)}
      <div class="unsubscribe">
        <button type="button" class="unsubscribe-btn" disabled={unsubscribing === m.id} aria-haspopup="dialog" aria-expanded={leaveAsk?.email.id === m.id} onclick={() => (leaveAsk?.email.id === m.id ? (leaveAsk = null) : askLeave(m))}>{t('readingPane.unsubscribe')}</button>
        {#if leaveAsk && leaveAsk.email.id === m.id}
          {@const ask = leaveAsk}
          <div class="unsubscribe-ask" role="dialog" aria-label={t('readingPane.unsubscribe')}>
            <span>{t('readingPane.unsubscribeFrom', { target: ask.target })}</span>
            <div class="unsubscribe-ask-actions">
              <button type="button" class="part-toggle" onclick={() => (leaveAsk = null)}>{t('common.cancel')}</button>
              <button type="button" class="quick-reply-send" onclick={() => leaveList(ask.email)}>{t('readingPane.unsubscribe')}</button>
            </div>
          </div>
        {/if}
      </div>
    {/if}
    {#if m.labels && m.labels.length > 0}
      <div class="email-labels" aria-label="Labels">
        {#each m.labels as label (label)}
          <button class="label-chip" type="button" onclick={() => onLabelClick?.(label)}>{label}</button>
        {/each}
      </div>
    {/if}
  </div>
{/snippet}

{#snippet viewToggle()}
  <button type="button" class="order-toggle" title={t('readingPane.toggleView')} aria-label={t('readingPane.toggleView')} aria-pressed={chatOn} onclick={toggleView}>
    <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      {#if chatOn}<path d="M21 12a8 8 0 01-11.6 7.1L4 20l1-4.6A8 8 0 1121 12z" />{:else}<path d="M4 6h16M4 12h16M4 18h10" />{/if}
    </svg>
    {chatOn ? t('readingPane.chatView') : t('readingPane.classicView')}
  </button>
{/snippet}

{#snippet allHeaders(m: Email)}
  <table class="all-headers">
    <tbody>
      <tr><td class="hdr-label">{t('readingPane.from')}</td><td class="hdr-value"><strong>{m.from.name}</strong> &lt;{m.from.email}&gt;</td></tr>
      <tr><td class="hdr-label">{t('readingPane.to')}</td><td class="hdr-value">{m.to.map((r) => r.name ? `${r.name} <${r.email}>` : r.email).join(', ')}</td></tr>
      {#if m.cc && m.cc.length > 0}
        <tr><td class="hdr-label">{t('readingPane.cc')}</td><td class="hdr-value">{m.cc.map((r) => r.name ? `${r.name} <${r.email}>` : r.email).join(', ')}</td></tr>
      {/if}
      {#if m.replyTo && m.replyTo !== m.from.email}
        <tr><td class="hdr-label">{t('readingPane.replyTo')}</td><td class="hdr-value">{m.replyTo}</td></tr>
      {/if}
      <tr><td class="hdr-label">{t('readingPane.date')}</td><td class="hdr-value">{formatFullDate(m.date)}</td></tr>
      <tr><td class="hdr-label">{t('readingPane.subject')}</td><td class="hdr-value">{m.subject}</td></tr>
      <tr><td class="hdr-label">{t('readingPane.folder')}</td><td class="hdr-value">{m.folder}</td></tr>
      {#if m.messageId}
        <tr><td class="hdr-label">{t('readingPane.messageId')}</td><td class="hdr-value hdr-mono">{m.messageId}</td></tr>
      {/if}
      {#if m.authResults}
        <tr><td class="hdr-label">{t('readingPane.auth')}</td><td class="hdr-value">{@html formatAuthBadges(m.authResults)}</td></tr>
      {/if}
    </tbody>
  </table>
{/snippet}

<!-- What a message carries besides its body: warnings, attachments, an invitation and the reply mark. -->
{#snippet messageExtras(m: Email)}
  {@const open = m.id === email?.id}
  {@const sorted = sortingLine(m)}
  {#if open && calendarLine}{@render calendarLine()}{/if}
  {#if sorted}<div class="sorting-line">{sorted}</div>{/if}
  {#if m.reactions?.length || (onReact && m.messageId && !isOwn(m) && m.folder !== 'drafts')}
    <div class="reactions">
      {#each m.reactions ?? [] as r (r.email)}
        <span class="reaction-chip" data-tooltip={r.name || r.email}>{r.emoji} {r.name || r.email}</span>
      {/each}
      {#if onReact && m.messageId && !isOwn(m) && m.folder !== 'drafts'}
        {#if reactingTo === m.id}
          {#each REACTIONS as emoji (emoji)}
            <button type="button" class="reaction-choice" aria-label={emoji} onclick={() => { reactingTo = null; onReact(m, emoji); }}>{emoji}</button>
          {/each}
        {:else}
          <button type="button" class="reaction-add" aria-label={t('readingPane.react')} data-tooltip={t('readingPane.react')} onclick={() => (reactingTo = m.id)}>
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><circle cx="11" cy="13" r="8" /><path d="M8 15s1 1.5 3 1.5 3-1.5 3-1.5M8.5 11h.01M13.5 11h.01M19 2v5M16.5 4.5h5" /></svg>
          </button>
        {/if}
      {/if}
    </div>
  {/if}
  {#if m.authResults && !(open && showAllHeaders) && !isOwn(m)}
    {@const verdict = authVerdict(m.authResults)}
    {#if verdict === 'unverified'}
      <div class="auth-unverified" data-tooltip={m.authResults}>{t('readingPane.senderUnverified')}</div>
    {:else if verdict === 'warning'}
      <div class="auth-warning" data-tooltip={m.authResults}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
          <path d="M10.29 3.86L1.82 18a2 2 0 001.71 3h16.94a2 2 0 001.71-3L13.71 3.86a2 2 0 00-3.42 0z" />
          <line x1="12" y1="9" x2="12" y2="13" />
          <line x1="12" y1="17" x2="12.01" y2="17" />
        </svg>
        <span>{t('readingPane.authWarning', { results: m.authResults })}</span>
      </div>
    {/if}
  {/if}

  {#if m.body?.startsWith(WINMAIL_CONVERTED)}
    <div class="converted-banner" role="note">
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
        <circle cx="12" cy="12" r="10" />
        <line x1="12" y1="16" x2="12" y2="12" />
        <line x1="12" y1="8" x2="12.01" y2="8" />
      </svg>
      <span>{t('readingPane.winmailConverted')} {t('readingPane.winmailAdmin')}</span>
    </div>
  {/if}

  {@const attachments = listedAttachments(m)}
  {#if attachments.length > 0}
    <div class="attachments">
      {#each attachments as attachment (attachment.index)}
        {@const a = attachment}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="attachment-chip file-chip" oncontextmenu={(e) => openAttachMenu(e, m, a.index, a.filename, a.mimeType)}>
          <button
            class="attachment-body"
            title={a.filename}
            onclick={() => activateAttachment(m, a.index, a.filename, a.mimeType)}
            onkeydown={(e) => chipKeydown(e, m, a.index, a.filename, a.mimeType)}
          >
            {@render fileIcon(fileKind(a.filename, a.mimeType))}
            <span class="attachment-text">
              <span class="attachment-name">{a.filename}</span>
              {#if a.size > 0}<span class="attachment-size">{formatBytes(a.size)}</span>{/if}
            </span>
          </button>
          <button
            class="attachment-arrow"
            aria-haspopup="menu"
            aria-label={t('readingPane.attachActions')}
            title={t('readingPane.attachActions')}
            onclick={(e) => openAttachMenu(e, m, a.index, a.filename, a.mimeType)}
          >
            <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M2 3.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" /></svg>
          </button>
        </div>
      {/each}
    </div>
  {/if}

  <!-- Draft attachments live in draftData as local file paths (nothing
       is uploaded until send), so they render from there rather than
       from the synced-attachment list, and open via the local path. -->
  {#if open && m.folder === 'drafts' && m.draftData && m.draftData.attachments.length > 0}
    <div class="attachments">
      {#each m.draftData.attachments as att, i (att.path)}
        <button
          class="attachment-chip"
          onclick={() => onOpenDraftAttachment?.(i)}
          data-tooltip={att.path}
        >
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
            <path d="M21.44 11.05l-9.19 9.19a6 6 0 01-8.49-8.49l9.19-9.19a4 4 0 015.66 5.66l-9.2 9.19a2 2 0 01-2.83-2.83l8.49-8.48" />
          </svg>
          <span class="attachment-name">{att.name}</span>
          {#if att.size > 0}
            <span class="attachment-size">{formatBytes(att.size)}</span>
          {/if}
        </button>
      {/each}
    </div>
  {/if}

  {#if open && invitationCard}{@render invitationCard()}{/if}

  {#if m.isReplied}
    {@const repliedDate = m.repliedAt ? new Date(m.repliedAt) : null}
    <div class="replied-banner">
      <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
        <polyline points="9 17 4 12 9 7" />
        <path d="M20 18v-2a4 4 0 0 0-4-4H4" />
      </svg>
      {#if repliedDate}
        {t('readingPane.repliedAt', {
          time: formatTime(repliedDate),
          date: formatRegional(repliedDate, { month: 'long', day: 'numeric', year: 'numeric' })
        })}
      {:else}
        {t('readingPane.replied')}
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet fileIcon(kind: FileKind)}
  {#if kind === 'calendar'}
    <!-- A calendar icon: this chip opens the invitation in-app, not in whatever the desktop has registered for .ics. -->
    <svg class="file-icon" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <rect x="3" y="4.5" width="18" height="16" rx="2" />
      <path d="M3 9.5h18M8 2.5v4M16 2.5v4" />
    </svg>
  {:else}
    {@const badge = KIND_BADGE[kind]}
    <svg class="file-icon" width="22" height="22" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M5 1.5h9.5L20 7v15.5H5z" fill="var(--bg-primary)" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" />
      <path d="M14.5 1.5V7H20" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" />
      {#if kind === 'image'}
        <path d="M7 19l3.5-4.5 2.5 3 2-2.5 2.5 4z" fill="#2e8b57" />
        <circle cx="10" cy="11" r="1.6" fill="#d9a400" />
      {:else if badge}
        <rect x="1.5" y="11" width={badge[0].length > 1 ? 15 : 10} height="8.5" rx="1.5" fill={badge[1]} />
        <text x={badge[0].length > 1 ? 9 : 6.5} y="17.6" text-anchor="middle" font-size="6.2" font-weight="700" font-family="Segoe UI, sans-serif" fill="#fff">{badge[0]}</text>
      {/if}
    </svg>
  {/if}
{/snippet}

{#snippet menuIcon(name: 'preview' | 'open' | 'copy' | 'save' | 'saveAll')}
  <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    {#if name === 'preview'}
      <path d="M1.5 12S5.5 5 12 5s10.5 7 10.5 7-4 7-10.5 7S1.5 12 1.5 12z" /><circle cx="12" cy="12" r="3" />
    {:else if name === 'open'}
      <path d="M14 3h7v7M21 3l-9 9" /><path d="M19 14v6a1 1 0 01-1 1H4a1 1 0 01-1-1V6a1 1 0 011-1h6" />
    {:else if name === 'copy'}
      <rect x="8" y="8" width="13" height="13" rx="2" /><path d="M16 8V4a1 1 0 00-1-1H4a1 1 0 00-1 1v11a1 1 0 001 1h4" />
    {:else if name === 'save'}
      <path d="M12 3v12M7 10l5 5 5-5" /><path d="M4 17v3a1 1 0 001 1h14a1 1 0 001-1v-3" />
    {:else}
      <path d="M12 3v9M8 8.5l4 4 4-4" /><path d="M3 14h5l1.5 2.5h5L16 14h5v6a1 1 0 01-1 1H4a1 1 0 01-1-1z" />
    {/if}
  </svg>
{/snippet}

{#snippet bodyStatus()}
  {#if loadingBody}
    <div class="body-loading">
      <svg class="spinner" width="20" height="20" viewBox="0 0 20 20">
        <circle cx="10" cy="10" r="8" fill="none" stroke="var(--border)" stroke-width="2" />
        <circle cx="10" cy="10" r="8" fill="none" stroke="var(--accent-text)" stroke-width="2" stroke-dasharray="28 22" stroke-linecap="round" />
      </svg>
      <span>{t('readingPane.loadingMessage')}</span>
    </div>
  {:else if bodyFailed}
    <div class="body-loading" role="status">
      <span>{t('readingPane.bodyUnavailable')}</span>
    </div>
  {/if}
{/snippet}

<section class="reading-pane" bind:clientHeight={paneHeight}>
  <div class="reading-pane-indicator"></div>
  {#if email && inConversation}
    <!-- A conversation reads like a chat: every message one under the other, each as tall as its content.
         Files dropped anywhere on it go to the reply box. -->
    <div class="email-content chat-drop-zone" class:pane-focused={focused}>
      {#snippet quickReply()}
        <div class="quick-reply" class:at-top={newestFirst} bind:this={replyBoxEl}>
          <div class="quick-reply-stats">
            <span>{thread.length - 1 === 1 ? t('readingPane.replyCountOne') : t('readingPane.replyCount', { count: thread.length - 1 })}</span>
            {#if lastReplyAt}<span>{t('readingPane.lastReply', { time: lastReplyAt })}</span>{/if}
          </div>
          <div class="quick-reply-box" class:drop-active={replyDropActive}>
            <div class="quick-reply-head">
              {#if replyTarget}<span class="quick-reply-subject">{replySubject(replyTarget)}</span>{/if}
              {#if replyFrom}
                <div class="quick-reply-from">
                  {#if sendAccounts.length > 1}
                    <button type="button" class="quick-reply-from-btn" aria-label={t('readingPane.sendFrom')} aria-haspopup="menu" aria-expanded={fromMenuOpen}
                      onclick={(e) => { e.stopPropagation(); replyMenuOpen = false; fromMenuOpen = !fromMenuOpen; }}>
                      {t('readingPane.replyFrom', { address: replyFrom.email })}
                      <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg>
                    </button>
                    {#if fromMenuOpen}
                      <div class="quick-reply-menu" role="menu">
                        {#each sendAccounts as a (a.id)}
                          <button type="button" role="menuitemradio" aria-checked={a.id === replyFrom.id} class="attach-menu-item" onclick={() => { replyAccountId = a.id; fromMenuOpen = false; }}>{a.email}</button>
                        {/each}
                      </div>
                    {/if}
                  {:else}
                    <span>{t('readingPane.replyFrom', { address: replyFrom.email })}</span>
                  {/if}
                </div>
              {/if}
            </div>
            {#snippet discardReply()}
              <button type="button" class="quick-reply-icon" aria-label={t('compose.discard')} title={t('compose.discard')} onclick={() => { clearReply(); replyEditor?.focus(); }}>
                <svg width="14" height="14" viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d="M10 5h4a2 2 0 1 0-4 0M8.5 5a3.5 3.5 0 1 1 7 0h5.75a.75.75 0 0 1 0 1.5h-1.32l-1.17 12.111A3.75 3.75 0 0 1 15.026 22H8.974a3.75 3.75 0 0 1-3.733-3.389L4.07 6.5H2.75a.75.75 0 0 1 0-1.5zm2 4.75a.75.75 0 0 0-1.5 0v7.5a.75.75 0 0 0 1.5 0zM14.25 9a.75.75 0 0 1 .75.75v7.5a.75.75 0 0 1-1.5 0v-7.5a.75.75 0 0 1 .75-.75m-7.516 9.467a2.25 2.25 0 0 0 2.24 2.033h6.052a2.25 2.25 0 0 0 2.24-2.033L18.424 6.5H5.576z"/></svg>
              </button>
            {/snippet}
            <div class="quick-reply-editor" style="--editor-max: {replyMax}px">
              <RichEditor
                bind:this={replyEditor}
                bind:html={replyHtml}
                variant="compact"
                toolbar={replyFormatted}
                plain={!replyFormatted}
                placeholder={replyBlocked ? t('commandBar.noReply') : replyToName ? t('readingPane.replyToName', { name: replyToName }) : t('compose.reply')}
                ariaLabel={t('compose.reply')}
                onFormatted={() => { replyFormatted = true; askPlain = false; }}
                onkeydown={replyKeydown}
                toolbarEnd={discardReply}
              />
            </div>
            {#if askPlain}
              <div class="quick-reply-ask" role="alertdialog" aria-label={t('compose.removeFormattingAsk')}>
                <span>{t('compose.removeFormattingAsk')}</span>
                <button type="button" class="part-toggle" onclick={() => (askPlain = false)}>{t('common.cancel')}</button>
                <button type="button" class="part-toggle" onclick={confirmPlain}>{t('compose.removeFormatting')}</button>
              </div>
            {/if}
            {#if heldAiDraft !== null}
              <div class="quick-reply-ask" role="alertdialog" aria-label={t('readingPane.aiDraftReplaceAsk')}>
                <span>{t('readingPane.aiDraftReplaceAsk')}</span>
                <button type="button" class="part-toggle" onclick={() => (heldAiDraft = null)}>{t('common.cancel')}</button>
                <button type="button" class="part-toggle" onclick={() => applyAiDraft(heldAiDraft ?? '')}>{t('readingPane.aiDraftReplace')}</button>
              </div>
            {/if}
            {#if replyFiles.length > 0}
              <div class="attachments">
                {#each replyFiles as f (f.path)}
                  <span class="attachment-chip" data-tooltip={f.path}>
                    <span class="attachment-name">{f.name}</span>
                    <button type="button" class="quick-reply-icon" aria-label={t('compose.removeAttachment', { name: f.name })} title={t('compose.removeAttachment', { name: f.name })}
                      onclick={() => (replyFiles = replyFiles.filter((x) => x.path !== f.path))}>
                      <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18" /></svg>
                    </button>
                  </span>
                {/each}
              </div>
            {/if}
            <div class="quick-reply-actions">
              <button type="button" class="quick-reply-icon" class:active={replyFormatted} aria-pressed={replyFormatted} aria-label={t('compose.formattedText')} title={t('compose.formattedText')} onclick={toggleFormatted}>
                <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M3 18l5-13 5 13M5 13.5h6" />
                  <path d="M14.5 19.5l.6-2.6 5.6-5.6a1.4 1.4 0 0 1 2 2l-5.6 5.6z" />
                </svg>
              </button>
              <button type="button" class="quick-reply-icon" aria-label={t('compose.attachFiles')} title={t('compose.attachFiles')} onclick={attachReplyFiles}>
                <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M12 5v14M5 12h14" /></svg>
              </button>
              <button type="button" class="quick-reply-icon" aria-label={t('readingPane.replyInFullEditor')} title={t('readingPane.replyInFullEditor')} onclick={openFullReply} disabled={replyBlocked}>
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M14 4h6v6M10 20H4v-6M20 4l-7 7M4 20l7-7" /></svg>
              </button>
              {#if aiDraftEnabled && !replyBlocked}
                <button type="button" class="quick-reply-icon" class:busy={aiDraftBusy} aria-busy={aiDraftBusy} aria-disabled={aiDraftBusy} aria-label={t('compose.aiDraft')} title={t('commandBar.aiDraft')} onclick={requestAiDraft}>
                  <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d="M9.5 3.25a.75.75 0 0 1 .71.51l1.06 3.14a4 4 0 0 0 2.5 2.5l3.14 1.06a.75.75 0 0 1 0 1.42l-3.14 1.06a4 4 0 0 0-2.5 2.5l-1.06 3.14a.75.75 0 0 1-1.42 0l-1.06-3.14a4 4 0 0 0-2.5-2.5L1.59 11.88a.75.75 0 0 1 0-1.42l3.14-1.06a4 4 0 0 0 2.5-2.5L8.29 3.76a.75.75 0 0 1 .71-.51m8 10.5a.75.75 0 0 1 .71.51l.49 1.45a2 2 0 0 0 1.24 1.24l1.45.49a.75.75 0 0 1 0 1.42l-1.45.49a2 2 0 0 0-1.24 1.24l-.49 1.45a.75.75 0 0 1-1.42 0l-.49-1.45a2 2 0 0 0-1.24-1.24l-1.45-.49a.75.75 0 0 1 0-1.42l1.45-.49a2 2 0 0 0 1.24-1.24l.49-1.45a.75.75 0 0 1 .71-.51"/></svg>
                </button>
              {/if}
              <span class="quick-reply-spacer"></span>
              <div class="quick-reply-split">
                <button type="button" class="quick-reply-send" disabled={!canQuickReply} data-tooltip={replyBlocked ? t('commandBar.noReply') : undefined} onclick={sendQuickReply}>{replyAll ? t('compose.replyAll') : t('compose.reply')}</button>
                <button type="button" class="quick-reply-send quick-reply-caret" aria-label={t('readingPane.replyChoice')} aria-haspopup="menu" aria-expanded={replyMenuOpen}
                  onclick={(e) => { e.stopPropagation(); fromMenuOpen = false; replyMenuOpen = !replyMenuOpen; }}>
                  <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg>
                </button>
                {#if replyMenuOpen}
                  <div class="quick-reply-menu quick-reply-menu-end" role="menu">
                    <button type="button" role="menuitemradio" aria-checked={replyAll} class="attach-menu-item" onclick={() => { replyAll = true; replyMenuOpen = false; }}>{t('compose.replyAll')}</button>
                    <button type="button" role="menuitemradio" aria-checked={!replyAll} class="attach-menu-item" onclick={() => { replyAll = false; replyMenuOpen = false; }}>{t('compose.reply')}</button>
                  </div>
                {/if}
              </div>
            </div>
          </div>
        </div>
      {/snippet}
      <div class="conversation-top">
        <div class="conversation-summary-row">
          <div class="conversation-summary">{summary}</div>
          {@render viewToggle()}
          {#if unreadInThread.length > 0 && onMarkRead}
            <button type="button" class="order-toggle" onclick={() => onMarkRead(unreadInThread)}>{t('readingPane.markAllRead')}</button>
          {/if}
          {#if onToggleOrder}
            <button type="button" class="order-toggle" onclick={onToggleOrder}>
              <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M7 4v16M3 16l4 4 4-4M17 20V4M13 8l4-4 4 4" />
              </svg>
              {newestFirst ? t('readingPane.newestFirst') : t('readingPane.oldestFirst')}
            </button>
          {/if}
        </div>
        {@render subjectRow(email)}
      </div>
      {#if newestFirst}{@render quickReply()}{/if}
      {#snippet pendingBubbles()}
        {#each shownPending as p (p.id)}
          <article class="message-card sent" class:pending={!p.sent} aria-busy={!p.sent}>
            {#if p.remaining !== null && p.total}
              {#key p.total}<SendCountdownLine total={p.total} remaining={p.remaining} />{/key}
            {/if}
            <div class="card-head">
              <span class="card-who"><span class="bubble-direction">{t('readingPane.directionSent')}</span></span>
              {#if p.remaining !== null}
                <span class="conversation-date">{t('sendDelay.sending', { seconds: p.remaining })}</span>
                <button type="button" class="part-toggle" onclick={() => onUndoPending?.()}>{t('sendDelay.cancel')}</button>
                {#if onSendPendingNow}
                  <button type="button" class="part-toggle" title={t('sendDelay.sendNowShortcut')} onclick={() => onSendPendingNow()}>{t('sendDelay.sendNow')}</button>
                {/if}
              {/if}
            </div>
            {#if p.html}
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
              <div class="pending-text formatted" onclick={pendingLinkClick}>{@html sanitizeMailHtml(p.html)}</div>
            {:else}
              <div class="pending-text">{p.text}</div>
            {/if}
          </article>
        {/each}
      {/snippet}
      <div class="conversation-scroll" bind:this={scrollEl} onscroll={trackNewest} tabindex="-1" role="feed" aria-label={t('readingPane.conversation')}>
        {#if newestFirst}{@render pendingBubbles()}{/if}
        {#each orderedConversation as m (m.id)}
          {@const own = isOwn(m)}
          {@const open = m.id === email.id}
          {@const learned = learnedSignature(m.from.email)}
          {@const parts = m.body ? splitBody(m.body, senderOf(m), learned) : null}
          {@const stripped = !!parts && (parts.quoted !== '' || parts.signature !== '')}
          {@const shown = showFor(m.id)}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
          <article class="message-card" class:sent={own} class:received={!own} class:open class:unread={!m.isRead} use:watchCard={m.id} style="--contact-colour: {contactColour(m.from.email)}" aria-current={open}
            onclick={() => { if (!m.isRead) onMarkRead?.([m]); }}>
            <div class="card-head">
              {#if !own}
                <button type="button" class="meta-avatar card-avatar avatar-button" style="background-color: {contactColour(m.from.email)}"
                  data-tooltip={t('contacts.addPhoto')} aria-label={t('contacts.addPhoto')}
                  onclick={(e) => pickSenderPicture(e, m.from)}>
                  {#if m.from.photoUrl}<img class="meta-avatar-img" src={m.from.photoUrl} alt="" />{:else}{m.from.initials}{/if}
                </button>
              {/if}
              <button type="button" class="card-who" onclick={() => onSelectMessage?.(m)}>
                <span class="bubble-direction">{own ? t('readingPane.directionSent') : senderName(m)}</span>
                <span class="bubble-recipients">{t('readingPane.to')}: {recipientNames(m)}</span>
              </button>
              <span class="conversation-date">{formatFullDate(m.date)}</span>
              {#if m.id !== email.id}{@render starControl(m)}{/if}
              {#if stripped}
                <button
                  type="button"
                  class="full-message-btn"
                  class:active={shown.full}
                  aria-pressed={shown.full}
                  aria-label={t('readingPane.showFullMessage')}
                  title={t('readingPane.showFullMessage')}
                  onclick={() => toggleShown(m.id, 'full')}
                >
                  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="M4 9V4h5M20 15v5h-5M4 4l6 6M20 20l-6-6" />
                  </svg>
                </button>
              {/if}
            </div>
            {#if open && showAllHeaders}<div class="card-headers">{@render allHeaders(m)}</div>{/if}
            <div class="card-extras">{#if remoteBlockedOn(m)}{@render remoteControl(m)}{/if}{@render messageExtras(m)}</div>
            {#if m.body && parts}
              <div class="card-body" class:inverted={darkMode}>
                <MailBodyFrame
                  html={bodySrcdoc(stripped ? visibleBody(m.body, shown, senderOf(m), learned) : m.body, remoteAllowedOn(m))}
                  {darkMode}
                  onFocus={() => onFocus?.()}
                  onHoverLink={(href) => (hoveredLink = href)}
                  {onMailto}
                />
              </div>
              {#if open}<div class="print-body">{@html printBody(m.body)}</div>{/if}
              {#if stripped && !shown.full}
                <div class="part-toggles">
                  {#if parts.signature}
                    <button type="button" class="part-toggle" aria-pressed={shown.signature} onclick={() => toggleShown(m.id, 'signature')}>
                      {shown.signature ? t('readingPane.hideSignature') : t('readingPane.showSignature')}
                    </button>
                  {/if}
                  {#if parts.quoted}
                    <button type="button" class="part-toggle" aria-pressed={shown.quoted} onclick={() => toggleShown(m.id, 'quoted')}>
                      {shown.quoted ? t('readingPane.hideQuoted') : t('readingPane.showQuoted')}
                    </button>
                  {/if}
                </div>
              {/if}
            {:else if open && (loadingBody || bodyFailed)}
              {@render bodyStatus()}
            {:else}
              <p class="card-preview">{m.preview}</p>
            {/if}
          </article>
        {/each}
        {#if !newestFirst}{@render pendingBubbles()}{/if}
        <div class="conversation-end" aria-hidden="true"></div>
      </div>
      {#if !newestFirst}{@render quickReply()}{/if}
    </div>
    {#if hoveredLink}
      <div class="link-tooltip">{hoveredLink}</div>
    {/if}
  {:else if email}
    <!-- Email Content -->
    <div class="email-content" class:pane-focused={focused}>
      <!-- Header -->
      <div class="email-header">
        {#if isThread}
          <div class="conversation-summary-row">
            <span class="conversation-summary"></span>
            {@render viewToggle()}
          </div>
        {/if}
        {@render subjectRow(email)}

        {#if showAllHeaders}
          {@render allHeaders(email)}
        {:else}
          <div class="email-meta">
            <button type="button" class="meta-avatar avatar-button" style="background-color: {contactColour(email.from.email)}"
              data-tooltip={t('contacts.addPhoto')} aria-label={t('contacts.addPhoto')}
              onclick={(e) => pickSenderPicture(e, email.from)}>
              {#if email.from.photoUrl}
                <img class="meta-avatar-img" src={email.from.photoUrl} alt={email.from.name} />
              {:else}
                {email.from.initials}
              {/if}
            </button>
            <div class="meta-details">
              <div class="meta-from">
                <strong>{email.from.name}</strong>
                <span class="meta-email">&lt;{email.from.email}&gt;</span>
              </div>
              {@render recipientLine(t('readingPane.to'), email.to)}
              {#if email.cc && email.cc.length > 0}
                {@render recipientLine(t('readingPane.cc'), email.cc)}
              {/if}
            </div>
            <div class="meta-date">
              {formatFullDate(email.date)}
            </div>
          </div>
        {/if}

        {@render messageExtras(email)}
      </div>

      <!-- Divider -->
      <hr class="divider" />

      <!-- Body -->
      <!-- The scroller, and the element the dark-theme invert hangs on. Its box is
           viewport-sized, which is the whole point: a filter over the full mail was
           ~9400px of surface on a 2x display, which WebKitGTK either failed to paint
           or re-rasterized on every unrelated repaint. See .email-scroll.inverted. -->
      <div class="email-scroll" bind:this={contentEl} class:inverted={darkMode}>
        <div class="email-body">
          {#if !email.body && (loadingBody || bodyFailed)}
            {@render bodyStatus()}
          {:else}
            {#if email.body}
              <MailBodyFrame html={bodySrcdoc(email.body, remoteAllowed)} {darkMode} onFocus={() => onFocus?.()} onHoverLink={(href) => (hoveredLink = href)} {onMailto} />
            {/if}
            <!-- Print-only: render body directly in DOM so it paginates correctly
                 (iframes can't break across pages). Hidden on screen, visible in print. -->
            <div class="print-body">{@html printBody(email.body)}</div>
          {/if}
        </div>
      </div>
    </div>
    {#if hoveredLink}
      <div class="link-tooltip">{hoveredLink}</div>
    {/if}
  {:else if multiSelectCount > 1}
    <!-- Multi-select: blank pane -->
    <div class="no-selection"></div>
  {:else}
    <!-- No Email Selected -->
    <div class="no-selection">
      <svg width="64" height="64" viewBox="0 0 24 24" fill="none" stroke="var(--text-tertiary)" stroke-width="0.75" stroke-linecap="round" stroke-linejoin="round">
        <rect x="2" y="4" width="20" height="16" rx="2" />
        <path d="M2 7l10 6 10-6" />
      </svg>
      <p class="no-selection-title">{t('readingPane.selectMessage')}</p>
      <p class="no-selection-subtitle">{t('readingPane.selectMessageHint')}</p>
    </div>
  {/if}
  {#if attachMenu}
    {@const previewable = attachMenu.calendar ? !!onPreviewCalendar : !attachMenu.unsafe}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="attach-context-menu" role="menu" tabindex="-1" bind:this={attachMenuEl}
      style="left: {attachMenu.x}px; top: {attachMenu.y}px;"
      onkeydown={attachMenuKeydown} onclick={(e) => e.stopPropagation()}>
      <button class="attach-menu-item" role="menuitem" onclick={doPreviewAttach} disabled={!previewable}>{@render menuIcon('preview')}{t('readingPane.attachPreview')}</button>
      <button class="attach-menu-item" role="menuitem" onclick={doOpenAttach} disabled={attachMenu.unsafe || !onOpenAttachment}>{@render menuIcon('open')}{t('readingPane.attachOpen')}</button>
      <button class="attach-menu-item" role="menuitem" onclick={doCopyAttach} disabled={attachMenu.unsafe || !onCopyAttachment}>{@render menuIcon('copy')}{t('readingPane.attachCopy')}</button>
      <button class="attach-menu-item" role="menuitem" onclick={doSaveAttach} disabled={!onSaveAttachment}>{@render menuIcon('save')}{t('readingPane.attachSaveAs')}</button>
      {#if listedAttachments(attachMenu.email).length > 1 && onSaveAllAttachments}
        <div class="attach-menu-divider" role="separator"></div>
        <button class="attach-menu-item" role="menuitem" onclick={doSaveAllAttach}>{@render menuIcon('saveAll')}{t('readingPane.attachSaveAll')}</button>
      {/if}
    </div>
  {/if}
  {#if preview && onLoadAttachment}
    {@const shown = preview}
    <AttachmentPreview
      attachments={shown.list}
      start={shown.start}
      load={(i) => onLoadAttachment(i, shown.email)}
      onOpen={(i) => onOpenAttachment?.(i, shown.email)}
      onSave={(i, name) => onSaveAttachment?.(i, name, shown.email)}
      onCopy={onCopyAttachment ? (i) => onCopyAttachment(i, shown.email) : undefined}
      onClose={() => (preview = null)}
    />
  {/if}
</section>

<style>
  .sender-picture-input {
    display: none;
  }

  .avatar-button {
    padding: 0;
    border: none;
    cursor: pointer;
  }

  .reading-pane {
    flex: 1;
    background: var(--bg-primary);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    min-width: 300px;
    position: relative;
  }

  .reading-pane-indicator {
    height: 4px;
    width: 80px;
    padding: 0;
  }

  .reading-pane:has(.pane-focused) .reading-pane-indicator {
    background: var(--accent-active);
    z-index: 1;
  }

  /* ── Email Content ── */
  /* Pins the header: this column no longer scrolls, .email-scroll inside it does. */
  .email-content {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    outline: none;
  }

  .conversation-top {
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 16px 10px;
    border-bottom: 1px solid var(--border-light);
  }

  .conversation-summary-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .conversation-summary {
    flex: 1;
    min-width: 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .order-toggle {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    font-size: 12px;
    color: var(--text-secondary);
    border: 1px solid var(--border);
    border-radius: 10px;
  }

  .order-toggle:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .conversation-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    outline: none;
    padding: 4px 0 0;
  }

  /* The gap after the last card, kept as an element: scrolling to the end always takes it in. */
  .conversation-end {
    height: 12px;
  }

  /* Each message is as tall as its content and at most 80 % of the width. The user's own sit on the
     right with a faint accent tint; received ones on the left with the sender's contact colour on their edge. */
  .message-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 80%;
    margin: 10px 16px 0;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--bg-primary);
  }

  .message-card.received {
    margin-right: auto;
    border-left: 3px solid var(--contact-colour);
  }

  .message-card.sent {
    margin-left: auto;
    background: color-mix(in srgb, var(--accent) 6%, var(--bg-primary));
  }

  /* One colour per card in every state: the ring of an open received card is the contact's colour. */
  .message-card.open {
    box-shadow: 0 0 0 1px var(--accent-active, var(--accent));
  }

  .message-card.received.open {
    box-shadow: 0 0 0 1px var(--contact-colour);
  }

  .card-head {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    font-size: 13px;
    color: var(--text-primary);
  }

  .meta-avatar.card-avatar {
    width: 28px;
    height: 28px;
    font-size: 11px;
  }

  .card-who {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 10px;
    text-align: left;
    color: inherit;
  }

  .card-who:hover .bubble-direction {
    text-decoration: underline;
  }

  /* Unread changes no border, so the card keeps its colour and size: bold name and date, and a dot. */
  .message-card.unread {
    cursor: pointer;
  }
  .message-card.unread .bubble-direction,
  .message-card.unread .conversation-date {
    font-weight: 700;
  }
  .message-card.unread .bubble-direction::before {
    content: '';
    display: inline-block;
    width: 7px;
    height: 7px;
    margin-right: 6px;
    border-radius: 50%;
    background: var(--accent);
    vertical-align: middle;
  }
  .bubble-direction {
    font-weight: 600;
    flex-shrink: 0;
  }

  .bubble-recipients {
    min-width: 0;
    font-size: 12px;
    color: var(--text-secondary);
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .card-extras {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .card-extras:empty {
    display: none;
  }

  .card-extras .remote-images {
    align-self: flex-start;
  }

  .card-extras .remote-images-menu {
    right: auto;
    left: 0;
  }

  /* The dark-theme invert for one message's body. A short box in a conversation; see .email-scroll.inverted. */
  .card-body.inverted {
    filter: invert(0.9) hue-rotate(170deg);
  }

  .card-preview {
    font-size: 13px;
    color: var(--text-secondary);
  }

  .full-message-btn {
    flex-shrink: 0;
    width: 26px;
    height: 26px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 6px;
    color: var(--text-secondary);
  }

  .full-message-btn:hover,
  .full-message-btn.active {
    background: var(--bg-hover);
    color: var(--accent-text);
  }

  .part-toggles {
    display: flex;
    gap: 8px;
  }

  .part-toggle {
    padding: 2px 8px;
    font-size: 12px;
    color: var(--text-secondary);
    border: 1px solid var(--border);
    border-radius: 10px;
  }

  .part-toggle:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .conversation-date {
    flex-shrink: 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .quick-reply {
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 16px 12px;
    border-top: 1px solid var(--border-light);
  }

  .quick-reply.at-top {
    border-top: none;
    border-bottom: 1px solid var(--border-light);
  }

  .quick-reply-stats {
    display: flex;
    gap: 12px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .quick-reply-box {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-primary);
  }

  /* Files are being dragged over the chat view: they will land here. */
  .quick-reply-box.drop-active {
    border-color: var(--accent);
    outline: 2px dashed var(--accent);
    outline-offset: 2px;
    background: color-mix(in srgb, var(--accent) 8%, var(--bg-primary));
  }

  .quick-reply-box:focus-within {
    border-color: var(--accent);
  }

  .quick-reply-head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .quick-reply-subject {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-primary);
  }

  .quick-reply-from {
    position: relative;
    flex-shrink: 0;
  }

  .quick-reply-from-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .quick-reply-from-btn:hover {
    color: var(--text-primary);
  }

  .quick-reply-menu {
    position: absolute;
    top: 100%;
    left: 0;
    z-index: 20;
    min-width: 180px;
    padding: 4px 0;
    background: var(--bg-primary);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.15);
  }

  .quick-reply.at-top .quick-reply-menu-end,
  .quick-reply-menu-end {
    left: auto;
    right: 0;
  }

  .quick-reply:not(.at-top) .quick-reply-menu {
    top: auto;
    bottom: 100%;
  }

  .message-card.pending {
    position: relative;
    border-style: dashed;
    border-color: var(--accent);
  }

  .pending-text {
    font-size: 13px;
    color: var(--text-primary);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .pending-text.formatted {
    white-space: normal;
  }

  .pending-text.formatted :global(img) {
    max-width: 100%;
    height: auto;
  }

  .pending-text.formatted :global(ul) { list-style: disc; padding-left: 24px; }
  .pending-text.formatted :global(ol) { list-style: decimal; padding-left: 24px; }

  .quick-reply-ask {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .quick-reply-icon.active {
    background: var(--bg-hover);
    color: var(--accent-text, var(--accent));
  }

  .quick-reply-icon.busy {
    color: var(--accent-text, var(--accent));
    cursor: progress;
  }

  .quick-reply-icon.busy svg {
    animation: spin 1.2s linear infinite;
  }

  .quick-reply-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .quick-reply-spacer {
    flex: 1;
  }

  .quick-reply-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 4px;
    border-radius: 6px;
    color: var(--text-secondary);
  }

  .quick-reply-icon:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .quick-reply-split {
    position: relative;
    display: inline-flex;
  }

  .quick-reply-send {
    padding: 5px 12px;
    font-size: 12px;
    border-radius: 6px;
    border: 1px solid var(--accent);
    background: var(--accent);
    color: var(--text-on-accent, white);
  }

  .quick-reply-split .quick-reply-send:first-child {
    border-radius: 6px 0 0 6px;
  }

  .quick-reply-send.quick-reply-caret {
    padding: 5px 6px;
    border-radius: 0 6px 6px 0;
    border-left-color: color-mix(in srgb, var(--text-on-accent, white) 40%, var(--accent));
  }

  .quick-reply-send:disabled {
    opacity: 0.5;
    cursor: default;
  }

  @media print {
    .conversation-top,
    .conversation-summary-row,
    .quick-reply,
    .message-card:not(.open) {
      display: none !important;
    }
    .conversation-scroll {
      overflow: visible !important;
    }
    .card-body.inverted {
      filter: none !important;
    }
  }

  .email-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    outline: none;
  }

  /* Dark theme's document-wide invert.
     It hangs here, on the scroller, and that is load-bearing. A filter applies
     to the element's painted box, and this box is clipped to the viewport — so
     however tall the mail is, WebKit only ever filters a screenful. Hung on the
     mail instead it covers the whole message: a Medium digest is ~4700px, or
     ~9400px of surface on a 2x display, and past some size WebKitGTK stops
     painting most of it and never invalidates it — the mail goes blank until
     something forces a real repaint. Hung on the iframe element from the parent
     document it paints correctly but is re-rasterized by every unrelated repaint
     in the app, so hovering the message list visibly blinks the mail. Confirmed
     in that order on WebKitGTK 2.52; buildMailDocument's darkCss has the detail.
     The threshold tracks the pane's area, so it appears only when the window is
     large — alone on a sway workspace, not tiled.
     Must stay the inverse of the per-image counter-filter darkCss emits inside
     the document; the pair is what leaves pictures as authored.
     The backdrop is not affected by a filter, so the pane's own background still
     shows through unfiltered around the mail. */
  .email-scroll.inverted {
    filter: invert(0.9) hue-rotate(170deg);
  }

  /* The scrollbar is painted as part of the filtered element, so it has to be
     authored pre-inverted to come out looking like the app's. */
  .email-scroll.inverted::-webkit-scrollbar-thumb {
    background: rgba(0, 0, 0, 0.15);
  }

  .email-scroll.inverted::-webkit-scrollbar-thumb:hover {
    background: rgba(0, 0, 0, 0.25);
  }

  /* ── Header ── */
  .email-header {
    flex-shrink: 0;
    max-width: 1000px;
    display: flex;
    flex-direction: column;
    gap: 15px;
    padding: 16px 32px;
  }

  .reactions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
    margin: 2px 0 6px;
  }

  .reaction-chip,
  .reaction-choice,
  .reaction-add {
    display: inline-flex;
    align-items: center;
    height: 22px;
    padding: 0 8px;
    border-radius: 11px;
    border: 1px solid var(--border);
    background: var(--bg-secondary);
    color: var(--text-secondary);
    font-size: 12px;
  }

  .reaction-choice,
  .reaction-add {
    cursor: pointer;
  }

  .reaction-choice:hover,
  .reaction-add:hover {
    background: var(--bg-hover);
  }

  .sorting-line {
    font-size: 12px;
    color: var(--text-tertiary, var(--text-secondary));
    margin: 2px 0 6px;
  }

  .email-subject-row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .star-control {
    display: inline-flex;
    align-items: center;
    flex: none;
    gap: 2px;
  }

  .star-btn,
  .star-arrow {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 3px;
    border-radius: 4px;
    color: var(--text-secondary);
  }

  .star-btn:hover,
  .star-arrow:hover {
    background: var(--bg-hover);
  }

  .star-due {
    margin-left: 4px;
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .star-due.due,
  .reminder-due {
    color: #d13438;
  }

  .reminder-due {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 6px;
    font-size: 12.5px;
    font-weight: 600;
  }

  .email-subject {
    flex: 1 1 auto;
    min-width: 0;
    font-size: 20px;
    font-weight: 600;
    line-height: 1.3;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-primary);
  }

  .unsubscribe-btn {
    flex: 0 0 auto;
    padding: 2px 6px;
    font-size: 12px;
    color: var(--accent-text);
    border-radius: 4px;
    white-space: nowrap;
  }

  .unsubscribe-btn:hover:not(:disabled) {
    text-decoration: underline;
  }

  .unsubscribe-btn:disabled {
    opacity: 0.5;
  }

  .unsubscribe {
    position: relative;
    flex: 0 0 auto;
  }

  .unsubscribe-ask {
    position: absolute;
    right: 0;
    top: calc(100% + 4px);
    z-index: 1000;
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 220px;
    padding: 10px 12px;
    font-size: 12px;
    color: var(--text-primary);
    background: var(--bg-primary);
    border: 1px solid var(--border-light);
    border-radius: 6px;
    box-shadow: var(--shadow-md, 0 8px 32px rgba(0, 0, 0, 0.18));
  }

  .unsubscribe-ask-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  @media print {
    .unsubscribe-btn {
      display: none;
    }
  }

  .email-labels {
    flex: 0 1 auto;
    display: flex;
    flex-wrap: nowrap;
    gap: 4px;
    overflow: hidden;
  }
  .label-chip {
    display: inline-flex;
    align-items: center;
    height: 20px;
    padding: 0 8px;
    border-radius: 8px;
    font-size: 11px;
    font-weight: 500;
    color: var(--text-secondary);
    background: var(--bg-hover);
    border: 1px solid var(--border-subtle);
    cursor: pointer;
    line-height: 1;
    white-space: nowrap;
  }
  .label-chip:hover {
    background: var(--bg-hover-strong, var(--bg-hover));
    color: var(--text-primary);
  }

  .email-meta {
    display: flex;
    align-items: flex-start;
    gap: 12px;
  }

  .meta-avatar {
    width: 40px;
    height: 40px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 14px;
    font-weight: 600;
    color: white;
    flex-shrink: 0;
    overflow: hidden;
  }

  .meta-avatar-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: 50%;
  }

  .meta-details {
    flex: 1;
    min-width: 0;
  }

  .meta-from {
    font-size: 14px;
    line-height: 1.4;
  }

  .meta-from strong {
    font-family: var(--font-heading, inherit);
    font-weight: 600;
    color: var(--text-primary);
  }

  .meta-email {
    color: var(--text-tertiary);
    font-size: 12px;
    margin-left: 4px;
  }

  .meta-to {
    font-size: 12px;
    color: var(--text-secondary);
    margin-top: 2px;
  }

  .more-recipients {
    border: none;
    background: none;
    padding: 0 2px;
    font: inherit;
    color: var(--accent-text);
    cursor: pointer;
  }

  .more-recipients:hover {
    text-decoration: underline;
  }

  .meta-date {
    font-size: 12px;
    color: var(--text-tertiary);
    white-space: nowrap;
    flex-shrink: 0;
    margin-top: 2px;
  }

  /* ── All Headers ── */
  .all-headers {
    border-collapse: collapse;
    font-size: 13px;
    background: var(--bg-secondary);
    border-radius: 6px;
    overflow: hidden;
  }

  .all-headers tr + tr {
    border-top: 1px solid var(--border-light);
  }

  .hdr-label {
    padding: 5px 10px;
    font-weight: 600;
    color: var(--text-secondary);
    white-space: nowrap;
    width: 1%;
    vertical-align: top;
  }

  .hdr-value {
    padding: 5px 10px 5px 0;
    color: var(--text-primary);
    word-break: break-word;
  }
  
  .hdr-mono {
    font-family: monospace;
    font-size: 11px;
    color: var(--text-secondary);
  }

  /* ── Auth badges ── */
  :global(.auth-badge) {
    display: inline-block;
    padding: 1px 6px;
    border-radius: 3px;
    font-size: 11px;
    font-weight: 600;
    font-family: monospace;
    margin-right: 4px;
  }
  :global(.auth-pass) {
    background: rgba(34, 197, 94, 0.15);
    color: #16a34a;
  }
  :global(.auth-fail) {
    background: rgba(239, 68, 68, 0.15);
    color: #dc2626;
  }
  :global(.auth-neutral) {
    background: rgba(234, 179, 8, 0.15);
    color: #ca8a04;
  }

  .auth-warning {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 10px;
    border-radius: 6px;
    font-size: 12px;
    font-weight: 500;
    background: #e0bc1b;
    color: #222;
  }

  .converted-banner svg { flex-shrink: 0; }

  .auth-warning svg {
    flex-shrink: 0;
  }

  .auth-unverified {
    padding: 4px 10px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  /* ── Replied banner ── */
  .replied-banner, .converted-banner {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 10px;
    border-radius: 6px;
    font-size: 12px;
    background: color-mix(in srgb, #e0bc1b 15%, transparent);
    color: var(--text-secondary);
  }


  /* ── Attachments ── */
  .attachments {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .attachment-chip {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    background: var(--bg-tertiary);
    border: 1px solid var(--border-light);
    border-radius: 4px;
    font-size: 12px;
    color: var(--text-primary);
    cursor: pointer;
    transition: background 0.1s;
    font-family: inherit;
  }

  .attachment-name {
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .attachment-size {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .attachment-chip:hover {
    background: var(--bg-hover);
  }

  /* A received attachment: icon, name over size, and a split-off arrow that opens the actions menu. */
  .file-chip {
    padding: 0;
    gap: 0;
    align-items: stretch;
    cursor: default;
  }

  .file-chip:hover {
    background: var(--bg-tertiary);
  }

  .attachment-body,
  .attachment-arrow {
    display: flex;
    align-items: center;
    color: inherit;
    background: none;
    border: none;
    font-family: inherit;
    cursor: pointer;
  }

  .attachment-body {
    gap: 8px;
    padding: 5px 10px 5px 8px;
    min-width: 0;
    text-align: left;
    border-radius: 3px 0 0 3px;
  }

  .attachment-arrow {
    padding: 0 8px;
    border-left: 1px solid var(--border-light);
    border-radius: 0 3px 3px 0;
    color: var(--text-secondary);
  }

  .attachment-body:hover,
  .attachment-arrow:hover,
  .attachment-arrow[aria-haspopup]:focus-visible {
    background: var(--bg-hover);
  }

  .attachment-body:focus-visible,
  .attachment-arrow:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }

  .attachment-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.3;
  }

  .attachment-text .attachment-size {
    font-size: 11px;
  }

  .file-icon {
    flex-shrink: 0;
    color: var(--text-secondary);
  }

  .attach-context-menu .attach-menu-item {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 12px;
    font-size: 13px;
  }

  .attach-context-menu .attach-menu-item:focus-visible {
    outline: none;
    background: var(--bg-hover);
  }

  .attach-menu-divider {
    height: 1px;
    margin: 4px 0;
    background: var(--border-light);
  }

  .attach-context-menu {
    position: fixed;
    padding: 4px;
    outline: none;
    min-width: 160px;
    background: var(--bg-primary);
    border: 1px solid var(--border-light);
    border-radius: 6px;
    box-shadow: var(--shadow-md, 0 8px 32px rgba(0, 0, 0, 0.18));
    z-index: 1000;
  }

  .attach-menu-item {
    width: 100%;
    text-align: left;
    border-radius: 4px;
    padding: 6px 10px;
    font-size: 12px;
    color: var(--text-primary);
    background: none;
    border: none;
    cursor: pointer;
    font-family: inherit;
  }

  .attach-menu-item:hover:not(:disabled) {
    background: var(--bg-hover);
  }

  .attach-menu-item:disabled {
    color: color-mix(in srgb, var(--text-primary) 40%, transparent);
    cursor: default;
  }

  /* ── Divider ── */
  .divider {
    flex-shrink: 0;
    border: none;
    border-top: 1px solid var(--border-light);
    margin-left: 32px;
    margin-right: 32px;
    margin-bottom: 12px;
    max-width: 940px;
  }

  /* ── Body ── */
  .email-body {
    font-size: 14px;
    line-height: 1.65;
    color: var(--text-primary);
    flex: 1;
    padding: 0 24px;
    min-height: 0;
    max-width: 1080px;
  }

  .remote-images {
    position: relative;
    flex: 0 0 auto;
  }

  .remote-images-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 10px;
    border: 1px solid var(--accent);
    border-radius: 6px;
    background: color-mix(in srgb, var(--accent) 12%, var(--bg-primary));
    color: var(--text-primary);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
    white-space: nowrap;
  }

  .remote-images-btn:hover {
    background: color-mix(in srgb, var(--accent) 22%, var(--bg-primary));
  }

  .remote-images-menu {
    position: absolute;
    right: 0;
    top: calc(100% + 4px);
    min-width: 220px;
    padding: 4px;
    background: var(--bg-primary);
    border: 1px solid var(--border-light);
    border-radius: 6px;
    box-shadow: var(--shadow-md, 0 8px 32px rgba(0, 0, 0, 0.18));
    z-index: 1000;
  }

  .remote-images-menu .attach-menu-item {
    white-space: nowrap;
  }

  @media print {
    .remote-images {
      display: none;
    }
  }

  /* Print-only body: rendered directly in the DOM so content paginates.
     Hidden on screen; the iframe is hidden in print (see app.css). */
  .print-body {
    display: none;
  }

  @media print {
    .print-body {
      display: block !important;
      font-family: -apple-system, Segoe UI, Roboto, Helvetica, Arial, sans-serif;
      font-size: 14px;
      line-height: 1.65;
      color: #242424;
      overflow-wrap: break-word;
    }
    .print-body :global(img) {
      max-width: 100%;
      height: auto;
    }
  }

  .body-loading {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-secondary);
    font-size: 13px;
    padding: 12px 0;
  }

  .spinner {
    animation: spin 1s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  /* ── Link Tooltip ── */
  .link-tooltip {
    position: absolute;
    bottom: 0;
    left: 0;
    max-width: 80%;
    padding: 4px 10px;
    background: var(--bg-tertiary);
    border-top: 1px solid var(--border-light);
    border-right: 1px solid var(--border-light);
    border-top-right-radius: 6px;
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    pointer-events: none;
    z-index: 10;
  }

  /* ── No Selection ── */
  .no-selection {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    color: var(--text-tertiary);
    user-select: none;
  }

  .no-selection-title {
    font-size: 16px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .no-selection-subtitle {
    font-size: 13px;
    color: var(--text-tertiary);
  }
</style>
