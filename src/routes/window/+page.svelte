<script lang="ts">
  // A message, an .eml file or a new message in a window of its own. The main window hands the
  // request to the backend, which keeps it under this window's label until the page takes it.
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { emit } from '@tauri-apps/api/event';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { save as dialogSave } from '@tauri-apps/plugin-dialog';
  import ReadingPane from '$lib/components/ReadingPane.svelte';
  import ComposePane from '$lib/components/ComposePane.svelte';
  import type { ComposeDraft, ComposeMode, Contact, Email } from '$lib/types';
  import { attachmentContent, copyAttachment, deleteOutboxMessage, fetchEmailBody, flushOutbox, loadAccentColor, loadLocale, loadTheme, openAttachment, queueDelayedEmail, saveAttachment } from '$lib/data/dataService';
  import { sendDelay, loadSendDelay } from '$lib/sendDelay.svelte';
  import { loadBlockedTypes } from '$lib/blockedTypes.svelte';
  import { fireDeleteEmail, fireSendEmail } from '$lib/stores/mailStore.svelte';
  import { applyAccent } from '$lib/theme';
  import { setLocale, detectLocale, t } from '$lib/i18n/index.svelte';
  import { loadRemoteImages } from '$lib/remoteImages.svelte';
  import { contactColour } from '$lib/contactColour';
  import { parseMailto } from '$lib/mailto';
  import type { MailWindowRequest } from '$lib/mailWindow';

  let request = $state<MailWindowRequest | null>(null);
  let email = $state<Email | null>(null);
  let failed = $state('');
  let compose = $state<{ mode: ComposeMode; replyTo: Email | null; draft: ComposeDraft | null } | null>(null);
  let latestDraft: ComposeDraft | null = null;
  let latestDraftSubject = $state('');
  let darkMode = $state(false);

  const win = getCurrentWindow();
  const accountId = $derived(request?.accountId ?? '');

  function contact(c: { name?: string; email?: string }): Contact {
    const name = c.name ?? '';
    const address = c.email ?? '';
    const initials = (name || address).split(/\s+/).map((w) => w[0]?.toUpperCase() ?? '').join('').slice(0, 2);
    return { name, email: address, initials, color: contactColour(address) };
  }

  /** Addresses from the composer's "Name <address>; address" field. */
  function recipients(field: string): Contact[] {
    const parts = field.split(';').flatMap((s) => (s.includes('<') ? [s] : s.split(',')));
    return parts.map((s) => s.trim()).filter(Boolean).map((s) => {
      const m = s.match(/^(.*?)\s*<(.+)>$/);
      return contact({ name: m ? m[1].trim() : '', email: m ? m[2] : s });
    });
  }

  onMount(async () => {
    const [theme, accent, loc] = await Promise.all([loadTheme(), loadAccentColor(), loadLocale(), loadRemoteImages(), loadSendDelay(), loadBlockedTypes()]);
    setLocale(loc ?? detectLocale());
    darkMode = theme === 'dark' || (theme === 'system' && matchMedia('(prefers-color-scheme: dark)').matches);
    document.documentElement.setAttribute('data-theme', darkMode ? 'dark' : 'light');
    applyAccent(accent);

    request = await invoke<MailWindowRequest | null>('take_mail_window_request', { label: win.label });
    if (!request) { failed = t('readingPane.nothingToShow'); return; }
    try {
      if (request.kind === 'message') {
        email = { ...request.email, date: new Date(request.email.date) };
        if (!email.body) {
          const fetched = await fetchEmailBody(request.accountId, email.id);
          if (fetched) email = { ...email, ...fetched };
        }
      } else if (request.kind === 'eml') {
        const m = await invoke<{ from: Contact; to: Contact[]; cc: Contact[]; subject: string; date: string; body: string; preview: string; messageId: string }>('read_eml_file', { path: request.path });
        email = {
          id: `eml:${request.path}`, from: contact(m.from), to: m.to.map(contact), cc: m.cc.map(contact), subject: m.subject,
          preview: m.preview, body: m.body, date: m.date ? new Date(m.date) : new Date(), messageId: m.messageId,
          isRead: true, isStarred: false, isPinned: false, hasAttachment: false, folder: '',
        };
      } else {
        const draft = request.mailto ? parseMailto(request.mailto) : null;
        if (draft && request.signature) draft.body += `<br><div class="signature-block" style="margin-top:16px; color:#666;">${request.signature}</div>`;
        compose = { mode: request.mode, replyTo: null, draft };
      }
    } catch (err) {
      failed = String(err);
    }
  });

  $effect(() => {
    const title = compose ? (latestDraftSubject || t('compose.newMail')) : email?.subject;
    if (title) win.setTitle(title).catch(() => {});
  });

  function startCompose(mode: ComposeMode) {
    compose = { mode, replyTo: email, draft: null };
  }

  function handleSend(d: { to: string; cc: string; bcc: string; subject: string; body: string; attachments: { name: string; path: string }[] }) {
    const addresses = (s: string) => recipients(s).map((c) => c.email);
    const replying = compose?.replyTo && request?.kind === 'message' && (compose.mode === 'reply' || compose.mode === 'replyAll');
    const outbound = {
      to: addresses(d.to), cc: addresses(d.cc), bcc: addresses(d.bcc), subject: d.subject, bodyHtml: d.body,
      attachments: d.attachments.map((a) => ({ name: a.name, path: a.path })),
      replyToEmailId: replying ? compose!.replyTo!.id : null,
    };
    const delay = sendDelay.seconds ?? 0;
    if (delay > 0) { void startDelayedSend(outbound, delay); return; }
    fireSendEmail(accountId, outbound);
    win.close();
  }

  // Delayed send, as in the main window: the message waits in the Outbox while a bar counts down.
  let delayedSend = $state<{ id: string; remaining: number; mode: ComposeMode; replyTo: Email | null; draft: ComposeDraft | null } | null>(null);
  let delayedTimer: ReturnType<typeof setInterval> | null = null;

  function stopDelayedTimer() {
    if (delayedTimer) clearInterval(delayedTimer);
    delayedTimer = null;
  }

  async function startDelayedSend(outbound: Parameters<typeof queueDelayedEmail>[1], delay: number) {
    if (!compose) return;
    const restore = { mode: compose.mode, replyTo: compose.replyTo, draft: latestDraft };
    let id: string;
    try { id = await queueDelayedEmail(accountId, outbound, delay); }
    catch { fireSendEmail(accountId, outbound); win.close(); return; }
    delayedSend = { id, remaining: delay, ...restore };
    compose = null;
    delayedTimer = setInterval(() => {
      if (!delayedSend) return;
      delayedSend.remaining -= 1;
      if (delayedSend.remaining <= 0) void sendDelayedNow();
    }, 1000);
  }

  async function sendDelayedNow() {
    if (!delayedSend) return;
    delayedSend = null;
    stopDelayedTimer();
    await flushOutbox(accountId).catch(() => {});
    win.close();
  }

  /** Take the message back out of the Outbox and reopen it in this window's composer. */
  async function cancelDelayedSend() {
    const d = delayedSend;
    if (!d) return;
    delayedSend = null;
    stopDelayedTimer();
    try { await deleteOutboxMessage(d.id, false); }
    catch { failed = t('sendDelay.alreadySending'); return; }
    compose = { mode: d.mode, replyTo: d.replyTo, draft: d.draft };
  }

  /** The draft goes to the Drafts folder and its server copy; the main window lists it after its next sync. */
  async function handleSaveDraft() {
    const d = latestDraft;
    if (d) {
      const text = new DOMParser().parseFromString(d.body, 'text/html').body.textContent ?? '';
      const draft = {
        id: crypto.randomUUID(), subject: d.subject, preview: text.trim().slice(0, 200), body: d.body,
        date: new Date().toISOString(), hasAttachment: d.attachments.length > 0,
        to: recipients(d.to), cc: recipients(d.cc), draftData: d,
      };
      // Saved before the main window is told, so its reload finds the draft in Drafts.
      try { await invoke('save_draft', { accountId, draft, upload: true }); await emit('mail:local-change'); }
      catch (err) { console.error('save_draft failed:', err); }
    }
    win.close();
  }

  function handleDelete() {
    if (!email || request?.kind !== 'message') return;
    fireDeleteEmail(accountId, email.id);
    win.close();
  }

  async function handleSaveAttachment(index: number, filename: string) {
    if (!email) return;
    const path = await dialogSave({ defaultPath: filename });
    if (path) await saveAttachment(accountId, email.id, index, path);
  }
