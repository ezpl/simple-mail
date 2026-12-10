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
  import FolderModal from '$lib/components/FolderModal.svelte';
  import type { ComposeDraft, ComposeMode, Contact, Email } from '$lib/types';
  import { attachmentContent, copyAttachment, deleteEmails, deleteOutboxMessage, rescheduleOutboxMessage, fetchEmailBody, flushOutbox, loadAccentColor, loadLocale, loadTheme, openAttachment, queueDelayedEmail, saveAttachment } from '$lib/data/dataService';
  import SendCountdownLine from '$lib/components/SendCountdownLine.svelte';
  import { sendDelay, loadSendDelay, setSendDelay, escCancelsSend, SEND_DELAY_CHOICES } from '$lib/sendDelay.svelte';
  import { loadBlockedTypes } from '$lib/blockedTypes.svelte';
  import { fireDeleteEmail, fireSendEmail } from '$lib/stores/mailStore.svelte';
  import { applyAccent } from '$lib/theme';
  import { setLocale, detectLocale, t } from '$lib/i18n/index.svelte';
  import { loadRemoteImages } from '$lib/remoteImages.svelte';
  import { contactColour } from '$lib/contactColour';
  import { initialsOf } from '$lib/initials';
  import { parseMailto } from '$lib/mailto';
  import { openMailWindow, type MailWindowRequest } from '$lib/mailWindow';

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
    return { name, email: address, initials: initialsOf(name, address), color: contactColour(address) };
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

  async function handleSend(d: { to: string; cc: string; bcc: string; subject: string; body: string; attachments: { name: string; path: string }[] }) {
    const addresses = (s: string) => recipients(s).map((c) => c.email);
    const replying = compose?.replyTo && request?.kind === 'message' && (compose.mode === 'reply' || compose.mode === 'replyAll');
    const outbound = {
      to: addresses(d.to), cc: addresses(d.cc), bcc: addresses(d.bcc), subject: d.subject, bodyHtml: d.body,
      attachments: d.attachments.map((a) => ({ name: a.name, path: a.path })),
      replyToEmailId: replying ? compose!.replyTo!.id : null,
    };
    if (sendDelay.seconds === null) setSendDelay(await askSendDelay());
    const delay = sendDelay.seconds ?? 0;
    if (delay > 0) { void startDelayedSend(outbound, delay); return; }
    fireSendEmail(accountId, outbound);
    win.close();
  }

  // Delayed send, as in the main window: the message waits in the Outbox while a bar counts down.
  let delayedSend = $state<{ id: string; remaining: number; total: number; mode: ComposeMode; replyTo: Email | null; draft: ComposeDraft | null } | null>(null);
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
    delayedSend = { id, remaining: delay, total: delay, ...restore };
    compose = null;
    delayedTimer = setInterval(() => {
      if (!delayedSend) return;
      delayedSend.remaining -= 1;
      if (delayedSend.remaining <= 0) void sendDelayedNow();
    }, 1000);
  }

  // The first send asks for the delay, as the main window does.
  let sendDelayAsk = $state<((seconds: number) => void) | null>(null);
  function askSendDelay(): Promise<number> {
    return new Promise((resolve) => { sendDelayAsk = (s) => { sendDelayAsk = null; resolve(s); }; });
  }

  async function sendDelayedNow() {
    const d = delayedSend;
    if (!d) return;
    delayedSend = null;
    stopDelayedTimer();
    // The flush sends only due messages, so the queued one is made due first.
    await rescheduleOutboxMessage(d.id, 0).catch(() => {});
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

  // A message already in Deleted Items, or on an account without one, goes for good, and that is asked first.
  let confirmDelete = $state(false);
  async function handleDelete(confirmed = false) {
    if (!email || request?.kind !== 'message') return;
    // Every copy of a message delivered to two accounts goes with it.
    const all = [{ accountId, id: email.id }, ...(request.copies ?? [])];
    const forever = email.folder === 'deleted' || request.hasTrash === false || !!request.copies?.some((c) => !c.hasTrash);
    if (forever && !confirmed) { confirmDelete = true; return; }
    confirmDelete = false;
    if (!forever) { all.forEach((c) => fireDeleteEmail(c.accountId, c.id, false)); win.close(); return; }
    try {
      for (const c of all) await deleteEmails(c.accountId, [c.id], true, true);
      await emit('mail:local-change');
      win.close();
    } catch (err) {
      failed = String(err);
    }
  }

  async function handleSaveAttachment(index: number, filename: string) {
    if (!email) return;
    const path = await dialogSave({ defaultPath: filename });
    if (path) await saveAttachment(accountId, email.id, index, path);
  }
</script>

<!-- During the countdown a second Ctrl+Enter sends at once and Esc cancels. -->
<svelte:window onkeydown={(e) => {
  if (!delayedSend || compose) return;
  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') { e.preventDefault(); void sendDelayedNow(); }
  else if (escCancelsSend(e)) { e.preventDefault(); void cancelDelayedSend(); }
}} />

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
    <div class="window-actions countdown" role="status">
      <SendCountdownLine total={delayedSend.total} remaining={delayedSend.remaining} />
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
        <button type="button" class="btn" onclick={() => handleDelete()}>{t('common.delete')}</button>
      {/if}
    </div>
    <ReadingPane
      {email}
      onMailto={(href) => openMailWindow({ kind: 'compose', accountId, mode: 'new', mailto: href, signature: request?.signature ?? '' })}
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

{#if confirmDelete}
  <FolderModal
    kind="confirm"
    title={t('common.delete')}
    message={t('messageList.deleteForeverConfirm', { count: 1 })}
    confirmLabel={t('common.delete')}
    dangerConfirm={true}
    onSubmit={() => handleDelete(true)}
    onCancel={() => (confirmDelete = false)}
  />
{/if}

{#if sendDelayAsk}
  <div class="send-delay-overlay" role="presentation"></div>
  <div class="send-delay-dialog" role="dialog" aria-modal="true" aria-labelledby="send-delay-title">
    <h3 id="send-delay-title">{t('sendDelay.askTitle')}</h3>
    <p>{t('sendDelay.askText')}</p>
    <div class="send-delay-choices">
      {#each SEND_DELAY_CHOICES as s (s)}
        <button class="send-delay-choice" onclick={() => sendDelayAsk?.(s)}>{s === 0 ? t('sendDelay.off') : t('sendDelay.seconds', { seconds: s })}</button>
      {/each}
    </div>
  </div>
{/if}

<style>
  .countdown { position: relative; }

  .send-delay-overlay { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.4); z-index: 10000; }
  .send-delay-dialog { position: fixed; top: 50%; left: 50%; transform: translate(-50%, -50%); z-index: 10001; width: min(420px, calc(100vw - 32px)); background: var(--bg-primary); color: var(--text-primary); border-radius: 8px; padding: 20px; box-shadow: 0 8px 32px rgba(0, 0, 0, 0.3); }
  .send-delay-dialog h3 { margin: 0 0 8px; font-size: 16px; }
  .send-delay-dialog p { margin: 0 0 16px; color: var(--text-secondary); font-size: 13px; }
  .send-delay-choices { display: flex; flex-wrap: wrap; gap: 8px; }
  .send-delay-choice { padding: 6px 12px; border: 1px solid var(--border-light); border-radius: 4px; background: transparent; color: inherit; cursor: pointer; }
  .send-delay-choice:hover { background: var(--bg-hover, rgba(127, 127, 127, 0.12)); }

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