</script>

<!-- A second Ctrl+Enter during the countdown sends at once. -->
<svelte:window onkeydown={(e) => { if (delayedSend && !compose && (e.ctrlKey || e.metaKey) && e.key === 'Enter') { e.preventDefault(); void sendDelayedNow(); } }} />

<div class="mail-window">
  {#if compose}
    <ComposePane
      mode={compose.mode}
      replyTo={compose.replyTo}
      draft={compose.draft}
      {accountId}
      signature={request?.signature ?? ''}
      ownAddresses={request?.kind === 'message' ? request.ownAddresses : []}
      onDraftChange={(d) => { latestDraft = d; latestDraftSubject = d.subject; }}
      onSend={handleSend}
      onDiscard={() => win.close()}
      onSaveDraft={handleSaveDraft}
    />
  {:else if delayedSend}
    <div class="window-actions" role="status">
      <span>{t('sendDelay.sending', { seconds: delayedSend.remaining })}</span>
      <button type="button" class="btn" onclick={cancelDelayedSend}>{t('sendDelay.cancel')}</button>
      <button type="button" class="btn" title={t('sendDelay.sendNowShortcut')} onclick={sendDelayedNow}>{t('sendDelay.sendNow')}</button>
    </div>
  {:else if email}
    <div class="window-actions">
      {#if accountId}
        <button type="button" class="btn" onclick={() => startCompose('reply')} disabled={email.noReply}>{t('compose.reply')}</button>
        <button type="button" class="btn" onclick={() => startCompose('replyAll')} disabled={email.noReply}>{t('compose.replyAll')}</button>
        <button type="button" class="btn" onclick={() => startCompose('forward')}>{t('compose.forward')}</button>
      {/if}
      {#if request?.kind === 'message'}
        <button type="button" class="btn" onclick={handleDelete}>{t('common.delete')}</button>
      {/if}
    </div>
    <ReadingPane
      {email}
      {darkMode}
      isJunk={email.folder === 'junk'}
      focused
      onOpenAttachment={request?.kind === 'message' ? (i) => openAttachment(accountId, email!.id, i) : undefined}
      onSaveAttachment={request?.kind === 'message' ? handleSaveAttachment : undefined}
      onCopyAttachment={request?.kind === 'message' ? (i) => copyAttachment(accountId, email!.id, i).catch((err) => console.error('copy_attachment failed:', err)) : undefined}
      onLoadAttachment={request?.kind === 'message' ? (i) => attachmentContent(accountId, email!.id, i) : undefined}
    />
  {:else if failed}
    <p class="window-message">{failed}</p>
  {/if}
</div>

<style>
  .mail-window {
    display: flex;
    flex-direction: column;
    height: 100vh;
    background: var(--bg-primary);
    color: var(--text-primary);
  }

  .window-actions {
    display: flex;
    gap: 8px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border-light);
  }

  .btn {
    padding: 5px 12px;
    border: 1px solid var(--border-light);
    border-radius: 6px;
    background: var(--bg-secondary, var(--bg-primary));
    color: var(--text-primary);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }

  .btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .window-message {
    padding: 24px;
    color: var(--text-secondary);
  }
</style>
